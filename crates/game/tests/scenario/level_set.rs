//! 场景测试：几个世界每刻轮流走（openspec 变更 level-set，`specs/level-set/spec.md`）。
//! 哪些世界有天气、只看一个世界的部分在 `crates/sim/tests/scenario/level_set.rs`。
//!
//! 世界是内存里的平地：y < 8 是石头，上面是空气，每个维度各有一份改过的方块。别的世界只由 `Game::tick` 自己走，
//! 测试不替它走；它里面的东西都经 `Game::in_level` 放进去、读出来。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::{EditWorld, edit};
use game::{Game, NoHost};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::border::Border;
use sim::gamerules::{Difficulty, Rule};
use sim::hooks::command::PermissionLevel;
use sim::hooks::{ModDef, Moment};
use sim::item::Stack;
use sim::level::Level;
use sim::mob::Kind;
use sim::place::{UP, Use};
use sim::player::GameMode;
use sim::uses::{Did, Hand};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use world::dimension::{DimensionType, overworld};
use world::{AIR, BlockId, Identifier, LevelHeight, STONE, id_of, name_of, reg};

// ---------------- 世界 ----------------

/// 地面：这一层往下是石头。
const GROUND: i32 = 8;

/// 一个维度的方块：多高，改过哪些格子。
struct Land {
    height: LevelHeight,
    over: HashMap<[i32; 3], BlockId>,
}

/// 几个维度的方块，`now` 是换在上面的那个。
struct Worlds {
    now: Identifier,
    lands: HashMap<Identifier, Land>,
}

impl Worlds {
    fn new() -> Self {
        let mut w = Self { now: overworld(), lands: HashMap::new() };
        w.add(&DimensionType::overworld(), overworld());
        w
    }

    fn add(&mut self, kind: &DimensionType, dimension: Identifier) {
        self.lands.insert(dimension, Land { height: kind.height, over: HashMap::new() });
    }

    fn land(&self) -> &Land {
        &self.lands[&self.now]
    }
}

impl Blocks for Worlds {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        let l = self.land();
        if !l.height.contains(y) {
            return AIR;
        }
        l.over.get(&[x, y, z]).copied().unwrap_or(if y < GROUND { STONE } else { AIR })
    }
    fn column_loaded(&self, _x: i32, _z: i32) -> bool {
        true
    }
    fn height(&self) -> LevelHeight {
        self.land().height
    }
}

impl EditWorld for Worlds {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        let now = self.now;
        self.lands.get_mut(&now).expect("换在上面的世界一定有").over.extend(list.iter().copied());
        !list.is_empty()
    }
    fn turn_to(&mut self, to: Identifier) -> bool {
        let known = self.lands.contains_key(&to);
        if known {
            self.now = to;
        }
        known
    }
}

// ---------------- 游戏 ----------------

fn dim(name: &str) -> Identifier {
    Identifier::parse(name).unwrap_or_else(|e| panic!("前提：{name} 是合法的名字：{e:?}"))
}

/// `rmc_test:cave`：没有天空光。
fn cave() -> Identifier {
    dim("rmc_test:cave")
}

/// `rmc_test:hills`：类型是 `minecraft:overworld`。
fn hills() -> Identifier {
    dim("rmc_test:hills")
}

/// 主世界，再按次序开 `others` 这几个。生存玩家站在主世界的 (0.5, 8, 0.5)，两手空着，没有自然生成的生物。
fn game(mods: &[&ModDef], others: &[Identifier]) -> (Game, Worlds) {
    let (mut g, mut w) = (Game::new(DVec3::new(0.5, GROUND as f64, 0.5), GameMode::Survival), Worlds::new());
    g.player.flying = false;
    g.player.on_ground = true;
    g.spawned = true;
    (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
    // 开别的世界时总线照主世界的抄，所以先装
    g.lv.set_hooks(Arc::new(sim::hooks::build(mods, &Default::default()).expect("前提：测试模组装得上")));
    g.cmd.engine = sim::commands::Commands::new(None, &g.lv.hooks);
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    for &d in others {
        let kind = if d == cave() {
            let mut k = DimensionType::new(d, 0, 128).expect("前提：高度合法");
            k.has_skylight = false;
            k
        } else {
            DimensionType::overworld()
        };
        w.add(&kind, d);
        let mut lv = Level::new(1);
        lv.dimension = d;
        lv.kind = Arc::new(kind);
        assert!(lv.game_rules.set(Rule::SPAWN_MOBS, 0));
        g.add_level(lv);
    }
    assert_eq!(g.lv.dimension, overworld(), "前提：换在上面的是主世界");
    assert_eq!(g.other_levels(), others, "前提：别的世界都开着");
    assert!(g.present, "前提：玩家在主世界");
    (g, w)
}

/// 整个服务器走 `n` 刻。
fn ticks(g: &mut Game, w: &mut Worlds, n: u32) {
    for _ in 0..n {
        g.tick(w, &mut NoHost::default());
        assert_eq!((g.lv.dimension, w.now), (overworld(), overworld()), "走完一刻换在上面的应是主世界");
    }
}

/// 在 `d` 这个世界里做 `f`。
fn inside<R>(g: &mut Game, w: &mut Worlds, d: Identifier, f: impl FnOnce(&mut Game, &mut Worlds) -> R) -> R {
    g.in_level(d, w, f).unwrap_or_else(|| panic!("前提：{d} 开着"))
}

/// 强制加载 `d` 的 (0, 0) 和周围一圈（猪走 100 刻出不去）。
fn force(g: &mut Game, w: &mut Worlds, d: Identifier) {
    inside(g, w, d, |g, _| g.lv.forceloads.extend((-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z)))));
}

fn block(g: &mut Game, w: &mut Worlds, d: Identifier, p: IVec3) -> BlockId {
    inside(g, w, d, |_, w| w.block(p.x, p.y, p.z))
}

fn id(name: &str) -> BlockId {
    id_of(name).unwrap_or_else(|| panic!("应有 {name}"))
}

/// 放一个方块，照平常那样通知周围。
fn put(g: &mut Game, w: &mut Worlds, d: Identifier, p: IVec3, name: &str) {
    inside(g, w, d, |g, w| edit(w, &mut g.lv, |e| e.set(p, id(name))));
    assert_eq!(block(g, w, d, p), id(name), "前提：{d} 的 {p} 放上了 {name}");
}

/// 在 `p` 扔一叠不动的东西，返回编号。
fn throw(g: &mut Game, w: &mut Worlds, d: Identifier, p: DVec3, name: &str, count: u8) -> u32 {
    let s = Stack::named(name, count).unwrap_or_else(|| panic!("前提：物品表里有 {name}"));
    inside(g, w, d, |g, _| {
        g.drops.spawn_item(p, DVec3::ZERO, s, 10);
        let it = g.drops.list.last().expect("前提：扔出来了");
        assert_eq!(it.age, 0, "前提：刚扔出来的 age 是 0");
        it.id
    })
}

/// `d` 里编号是 `item` 的掉落物的 `age`。
fn age(g: &mut Game, w: &mut Worlds, d: Identifier, item: u32) -> u32 {
    inside(g, w, d, |g, _| g.drops.list.iter().find(|i| i.id == item).map(|i| i.age)).unwrap_or_else(|| panic!("{d} 里应还有 {item} 号掉落物"))
}

