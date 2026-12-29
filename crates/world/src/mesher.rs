//! 网格那一半（客户端要的）：自己的一份列数据、各列的网格、正在动的方块、交给渲染端的两条队列。
//!
//! 只靠收到的 [`Change`]（列到了、改了方块、列卸了）和 [`Lit`]（光照）干活，不生成地形，不拿数据那一半的引用。
//! 同进程里收到的列是和数据那一半共用的 `Arc`。
//!
//! - 整列的网格在 fast 池（大核）里做，一列要它和周围 8 列都到了才能做；同时在途的任务有上限，
//!   每帧按“离中心最近”补，飞得快时先铺要经过的那一条。
//! - 改方块时受影响的区段当场重建；网格先扣着，等相关列的光照也到了再一起交（最多等 100 ms）。

use crate::chunks::{Change, Columns, offsets, route, turn};
use crate::light::ColumnLight;
use crate::lights::{Lit, in_light_window};
use crate::mesh::{Neighborhood, SectionMesh, mesh_column, mesh_section_of};
use crate::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;

pub enum Event {
    /// 新的或更新后的区段网格。
    Mesh(SectionMesh),
    /// 这个区段不再存在（重新网格化后变空）。
    Remove([i32; 3]),
    /// 这一列的网格全发完了。
    Ready([i32; 2]),
    /// 这一列卸载了：画面上还留着这些区段。渲染端等远景顶上再拿掉。
    Unload([i32; 2], Vec<i32>),
    /// 一列的光照（中心周围 16×16 列的范围内才算），见 light.rs。
    Light([i32; 2], Arc<ColumnLight>),
}

/// 多近的列网格里带细节（列）。着色器画到 112 格（foliage.inc 的 DETAIL），多留两列。
const FINE: i32 = 9;

struct Col {
    data: Arc<Column>,
    mesh_pending: bool,
    meshed: bool,
    /// 网格里带不带近处细节。
    fine: bool,
    /// 网格的做法换了，要重做；做好以前留着旧的。
    stale: bool,
    /// 上次网格化产出的区段 y，用于卸载时通知渲染端。
    section_ys: Vec<i32>,
    /// 最近一次影响这一列（自己或周围 8 列被改、做法换了、藏了方块）的序号；在途的网格任务比它旧就作废重来。
    dirty: u64,
    /// 手里的光照是按第几次改动之后的数据算的。
    lit_rev: u64,
    /// 同一份光照留着给 CPU 查（实体、粒子、手的亮度）。
    light: Option<Arc<ColumnLight>>,
}

impl Col {
    fn new(data: Arc<Column>) -> Self {
        Self { data, mesh_pending: false, meshed: false, fine: false, stale: false, section_ys: Vec::new(), dirty: 0, lit_rev: 0, light: None }
    }
}

/// 一次改方块产出的网格，等相关列的光照也算好了再一起交给渲染端（不然会先看到没有光照/AO 的一帧）。
struct Held {
    /// 数据那一半的第几次改动。
    rev: u64,
    cols: Vec<(i32, i32)>,
    events: Vec<Event>,
    since: Instant,
}

pub struct Mesher {
    height: LevelHeight,
    view: i32,
    center: (i32, i32),
    /// 以 (0,0) 为中心、半径 view+2 以内按距离排好的偏移。
    offsets: Vec<(i32, i32)>,
    /// 现在补任务的先后：同 offsets，飞得快时先铺前方要经过的那一条，身后的先不管。
    order: Vec<(i32, i32)>,
    /// 相机速度（列/秒），order 是按它排的。
    heading: (f32, f32),
    cols: crate::fast::Map<(i32, i32), Col>,
    mesh_inflight: usize,
    mesh_limit: usize,
    tx: Sender<(i32, i32, u64, Vec<SectionMesh>)>,
    rx: Mutex<Receiver<(i32, i32, u64, Vec<SectionMesh>)>>,
    pools: Arc<jobs::Pools>,
    pub events: Vec<Event>,
    /// 改方块产生的事件：渲染端要插到队首、本帧就传。
    pub urgent: Vec<Event>,
    /// 正在动的方块（箱盖、钟）：不进网格，由实体那边画。
    hidden: HashSet<[i32; 3]>,
    /// 画成别的方块的格子，见 [`Mesher::cover`]。
    covers: HashMap<[i32; 3], BlockId>,
    epoch: u64,
    held: Vec<Held>,
    /// 不派新的整列任务，等在途的收完（换资源包前）。
    pub hold: bool,
}

impl Columns for Mesher {
    fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        Mesher::column(self, cx, cz)
    }
}

