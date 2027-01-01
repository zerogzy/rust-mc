//! 区块数据那一半（服务端要的）：各列的方块、玩家的改动、要存的区域、生成过的列。不做网格，不算光照。
//!
//! 按中心和视距在 background 池（小核）里生成列；慢的时候只按距离排先后，飞得快时先铺要经过的那一条。
//! 发生的事（列到了、改了方块、列卸了）按先后放进 [`ChunkStore::out`]，光照（lights.rs）和网格（mesher.rs）
//! 只靠这条队列跟上：同进程里递的是 `Arc`，不拷贝。

use crate::growing::Growing;
use crate::height::{cell, uncell};
use crate::terrain_gen::Terrain;
use crate::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

mod known;

use known::Known;
pub use known::Learned;

/// 一列里改过的方块：列内下标（x | z<<4 | y<<8）→ 方块。
pub type ColumnEdits = HashMap<u32, BlockId>;

/// 地形数据还在下载时，过多久再试。
pub const RETRY: Duration = Duration::from_millis(150);

/// 能按列给数据的东西：光照从它读方块。None = 这一列还没有。
pub trait Columns {
    fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>>;

    /// 划区里强制加载、可能远离玩家的列，也要算光。
    fn reserved_tickets(&self) -> Vec<(i32, i32)> {
        Vec::new()
    }

    fn reserved_center(&self, _key: (i32, i32)) -> bool {
        false
    }

    /// 只给算光的邻列用，不把占位列算作已加载。
    fn light_neighbor(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.column(cx, cz)
    }
}

/// 数据那一半发生的事（原版 `LEVEL_CHUNK_WITH_LIGHT`、`SECTION_BLOCKS_UPDATE`、`FORGET_LEVEL_CHUNK` 的分工）。
#[derive(Clone)]
pub enum Change {
    /// 一列的数据到了（已经套上玩家的改动）。
    Load((i32, i32), Arc<Column>),
    /// 改了方块。
    Blocks {
        /// 第几次改动：从 1 起，每次真的改了格子加一。
        rev: u64,
        /// 内容变了的列的新数据（含挖开以后放了矿的邻居）。走线路时没有，收的一方照 `blocks` 自己改。
        cols: Vec<((i32, i32), Arc<Column>)>,
        /// 真的变了的格子和新方块。空的 = 只是邻居放了矿。
        blocks: Vec<([i32; 3], BlockId)>,
        /// 其中光照属性也变了的（[`crate::light::differs`]），光照只为它们重算；不知道原来是什么的也算进来。
        relight: Vec<[i32; 3]>,
    },
    /// 这一列卸了。
    Unload((i32, i32)),
}

#[derive(Default)]
struct Col {
    data: Option<Arc<Column>>,
    /// 没改过的样子（和 data 共用没动过的区段）。
    base: Option<Arc<Column>>,
    gen_pending: bool,
    /// 数据没下到，这时候再试。
    retry: Option<Instant>,
    /// 哪些格子会随机变化；改方块时跟着改，整列换了就重算。
    growing: std::sync::OnceLock<Growing>,
    /// 每一格最上面那个挡东西的方块（或水面）上面一格的 y；改过方块就重算。
    roof: std::sync::OnceLock<Box<[i16; 256]>>,
    /// 第几次改群系时查的（[`Terrain::biome_version`]），和查到的。
    climate: Mutex<Option<(u32, crate::climate::Climate)>>,
    /// 会换掉生成名单的结构，绝大多数列是空的。
    spawn_boxes: Vec<crate::biome::SpawnBox>,
}

enum Done {
    /// 生成好的一列；第一次生成的还带着它里面的结构；最后是会换掉生成名单的结构。
    Gen(i32, i32, Option<Arc<Column>>, Option<crate::generator::Baked>, Vec<crate::biome::SpawnBox>),
    /// 远处改过的列：地表变化。
    Tops(i32, i32, Option<Vec<(i32, i32, i32, BlockId)>>),
    /// 接收方比完了一列：哪一列，第几次，全部改动。
    Known((i32, i32), u64, Option<ColumnEdits>),
}

/// 一个加载中心：在哪一列，水平速度（格/秒）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Center {
    pub col: (i32, i32),
    pub speed: (f64, f64),
}

/// 一个中心和围着它补任务的先后。
struct Focus {
    col: (i32, i32),
    /// 同 `ChunkStore::offsets`，飞得快时先铺前方要经过的那一条，身后的先不管。
    order: Vec<(i32, i32)>,
    /// `order` 里前面这么多个都有数据了，不用再查：人多时每刻把每个人的几百列都查一遍，光这个就超过一刻的时间
    /// （openspec 变更 spread-load）。中心不动、次序不换时，视距以内的列不会卸，所以只增不减。
    done: usize,
    /// 中心的速度（列/秒），order 是按它排的。
    heading: (f32, f32),
}

#[derive(Default)]
struct Reserved(Vec<((i32, i32), (i32, i32))>);

impl Reserved {
    fn add(&mut self, (x, z): (i32, i32), (u, v): (i32, i32)) {
        self.0.push(((x.min(u), z.min(v)), (x.max(u), z.max(v))));
    }

    fn contains(&self, (x, z): (i32, i32)) -> bool {
        self.0.iter().any(|&((a, b), (c, d))| a <= x && x <= c && b <= z && z <= d)
    }
}

#[test]
fn reserved_edges_and_negative_coordinates() {
    let mut r = Reserved::default();
    r.add((-2, 4), (-5, -6));
    r.add((7, -8), (7, -8));
    for p in [(-5, -6), (-2, -6), (-5, 4), (-2, 4), (-3, 0), (7, -8)] {
        assert!(r.contains(p), "{p:?}");
    }
    for p in [(-6, 0), (-1, 0), (-3, -7), (-3, 5), (0, 0), (7, -7)] {
        assert!(!r.contains(p), "{p:?}");
    }
}