const BUTTON: IVec3 = IVec3::new(5, GROUND, 5);

/// 在 [`BUTTON`] 放一个石头按钮，空手右键按下去。
fn press_button(g: &mut Game, w: &mut Worlds, d: Identifier) {
    put(g, w, d, BUTTON, "stone_button[face=floor,powered=false]");
    let u = Use { pos: BUTTON, face: UP, point: BUTTON.as_dvec3() + DVec3::new(0.5, 0.1, 0.5), inside: false, yaw: 0.0, pitch: 90.0, shift: false };
    let did = inside(g, w, d, |g, w| {
        let mut held = None;
        let mut hand = Hand {
            held: &mut held,
            creative: false,
            hungry: true,
            ate: None,
            eye: BUTTON.as_dvec3() + DVec3::new(0.5, 1.6, 0.5),
            give: Vec::new(),
            hotbar: Some([const { None }; 9]),
            seated: false,
            meal: None,
            bag: None,
            shift: false,
            say: None,
            hurt: (sim::vitals::Cause::InFire, 0.0),
            sel: usize::MAX,
            effects: Vec::new(),
        };
        edit(w, &mut g.lv, |e| e.use_block(&u, &mut hand))
    });
    assert_eq!(did, Did::Done, "前提：{d} 的按钮按得到");
    assert!(pressed(g, w, d), "前提：{d} 的按钮按下去了");
}

fn pressed(g: &mut Game, w: &mut Worlds, d: Identifier) -> bool {
    let b = block(g, w, d, BUTTON);
    assert!(name_of(b).contains("stone_button"), "{d} 的按钮应还在，现在是 {}", name_of(b));
    reg().is(b, "powered", "true")
}

// ---------------- 几个世界每刻轮流走 ----------------

/// level-set / 几个世界每刻轮流走 / 同一个位置互不相干
#[test]
fn same_position_in_two_levels() {
    let (mut g, mut w) = game(&[], &[cave()]);
    force(&mut g, &mut w, overworld());
    force(&mut g, &mut w, cave());
    let at = IVec3::new(3, 10, 3);
    put(&mut g, &mut w, cave(), at, "sand");
    assert_eq!(block(&mut g, &mut w, overworld(), at), AIR, "前提：主世界的 {at} 是空气");

    for tick in 1..=20 {
        ticks(&mut g, &mut w, 1);
        assert!(g.lv.falling.is_empty(), "第 {tick} 刻：主世界不该有下落的方块");
    }
    assert_eq!(block(&mut g, &mut w, cave(), at), AIR, "沙子应离开原来的位置");
    assert_eq!(block(&mut g, &mut w, cave(), IVec3::new(3, GROUND, 3)), id("sand"), "沙子应落到地上");
    assert!(inside(&mut g, &mut w, cave(), |g, _| g.lv.falling.is_empty()), "落了地就不再是下落的方块");
    assert!(!w.lands[&overworld()].over.values().any(|b| *b == id("sand")), "主世界里不该有沙子");
}

/// level-set / 几个世界每刻轮流走 / 生物和掉落物
#[test]
fn mobs_and_items_stay_in_their_level() {
    let (mut g, mut w) = game(&[], &[cave()]);
    force(&mut g, &mut w, cave());
    // 主世界也有生物和掉落物，重号才看得出来
    let cow = g.mobs.spawn(Kind::Cow, DVec3::new(4.5, GROUND as f64, 4.5), false, false);
    let dirt = throw(&mut g, &mut w, overworld(), DVec3::new(-6.5, GROUND as f64, -6.5), "dirt", 1);
    let pig = inside(&mut g, &mut w, cave(), |g, _| g.mobs.spawn(Kind::Pig, DVec3::new(8.5, GROUND as f64, 8.5), false, false));
    let cobble = throw(&mut g, &mut w, cave(), DVec3::new(2.5, GROUND as f64, 2.5), "cobblestone", 5);

    ticks(&mut g, &mut w, 100);

    let lists = |g: &mut Game, w: &mut Worlds, d| {
        inside(g, w, d, |g, _| {
            let mobs: Vec<(u32, Kind)> = g.mobs.list.iter().map(|m| (m.id, m.kind)).collect();
            let items: Vec<(u32, &str, u8, u32)> = g.drops.list.iter().map(|i| (i.id, i.stack.name(), i.stack.count, i.age)).collect();
            (mobs, items)
        })
    };
    let (mobs, items) = lists(&mut g, &mut w, cave());
    assert_eq!(mobs, [(pig, Kind::Pig)], "rmc_test:cave 的生物");
    assert_eq!(items, [(cobble, "cobblestone", 5, 100)], "rmc_test:cave 的掉落物：编号、名字、几个、age");
    let (here, lying) = lists(&mut g, &mut w, overworld());
    assert_eq!(here, [(cow, Kind::Cow)], "主世界的生物");
    assert_eq!(lying, [(dirt, "dirt", 1, 100)], "主世界的掉落物");
    let ids: HashSet<u32> = mobs.iter().chain(&here).map(|m| m.0).collect();
    assert_eq!(ids.len(), 2, "两个世界的生物不该重号");
    let ids: HashSet<u32> = items.iter().chain(&lying).map(|i| i.0).collect();
    assert_eq!(ids.len(), 2, "两个世界的掉落物不该重号");
}

/// level-set / 几个世界每刻轮流走 / 计划刻
#[test]
fn button_pops_on_the_same_tick() {
    let (mut g, mut w) = game(&[], &[cave()]);
    let both = [overworld(), cave()];
    for d in both {
        press_button(&mut g, &mut w, d);
    }
    for tick in 1..=20 {
        ticks(&mut g, &mut w, 1);
        for d in both {
            assert_eq!(pressed(&mut g, &mut w, d), tick < 20, "第 {tick} 刻，{d} 的按钮是不是还按着");
        }
    }
}

/// level-set / 几个世界每刻轮流走 / 冻结
#[test]
fn freeze_stops_every_level() {
    let (mut g, mut w) = game(&[], &[cave()]);
    let both = [overworld(), cave()];
    let air = DVec3::new(8.5, 12.0, 8.5);
    let mut pigs = Vec::new();
    for d in both {
        force(&mut g, &mut w, d);
        press_button(&mut g, &mut w, d);
        // 悬在空中，不冻结的话下一刻就往下掉
        pigs.push(inside(&mut g, &mut w, d, |g, _| g.mobs.spawn(Kind::Pig, air, false, false)));
    }
    let pos = |g: &mut Game, w: &mut Worlds, d, pig| inside(g, w, d, |g, _| g.mobs.get(pig).map(|m| m.pos)).unwrap_or_else(|| panic!("{d} 的猪应还在"));

    let o = g.execute("tick freeze", PermissionLevel::Owners, &mut w);
    assert!(o.error.is_none(), "前提：tick freeze 执行得了");
    ticks(&mut g, &mut w, 40);
    for (d, pig) in both.into_iter().zip(&pigs) {
        assert_eq!(pos(&mut g, &mut w, d, *pig), air, "冻结着，{d} 的猪不该动");
        assert!(pressed(&mut g, &mut w, d), "冻结着，{d} 的按钮不该弹起");
    }

    // 对照：解冻以后都接着走
    let o = g.execute("tick unfreeze", PermissionLevel::Owners, &mut w);
    assert!(o.error.is_none(), "前提：tick unfreeze 执行得了");
    ticks(&mut g, &mut w, 20);
    for (d, pig) in both.into_iter().zip(&pigs) {
        assert!(pos(&mut g, &mut w, d, *pig).y < air.y, "解冻以后 {d} 的猪应往下掉");
        assert!(!pressed(&mut g, &mut w, d), "解冻以后过了 20 刻，{d} 的按钮应弹起");
    }
}

