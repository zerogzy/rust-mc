//! 船接进客户端：物理线程、地形镜像（见 `docs/物理/P5接入方案.md`）。
//!
//! - 物理线程（`phys::runner`）读地形用 `Cols`：客户端加载着的列的镜像（共享 `Arc<Column>`，不复制方块）。
//!   每 8 帧按视距对一遍；改方块的区段当帧更新并通知物理。没加载的列返回 None（物理当"还没加载"，不当空气）。
//! - 方块和干格子表到物理线程上取，光照用 `phys::light`；出网格、画由引擎做。

use glam::{DQuat, DVec3, IVec3};
use modapi::BlockId;
use modapi::building::world::fast::Map;
use modapi::client::sub_level::{Column, DryCells, LightPages, Section, SubLevel, SubLevelBlocks, SubLevelFrame, SubLevelId, SubLevelSource};
use phys::BodyId;
use phys::runner::{Runner, Snapshot};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

/// 测试视图要放几艘、放不放在水面上。
static WANT: Mutex<Option<(usize, bool)>> = Mutex::new(None);

pub fn want(n: usize, sea: bool) {
    *WANT.lock().unwrap() = Some((n, sea));
}

/// 物理线程看到的地形：客户端加载着的列。
#[derive(Default)]
struct Cols(RwLock<Map<(i32, i32), Arc<Column>>>);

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

/// 一个世界里的船。
#[derive(Default)]
pub struct Ships {
    runner: Option<Runner>,
    cols: Arc<Cols>,
    snap: Arc<Snapshot>,
    frame: u64,
    /// 测试视图放了几艘、什么时候放的。
    test: Option<(usize, Instant)>,
}

impl Drop for Ships {
    fn drop(&mut self) {
        if let Some(r) = self.runner.take() {
            std::thread::spawn(move || drop(r.stop()));
        }
    }
}

impl Ships {
    fn runner(&mut self) -> &Runner {
        let cols = self.cols.clone();
        self.runner.get_or_insert_with(|| Runner::start_with(phys::World::new(), cols))
    }

    /// 放一艘船：blocks 是局部坐标，origin 是局部 (0,0,0) 在世界里的位置。
    pub fn spawn(&mut self, blocks: Vec<(IVec3, BlockId)>, origin: DVec3, rot: DQuat) {
        self.runner().send(move |w| {
            w.add(blocks, origin, rot);
        });
    }

    /// 测试、基准：在 center 周围放 n 艘随机船（约 3000 方块），排成方阵，船底在 y。
    fn spawn_test(&mut self, n: usize, center: DVec3, y: f64) {
        let side = (n as f64).sqrt().ceil() as usize;
        let gap = 90.0;
        for i in 0..n {
            let ship = phys::shipgen::random_ship(i as u64, 3000);
            let lo = ship.iter().fold(IVec3::MAX, |m, (p, _)| m.min(*p));
            let hi = ship.iter().fold(IVec3::MIN, |m, (p, _)| m.max(*p));
            let mid = (lo + hi + 1).as_dvec3() * 0.5;
            let at = DVec3::new(center.x + ((i % side) as f64 - side as f64 / 2.0) * gap, y, center.z + ((i / side) as f64 - side as f64 / 2.0) * gap + 40.0);
            let rot = DQuat::from_rotation_y(i as f64 * 2.399);
            let origin = at - rot * DVec3::new(mid.x, lo.y as f64, mid.z);
            self.spawn(ship, origin, rot);
        }
        self.test = Some((n, Instant::now()));
    }

