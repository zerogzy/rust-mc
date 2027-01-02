//! 事件总线的改前改后基准（openspec 变更 mod-event-bus，design.md D13）。属于端到端这一档，不进 `cargo test`。
//!
//! `cargo run --release -p bench_hooks`
//!
//! 测六项，每项先预热一轮，再跑 5 轮取中位数：
//! 1. 填满石头的测试世界里用 `Edits::dig` 挖 10 万格，每格耗时；
//! 2. 爆炸 1000 次，每次耗时；
//! 3. 自然生成（`Mobs::tick`，玩家一直往前走、不停进新区块）跑 1000 刻，每刻耗时；
//! 4. 生物数量快照（`Mobs::take_census`，300 只生物）每刻耗时；
//! 5. 随机刻（`Edits::random_ticks`，草方块和小麦相间的超平坦农田，半径 8 个区块）跑 1000 刻，每刻耗时（mod-registry design.md D12）；
//! 6. 玩家打生物、生物打玩家各 10 万下，每下耗时（enchantment-effects）。
//!
//! 分三种情况各跑一遍：没有处理器（`Level` / `Mobs` 默认的空事件总线）；InControl 用空规则；InControl 用 10 条规则。
//! 另有一种 `crowd`：100 个玩家站着时一刻多久，没有群系的世界和有群系的世界各量一遍（vanilla-biome-spawns）。
//! `walkers`：1000 只猪在麦田里乱走，每刻多久（bridge-hooks）。
//! `bridged <目录>`、`bridged-walkers <目录>`：同 `none`、`walkers`，装上 `<目录>/mods` 里的 jar，走兼容桥（bridge-hooks）；目录里要有 `java-home.txt`。
//! `monsters`：装上 `vanilla_extra`，夜里平地上四种怪物共 70 只围着一个玩家，一刻多久（vanilla-extra-mobs）。
//! `villagers`：20 只、100 只村民在各种活动里一刻多久，和同样多的僵尸比（vanilla-extra-villager-mob）。
//! `thrown`：200 瓶喷溅药水同时在天上飞，70 只生物散在中间，世界一刻多久（vanilla-extra-thrown-potions）。
//! `clouds`：50 朵药水云，圈里没有生物、每朵圈里站着 4 只各量一遍。
//! `arrows`：200 支箭，普通的、药箭，在飞、扎着各量一遍（vanilla-extra-tipped-arrows）。
//! `stands`：200 个酿造台，空着、材料对不上、正在酿各量一遍（vanilla-extra-brewing）；配方在官方 jar 里，找不到就停下。
//! `enchanted <官方 26.3 jar>`：装上 `vanilla_extra`，挨打的穿四件保护 IV，再加锋利 V 的伤害，每下多久（enchantment-effects）；拿几种附魔的镐挖石头每格多久，区域难度最高时放一只骷髅多久（enchantment-loot）。
//! 要点名才跑，不写参数时不跑它。
//! `crowd`、`monsters`、`villagers` 用 `build(&[&incontrol::MOD])` 建事件总线，所以也带着框架的两个遗留掉落处理器（游戏里就是这样）。
//! 规则放在系统临时目录下的 `rmc-test-<进程号>-bench-*-rules`，跑完删掉。

// 量的是玩家拿到的那种编法：引擎在 engine.dll 里（openspec 变更 mod-dll，design.md D1）
use engine as _;
use glam::{DVec3, IVec3};
use sim::Aabb;
use sim::hooks::Actor;
use sim::item::Stack;
use sim::level::{Level, View};
use sim::mob::{Env, Mobs};
use sim::place::Edits;
use sim::player::{GameMode, Player};
use sim::hooks::{Env as HookEnv, Hooks, build};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use world::blocks::reg;
use world::fast::Map;
use world::biome::Biomes;
use world::{AIR, BiomeKey, BlockId, STONE};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Stone(Map<IVec3, BlockId>);

impl View for Stone {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.get(&p).copied().unwrap_or(if p.y < 64 { STONE } else { AIR })
    }
    fn roof(&self, _x: i32, _z: i32) -> i32 {
        64
    }
}

impl Stone {
    fn write(&mut self, l: Vec<([i32; 3], BlockId)>) {
        self.0.extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
    }
}

/// 草地：y = 63 是草方块，下面是泥土。
struct Grass {
    grass: BlockId,
    dirt: BlockId,
}

impl View for Grass {
    fn block(&self, p: IVec3) -> BlockId {
        match p.y {
            63 => self.grass,
            ..63 => self.dirt,
            _ => AIR,
        }
    }
    fn roof(&self, _x: i32, _z: i32) -> i32 {
        64
    }
}

const DIGS: usize = 100_000;
const BLASTS: usize = 1000;
const TICKS: usize = 1000;
const ROUNDS: usize = 5;
const CENSUS: usize = 100_000;
const HITS: usize = 100_000;
const SPAWNS: usize = 20_000;

