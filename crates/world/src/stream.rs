//! 区块流式加载：慢的时候只按距离排优先级（不看朝向），保证视距内的区块全部生成、网格化；飞得快时先铺要经过的那一条。
//! 这样转身时身后的区块早就在显存里了。
//!
//! - 生成：background 池（小核）
//! - 网格化：fast 池（大核）
//! - 同时在途的任务有上限，每帧按“离玩家最近”补充，玩家移动后自动换优先级。

use crate::height::{cell, uncell};
use crate::terrain_gen::Terrain;
use crate::mesh::{Neighborhood, SectionMesh, mesh_column, mesh_section_of};
use crate::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// 一列里改过的方块：列内下标（x | z<<4 | y<<8）→ 方块。
pub type ColumnEdits = HashMap<u32, BlockId>;

pub enum Event {
    /// 新的或更新后的区段网格。
    Mesh(SectionMesh),
    /// 这个区段不再存在（重新网格化后变空）。
    Remove([i32; 3]),
    /// 这一列的网格全发完了。
    Ready([i32; 2]),
    /// 这一列卸载了：画面上还留着这些区段。渲染端等远景顶上再拿掉。
    Unload([i32; 2], Vec<i32>),
    /// 一列的光照（相机周围 16×16 列的范围内才算），见 light.rs。
    Light([i32; 2], Arc<crate::light::ColumnLight>),
}

/// 地形数据还在下载时，过多久再试。
pub const RETRY: Duration = Duration::from_millis(150);

/// 多近的列网格里带细节（列）。着色器画到 112 格（foliage.inc 的 DETAIL），多留两列。
const FINE: i32 = 9;

/// 光照窗口：以相机所在列为准，x、z 各取 [c-8, c+7]，共 16×16 列（和显卡上的环形 3D 贴图对应）。
pub const LIGHT_WINDOW: i32 = 16;

pub fn in_light_window(center: (i32, i32), c: (i32, i32)) -> bool {
    let h = LIGHT_WINDOW / 2;
    (c.0 - center.0) >= -h && (c.0 - center.0) < h && (c.1 - center.1) >= -h && (c.1 - center.1) < h
}

#[derive(Default)]
struct ColState {
    data: Option<Arc<Column>>,
    /// 没改过的样子（和 data 共用没动过的区段）。
    base: Option<Arc<Column>>,
    gen_pending: bool,
    /// 数据没下到，这时候再试。
    retry: Option<Instant>,
    mesh_pending: bool,
    meshed: bool,
    /// 网格里带不带近处细节。
    fine: bool,
    /// 网格的做法换了，要重做；做好以前留着旧的。
    stale: bool,
    light_pending: bool,
    lit: bool,
    /// 上次网格化产出的区段 y，用于卸载时通知渲染端。
    section_ys: Vec<i32>,
    /// 最近一次影响这一列（自己或周围 8 列被改）的改动序号；在途任务比它旧就作废重来。
    dirty: u64,
    /// 现在显卡上的光照是按哪次改动之后的数据算的。
    lit_epoch: u64,
    /// 同一份光照数据留一份给 CPU 查（实体、粒子、手的亮度）。
    light: Option<Arc<crate::light::ColumnLight>>,
    /// 哪些区段里有会随机长的方块（按位）；改过方块就重算。
    growing: std::cell::Cell<Option<u128>>,
    /// 每一格最上面那个挡东西的方块（或水面）上面一格的 y；改过方块就重算。
    roof: std::cell::OnceCell<Box<[i16; 256]>>,
    climate: std::cell::OnceCell<crate::climate::Climate>,
}

/// 一次改方块产出的网格，等相关列的光照也算好了再一起交给渲染端（不然会先看到没有光照/AO 的一帧）。
struct Held {
    epoch: u64,
    cols: Vec<(i32, i32)>,
    events: Vec<Event>,
    since: Instant,
}

