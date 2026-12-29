//! 场景测试：世界的一刻分到几条线程上，结果和线程数无关（openspec 变更 parallel-tick，specs/parallel-tick/spec.md）。

use super::random_ticks::{Change, Land, height, id, level, number, varied};
use glam::IVec3;
use modtest::RulesDir;
use sim::gamerules::Rule;
use sim::hooks::{FarmlandRandomTick, ModDef, Prio};
use sim::level::{Level, View};
use sim::place::Edits;
use sim::sweep::Threads;
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::ThreadId;
use std::time::Duration;
use world::growing::Growing;
use world::{AIR, BlockId, Column, DIRT, LevelHeight, STONE, reg};

/// 几条线程一起看的世界。
struct Shared<'a> {
    land: &'a Land,
    /// 不是 0 就每看一列随便停一会儿，各条线程做完的先后全打乱。
    jitter: AtomicU64,
    /// 哪些线程来看过。
    readers: Mutex<BTreeSet<String>>,
}

impl<'a> Shared<'a> {
    fn new(land: &'a Land, jitter: u64) -> Shared<'a> {
        Shared { land, jitter: AtomicU64::new(jitter), readers: Mutex::default() }
    }
}

impl View for Shared<'_> {
    fn block(&self, p: IVec3) -> BlockId {
        self.land.get(p)
    }
    /// 天上都亮，方块光各处不同：有的冰雪化，有的不化。
    fn light(&self, p: IVec3) -> [u8; 2] {
        [15, ((p.x * 7 + p.z * 3 + p.y) & 15) as u8]
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        self.land.columns.contains_key(&(cx, cz))
    }
    fn height(&self) -> LevelHeight {
        height()
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.land.cells.get(&(cx, cz)).map_or(0, |g| g.mask)
    }
    fn growing_cells(&self, cx: i32, cz: i32) -> Option<&Growing> {
        self.readers.lock().unwrap().insert(format!("{:?}", std::thread::current().id()));
        if self.jitter.load(Relaxed) != 0 {
            let n = self.jitter.fetch_add(0x9E37_79B9_7F4A_7C15, Relaxed);
            std::thread::sleep(Duration::from_micros(n >> 56));
        }
        self.land.cells.get(&(cx, cz))
    }
}

/// 列再少也分出去，一次一列。
fn threads(n: usize) -> Threads {
    Threads { pools: Arc::new(jobs::pools_of(n)), alone: 0, batch: 1, crowd: 0 }
}

/// 两个人的范围叠着，中间是 `land`。返回改动，和几条线程看过。
fn tick(land: &Land, jitter: u64, lv: &mut Level) -> (Vec<Change>, usize) {
    let view = Shared::new(land, jitter);
    let mut e = Edits::new(&view, lv);
    e.random_ticks(&[IVec3::new(0, 64, 0), IVec3::new(20, 64, -20)], 2);
    let list = e.finish();
    let readers = view.readers.lock().unwrap().len();
    (list, readers)
}

/// 四列，都是挑中了多半也没事的：雪、冰、藤蔓、海带、洞穴藤蔓、竹子、树叶。
fn quiet() -> Land {
    let [snow, ice, vine, kelp, cave, bamboo, kept, fine] =
        ["snow", "ice", "vine[north=true]", "kelp[age=20]", "cave_vines[age=20]", "bamboo", "oak_leaves[distance=7,persistent=true]", "oak_leaves[distance=3,persistent=false]"].map(id);
    let column = |k| {
        let mut c = Column::with_height(height());
        for i in 0..256usize {
            let (x, z) = (i & 15, i >> 4);
            c.set(x, 0, z, STONE);
            c.set(x, 1, z, snow);
            c.set(x, 4, z, ice);
            // 一格石头一格藤蔓，挨着的石头上能再长
            c.set(x, 20, z, if z & 1 == 0 { STONE } else { vine });
            c.set(x, 32, z, STONE);
            c.set(x, 33, z, kelp);
            (34..45).for_each(|y| c.set(x, y, z, id("water")));
            c.set(x, 63, z, STONE);
            c.set(x, 62, z, cave);
            c.set(x, 64, z, DIRT);
            c.set(x, 65, z, bamboo);
            c.set(x, 90, z, if x & 1 == 0 { kept } else { fine });
        }
        (k, c)
    };
    Land::new([(-1, -1), (0, -1), (-1, 0), (0, 0)].map(column).into())
}

