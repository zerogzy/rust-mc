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
    let row = |dz: i32| Some([src.column(x - 1, z + dz)?, src.column(x, z + dz)?, src.column(x + 1, z + dz)?]);
    Some(Neighborhood([row(-1)?, row(0)?, row(1)?]))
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
        Self { height, centers: Vec::new(), cols: Default::default(), window, inflight: 0, limit: pools.fast_threads * 12, tx, rx: Mutex::new(rx), pools, out: Vec::new(), relighting: false, given: false, computed: 0 }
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
        self.centers.iter().any(|&c| in_light_window(c, k))
    }

    /// 数据那一半发生了一件事。`src` 是改完以后的数据。
    pub fn apply(&mut self, change: &Change, src: &impl Columns) {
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

    /// 同 [`Self::update`]，几个玩家各在一处（专用服务器）。
    pub fn update_all(&mut self, centers: &[(i32, i32)], src: &impl Columns) {
        if self.given {
            centers.clone_into(&mut self.centers);
            return;
        }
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
        while let Ok((x, z, rev, light)) = self.rx.get_mut().expect("只有一条线程收").try_recv() {
            self.inflight -= 1;
            let near = self.near((x, z));
            let Some(s) = self.cols.get_mut(&(x, z)) else { continue };
            if !s.pending {
                continue;
            }
            s.pending = false;
            if rev < s.dirty {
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
        // 几个中心轮着来，都先算近的
        'window: for i in 0..self.window.len() {
            for center in centers {
                if self.inflight >= self.limit {
                    break 'window;
                }
                let key = (center.0 + self.window[i].0, center.1 + self.window[i].1);
                if self.cols.get(&key).is_some_and(|s| s.lit || s.pending) {
                    continue;
                }
                self.spawn(key, src);
            }
        }
        self.relighting &= self.inflight > 0;
    }

    fn spawn(&mut self, key: (i32, i32), src: &impl Columns) {
        if self.cols.get(&key).is_some_and(|s| s.pending) {
            return; // 在途的那份回来时会因为过期而重算
        }
        let Some(n) = neighborhood(src, key) else { return };
        let s = self.cols.entry(key).or_default();
        s.pending = true;
        let rev = s.dirty;
        self.inflight += 1;
        self.computed += 1;
        let tx = self.tx.clone();
        self.pools.fast.spawn(move || {
            let _ = tx.send((key.0, key.1, rev, crate::light::light_column(&n)));
        });
    }

    /// 某格的 (天空光, 方块光) 等级。光照窗口外 / 没算好：当露天 (15, 0)；不透明方块里面是 (0, 0)。
    pub fn light_at(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        level(self.height, self.cols.get(&(x >> 4, z >> 4)).and_then(|s| s.light.as_deref()), x, y, z)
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