enum Done {
    /// 生成好的一列；第一次生成的还带着它里面的结构。
    Gen(i32, i32, Option<Arc<Column>>, Option<crate::generator::Baked>),
    /// 远处改过的列：地表变化。
    Tops(i32, i32, Option<Vec<(i32, i32, i32, BlockId)>>),
    Mesh(i32, i32, u64, Vec<SectionMesh>),
    Light(i32, i32, u64, crate::light::ColumnLight),
}

pub struct Streamer {
    terrain: Arc<Terrain>,
    height: LevelHeight,
    pub view: i32,
    center: (i32, i32),
    /// 以 (0,0) 为中心、半径 view+2 以内按距离排好的偏移。
    offsets: Vec<(i32, i32)>,
    /// 现在补任务的先后：同 offsets，飞得快时先铺前方要经过的那一条，身后的先不管。
    order: Vec<(i32, i32)>,
    /// 相机速度（列/秒），order 是按它排的。
    heading: (f32, f32),
    cols: crate::fast::Map<(i32, i32), ColState>,
    /// 区块加载器强制加载的列：只要数据（方块实体照常走刻），不画、不卸。
    forced: std::collections::HashSet<(i32, i32)>,
    gen_inflight: usize,
    mesh_inflight: usize,
    light_inflight: usize,
    gen_limit: usize,
    mesh_limit: usize,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    pools: Arc<jobs::Pools>,
    pub events: Vec<Event>,
    /// 改方块产生的事件：渲染端要插到队首、本帧就传。
    pub urgent: Vec<Event>,
    /// 玩家改过的方块（列 → 列内下标 → 方块），列卸载后再生成时重新套上。M3 存档也从这里存。
    edits: HashMap<(i32, i32), Arc<ColumnEdits>>,
    /// 改过的地方周围 REACH 格碰到的区段（按位）：这些要把矿放出来。
    open: crate::fast::Map<(i32, i32), u128>,
    /// 上次存档之后改过的区域（32×32 列）。
    pub dirty_regions: std::collections::HashSet<(i32, i32)>,
    /// 哪些列生成过、那时有哪些地物；存档写进 `generated.json`（mod-worldgen design.md D6）。
    pub generated: crate::generated::Generated,
    /// 正在动的方块（箱盖、钟）：不进网格，由实体那边画。
    hidden: std::collections::HashSet<[i32; 3]>,
    epoch: u64,
    held: Vec<Held>,
    /// 改动后某一格的地表变了：(x, z, 最高方块 y, 方块)，给远景用。
    pub top_changes: Vec<(i32, i32, i32, BlockId)>,
    /// 改过的列，给地图用（每帧取走）。
    pub touched: std::collections::HashSet<(i32, i32)>,
    /// 改方块（含挖开后露出来的矿）改到的区段 [cx, sy, cz]，给物理用（每帧取走，没有船时也取）。
    /// 新生成、读进来、卸载的列不在这里：物理那边把 `column()` 返回 None 当"还没加载"。
    pub changed: std::collections::HashSet<[i32; 3]>,
    /// 读档后还没算地表变化的列；进了远景范围才算。
    tops: Vec<(i32, i32)>,
    tops_inflight: usize,
    tops_at: Option<Instant>,
    /// 刚生成的列里结构带的生物，等着生成（每帧取走）。
    pub spawned: Vec<crate::generator::Mob>,
}

