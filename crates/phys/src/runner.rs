//! 物理线程：固定 60 Hz 跑 `World::step`，每步发布一份快照给渲染和游戏逻辑读。
//!
//! - 外面要改物理世界（加物体、改方块、施力），发一个闭包进来，下一步开始前统一执行；
//! - 快照里每个物体有上一步和这一步的位姿 + 这一步结束的时刻，渲染按当前时间插值，每帧都顺滑；
//! - 落后超过 5 步就丢掉欠的步数，不追（防止越慢越卡的死循环）。

use crate::World;
use crate::body::{BodyId, Pose, State};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub type Command = Box<dyn FnOnce(&mut World) + Send>;

#[derive(Clone, Debug)]
pub struct BodySnap {
    pub id: BodyId,
    pub prev: Pose,
    pub cur: Pose,
    pub state: State,
    /// 局部格子的包围盒（含）。
    pub lo: glam::IVec3,
    pub hi: glam::IVec3,
    /// 方块改过几次、溢出高度重算过几次：变了渲染端才重新取方块 / 干格子表。
    pub blocks_version: u32,
    pub dry_version: u32,
    /// 船中心那一列的水面（局部高度）；附近没水是 −∞。
    pub water_level: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub step: u64,
    /// 这一步算完的时刻。
    pub at: Option<Instant>,
    pub bodies: Vec<BodySnap>,
    /// 这一步花了多少毫秒。
    pub step_ms: f32,
    /// 累计丢掉的步数（跟不上时）。
    pub dropped: u64,
}

impl Snapshot {
    /// 按当前时间插值出的位姿：t = (now − at) / dt，夹在 [0,1]。
    pub fn pose_at(&self, i: usize, now: Instant) -> Pose {
        let b = &self.bodies[i];
        let t = self.at.map_or(1.0, |at| (now.saturating_duration_since(at).as_secs_f64() * crate::HZ).clamp(0.0, 1.0));
        Pose::lerp(&b.prev, &b.cur, t)
    }
}

pub struct Runner {
    tx: Sender<Command>,
    snap: Arc<Mutex<Arc<Snapshot>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    handle: Option<JoinHandle<World>>,
}

impl Runner {
    /// 没有地形（测试、太空）。
    pub fn start(world: World) -> Self {
        Self::start_with(world, Arc::new(crate::terrain::Empty))
    }

    /// 带地形跑：每步 `step_with(terrain)`。terrain 在物理线程上读，要自己保证线程安全。
    pub fn start_with(world: World, terrain: Arc<dyn crate::terrain::Terrain + Send>) -> Self {
        let (tx, rx) = channel::<Command>();
        let snap = Arc::new(Mutex::new(Arc::new(Snapshot::default())));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (s, st) = (snap.clone(), stop.clone());
        let handle = std::thread::Builder::new().name("phys".into()).spawn(move || run(world, terrain, rx, s, st)).expect("开物理线程失败");
        Self { tx, snap, stop, handle: Some(handle) }
    }

    /// 下一步开始前在物理线程上执行 f。
    pub fn send(&self, f: impl FnOnce(&mut World) + Send + 'static) {
        let _ = self.tx.send(Box::new(f));
    }

    /// 最新的快照（拿到的是共享指针，读多久都不挡物理线程）。
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.snap.lock().unwrap().clone()
    }

    /// 停下物理线程，把世界拿回来（存盘用）。
    pub fn stop(mut self) -> World {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.handle.take().unwrap().join().expect("物理线程崩了")
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn run(mut world: World, terrain: Arc<dyn crate::terrain::Terrain + Send>, rx: Receiver<Command>, snap: Arc<Mutex<Arc<Snapshot>>>, stop: Arc<std::sync::atomic::AtomicBool>) -> World {
    let dt = Duration::from_secs_f64(crate::DT);
    let mut next = Instant::now();
    let mut prev: Vec<Option<Pose>> = Vec::new();
    let mut dropped = 0u64;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let now = Instant::now();
        if now < next {
            std::thread::sleep(next - now);
            continue;
        }
        let behind = ((now - next).as_secs_f64() / crate::DT) as u64;
        if behind > 5 {
            dropped += behind;
            next = now;
        }
        next += dt;

        while let Ok(f) = rx.try_recv() {
            f(&mut world);
        }

        // 记下这一步之前的位姿（新物体的"上一步"就是它自己）。
        prev.resize(world.hot.len(), None);
        for id in world.ids() {
            prev[id.index as usize] = world.pose(id);
        }
        let t = Instant::now();
        world.step_with(&*terrain);
        let step_ms = t.elapsed().as_secs_f32() * 1000.0;

        let bodies = world
            .ids()
            .filter_map(|id| {
                let cur = world.pose(id)?;
                let c = world.cold(id)?;
                Some(BodySnap {
                    id,
                    prev: prev[id.index as usize].unwrap_or(cur),
                    cur,
                    state: world.hot(id)?.state,
                    lo: c.grid.min,
                    hi: c.grid.max,
                    blocks_version: c.blocks_version,
                    dry_version: c.dry_version,
                    water_level: c.water_level as f32,
                })
            })
            .collect();
        *snap.lock().unwrap() = Arc::new(Snapshot { step: world.steps, at: Some(Instant::now()), bodies, step_ms, dropped });
    }
    world
}
