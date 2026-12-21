//! 物理基准（不开窗口）。设计稿第十五节的基准场景，现在有：
//!
//!   phys_bench [--bodies 1000] [--blocks 3000] [--seconds 10] [--land-seconds 20] [--pile 200] [--pile-seconds 30] [--sea 500] [--sea-seconds 30] [--out 目录]
//!
//! 1. fly：N 艘随机船在高空，随机初速度和角速度，重力下自由飞，测每步耗时（P3 起船和船在空中会撞上）；
//! 2. rest：同样的船，没有重力、速度为零，1 秒后应该全部睡下，测睡着以后每步的耗时；
//! 3. edit：在船上随机改 10 万个方块（加、删、换），测单次改方块（含重心、惯性张量更新）的耗时；
//! 4. thread：开物理线程按 60 Hz 跑 3 秒，看实际步频、丢步数、快照耗时；
//! 5. land（P2，基准 2）：程序生成的丘陵地形，N 艘从地面上方约 20 格落下，测每步耗时、睡下的数量、最深穿透、有没有掉进地里。
//! 6. pile（P3，基准 3）：200 艘排成 10 层、每层 4×5，层与层错开半格，从一块平地上空一起落下堆成一堆，
//!    测每步耗时、物体对和岛的个数、船对船最深穿透、睡下的数量。
//! 7. sea（P4，基准 4）：500 艘落进海里（海床 y ≤ 40，水 41..62），测每步耗时、浮力那段的耗时、睡下的数量、
//!    沉底的数量（碰到海床的算沉底）、漂着的船的平均吃水。
//!
//! 结果打印出来，同时写一份 JSON 到 `crates/phys/bench-results/`。

use glam::{DQuat, DVec3, IVec3};
use phys::shipgen::{Rng, random_ship};
use phys::terrain::Terrain;
use phys::{BodyId, State, World};
use std::sync::Arc;
use world::section::Section;
use rayon::prelude::*;
use serde::Serialize;
use std::time::Instant;

#[derive(Serialize)]
struct Report {
    bodies: usize,
    blocks_per_body_target: usize,
    blocks_total: usize,
    threads: usize,
    build_ms: f64,
    add_ms_per_body: f64,
    fly: profile::Dist,
    /// fly 各段平均耗时（毫秒）：收集要用的地形区段、建/清地形缓存、各物体检测求解。
    fly_parts: [f32; 5],
    rest_after_sleep: profile::Dist,
    asleep_after_rest: usize,
    edit_us_per_block: f64,
    thread_steps_per_sec: f64,
    thread_dropped: u64,
    thread_step: profile::Dist,
    land: Option<Land>,
    pile: Option<Pile>,
    sea: Option<Sea>,
}

#[derive(Serialize)]
struct Sea {
    bodies: usize,
    seconds: f64,
    step: profile::Dist,
    step_settled: profile::Dist,
    per_second: Vec<f32>,
    /// 各段平均耗时（毫秒）：收集区段 / 地形缓存 / 物体 / 船对船 / 水和空气。
    parts: [f32; 5],
    asleep_at_end: usize,
    asleep_by_second: Vec<(u64, usize)>,
    /// 结束时碰到海床的（沉了，或者太重浮不起来）。
    sunk: usize,
    /// 漂着的船：吃水（船最低点到水面）的平均和最大，船底最低点在水面以上多高的最大值（没碰到水的）。
    floating: usize,
    draft_avg: f64,
    draft_max: f64,
    /// 结束时速度 max(|v|, |ω|) 的分布：< 0.05 / < 0.2 / < 1 / 更快。
    speed_at_end: [usize; 4],
}

/// 海：y ≤ 40 是石头，41..=62 是水（最上面一格水源高 8/9，水面 y = 62.89）。
struct Ocean;
const SEA_LEVEL: f64 = 62.0 + 8.0 / 9.0;
impl Terrain for Ocean {
    fn section(&self, s: IVec3) -> Option<Arc<Section>> {
        if s.y * 16 > 62 {
            return Some(phys::terrain::air());
        }
        let (stone, water) = (world::id_of("stone").unwrap(), world::id_of("water").unwrap());
        Some(Arc::new(Section::from_fn(|i| {
            let y = s.y * 16 + (i >> 8) as i32;
            if y <= 40 { stone } else if y <= 62 { water } else { world::AIR }
        })))
    }
}

