//! 会动的一块块方块（`modapi::client::sub_level`）：模组管它们在哪、有哪些方块，这里出网格、画。没有模组登记时什么都不做。
//!
//! - 方块变了（版本号）：向模组取一份方块和干格子表，后台出网格（`world::mesh::mesh_section`）、算光照，
//!   每个 16³ 区段当成一个特殊的地形区段交给渲染（key = [-1 - 物体下标, x, y, z]）。
//! - 每帧：给渲染每一块的变换、干格子参数；上面的发光方块当灯；玻璃面按远近排好。

use glam::{DMat3, DVec3, IVec3, Mat3, Vec3};
use gfx::{BodyDraw, DryDraw, GlassSection, TerrainMesh};
use modapi::client::sub_level::{DryCells, LightPages, SubLevelBlocks, SubLevelFrame, SubLevelId, SubLevelSource, SubLevelSources};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Instant;
use world::section::Section;

/// 灯只给这么近的（格）。
const LAMP_RANGE: f64 = 160.0;
/// 玻璃画到多远（格）。
const GLASS_RANGE: f64 = 256.0;

/// 后台出好的网格和光照。
struct Built {
    id: SubLevelId,
    versions: (u32, u32),
    meshes: Vec<TerrainMesh>,
    glass: Vec<(IVec3, Vec<(u64, [f32; 3])>)>,
    lamps: Vec<(IVec3, u8)>,
    dry: Option<DryCells>,
}

struct Body {
    id: SubLevelId,
    /// 已经交给渲染的版本（方块、干格子）。
    versions: (u32, u32),
    pending: bool,
    keys: Vec<[i32; 4]>,
    glass: Vec<(IVec3, Vec<(u64, [f32; 3])>)>,
    lamps: Vec<(IVec3, u8)>,
    dry: Option<DryCells>,
}

#[derive(Default)]
pub struct SubLevels {
    /// None = 还没问过模组；Some(None) = 没有模组登记。
    source: Option<Option<Box<dyn SubLevelSource>>>,
    bodies: HashMap<u32, Body>,
    fetched: Chan<SubLevelBlocks>,
    built: Chan<Built>,
    /// 要交给渲染的：新网格、要删的区段、要换的干格子表。
    pub meshes: Vec<TerrainMesh>,
    pub removals: Vec<[i32; 4]>,
    dry_uploads: Vec<(u32, Option<Arc<Vec<u8>>>)>,
    /// 不派新的网格任务，等在途的收完（换资源包前）。
    pub hold: bool,
}

struct Chan<T>(Sender<T>, Receiver<T>);

impl<T> Default for Chan<T> {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self(tx, rx)
    }
}

impl SubLevels {
    /// 换世界、退出世界：模组那份丢掉，清掉所有的（渲染那边整个世界一起清）。
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// 没有在途的网格任务。
    pub fn idle(&self) -> bool {
        !self.bodies.values().any(|s| s.pending)
    }

    /// 方块外观换了、渲染端的网格全删了（换资源包）：每一块的网格重出，干格子表照旧。要先 `hold` 到 `idle`。
    pub fn restart(&mut self) {
        self.hold = false;
        self.meshes.clear();
        self.removals.clear();
        for s in self.bodies.values_mut() {
            s.versions = (u32::MAX, u32::MAX);
            s.keys.clear();
            s.glass.clear();
        }
    }