// ---------------- 整个服务器共用的状态 ----------------

/// level-set / 整个服务器共用的状态 / 时间只走一遍
#[test]
fn time_passes_once_for_three_levels() {
    static SEEN: Mutex<Vec<(Identifier, u64)>> = Mutex::new(Vec::new());
    static MOD: ModDef = ModDef {
        id: "rmc_test_level_set_time",
        deps: &[],
        init: |r| r.on_level_tick(|ev| SEEN.lock().unwrap().push((ev.dimension(), ev.edits.lv.time))),
    };
    let (mut g, mut w) = game(&[&MOD], &[cave(), hills()]);
    let (time, now) = (g.lv.time, g.time.now());

    ticks(&mut g, &mut w, 100);

    assert_eq!(g.lv.time - time, 100, "游戏刻应加 100");
    assert_eq!(g.time.now() - now, 100.0, "时刻应加 100");
    let seen = SEEN.lock().unwrap();
    let by = |d: Identifier| seen.iter().filter(|s| s.0 == d).map(|s| s.1).collect::<Vec<u64>>();
    let main = by(overworld());
    assert_eq!(main.len(), 100, "主世界每刻看一次");
    for d in [cave(), hills()] {
        assert_eq!(by(d), main, "{d} 每刻看到的游戏刻应和主世界的一样");
    }
    drop(seen);
    for d in [cave(), hills()] {
        assert_eq!(inside(&mut g, &mut w, d, |g, _| g.lv.time) - time, 100, "走完以后在 {d} 里读到的游戏刻");
    }
}

/// level-set / 整个服务器共用的状态 / 规则在别的世界里改
#[test]
fn difficulty_set_in_another_level() {
    static SEEN: Mutex<Vec<Difficulty>> = Mutex::new(Vec::new());
    static MOD: ModDef = ModDef {
        id: "rmc_test_level_set_difficulty",
        deps: &[],
        init: |r| {
            r.on_level_tick(|ev| {
                if ev.dimension() == cave() {
                    ev.edits.lv.difficulty = Difficulty::Hard;
                } else {
                    SEEN.lock().unwrap().push(ev.edits.lv.difficulty);
                }
            })
        },
    };
    let (mut g, mut w) = game(&[&MOD], &[cave()]);
    ticks(&mut g, &mut w, 2);
    assert_eq!(*SEEN.lock().unwrap(), [Difficulty::Normal, Difficulty::Hard], "主世界两刻里看到的难度：第一刻 rmc_test:cave 还没走，第二刻已经改了");
    assert_eq!(g.lv.difficulty, Difficulty::Hard, "主世界的难度");
}

/// level-set / 整个服务器共用的状态 / 边界各是各的
#[test]
fn each_level_has_its_own_border() {
    let (mut g, mut w) = game(&[], &[cave()]);
    let default = Border::default().size();
    assert_ne!(default, 100.0, "前提：默认的直径不是 100");
    let o = g.execute("worldborder set 100", PermissionLevel::Owners, &mut w);
    assert!(o.error.is_none(), "前提：worldborder set 执行得了");
    ticks(&mut g, &mut w, 1);
    assert_eq!(g.lv.border.size(), 100.0, "主世界的边界直径");
    assert_eq!(inside(&mut g, &mut w, cave(), |g, _| g.lv.border.size()), default, "rmc_test:cave 的边界直径");
}

// ---------------- 天气 ----------------

/// level-set / 天气 / 没有天空的维度
#[test]
fn no_rain_without_a_sky() {
    let (mut g, mut w) = game(&[], &[cave()]);
    g.lv.weather.set(1, 6000);
    ticks(&mut g, &mut w, 200);
    assert!(g.lv.weather.is_raining(), "主世界应在下雨");
    assert_eq!(g.lv.weather.rain_time, 5800, "只有主世界减倒计时");
    let (raining, left) = inside(&mut g, &mut w, cave(), |g, _| (g.lv.weather.is_raining(), g.lv.weather.rain_time));
    assert!(!raining, "rmc_test:cave 不该下雨");
    assert_eq!(left, 5800, "倒计时是共用的，在 rmc_test:cave 里读到的也是这个数");
}

/// level-set / 天气 / 两个露天的维度
#[test]
fn two_open_levels_count_down_twice() {
    let (mut g, mut w) = game(&[], &[hills()]);
    g.lv.weather.set(1, 6000);
    ticks(&mut g, &mut w, 200);
    assert_eq!(g.lv.weather.rain_time, 5600, "两个世界各减一次");
    assert!(g.lv.weather.is_raining(), "主世界应在下雨");
    assert!(inside(&mut g, &mut w, hills(), |g, _| g.lv.weather.is_raining()), "rmc_test:hills 应在下雨");
}

// ---------------- 没人的世界停下来 ----------------

/// level-set / 没人的世界停下来 / 停下和接着走
#[test]
fn empty_level_stops_and_goes_on() {
    // 两种强制加载：`/forceload` 的，方块占着的
    let ways: [(&str, fn(&mut Level, bool)); 2] = [
        ("forceloads", |lv, on| {
            lv.forceloads.clear();
            lv.forceloads.extend(on.then_some((0, 0)));
        }),
        ("forced", |lv, on| {
            lv.forced.clear();
            lv.forced.extend(on.then_some((IVec3::new(1, 4, 1), [0, 1, 0, 1])));
        }),
    ];
    for (way, set) in ways {
        let (mut g, mut w) = game(&[], &[cave()]);
        let load = |g: &mut Game, w: &mut Worlds, on: bool| inside(g, w, cave(), |g, _| set(&mut g.lv, on));
        load(&mut g, &mut w, true);
        let cobble = throw(&mut g, &mut w, cave(), DVec3::new(8.5, GROUND as f64, 8.5), "cobblestone", 5);
        // 比 300 多：强制加载着就一直走
        ticks(&mut g, &mut w, 310);
        let before = age(&mut g, &mut w, cave(), cobble);
        assert_eq!(before, 310, "{way}：强制加载着，圆石每刻老 1");

        load(&mut g, &mut w, false);
        ticks(&mut g, &mut w, 400);
        let stopped = age(&mut g, &mut w, cave(), cobble);
        // `ServerLevel.tick`：有人的那一刻 `emptyTime` 清零再加 1，以后 2 到 299 还走，正好 298 刻（规格写「最多加 300」）
        assert_eq!(stopped - before, 298, "{way}：去掉强制加载以后 age 加了多少");

        load(&mut g, &mut w, true);
        ticks(&mut g, &mut w, 10);
        assert_eq!(age(&mut g, &mut w, cave(), cobble) - stopped, 10, "{way}：加载回来以后应当刻接着走");
    }
}