#[derive(Serialize)]
struct Pile {
    bodies: usize,
    seconds: f64,
    step: profile::Dist,
    step_settled: profile::Dist,
    per_second: Vec<f32>,
    /// 各段平均耗时（毫秒）：收集区段 / 地形缓存 / 物体 / 船对船。
    parts: [f32; 5],
    asleep_at_end: usize,
    asleep_by_second: Vec<(u64, usize)>,
    /// 整个过程里：物体对最多几个、有接触的对最多几个、最大的岛有几个物体。
    max_pairs: u32,
    max_contact_pairs: u32,
    max_island_bodies: u32,
    /// 船对船最深穿透（结束时 / 全程）。
    max_pair_penetration: f64,
    max_pair_penetration_ever: f64,
    /// 船对地形最深穿透（结束时）。
    max_terrain_penetration: f64,
    fell_through: usize,
    /// 结束时速度 max(|v|, |ω|) 的分布：< 0.05 / < 0.2 / < 1 / 更快。
    speed_at_end: [usize; 4],
}

/// 平地：y ≤ 63 是石头。
struct Flat;
impl Terrain for Flat {
    fn section(&self, s: IVec3) -> Option<Arc<Section>> {
        if s.y * 16 > 63 {
            return Some(phys::terrain::air());
        }
        let stone = world::id_of("stone").unwrap();
        Some(Arc::new(Section::from_fn(|i| if s.y * 16 + (i >> 8) as i32 <= 63 { stone } else { world::AIR })))
    }
}

#[derive(Serialize)]
struct Land {
    seconds: f64,
    step: profile::Dist,
    /// 落地后（最后 3 秒）的每步耗时。
    step_settled: profile::Dist,
    asleep_at_end: usize,
    awake_at_end: usize,
    contacts_at_end: usize,
    /// 最后一步所有接触里最深的穿透（格，正数）。
    max_penetration: f64,
    /// 整个过程中出现过的最深穿透。
    max_penetration_ever: f64,
    fell_through: usize,
    terrain_sections_cached: usize,
    /// 平均每步做几次碰撞检测（其余醒着的物体沿用上一次的接触）。
    detections_per_step: f64,
    /// (第几秒, 睡下的个数)。
    asleep_by_second: Vec<(u64, usize)>,
    /// 各段平均耗时（毫秒）。
    parts: [f32; 5],
    /// 每一秒里平均每步耗时（毫秒）。
    per_second: Vec<f32>,
}

/// 丘陵：高度在 58..70 之间起伏，最陡处坡度约 0.2，下面全是石头，表面一层草。生成过的区段记下来（像游戏里已加载的区块）。
#[derive(Default)]
struct Hills(std::sync::RwLock<world::fast::Map<IVec3, Arc<Section>>>);

fn hill_height(x: i32, z: i32) -> i32 {
    let (x, z) = (x as f64, z as f64);
    (64.0 + 4.0 * (x / 40.0).sin() * (z / 50.0).cos() + 2.0 * ((x + z) / 25.0).sin()).floor() as i32
}

impl Terrain for Hills {
    fn section(&self, s: IVec3) -> Option<Arc<Section>> {
        if s.y * 16 > 80 {
            return Some(phys::terrain::air());
        }
        if let Some(sec) = self.0.read().unwrap().get(&s) {
            return Some(sec.clone());
        }
        let sec = Self::generate(s);
        self.0.write().unwrap().insert(s, sec.clone());
        Some(sec)
    }
}