impl Mesher {
    pub fn new(height: LevelHeight, view: i32, pools: Arc<jobs::Pools>) -> Self {
        let (tx, rx) = channel();
        Self {
            height,
            view,
            center: (i32::MIN, i32::MIN),
            offsets: offsets(view),
            order: offsets(view),
            heading: (0.0, 0.0),
            cols: Default::default(),
            mesh_inflight: 0,
            mesh_limit: pools.fast_threads * 12,
            tx,
            rx: Mutex::new(rx),
            pools,
            events: Vec::new(),
            urgent: Vec::new(),
            hidden: Default::default(),
            covers: Default::default(),
            epoch: 0,
            held: Vec::new(),
            hold: false,
        }
    }

    /// 没有在途的整列任务。
    pub fn idle(&self) -> bool {
        self.mesh_inflight == 0
    }

    /// 方块外观换了、渲染端的网格全删了（换资源包）：从头做一遍。还没交出去的旧网格扔掉，光照留着。
    /// 要先 `hold` 到 `idle`，不然在途的任务会一半用旧编号、一半用新编号。
    pub fn restart(&mut self) {
        debug_assert!(self.idle(), "还有在途的网格任务");
        self.hold = false;
        self.held.clear();
        for list in [&mut self.events, &mut self.urgent] {
            list.retain(|e| matches!(e, Event::Light(..)));
        }
        for s in self.cols.values_mut() {
            (s.meshed, s.stale) = (false, false);
            s.section_ys.clear();
        }
    }

