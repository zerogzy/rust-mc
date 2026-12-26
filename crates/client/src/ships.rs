//! 船（物理结构，`crates\phys`）接进客户端：物理线程、地形镜像、出网格和光照、每帧的变换（P5，见 `docs\物理\P5接入方案.md`）。
//!
//! - 物理线程（`phys::runner`）读地形用 `Cols`：客户端加载着的列的镜像（共享 `Arc<Column>`，不复制方块）。
//!   每 8 帧按视距对一遍；改方块的区段（`Streamer::changed`）当帧更新并通知物理。没加载的列返回 None（物理当"还没加载"，不当空气）。
//! - 船的方块变了（快照里的版本号）：到物理线程上取一份方块和干格子表，后台出网格（`world::mesh::mesh_section`）、
//!   算船舱光照（`phys::light`），每个 16³ 区段当成一个特殊的地形区段交给渲染（key = [-1 - 物体下标, x, y, z]）。
//! - 每帧：快照按时间插值，给渲染每艘船的变换、干格子参数；船上的发光方块当船灯；船上的玻璃面按远近排好。

use glam::{DMat3, DVec3, IVec3, Mat3, Vec3};
use gfx::{BodyDraw, DryDraw, GlassSection, TerrainMesh};
use phys::BodyId;
use phys::runner::{Runner, Snapshot};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, RwLock};
use world::section::Section;
use world::Column;

/// 船灯只给这么近的船（格）。
const LAMP_RANGE: f64 = 160.0;
/// 船上的玻璃画到多远（格）。
const GLASS_RANGE: f64 = 256.0;

/// 物理线程看到的地形：客户端加载着的列。
#[derive(Default)]
pub struct Cols(RwLock<world::fast::Map<(i32, i32), Arc<Column>>>);

impl phys::terrain::Terrain for Cols {
    fn section(&self, s: IVec3) -> Option<Arc<Section>> {
        let g = self.0.read().unwrap();
        // 世界高度从列上看；一列都没有时上下界也不知道，等于没加载
        let h = g.values().next()?.height;
        let Some(i) = h.index(s.y) else { return Some(phys::terrain::air()) };
        let c = g.get(&(s.x, s.z))?;
        Some(c.sections[i].clone().unwrap_or_else(phys::terrain::air))
    }
}

/// 从物理线程取来的一艘船。
struct Fetched {
    index: u32,
    id: BodyId,
    versions: (u32, u32),
    sections: Vec<(IVec3, Section)>,
    dry: Option<phys::hydro::DryMask>,
}

/// 后台出好的网格和光照。
struct Built {
    index: u32,
    id: BodyId,
    versions: (u32, u32),
    meshes: Vec<TerrainMesh>,
    glass: Vec<(IVec3, Vec<(u64, [f32; 3])>)>,
    lamps: Vec<(IVec3, u8)>,
    dry: Option<(phys::hydro::DryMask, Arc<Vec<u8>>)>,
}

struct Ship {
    id: BodyId,
    /// 已经交给渲染的版本（方块、干格子）。
    versions: (u32, u32),
    pending: bool,
    keys: Vec<[i32; 4]>,
    glass: Vec<(IVec3, Vec<(u64, [f32; 3])>)>,
    lamps: Vec<(IVec3, u8)>,
    dry: Option<phys::hydro::DryMask>,
}

pub struct Ships {
    runner: Option<Runner>,
    cols: Arc<Cols>,
    ships: HashMap<u32, Ship>,
    fetch_tx: Sender<Fetched>,
    fetch_rx: Receiver<Fetched>,
    built_tx: Sender<Built>,
    built_rx: Receiver<Built>,
    frame: u64,
    /// 要交给渲染的：新网格、要删的区段、要换的干格子表。
    pub meshes: Vec<TerrainMesh>,
    pub removals: Vec<[i32; 4]>,
    dry_uploads: Vec<(u32, Option<Arc<Vec<u8>>>)>,
    /// 最近一份快照（统计用）。
    pub snap: Arc<Snapshot>,
    /// 不派新的网格任务，等在途的收完（换资源包前）。
    pub hold: bool,
}

impl Default for Ships {
    fn default() -> Self {
        let (fetch_tx, fetch_rx) = channel();
        let (built_tx, built_rx) = channel();
        Self {
            runner: None,
            cols: Arc::default(),
            ships: HashMap::new(),
            fetch_tx,
            fetch_rx,
            built_tx,
            built_rx,
            frame: 0,
            meshes: Vec::new(),
            removals: Vec::new(),
            dry_uploads: Vec::new(),
            snap: Arc::default(),
            hold: false,
        }
    }
}

impl Ships {
    fn runner(&mut self) -> &Runner {
        let cols = self.cols.clone();
        self.runner.get_or_insert_with(|| Runner::start_with(phys::World::new(), cols))
    }