impl Hills {
    fn generate(s: IVec3) -> Arc<Section> {
        let stone = world::id_of("stone").unwrap();
        let grass = world::id_of("grass_block").unwrap();
        Arc::new(Section::from_fn(|i| {
            let p = s * 16 + IVec3::new((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32);
            let h = hill_height(p.x, p.z);
            if p.y < h {
                stone
            } else if p.y == h {
                grass
            } else {
                world::AIR
            }
        }))
    }
}

fn main() {
    let mut bodies = 1000usize;
    let mut blocks = 3000usize;
    let mut seconds = 10.0f64;
    let mut land_seconds = 20.0f64;
    let mut pile_n = 200usize;
    let mut pile_seconds = 30.0f64;
    let mut sea_n = 500usize;
    let mut sea_seconds = 30.0f64;
    let mut out = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/bench-results"));
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut v = || it.next().unwrap_or_default();
        match a.as_str() {
            "--bodies" => bodies = v().parse().unwrap(),
            "--blocks" => blocks = v().parse().unwrap(),
            "--seconds" => seconds = v().parse().unwrap(),
            "--land-seconds" => land_seconds = v().parse().unwrap(),
            "--pile" => pile_n = v().parse().unwrap(),
            "--pile-seconds" => pile_seconds = v().parse().unwrap(),
            "--sea" => sea_n = v().parse().unwrap(),
            "--sea-seconds" => sea_seconds = v().parse().unwrap(),
            "--out" => out = v().into(),
            _ => panic!("不认识的参数 {a}"),
        }
    }
    let threads = rayon::current_num_threads();
    println!("物理基准：{bodies} 艘 × 约 {blocks} 方块，{seconds} 秒，rayon {threads} 线程");

    // 生成船（并行）。
    let t = Instant::now();
    let ships: Vec<_> = (0..bodies).into_par_iter().map(|i| random_ship(i as u64, blocks)).collect();
    let build_ms = t.elapsed().as_secs_f64() * 1000.0;
    let blocks_total: usize = ships.iter().map(|s| s.len()).sum();
    println!("生成：{build_ms:.0} ms，共 {blocks_total} 方块");