pub struct ChunkStore {
    /// 原地形被数据包临时覆盖时，和临时地形相同的改动也要写盘。
    pub keep_base_edits: bool,
    reserved: Reserved,
    dimension: Identifier,
    /// 只有正在用的仓库持有其余世界，换世界时这份名单留在外面。
    others: Vec<(ChunkStore, crate::lights::Lights)>,
    terrain: Arc<Terrain>,
    height: LevelHeight,
    view: i32,
    /// 围着谁加载：每个玩家一个（openspec 变更 multi-player D8）。
    centers: Vec<Focus>,
    /// 上次告诉生成器的：在几处加载、各几列远（[`Terrain::crowd`]）。
    crowd: (usize, i32),
    /// 以 (0,0) 为中心、半径 view+2 以内按距离排好的偏移。
    offsets: Vec<(i32, i32)>,
    cols: crate::fast::Map<(i32, i32), Col>,
    /// 区块加载器强制加载的列：只要数据（方块实体照常走刻），不卸。
    forced: HashSet<(i32, i32)>,
    gen_inflight: usize,
    gen_limit: usize,
    tx: Sender<Done>,
    /// 只为了整个能让几个线程一起读（一刻里的并行段，openspec 变更 parallel-tick D2）；收的只有一条线程，用 `get_mut` 不加锁。
    rx: Mutex<Receiver<Done>>,
    pools: Arc<jobs::Pools>,
    /// 玩家改过的方块（列 → 列内下标 → 方块），列卸载后再生成时重新套上。存档也从这里存。
    edits: HashMap<(i32, i32), Arc<ColumnEdits>>,
    /// 改过的地方周围 REACH 格碰到的区段（按位）：这些要把矿放出来。
    open: crate::fast::Map<(i32, i32), u128>,
    /// 改动的序号。
    rev: u64,
    /// 发生的事，按先后；光照和网格每帧取走。
    pub out: Vec<Change>,
    /// 上次存档之后改过的区域（32×32 列）。
    pub dirty_regions: HashSet<(i32, i32)>,
    /// 哪些列生成过、那时有哪些地物；存档写进 `generated.json`（mod-worldgen design.md D6）。
    pub generated: crate::generated::Generated,
    /// 改动后某一格的地表变了：(x, z, 最高方块 y, 方块)，给远景用。
    pub top_changes: Vec<(i32, i32, i32, BlockId)>,
    /// 改过的列，给地图用（每帧取走）。
    pub touched: HashSet<(i32, i32)>,
    /// 改方块（含挖开后露出来的矿）改到的区段 [cx, sy, cz]，给物理用（每帧取走，没有船时也取）。
    /// 新生成、读进来、卸载的列不在这里：物理那边把 `column()` 返回 None 当"还没加载"。
    pub changed: HashSet<[i32; 3]>,
    /// 读档后还没算地表变化的列；进了远景范围才算。
    tops: Vec<(i32, i32)>,
    tops_inflight: usize,
    tops_at: Option<Instant>,
    /// 刚生成的列里结构带的生物，等着生成（每帧取走）。
    pub spawned: Vec<crate::generator::Mob>,
    /// 刚生成的列里结构带的方块实体数据，等着载入（和 [`Self::spawned`] 一起取走）。
    pub block_data: Vec<crate::generator::BlockData>,
    /// 连着别的服务器：列只由 [`Self::accept`] 放进来、拿掉，自己不生成、不卸、不许改（openspec 变更 remote-world）。
    pub receives: bool,
    /// 单人的服务端在另一条线程上：改动由它给（[`Self::accept_edits`]），收到列不算改过。
    pub told: bool,
    known: Known,
}

/// 半径 view+2 以内的列偏移，按距离排好（网格化和光照要用到四周 8 列，所以多留两圈）。
pub(crate) fn offsets(view: i32) -> Vec<(i32, i32)> {
    let r = view + 2;
    let mut v = Vec::new();
    for dz in -r..=r {
        for dx in -r..=r {
            if dx * dx + dz * dz <= r * r {
                v.push((dx, dz));
            }
        }
    }
    v.sort_by_key(|&(x, z)| x * x + z * z);
    v
}

/// 超过这么快（列/秒）就先铺前方。
pub(crate) const HURRY: f32 = 2.5;

/// 按“多快要用到”排先后。v = 速度（列/秒）。
pub(crate) fn route(offsets: &[(i32, i32)], v: (f32, f32), view: i32) -> Vec<(i32, i32)> {
    let speed = v.0.hypot(v.1);
    if speed < HURRY {
        return offsets.to_vec();
    }
    let dir = (v.0 / speed, v.1 / speed);
    let reach = (speed * 3.0).min(view as f32 + 2.0);
    let mut out: Vec<(f32, (i32, i32))> = offsets
        .iter()
        .filter_map(|&(x, z)| {
            let along = x as f32 * dir.0 + z as f32 * dir.1;
            let aside = (x as f32 * dir.1 - z as f32 * dir.0).abs();
            let cost = if along < 0.0 {
                // 很快就看不到的：飞得特别快时先不做，慢下来再补
                let d = along.hypot(aside);
                if speed > 4.0 && along < -4.0 {
                    return None;
                }
                d * 2.0
            } else {
                aside.max(0.0) + along.min(reach) * 0.3 + (along - reach).max(0.0) * 2.0
            };
            Some((cost, (x, z)))
        })
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|o| o.1).collect()
}

/// 跟着速度换先后：速度变了不少才重排。返回要不要重排、新的朝向。
pub(crate) fn turn(heading: (f32, f32), speed: (f64, f64)) -> Option<(f32, f32)> {
    let v = (speed.0 as f32 / 16.0, speed.1 as f32 / 16.0);
    let (now, old) = (v.0.hypot(v.1), heading.0.hypot(heading.1));
    ((now >= HURRY || old >= HURRY) && (v.0 - heading.0).hypot(v.1 - heading.1) > old.max(HURRY) * 0.15).then(|| if now < HURRY { (0.0, 0.0) } else { v })
}