/// 每一刻的改动、事件，和最后的世界、随机数。
fn run(start: &Land, vines: bool, threads: Option<Threads>, jitter: bool, speed: i32, times: usize) -> (Vec<(Vec<Change>, String)>, u32, usize) {
    let mut land = start.clone();
    let mut lv = level(5, speed);
    assert!(lv.game_rules.set(Rule::SPREAD_VINES, vines as i32));
    lv.threads = threads;
    let mut most = 0;
    let log = (0..times)
        .map(|t| {
            let (list, readers) = tick(&land, if jitter { t as u64 + 1 } else { 0 }, &mut lv);
            most = most.max(readers);
            land.apply(&list);
            (list, format!("{:?}", std::mem::take(&mut lv.events)))
        })
        .collect();
    (log, lv.random(), most)
}

fn same(name: &str, got: &[(Vec<Change>, String)], want: &[(Vec<Change>, String)]) {
    if let Some(t) = (0..want.len()).find(|&t| got[t] != want[t]) {
        panic!("{name}：第 {t} 刻不一样，{} 处改动，应是 {} 处", got[t].0.len(), want[t].0.len());
    }
}

// 结果和线程数无关 / 换线程数、任务的先后打乱。
// 一条线程时只跳过一格都没挑中的列，几条线程时还跳过"挑中了也没事"的，两边一样也说明没有跳错。
#[test]
fn any_number_of_threads_gives_the_same_world() {
    for (land, vines, speed, times) in [(varied(), true, 3, 200), (varied(), true, 300, 30), (quiet(), true, 40, 60), (quiet(), false, 40, 60)] {
        let (want, next, _) = run(&land, vines, None, false, speed, times);
        assert!(want.iter().map(|w| w.0.len()).sum::<usize>() > 100, "前提：真的有东西在变");
        for n in [1, 2, 4, 15] {
            for jitter in [false, true] {
                let (got, last, readers) = run(&land, vines, Some(threads(n)), jitter, speed, times);
                let name = format!("每段 {speed} 格、藤蔓 {vines}、{n} 条线程、打乱 {jitter}");
                same(&name, &got, &want);
                assert_eq!(last, next, "{name}：用掉的随机数");
                assert!(n == 1 || !jitter || readers > 1, "前提：{name} 真的分给了几条线程，只有 {readers} 条");
            }
        }
    }
}

// 随机刻之前就改过的列（计划刻和随机刻是同一批改动）：有列的行和一列也没有的行隔着，改过的都要重新看到
#[test]
fn columns_edited_before_the_pass_are_looked_at_by_every_number_of_threads() {
    let (ice, water) = (id("ice"), id("water"));
    let at = [(-9, -9), (3, -6), (-2, -1), (0, 0), (8, 4), (-5, 9)];
    let land = Land::new(at.into_iter().map(|k| {
        let mut c = Column::with_height(height());
        c.set(0, 0, 0, ice);
        (k, c)
    }).collect());
    let run = |threads: Option<Threads>| {
        let view = Shared::new(&land, 0);
        let mut lv = level(5, 30);
        lv.threads = threads;
        let mut e = Edits::new(&view, &mut lv);
        for (x, z) in at {
            (0..4096).for_each(|i| e.put(IVec3::new(x * 16 + (i & 15), i >> 8, z * 16 + (i >> 4 & 15)), ice));
        }
        e.random_ticks(&[IVec3::new(0, 64, 0)], 9);
        e.finish()
    };
    let want = run(None);
    for (x, z) in at {
        let melted = want.iter().filter(|c| c.1 == water && (c.0[0] >> 4, c.0[2] >> 4) == (x, z)).count();
        assert!(melted > 0, "前提：({x}, {z}) 这一列里有冰化了");
    }
    for n in [1, 4, 15] {
        assert!(run(Some(threads(n))) == want, "{n} 条线程");
    }
}

// 随机刻之前改的是一列的边上：看的时候没事的是旁边那几列（草没地方蔓延），铺上泥土以后它们也要重新看
#[test]
fn neighbours_of_edited_columns_are_looked_at_again() {
    const Y: i32 = 4;
    let grass = id("grass_block");
    let land = Land::new((-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).map(|k| {
        let mut c = Column::with_height(height());
        (0..256usize).for_each(|i| c.set(i & 15, Y, i >> 4, if k == (0, 0) { STONE } else { grass }));
        (k, c)
    }).collect());
    let run = |threads: Option<Threads>| {
        let view = Shared::new(&land, 0);
        let mut lv = level(5, 4000);
        lv.threads = threads;
        let mut e = Edits::new(&view, &mut lv);
        for i in 0..16 {
            [(i, 0), (i, 15), (0, i), (15, i)].map(|(x, z)| e.put(IVec3::new(x, Y, z), DIRT));
        }
        e.random_ticks(&[IVec3::new(0, 64, 0)], 1);
        e.finish()
    };
    let want = run(None);
    let grown = |on: fn(&[i32; 3]) -> bool| want.iter().filter(|c| c.1 == grass && on(&c.0)).count();
    for (side, n) in [("西", grown(|p| p[0] == 0)), ("东", grown(|p| p[0] == 15)), ("北", grown(|p| p[2] == 0)), ("南", grown(|p| p[2] == 15))] {
        assert!(n > 0, "前提：{side}边的泥土上长了草");
    }
    for n in [1, 4, 15] {
        assert!(run(Some(threads(n))) == want, "{n} 条线程");
    }
}