    /// 换世界、退出世界：停物理线程，清掉所有船（渲染那边整个世界一起清）。
    pub fn reset(&mut self) {
        if let Some(r) = self.runner.take() {
            std::thread::spawn(move || drop(r.stop()));
        }
        *self = Self::default();
    }

    /// 没有在途的网格任务。
    pub fn idle(&self) -> bool {
        !self.ships.values().any(|s| s.pending)
    }

    /// 方块外观换了、渲染端的网格全删了（换资源包）：每艘船的网格重出，干格子表照旧。要先 `hold` 到 `idle`。
    pub fn restart(&mut self) {
        self.hold = false;
        self.meshes.clear();
        self.removals.clear();
        for s in self.ships.values_mut() {
            s.versions = (u32::MAX, u32::MAX);
            s.keys.clear();
            s.glass.clear();
        }
    }

    /// 放一艘船：blocks 是局部坐标，origin 是局部 (0,0,0) 在世界里的位置。
    pub fn spawn(&mut self, blocks: Vec<(IVec3, world::BlockId)>, origin: DVec3, rot: glam::DQuat) {
        self.runner().send(move |w| {
            w.add(blocks, origin, rot);
        });
    }

    /// 测试、基准：在 center 周围放 n 艘随机船（约 3000 方块），排成方阵，船底在 y。
    pub fn spawn_test(&mut self, n: usize, center: DVec3, y: f64) {
        let side = (n as f64).sqrt().ceil() as usize;
        let gap = 90.0;
        for i in 0..n {
            let ship = phys::shipgen::random_ship(i as u64, 3000);
            let lo = ship.iter().fold(IVec3::MAX, |m, (p, _)| m.min(*p));
            let hi = ship.iter().fold(IVec3::MIN, |m, (p, _)| m.max(*p));
            let mid = (lo + hi + 1).as_dvec3() * 0.5;
            let at = DVec3::new(center.x + ((i % side) as f64 - side as f64 / 2.0) * gap, y, center.z + ((i / side) as f64 - side as f64 / 2.0) * gap + 40.0);
            let rot = glam::DQuat::from_rotation_y(i as f64 * 2.399);
            let origin = at - rot * DVec3::new(mid.x, lo.y as f64, mid.z);
            self.spawn(ship, origin, rot);
        }
    }