/// level-set / 没人的世界停下来 / 主世界有人时不停
#[test]
fn level_with_a_player_never_stops() {
    let (mut g, mut w) = game(&[], &[cave()]);
    assert!(g.lv.forceloads.is_empty() && g.lv.forced.is_empty(), "前提：主世界没有强制加载的区块，只有玩家");
    // 三格开外，捡不到
    let cobble = throw(&mut g, &mut w, overworld(), DVec3::new(3.5, GROUND as f64, 0.5), "cobblestone", 5);
    ticks(&mut g, &mut w, 400);
    assert_eq!(age(&mut g, &mut w, overworld(), cobble), 400, "玩家身边的圆石");
}

/// level-set / 没人的世界停下来 / 需求正文：停下以后计划刻、天气、边界照走
#[test]
fn stopped_level_keeps_schedule_weather_and_border() {
    let (mut g, mut w) = game(&[], &[hills()]);
    let cobble = throw(&mut g, &mut w, hills(), DVec3::new(8.5, GROUND as f64, 8.5), "cobblestone", 5);
    ticks(&mut g, &mut w, 400);
    let stopped = age(&mut g, &mut w, hills(), cobble);
    // 从来没有人的，`emptyTime` 从 1 数到 299
    assert_eq!(stopped, 299, "前提：rmc_test:hills 走过、又停下了");

    press_button(&mut g, &mut w, hills());
    inside(&mut g, &mut w, hills(), |g, _| g.lv.border.lerp(100.0, 50.0, 20));
    g.lv.weather.set(1, 6000);
    let rain = inside(&mut g, &mut w, hills(), |g, _| g.lv.weather.rain);
    assert_eq!(rain, 0.0, "前提：rmc_test:hills 还没下雨");
    ticks(&mut g, &mut w, 20);
    assert_eq!(age(&mut g, &mut w, hills(), cobble), stopped, "前提：这 20 刻里一直停着");
    assert!(!pressed(&mut g, &mut w, hills()), "计划刻照走：按钮应弹起");
    let (size, rain) = inside(&mut g, &mut w, hills(), |g, _| (g.lv.border.size(), g.lv.weather.rain));
    assert_eq!(size, 50.0, "边界照走");
    assert!(rain > 0.0, "天气照走：雨应渐渐变大");
    assert_eq!(g.lv.weather.rain_time, 5960, "天气照走：两个世界各减 20 次");
}

// ---------------- 世界事件每个世界一次 ----------------

/// level-set / 世界事件每个世界一次 / 每刻
#[test]
fn moments_of_one_tick() {
    static SEEN: Mutex<Vec<(Moment, Identifier)>> = Mutex::new(Vec::new());
    static LEVELS: Mutex<Vec<Identifier>> = Mutex::new(Vec::new());
    static MOD: ModDef = ModDef {
        id: "rmc_test_level_set_moments",
        deps: &[],
        init: |r| {
            r.on_moment(|at, cx| SEEN.lock().unwrap().push((at, cx.dimension())));
            r.on_level_tick(|ev| LEVELS.lock().unwrap().push(ev.dimension()));
        },
    };
    let (mut g, mut w) = game(&[&MOD], &[cave()]);
    ticks(&mut g, &mut w, 1);
    // 规格没说 `ServerPre`、`ServerPost` 的维度，不比
    let seen: Vec<_> = SEEN.lock().unwrap().iter().map(|&(at, d)| (at, (!matches!(at, Moment::ServerPre | Moment::ServerPost)).then_some(d))).collect();
    let (main, cave) = (Some(overworld()), Some(cave()));
    let want = [
        (Moment::ServerPre, None),
        (Moment::LevelPre, main),
        (Moment::LevelPost, main),
        (Moment::LevelPre, cave),
        (Moment::LevelPost, cave),
        (Moment::ServerPost, None),
    ];
    assert_eq!(seen, want, "一刻里的时刻和维度");
    assert_eq!(LEVELS.lock().unwrap().iter().map(|d| Some(*d)).collect::<Vec<_>>(), [main, cave], "`LevelTick` 每个世界一次");
}

/// level-set / 世界事件每个世界一次 / 处理器改方块
#[test]
fn handler_writes_to_its_own_level() {
    const AT: IVec3 = IVec3::new(0, 5, 0);
    static MOD: ModDef = ModDef {
        id: "rmc_test_level_set_write",
        deps: &[],
        init: |r| {
            r.on_level_tick(|ev| {
                if ev.dimension() == cave() {
                    ev.edits.set(AT, id("gold_block"));
                }
            })
        },
    };
    let (mut g, mut w) = game(&[&MOD], &[cave()]);
    for d in [overworld(), cave()] {
        assert_eq!(block(&mut g, &mut w, d, AT), STONE, "前提：{d} 的 {AT} 本来是石头");
    }
    ticks(&mut g, &mut w, 1);
    assert_eq!(block(&mut g, &mut w, cave(), AT), id("gold_block"), "rmc_test:cave 的 {AT}");
    assert_eq!(block(&mut g, &mut w, overworld(), AT), STONE, "主世界的 {AT} 不该变");
}

// ---------------- 补充：换世界的那一下、命令引擎看几个世界 ----------------

/// 换在上面的是哪个：游戏和方块两边。
fn now(g: &Game, w: &Worlds) -> (Identifier, Identifier) {
    (g.lv.dimension, w.now)
}

// 补充：嵌套着换，每一层退出时回到进来时的那个；没开的世界不跑
#[test]
fn nested_levels_unwind_in_order() {
    let (mut g, mut w) = game(&[], &[cave(), hills()]);
    let ran = g.in_level(cave(), &mut w, |g, w| {
        assert_eq!(now(g, w), (cave(), cave()));
        g.in_level(hills(), w, |g, w| {
            assert_eq!(now(g, w), (hills(), hills()));
            // 主世界这时停在一边，照样换得上来；已经在上面的直接跑
            g.in_level(overworld(), w, |g, w| assert_eq!(now(g, w), (overworld(), overworld()))).expect("主世界开着");
            g.in_level(hills(), w, |g, w| assert_eq!(now(g, w), (hills(), hills()))).expect("山地在上面");
            assert_eq!(now(g, w), (hills(), hills()));
            g.lv.time += 5;
        })
        .expect("山地开着");
        assert_eq!(now(g, w), (cave(), cave()));
        g.lv.time
    });
    assert_eq!(now(&g, &w), (overworld(), overworld()));
    assert_eq!(ran, Some(g.lv.time), "最里面改的时间一路带出来");
    assert_eq!(g.lv.time, 5);
    assert!(g.present, "玩家回到主世界");
    assert_eq!(g.other_levels(), [cave(), hills()], "次序不变");
    assert_eq!(g.in_level(dim("rmc_test:none"), &mut w, |_, _| panic!("没有这个世界")), None);
    assert_eq!(now(&g, &w), (overworld(), overworld()));
}