// 红石和模组回调的次序不变 / 有模组听着
#[test]
fn handlers_stay_on_one_thread() {
    static CALLS: Mutex<Vec<(ThreadId, IVec3)>> = Mutex::new(Vec::new());
    let m = ModDef {
        id: "rmc_test_one_thread",
        deps: &[],
        init: |r| r.on::<FarmlandRandomTick>(Prio::Normal, |e, _| CALLS.lock().unwrap().push((std::thread::current().id(), e.pos))),
    };
    let field = |k: (i32, i32)| {
        let mut c = Column::with_height(height());
        (0..256usize).for_each(|i| c.set(i & 15, 40, i >> 4, id("farmland[moisture=7]")));
        (k, c)
    };
    let calls = [None, Some(threads(15))].map(|t| {
        let mut g = modtest::Game::new(&[&m], RulesDir::new().path()).expect("应通过启动检查");
        let land = Land::new((-2..=2).flat_map(|x| (-2..=2).map(move |z| (x, z))).map(field).collect());
        assert!(g.lv.game_rules.set(Rule::RANDOM_TICK_SPEED, 300));
        g.lv.threads = t;
        CALLS.lock().unwrap().clear();
        for n in 1..=10 {
            tick(&land, n, &mut g.lv);
        }
        std::mem::take(&mut *CALLS.lock().unwrap())
    });
    let here = std::thread::current().id();
    assert!(calls[0].len() > 1000, "前提：处理器真的被调用了");
    assert!(calls[1].iter().all(|c| c.0 == here), "处理器被别的线程调用了");
    assert!(calls[1] == calls[0], "先后和一条线程时一样");
}

// 概率不变 / 小麦成熟：和从头到尾一个随机数序列、逐段逐格挑比，成熟平均要几刻
#[test]
fn wheat_ripens_as_fast_as_before() {
    const SPEED: i32 = 1024;
    let (wheat, wet, water) = (id("wheat"), id("farmland[moisture=7]"), id("water"));
    let ripe = |pick: &dyn Fn(&Shared, &mut Level) -> Vec<Change>| -> (f64, f64) {
        let mut land = Land::new(HashMap::from([(0, 0), (1, 0), (0, 1), (1, 1)].map(|k| {
            let mut c = Column::with_height(height());
            for i in 0..256usize {
                let (x, z) = (i & 15, i >> 4);
                c.set(x, 47, z, DIRT);
                c.set(x, 48, z, if z % 8 == 0 { water } else { wet });
                c.set(x, 49, z, if z % 8 == 0 { AIR } else { wheat });
            }
            (k, c)
        })));
        let mut lv = level(9, SPEED);
        let mut at: HashMap<[i32; 3], f64> = HashMap::new();
        for t in 1.. {
            let list = pick(&Shared::new(&land, 0), &mut lv);
            lv.events.clear();
            for &(p, b) in &list {
                if reg().block(b).name == "wheat" && number(b, "age") == Some(7) {
                    at.entry(p).or_insert(t as f64);
                }
            }
            land.apply(&list);
            if at.len() == 4 * 14 * 16 {
                break;
            }
            assert!(t < 5000, "5000 刻还没长完：{} 棵", at.len());
        }
        let n = at.len() as f64;
        let mean = at.values().sum::<f64>() / n;
        (mean, at.values().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0) / n)
    };
    let new = ripe(&|w, lv| {
        let mut e = Edits::new(w, lv);
        e.random_ticks(&[IVec3::new(8, 64, 8)], 1);
        e.finish()
    });
    let old = ripe(&|w, lv| {
        let mut e = Edits::new(w, lv);
        for (x, z) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            for _ in 0..SPEED {
                let r = e.lv.random() as i32;
                let p = IVec3::new(x * 16 + (r & 15), 48 + (r >> 4 & 15), z * 16 + (r >> 8 & 15));
                let b = e.get(p);
                if reg().state(b).flag(world::blocks::flag::RANDOM_TICK) {
                    e.random_tick(p, b);
                }
            }
        }
        e.finish()
    });
    let error = (new.1 + old.1).sqrt();
    assert!((new.0 - old.0).abs() < 3.0 * error, "平均 {:.1} 刻成熟，以前 {:.1} 刻，统计误差 {error:.2}", new.0, old.0);
}