    /// 每帧：取走改方块的区段（没有船时也取，免得越积越多）、更新地形镜像、收后台出好的网格。
    pub fn update(&mut self, streamer: &mut world::stream::Streamer, cam_col: (i32, i32), pools: &jobs::Pools) {
        profile::zone!("ships_update");
        self.frame += 1;
        let changed: Vec<[i32; 3]> = streamer.store.changed.drain().collect();
        let Some(runner) = self.runner.as_ref() else { return };
        // 地形镜像：改过的列当帧换；其余每 8 帧按视距对一遍（新加载的、卸载的）。
        if !changed.is_empty() {
            let mut g = self.cols.0.write().unwrap();
            for c in &changed {
                match streamer.column(c[0], c[2]) {
                    Some(col) => g.insert((c[0], c[2]), col),
                    None => g.remove(&(c[0], c[2])),
                };
            }
            drop(g);
            let list = changed.clone();
            runner.send(move |w| {
                for s in list {
                    w.terrain_changed(IVec3::from(s));
                }
            });
        }
        if self.frame % 8 == 0 {
            let r = streamer.view() + 2;
            let mut g = self.cols.0.write().unwrap();
            let mut loaded = false;
            g.retain(|k, _| (k.0 - cam_col.0).abs() <= r && (k.1 - cam_col.1).abs() <= r);
            for dz in -r..=r {
                for dx in -r..=r {
                    let k = (cam_col.0 + dx, cam_col.1 + dz);
                    match streamer.column(k.0, k.1) {
                        Some(col) => {
                            if g.get(&k).is_none_or(|old| !Arc::ptr_eq(old, &col)) {
                                loaded |= g.insert(k, col).is_none();
                            }
                        }
                        None => {
                            g.remove(&k);
                        }
                    }
                }
            }
            drop(g);
            if loaded {
                runner.send(|w| w.terrain_loaded());
            }
        }
        self.snap = runner.snapshot();
        let snap = self.snap.clone();
        // 掉出世界的船拆掉（Entity.onBelowWorld）
        let void = streamer.height().void();
        let lost: Vec<BodyId> = snap.bodies.iter().filter(|b| b.cur.origin.y < void).map(|b| b.id).collect();
        if !lost.is_empty() {
            runner.send(move |w| {
                for id in lost {
                    w.remove(id);
                }
            });
        }
        // 快照里没有了的船：删掉它的区段和干格子表。
        let alive: std::collections::HashSet<u32> = snap.bodies.iter().map(|b| b.id.index).collect();
        let gone: Vec<u32> = self.ships.keys().copied().filter(|k| !alive.contains(k)).collect();
        for k in gone {
            let s = self.ships.remove(&k).unwrap();
            self.removals.extend(s.keys);
            if s.dry.is_some() {
                self.dry_uploads.push((k, None));
            }
        }
        // 版本变了的船：去物理线程取方块。
        let mut want = Vec::new();
        for b in &snap.bodies {
            let s = self.ships.entry(b.id.index).or_insert_with(|| Ship {
                id: b.id,
                versions: (u32::MAX, u32::MAX),
                pending: false,
                keys: Vec::new(),
                glass: Vec::new(),
                lamps: Vec::new(),
                dry: None,
            });
            if s.id != b.id {
                // 下标被别的船复用了：旧的区段先删。
                self.removals.append(&mut s.keys);
                *s = Ship { id: b.id, versions: (u32::MAX, u32::MAX), pending: false, keys: Vec::new(), glass: Vec::new(), lamps: Vec::new(), dry: None };
            }
            if !self.hold && !s.pending && s.versions != (b.blocks_version, b.dry_version) {
                s.pending = true;
                want.push((b.id, (b.blocks_version, b.dry_version)));
            }
        }
        if !want.is_empty() {
            let tx = self.fetch_tx.clone();
            runner.send(move |w| {
                for (id, versions) in want {
                    if !w.exists(id) {
                        continue;
                    }
                    let sections = w.sections(id);
                    let dry = w.dry_mask(id);
                    let _ = tx.send(Fetched { index: id.index, id, versions, sections, dry });
                }
            });
        }
        // 取到的方块：后台出网格、算光照。
        while let Ok(f) = self.fetch_rx.try_recv() {
            let tx = self.built_tx.clone();
            pools.background.spawn(move || {
                let _ = tx.send(build(f));
            });
        }
        while let Ok(b) = self.built_rx.try_recv() {
            let Some(s) = self.ships.get_mut(&b.index) else { continue };
            if s.id != b.id {
                continue;
            }
            s.pending = false;
            s.versions = b.versions;
            let new: std::collections::HashSet<[i32; 4]> = b.meshes.iter().map(|m| m.key).collect();
            self.removals.extend(s.keys.iter().filter(|k| !new.contains(*k)));
            s.keys = new.into_iter().collect();
            self.meshes.extend(b.meshes);
            s.glass = b.glass;
            s.lamps = b.lamps;
            match b.dry {
                Some((m, codes)) => {
                    s.dry = Some(m);
                    self.dry_uploads.push((b.index, Some(codes)));
                }
                None => {
                    if s.dry.take().is_some() {
                        self.dry_uploads.push((b.index, None));
                    }
                }
            }
        }
    }