// 补充：里面恐慌了也换得回来，共用的状态和玩家都在
#[test]
fn panic_inside_a_level_turns_back() {
    let (mut g, mut w) = game(&[], &[cave()]);
    g.lv.time = 77;
    g.inv.items[0] = Stack::named("stone", 3);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        g.in_level(cave(), &mut w, |g, _| {
            g.lv.time += 1;
            panic!("故意的");
        })
    }));
    assert!(r.is_err(), "恐慌应照样传出来");
    assert_eq!(now(&g, &w), (overworld(), overworld()));
    assert_eq!(g.lv.time, 78);
    assert!(g.present, "玩家回到主世界");
    assert_eq!(g.inv.items[0].as_ref().map(|s| (s.name(), s.count)), Some(("stone", 3)));
    ticks(&mut g, &mut w, 1);
}

// 补充：换到没有人的世界时玩家的背包和末影箱收在一边，那边改的落不到玩家身上
#[test]
fn stand_in_never_touches_the_player() {
    let (mut g, mut w) = game(&[], &[cave()]);
    g.inv.items[0] = Stack::named("stone", 3);
    g.lv.ender[0] = Stack::named("diamond", 2);
    let me = g.id;
    inside(&mut g, &mut w, cave(), |g, _| {
        assert!(!g.present, "洞里没有人");
        assert_ne!(g.id, me, "替身不用玩家的编号");
        assert!(g.inv.items.iter().chain(&g.lv.ender).all(|s| s.is_none()), "替身两手空空");
        g.inv.items[1] = Stack::named("dirt", 1);
        g.lv.ender[1] = Stack::named("dirt", 1);
    });
    assert_eq!((g.id, g.present), (me, true));
    let held = |v: &[sim::item::Slot]| v.iter().flatten().map(|s| (s.name().to_string(), s.count)).collect::<Vec<_>>();
    assert_eq!(held(&g.inv.items), [("stone".to_string(), 3)]);
    assert_eq!(held(&g.lv.ender), [("diamond".to_string(), 2)]);
    // 替身收到的不攒着
    ticks(&mut g, &mut w, 1);
    inside(&mut g, &mut w, cave(), |g, _| assert!(g.inv.items.iter().chain(&g.lv.ender).all(|s| s.is_none()), "下一刻换了新的替身"));
}