/// 改一格时，周围多远以内的矿要放出来：炸开一次也够不着外面。
const REACH: i32 = 9;

/// 这一格周围 REACH 格碰到哪些列的哪些区段（按列里的下标的位）。
pub fn opened(h: LevelHeight, [x, y, z]: [i32; 3], mut f: impl FnMut((i32, i32), u128)) {
    let m = h.mask(y - REACH, y + REACH);
    for cz in (z - REACH) >> 4..=(z + REACH) >> 4 {
        for cx in (x - REACH) >> 4..=(x + REACH) >> 4 {
            f((cx, cz), m);
        }
    }
}

/// 有还没放矿的才复制这一列。
fn unearth(t: &Terrain, col: &mut Arc<Column>, (cx, cz): (i32, i32), which: u128) -> u128 {
    let any = col.tops.is_some() && col.sections.iter().enumerate().any(|(i, s)| which >> i & 1 != 0 && crate::terrain_gen::buried(s));
    if any { t.unearth(Arc::make_mut(col), cx, cz, which) } else { 0 }
}

/// 后台生成一列。`first` = 这一列以前没生成过：连它里面的结构一起算。
fn generate(t: &Terrain, key: (i32, i32), open: u128, first: bool) -> Done {
    let col = t.column(key.0, key.1, open);
    let baked = if first && col.is_some() { t.structures(key.0, key.1) } else { None };
    // 在后台算好：起点没在缓存里时要算一片，不能让走刻的线程等
    let boxes = if col.is_some() { t.spawn_boxes(key.0, key.1) } else { Vec::new() };
    Done::Gen(key.0, key.1, col, baked, boxes)
}

impl Columns for ChunkStore {
    fn reserved_tickets(&self) -> Vec<(i32, i32)> {
        if self.reserved.0.is_empty() {
            return Vec::new();
        }
        let mut keys: Vec<_> = self.forced.iter().copied().filter(|&k| self.reserved.contains(k)).collect();
        keys.sort_unstable();
        keys
    }

    fn reserved_center(&self, key: (i32, i32)) -> bool {
        self.reserved.contains(key)
    }

    fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        ChunkStore::column(self, cx, cz)
    }

    fn light_neighbor(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.column(cx, cz).or_else(|| {
            (self.reserved.contains((cx, cz)) || self.dimension != crate::dimension::overworld())
                .then(|| self.reserved_column((cx, cz)).1)
        })
    }
}

impl ChunkStore {
    /// 开世界时划出一片不生成地形的区块，两端都算。只有强制加载才拿到这一列。
    pub fn reserve(&mut self, from: (i32, i32), to: (i32, i32)) {
        self.reserved.add(from, to);
        self.generated.forget_area(from, to);
        // 已派出去的生成任务收回来时也要丢掉。
        let old = self.cols.keys().copied().filter(|&k| self.reserved.contains(k)).collect();
        self.unload(old);
    }

    /// 空列做底，只放读档或玩家写过的格子。预览也不能问地形生成器。
    fn reserved_column(&self, key: (i32, i32)) -> (Arc<Column>, Arc<Column>) {
        let base = Arc::new(Column::with_height(self.height));
        let mut col = base.clone();
        if let Some(edits) = self.edits.get(&key) {
            for (&k, &id) in edits.iter() {
                let (x, y, z) = uncell(k);
                Arc::make_mut(&mut col).set(x, y, z, id);
            }
        }
        (base, col)
    }

    pub fn dimension(&self) -> Identifier {
        self.dimension
    }

    /// 增加一个没有玩家的世界。生成线程池共用，收结果的队列、光照和列各自一份。
    pub fn add_dimension(&mut self, id: Identifier, terrain: Arc<Terrain>) -> &mut ChunkStore {
        let mut store = Self::new(terrain, self.view, self.pools.clone());
        store.dimension = id;
        let lights = crate::lights::Lights::for_tickets(store.height, self.pools.clone()).with_skylight(store.terrain.stem().dimension.has_skylight);
        self.others.push((store, lights));
        &mut self.others.last_mut().unwrap().0
    }

    pub fn turn_to(&mut self, to: Identifier, lights: &mut crate::lights::Lights) -> bool {
        if self.dimension == to {
            return true;
        }
        let Some(k) = self.others.iter().position(|(s, _)| s.dimension == to) else { return false };
        let mut others = std::mem::take(&mut self.others);
        let (store, light) = &mut others[k];
        std::mem::swap(self, store);
        std::mem::swap(lights, light);
        self.others = others;
        true
    }

    pub fn new(terrain: Arc<Terrain>, view: i32, pools: Arc<jobs::Pools>) -> Self {
        let (tx, rx) = channel();
        Self {
            height: terrain.height(),
            dimension: crate::dimension::overworld(),
            reserved: Reserved::default(),
            keep_base_edits: false,
            others: Vec::new(),
            terrain,
            view,
            centers: Vec::new(),
            crowd: (0, 0),
            offsets: offsets(view),
            cols: Default::default(),
            forced: Default::default(),
            gen_inflight: 0,
            gen_limit: pools.background_threads * 12 + pools.fast_threads * 4,
            tx,
            rx: Mutex::new(rx),
            pools,
            edits: HashMap::new(),
            open: Default::default(),
            rev: 0,
            out: Vec::new(),
            dirty_regions: Default::default(),
            generated: Default::default(),
            top_changes: Vec::new(),
            touched: Default::default(),
            changed: Default::default(),
            tops: Vec::new(),
            tops_inflight: 0,
            tops_at: None,
            spawned: Vec::new(),
            block_data: Vec::new(),
            receives: false,
            told: false,
            known: Known::default(),
        }
    }

    /// 改过的列现在的全部改动，地图用（[`Self::told`]）。
    pub fn accept_edits(&mut self, edits: Vec<((i32, i32), Arc<ColumnEdits>)>) {
        self.touched.extend(edits.iter().map(|e| e.0));
        self.edits.extend(edits);
    }