    /// 每帧：把世界给模组看，取改了的方块，收后台出好的网格。`loaded` = 世界加载完了。
    pub fn update(&mut self, hooks: &sim::hooks::Hooks, streamer: &mut world::stream::Streamer, camera: (i32, i32), player: DVec3, loaded: bool, pools: &jobs::Pools) {
        profile::zone!("sub_levels_update");
        // 没有模组时也取走，免得越积越多
        let changed: Vec<[i32; 3]> = streamer.store.changed.drain().collect();
        let source = self.source.get_or_insert_with(|| hooks.ext::<SubLevelSources>().and_then(|s| s.0).map(|f| f()));
        let Some(source) = source else { return };
        let (h, st) = (streamer.height(), &*streamer);
        source.update(&SubLevelFrame {
            changed: &changed,
            column: &|x, z| st.column(x, z),
            block: &|p| st.block(p.x, p.y, p.z),
            view: st.view(),
            ys: (h.ys().start, h.ys().end - 1),
            void: h.void(),
            camera,
            player,
            loaded,
        });
        let now = source.sub_levels(Instant::now());
        // 没有了的：删掉它的区段和干格子表。
        let alive: std::collections::HashSet<u32> = now.iter().map(|b| b.id.index).collect();
        let gone: Vec<u32> = self.bodies.keys().copied().filter(|k| !alive.contains(k)).collect();
        for k in gone {
            let s = self.bodies.remove(&k).unwrap();
            self.removals.extend(s.keys);
            if s.dry.is_some() {
                self.dry_uploads.push((k, None));
            }
        }
        // 版本变了的：向模组取方块。
        let mut want = Vec::new();
        for b in &now {
            let s = self.bodies.entry(b.id.index).or_insert_with(|| Body {
                id: b.id,
                versions: (u32::MAX, u32::MAX),
                pending: false,
                keys: Vec::new(),
                glass: Vec::new(),
                lamps: Vec::new(),
                dry: None,
            });
            if s.id != b.id {
                // 下标给别的用了：旧的区段先删。
                self.removals.append(&mut s.keys);
                *s = Body { id: b.id, versions: (u32::MAX, u32::MAX), pending: false, keys: Vec::new(), glass: Vec::new(), lamps: Vec::new(), dry: None };
            }
            if !self.hold && !s.pending && s.versions != b.versions {
                s.pending = true;
                want.push((b.id, b.versions));
            }
        }
        if !want.is_empty() {
            source.fetch(want, self.fetched.0.clone());
        }
        // 取到的方块：后台出网格、算光照。
        while let Ok(f) = self.fetched.1.try_recv() {
            let (tx, light) = (self.built.0.clone(), source.light());
            pools.background.spawn(move || {
                let _ = tx.send(build(f, light));
            });
        }
        while let Ok(b) = self.built.1.try_recv() {
            let Some(s) = self.bodies.get_mut(&b.id.index) else { continue };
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
                Some(m) => {
                    self.dry_uploads.push((b.id.index, Some(m.codes.clone())));
                    s.dry = Some(m);
                }
                None => {
                    if s.dry.take().is_some() {
                        self.dry_uploads.push((b.id.index, None));
                    }
                }
            }
        }
    }

    /// 这一帧给渲染的：每一块的变换、要换的干格子表、灯、玻璃（加在 glass 后面）。
    pub fn frame(&mut self, cam_pos: DVec3, glass: &mut (Arc<Vec<u64>>, Vec<GlassSection>, u64)) -> (Vec<BodyDraw>, Vec<(u32, Option<Arc<Vec<u8>>>)>, Vec<[i32; 4]>) {
        profile::zone!("sub_levels_frame");
        let dry = std::mem::take(&mut self.dry_uploads);
        let now = self.source.iter().flatten().flat_map(|s| s.sub_levels(Instant::now())).collect::<Vec<_>>();
        if now.is_empty() {
            return (Vec::new(), dry, Vec::new());
        }
        let n = now.iter().map(|b| b.id.index as usize + 1).max().unwrap_or(0).min(gfx::MAX_BODIES);
        let mut bodies = vec![BodyDraw::default(); n];
        let mut lamps = Vec::new();
        let mut extra: Vec<u64> = Vec::new();
        let mut extra_sections = Vec::new();
        for b in &now {
            let k = b.id.index as usize;
            if k >= n {
                continue;
            }
            let rot = DMat3::from_quat(b.rot);
            let rf = Mat3::from_quat(b.rot.as_quat());
            let t = b.origin - cam_pos;
            // 世界包围盒（相对相机）。
            let (lo, hi) = (b.lo.as_dvec3(), (b.hi + 1).as_dvec3());
            let c = rot * ((lo + hi) * 0.5) + t;
            let e = DMat3::from_cols(rot.x_axis.abs(), rot.y_axis.abs(), rot.z_axis.abs()) * ((hi - lo) * 0.5);
            let body = self.bodies.get(&b.id.index);
            bodies[k] = BodyDraw {
                rot: [rf.row(0).to_array(), rf.row(1).to_array(), rf.row(2).to_array()],
                pos: t.as_vec3().to_array(),
                aabb: ((c - e).as_vec3().to_array(), (c + e).as_vec3().to_array()),
                dry: body.and_then(|s| s.dry.as_ref()).map(|m| DryDraw {
                    lo: m.lo.to_array(),
                    dim: m.dim.to_array(),
                    base: m.base,
                    scale: m.scale,
                    level: b.water_level,
                }),
            };
            let Some(body) = body else { continue };
            let dist = (c.length() - e.length()).max(0.0);
            // 灯：发光方块的世界格子。
            if dist < LAMP_RANGE {
                for &(p, level) in &body.lamps {
                    let w = b.origin + rot * (p.as_dvec3() + 0.5);
                    lamps.push([w.x.floor() as i32, w.y.floor() as i32, w.z.floor() as i32, level as i32]);
                }
            }
            // 玻璃：每个区段按到相机的远近从远到近。
            if dist < GLASS_RANGE {
                let cam_local = (rot.transpose() * -t).as_vec3();
                let mut secs: Vec<(f32, &(IVec3, Vec<(u64, [f32; 3])>))> =
                    body.glass.iter().map(|g| ((g.0.as_vec3() * 16.0 + 8.0 - cam_local).length_squared(), g)).collect();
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

    /// 可以开始跑分了：模组要摆的都摆好了，网格也出好了。
    pub fn settled(&self) -> bool {
        self.source.iter().flatten().all(|s| s.settled()) && self.bodies.values().all(|s| s.versions.0 != u32::MAX && !s.pending)
    }

    /// 统计：有几块、模组每步耗时（毫秒）。
    pub fn stats(&self) -> (usize, f32) {
        (self.bodies.len(), self.source.iter().flatten().map(|s| s.step_ms()).sum())
    }
}

fn key(index: u32, s: IVec3) -> [i32; 4] {
    [-1 - index as i32, s.x, s.y, s.z]
}

/// 出网格、算光照（后台线程）。
fn build(f: SubLevelBlocks, light: fn(&[(IVec3, Section)]) -> LightPages) -> Built {
    profile::zone!("sub_level_mesh");
    let map: HashMap<IVec3, &Section> = f.sections.iter().map(|(s, sec)| (*s, sec)).collect();
    let mut pages: HashMap<IVec3, Vec<u32>> = light(&f.sections).into_iter().collect();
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
        meshes.push(TerrainMesh { key: key(f.id.index, *s), origin: o.to_array(), scale: 0, faces: m.faces, counts: m.counts, body: f.id.index + 1, light: pages.remove(s) });
    }
    Built { id: f.id, versions: f.versions, meshes, glass, lamps, dry: f.dry }
}