    // 放进世界：排成方阵，间隔 80 格。
    let side = (bodies as f64).sqrt().ceil() as usize;
    let place = |w: &mut World, rng: &mut Rng| -> (Vec<BodyId>, f64) {
        let t = Instant::now();
        let ids: Vec<_> = ships
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let at = DVec3::new((i % side) as f64 * 80.0, 400.0 + rng.range(-20.0, 20.0), (i / side) as f64 * 80.0);
                let rot = DQuat::from_rotation_y(rng.range(0.0, 6.28));
                w.add(s.iter().copied(), at, rot).expect("空船")
            })
            .collect();
        (ids, t.elapsed().as_secs_f64() * 1000.0 / bodies as f64)
    };

    // 1. fly
    let mut rng = Rng::new(1);
    let mut w = World::new();
    let (ids, add_ms_per_body) = place(&mut w, &mut rng);
    println!("加进世界：每艘 {:.3} ms（含质量属性）", add_ms_per_body);
    for &id in &ids {
        let h = w.hot_mut(id).unwrap();
        h.vel = DVec3::new(rng.range(-10.0, 10.0), rng.range(-2.0, 8.0), rng.range(-10.0, 10.0));
        h.ang = DVec3::new(rng.range(-1.0, 1.0), rng.range(-1.0, 1.0), rng.range(-1.0, 1.0));
    }
    let steps = (seconds * phys::HZ) as usize;
    let (fly, fly_parts) = time_steps(&mut w, steps);
    println!(
        "fly：每步 平均 {:.4} ms，p99 {:.4} ms，最慢 {:.4} ms（收集区段 {:.3} / 地形缓存 {:.3} / 物体 {:.3} / 船对船 {:.3}）",
        fly.avg, fly.p99, fly.max, fly_parts[0], fly_parts[1], fly_parts[2], fly_parts[3]
    );

    // 2. rest
    let mut w = World::new();
    w.gravity = DVec3::ZERO;
    let _ = place(&mut w, &mut Rng::new(2));
    for _ in 0..phys::world::SLEEP_STEPS as usize + 1 {
        w.step();
    }
    let asleep = w.hot.iter().filter(|h| h.alive && h.state == State::Asleep).count();
    let (rest, _) = time_steps(&mut w, steps);
    println!("rest：{asleep}/{bodies} 睡下；之后每步 平均 {:.4} ms", rest.avg);

    // 3. edit：每次在随机一艘船的包围盒里改一格。
    let planks = world::id_of("oak_planks").unwrap();
    let iron = world::id_of("iron_block").unwrap();
    let mut r = Rng::new(3);
    let n_edits = 100_000;
    let bounds: Vec<(IVec3, IVec3)> = ships
        .iter()
        .map(|s| (s.iter().fold(IVec3::MAX, |m, (p, _)| m.min(*p)), s.iter().fold(IVec3::MIN, |m, (p, _)| m.max(*p))))
        .collect();
    let targets: Vec<(BodyId, IVec3, world::BlockId)> = (0..n_edits)
        .map(|_| {
            let id = ids[(r.next_u64() % ids.len() as u64) as usize];
            let g = bounds[id.index as usize];
            let p = IVec3::new(
                g.0.x + (r.next_u64() % (g.1.x - g.0.x + 1) as u64) as i32,
                g.0.y + (r.next_u64() % (g.1.y - g.0.y + 1) as u64) as i32,
                g.0.z + (r.next_u64() % (g.1.z - g.0.z + 1) as u64) as i32,
            );
            let b = match r.next_u64() % 3 {
                0 => world::AIR,
                1 => planks,
                _ => iron,
            };
            (id, p, b)
        })
        .collect();
    let mut w = World::new();
    let (ids2, _) = place(&mut w, &mut Rng::new(4));
    assert_eq!(ids, ids2);
    let t = Instant::now();
    for &(id, p, b) in &targets {
        w.set_block(id, p, b);
    }
    let edit_us = t.elapsed().as_secs_f64() * 1e6 / n_edits as f64;
    println!("edit：每次改方块 {edit_us:.3} µs");

    // 4. thread
    let mut w = World::new();
    let (ids3, _) = place(&mut w, &mut Rng::new(5));
    let mut rng = Rng::new(6);
    for &id in &ids3 {
        let h = w.hot_mut(id).unwrap();
        h.vel = DVec3::new(rng.range(-10.0, 10.0), 0.0, rng.range(-10.0, 10.0));
        h.ang = DVec3::new(0.0, rng.range(-1.0, 1.0), 0.0);
    }
    let runner = phys::runner::Runner::start(w);
    let t = Instant::now();
    let mut last = 0;
    let mut step_ms = Vec::new();
    while t.elapsed().as_secs_f64() < 3.0 {
        let s = runner.snapshot();
        if s.step != last {
            last = s.step;
            step_ms.push(s.step_ms);
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let snap = runner.snapshot();
    let rate = snap.step as f64 / t.elapsed().as_secs_f64();
    let dropped = snap.dropped;
    let _ = runner.stop();
    let thread_step = profile::Dist::of(&step_ms);
    println!("thread：{rate:.1} 步/秒，丢步 {dropped}，每步 平均 {:.4} ms", thread_step.avg);

    // 5. land
    let mut w = World::new();
    let mut rng = Rng::new(7);
    for (i, ship) in ships.iter().enumerate() {
        let (lo, hi) = ship.iter().fold((IVec3::MAX, IVec3::MIN), |(a, b), (p, _)| (a.min(*p), b.max(*p)));
        let (cx, cz) = ((i % side) as f64 * 80.0, (i / side) as f64 * 80.0);
        let rot = DQuat::from_rotation_y(rng.range(0.0, 6.28)) * DQuat::from_rotation_x(rng.range(-0.15, 0.15));
        // 船的中心对着 (cx, cz)，船底在这一片最高的地面上方 20 格。
        let mid = (lo + hi + 1).as_dvec3() * 0.5;
        let r = (hi - lo + 1).as_dvec3().length() * 0.5;
        let mut top = i32::MIN;
        for x in (cx - r) as i32..=(cx + r) as i32 {
            for z in (cz - r) as i32..=(cz + r) as i32 {
                top = top.max(hill_height(x, z));
            }
        }
        let at = DVec3::new(cx, top as f64 + 1.0 + 20.0 + r, cz) - rot * mid;
        w.add(ship.iter().copied(), at, rot).expect("空船");
    }
    let land_steps = (land_seconds * phys::HZ) as usize;
    let settled_from = land_steps.saturating_sub(180);
    let mut detections = 0u64;
    let mut land_parts = [0.0f32; 5];
    let mut asleep_by_second = Vec::new();
    let hills = Hills::default();
    let mut ms = Vec::with_capacity(land_steps);
    let mut worst_ever: f64 = 0.0;
    for _ in 0..land_steps {
        let t = Instant::now();
        w.step_with(&hills);
        ms.push(t.elapsed().as_secs_f32() * 1000.0);
        detections += w.detections as u64;
        for k in 0..5 {
            land_parts[k] += w.timings[k] / land_steps as f32;
        }
        if w.steps % 300 == 0 {
            asleep_by_second.push((w.steps / 60, w.counts().1));
        }
        for id in w.ids().collect::<Vec<_>>() {
            for c in w.contacts(id) {
                worst_ever = worst_ever.max(-c.sep0);
            }
        }
    }
    let ids_l: Vec<BodyId> = w.ids().collect();
    let mut worst: f64 = 0.0;
    let mut n_contacts = 0;
    let mut fell = 0;
    for &id in &ids_l {
        let cs = w.contacts(id);
        n_contacts += cs.len();
        for c in cs {
            worst = worst.max(-c.sep0);
        }
        // 掉进地里：重心在地面以下。
        let p = w.hot(id).unwrap().pos;
        if p.y < hill_height(p.x.floor() as i32, p.z.floor() as i32) as f64 {
            fell += 1;
        }
    }
    let (awake, asleep_l, _) = w.counts();
    let land = Land {
        seconds: land_steps as f64 / phys::HZ,
        step: profile::Dist::of(&ms),
        step_settled: profile::Dist::of(&ms[settled_from..]),
        asleep_at_end: asleep_l,
        awake_at_end: awake,
        contacts_at_end: n_contacts,
        max_penetration: worst,
        max_penetration_ever: worst_ever,
        fell_through: fell,
        terrain_sections_cached: w.cache.sections.len(),
        detections_per_step: detections as f64 / land_steps as f64,
        asleep_by_second: asleep_by_second.clone(),
        parts: land_parts,
        per_second: ms.chunks(60).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect(),
    };
    println!(
        "land：{:.0} 秒，每步 平均 {:.3} ms，p99 {:.3} ms，最慢 {:.3} ms；最后 3 秒平均 {:.3} ms",
        land.seconds, land.step.avg, land.step.p99, land.step.max, land.step_settled.avg
    );
    println!(
        "land：睡下 {asleep_l}，醒着 {awake}，接触点 {n_contacts}，最深穿透 {:.4}（全程 {:.4}），掉进地里 {fell}，每步检测 {:.0} 次",
        worst, worst_ever, land.detections_per_step
    );
    println!("land：每秒平均每步耗时 {:?}", land.per_second.iter().map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>());
    println!("land：睡下的个数（秒, 个）{:?}；各段平均（收集区段 / 地形缓存 / 物体 / 船对船）{:?} ms", asleep_by_second, land_parts);

    let pile = (pile_n > 0).then(|| run_pile(&ships, pile_n, pile_seconds));
    let sea = (sea_n > 0).then(|| run_sea(&ships, sea_n, sea_seconds));

    let report = Report {
        bodies,
        blocks_per_body_target: blocks,
        blocks_total,
        threads,
        build_ms,
        add_ms_per_body,
        fly,
        fly_parts,
        rest_after_sleep: rest,
        asleep_after_rest: asleep,
        edit_us_per_block: edit_us,
        thread_steps_per_sec: rate,
        thread_dropped: dropped,
        thread_step,
        land: Some(land),
        pile,
        sea,
    };
    std::fs::create_dir_all(&out).ok();
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let path = out.join(format!("p4-{stamp}.json"));
    profile::write_report(&path, &report).expect("写报告失败");
    println!("报告：{}", path.display());
}

/// 基准 3：n 艘船排成 10 层（每层 4×5，层与层错开半格），从平地上空落下堆成一堆。
fn run_pile(ships: &[Vec<(IVec3, world::BlockId)>], n: usize, seconds: f64) -> Pile {
    let mut w = World::new();
    let mut rng = Rng::new(8);
    let per_layer = 20;
    let used: Vec<_> = ships.iter().cycle().take(n).collect();
    let bounds: Vec<(IVec3, IVec3)> = used.iter().map(|ship| ship.iter().fold((IVec3::MAX, IVec3::MIN), |(a, b), (p, _)| (a.min(*p), b.max(*p)))).collect();
    // 按最大的那艘排间距（转一点角度也不会碰上）：同一层互不相碰，层与层之间也不相碰。
    let size = bounds.iter().fold(DVec3::ZERO, |m, (lo, hi)| m.max((*hi - *lo + 1).as_dvec3()));
    let (yaw, roll) = (0.08, 0.08);
    let col = size.x + yaw * size.z + 2.0;
    let row = size.z + yaw * size.x + 2.0;
    let dy = size.y + roll * size.x + 2.0;
    for (i, ship) in used.iter().enumerate() {
        let k = i % per_layer;
        let layer = i / per_layer;
        let (lo, hi) = bounds[i];
        let mid = (lo + hi + 1).as_dvec3() * 0.5;
        // 4 列 × 5 行；单数层整体错开半格，落下来正好压在下一层两艘船之间。
        let shift = if layer % 2 == 1 { DVec3::new(col * 0.5, 0.0, row * 0.5) } else { DVec3::ZERO };
        let c = DVec3::new((k % 4) as f64 * col, 0.0, (k / 4) as f64 * row) + shift;
        let rot = DQuat::from_rotation_y(rng.range(-yaw, yaw)) * DQuat::from_rotation_z(rng.range(-roll, roll));
        let y = 66.0 + layer as f64 * dy + (size.y - (hi.y - lo.y + 1) as f64) * 0.5;
        let at = DVec3::new(c.x, y, c.z) - rot * DVec3::new(mid.x, lo.y as f64 - (hi.y - lo.y + 1) as f64 * 0.0, mid.z) + DVec3::new(0.0, roll * size.x * 0.5, 0.0);
        w.add(ship.iter().copied(), at, rot).expect("空船");
    }
    println!("pile：船最大 {:.0}×{:.0}×{:.0}，列距 {col:.0}、行距 {row:.0}、层距 {dy:.0}", size.x, size.y, size.z);
    let steps = (seconds * phys::HZ) as usize;
    let mut ms = Vec::with_capacity(steps);
    let mut parts = [0.0f32; 5];
    let (mut max_pairs, mut max_contact, mut max_island) = (0, 0, 0);
    let mut worst_ever: f64 = 0.0;
    let mut asleep_by_second = Vec::new();
    let deepest = |w: &World| w.pairs().iter().flat_map(|p| p.list.iter()).fold(0.0f64, |m, c| m.max(-c.sep0));
    for _ in 0..steps {
        let t = Instant::now();
        w.step_with(&Flat);
        ms.push(t.elapsed().as_secs_f32() * 1000.0);
        for k in 0..5 {
            parts[k] += w.timings[k] / steps as f32;
        }
        let st = w.pair_stats;
        max_pairs = max_pairs.max(st[0]);
        max_contact = max_contact.max(st[1]);
        max_island = max_island.max(st[3]);
        worst_ever = worst_ever.max(deepest(&w));
        if w.steps % 300 == 0 {
            asleep_by_second.push((w.steps / 60, w.counts().1));
        }
    }
    let ids: Vec<BodyId> = w.ids().collect();
    // 结束时各物体速度 max(|v|, |ω|) 的分布：< 0.05（够安静）/ < 0.2 / < 1 / 更快（还在滑、在滚）。
    let mut moving = [0usize; 4];
    for &id in &ids {
        let h = w.hot(id).unwrap();
        let m = h.vel.length().max(h.ang.length());
        moving[[0.05, 0.2, 1.0, f64::MAX].iter().position(|&b| m < b).unwrap()] += 1;
    }
    let terrain_worst = ids.iter().flat_map(|&id| w.contacts(id).iter()).fold(0.0f64, |m, c| m.max(-c.sep0));
    let fell = ids.iter().filter(|&&id| w.hot(id).unwrap().pos.y < 64.0).count();
    let settled_from = steps.saturating_sub(180);
    let p = Pile {
        bodies: n,
        seconds,
        step: profile::Dist::of(&ms),
        step_settled: profile::Dist::of(&ms[settled_from..]),
        per_second: ms.chunks(60).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect(),
        parts,
        asleep_at_end: w.counts().1,
        asleep_by_second,
        max_pairs,
        max_contact_pairs: max_contact,
        max_island_bodies: max_island,
        max_pair_penetration: deepest(&w),
        max_pair_penetration_ever: worst_ever,
        max_terrain_penetration: terrain_worst,
        fell_through: fell,
        speed_at_end: moving,
    };
    println!(
        "pile：{n} 艘，{seconds:.0} 秒，每步 平均 {:.3} ms，p99 {:.3} ms，最慢 {:.3} ms；最后 3 秒平均 {:.3} ms",
        p.step.avg, p.step.p99, p.step.max, p.step_settled.avg
    );
    println!(
        "pile：睡下 {}；物体对最多 {}，有接触最多 {}，最大的岛 {} 艘；船对船最深穿透 {:.3}（全程 {:.3}），船对地 {:.3}，掉进地里 {}",
        p.asleep_at_end, p.max_pairs, p.max_contact_pairs, p.max_island_bodies, p.max_pair_penetration, p.max_pair_penetration_ever, p.max_terrain_penetration, p.fell_through
    );
    println!("pile：结束时速度分布（<0.05 / <0.2 / <1 / 更快）{:?}", p.speed_at_end);
    println!("pile：每秒平均每步耗时 {:?}", p.per_second.iter().map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>());
    println!("pile：睡下的个数（秒, 个）{:?}；各段平均（收集区段 / 地形缓存 / 物体 / 船对船）{:?} ms", p.asleep_by_second, p.parts);
    p
}

/// 跑 steps 步，返回每步耗时分布和各段平均耗时（收集区段、地形缓存、物体、船对船）。
fn time_steps(w: &mut World, steps: usize) -> (profile::Dist, [f32; 5]) {
    let mut ms = Vec::with_capacity(steps);
    let mut parts = [0.0f32; 5];
    let mut st = [0u64; 6];
    for _ in 0..steps {
        let t = Instant::now();
        w.step();
        ms.push(t.elapsed().as_secs_f32() * 1000.0);
        for k in 0..6 {
            st[k] += w.pair_stats[k] as u64;
        }
        for k in 0..5 {
            parts[k] += w.timings[k] / steps as f32;
        }
    }
    println!("  平均每步：物体对 {}，有接触 {}，船对船检测 {}，其中空的 {}", st[0] / steps as u64, st[1] / steps as u64, st[4] / steps as u64, st[5] / steps as u64);
    (profile::Dist::of(&ms), parts)
}

/// 基准 4：n 艘船排成方阵，船底离水面 1 格放下，落进海里。
fn run_sea(ships: &[Vec<(IVec3, world::BlockId)>], n: usize, seconds: f64) -> Sea {
    let mut w = World::new();
    let mut rng = Rng::new(9);
    let used: Vec<_> = ships.iter().cycle().take(n).collect();
    let bounds: Vec<(IVec3, IVec3)> = used.iter().map(|ship| ship.iter().fold((IVec3::MAX, IVec3::MIN), |(a, b), (p, _)| (a.min(*p), b.max(*p)))).collect();
    let size = bounds.iter().fold(DVec3::ZERO, |m, (lo, hi)| m.max((*hi - *lo + 1).as_dvec3()));
    let gap = size.x.max(size.z) * 1.15 + 2.0;
    let side = (n as f64).sqrt().ceil() as usize;
    let mut ids = Vec::with_capacity(n);
    for (i, ship) in used.iter().enumerate() {
        let (lo, hi) = bounds[i];
        let mid = (lo + hi + 1).as_dvec3() * 0.5;
        let rot = DQuat::from_rotation_y(rng.range(0.0, 6.28));
        let c = DVec3::new((i % side) as f64 * gap, SEA_LEVEL + 1.0, (i / side) as f64 * gap);
        let at = c - rot * DVec3::new(mid.x, lo.y as f64, mid.z);
        ids.push((w.add(ship.iter().copied(), at, rot).expect("空船"), lo, hi));
    }
    println!("sea：船最大 {:.0}×{:.0}×{:.0}，间距 {gap:.0}", size.x, size.y, size.z);
    let steps = (seconds * phys::HZ) as usize;
    let mut ms = Vec::with_capacity(steps);
    let mut parts = [0.0f32; 5];
    let mut asleep_by_second = Vec::new();
    for _ in 0..steps {
        let t = Instant::now();
        w.step_with(&Ocean);
        ms.push(t.elapsed().as_secs_f32() * 1000.0);
        if w.steps == 1 {
            println!("sea：第 1 步（建地形缓存、所有船第一次算溢出高度）{:.1} ms，各段 {:?}", ms[0], w.timings);
        }
        for k in 0..5 {
            parts[k] += w.timings[k] / steps as f32;
        }
        if w.steps % 300 == 0 {
            asleep_by_second.push((w.steps / 60, w.counts().1));
        }
    }
    let mut moving = [0usize; 4];
    let (mut sunk, mut floating, mut dsum, mut dmax) = (0, 0, 0.0, 0.0f64);
    for &(id, lo, hi) in &ids {
        let h = w.hot(id).unwrap();
        let m = h.vel.length().max(h.ang.length());
        moving[[0.05, 0.2, 1.0, f64::MAX].iter().position(|&b| m < b).unwrap()] += 1;
        if !w.contacts(id).is_empty() {
            sunk += 1;
            continue;
        }
        // 船最低点：包围盒 8 个角里最低的。
        let pose = w.pose(id).unwrap();
        let mut low = f64::MAX;
        for k in 0..8 {
            let c = DVec3::new(if k & 1 == 0 { lo.x } else { hi.x + 1 } as f64, if k & 2 == 0 { lo.y } else { hi.y + 1 } as f64, if k & 4 == 0 { lo.z } else { hi.z + 1 } as f64);
            low = low.min((pose.origin + pose.rot * c).y);
        }
        let d = SEA_LEVEL - low;
        floating += 1;
        dsum += d;
        dmax = dmax.max(d);
    }
    let settled_from = steps.saturating_sub(180);
    let p = Sea {
        bodies: n,
        seconds,
        step: profile::Dist::of(&ms),
        step_settled: profile::Dist::of(&ms[settled_from..]),
        per_second: ms.chunks(60).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect(),
        parts,
        asleep_at_end: w.counts().1,
        asleep_by_second,
        sunk,
        floating,
        draft_avg: if floating > 0 { dsum / floating as f64 } else { 0.0 },
        draft_max: dmax,
        speed_at_end: moving,
    };
    println!(
        "sea：{n} 艘，{seconds:.0} 秒，每步 平均 {:.3} ms，p99 {:.3} ms，最慢 {:.3} ms；最后 3 秒平均 {:.3} ms",
        p.step.avg, p.step.p99, p.step.max, p.step_settled.avg
    );
    println!("sea：漂着 {}（平均吃水 {:.2}，最深 {:.2}），沉底 {}，睡下 {}；结束时速度分布 {:?}", p.floating, p.draft_avg, p.draft_max, p.sunk, p.asleep_at_end, p.speed_at_end);
    println!("sea：每秒平均每步耗时 {:?}", p.per_second.iter().map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>());
    println!("sea：睡下（秒, 个）{:?}；各段平均（收集区段 / 地形缓存 / 物体 / 船对船 / 水和空气）{:?} ms", p.asleep_by_second, p.parts);
    p
}