/// 半径 view+2 以内的列偏移，按距离排好（网格化和光照要用到四周 8 列，所以多留两圈）。
fn offsets(view: i32) -> Vec<(i32, i32)> {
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
const HURRY: f32 = 2.5;

/// 按“多快要用到”排先后。v = 速度（列/秒）。
fn route(offsets: &[(i32, i32)], v: (f32, f32), view: i32) -> Vec<(i32, i32)> {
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
    Done::Gen(key.0, key.1, col, baked)
}

impl Streamer {
    pub fn new(terrain: Arc<Terrain>, view: i32, pools: Arc<jobs::Pools>) -> Self {
        let (tx, rx) = channel();
        Self {
            height: terrain.height(),
            terrain,
            view,
            center: (i32::MIN, i32::MIN),
            offsets: offsets(view),
            order: offsets(view),
            heading: (0.0, 0.0),
            cols: Default::default(),
            forced: Default::default(),
            gen_inflight: 0,
            mesh_inflight: 0,
            light_inflight: 0,
            gen_limit: pools.background_threads * 12 + pools.fast_threads * 4,
            mesh_limit: pools.fast_threads * 12,
            tx,
            rx,
            pools,
            events: Vec::new(),
            urgent: Vec::new(),
            edits: HashMap::new(),
            open: Default::default(),
            dirty_regions: Default::default(),
            generated: Default::default(),
            hidden: Default::default(),
            epoch: 0,
            held: Vec::new(),
            top_changes: Vec::new(),
            touched: Default::default(),
            changed: Default::default(),
            tops: Vec::new(),
            tops_inflight: 0,
            tops_at: None,
            spawned: Vec::new(),
        }
    }

    /// 运行中改视距：多的卸掉，少的接着补。
    pub fn set_view(&mut self, view: i32) {
        if view != self.view {
            self.view = view;
            self.offsets = offsets(view);
            self.order = route(&self.offsets, self.heading, view);
            self.unload_far();
        }
    }

    /// 网格的做法换了（[`crate::mesh::set_split`]）：做过的、正在做的都重来，近的先做。
    pub fn remesh(&mut self) {
        self.epoch += 1;
        for s in self.cols.values_mut() {
            s.stale = true;
            if s.mesh_pending {
                s.dirty = self.epoch;
            }
        }
    }

    pub fn terrain(&self) -> &Arc<Terrain> {
        &self.terrain
    }

    /// 世界从哪一层到哪一层。
    #[inline]
    pub fn height(&self) -> LevelHeight {
        self.height
    }

    pub fn edits(&self) -> &HashMap<(i32, i32), Arc<ColumnEdits>> {
        &self.edits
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
        let (cx, cz) = self.center;
        let r = (reach >> 4) as i64;
        let near = |c: &(i32, i32)| ((c.0 - cx) as i64).pow(2) + ((c.1 - cz) as i64).pow(2) <= r * r;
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
                    let mut at = std::collections::HashSet::new();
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

    fn in_view(&self, c: (i32, i32), r: i32) -> bool {
        let (dx, dz) = (c.0 - self.center.0, c.1 - self.center.1);
        dx * dx + dz * dz <= r * r
    }

    /// 每帧调用一次。`cam_col` 是相机所在的列坐标，speed = 水平速度（格/秒）。
    pub fn update(&mut self, cam_col: (i32, i32), speed: (f64, f64)) {
        profile::zone!("stream_update");
        let v = (speed.0 as f32 / 16.0, speed.1 as f32 / 16.0);
        let (now, old) = (v.0.hypot(v.1), self.heading.0.hypot(self.heading.1));
        if (now >= HURRY || old >= HURRY) && (v.0 - self.heading.0).hypot(v.1 - self.heading.1) > old.max(HURRY) * 0.15 {
            self.heading = if now < HURRY { (0.0, 0.0) } else { v };
            self.order = route(&self.offsets, self.heading, self.view);
        }
        if cam_col != self.center {
            self.center = cam_col;
            self.unload_far();
            // 离开光照窗口的列以后回来要重算。
            let c = self.center;
            for (k, s) in self.cols.iter_mut() {
                if !in_light_window(c, *k) {
                    s.lit = false;
                }
            }
        }

        // 收结果（不阻塞）。
        while let Ok(done) = self.rx.try_recv() {
            match done {
                Done::Gen(x, z, col, baked) => {
                    self.gen_inflight -= 1;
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
                        s.data = Some(col);
                        s.growing.set(None);
                        s.roof.take();
                    }
                }
                Done::Tops(x, z, tops) => {
                    self.tops_inflight -= 1;
                    match tops {
                        Some(v) => self.top_changes.extend(v),
                        None => self.tops.push((x, z)),
                    }
                }
                Done::Mesh(x, z, epoch, meshes) => {
                    self.mesh_inflight -= 1;
                    let Some(s) = self.cols.get_mut(&(x, z)) else { continue };
                    if !s.mesh_pending {
                        continue; // 网格化期间被卸载过
                    }
                    s.mesh_pending = false;
                    if epoch < s.dirty {
                        s.meshed = false; // 网格化期间方块被改了：重来
                        continue;
                    }
                    s.meshed = true;
                    let new_ys: Vec<i32> = meshes.iter().map(|m| m.pos[1]).collect();
                    for &y in &s.section_ys {
                        if !new_ys.contains(&y) {
                            self.events.push(Event::Remove([x, y, z]));
                        }
                    }
                    s.section_ys = new_ys;
                    self.events.extend(meshes.into_iter().map(Event::Mesh));
                    self.events.push(Event::Ready([x, z]));
                }
                Done::Light(x, z, epoch, light) => {
                    self.light_inflight -= 1;
                    let Some(s) = self.cols.get_mut(&(x, z)) else { continue };
                    if !s.light_pending {
                        continue;
                    }
                    s.light_pending = false;
                    if epoch < s.dirty {
                        s.lit = false; // 算的时候方块被改了：重算
                        continue;
                    }
                    if in_light_window(self.center, (x, z)) {
                        s.lit = true;
                        s.lit_epoch = epoch;
                        let light = Arc::new(light);
                        s.light = Some(light.clone());
                        let ev = Event::Light([x, z], light);
                        if epoch > 0 { self.urgent.push(ev) } else { self.events.push(ev) }
                    }
                }
            }
        }
        self.release_held(false);

        // 按距离补充任务：生成范围 view+2（给边缘列当邻居），网格化范围 view。
        let (cx, cz) = self.center;
        let now = Instant::now();
        for i in 0..self.order.len() {
            if self.gen_inflight >= self.gen_limit && self.mesh_inflight >= self.mesh_limit {
                break;
            }
            let (dx, dz) = self.order[i];
            let key = (cx + dx, cz + dz);
            let d2 = dx * dx + dz * dz;
            let state = self.cols.entry(key).or_default();
            if state.data.is_none() {
                if !state.gen_pending && self.gen_inflight < self.gen_limit && state.retry.is_none_or(|t| now >= t) {
                    state.gen_pending = true;
                    self.gen_inflight += 1;
                    let (tx, terrain, open) = (self.tx.clone(), self.terrain.clone(), self.open.get(&key).copied().unwrap_or(0));
                    let first = self.generated.index_of(key).is_none();
                    self.pools.background.spawn(move || {
                        let _ = tx.send(generate(&terrain, key, open, first));
                    });
                }
                continue;
            }
            // 光照：窗口内、还没算过。
            let want_light = !state.lit && !state.light_pending && in_light_window((cx, cz), key) && self.light_inflight < self.mesh_limit;
            if want_light && let Some(n) = self.neighborhood(key) {
                let state = self.cols.get_mut(&key).unwrap();
                state.light_pending = true;
                let epoch = state.dirty;
                self.light_inflight += 1;
                let tx = self.tx.clone();
                self.pools.fast.spawn(move || {
                    let _ = tx.send(Done::Light(key.0, key.1, epoch, crate::light::light_column(&n)));
                });
            }
            let state = self.cols.get_mut(&key).unwrap();
            // 细节只有近处画，远处的网格干脆不带：省下大半显存和上传。走近了重做，留点余量免得来回折腾
            let fine = d2 <= FINE * FINE || state.fine && d2 < (FINE + 3) * (FINE + 3);
            if state.meshed && state.fine == fine && !state.stale || state.mesh_pending || d2 > self.view * self.view || self.mesh_inflight >= self.mesh_limit {
                continue;
            }
            let Some(n) = self.visible(key) else { continue };
            let state = self.cols.get_mut(&key).unwrap();
            state.mesh_pending = true;
            state.fine = fine;
            state.stale = false;
            let epoch = state.dirty;
            self.mesh_inflight += 1;
            let tx = self.tx.clone();
            self.pools.fast.spawn(move || {
                let _ = tx.send(Done::Mesh(key.0, key.1, epoch, mesh_column(&n, key.0, key.1, fine)));
            });
        }
        // 强制加载的列：只生成数据
        let forced: Vec<(i32, i32)> = self.forced.iter().copied().collect();
        for key in forced {
            if self.gen_inflight >= self.gen_limit {
                break;
            }
            let state = self.cols.entry(key).or_default();
            if state.data.is_some() || state.gen_pending || state.retry.is_some_and(|t| now < t) {
                continue;
            }
            state.gen_pending = true;
            self.gen_inflight += 1;
            let (tx, terrain, open) = (self.tx.clone(), self.terrain.clone(), self.open.get(&key).copied().unwrap_or(0));
            let first = self.generated.index_of(key).is_none();
            self.pools.background.spawn(move || {
                let _ = tx.send(generate(&terrain, key, open, first));
            });
        }
    }

    /// 这一格改了：周围碰到的区段算挖开了，已经加载的列把矿放出来。
    fn open_at(&mut self, p: [i32; 3]) {
        let h = self.height();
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
                    let b = Arc::make_mut(base);
                    for i in (0..SECTIONS_PER_COLUMN).filter(|i| done >> i & 1 != 0) {
                        b.sections[i] = data.sections[i].clone();
                        self.changed.insert([c.0, h.section_y(i), c.1]);
                    }
                }
            }
        });
    }

    /// 一列第一次生成：结构造成的差别并进这一列的改动，已有的改动不动；结构带的生物排进 [`Self::spawned`]
    /// （openspec 变更 terrain-structures，design.md D1、D7）。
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
            for k in added {
                let (x, y, z) = uncell(k);
                self.open_at([key.0 * 16 + x as i32, y, key.1 * 16 + z as i32]);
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

    /// 改一个方块，返回是否真的改了。
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, id: BlockId) -> bool {
        self.set_blocks(&[([x, y, z], id)])
    }

    /// 一次改一批方块（门、双高植物、连带变形的邻居）。受影响的区段当场重新网格化；这一列和周围 8 列的光照
    /// 丢给大核重算，网格先扣着，等光照回来一起交给渲染端（最多等 100 ms）。返回是否真的改了。
    pub fn set_blocks(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        profile::zone!("set_blocks");
        let mut around = Vec::new();
        let mut todo: Vec<((i32, i32), i32)> = Vec::new();
        let h = self.height();
        for &([x, y, z], id) in list {
            if !h.contains(y) {
                continue;
            }
            let key = (x >> 4, z >> 4);
            let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
            self.open_at([x, y, z]);
            let Some(col) = self.cols.get_mut(&key) else { continue };
            let Some(data) = col.data.as_mut() else { continue };
            if data.get(lx, y, lz) == id {
                continue;
            }
            Arc::make_mut(data).set(lx, y, lz, id);
            col.growing.set(None);
            col.roof.take();
            let top = data.top(lx, lz);
            // 改回原样的格子不用记。
            let k = cell(x, y, z);
            let e = Arc::make_mut(self.edits.entry(key).or_default());
            if col.base.as_ref().is_some_and(|b| b.get(lx, y, lz) == id) {
                e.remove(&k);
            } else {
                e.insert(k, id);
            }
            self.dirty_regions.insert((key.0 >> 5, key.1 >> 5));
            self.top_changes.push((x, z, top.0, top.1));
            self.touched.insert(key);
            self.changed.insert([key.0, y >> 4, key.1]);
            // 光最多传 15 格：自己和周围 8 列。
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let k = (key.0 + dx, key.1 + dz);
                    if !around.contains(&k) {
                        around.push(k);
                    }
                }
            }
            // 网格：方块所在区段，在区段边上的话连旁边那个也重建。
            let mut add = |x: i32, y: i32, z: i32| {
                let t = ((x >> 4, z >> 4), y >> 4);
                if h.contains(y) && !todo.contains(&t) {
                    todo.push(t);
                }
            };
            add(x, y, z);
            for d in blocks::DIR_VEC {
                add(x + d[0], y + d[1], z + d[2]);
            }
        }
        if todo.is_empty() {
            return false;
        }
        self.epoch += 1;
        let epoch = self.epoch;
        let mut wait = Vec::new();
        for k in around {
            if let Some(s) = self.cols.get_mut(&k) {
                s.dirty = epoch;
                if in_light_window(self.center, k) && s.data.is_some() {
                    s.lit = false;
                    wait.push(k);
                }
            }
        }
        for &k in &wait {
            self.spawn_light(k);
        }

        let events = self.remesh_all(todo);
        if wait.is_empty() {
            self.urgent.extend(events);
        } else {
            self.held.push(Held { epoch, cols: wait, events, since: Instant::now() });
        }
        true
    }

    /// 马上重建一批区段的网格。多的话（树倒了、爆炸）叫空着的后台线程一起做，这边自己也做，不干等。
    fn remesh_all(&mut self, todo: Vec<((i32, i32), i32)>) -> Vec<Event> {
        let mut cols: HashMap<(i32, i32), Option<Arc<Neighborhood>>> = HashMap::new();
        let mut jobs = Vec::new();
        for (k, sy) in todo {
            // 还没网格化的列：等它自己的整列网格化（dirty 已经让在途的旧结果作废）
            if !self.cols.get(&k).is_some_and(|s| s.meshed) {
                continue;
            }
            if let Some(n) = cols.entry(k).or_insert_with(|| self.visible(k).map(Arc::new)) {
                jobs.push((n.clone(), k, sy, self.cols[&k].fine));
            }
        }
        let total = jobs.len();
        let work = Arc::new((jobs, std::sync::atomic::AtomicUsize::new(0)));
        let run = |w: &(Vec<(Arc<Neighborhood>, (i32, i32), i32, bool)>, std::sync::atomic::AtomicUsize)| {
            let i = w.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            w.0.get(i).map(|(n, k, sy, fine)| (*k, *sy, mesh_section_of(n, k.0, *sy, k.1, *fine)))
        };
        let (tx, rx) = std::sync::mpsc::channel();
        for _ in 1..total.min(8) {
            let (w, tx) = (work.clone(), tx.clone());
            self.pools.fast.spawn(move || {
                while let Some(r) = run(&w) {
                    let _ = tx.send(r);
                }
            });
        }
        while let Some(r) = run(&work) {
            let _ = tx.send(r);
        }
        drop(tx);
        rx.into_iter().take(total).collect::<Vec<_>>().into_iter().filter_map(|(k, sy, m)| self.remeshed(k, sy, m)).collect()
    }

    fn remeshed(&mut self, k: (i32, i32), sy: i32, m: Option<SectionMesh>) -> Option<Event> {
        let s = self.cols.get_mut(&k).unwrap();
        match (m, s.section_ys.iter().position(|&v| v == sy)) {
            (Some(m), at) => {
                if at.is_none() {
                    s.section_ys.push(sy);
                }
                Some(Event::Mesh(m))
            }
            (None, Some(i)) => {
                s.section_ys.swap_remove(i);
                Some(Event::Remove([k.0, sy, k.1]))
            }
            (None, None) => None,
        }
    }

    /// 这一格先别画进网格（true），或者放回去。
    pub fn hide(&mut self, p: [i32; 3], hide: bool) {
        let changed = if hide { self.hidden.insert(p) } else { self.hidden.remove(&p) };
        if changed && self.height().contains(p[1]) {
            let k = (p[0] >> 4, p[2] >> 4);
            if let Some(s) = self.cols.get_mut(&k).filter(|s| s.mesh_pending) {
                // 在途的整列网格里还是老样子，作废
                self.epoch += 1;
                s.dirty = self.epoch;
            }
            let e = self.remesh_all(vec![(k, p[1] >> 4)]);
            self.urgent.extend(e);
        }
    }

    fn spawn_light(&mut self, key: (i32, i32)) {
        let Some(s) = self.cols.get(&key) else { return };
        if s.light_pending {
            return; // 在途的那份回来时会因为过期而重算
        }
        let Some(n) = self.neighborhood(key) else { return };
        let s = self.cols.get_mut(&key).unwrap();
        s.light_pending = true;
        let epoch = s.dirty;
        self.light_inflight += 1;
        let tx = self.tx.clone();
        self.pools.fast.spawn(move || {
            let _ = tx.send(Done::Light(key.0, key.1, epoch, crate::light::light_column(&n)));
        });
    }

    /// 把光照已经到位（或等太久）的改动网格放出去。按改动顺序放。
    fn release_held(&mut self, all: bool) {
        while let Some(h) = self.held.first() {
            let ready = all
                || h.since.elapsed().as_millis() > 100
                || h.cols.iter().all(|k| self.cols.get(k).is_none_or(|s| s.lit_epoch >= h.epoch || !in_light_window(self.center, *k)));
            if !ready {
                break;
            }
            let h = self.held.remove(0);
            self.urgent.extend(h.events);
        }
    }

    fn neighborhood(&self, (x, z): (i32, i32)) -> Option<Neighborhood> {
        let get = |dx: i32, dz: i32| self.cols.get(&(x + dx, z + dz)).and_then(|s| s.data.clone());
        let row = |dz: i32| Some([get(-1, dz)?, get(0, dz)?, get(1, dz)?]);
        Some(Neighborhood([row(-1)?, row(0)?, row(1)?]))
    }

    /// 网格要看的样子：正在动的方块当空气（泡在水里的当水）。
    fn visible(&self, k: (i32, i32)) -> Option<Neighborhood> {
        let mut n = self.neighborhood(k)?;
        for &[x, y, z] in self.hidden.iter().filter(|p| (p[0] >> 4, p[2] >> 4) == k) {
            let c = Arc::make_mut(&mut n.0[1][1]);
            let wet = blocks::reg().state(c.get((x & 15) as usize, y, (z & 15) as usize)).water();
            let id = if wet { blocks::reg().default_of("water").unwrap_or(AIR) } else { AIR };
            c.set((x & 15) as usize, y, (z & 15) as usize, id);
        }
        Some(n)
    }

    /// 换一批强制加载的列；不再强制、又在视距外的卸掉。
    pub fn set_forced(&mut self, forced: std::collections::HashSet<(i32, i32)>) {
        if forced != self.forced {
            self.forced = forced;
            self.unload_far();
        }
    }

    fn unload_far(&mut self) {
        let keep = self.view + 4;
        let far: Vec<(i32, i32)> = self.cols.keys().copied().filter(|&k| !self.in_view(k, keep) && !self.forced.contains(&k)).collect();
        for k in far {
            let s = self.cols.remove(&k).unwrap();
            // 在途任务的结果回来时找不到这一列，会被丢弃；计数在收结果时照常减。
            if !s.section_ys.is_empty() || s.meshed {
                self.events.push(Event::Unload([k.0, k.1], s.section_ys));
            }
            if s.gen_pending {
                // 结果回来时 cols 里没有它，不会再存。
            }
        }
    }

    /// 视距内的列是否全部网格化完、没有在途任务。
    pub fn settled(&self) -> bool {
        if self.mesh_inflight > 0 {
            return false;
        }
        let (cx, cz) = self.center;
        let v2 = self.view * self.view;
        self.offsets.iter().filter(|&&(x, z)| x * x + z * z <= v2).all(|&(dx, dz)| self.cols.get(&(cx + dx, cz + dz)).is_some_and(|s| s.meshed && !s.stale))
    }

    /// 这一列的网格做好了没有。
    pub fn meshed(&self, cx: i32, cz: i32) -> bool {
        self.cols.get(&(cx, cz)).is_some_and(|s| s.meshed)
    }

    /// 世界坐标取方块；没加载的地方返回 None。
    #[inline]
    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        let s = self.cols.get(&(x >> 4, z >> 4))?;
        let c = s.data.as_ref()?;
        Some(c.get((x & 15) as usize, y, (z & 15) as usize))
    }

    /// 某格的 (天空光, 方块光) 等级。光照窗口外 / 没算好：当露天 (15, 0)；不透明方块里面是 (0, 0)。
    pub fn light_at(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        let h = self.height();
        if y >= h.end() {
            return (15, 0); // 世界顶上
        }
        let Some(l) = self.cols.get(&(x >> 4, z >> 4)).and_then(|s| s.light.as_ref()) else { return (15, 0) };
        let v = l.get((x & 15) as usize, y, (z & 15) as usize);
        (((v >> 4) & 15) as u8, (v & 15) as u8)
    }

    /// 一列的方块（带玩家改动和挖开后露出来的矿）。None = 还没加载（不是空气）。给物理线程读地形用。
    pub fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.cols.get(&(cx, cz)).and_then(|s| s.data.clone())
    }

    pub fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.cols.get(&(x >> 4, z >> 4)).is_some_and(|s| s.data.is_some())
    }

    /// 玩家在这一列里动过的最高的方块（没动过 = 世界最低一层）。
    pub fn edit_top(&self, x: i32, z: i32) -> i32 {
        self.edits.get(&(x >> 4, z >> 4)).and_then(|e| e.keys().map(|&k| uncell(k).1).max()).unwrap_or(self.height().min_y())
    }

    /// 光照窗口里算好的光照（相机上下换了一段高度，显卡上要重传）。
    pub fn lights(&self) -> Vec<([i32; 2], Arc<crate::light::ColumnLight>)> {
        let c = self.center;
        self.cols.iter().filter(|(k, _)| in_light_window(c, **k)).filter_map(|(k, s)| Some(([k.0, k.1], s.light.clone()?))).collect()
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

    /// 这一格的群系是不是 `name`（群系名或 `#标签`）。None = 这个世界按气候带，没有群系。
    pub fn is_biome(&self, p: glam::IVec3, name: &str) -> Option<bool> {
        let data = self.terrain.biome_data()?;
        Some(data.is(self.terrain.biome(p.x, p.y, p.z)?, name))
    }

    pub fn climate(&self, x: i32, z: i32) -> crate::climate::Climate {
        let (cx, cz) = (x >> 4, z >> 4);
        match self.cols.get(&(cx, cz)) {
            Some(s) => *s.climate.get_or_init(|| self.terrain.climate(cx, cz)),
            None => crate::climate::Climate::PLAINS,
        }
    }

    /// 这一列哪些区段里有会随机变化的方块（庄稼、草、树苗……），按列里的下标的位（[`LevelHeight::section_y`] 换成
    /// 区段 y）。没加载 = 0。
    pub fn growing(&self, cx: i32, cz: i32) -> u128 {
        let Some(s) = self.cols.get(&(cx, cz)) else { return 0 };
        let Some(d) = &s.data else { return 0 };
        if let Some(m) = s.growing.get() {
            return m;
        }
        let r = blocks::reg();
        let ticks = |id: BlockId| id != AIR && id != STONE && r.state(id).flag(blocks::flag::RANDOM_TICK);
        // 调色板里没有会变的就不用逐格看（调色板可能留着已经没人用的旧项，所以有的话再逐格确认）
        let any = |b: &SectionBlocks| b.palette().iter().any(|&id| ticks(id)) && b.iter().any(|&id| ticks(id));
        let m = d.sections.iter().enumerate().fold(0, |m, (i, b)| m | ((!crate::terrain_gen::buried(b) && b.as_ref().is_some_and(any)) as u128) << i);
        s.growing.set(Some(m));
        m
    }

}