    /// 服务器说的变化照着放进来（[`Self::receives`]）。
    pub fn accept(&mut self, change: &Change) {
        match change {
            Change::Load(k, col) => {
                self.cols.insert(*k, Col { data: Some(col.clone()), ..Default::default() });
                if !self.told {
                    self.touched.insert(*k);
                }
            }
            Change::Unload(k) => {
                self.cols.remove(k);
            }
            Change::Blocks { cols, blocks, .. } => {
                for (k, col) in cols {
                    let Some(s) = self.cols.get_mut(k) else { continue };
                    s.data = Some(col.clone());
                    s.growing.take();
                    s.roof.take();
                    if !self.told {
                        self.touched.insert(*k);
                    }
                }
                self.changed.extend(blocks.iter().map(|([x, y, z], _)| [x >> 4, y >> 4, z >> 4]));
                self.changed_here(blocks);
            }
        }
    }

    /// 服务器说的这一列的气候；自己的地形算不出来。
    pub fn set_climate(&mut self, key: (i32, i32), climate: crate::climate::Climate) {
        if let Some(s) = self.cols.get(&key) {
            *s.climate.lock().expect("只是存一下") = Some((self.terrain.biome_version(), climate));
        }
    }

    pub fn view(&self) -> i32 {
        self.view
    }

    /// 第一个加载中心（单人是本人）在哪一列。
    pub fn center(&self) -> Option<(i32, i32)> {
        self.centers.first().map(|f| f.col)
    }

    /// 运行中改视距：多的卸掉，少的接着补。
    pub fn set_view(&mut self, view: i32) {
        if view != self.view {
            self.view = view;
            self.offsets = offsets(view);
            for f in &mut self.centers {
                f.order = route(&self.offsets, f.heading, view);
                f.done = 0;
            }
            self.unload_far();
            self.tell_crowd();
        }
    }

    pub fn terrain(&self) -> &Arc<Terrain> {
        &self.terrain
    }

    pub fn pools(&self) -> &Arc<jobs::Pools> {
        &self.pools
    }

    /// 世界从哪一层到哪一层。
    #[inline]
    pub fn height(&self) -> LevelHeight {
        self.height
    }

    pub fn edits(&self) -> &HashMap<(i32, i32), Arc<ColumnEdits>> {
        &self.edits
    }

    /// 原生容器只有内容变了，状态没变。把状态补进区域，读档时才能把内容装回正确的方块。
    pub fn retain_container(&mut self, [x, y, z]: [i32; 3], original: Option<BlockId>) {
        let col = (x >> 4, z >> 4);
        let k = cell(x, y, z);
        if !self.height.contains(y) || self.edits.get(&col).is_some_and(|e| e.contains_key(&k)) {
            return;
        }
        if let Some(id) = self.block(x, y, z).or(original).filter(|&id| id != AIR) {
            Arc::make_mut(self.edits.entry(col).or_default()).insert(k, id);
            self.dirty_regions.insert((col.0 >> 5, col.1 >> 5));
        }
    }

    /// 读档：放进改动（必须在第一次 update 之前）。
    pub fn load_edits(&mut self, edits: HashMap<(i32, i32), Arc<ColumnEdits>>) {
        self.tops = edits.keys().copied().collect();
        let h = self.height();
        for (&(cx, cz), e) in &edits {
            for &k in e.keys() {
                let (x, y, z) = uncell(k);
                opened(h, [cx * 16 + x as i32, y, cz * 16 + z as i32], |c, m| *self.open.entry(c).or_default() |= m);
            }
        }
        self.edits = edits;
    }

    /// 算出远景要用的地表变化：只管 reach 格以内的，后台一批一批做。
    pub fn far_tops(&mut self, reach: i32) {
        if self.tops.is_empty() || self.tops_inflight > 0 || self.tops_at.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.tops_at = Some(Instant::now() + RETRY);
        let r = (reach >> 4) as i64;
        let near = |c: &(i32, i32)| self.centers.iter().any(|f| ((c.0 - f.col.0) as i64).pow(2) + ((c.1 - f.col.1) as i64).pow(2) <= r * r);
        let mut batch = Vec::new();
        self.tops.retain(|c| {
            let take = batch.len() < 256 && near(c);
            if take {
                batch.push(*c);
            }
            !take
        });
        for (cx, cz) in batch {
            let Some(e) = self.edits.get(&(cx, cz)).cloned() else { continue };
            self.tops_inflight += 1;
            let (tx, t) = (self.tx.clone(), self.terrain.clone());
            self.pools.background.spawn(move || {
                let r = t.column(cx, cz, 0).map(|c| {
                    let mut col = (*c).clone();
                    let mut at = HashSet::new();
                    for (&k, &id) in e.iter() {
                        let (x, y, z) = uncell(k);
                        col.set(x, y, z, id);
                        at.insert((x, z));
                    }
                    let out = at.into_iter().map(|(x, z)| {
                        let (y, id) = col.top(x, z);
                        (cx * 16 + x as i32, cz * 16 + z as i32, y, id)
                    });
                    out.collect()
                });
                let _ = tx.send(Done::Tops(cx, cz, r));
            });
        }
    }

    /// 在哪个中心的 r 列以内。中心可能相距很远，平方用 i64 算。
    fn in_view(&self, c: (i32, i32), r: i32) -> bool {
        self.centers.iter().any(|f| {
            let (dx, dz) = (c.0 as i64 - f.col.0 as i64, c.1 as i64 - f.col.1 as i64);
            dx * dx + dz * dz <= (r as i64).pow(2)
        })
    }

    /// 每帧调用一次。`center` 是中心所在的列坐标，speed = 水平速度（格/秒）。
    pub fn update(&mut self, center: (i32, i32), speed: (f64, f64)) {
        self.update_all(&[Center { col: center, speed }]);
    }