/// 10 条规则：都不挡挖石头、爆炸和生成，但每次都要一条条看过去。
const TEN: [(&str, &str); 7] = [
    ("breakevents.json", r##"[{"block": "minecraft:dirt", "result": "deny"}, {"block": "#minecraft:logs", "helditem": "minecraft:diamond_axe", "result": "deny", "message": "不许砍"}, {"time": "gt(23000)", "block": "minecraft:stone", "result": "deny"}]"##),
    ("placeevents.json", r##"[{"block": "minecraft:tnt", "result": "deny"}]"##),
    ("leftclicks.json", r##"[{"block": "minecraft:bedrock", "result": "deny"}]"##),
    ("rightclicks.json", r##"[{"block": "minecraft:chest", "helditem": "minecraft:stick", "result": "deny"}]"##),
    ("effects.json", r##"[{"timeout": 200, "helditem": "minecraft:golden_apple", "potion": "minecraft:speed,100,0"}]"##),
    ("spawn.json", r##"[{"mob": "minecraft:cow", "maxcount": {"mob": "cow", "amount": 100}, "healthadd": 1, "continue": true}, {"mob": "minecraft:pig", "random": 0.01, "result": "deny"}]"##),
    ("loot.json", r##"[{"mob": "minecraft:cow", "item": "minecraft:leather", "itemcount": "1-2"}]"##),
];

/// 一种情况：事件总线（None = 没有处理器）。
static HOOKS: std::sync::OnceLock<Option<Arc<Hooks>>> = std::sync::OnceLock::new();

fn hooks() -> Option<Arc<Hooks>> {
    HOOKS.get().cloned().flatten()
}

fn level() -> Level {
    let mut lv = Level::new(7);
    if let Some(h) = hooks() {
        lv.set_hooks(h);
    }
    lv
}

fn mobs() -> Mobs {
    let mut m = Mobs::new(7);
    if let Some(h) = hooks() {
        m.set_hooks(h);
    }
    m
}

/// 挖 10 万格，返回每格的纳秒数。
fn dig_round() -> f64 {
    let mut w = Stone::default();
    let mut lv = level();
    let player = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    let who = Actor::new(&player, Stack::named("iron_pickaxe", 1));
    // 100 × 100 × 10 的一块，从上往下一层层挖
    let start = Instant::now();
    for i in 0..DIGS {
        let p = IVec3::new((i % 100) as i32, 63 - (i / 10_000) as i32, ((i / 100) % 100) as i32);
        let mut e = Edits::new(&w, &mut lv);
        e.dig(p, &who);
        let l = e.finish();
        w.write(l);
        lv.events.clear();
    }
    start.elapsed().as_nanos() as f64 / DIGS as f64
}

/// 爆炸 1000 次（各在一块没炸过的石头里），返回每次的纳秒数。
fn blast_round() -> f64 {
    let mut w = Stone::default();
    let mut lv = level();
    let start = Instant::now();
    for i in 0..BLASTS {
        let c = DVec3::new((i % 32) as f64 * 20.0 + 0.5, 60.5, (i / 32) as f64 * 20.0 + 0.5);
        let mut e = Edits::new(&w, &mut lv);
        e.explode(c, 4.0);
        e.flush();
        let l = e.finish();
        w.write(l);
        lv.events.clear();
    }
    start.elapsed().as_nanos() as f64 / BLASTS as f64
}

/// 自然生成跑 1000 刻，返回每刻的纳秒数。
fn spawn_round() -> f64 {
    let r = reg();
    let v = Grass { grass: r.default_of("grass_block").unwrap(), dirt: r.default_of("dirt").unwrap() };
    let mut m = mobs();
    let start = Instant::now();
    for t in 0..TICKS {
        // 每刻往前走 4 格：不停有新区块进范围
        let pos = DVec3::new(t as f64 * 4.0, 64.0, 0.5);
        let env = Env {
            who: sim::mob::PLAYER,
            pos,
            eye: pos + DVec3::Y * 1.62,
            bbox: Aabb::at_feet(pos, 0.6, 1.8),
            seen: true,
            prey: true,
            sneaking: false,
            held: None,
            off: None,
            worn: [None; 4],
            look: DVec3::Z,
            aim: None,
            day: 6000.0,
            radius: 8,
            rain: false,
            thunder: false,
            clock: 6000,
            time: 0,
        };
        m.tick(&v, &env);
        m.out = Default::default();
    }
    let ns = start.elapsed().as_nanos() as f64 / TICKS as f64;
    assert!(m.count() > 0, "一只也没生成");
    ns
}

/// 有群系的草地（openspec 变更 vanilla-biome-spawns）：一个群系，名单照原版平原里引擎有的几种。
struct Plains {
    ground: Grass,
    biomes: Arc<Biomes>,
}

impl View for Plains {
    fn block(&self, p: IVec3) -> BlockId {
        self.ground.block(p)
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        self.ground.roof(x, z)
    }
    fn biome_at(&self, _p: IVec3) -> Option<BiomeKey> {
        Some(BiomeKey::of("minecraft:plains"))
    }
    fn biome_data(&self) -> Option<&Arc<Biomes>> {
        Some(&self.biomes)
    }
}

const PLAINS: &str = r##"{"temperature": 0.8, "downfall": 0.4, "has_precipitation": true, "effects": {"water_color": "#3f76e4"}, "attributes": {
    "minecraft:gameplay/natural_mob_spawns": {"spawn_costs": {}, "spawns_by_category": {"creature": [
        {"type": "minecraft:sheep", "weight": 12, "count": 4}, {"type": "minecraft:pig", "weight": 10, "count": 4},
        {"type": "minecraft:chicken", "weight": 10, "count": 4}, {"type": "minecraft:cow", "weight": 8, "count": 4}]}}}}"##;

/// 100 个玩家站着不动（10 × 10，相隔 48 格），先跑 400 刻把动物放出来，再量 800 刻（轮到动物两次）。
/// 返回每刻平均、最慢一刻、一只都没有时补动物的那一刻的纳秒数，和动物只数。
fn crowd_round(v: &impl View) -> [f64; 4] {
    let envs: Vec<Env> = (0..100)
        .map(|i| {
            let pos = DVec3::new((i % 10) as f64 * 48.0 + 0.5, 64.0, (i / 10) as f64 * 48.0 + 0.5);
            Env {
                who: sim::mob::PLAYER - i as u32,
                pos,
                eye: pos + DVec3::Y * 1.62,
                bbox: Aabb::at_feet(pos, 0.6, 1.8),
                seen: true,
                prey: true,
                sneaking: false,
                held: None,
                off: None,
                worn: [None; 4],
                look: DVec3::Z,
                aim: None,
                day: 6000.0,
                radius: 8,
                rain: false,
                thunder: false,
                clock: 6000,
                time: 6000,
            }
        })
        .collect();
    let mut m = mobs();
    for _ in 0..400 {
        m.tick_all(v, &envs);
        m.out = Default::default();
    }
    let (mut sum, mut worst) = (0.0, 0f64);
    for _ in 0..800 {
        let start = Instant::now();
        m.tick_all(v, &envs);
        let ns = start.elapsed().as_nanos() as f64;
        m.out = Default::default();
        (sum, worst) = (sum + ns, worst.max(ns));
    }
    let n = m.count();
    // 上面的只数过了上限，补动物的那一遍没真跑：清空了再走到轮到它的那一刻，量这一刻
    let mut refill: Vec<f64> = (0..5)
        .map(|_| {
            for _ in 0..399 {
                m.tick_all(v, &envs);
                m.out = Default::default();
            }
            m.list.clear();
            let start = Instant::now();
            m.tick_all(v, &envs);
            let ns = start.elapsed().as_nanos() as f64;
            m.out = Default::default();
            ns
        })
        .collect();
    refill.sort_by(f64::total_cmp);
    [sum / 800.0, worst, refill[2], n as f64]
}

/// 同一片草地，没有群系（气候带）和有群系各量 5 轮，轮流来。
fn crowd() {
    let r = reg();
    let grass = || Grass { grass: r.default_of("grass_block").unwrap(), dirt: r.default_of("dirt").unwrap() };
    let plains = Plains { ground: grass(), biomes: Arc::new(Biomes::from_json(&[("minecraft:plains", PLAINS)], Default::default()).expect("假群系")) };
    println!("== crowd：100 人站着，每刻平均 / 最慢一刻 / 补动物的一刻（µs）、动物只数 ==");
    for i in 0..ROUNDS {
        for (name, [mean, worst, refill, n]) in [("气候带", crowd_round(&grass())), ("群系", crowd_round(&plains))] {
            println!("{i} {name}  {:>8.1} / {:>8.1} / {:>8.1}  {n} 只", mean / 1000.0, worst / 1000.0, refill / 1000.0);
        }
    }
}

/// 夜里的平地，四种怪物共 70 只（原版一个玩家时的上限）散在 8～40 格外追一个打不死的玩家，先走 100 刻再量 400 刻。
fn monsters() {
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
    println!("== monsters：70 只怪物，每刻平均 / 最慢一刻（µs）、剩几只 ==");
    for i in 0..ROUNDS {
        let rules = modtest::RulesDir::new();
        let mut g = modtest::Game::new(&[&vanilla_extra::MOD], rules.path()).expect("vanilla_extra 启动成功");
        g.prey = true;
        (g.lv.clock, g.lv.day) = (18_000, 18_000.0);
        // 苦力怕炸开当场改世界：不关掉的话地上越来越多坑，量的就是另一个世界了
        assert!(g.lv.game_rules.set(sim::gamerules::Rule::MOB_GRIEFING, 0));
        for k in 0..70 {
            let kind = sim::mob::Kind::named(["minecraft:zombie", "minecraft:skeleton", "minecraft:spider", "minecraft:creeper"][k % 4]).expect("四种怪物");
            let (a, d) = (k as f64 * 2.4, 8.0 + (k * 7 % 33) as f64);
            g.mobs.spawn(kind, g.player.pos + DVec3::new(a.cos() * d, 0.0, a.sin() * d), false, false);
        }
        let mut tick = || {
            let start = Instant::now();
            g.mob_ticks(1);
            let ns = start.elapsed().as_nanos() as f64;
            // 伤害、爆炸不落到世界上：玩家不死，怪物数只少炸掉的
            g.take_cmds();
            g.lv.events.clear();
            ns
        };
        (0..100).for_each(|_| drop(tick()));
        let v: Vec<f64> = (0..400).map(|_| tick()).collect();
        let (sum, worst) = v.iter().fold((0.0, 0f64), |(s, w), &x| (s + x, w.max(x)));
        println!("{i}  {:>8.1} / {:>8.1}  {} 只", sum / 400.0 / 1000.0, worst / 1000.0, g.mobs.count());
    }
}

/// 平地上 20 只、100 只村民散开（4 格一只，各有一张床、一个堆肥桶，中间一口钟），和同样多的僵尸比
/// （vanilla-extra-villager-mob design.md D10）。先走 1200 刻占好床和工作，再量 400 刻。僵尸追不到玩家，只闲逛；
/// 村民按住在一种活动里：作息表在官方 jar 里，这里不读。
/// 「僵尸穿村」是夜里，床、堆肥桶、钟都算有人占着（`MoveThroughVillageGoal`，vanilla-extra-curing design.md D8）。
fn villagers() {
    const CROSSING: &str = "僵尸穿村";
    use sim::mob::brain_ai::Activity;
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
    println!("== villagers：每刻平均 / 最慢一刻（µs）、每只（µs） ==");
    let r = reg();
    let named = |n: &str| r.default_of(n).unwrap_or_else(|| panic!("没有方块 {n}"));
    let half = |part: &str| r.with(r.with(named("white_bed"), "facing", "south"), "part", part);
    for count in [20usize, 100] {
        for (what, name, activity) in [
            ("僵尸闲逛", "minecraft:zombie", None),
            (CROSSING, "minecraft:zombie", None),
            ("铁傀儡闲逛", "minecraft:iron_golem", None),
            ("村民闲逛", "minecraft:villager", Some(Activity::IDLE)),
            ("村民干活", "minecraft:villager", Some(Activity::WORK)),
            ("村民碰头", "minecraft:villager", Some(Activity::MEET)),
            ("村民睡觉", "minecraft:villager", Some(Activity::REST)),
        ] {
            let rules = modtest::RulesDir::new();
            let mut g = modtest::Game::new(&[&vanilla_extra::MOD], rules.path()).expect("vanilla_extra 启动成功");
            let kind = sim::mob::Kind::named(name).expect("有这种生物");
            let side = (count as f64).sqrt().ceil() as i32;
            let mut put = Vec::new();
            for k in 0..count as i32 {
                let p = IVec3::new((k % side - side / 2) * 4, 64, (k / side - side / 2) * 4);
                put.extend([(p + IVec3::X, half("foot")), (p + IVec3::new(1, 0, 1), half("head")), (p - IVec3::X, named("composter"))]);
                let id = g.mobs.spawn(kind, p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), false, false);
                // 逛远了也不消失：几只就一直是几只
                g.mobs.get_mut(id).expect("刚放的").set(sim::mob::flag::KEEP, true);
            }
            put.push((IVec3::new(2, 64, 2), named("bell")));
            let mut e = Edits::new(&g.world, &mut g.lv);
            put.iter().for_each(|&(p, b)| e.set(p, b));
            e.flush();
            let l = e.finish();
            drop(e);
            l.into_iter().for_each(|(p, b)| g.world.set(p.into(), b));
            if activity.is_none() {
                // 夜里：白天的僵尸晒着太阳，没量完就烧光了
                (g.lv.clock, g.lv.day) = (18_000, 18_000.0);
            }
            if what == CROSSING {
                // 放下的方块走一刻才登记成兴趣点
                g.mob_ticks(1);
                while g.mobs.poi.take(|_| true, |_, _| true, IVec3::new(0, 64, 0), 64).is_some() {}
                assert!(g.mobs.poi.is_village(IVec3::new(0, 64, 0)), "前提：是个村子");
            }
            let mut tick = |a: Option<Activity>| {
                g.lv.time += 1;
                let now = g.lv.time as i64;
                if let Some(a) = a {
                    for b in g.mobs.list.iter_mut().filter_map(|m| m.brain_mut()) {
                        b.update_activity_from_schedule(6000, now + 2);
                        b.set_active_activity_if_possible(a);
                    }
                }
                let start = Instant::now();
                g.mob_ticks(1);
                let ns = start.elapsed().as_nanos() as f64;
                g.mobs.out.edits.clear();
                g.take_cmds();
                g.lv.events.clear();
                (ns, g.mobs.count())
            };
            // 找床、找工作都在闲逛里
            (0..1000).for_each(|_| drop(tick(activity.map(|_| Activity::IDLE))));
            (0..200).for_each(|_| drop(tick(activity)));
            let v: Vec<_> = (0..400).map(|_| tick(activity)).collect();
            let (sum, worst) = v.iter().fold((0.0, 0f64), |(s, w), x| (s + x.0, w.max(x.0)));
            let mean = sum / 400.0 / 1000.0;
            println!("{count:>4} 只 {what}  {mean:>8.1} / {:>8.1}  {:>6.2}  剩 {} 只", worst / 1000.0, mean / count as f64, v[399].1);
            assert!(activity.is_some() || v[399].1 == count, "{what} 少了，这一行不算数");
        }
    }
}

/// 世界走 `n` 刻，每刻走之前先 `before`，返回每刻平均和最慢一刻的纳秒数。
fn world_ticks(lv: &mut Level, n: u32, before: impl FnMut(&mut Level, u32)) -> (f64, f64) {
    sample_ticks(lv, n, before, |_| {})
}

fn sample_ticks(lv: &mut Level, n: u32, mut before: impl FnMut(&mut Level, u32), mut record: impl FnMut(f64)) -> (f64, f64) {
    let (mut sum, mut worst) = (0.0, 0f64);
    for t in 0..n {
        before(lv, t);
        let start = Instant::now();
        lv.tick_world(&Stone::default(), &[], 0);
        let ns = start.elapsed().as_nanos() as f64;
        lv.events.clear();
        record(ns);
        (sum, worst) = (sum + ns, worst.max(ns));
    }
    (sum / n as f64, worst)
}

/// 站在 `pos` 的一只牛。
fn cow(k: u32, pos: DVec3) -> sim::level::Body {
    sim::level::Body { id: 1 + k, bbox: Aabb::at_feet(pos, 0.9, 1.4), eye: 1.3, living: true, shift: false, on_ground: true, kind: Some(sim::mob::Kind::Cow), free: 0 }
}

/// 200 瓶一起往上扔，飞 40 刻（一瓶都不碰到东西）再重扔，一共量 400 刻。
fn thrown() {
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
    let item = Stack::new(world::id_of("splash_potion").expect("装了 vanilla_extra"), 1);
    println!("== thrown：200 瓶在飞，世界每刻平均 / 最慢一刻（µs）；空的世界每刻平均 ==");
    for i in 0..ROUNDS {
        let mut lv = Level::new(7);
        lv.bodies = (0..70).map(|k| cow(k, DVec3::new((k % 10) as f64 * 4.0, 64.0, (k / 10) as f64 * 4.0))).collect();
        let (idle, _) = world_ticks(&mut lv, 400, |_, _| {});
        let (mean, worst) = world_ticks(&mut lv, 400, |lv, t| {
            if t % 40 == 0 {
                lv.thrown.clear();
                for k in 0..200 {
                    let a = k as f64 * 2.4;
                    lv.throw_item(DVec3::new((k % 20) as f64 * 2.0, 80.0, (k / 20) as f64 * 3.0), DVec3::new(a.cos() * 0.2, 1.0, a.sin() * 0.2), item.clone(), 0.05, 0);
                }
            }
            assert_eq!(lv.thrown.len(), 200, "都还在飞");
        });
        println!("{i}  {:>8.1} / {:>8.1}   空 {:>6.1}", mean / 1000.0, worst / 1000.0, idle / 1000.0);
    }
}

/// 200 支箭：在飞的朝天射，每 40 刻重射一遍；扎着的朝脚下射，等它们都扎稳了再量。射的那一下不算在里面。
fn arrows() {
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
    let plain = Stack::new(world::id_of("arrow").expect("装了 vanilla_extra"), 1);
    let mut tipped = Stack::new(world::id_of("tipped_arrow").expect("装了 vanilla_extra"), 1);
    sim::alchemy::PotionContents { potion: sim::alchemy::Potion::parse("minecraft:poison"), ..Default::default() }.put(&mut tipped);
    println!("== arrows：200 支箭，每刻平均 / 最慢一刻（µs）==");
    for i in 0..ROUNDS {
        for (name, item) in [("普通", &plain), ("药箭", &tipped)] {
            for (how, pitch) in [("在飞", -90.0), ("扎着", 90.0)] {
                let rules = modtest::RulesDir::new();
                let mut g = modtest::Game::new(&[&vanilla_extra::MOD], rules.path()).expect("vanilla_extra 启动成功");
                g.player.x_rot = pitch;
                let shoot = |g: &mut modtest::Game| {
                    g.mobs.shots.clear();
                    for _ in 0..200 {
                        let id = g.mobs.shoot_arrow_by_player(sim::mob::PLAYER, &g.player, item.id, 3.0, 1.0, false, sim::mob::Pickup::Allowed);
                        g.mobs.set_pickup_item(id, item.clone());
                    }
                };
                shoot(&mut g);
                (0..20).for_each(|_| g.mob_ticks(1));
                let (mut sum, mut worst) = (0.0, 0f64);
                for t in 0..400 {
                    if pitch < 0.0 && t % 40 == 0 {
                        shoot(&mut g);
                    }
                    let start = Instant::now();
                    g.mob_ticks(1);
                    let ns = start.elapsed().as_nanos() as f64;
                    g.lv.events.clear();
                    (sum, worst) = (sum + ns, worst.max(ns));
                }
                let stuck = g.mobs.shots.iter().filter(|s| s.arrow.as_ref().is_some_and(|a| a.in_ground)).count();
                assert_eq!((g.mobs.shots.len(), stuck), (200, if pitch < 0.0 { 0 } else { 200 }), "量的是要量的那种");
                println!("{i} {name} {how}  {:>8.1} / {:>8.1}", sum / 400.0 / 1000.0, worst / 1000.0);
            }
        }
    }
}

/// 50 朵云。有生物时每朵圈里 4 只；散了、用掉了就在下一刻换新的，所以一直是 50 朵。
fn clouds() {
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
    let mut item = Stack::new(world::id_of("lingering_potion").expect("装了 vanilla_extra"), 1);
    sim::alchemy::PotionContents { potion: sim::alchemy::Potion::parse("minecraft:poison"), ..Default::default() }.put(&mut item);
    println!("== clouds：50 朵云，世界每刻平均 / 最慢一刻（µs）==");
    for i in 0..ROUNDS {
        for (name, far) in [("圈里没有", 1000.0), ("每朵 4 只", 0.0)] {
            let at = |k: u32| DVec3::new((k % 10) as f64 * 8.0, 64.0, (k / 10) as f64 * 8.0);
            let mut lv = Level::new(7);
            lv.bodies = (0..200).map(|k| cow(k, at(k / 4) + DVec3::new(far + (k % 4) as f64 * 0.5, 0.0, 0.0))).collect();
            let (mean, worst) = world_ticks(&mut lv, 400, |lv, t| {
                // 开头错开，不都在同一刻看圈里有谁
                let new = |k: u32| sim::cloud::Cloud { age: (k % 5) as i32, ..sim::cloud::Cloud::lingering(at(k), item.clone(), 0) };
                if t == 0 {
                    lv.clouds = (0..50).map(new).collect();
                }
                for k in 0..50 {
                    if !lv.clouds.iter().any(|c| c.pos == at(k)) {
                        lv.clouds.push(new(k));
                    }
                }
                lv.touched.clear();
            });
            println!("{i} {name}  {:>8.1} / {:>8.1}", mean / 1000.0, worst / 1000.0);
        }
    }
}

/// 64×64 的地上散着 2000 个球，中间站一个玩家；球的大小各不同，不会并成几个。
/// 只量世界这一刻：玩家不捡，跟着飞的那些一直在他身边。
fn orbs() {
    println!("== orbs：2000 个经验球，世界每刻平均 / 最慢一刻 / 中位数（µs）==");
    for i in 0..ROUNDS {
        for (name, n) in [("没有球", 0), ("2000 个", 2000u32)] {
            let mut lv = Level::new(7);
            lv.bodies = vec![sim::level::Body { id: sim::mob::PLAYER, eye: 1.62, bbox: Aabb::at_feet(DVec3::new(32.0, 64.0, 32.0), 0.6, 1.8), kind: None, ..cow(0, DVec3::ZERO) }];
            for k in 0..n {
                let at = DVec3::new((k % 50) as f64 * 1.28 + 0.5, 64.0, (k / 50) as f64 * 1.6 + 0.5);
                lv.add_orb(sim::orb::Orb::new(at, DVec3::ZERO, 1 + k as i32));
            }
            let mut times = Vec::with_capacity(400);
            let (mean, worst) = sample_ticks(&mut lv, 400, |_, _| {}, |ns| times.push(ns));
            times.sort_unstable_by(f64::total_cmp);
            let middle = (times[199] + times[200]) * 0.5;
            assert_eq!(lv.orbs.len(), n as usize, "一个都不该并掉、消失");
            println!("{i} {name}  {:>8.1} / {:>8.1} / {:>8.1}", mean / 1000.0, worst / 1000.0, middle / 1000.0);
        }
    }
}

/// 200 个酿造台走 802 刻，正好酿完两轮；每轮开头重新放瓶子、材料和燃料，放的那一下不算在里面。
fn stands() {
    modjar::set_official(Some(assets::find_jar(None).expect("酿造的配方在官方 26.3 jar 里")));
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
    let item = |name: &str| Stack::named(name, 1).expect("装了 vanilla_extra");
    let mut water = item("potion");
    sim::alchemy::PotionContents { potion: sim::alchemy::Potion::parse("minecraft:water"), ..Default::default() }.put(&mut water);
    // 火药只变饮用型的，配方最多；喷溅型的水瓶一条都对不上
    let mut splash = item("splash_potion");
    sim::alchemy::PotionContents { potion: sim::alchemy::Potion::parse("minecraft:water"), ..Default::default() }.put(&mut splash);
    let stuck = [Some(splash.clone()), Some(splash.clone()), Some(splash), Some(item("gunpowder")), Some(item("blaze_powder"))];
    let load = [Some(water.clone()), Some(water.clone()), Some(water), Some(item("nether_wart")), Some(item("blaze_powder"))];
    let stand = reg().default_of("brewing_stand").expect("装了 vanilla_extra");
    let at = |k: i32| IVec3::new(k % 20 * 2, 64, k / 20 * 2);
    println!("== stands：200 个酿造台，世界每刻平均 / 最慢一刻（µs）==");
    for i in 0..ROUNDS {
        for (name, load) in [("空着", None), ("对不上", Some(stuck.clone())), ("在酿", Some(load.clone()))] {
            let rules = modtest::RulesDir::new();
            let mut g = modtest::Game::new(&[&vanilla_extra::MOD], rules.path()).expect("vanilla_extra 启动成功");
            let mut edit = |g: &mut modtest::Game, f: &mut dyn FnMut(&mut Edits)| {
                let mut e = Edits::new(&g.world, &mut g.lv);
                f(&mut e);
                e.flush();
                let l = e.finish();
                drop(e);
                l.into_iter().for_each(|(p, s)| g.world.set(p.into(), s));
            };
            edit(&mut g, &mut |e| (0..200).for_each(|k| e.set(at(k), stand)));
            g.tick(1);
            let (mut sum, mut worst) = (0.0, 0f64);
            for t in 0..802 {
                if let Some(load) = load.clone().filter(|_| t % 401 == 0) {
                    edit(&mut g, &mut |e| {
                        for k in 0..200 {
                            e.entity(at(k)).items = load.to_vec();
                            e.inventory_changed(at(k));
                        }
                    });
                }
                let start = Instant::now();
                g.tick(1);
                let ns = start.elapsed().as_nanos() as f64;
                g.lv.events.clear();
                (sum, worst) = (sum + ns, worst.max(ns));
                if name == "在酿" && t % 401 == 400 {
                    let done = |k| g.lv.entities[&at(k)].items[3].is_none();
                    assert!((0..200).all(done), "都酿好了");
                }
            }
            println!("{i} {name}  {:>8.1} / {:>8.1}", sum / 802.0 / 1000.0, worst / 1000.0);
        }
    }
}

/// 超平坦农田：y = 63 一格草方块一格耕地相间，耕地上种着小麦，下面是泥土。改过的格子记在表里。
struct Field {
    map: Map<IVec3, BlockId>,
    dirt: BlockId,
    grass: BlockId,
    farmland: BlockId,
    wheat: BlockId,
}

impl View for Field {
    fn block(&self, p: IVec3) -> BlockId {
        if let Some(&b) = self.map.get(&p) {
            return b;
        }
        let crop = (p.x + p.z) & 1 == 1;
        match p.y {
            ..63 => self.dirt,
            63 if crop => self.farmland,
            63 => self.grass,
            64 if crop => self.wheat,
            _ => AIR,
        }
    }
    fn roof(&self, _x: i32, _z: i32) -> i32 {
        65
    }
    /// y = 48..80 两个区段里有会随机长的东西。
    fn growing(&self, _cx: i32, _cz: i32) -> u128 {
        0b11 << 3
    }
}

/// 随机刻跑 1000 刻（以原点为中心、半径 8 个区块），返回每刻的纳秒数。改动写回世界，小麦照常长。
fn random_tick_round() -> f64 {
    let r = reg();
    let mut v = Field {
        map: Map::default(),
        dirt: r.default_of("dirt").unwrap(),
        grass: r.default_of("grass_block").unwrap(),
        farmland: r.default_of("farmland").unwrap(),
        wheat: r.default_of("wheat").unwrap(),
    };
    let mut lv = level();
    let start = Instant::now();
    for _ in 0..TICKS {
        let mut e = Edits::new(&v, &mut lv);
        e.random_ticks(&[IVec3::new(0, 64, 0)], 8);
        let l = e.finish();
        v.map.extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
        lv.events.clear();
    }
    let ns = start.elapsed().as_nanos() as f64 / TICKS as f64;
    assert!(v.map.values().any(|&b| b != v.wheat && r.block(b).name == "wheat"), "小麦一格也没长");
    ns
}

/// 1000 只猪在麦田里乱走（麦子能穿过去，每只每刻都要查身子碰着哪些格子），先走 100 刻再量 200 刻，返回每刻的纳秒数。
/// 实体在方块里的回调（openspec 变更 bridge-hooks，design.md D9）走的就是这条路。
fn walkers_round() -> f64 {
    let r = reg();
    let v = Field {
        map: Map::default(),
        dirt: r.default_of("dirt").unwrap(),
        grass: r.default_of("grass_block").unwrap(),
        farmland: r.default_of("farmland").unwrap(),
        wheat: r.default_of("wheat").unwrap(),
    };
    let pos = DVec3::new(0.5, 64.0, 0.5);
    let env = Env {
        who: sim::mob::PLAYER,
        pos,
        eye: pos + DVec3::Y * 1.62,
        bbox: Aabb::at_feet(pos, 0.6, 1.8),
        seen: true,
        prey: true,
        sneaking: false,
        held: None,
        off: None,
        worn: [None; 4],
        look: DVec3::Z,
        aim: None,
        day: 6000.0,
        radius: 8,
        rain: false,
        thunder: false,
        clock: 6000,
        time: 0,
    };
    let mut m = mobs();
    for i in 0..1000 {
        m.spawn(sim::mob::Kind::Pig, DVec3::new((i % 32) as f64 * 3.0 - 46.5, 64.0, (i / 32) as f64 * 3.0 - 46.5), false, true);
    }
    let mut tick = |n: usize| {
        let start = Instant::now();
        for _ in 0..n {
            m.tick(&v, &env);
            m.out = Default::default();
        }
        start.elapsed().as_nanos() as f64 / n as f64
    };
    tick(100);
    tick(200)
}

/// 300 只生物时，数量快照每刻的纳秒数。
fn census_round() -> f64 {
    let mut m = mobs();
    let mut lv = level();
    let kinds = [sim::mob::Kind::Cow, sim::mob::Kind::Pig, sim::mob::Kind::Sheep, sim::mob::Kind::Chicken];
    for i in 0..300 {
        m.spawn(kinds[i % 4], DVec3::new((i % 20) as f64 * 2.0, 64.0, (i / 20) as f64 * 2.0), false, false);
    }
    let start = Instant::now();
    for _ in 0..CENSUS {
        m.take_census(&mut lv);
    }
    let ns = start.elapsed().as_nanos() as f64 / CENSUS as f64;
    assert_eq!(lv.census.iter().sum::<u32>(), 300);
    ns
}

/// 玩家打一头牛 10 万下（血加回去、受伤冷却清掉），返回每下的纳秒数。
fn hit_round() -> f64 {
    let v = Stone::default();
    let mut m = mobs();
    m.spawn(sim::mob::Kind::Cow, DVec3::new(0.5, 64.0, 2.5), false, false);
    let from = DVec3::new(0.5, 64.0, 0.5);
    let start = Instant::now();
    for _ in 0..HITS {
        (m.list[0].health, m.list[0].invul) = (10.0, 0);
        assert!(m.hurt(&v, 0, 7.0, sim::mob::PLAYER, Some(from), 0.4));
        m.out = Default::default();
    }
    start.elapsed().as_nanos() as f64 / HITS as f64
}

/// 狼打穿着护甲的玩家 10 万下，返回每下的纳秒数。
fn hurt_round() -> f64 {
    let v = Stone::default();
    let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    p.vitals.guard.armor = 15.0;
    let start = Instant::now();
    for _ in 0..HITS {
        (p.vitals.health, p.vitals.cooldown) = (20.0, 0);
        assert!(p.hurt_in(&v, sim::vitals::Cause::Mob(sim::mob::Kind::Wolf), 7.0));
        p.sounds.clear();
        p.hurts.clear();
    }
    start.elapsed().as_nanos() as f64 / HITS as f64
}

/// 都穿着四件保护 IV 的铁甲：玩家拿锋利 V 打僵尸、狼打玩家，各 10 万下，打印每下的纳秒数。
fn enchanted(jar: &std::path::Path) {
    use modtest::commandhost::CommandGame;
    use sim::enchantment::{Being, Value};
    use sim::enchantment_helper::{Source, change, on_item};
    use sim::mob::monster::EquipmentSlot;
    use sim::vitals::Cause;
    modjar::set_official(Some(jar.to_path_buf()));
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);
    let mut c = CommandGame::with_mods(&[&vanilla_extra::MOD], Some(jar));
    let all = c.commands.enchantments().clone();
    assert!(!all.is_empty(), "没读到附魔");
    let mut make = |item: &str, ench: &str| {
        c.ok(&format!("item replace entity @s weapon.mainhand with {item}[enchantments={{{ench}}}]"));
        c.host.items[0].clone()
    };
    let sword = make("diamond_sword", "sharpness:5").expect("有剑");
    let armor = ["boots", "leggings", "chestplate", "helmet"].map(|p| make(&format!("iron_{p}"), "protection:4"));
    let zombie = sim::mob::Kind::named("minecraft:zombie").expect("装了 vanilla_extra");
    let v = Stone::default();
    let rounds = |f: &mut dyn FnMut() -> f64| {
        f();
        let mut l: Vec<f64> = (0..ROUNDS).map(|_| f()).collect();
        l.sort_by(f64::total_cmp);
        l[ROUNDS / 2]
    };
    let hit = rounds(&mut || {
        let mut m = mobs();
        m.enchantments = all.clone();
        m.spawn(zombie, DVec3::new(0.5, 64.0, 2.5), false, false);
        for (k, s) in armor.iter().enumerate() {
            m.list[0].set_item_slot(EquipmentSlot::ALL[k + 2], s.clone());
        }
        let from = DVec3::new(0.5, 64.0, 0.5);
        let src = Source::melee(Cause::PlayerAttack, Being::some_player());
        let start = Instant::now();
        for _ in 0..HITS {
            (m.list[0].health, m.list[0].invul) = (20.0, 0);
            let damage = change(&on_item(&sword, &all, EquipmentSlot::MainHand), Value::Damage, Being::mob(&m.list[0]), &src, &mut || 0.5, 7.0);
            assert!(m.hurt(&v, 0, damage, sim::mob::PLAYER, Some(from), 0.4));
            m.out = Default::default();
        }
        start.elapsed().as_nanos() as f64 / HITS as f64
    });
    let hurt = rounds(&mut || {
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let [a, b, c, d] = armor.clone();
        let start = Instant::now();
        for _ in 0..HITS {
            // 每下都当成刚换上，不然磨坏了；没换时 `update` 只比一遍六格
            p.vitals.worn.update([None, None, a.clone(), b.clone(), c.clone(), d.clone()], &all);
            p.vitals.guard.armor = 15.0;
            (p.vitals.health, p.vitals.cooldown) = (20.0, 0);
            assert!(p.hurt_in(&v, Cause::Mob(sim::mob::Kind::Wolf), 7.0));
            p.sounds.clear();
            p.hurts.clear();
        }
        start.elapsed().as_nanos() as f64 / HITS as f64
    });
    // 挖石头：没附魔的走规则表，附了魔的走官方的战利品表（enchantment-loot）
    let picks = ["", "efficiency:5", "fortune:3", "silk_touch:1"].map(|e| if e.is_empty() { Stack::named("diamond_pickaxe", 1) } else { make("diamond_pickaxe", e) });
    let digs = picks.map(|pick| {
        rounds(&mut || {
            let mut w = Stone::default();
            let mut lv = level();
            lv.enchantments = all.clone();
            let player = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
            let who = Actor::new(&player, pick.clone());
            let start = Instant::now();
            for i in 0..DIGS {
                let p = IVec3::new((i % 100) as i32, 63 - (i / 10_000) as i32, ((i / 100) % 100) as i32);
                let mut e = Edits::new(&w, &mut lv);
                e.dig(p, &who);
                let l = e.finish();
                w.write(l);
                lv.events.clear();
            }
            start.elapsed().as_nanos() as f64 / DIGS as f64
        })
    });
    // 放骷髅：困难难度、区域难度满了，装备带附魔的机会最大；没有附魔注册表的对照
    let g = &mut c.host.game;
    let clock = 63 * 24_000 + 18_000;
    (g.lv.difficulty, g.lv.clock, g.lv.day) = (sim::gamerules::Difficulty::Hard, clock, clock as f64);
    let at = DVec3::new(0.5, 64.0, 2.5);
    g.mobs.inhabited.insert((0, 0), 3_600_000);
    let skeleton = sim::mob::Kind::named("minecraft:skeleton").expect("装了 vanilla_extra");
    let spawns = [Default::default(), all.clone()].map(|registry| {
        g.lv.enchantments = registry;
        g.mob_ticks(1);
        assert_eq!(g.mobs.difficulty_at(at).special_multiplier(), 1.0, "区域难度没满");
        rounds(&mut || {
            let start = Instant::now();
            for _ in 0..SPAWNS {
                g.mobs.list.clear();
                let id = g.mobs.spawn(skeleton, at, false, false);
                g.mobs.finalize_spawn(id, sim::hooks::Why::Natural, &mut None);
                g.mobs.out = Default::default();
            }
            start.elapsed().as_nanos() as f64 / SPAWNS as f64
        })
    });
    println!("== enchanted ==");
    println!("hit      {hit:>10.1} ns/下   （{HITS} 下，{ROUNDS} 轮中位数）");
    println!("hurt     {hurt:>10.1} ns/下   （{HITS} 下，{ROUNDS} 轮中位数，连每下重新穿上）");
    for (name, ns) in ["没附魔", "效率 V", "时运 III", "精准采集"].iter().zip(digs) {
        println!("dig      {ns:>10.1} ns/格   （{name}，{DIGS} 格，{ROUNDS} 轮中位数）");
    }
    for (name, ns) in ["没有附魔注册表", "有"].iter().zip(spawns) {
        println!("spawn    {ns:>10.1} ns/只   （骷髅，{name}，{SPAWNS} 只，{ROUNDS} 轮中位数）");
    }
}

fn median(f: fn() -> f64) -> f64 {
    f();
    let mut v: Vec<f64> = (0..ROUNDS).map(|_| f()).collect();
    v.sort_by(f64::total_cmp);
    v[ROUNDS / 2]
}

/// 临时规则目录，drop 时删掉。
struct Rules(PathBuf);

impl Rules {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let p = std::env::temp_dir().join(format!("rmc-test-{}-bench-{name}-rules", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时规则目录");
        for f in ["spawn", "loot", "breakevents", "placeevents", "leftclicks", "rightclicks", "effects"] {
            let text = files.iter().find(|x| x.0 == format!("{f}.json")).map_or("[]", |x| x.1);
            std::fs::write(p.join(format!("{f}.json")), text).expect("写规则文件");
        }
        Self(p)
    }
}

impl Drop for Rules {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn main() {
    // 用法：bench_hooks [none|empty|ten|crowd|monsters|villagers|thrown|clouds|orbs|arrows|stands|walkers|enchanted <jar>]，不写就跑 enchanted 以外的（每种一个子进程，事件总线各建各的）
    let arg = std::env::args().nth(1);
    let Some(case) = arg else {
        let me = std::env::current_exe().expect("找不到自己");
        for c in ["none", "empty", "ten", "crowd", "monsters", "villagers", "thrown", "clouds", "orbs", "arrows", "stands", "walkers"] {
            let ok = std::process::Command::new(&me).arg(c).status().expect("跑子进程").success();
            assert!(ok, "{c} 这种情况失败了");
        }
        return;
    };
    if case == "crowd" {
        HOOKS.set(None).ok();
        return crowd();
    }
    if case == "villagers" {
        return villagers();
    }
    let walk = case.ends_with("walkers");
    if let Some(dir) = case.starts_with("bridged").then(|| PathBuf::from(std::env::args().nth(2).expect("bridged 后面要跟目录"))) {
        let java = modload::Java { java_dir: dir.clone(), ..Default::default() };
        let h = modload::load(&dir.join("mods"), &dir.join("rules"), None, &java, &[]).expect("装模组");
        assert!(jvmbridge::started(), "兼容桥没有起来，量的就不是装了 jar 的样子");
        HOOKS.set(Some(Arc::new(h))).ok();
    }
    if walk {
        HOOKS.set(None).ok();
        println!("== {case} ==\nwalkers  {:>10.0} ns/刻   （1000 只，200 刻，{ROUNDS} 轮中位数）", median(walkers_round));
        return;
    }
    if case == "enchanted" {
        let jar = std::env::args().nth(2).expect("后面要写官方 26.3 jar 的路径");
        return enchanted(std::path::Path::new(&jar));
    }
    if case == "monsters" {
        return monsters();
    }
    if case == "thrown" {
        return thrown();
    }
    if case == "arrows" {
        return arrows();
    }
    if case == "clouds" {
        return clouds();
    }
    if case == "orbs" {
        return orbs();
    }
    if case == "stands" {
        return stands();
    }
    let rules = match case.as_str() {
        "none" | "bridged" => None,
        "empty" => Some(Rules::new("empty", &[])),
        "ten" => Some(Rules::new("ten", &TEN)),
        c => panic!("不认识的情况 {c}（none / empty / ten / crowd / monsters / villagers / thrown / clouds / arrows / stands / walkers / bridged / bridged-walkers）"),
    };
    let h = rules.as_ref().map(|r| Arc::new(build(&[&incontrol::MOD], &HookEnv { rules_dir: r.0.clone() }).expect("模组列表")));
    HOOKS.set(h).ok();
    let dig = median(dig_round);
    let blast = median(blast_round);
    let spawn = median(spawn_round);
    let census = median(census_round);
    let random_tick = median(random_tick_round);
    let (hit, hurt) = (median(hit_round), median(hurt_round));
    println!("== {case} ==");
    println!("dig      {:>10.0} ns/格   （{DIGS} 格，{ROUNDS} 轮中位数）", dig);
    println!("explode  {:>10.0} ns/次   （{BLASTS} 次，{ROUNDS} 轮中位数）", blast);
    println!("spawn    {:>10.0} ns/刻   （{TICKS} 刻，{ROUNDS} 轮中位数）", spawn);
    println!("census   {:>10.1} ns/刻   （{CENSUS} 次，300 只，{ROUNDS} 轮中位数）", census);
    println!("randtick {:>10.0} ns/刻   （{TICKS} 刻，半径 8 区块，{ROUNDS} 轮中位数）", random_tick);
    println!("hit      {:>10.1} ns/下   （{HITS} 下，{ROUNDS} 轮中位数）", hit);
    println!("hurt     {:>10.1} ns/下   （{HITS} 下，{ROUNDS} 轮中位数）", hurt);
}
