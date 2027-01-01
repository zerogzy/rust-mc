//! 光照窗口里各列的光照（算法在 light.rs）。只要一个能按列给数据的来源（[`Columns`]），不依赖网格：
//! 谁手里有数据谁就能带一份。单人时带在数据那一半旁边，结果（[`Lit`]）原样递给网格那一半，不算第二遍；
//! 专用服务器没有网格也照样有 `sim` 要读的光照。
//!
//! 光照在 fast 池（大核）里算，一列要它和周围 8 列的数据都到了才能算。

use crate::chunks::{Change, Columns};
use crate::light::ColumnLight;
use crate::mesh::Neighborhood;
use crate::*;
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{Receiver, Sender, channel};

/// 光照窗口：以中心所在列为准，x、z 各取 [c-8, c+7]，共 16×16 列（和显卡上的环形 3D 贴图对应）。
pub const LIGHT_WINDOW: i32 = 16;

pub fn in_light_window(center: (i32, i32), c: (i32, i32)) -> bool {
    let h = LIGHT_WINDOW / 2;
    let (dx, dz) = (c.0.wrapping_sub(center.0), c.1.wrapping_sub(center.1));
    dx >= -h && dx < h && dz >= -h && dz < h
}

/// 这么多个中心起，哪些列还没算分给几条线程查。
const CROWD: usize = 8;

/// 一列算好的光照。
#[derive(Clone)]
pub struct Lit {
    pub col: (i32, i32),
    /// 按第几次改动之后的数据算的（[`Change::Blocks`] 的 `rev`）；0 = 这一列和周围还没被改过。
    pub rev: u64,
    pub light: Arc<ColumnLight>,
}

#[derive(Default)]
struct State {
    pending: bool,
    job: u64,
    started: u64,
    lit: bool,
    /// 最近一次影响这一列光照（自己或周围 8 列被改）的改动序号；在途任务比它旧就作废重来。
    dirty: u64,
    /// 最近一次改了自己或周围 8 列的改动序号，不影响光照的也算，所以不比 `dirty` 小。给出去的光照标的是它。
    seen: u64,
    /// 留一份给 CPU 查（刷怪、作物、实体和粒子的亮度）。
    light: Option<Arc<ColumnLight>>,
}

/// 某格的 (天空光, 方块光) 等级。没有这一列的光照：当露天 (15, 0)；不透明方块里面是 (0, 0)。
pub fn level(h: LevelHeight, light: Option<&ColumnLight>, x: i32, y: i32, z: i32) -> (u8, u8) {
    if y >= h.end() {
        return (15, 0); // 世界顶上
    }
    let Some(l) = light else { return (15, 0) };
    let v = l.get((x & 15) as usize, y, (z & 15) as usize);
    (((v >> 4) & 15) as u8, (v & 15) as u8)
}

pub struct Lights {
    skylight: bool,
    reserved: Vec<(i32, i32)>,
    height: LevelHeight,
    /// 每个中心一个窗口，叠着的只算一次。
    centers: Vec<(i32, i32)>,
    cols: crate::fast::Map<(i32, i32), State>,
    /// 窗口里的偏移，按离中心的远近排好。
    window: Vec<(i32, i32)>,
    inflight: usize,
    limit: usize,
    tx: Sender<(i32, i32, u64, ColumnLight)>,
    /// 同 `ChunkStore` 的：收的只有一条线程。
    rx: Mutex<Receiver<(i32, i32, u64, ColumnLight)>>,
    pools: Arc<jobs::Pools>,
    /// 算好的光照，按先后；网格那一半每帧取走。
    pub out: Vec<Lit>,
    /// 改过方块，重算的还没都回来。
    relighting: bool,
    /// 光照由别处算好了给（[`Self::accept`]），自己不算（openspec 变更 server-thread）。
    pub given: bool,
    /// 一共派出去算过几列（测试数它）。
    pub computed: u64,
}

fn neighborhood(src: &impl Columns, (x, z): (i32, i32)) -> Option<Neighborhood> {
    let center = src.column(x, z)?;
    let reserved = src.reserved_center((x, z));
    let height = center.height;
    let neighbor = |x, z| src.light_neighbor(x, z).or_else(|| reserved.then(|| Arc::new(crate::Column::with_height(height))));
    let row = |z| Some([neighbor(x - 1, z)?, neighbor(x, z)?, neighbor(x + 1, z)?]);
    Some(Neighborhood([row(z - 1)?, [neighbor(x - 1, z)?, center, neighbor(x + 1, z)?], row(z + 1)?]))
}