    /// 改过的列当帧换；其余每 8 帧按视距对一遍（新加载的、卸载的）。
    fn mirror(&mut self, level: &SubLevelFrame) {
        let Some(runner) = self.runner.as_ref() else { return };
        if !level.changed.is_empty() {
            let mut g = self.cols.0.write().unwrap();
            for c in level.changed {
                match (level.column)(c[0], c[2]) {
                    Some(col) => g.insert((c[0], c[2]), col),
                    None => g.remove(&(c[0], c[2])),
                };
            }
            drop(g);
            let list = level.changed.to_vec();
            runner.send(move |w| {
                for s in list {
                    w.terrain_changed(IVec3::from(s));
                }
            });
        }
        if self.frame % 8 != 0 {
            return;
        }
        let (r, cam) = (level.view + 2, level.camera);
        let mut g = self.cols.0.write().unwrap();
        let mut loaded = false;
        g.retain(|k, _| (k.0 - cam.0).abs() <= r && (k.1 - cam.1).abs() <= r);
        for dz in -r..=r {
            for dx in -r..=r {
                let k = (cam.0 + dx, cam.1 + dz);
                match (level.column)(k.0, k.1) {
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
}

fn id(b: BodyId) -> SubLevelId {
    SubLevelId { index: b.index, generation: b.generation }
}

fn light(s: &[(IVec3, Section)]) -> LightPages {
    phys::light::ship_light(s).pages
}

impl SubLevelSource for Ships {
    fn update(&mut self, level: &SubLevelFrame) {
        self.frame += 1;
        if level.loaded
            && let Some((n, sea)) = WANT.lock().unwrap().take()
        {
            // 放在玩家脚下的水面上，或者头上 20 格（落下来）
            let p = level.player;
            let (x, z) = (p.x.floor() as i32, p.z.floor() as i32);
            let reg = modapi::building::world::blocks::reg();
            let water = (level.ys.0..=level.ys.1).rev().find(|&y| (level.block)(IVec3::new(x, y, z)).is_some_and(|b| reg.state(b).water()));
            self.spawn_test(n, p, water.filter(|_| sea).map_or(p.y + 20.0, |w| w as f64 + 1.0));
        }
        self.mirror(level);
        let Some(runner) = self.runner.as_ref() else { return };
        self.snap = runner.snapshot();
        // 掉出世界的船拆掉（Entity.onBelowWorld）
        let lost: Vec<BodyId> = self.snap.bodies.iter().filter(|b| b.cur.origin.y < level.void).map(|b| b.id).collect();
        if !lost.is_empty() {
            runner.send(move |w| {
                for id in lost {
                    w.remove(id);
                }
            });
        }
    }

    fn sub_levels(&self, now: Instant) -> Vec<SubLevel> {
        let at = |(i, b): (usize, &phys::runner::BodySnap)| {
            let pose = self.snap.pose_at(i, now);
            SubLevel { id: id(b.id), origin: pose.origin, rot: pose.rot, lo: b.lo, hi: b.hi, versions: (b.blocks_version, b.dry_version), water_level: b.water_level }
        };
        self.snap.bodies.iter().enumerate().map(at).collect()
    }

    fn fetch(&mut self, want: Vec<(SubLevelId, (u32, u32))>, out: Sender<SubLevelBlocks>) {
        self.runner().send(move |w| {
            for (id, versions) in want {
                let b = BodyId { index: id.index, generation: id.generation };
                if !w.exists(b) {
                    continue;
                }
                let sections = w.sections(b);
                let dry = w.dry_mask(b).map(|m| DryCells { lo: m.lo, dim: m.dim, base: m.base, scale: m.scale, codes: Arc::new(m.codes) });
                let _ = out.send(SubLevelBlocks { id, versions, sections, dry });
            }
        });
    }

    fn light(&self) -> fn(&[(IVec3, Section)]) -> LightPages {
        light
    }

    fn step_ms(&self) -> f32 {
        self.snap.step_ms
    }

    /// 测试视图放的船都在了，再过 5 秒（落定）。
    fn settled(&self) -> bool {
        WANT.lock().unwrap().is_none() && self.test.is_none_or(|(n, at)| self.snap.bodies.len() >= n && at.elapsed() > Duration::from_secs(5))
    }
}