    /// 同 [`Self::update`]，围着几个中心加载；离谁都远了的才卸。同一个人每次排在同一个位置，
    /// 前面有人走了、后面的往前挪也只是重排一次先后。
    pub fn update_all(&mut self, centers: &[Center]) {
        profile::zone!("stream_update");
        let mut moved = centers.len() != self.centers.len();
        // 走开的、走了的中心原来在哪
        let mut left: Vec<(i32, i32)> = self.centers.iter().skip(centers.len()).map(|f| f.col).collect();
        left.extend(self.centers.iter().zip(centers).filter(|(f, c)| f.col != c.col).map(|(f, _)| f.col));
        self.centers.truncate(centers.len());
        for (i, c) in centers.iter().enumerate() {
            if i == self.centers.len() {
                self.centers.push(Focus { col: c.col, order: self.offsets.clone(), done: 0, heading: (0.0, 0.0) });
            }
            let f = &mut self.centers[i];
            if let Some(h) = turn(f.heading, c.speed) {
                f.heading = h;
                f.order = route(&self.offsets, h, self.view);
                f.done = 0;
            }
            if f.col != c.col {
                moved = true;
                f.done = 0;
            }
            f.col = c.col;
        }
        if moved {
            self.unload_around(&left);
            self.tell_crowd();
        }

        let mut forced: Vec<_> = self.forced.iter().copied().collect();
        forced.sort_unstable();
        let secondary = self.dimension != crate::dimension::overworld() && !self.receives;
        // 无玩家的维度只生成有票的列。并行生成，按坐标收齐再开始这一刻。
        let mut batches = forced[..if secondary { forced.len() } else { 0 }].chunks(self.gen_limit.max(1));
        let mut ready = Vec::new().into_iter();
        loop {
            let done = if let Some(done) = ready.next() {
                done
            } else if let Some(batch) = batches.next() {
                ready = self.prepare_forced(batch).into_iter();
                continue;
            } else if let Ok(done) = self.rx.get_mut().expect("只有一条线程收").try_recv() {
                done
            } else {
                break;
            };
            match done {
                Done::Gen(x, z, col, baked, boxes) => {
                    self.gen_inflight -= 1;
                    if self.reserved.contains((x, z)) {
                        continue;
                    }
                    // 第一次生成的列：结构造成的差别并进改动（openspec 变更 terrain-structures，design.md D1）
                    if col.is_some()
                        && self.cols.contains_key(&(x, z))
                        && self.generated.index_of((x, z)).is_none()
                        && let Some(b) = baked
                    {
                        self.bake((x, z), b);
                    }
                    if let Some(s) = self.cols.get_mut(&(x, z)) {
                        s.gen_pending = false;
                        let Some(mut col) = col else {
                            s.retry = Some(Instant::now() + RETRY);
                            continue;
                        };
                        self.generated.mark((x, z));
                        s.spawn_boxes = boxes;
                        // 生成的时候旁边又挖开了
                        if let Some(&m) = self.open.get(&(x, z)) {
                            unearth(&self.terrain, &mut col, (x, z), m);
                        }
                        s.base = Some(col.clone());
                        if let Some(e) = self.edits.get(&(x, z)) {
                            for (&k, &id) in e.iter() {
                                let (x, y, z) = uncell(k);
                                Arc::make_mut(&mut col).set(x, y, z, id);
                            }
                        }
                        s.data = Some(col.clone());
                        s.growing.take();
                        s.roof.take();
                        self.out.push(Change::Load((x, z), col));
                    }
                }
                Done::Tops(x, z, tops) => {
                    self.tops_inflight -= 1;
                    match tops {
                        // 算的时候又改了：手里有这一列就以它为准
                        Some(v) => self.top_changes.extend(v.into_iter().map(|(bx, bz, y, id)| match self.cols.get(&(x, z)).and_then(|s| s.data.as_ref()) {
                            Some(d) => {
                                let (y, id) = d.top((bx & 15) as usize, (bz & 15) as usize);
                                (bx, bz, y, id)
                            }
                            None => (bx, bz, y, id),
                        })),
                        None => self.tops.push((x, z)),
                    }
                }
                Done::Known(c, serial, edits) => self.compared(c, serial, edits),
            }
        }
        if self.receives {
            return;
        }

        // 按距离补生成：范围 view+2（给边缘列当邻居）。几个中心轮着各补一列。
        let now = Instant::now();
        for f in &mut self.centers {
            let has = |&(dx, dz): &(i32, i32)| {
                let key = (f.col.0 + dx, f.col.1 + dz);
                self.reserved.contains(key) || self.cols.get(&key).is_some_and(|s| s.data.is_some())
            };
            f.done += f.order[f.done..].iter().take_while(|o| has(o)).count();
        }
        let first = self.centers.iter().map(|f| f.done).min().unwrap_or(0);
        let longest = self.centers.iter().map(|f| f.order.len()).max().unwrap_or(0);
        'fill: for i in first..longest {
            for k in 0..self.centers.len() {
                if self.gen_inflight >= self.gen_limit {
                    break 'fill;
                }
                let f = &self.centers[k];
                if i < f.done {
                    continue;
                }
                if let Some(&(dx, dz)) = f.order.get(i) {
                    let key = (f.col.0 + dx, f.col.1 + dz);
                    if !self.reserved.contains(key) {
                        self.generate(key, now);
                    }
                }
            }
        }
        // 强制加载的列
        for key in forced {
            if self.reserved.contains(key) {
                if !self.cols.contains_key(&key) {
                    let (base, col) = self.reserved_column(key);
                    self.cols.insert(key, Col { base: Some(base), data: Some(col.clone()), ..Col::default() });
                    self.out.push(Change::Load(key, col));
                }
            } else if !secondary && self.gen_inflight < self.gen_limit {
                self.generate(key, now);
            }
        }
    }

    /// 告诉生成器现在在几处加载：聚在一起的几个人算一处。变了才说。
    fn tell_crowd(&mut self) {
        if self.receives {
            return;
        }
        let radius = self.view + 2;
        let mut places: Vec<(i32, i32)> = self.centers.iter().map(|f| (f.col.0.div_euclid(radius), f.col.1.div_euclid(radius))).collect();
        places.sort_unstable();
        places.dedup();
        let crowd = (places.len(), radius);
        if self.crowd != crowd {
            self.crowd = crowd;
            self.terrain.crowd(crowd.0, crowd.1);
        }
    }

    fn prepare_forced(&mut self, forced: &[(i32, i32)]) -> Vec<Done> {
        let now = Instant::now();
        let mut jobs = Vec::new();
        for &key in forced {
            if self.reserved.contains(key) {
                continue;
            }
            let state = self.cols.entry(key).or_default();
            if state.data.is_some() || state.gen_pending || state.retry.is_some_and(|t| now < t) {
                continue;
            }
            state.gen_pending = true;
            jobs.push((key, self.open.get(&key).copied().unwrap_or(0), self.generated.index_of(key).is_none(), None));
        }
        if jobs.is_empty() {
            return Vec::new();
        }
        self.gen_inflight += jobs.len();
        let terrain = &self.terrain;
        self.pools.background.scope(|scope| {
            for (key, open, first, result) in &mut jobs {
                scope.spawn(move |_| *result = Some(generate(terrain, *key, *open, *first)));
            }
        });
        jobs.into_iter().filter_map(|job| job.3).collect()
    }

    /// 这一列还没有数据、也没在生成，就派一个生成任务。
    fn generate(&mut self, key: (i32, i32), now: Instant) {
        let state = self.cols.entry(key).or_default();
        if state.data.is_some() || state.gen_pending || state.retry.is_some_and(|t| now < t) {
            return;
        }
        state.gen_pending = true;
        self.gen_inflight += 1;
        let (tx, terrain, open) = (self.tx.clone(), self.terrain.clone(), self.open.get(&key).copied().unwrap_or(0));
        let first = self.generated.index_of(key).is_none();
        self.pools.background.spawn(move || {
            let _ = tx.send(generate(&terrain, key, open, first));
        });
    }

    /// 这一格改了：周围碰到的区段算挖开了，已经加载的列把矿放出来。放了矿的列记进 `cols`。
    fn open_at(&mut self, p: [i32; 3], cols: &mut Vec<(i32, i32)>) -> bool {
        let h = self.height();
        let mut any = false;
        opened(h, p, |c, m| {
            let o = self.open.entry(c).or_default();
            let new = m & !*o;
            *o |= m;
            if new != 0
                && let Some(s) = self.cols.get_mut(&c)
                && let (Some(data), Some(base)) = (&mut s.data, &mut s.base)
            {
                let done = unearth(&self.terrain, data, c, new);
                if done != 0 {
                    any = true;
                    s.growing.take();
                    let b = Arc::make_mut(base);
                    for i in (0..SECTIONS_PER_COLUMN).filter(|i| done >> i & 1 != 0) {
                        b.sections[i] = data.sections[i].clone();
                        self.changed.insert([c.0, h.section_y(i), c.1]);
                    }
                    if !cols.contains(&c) {
                        cols.push(c);
                    }
                }
            }
        });
        any
    }

    /// 一列第一次生成：结构造成的差别并进这一列的改动，已有的改动不动；结构带的生物排进 [`Self::spawned`]，
    /// 方块实体的数据排进 [`Self::block_data`]（openspec 变更 terrain-structures，design.md D1、D7）。这一列自己的数据随后由 [`Change::Load`] 送出去，
    /// 这里只送被挖开、放了矿的邻居。
    fn bake(&mut self, key: (i32, i32), b: crate::generator::Baked) {
        if !b.blocks.is_empty() {
            let e = Arc::make_mut(self.edits.entry(key).or_default());
            let mut added = Vec::new();
            for (k, id) in b.blocks {
                if let std::collections::hash_map::Entry::Vacant(v) = e.entry(k) {
                    v.insert(id);
                    added.push(k);
                }
            }
            // 玩家改过的格子没写，那里的数据也不要
            if !b.entities.is_empty() {
                let cell = |d: &crate::generator::BlockData| crate::height::cell(d.pos[0] & 15, d.pos[1], d.pos[2] & 15);
                // 写了的格子可能几千个，有数据的只有几个：只记后一种
                let wanted: HashSet<u32> = b.entities.iter().map(cell).collect();
                let written: HashSet<u32> = added.iter().copied().filter(|k| wanted.contains(k)).collect();
                self.block_data.extend(b.entities.into_iter().filter(|d| written.contains(&cell(d))));
            }
            let mut cols = Vec::new();
            for k in added {
                let (x, y, z) = uncell(k);
                self.open_at([key.0 * 16 + x as i32, y, key.1 * 16 + z as i32], &mut cols);
            }
            if !cols.is_empty() {
                self.push_blocks(cols, Vec::new(), Vec::new());
            }
            self.dirty_regions.insert((key.0 >> 5, key.1 >> 5));
            self.touched.insert(key);
            // 走远以后远景里也要看得见
            self.tops.push(key);
        }
        // 没有生成记录的世界不知道哪些列是第一次生成，生物会一遍一遍地放：不放
        if self.generated.tracking() {
            self.spawned.extend(b.mobs);
        }
    }

    /// 往 [`Self::out`] 里放一条 [`Change::Blocks`]，带上这些列现在的数据。
    fn push_blocks(&mut self, cols: Vec<(i32, i32)>, blocks: Vec<([i32; 3], BlockId)>, relight: Vec<[i32; 3]>) {
        let cols = cols.into_iter().filter_map(|k| Some((k, self.cols.get(&k)?.data.clone()?))).collect();
        self.out.push(Change::Blocks { rev: self.rev, cols, blocks, relight });
    }

    /// 改一个方块，返回是否真的改了。
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: BlockId) -> bool {
        self.set_blocks(&[([x, y, z], id)])
    }

    /// 一次改一批方块（门、双高植物、连带变形的邻居）。返回是否真的改了；改了的话往 [`Self::out`] 里放一条
    /// [`Change::Blocks`]。
    pub fn set_blocks(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        profile::zone!("set_blocks");
        if self.receives {
            return false;
        }
        let (mut blocks, mut relight) = (Vec::new(), Vec::new());
        let mut deferred = false;
        let mut cols: Vec<(i32, i32)> = Vec::new();
        let h = self.height();
        for &([x, y, z], id) in list {
            if !h.contains(y) {
                continue;
            }
            let key = (x >> 4, z >> 4);
            let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
            let bared = self.open_at([x, y, z], &mut cols);
            // 无玩家的维度也会收到世界事件。未加载列上的写入随区域存盘，生成时再覆盖地形。
            if self.dimension != crate::dimension::overworld() && !self.cols.get(&key).is_some_and(|s| s.data.is_some()) {
                let edits = Arc::make_mut(self.edits.entry(key).or_default());
                if edits.insert(cell(x, y, z), id) != Some(id) {
                    self.dirty_regions.insert((key.0 >> 5, key.1 >> 5));
                    // 要把空的生成记录也写出去，否则重开时会把未生成的列当旧列。
                    self.generated.dirty |= self.generated.tracking() && self.generated.index_of(key).is_none();
                    relight.push([x, y, z]);
                    deferred = true;
                }
                continue;
            }
            let Some(col) = self.cols.get_mut(&key) else { continue };
            let Some(data) = col.data.as_mut() else { continue };
            let was = data.get(lx, y, lz);
            if was == id {
                continue;
            }
            let Some(i) = h.index(y >> 4) else { continue };
            let buried = crate::terrain_gen::buried(&data.sections[i]);
            Arc::make_mut(data).set(lx, y, lz, id);
            if let Some(g) = col.growing.get_mut() {
                // 埋着的那些没逐格看过
                if buried { g.rescan(i, &data.sections[i]) } else { g.set(i, idx(lx, (y & 15) as usize, lz), id) }
            }
            col.roof.take();
            let top = data.top(lx, lz);
            // 改回原样的格子不用记。
            let k = cell(x, y, z);
            let e = Arc::make_mut(self.edits.entry(key).or_default());
            if !self.keep_base_edits && col.base.as_ref().is_some_and(|b| b.get(lx, y, lz) == id) {
                e.remove(&k);
            } else {
                e.insert(k, id);
            }
            self.dirty_regions.insert((key.0 >> 5, key.1 >> 5));
            self.top_changes.push((x, z, top.0, top.1));
            self.touched.insert(key);
            self.changed.insert([key.0, y >> 4, key.1]);
            blocks.push(([x, y, z], id));
            // 顺带露出来的矿也可能发光
            if bared || crate::light::differs(was, id) {
                relight.push([x, y, z]);
            }
            if !cols.contains(&key) {
                cols.push(key);
            }
        }
        if blocks.is_empty() && cols.is_empty() && !deferred {
            return false;
        }
        let hit = !blocks.is_empty() || deferred;
        if hit {
            self.rev += 1;
        }
        self.push_blocks(cols, blocks, relight);
        hit
    }

    /// 换一批强制加载的列；不再强制、又在视距外的卸掉。
    pub fn set_forced(&mut self, forced: HashSet<(i32, i32)>) {
        if forced != self.forced {
            self.forced = forced;
            self.unload_far();
        }
    }

    fn unload_far(&mut self) {
        if self.receives {
            return;
        }
        let far: Vec<(i32, i32)> = self.cols.keys().copied().filter(|&k| self.too_far(k)).collect();
        self.unload(far);
    }

    /// 离谁都远了，也不是强制加载的。
    fn too_far(&self, k: (i32, i32)) -> bool {
        (self.reserved.contains(k) || !self.in_view(k, self.view + 4)) && !self.forced.contains(&k)
    }

    /// 同 [`Self::unload_far`]，只看这几处周围：视距和强制加载的没变时，别处没有要卸的。把全部的列和全部的中心都比一遍，
    /// 人多时每刻都要好几毫秒（openspec 变更 spread-load）。
    fn unload_around(&mut self, left: &[(i32, i32)]) {
        if self.receives {
            return;
        }
        let r = self.view + 4;
        for &(cx, cz) in left {
            let around = (-r..=r).flat_map(|z| (-r..=r).map(move |x| (cx + x, cz + z)));
            let far: Vec<(i32, i32)> = around.filter(|k| self.cols.contains_key(k) && self.too_far(*k)).collect();
            self.unload(far);
        }
    }

    fn unload(&mut self, far: Vec<(i32, i32)>) {
        for k in far {
            // 在途的生成结果回来时找不到这一列，会被丢弃；计数在收结果时照常减。
            let s = self.cols.remove(&k).unwrap();
            if s.data.is_some() {
                self.out.push(Change::Unload(k));
            }
        }
    }

    /// 世界坐标取方块；次维度尚未加载时也能读回处理器先前写过的格子。
    #[inline]
    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        let key = (x >> 4, z >> 4);
        if let Some(c) = self.cols.get(&key).and_then(|s| s.data.as_ref()) {
            return Some(c.get((x & 15) as usize, y, (z & 15) as usize));
        }
        if self.dimension == crate::dimension::overworld() || !self.height.contains(y) {
            return None;
        }
        self.edits.get(&key)?.get(&cell(x, y, z)).copied()
    }

    /// 一列的方块（带玩家改动和挖开后露出来的矿）。None = 还没加载（不是空气）。给物理线程读地形用。
    pub fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.cols.get(&(cx, cz)).and_then(|s| s.data.clone())
    }

    /// 这一列是不是用现在这组地物生成的：拿到同一个种子的人自己生成，得到的一样。
    pub fn is_current(&self, c: (i32, i32)) -> bool {
        // 划区只在服务器上登记，客户端照种子生成不出这列，得发整列。
        !self.reserved.contains(c) && self.generated.is_current(c)
    }

    /// 有数据的全部列。
    pub fn columns(&self) -> impl Iterator<Item = ((i32, i32), &Arc<Column>)> {
        self.cols.iter().filter_map(|(k, s)| Some((*k, s.data.as_ref()?)))
    }

    /// 同 [`Self::column`]，没加载就当场生成一份（带第一次生成时的结构和玩家的改动），不记下来，世界不变。
    pub fn peek(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        let key = (cx, cz);
        if let Some(c) = self.column(cx, cz) {
            return Some(c);
        }
        if self.receives {
            return None;
        }
        if self.reserved.contains(key) {
            return Some(self.reserved_column(key).1);
        }
        let first = self.generated.index_of(key).is_none();
        let Done::Gen(_, _, col, baked, _) = generate(&self.terrain, key, self.open.get(&key).copied().unwrap_or(0), first) else { return None };
        let mut col = col?;
        let mut put = |k: u32, id: BlockId| {
            let (x, y, z) = uncell(k);
            Arc::make_mut(&mut col).set(x, y, z, id);
        };
        baked.into_iter().flat_map(|b| b.blocks).for_each(|(k, id)| put(k, id));
        self.edits.get(&key).into_iter().flat_map(|e| e.iter()).for_each(|(&k, &id)| put(k, id));
        Some(col)    }

    pub fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.cols.get(&(x >> 4, z >> 4)).is_some_and(|s| s.data.is_some())
    }

    /// 玩家在这一列里动过的最高的方块（没动过 = 世界最低一层）。
    pub fn edit_top(&self, x: i32, z: i32) -> i32 {
        self.edits.get(&(x >> 4, z >> 4)).and_then(|e| e.keys().map(|&k| uncell(k).1).max()).unwrap_or(self.height().min_y())
    }

    /// 这一格从天上往下数，第一个挡东西的方块（或水面）上面一格的 y（Heightmap MOTION_BLOCKING）。整列都不挡 = 世界最低
    /// 一层；没加载 = 世界顶。
    pub fn roof(&self, x: i32, z: i32) -> i32 {
        let h = self.height();
        let Some(s) = self.cols.get(&(x >> 4, z >> 4)) else { return h.end() };
        let Some(d) = &s.data else { return h.end() };
        let t = s.roof.get_or_init(|| {
            let r = blocks::reg();
            let stops = |id: BlockId| id != AIR && (r.state(id).flag(blocks::flag::BLOCKS_MOTION) || r.state(id).fluid != 0);
            // 还没找到的先放一个哪个世界都到不了的低处
            const NONE: i16 = i16::MIN;
            let mut t = Box::new([NONE; 256]);
            let mut left = 256;
            for (i, b) in d.sections.iter().enumerate().rev() {
                let Some(b) = b else { continue };
                for y in (0..16).rev() {
                    for (k, t) in t.iter_mut().enumerate() {
                        if *t == NONE && stops(b[idx(k & 15, y, k >> 4)]) {
                            *t = (h.section_y(i) * 16 + y as i32 + 1) as i16;
                            left -= 1;
                        }
                    }
                    if left == 0 {
                        return t;
                    }
                }
            }
            t.iter_mut().filter(|t| **t == NONE).for_each(|t| *t = h.min_y() as i16);
            t
        });
        t[((z & 15) << 4 | x & 15) as usize] as i32
    }

    pub fn nests(&self, cx: i32, cz: i32) -> Vec<glam::IVec3> {
        self.terrain.nests(cx, cz)
    }

    /// 这一列的生物群系标签（terrain_gen::biome）。
    pub fn biomes(&self, x: i32, z: i32) -> Option<u16> {
        self.terrain.biomes(x, z)
    }

    /// 这一格的群系。None = 这个世界按气候带，没有群系。
    pub fn biome_at(&self, p: glam::IVec3) -> Option<levelgen::BiomeKey> {
        self.terrain.biome(p.x, p.y, p.z)
    }

    pub fn biome_data(&self) -> Option<&Arc<crate::biome::Biomes>> {
        self.terrain.biome_data()
    }

    /// 碰到这一列、会换掉生成名单的结构；没加载的列是空的。
    pub fn spawn_boxes(&self, cx: i32, cz: i32) -> &[crate::biome::SpawnBox] {
        self.cols.get(&(cx, cz)).map_or(&[], |s| &s.spawn_boxes)
    }

    /// 这一格的群系是不是 `name`（群系名或 `#标签`）。None = 这个世界按气候带，没有群系。
    pub fn is_biome(&self, p: glam::IVec3, name: &str) -> Option<bool> {
        let data = self.terrain.biome_data()?;
        Some(data.is(self.terrain.biome(p.x, p.y, p.z)?, name))
    }

    pub fn climate(&self, x: i32, z: i32) -> crate::climate::Climate {
        let (cx, cz) = (x >> 4, z >> 4);
        match self.cols.get(&(cx, cz)) {
            Some(s) => {
                let version = self.terrain.biome_version();
                if let Some((v, c)) = *s.climate.lock().expect("只是存一下")
                    && v == version
                {
                    return c;
                }
                let c = self.terrain.climate(cx, cz);
                *s.climate.lock().expect("只是存一下") = Some((version, c));
                c
            }
            None => crate::climate::Climate::PLAINS,
        }
    }

    /// 这一列哪些区段里有会随机变化的方块（庄稼、草、树苗……），按列里的下标的位（[`LevelHeight::section_y`] 换成
    /// 区段 y）。没加载 = 0。
    pub fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.growing_cells(cx, cz).map_or(0, |g| g.mask)
    }

    /// 这一列哪些格子会随机变化。没加载是 None。
    pub fn growing_cells(&self, cx: i32, cz: i32) -> Option<&Growing> {
        let s = self.cols.get(&(cx, cz))?;
        let d = s.data.as_ref()?;
        Some(s.growing.get_or_init(|| Growing::of(d)))
    }
}