// advancements / 起作用的触发器 / 繁殖（主世界的进度经过洞穴走刻后仍能结算，F1）
#[test]
fn bred_animals_with_a_second_level() {
    let packs = Pack(std::env::temp_dir().join(format!("rmc-test-level-bred-{}", std::process::id())));
    let folder = packs.0.join("a/data/t/advancement");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(packs.0.join("a/pack.mcmeta"), r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#).unwrap();
    std::fs::write(folder.join("cow.json"), r#"{"criteria":{"x":{"trigger":"minecraft:bred_animals"}}}"#).unwrap();
    let (mut g, mut w) = game(&[], &[cave()]);
    g.cmd.engine = sim::commands::Commands::new(Some(packs.0.clone()), &g.lv.hooks);
    force(&mut g, &mut w, cave());
    ticks(&mut g, &mut w, 1);
    assert_eq!(g.cmd.engine.advancement_done("t:cow"), Some(false), "前提：繁殖进度已载入，尚未完成");

    for x in [3.0, 4.5] {
        let id = g.mobs.spawn(Kind::Cow, DVec3::new(x, GROUND as f64, 3.5), false, false);
        let i = g.mobs.find(id).expect("前提：主世界的牛在");
        g.mobs.list[i].love = 600;
    }
    for n in 0.. {
        assert!(n < 400, "400 刻后主世界还没生出小牛");
        assert_eq!(g.cmd.engine.advancement_done("t:cow"), Some(false), "小牛出生前不能完成繁殖进度");
        ticks(&mut g, &mut w, 1);
        if g.mobs.list.iter().any(|m| m.kind == Kind::Cow && m.baby()) {
            break;
        }
    }
    // 小牛出生的那一刻还会轮到洞穴，下一刻主世界的命令引擎结算这次繁殖。
    ticks(&mut g, &mut w, 1);
    assert_eq!(g.cmd.engine.advancement_done("t:cow"), Some(true), "主世界玩家应获得繁殖进度");
}

/// 在 `d` 里跑一条命令，要不报错。
fn run(g: &mut Game, w: &mut Worlds, d: Identifier, line: &str) -> sim::commands::Outcome {
    let o = inside(g, w, d, |g, w| g.execute(line, PermissionLevel::Owners, w));
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    o
}

// 补充：命令引擎每刻清掉不在了的实体的标签，别的世界的生物不算不在
#[test]
fn tags_of_mobs_elsewhere_are_kept() {
    let (mut g, mut w) = game(&[], &[cave()]);
    let pig = inside(&mut g, &mut w, cave(), |g, _| g.mobs.spawn(Kind::Pig, DVec3::new(8.5, GROUND as f64, 8.5), false, false));
    run(&mut g, &mut w, cave(), "tag @e[type=pig] add t");
    ticks(&mut g, &mut w, 5);
    assert_eq!(run(&mut g, &mut w, cave(), "execute if entity @e[tag=t]").results, [(true, 1)], "洞里那只猪的标签应还在");
    // 真不在了的照样清：换一只编号一样的来看
    let gone = inside(&mut g, &mut w, cave(), |g, _| {
        let i = g.mobs.list.iter().position(|m| m.id == pig).expect("猪应还在");
        g.mobs.list.remove(i)
    });
    ticks(&mut g, &mut w, 1);
    inside(&mut g, &mut w, cave(), |g, _| g.mobs.list.push(gone));
    assert_eq!(run(&mut g, &mut w, cave(), "execute if entity @e[type=pig]").results, [(true, 1)], "前提：猪放回去了");
    assert_eq!(run(&mut g, &mut w, cave(), "execute unless entity @e[tag=t]").results, [(true, 1)], "不在过的那只标签应清掉了");
}

// 补充：队伍的碰撞规则管得到别的世界的生物
#[test]
fn teams_reach_mobs_elsewhere() {
    // 两只猪叠着站，走 3 刻以后隔多远
    let apart = |team: bool| {
        let (mut g, mut w) = game(&[], &[cave()]);
        force(&mut g, &mut w, cave());
        for x in [8.4, 8.6] {
            inside(&mut g, &mut w, cave(), |g, _| g.mobs.spawn(Kind::Pig, DVec3::new(x, GROUND as f64, 8.5), false, false));
        }
        if team {
            for line in ["team add t", "team modify t collisionRule never", "team join t @e[type=pig]"] {
                run(&mut g, &mut w, cave(), line);
            }
        }
        ticks(&mut g, &mut w, 3);
        inside(&mut g, &mut w, cave(), |g, _| (g.mobs.list[0].pos - g.mobs.list[1].pos).length())
    };
    assert!(apart(false) > 0.21, "前提：没有队伍的猪互相推开");
    assert!((apart(true) - 0.2).abs() < 1e-6, "不碰撞的队伍里的猪不该互相推");
}

// level-set / 天气 / 开世界时已有雷雨，露天的世界立即下到最大
#[test]
fn prepare_existing_rain() {
    let (mut g, mut w) = game(&[], &[]);
    g.lv.weather.set(2, 600);
    let mut lv = Level::new(1);
    lv.dimension = hills();
    w.add(&lv.kind, hills());
    g.add_level(lv);
    inside(&mut g, &mut w, hills(), |g, _| {
        assert_eq!(g.lv.weather.levels(1.0), [1.0, 1.0]);
        assert_eq!(g.lv.weather.rain_time, 600);
    });
}

// level-set / 没人的世界停下来 / 冻结时有过加载票，重新走刻时从零数
#[test]
fn frozen_ticket_resets_empty_time() {
    let (mut g, mut w) = game(&[], &[cave()]);
    let item = throw(&mut g, &mut w, cave(), DVec3::new(8.5, 8.0, 8.5), "cobblestone", 5);
    ticks(&mut g, &mut w, 310);
    assert_eq!(age(&mut g, &mut w, cave(), item), 299);
    assert!(g.execute("tick freeze", PermissionLevel::Owners, &mut w).error.is_none());
    force(&mut g, &mut w, cave());
    ticks(&mut g, &mut w, 1);
    inside(&mut g, &mut w, cave(), |g, _| g.lv.forceloads.clear());
    assert_eq!(age(&mut g, &mut w, cave(), item), 299);
    assert!(g.execute("tick unfreeze", PermissionLevel::Owners, &mut w).error.is_none());
    ticks(&mut g, &mut w, 300);
    assert_eq!(age(&mut g, &mut w, cave(), item), 598);
}

// level-set / 几个世界每刻轮流走 / 已登记的世界没有方块仓库时不能跳过
#[test]
#[should_panic(expected = "rmc_test:cave")]
fn missing_store_stops_tick() {
    let (mut g, mut w) = game(&[], &[cave()]);
    w.lands.remove(&cave());
    ticks(&mut g, &mut w, 1);
}

// level-set / 几个世界每刻轮流走 / 换不回原来的仓库不能接着写
#[test]
#[should_panic(expected = "minecraft:overworld")]
fn missing_store_on_return() {
    let (mut g, mut w) = game(&[], &[cave()]);
    inside(&mut g, &mut w, cave(), |_, w| { w.lands.remove(&overworld()); });
}

// level-set / 几个世界每刻轮流走 / 没人时只走强制加载区块里的抛射物
#[test]
fn forced_shots_stay_in_range() {
    let (mut g, mut w) = game(&[], &[cave()]);
    inside(&mut g, &mut w, cave(), |g, _| {
        g.lv.forceloads.insert((0, 0));
        for i in 0..2 {
            let mut shot = sim::mob::Shot::replica(i + 1, DVec3::new(8.0 + 32.0 * i as f64, 20.0, 8.0), STONE);
            shot.vel = DVec3::X;
            g.mobs.shots.push(shot);
        }
    });
    ticks(&mut g, &mut w, 1);
    inside(&mut g, &mut w, cave(), |g, _| {
        assert!(g.mobs.shots[0].pos.x > 8.0);
        assert_eq!(g.mobs.shots[1].pos.x, 40.0);
    });
}

// 补充：没有人的世界里强制加载的区块，生物留着、照走，也不生成新的（怪物在 sim 的 scenario_world_rules_mobs）
#[test]
fn forced_chunks_without_players_keep_their_mobs() {
    let (mut g, mut w) = game(&[], &[cave()]);
    force(&mut g, &mut w, cave());
    let pig = inside(&mut g, &mut w, cave(), |g, _| g.mobs.spawn(Kind::Pig, DVec3::new(8.5, 12.0, 8.5), false, false));
    ticks(&mut g, &mut w, 40);
    let (y, count) = inside(&mut g, &mut w, cave(), |g, _| (g.mobs.get(pig).map(|m| m.pos.y), g.mobs.list.len()));
    assert!(y.is_some_and(|y| y < 12.0), "猪应还在，而且走过：{y:?}");
    assert_eq!(count, 1, "没有玩家的世界不生成生物");
}

// 补充：没有人的世界里强制加载的区块，蜂巢是方块实体，照样走
#[test]
fn hives_tick_in_forced_chunks_without_players() {
    let (mut g, mut w) = game(&[], &[cave()]);
    let hive = IVec3::new(8, GROUND, 8);
    put(&mut g, &mut w, cave(), hive, "bee_nest");
    force(&mut g, &mut w, cave());
    inside(&mut g, &mut w, cave(), |g, _| {
        g.mobs.hives.insert(hive, sim::mob::bee::Hive { bees: vec![sim::mob::bee::Guest { ticks: 0, min: 600, nectar: false, age: 0, health: 10.0, flower: None }] });
    });
    ticks(&mut g, &mut w, 5);
    let stayed = inside(&mut g, &mut w, cave(), |g, _| g.mobs.hives[&hive].bees[0].ticks);
    assert_eq!(stayed, 5, "巢里的蜜蜂应数着待了几刻");
}

/// 临时的 `datapacks` 目录，丢掉时删掉。
struct Pack(std::path::PathBuf);

impl Drop for Pack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// 补充：别的世界里漏斗碰到的战利品箱照样掷，掷在自己的世界里
#[test]
fn hopper_unpacks_a_loot_chest_elsewhere() {
    let (mut g, mut w) = game(&[], &[cave()]);
    let dir = Pack(std::env::temp_dir().join(format!("rmc-test-level-loot-{}", std::process::id())));
    let table = dir.0.join("a/data/t/loot_table");
    std::fs::create_dir_all(&table).expect("建不了临时目录");
    std::fs::write(dir.0.join("a/pack.mcmeta"), r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#).expect("写不了文件");
    let json = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stone","modifier":{"type":"minecraft:set_count","count":3}}]}]}"#;
    std::fs::write(table.join("a.json"), json).expect("写不了文件");
    g.cmd.engine = sim::commands::Commands::new(Some(dir.0.clone()), &g.lv.hooks);

    force(&mut g, &mut w, cave());
    run(&mut g, &mut w, cave(), r#"setblock 2 10 2 chest{LootTable:"t:a",LootTableSeed:5L}"#);
    run(&mut g, &mut w, cave(), "setblock 2 9 2 hopper");
    // 一次一个，每次隔 8 刻
    ticks(&mut g, &mut w, 60);
    let hopper = IVec3::new(2, 9, 2);
    let got = inside(&mut g, &mut w, cave(), |g, _| {
        let be = g.lv.entities.get(&hopper).expect("漏斗应有方块实体");
        be.items.iter().flatten().map(|s| (s.name().to_string(), s.count)).collect::<Vec<_>>()
    });
    assert_eq!(got, [("stone".to_string(), 3)]);
    assert!(g.lv.entities.get(&hopper).is_none(), "主世界的同一格没有东西");
}

/// 把真实区块仓库接到游戏刻，加载票、延迟写入和读取都由仓库处理。
struct TicketWorld {
    store: world::chunks::ChunkStore,
    lights: world::lights::Lights,
}

impl Blocks for TicketWorld {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        if !self.store.height().contains(y) {
            return AIR;
        }
        self.store.block(x, y, z).unwrap_or(AIR)
    }

    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.store.column_loaded(x, z)
    }

    fn height(&self) -> LevelHeight {
        self.store.height()
    }
}

impl EditWorld for TicketWorld {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.store.set_blocks(list)
    }

    fn turn_to(&mut self, to: Identifier) -> bool {
        self.store.turn_to(to, &mut self.lights)
    }

    fn secondary_store(&mut self) -> Option<(&mut world::chunks::ChunkStore, &mut world::lights::Lights)> {
        Some((&mut self.store, &mut self.lights))
    }

    fn light(&self, p: IVec3) -> [u8; 2] {
        let (sky, block) = self.lights.light_at(p.x, p.y, p.z);
        [sky, block]
    }
}

fn ticket_game(mods: &[&ModDef]) -> (Game, TicketWorld) {
    use world::generator::{GeneratorContext, LevelStem, Registry, flat_id};
    use world::terrain_gen::Terrain;

    let (mut g, mut flat) = game(mods, &[cave()]);
    let dimension = inside(&mut g, &mut flat, cave(), |g, _| (*g.lv.kind).clone());
    // 和服务端的卸载岩浆场景一样，洞穴在 y=0 铺基岩、y=1 铺石头。
    let stem = LevelStem {
        dimension,
        generator: flat_id(),
        settings: serde_json::json!({"settings": {"layers": [
            {"block": "minecraft:bedrock", "height": 1},
            {"block": "minecraft:stone", "height": 1}
        ]}}),
    };
    let context = GeneratorContext {
        seed: 1,
        settings: &stem.settings,
        dimension: &stem.dimension,
        jar: None,
        bare: &[],
        generated: &Default::default(),
        table: None,
        biome_tags: &Default::default(),
        packs: &[],
    };
    let terrain = Registry::builtin().create(flat_id(), stem.clone(), &context).expect("前提：洞穴超平坦可生成");
    let main = Arc::new(Terrain::flat());
    g.lv.kind = Arc::new(main.stem().dimension.clone());
    let pools = Arc::new(jobs::pools_of(1));
    let lights = world::lights::Lights::new(main.height(), pools.clone());
    let mut store = world::chunks::ChunkStore::new(main, 1, pools);
    store.add_dimension(cave(), Arc::new(terrain));
    (g, TicketWorld { store, lights })
}

// level-set / 没人的世界停下来 / F4：卸载列的刀片刺网不扎牛
#[test]
fn unloaded_razor_wire_does_not_hurt_cows() {
    const LOADED: IVec3 = IVec3::new(8, 2, 8);
    const UNLOADED: IVec3 = IVec3::new(40, 2, 8);
    // 刺网和冲压机都在内置的科技注册表里，无须在场景进程中安装模组。
    const WIRE: &str = "immersiveengineering:razor_wire";
    static MOD: ModDef = ModDef {
        id: "rmc_test_cave_razor_wire",
        deps: &[],
        init: |r| {
            r.on_level_tick(|ev| {
                if ev.dimension() == cave() && !ev.edits.lv.forceloads.contains(&(2, 0)) && ev.edits.get(LOADED) == AIR {
                    for at in [LOADED, UNLOADED] {
                        ev.edits.set(at, id(WIRE));
                    }
                }
            });
        },
    };
    let (mut g, mut w) = ticket_game(&[&MOD]);
    g.in_level(cave(), &mut w, |g, _| g.lv.forceloads.extend([(0, 0), (2, 0)])).unwrap();
    assert!(g.tick(&mut w, &mut NoHost).ran);
    let [(loaded, loaded_health), (unloaded, unloaded_health)] = g.in_level(cave(), &mut w, |g, w| {
        let cows = [LOADED, UNLOADED].map(|at| {
            assert!(w.column_loaded(at.x, at.z), "前提：两列最初都已加载");
            assert_eq!(w.block(at.x, at.y, at.z), AIR);
            let cow = g.mobs.spawn(Kind::Cow, at.as_dvec3() + DVec3::new(0.5, 0.15, 0.5), false, false);
            (cow, g.mobs.get(cow).unwrap().health)
        });
        assert!(g.lv.forceloads.remove(&(2, 0)));
        cows
    }).unwrap();

    // 撤票的这刻末尾写刺网，下一刻生物碰撞才读到它。
    assert!(g.tick(&mut w, &mut NoHost).ran);
    g.in_level(cave(), &mut w, |g, w| {
        assert!(w.column_loaded(LOADED.x, LOADED.z));
        assert!(!w.column_loaded(UNLOADED.x, UNLOADED.z));
        for (at, cow, health) in [(LOADED, loaded, loaded_health), (UNLOADED, unloaded, unloaded_health)] {
            assert!(reg().same_block(w.block(at.x, at.y, at.z), id(WIRE)), "前提：处理器写入的刺网可读");
            let cow = g.mobs.get(cow).expect("前提：碰到刺网前牛还在");
            assert_eq!(cow.health, health);
            let cell = sim::Aabb::new(at.as_dvec3(), at.as_dvec3() + 1.0);
            assert!(cell.intersects(&cow.bbox().deflate(1e-5)), "前提：牛的碰撞箱和刺网在同一格");
        }
    }).unwrap();
    assert!(g.tick(&mut w, &mut NoHost).ran);
    g.in_level(cave(), &mut w, |g, _| {
        assert_eq!(
            g.mobs.get(loaded).expect("已加载列的牛应还在").health,
            loaded_health - sim::tech::razor::damage(0),
            "已加载列里的牛应被刺网扎一下"
        );
        assert_eq!(
            g.mobs.get(unloaded).expect("卸载列的牛应还在").health,
            unloaded_health,
            "卸载列里的牛不该被刺网扎"
        );
    }).unwrap();
}

// level-set / 没人的世界停下来 / F2（稳定性第 3 条）：边界的 TNT 只炸到已加载列的实体
#[test]
fn tnt_at_ticket_boundary_spares_unloaded_entities() {
    use sim::place::{N, vec};
    use sim::things::HEAD;

    const BLAST: IVec3 = IVec3::new(15, 2, 8);
    const LOADED_X: i32 = 14;
    const UNLOADED_X: i32 = 16;
    let (mut g, mut w) = ticket_game(&[]);
    let helmet = Stack::named("carved_pumpkin", 1).expect("前提：有雕刻南瓜");
    let diamond = Stack::named("diamond", 1).expect("前提：有钻石");
    g.in_level(cave(), &mut w, |g, _| g.lv.forceloads.extend([(0, 0), (1, 0)])).unwrap();
    assert!(g.tick(&mut w, &mut NoHost).ran);

    let [unloaded_cow, loaded_cow] = g.in_level(cave(), &mut w, |g, w| {
        // 先放将要卸载的牛，让已加载的牛排在生物列表的下一项。
        let cows = [UNLOADED_X, LOADED_X].map(|x| {
            assert!(w.column_loaded(x, BLAST.z), "前提：两列最初都已加载");
            let stand = IVec3::new(x, 2, 6);
            let frame = IVec3::new(x, 2, 10);
            edit(w, &mut g.lv, |e| {
                assert!(e.put_stand(stand, 0.0), "前提：盔甲架已放下");
                let i = e.lv.stands.len() - 1;
                assert_eq!(e.use_stand(i, Some(helmet.clone()), stand.as_dvec3()), Some(None));
                // 基岩背板不会被炸掉，展示框只会因为受到爆炸影响而脱落。
                e.set(frame - vec(N), id("bedrock"));
                assert!(e.hang(frame, N, false), "前提：展示框已挂上");
                let i = e.lv.frames.len() - 1;
                assert_eq!(e.use_frame(i, Some(diamond.clone())), (true, true));
            });
            g.mobs.spawn(Kind::Cow, DVec3::new(x as f64 + 0.5, 2.0, 8.5), false, false)
        });
        assert!(g.lv.forceloads.remove(&(1, 0)));
        cows
    }).unwrap();

    assert!(g.tick(&mut w, &mut NoHost).ran);
    let unloaded_before = g.in_level(cave(), &mut w, |g, w| {
        assert!(w.column_loaded(BLAST.x, BLAST.z), "前提：TNT 所在的列仍加载着");
        assert!(!w.column_loaded(UNLOADED_X, BLAST.z), "前提：撤票后相邻列已卸载");
        assert!(g.mobs.get(loaded_cow).is_some_and(|cow| cow.alive()), "前提：已加载列的牛还活着");
        let unloaded = g.mobs.get(unloaded_cow).expect("前提：卸载列的牛还在");
        assert!(unloaded.alive(), "前提：卸载列的牛还活着");
        let before = (unloaded.health, unloaded.pos, unloaded.vel);
        assert_eq!((g.lv.stands.len(), g.lv.frames.len()), (2, 2), "前提：两列的盔甲架和展示框都在");
        assert!(edit(w, &mut g.lv, |e| e.prime(BLAST, id("tnt"), 1)), "前提：TNT 已点着");
        before
    }).unwrap();

    assert!(g.tick(&mut w, &mut NoHost).ran);
    g.in_level(cave(), &mut w, |g, w| {
        assert!(w.column_loaded(LOADED_X, BLAST.z));
        assert!(!w.column_loaded(UNLOADED_X, BLAST.z));
        assert!(g.lv.tnt.is_empty(), "引信应在这一刻走完");
        // 一格外无遮挡的爆炸足以炸死牛；遮挡率错取成零只会扣一点血。
        assert!(g.mobs.get(loaded_cow).is_none_or(|cow| !cow.alive()), "已加载列的牛应被近处的 TNT 炸死");
        let cow = g.mobs.get(unloaded_cow).expect("卸载列的牛应该还在");
        assert_eq!((cow.health, cow.pos, cow.vel), unloaded_before, "卸载列的牛不该受伤或被击退");

        let [stand] = g.lv.stands.as_slice() else { panic!("只有卸载列的盔甲架应留下") };
        assert_eq!(stand.pos, DVec3::new(16.5, 2.0, 6.5));
        assert_eq!(stand.gear[HEAD].as_ref(), Some(&helmet), "卸载列的盔甲架应保留装备");
        let [frame] = g.lv.frames.as_slice() else { panic!("只有卸载列的展示框应留下") };
        assert_eq!(frame.pos, IVec3::new(UNLOADED_X, 2, 10));
        assert_eq!(frame.item.as_ref(), Some(&diamond), "卸载列的展示框应保留物品");
    }).unwrap();
}

// level-set / 没人的世界停下来 / S4：卸载列的冲压机不收掉落的铁锭
#[test]
fn unloaded_metal_press_does_not_take_ingots() {
    use sim::tech::machine::Mb;
    use sim::tech::multiblock::{find, layout};

    const ORIGIN: IVec3 = IVec3::new(40, 2, 8);
    const PORT: IVec3 = IVec3::new(0, 1, 0);
    let template = find("metal_press").expect("前提：有金属冲压机模板");
    let (mut g, mut w) = ticket_game(&[]);
    g.in_level(cave(), &mut w, |g, _| assert!(g.lv.forceloads.insert((2, 0)))).unwrap();
    assert!(g.tick(&mut w, &mut NoHost).ran);
    let master = ORIGIN + template.master;
    let input = ORIGIN + PORT;
    let pos = input.as_dvec3() + DVec3::new(0.5, 0.25, 0.5);
    let ingot = Stack::named("iron_ingot", 1).expect("前提：有铁锭");
    let (item, input_state) = g.in_level(cave(), &mut w, |g, w| {
        let (blocks, trigger) = layout(template, ORIGIN, false, 0);
        assert!(blocks.iter().all(|(p, _)| w.column_loaded(p.x, p.z)), "前提：整台冲压机所在的列已加载");
        let blocks: Vec<_> = blocks.into_iter().map(|(p, state)| (p.to_array(), state)).collect();
        assert!(w.apply(&blocks), "前提：模板方块已摆入区块仓库");
        let use_at = Use { pos: trigger, face: sim::place::S, point: trigger.as_dvec3() + 0.5, inside: false, yaw: 0.0, pitch: 0.0, shift: false };
        let input_state = edit(w, &mut g.lv, |e| {
            assert!(e.ie_hammer(&use_at), "前提：按模板摆放的冲压机能成形");
            let state = e.get(input);
            assert_eq!(e.mb_master(input, state), Some((master, PORT)), "前提：铁锭要放在真实的送料口");
            e.mb_prepare(master, Mb::MetalPress);
            state
        });
        assert_eq!(w.block(input.x, input.y, input.z), input_state);
        assert!(g.lv.entities[&master].items[0].is_none(), "前提：冲压机没有模具");
        g.drops.spawn_item(pos, DVec3::ZERO, ingot.clone(), 10);
        assert!(g.lv.forceloads.remove(&(2, 0)));
        (g.drops.list.last().unwrap().id, input_state)
    }).unwrap();

    let assert_waiting = |g: &mut Game, w: &mut TicketWorld| {
        g.in_level(cave(), w, |g, w| {
            assert!(!w.column_loaded(input.x, input.z), "前提：撤票后送料口所在的列已卸载");
            assert_eq!(w.block(input.x, input.y, input.z), input_state, "前提：卸载后仍能读到已成形的送料口");
            let drop = g.drops.list.iter().find(|d| d.id == item).expect("卸载列的冲压机不该吃掉铁锭");
            assert!(drop.stack.same(&ingot));
            assert_eq!((drop.stack.count, drop.pos, drop.age), (ingot.count, pos, 0));
            assert!(g.lv.entities[&master].tech.as_ref().unwrap().procs.is_empty(), "卸载列的冲压机不该开始加工");
        }).unwrap();
    };

    // 最后一张票撤掉后的宽限期内，空模具的送料口仍不该吃掉铁锭。
    assert!(g.tick(&mut w, &mut NoHost).ran);
    assert_waiting(&mut g, &mut w);
    g.in_level(cave(), &mut w, |g, _| {
        let mold = Stack::named("mold_plate", 1).expect("前提：有压板模具");
        g.lv.entities.get_mut(&master).unwrap().items[0] = Some(mold);
    }).unwrap();
    // 装模具后仍要等加载，恢复加载才会收下同一枚铁锭。
    assert!(g.tick(&mut w, &mut NoHost).ran);
    assert_waiting(&mut g, &mut w);
    g.in_level(cave(), &mut w, |g, _| assert!(g.lv.forceloads.insert((2, 0)))).unwrap();
    assert!(g.tick(&mut w, &mut NoHost).ran);
    g.in_level(cave(), &mut w, |g, w| {
        assert!(w.column_loaded(input.x, input.z));
        assert!(!g.drops.list.iter().any(|d| d.id == item), "重新加载后冲压机应收下铁锭");
        assert_eq!(g.lv.entities[&master].tech.as_ref().unwrap().procs.len(), 1, "应该开始一份冲压工序");
    }).unwrap();
}