    /// 这一帧给渲染的：每艘船的变换、要换的干格子表、船灯、船上的玻璃（加在 glass 后面）。
    pub fn frame(&mut self, cam_pos: DVec3, glass: &mut (Arc<Vec<u64>>, Vec<GlassSection>, u64)) -> (Vec<BodyDraw>, Vec<(u32, Option<Arc<Vec<u8>>>)>, Vec<[i32; 4]>) {
        profile::zone!("ships_frame");
        let dry = std::mem::take(&mut self.dry_uploads);
        let snap = self.snap.clone();
        if snap.bodies.is_empty() {
            return (Vec::new(), dry, Vec::new());
        }
        let now = std::time::Instant::now();
        let n = snap.bodies.iter().map(|b| b.id.index as usize + 1).max().unwrap_or(0).min(gfx::MAX_BODIES);
        let mut bodies = vec![BodyDraw::default(); n];
        let mut lamps = Vec::new();
        let mut extra: Vec<u64> = Vec::new();
        let mut extra_sections = Vec::new();
        for (i, b) in snap.bodies.iter().enumerate() {
            let k = b.id.index as usize;
            if k >= n {
                continue;
            }
            let pose = snap.pose_at(i, now);
            let rot = DMat3::from_quat(pose.rot);
            let rf = Mat3::from_quat(pose.rot.as_quat());
            let t = pose.origin - cam_pos;
            // 世界包围盒（相对相机）。
            let (lo, hi) = (b.lo.as_dvec3(), (b.hi + 1).as_dvec3());
            let c = rot * ((lo + hi) * 0.5) + t;
            let e = DMat3::from_cols(rot.x_axis.abs(), rot.y_axis.abs(), rot.z_axis.abs()) * ((hi - lo) * 0.5);
            let ship = self.ships.get(&b.id.index);
            bodies[k] = BodyDraw {
                rot: [rf.row(0).to_array(), rf.row(1).to_array(), rf.row(2).to_array()],
                pos: t.as_vec3().to_array(),
                aabb: ((c - e).as_vec3().to_array(), (c + e).as_vec3().to_array()),
                dry: ship.and_then(|s| s.dry.as_ref()).map(|m| DryDraw {
                    lo: m.lo.to_array(),
                    dim: m.dim.to_array(),
                    base: m.base,
                    scale: m.scale,
                    level: b.water_level,
                }),
            };
            let Some(ship) = ship else { continue };
            let dist = (c.length() - e.length()).max(0.0);
            // 船灯：发光方块的世界格子。
            if dist < LAMP_RANGE {
                for &(p, level) in &ship.lamps {
                    let w = pose.origin + rot * (p.as_dvec3() + 0.5);
                    lamps.push([w.x.floor() as i32, w.y.floor() as i32, w.z.floor() as i32, level as i32]);
                }
            }
            // 玻璃：每个区段按到相机的远近从远到近。
            if dist < GLASS_RANGE {
                let cam_local = (rot.transpose() * -t).as_vec3();
                let mut secs: Vec<(f32, &(IVec3, Vec<(u64, [f32; 3])>))> =
                    ship.glass.iter().map(|g| ((g.0.as_vec3() * 16.0 + 8.0 - cam_local).length_squared(), g)).collect();
                secs.sort_by(|a, b| b.0.total_cmp(&a.0));
                for (_, (s, faces)) in secs {
                    let o = s.as_vec3() * 16.0;
                    let mut f: Vec<(f32, u64)> = faces.iter().map(|(w, p)| ((o + Vec3::from(*p) - cam_local).length_squared(), *w)).collect();
                    f.sort_by(|a, b| b.0.total_cmp(&a.0));
                    extra_sections.push(GlassSection {
                        origin: (*s * 16).to_array(),
                        start: (glass.0.len() + extra.len()) as u32,
                        count: f.len() as u32,
                        body: k as u32 + 1,
                        key: key(k as u32, *s),
                    });
                    extra.extend(f.into_iter().map(|(_, w)| w));
                }
            }
        }
        if !extra.is_empty() {
            let mut all = Vec::with_capacity(glass.0.len() + extra.len());
            all.extend_from_slice(&glass.0);
            all.extend(extra);
            glass.0 = Arc::new(all);
            glass.1.extend(extra_sections);
            glass.2 = 0; // 每帧都要重传
        }
        lamps.truncate(4096);
        (bodies, dry, lamps)
    }

    /// 出好网格的船有几艘。
    pub fn meshed(&self) -> usize {
        self.ships.values().filter(|s| s.versions.0 != u32::MAX).count()
    }

    /// 统计：船的个数、物理每步耗时。
    pub fn stats(&self) -> (usize, f32) {
        (self.snap.bodies.len(), self.snap.step_ms)
    }
}

fn key(index: u32, s: IVec3) -> [i32; 4] {
    [-1 - index as i32, s.x, s.y, s.z]
}

/// 出网格、算光照（后台线程）。
fn build(f: Fetched) -> Built {
    profile::zone!("ship_mesh");
    let map: HashMap<IVec3, &Section> = f.sections.iter().map(|(s, sec)| (*s, sec)).collect();
    let light = phys::light::ship_light(&f.sections);
    let mut pages: HashMap<IVec3, Vec<u32>> = light.pages.into_iter().collect();
    let get = |c: IVec3| -> world::BlockId { map.get(&(c >> 4i32)).map_or(world::AIR, |s| s[world::idx((c.x & 15) as usize, (c.y & 15) as usize, (c.z & 15) as usize)]) };
    let reg = world::blocks::reg();
    let mut meshes = Vec::new();
    let mut glass = Vec::new();
    let mut lamps = Vec::new();
    let p = world::mesh::P;
    let mut padded = vec![world::AIR; p * p * p];
    for (s, sec) in &f.sections {
        let o = *s * 16;
        for y in 0..p {
            for z in 0..p {
                for x in 0..p {
                    padded[world::mesh::pidx(x, y, z)] = get(o + IVec3::new(x as i32 - 1, y as i32 - 1, z as i32 - 1));
                }
            }
        }
        for i in 0..4096 {
            let b = sec[i];
            let l = reg.states[b as usize].light;
            if l > 0 {
                lamps.push((o + IVec3::new((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32), l));
            }
        }
        let Some(m) = world::mesh::mesh_section(&padded, s.to_array(), false, true) else { continue };
        if !m.translucent.is_empty() {
            glass.push((*s, m.translucent.clone()));
        }
        meshes.push(TerrainMesh { key: key(f.index, *s), origin: o.to_array(), scale: 0, faces: m.faces, counts: m.counts, body: f.index + 1, light: pages.remove(s) });
    }
    let dry = f.dry.map(|m| {
        let codes = Arc::new(m.codes.clone());
        (m, codes)
    });
    Built { index: f.index, id: f.id, versions: f.versions, meshes, glass, lamps, dry }
}