    /// 运行中改视距。出了范围的列不在这里丢：等数据那一半说卸了。
    pub fn set_view(&mut self, view: i32) {
        if view != self.view {
            self.view = view;
            self.offsets = offsets(view);
            self.order = route(&self.offsets, self.heading, view);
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

    /// 数据那一半发生了一件事。改了方块的，受影响的区段当场重建。
    pub fn apply(&mut self, change: Change) {
        match change {
            Change::Load(k, data) => match self.cols.get_mut(&k) {
                // 没卸就又来了一份：换上，网格重做
                Some(s) => {
                    s.data = data;
                    s.stale = true;
                }
                None => {
                    self.cols.insert(k, Col::new(data));
                }
            },
            Change::Unload(k) => {
                // 在途任务的结果回来时找不到这一列，会被丢弃；计数在收结果时照常减。
                if let Some(s) = self.cols.remove(&k)
                    && (!s.section_ys.is_empty() || s.meshed)
                {
                    self.events.push(Event::Unload([k.0, k.1], s.section_ys));
                }
            }
            Change::Blocks { rev, cols, blocks, .. } => self.blocks(rev, cols, blocks),
        }
    }

    fn blocks(&mut self, rev: u64, cols: Vec<((i32, i32), Arc<Column>)>, blocks: Vec<([i32; 3], BlockId)>) {
        profile::zone!("set_blocks");
        let given: Vec<(i32, i32)> = cols.iter().map(|c| c.0).collect();
        for (k, data) in cols {
            if let Some(s) = self.cols.get_mut(&k) {
                s.data = data;
            }
        }
        let h = self.height;
        let mut around = Vec::new();
        let mut todo: Vec<((i32, i32), i32)> = Vec::new();
        for ([x, y, z], id) in blocks {
            let key = (x >> 4, z >> 4);
            let Some(s) = self.cols.get_mut(&key) else { continue };
            // 没给新数据的列（走线路时）：自己照着改
            if !given.contains(&key) {
                Arc::make_mut(&mut s.data).set((x & 15) as usize, y, (z & 15) as usize, id);
            }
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
            return;
        }
        self.epoch += 1;
        let mut wait = Vec::new();
        for k in around {
            if let Some(s) = self.cols.get_mut(&k) {
                s.dirty = self.epoch;
                if in_light_window(self.center, k) {
                    wait.push(k);
                }
            }
        }
        let events = self.remesh_all(todo);
        if wait.is_empty() {
            self.urgent.extend(events);
        } else {
            self.held.push(Held { rev, cols: wait, events, since: Instant::now() });
        }
    }

    /// 一列的光照算好了。
    pub fn light(&mut self, lit: Lit) {
        let Some(s) = self.cols.get_mut(&lit.col) else { return };
        s.light = Some(lit.light.clone());
        s.lit_rev = lit.rev;
        let ev = Event::Light([lit.col.0, lit.col.1], lit.light);
        if lit.rev > 0 { self.urgent.push(ev) } else { self.events.push(ev) }
    }

    /// 每帧调用一次。`cam_col` 是相机所在的列坐标，speed = 水平速度（格/秒）。
    pub fn update(&mut self, cam_col: (i32, i32), speed: (f64, f64)) {
        if let Some(h) = turn(self.heading, speed) {
            self.heading = h;
            self.order = route(&self.offsets, self.heading, self.view);
        }
        self.center = cam_col;

        // 收结果（不阻塞）。
        while let Ok((x, z, epoch, meshes)) = self.rx.get_mut().expect("只有一条线程收").try_recv() {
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
        self.release_held(false);
        if self.hold {
            return;
        }

        // 按距离补网格：范围 view。
        let (cx, cz) = self.center;
        for i in 0..self.order.len() {
            if self.mesh_inflight >= self.mesh_limit {
                break;
            }
            let (dx, dz) = self.order[i];
            let key = (cx + dx, cz + dz);
            let d2 = dx * dx + dz * dz;
            let Some(state) = self.cols.get(&key) else { continue };
            // 细节只有近处画，远处的网格干脆不带：省下大半显存和上传。走近了重做，留点余量免得来回折腾
            let fine = d2 <= FINE * FINE || state.fine && d2 < (FINE + 3) * (FINE + 3);
            if state.meshed && state.fine == fine && !state.stale || state.mesh_pending || d2 > self.view * self.view {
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
                let _ = tx.send((key.0, key.1, epoch, mesh_column(&n, key.0, key.1, fine)));
            });
        }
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
        if changed && self.height.contains(p[1]) {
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

    /// 这一格画成 `id` 的样子（穿墙接线器的中间那格画被穿过的方块）；`None` = 照它自己的画。
    ///
    /// 要在这一格的方块变化之前调：重做网格由方块变化引起，这里只作废在途的。
    pub fn cover(&mut self, p: [i32; 3], id: Option<BlockId>) {
        let old = match id {
            Some(id) => self.covers.insert(p, id),
            None => self.covers.remove(&p),
        };
        if old == id {
            return;
        }
        self.epoch += 1;
        // 在边上的话隔壁列的网格也看得到它
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            if let Some(s) = self.cols.get_mut(&((p[0] + dx) >> 4, (p[2] + dz) >> 4)).filter(|s| s.mesh_pending) {
                s.dirty = self.epoch;
            }
        }
    }

    /// 把光照已经到位（或等太久）的改动网格放出去。按改动顺序放。
    fn release_held(&mut self, all: bool) {
        while let Some(h) = self.held.first() {
            let ready = all
                || h.since.elapsed().as_millis() > 100
                || h.cols.iter().all(|k| self.cols.get(k).is_none_or(|s| s.lit_rev >= h.rev || !in_light_window(self.center, *k)));
            if !ready {
                break;
            }
            let h = self.held.remove(0);
            self.urgent.extend(h.events);
        }
    }

    fn neighborhood(&self, (x, z): (i32, i32)) -> Option<Neighborhood> {
        let get = |dx: i32, dz: i32| self.cols.get(&(x + dx, z + dz)).map(|s| s.data.clone());
        let row = |dz: i32| Some([get(-1, dz)?, get(0, dz)?, get(1, dz)?]);
        Some(Neighborhood([row(-1)?, row(0)?, row(1)?]))
    }

    /// 网格要看的样子：画成别的方块的换掉，正在动的方块当空气（泡在水里的当水）。
    fn visible(&self, k: (i32, i32)) -> Option<Neighborhood> {
        let mut n = self.neighborhood(k)?;
        for (&[x, y, z], &id) in &self.covers {
            // 网格往外看一格
            if (-1..=16).contains(&(x - k.0 * 16)) && (-1..=16).contains(&(z - k.1 * 16)) {
                let (dx, dz) = ((x >> 4) - k.0 + 1, (z >> 4) - k.1 + 1);
                Arc::make_mut(&mut n.0[dz as usize][dx as usize]).set((x & 15) as usize, y, (z & 15) as usize, id);
            }
        }
        for &[x, y, z] in self.hidden.iter().filter(|p| (p[0] >> 4, p[2] >> 4) == k) {
            let c = Arc::make_mut(&mut n.0[1][1]);
            let wet = blocks::reg().state(c.get((x & 15) as usize, y, (z & 15) as usize)).water();
            let id = if wet { blocks::reg().default_of("water").unwrap_or(AIR) } else { AIR };
            c.set((x & 15) as usize, y, (z & 15) as usize, id);
        }
        Some(n)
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

    /// 自己那一份里的方块；没有这一列返回 None。
    #[inline]
    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        Some(self.cols.get(&(x >> 4, z >> 4))?.data.get((x & 15) as usize, y, (z & 15) as usize))
    }

    /// 手里有没有这一列（区块坐标）。
    pub fn has_column(&self, cx: i32, cz: i32) -> bool {
        self.cols.contains_key(&(cx, cz))
    }

    /// 自己那一份里的一列。
    pub fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.cols.get(&(cx, cz)).map(|s| s.data.clone())
    }

    /// 收到的这一列的光照。
    pub fn column_light(&self, cx: i32, cz: i32) -> Option<Arc<ColumnLight>> {
        self.cols.get(&(cx, cz)).and_then(|s| s.light.clone())
    }

    /// 某格的 (天空光, 方块光) 等级，按收到的光照。没有：当露天 (15, 0)。
    pub fn light_at(&self, x: i32, y: i32, z: i32) -> (u8, u8) {
        crate::lights::level(self.height, self.cols.get(&(x >> 4, z >> 4)).and_then(|s| s.light.as_deref()), x, y, z)
    }
}