/// 自己和周围 8 列。
fn ring((x, z): (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    (-1..=1).flat_map(move |dz| (-1..=1).map(move |dx| (x + dx, z + dz)))
}

impl Lights {
    pub fn new(height: LevelHeight, pools: Arc<jobs::Pools>) -> Self {
        let (tx, rx) = channel();
        let h = LIGHT_WINDOW / 2;
        let mut window: Vec<(i32, i32)> = (-h..h).flat_map(|z| (-h..h).map(move |x| (x, z))).collect();
        window.sort_by_key(|&(x, z)| x * x + z * z);
        Self { height, skylight: true, reserved: Vec::new(), centers: Vec::new(), cols: Default::default(), window, inflight: 0, limit: pools.fast_threads * 12, tx, rx: Mutex::new(rx), pools, out: Vec::new(), relighting: false, given: false, computed: 0 }
    }

    pub fn with_skylight(mut self, skylight: bool) -> Self {
        self.skylight = skylight;
        self
    }

    /// 没有玩家的维度只算票所在的列。中心按坐标排序，用二分查找。
    pub(crate) fn for_tickets(height: LevelHeight, pools: Arc<jobs::Pools>) -> Self {
        let mut lights = Self::new(height, pools);
        lights.window = vec![(0, 0)];
        lights
    }

    /// 改过方块以后重算的还没都回来。
    pub fn relighting(&self) -> bool {
        self.relighting
    }

    /// 收别处算好的一列。那一列要先到了，见 [`Self::given`]。
    pub fn accept(&mut self, lit: Lit) {
        let s = self.cols.entry(lit.col).or_default();
        (s.lit, s.dirty, s.seen, s.light) = (true, lit.rev, lit.rev, Some(lit.light.clone()));
        self.out.push(lit);
    }

    /// 在哪一个窗口里。
    fn near(&self, k: (i32, i32)) -> bool {
        if self.window.len() == 1 {
            return self.centers.binary_search(&k).is_ok();
        }
        self.reserved.binary_search(&k).is_ok() || self.centers.iter().any(|&c| in_light_window(c, k))
    }

    /// 数据那一半发生了一件事。`src` 是改完以后的数据。
    pub fn apply(&mut self, change: &Change, src: &impl Columns) {
        if self.window.len() == 1 {
            // 没有视距窗口，未加载邻列不留记录。第一次加载时总会按最新邻域算。
            let mut invalidate = |key| {
                for k in ring(key) {
                    if let Some(s) = self.cols.get_mut(&k) {
                        s.lit = false;
                    }
                }
            };
            match change {
                Change::Load(key, _) => invalidate(*key),
                Change::Unload(key) => {
                    invalidate(*key);
                    self.cols.remove(key);
                }
                Change::Blocks { relight, .. } => {
                    for [x, _, z] in relight {
                        invalidate((x >> 4, z >> 4));
                    }
                }
            }
            return;
        }
        // 划区边缘之前可能借了空邻列。普通邻列换入换出后用新的邻域重算。
        if !self.reserved.is_empty() && let Change::Load(key, _) | Change::Unload(key) = change {
            for k in ring(*key) {
                if self.reserved.binary_search(&k).is_ok() && let Some(s) = self.cols.get_mut(&k) {
                    s.lit = false;
                    s.pending = false;
                }
            }
        }
        match change {
            // 这一列之前要是被旁边的改动标过，留着那个序号
            Change::Load(..) => {}
            Change::Unload(k) => {
                // 在途的结果回来时找不到这一列，会被丢弃
                self.cols.remove(k);
            }
            Change::Blocks { .. } if self.given => {}
            Change::Blocks { rev, blocks, relight, .. } => {
                // 光最多传 15 格：自己和周围 8 列。
                let mut around = crate::fast::Set::default();
                let mut dark = Vec::new();
                for [x, _, z] in relight {
                    ring((x >> 4, z >> 4)).filter(|&k| around.insert(k)).for_each(|k| dark.push(k));
                }
                // 剩下的光照不变（草蔓延、作物长大，人多时每刻都有），现成的换个编号再给一次：网格在等这个编号
                for ([x, _, z], _) in blocks {
                    for k in ring((x >> 4, z >> 4)).filter(|&k| around.insert(k)) {
                        let s = self.cols.entry(k).or_default();
                        s.seen = *rev;
                        if s.lit
                            && let Some(light) = &s.light
                        {
                            self.out.push(Lit { col: k, rev: *rev, light: light.clone() });
                        }
                    }
                }
                for k in dark {
                    let near = self.near(k);
                    let s = self.cols.entry(k).or_default();
                    (s.dirty, s.seen) = (*rev, *rev);
                    if near && src.column(k.0, k.1).is_some() {
                        s.lit = false;
                        self.relighting = true;
                        self.spawn(k, src);
                    }
                }
            }
        }
    }

    /// 每帧调用一次：收算好的，补还没算的。
    pub fn update(&mut self, center: (i32, i32), src: &impl Columns) {
        self.update_all(&[center], src);
    }

    /// 模拟要读这一刻的亮度。和地形一样按批并行，整批收齐才开始模拟。
    fn light_tickets(&mut self, centers: &[(i32, i32)], src: &impl Columns) {
        centers.clone_into(&mut self.centers);
        for batch in centers.chunks(self.limit.max(1)) {
            let mut jobs = Vec::new();
            for &key in batch {
                if !self.cols.get(&key).is_some_and(|s| s.lit) && let Some(n) = neighborhood(src, key) {
                    jobs.push((key, n, None));
                }
            }
            if jobs.is_empty() {
                continue;
            }
            let sky = self.skylight;
            self.pools.fast.scope(|scope| {
                for (_, n, result) in &mut jobs {
                    scope.spawn(move |_| *result = Some(Arc::new(crate::light::dimension_light(n, sky))));
                }
            });
            self.computed += jobs.len() as u64;
            for (key, _, light) in jobs {
                let state = self.cols.entry(key).or_default();
                state.light = light;
                state.lit = true;
            }
        }
    }

    /// 同 [`Self::update`]，几个玩家各在一处（专用服务器）。
    pub fn update_all(&mut self, centers: &[(i32, i32)], src: &impl Columns) {
        if self.given {
            centers.clone_into(&mut self.centers);
            return;
        }
        if self.window.len() == 1 {
            return self.light_tickets(centers, src);
        }
        self.reserved = src.reserved_tickets();
        if centers != self.centers {
            let old = std::mem::replace(&mut self.centers, centers.to_vec());
            // 离开窗口的列以后回来要重算；只被标过、没有数据也没有结果的不留。只看走开的中心原来的窗口：
            // 把全部的列和全部的中心都比一遍，人多时每刻都要好几毫秒（openspec 变更 spread-load）。
            for c in old.iter().filter(|c| !centers.contains(c)) {
                for &(dx, dz) in &self.window {
                    let k = (c.0 + dx, c.1 + dz);
                    let Some(s) = self.cols.get_mut(&k) else { continue };
                    if centers.iter().any(|&c| in_light_window(c, k)) {
                        continue;
                    }
                    s.lit = false;
                    if !s.pending && s.light.is_none() && src.column(k.0, k.1).is_none() {
                        self.cols.remove(&k);
                    }
                }
            }
        }
        // 换下来的、作废的：一份一两百 KB，放到池里去释放，不让主线程等堆的锁（openspec 变更 crowd-tick）
        let mut stale = Vec::new();
        while let Ok((x, z, job, light)) = self.rx.get_mut().expect("只有一条线程收").try_recv() {
            self.inflight -= 1;
            let near = self.near((x, z));
            let Some(s) = self.cols.get_mut(&(x, z)) else { continue };
            if !s.pending || s.job != job {
                continue;
            }
            s.pending = false;
            if s.started < s.dirty {
                s.lit = false; // 算的时候方块被改了：重算
                stale.push(Arc::new(light));
                continue;
            }
            if near {
                s.lit = true;
                let light = Arc::new(light);
                stale.extend(s.light.replace(light.clone()));
                self.out.push(Lit { col: (x, z), rev: s.seen, light });
            }
        }
        if !stale.is_empty() {
            self.pools.fast.spawn(move || drop(stale));
        }
        // 远处保留区只给有票的列算，不为它开一整片玩家窗口。
        for i in 0..self.reserved.len() {
            if self.inflight >= self.limit {
                break;
            }
            let key = self.reserved[i];
            if !self.cols.get(&key).is_some_and(|s| s.lit || s.pending) {
                self.spawn(key, src);
            }
        }
        // 几个中心轮着来，都先算近的
        if self.inflight < self.limit {
            for (i, n) in self.unlit(centers) {
                if self.inflight >= self.limit {
                    break;
                }
                // 前面的中心刚派出去的，[`Self::spawn`] 不会再派
                let (d, center) = (self.window[i], centers[n]);
                self.spawn((center.0 + d.0, center.1 + d.1), src);
            }
        }
        self.relighting &= self.inflight > 0;
    }

    /// 各个窗口里还没算、也没在算的：(窗口里第几列, 第几个中心)，照先后。每刻每人要查两百多列，人多时几条线程一起查。
    fn unlit(&self, centers: &[(i32, i32)]) -> Vec<(usize, usize)> {
        let of = |(n, c): (usize, &(i32, i32))| {
            let dark = |d: &(i32, i32)| !self.cols.get(&(c.0 + d.0, c.1 + d.1)).is_some_and(|s| s.lit || s.pending);
            self.window.iter().enumerate().filter(|(_, d)| dark(d)).map(|(i, _)| (i, n)).collect::<Vec<_>>()
        };
        let all: Vec<_> = centers.iter().enumerate().collect();
        let mut out = if all.len() >= CROWD { self.pools.tick_map(&all, 1, |c| of(c[0])).concat() } else { all.into_iter().flat_map(of).collect() };
        out.sort_unstable();
        out
    }

    fn spawn(&mut self, key: (i32, i32), src: &impl Columns) {
        if self.cols.get(&key).is_some_and(|s| s.pending) {
            return; // 在途的那份回来时会因为过期而重算
        }
        let Some(n) = neighborhood(src, key) else { return };
        let s = self.cols.entry(key).or_default();
        s.pending = true;
        s.started = s.dirty;
        self.inflight += 1;
        self.computed += 1;
        s.job = self.computed;
        let job = s.job;
        let tx = self.tx.clone();
        let sky = self.skylight;
        self.pools.fast.spawn(move || {
            let _ = tx.send((key.0, key.1, job, crate::light::dimension_light(&n, sky)));
        });
    }

    /// 某格的 (天空光, 方块光) 等级。光照窗口外 / 没算好：当露天 (15, 0)；不透明方块里面是 (0, 0)。
    pub fn light_at(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        let (sky, block) = level(self.height, self.cols.get(&(x >> 4, z >> 4)).and_then(|s| s.light.as_deref()), x, y, z);
        (if self.skylight { sky } else { 0 }, block)
    }

    /// 这一列算好、没过期的光照，交给网格用。
    pub fn lit(&self, col: (i32, i32)) -> Option<Lit> {
        let s = self.cols.get(&col).filter(|s| s.lit)?;
        Some(Lit { col, rev: s.seen, light: s.light.clone()? })
    }

    /// 这一列算好的光照。
    pub fn column(&self, cx: i32, cz: i32) -> Option<Arc<ColumnLight>> {
        self.cols.get(&(cx, cz)).and_then(|s| s.light.clone())
    }

    /// 光照窗口里算好的光照（相机上下换了一段高度，显卡上要重传）。
    pub fn lights(&self) -> Vec<([i32; 2], Arc<ColumnLight>)> {
        self.cols.iter().filter(|(k, _)| self.near(**k)).filter_map(|(k, s)| Some(([k.0, k.1], s.light.clone()?))).collect()
    }

    /// 窗口里有数据的列是不是都算好了（测试等它）。
    pub fn settled(&self, src: &impl Columns) -> bool {
        let done = |k: (i32, i32)| self.cols.get(&k).is_some_and(|s| s.lit) || neighborhood(src, k).is_none();
        self.inflight == 0 && self.centers.iter().all(|c| self.window.iter().all(|&(dx, dz)| done((c.0 + dx, c.1 + dz))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // parallel-tick / 结果和线程数无关：几条线程查出来的，和一个窗口一个窗口、一列一列查的先后一样
    #[test]
    fn unlit_columns_come_in_the_same_order() {
        let mut lights = Lights::new(LevelHeight::TALL, Arc::new(jobs::pools_of(4)));
        // 有的叠着，有的离得远，够分给几条线程的
        let centers: Vec<(i32, i32)> = (0..CROWD as i32 + 3).map(|i| if i % 3 == 0 { (i * 100, -i * 50) } else { (i, i * 2) }).collect();
        for (i, &(cx, cz)) in centers.iter().enumerate() {
            for (j, &(dx, dz)) in lights.window.iter().enumerate() {
                let s = lights.cols.entry((cx + dx, cz + dz)).or_default();
                match (i * 7 + j) % 5 {
                    0 => s.lit = true,
                    1 => s.pending = true,
                    _ => {}
                }
            }
        }
        let mut want = Vec::new();
        for (i, d) in lights.window.iter().enumerate() {
            for (n, c) in centers.iter().enumerate() {
                if !lights.cols.get(&(c.0 + d.0, c.1 + d.1)).is_some_and(|s| s.lit || s.pending) {
                    want.push((i, n));
                }
            }
        }
        assert!(!want.is_empty() && want.len() < lights.window.len() * centers.len(), "前提：有的算过、有的没有");
        assert_eq!(lights.unlit(&centers), want);
    }
}
