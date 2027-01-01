//! 场景测试：游戏规则在世界里起作用（openspec 变更 commands-rules，specs/commands-world-rules/spec.md）。
//!
//! 管两条需求：「关于世界更新的规则起作用」「关于掉落和爆炸的规则起作用」。每条规则都测默认值时的表现和改了以后的表现；
//! 依赖输入形态的先断言这个形态（"前提：……"）。
//!
//! 没写在这里的场景：
//! - 「时间不走」（`advance_time`）：一天里的时刻由 `game` crate 的 `State::pass_time` 走，sim 的 `Level::tick` 不走它，
//!   这个文件够不着。
//!
//! 用 `modtest::Game`：y < 64 是石头，其余空气，玩家在 (0.5, 64, 0.5)，生存模式；气候是平原。积雪要冷的地方，
//! 用 [`Cold`] 把同一个世界的气候换成冷的，自己调 `Level::tick`。
//!
//! 原版对照：26.3 的 `ServerLevel`（advanceWeatherCycle、tickChunk、tickPrecipitation、explode、canSpreadFireAround）、
//! `TntBlock`、`VineBlock`、`FireBlock`、`WaterFluid`、`LavaFluid`、`Block.popResource`。

use glam::{DVec3, IVec3};
use modtest::commandhost::CommandGame;
use modtest::{Flat, Game, RulesDir, block, stack};
use sim::gamerules::Rule;
use sim::hooks::ExplosionInteraction;
use sim::level::{Falling, View};
use sim::place::Edits;
use sim::player::GameMode;
use world::blocks::{DIR_NAMES, flag, reg};
use world::climate::Climate;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

/// 一局平地：y < 64 是石头，上面是空气，规则都是默认值。
fn game() -> Game {
    let rules = RulesDir::new();
    Game::new(&[], rules.path()).expect("建一局")
}

fn at(x: i32, y: i32, z: i32) -> IVec3 {
    IVec3::new(x, y, z)
}

/// 改一条规则；值不合范围是测试写错了。
fn rule(g: &mut Game, r: Rule, v: i32) {
    assert!(g.lv.game_rules.set(r, v), "规则 {} 不收 {v}", r.def().id);
}

/// 规则是默认值（`None`）还是改成 `v`。
fn maybe(g: &mut Game, r: Rule, v: Option<i32>) {
    if let Some(v) = v {
        rule(g, r, v);
    }
}

/// 在世界上做一次改动，写回测试世界。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let (r, changed) = {
        let mut e = Edits::new(&g.world, &mut g.lv);
        let r = f(&mut e);
        e.flush();
        (r, e.finish())
    };
    for (p, id) in changed {
        g.world.set(IVec3::from(p), id);
    }
    r
}

/// 放一格，会通知邻居、给流体排计划刻（`world.set` 不会）。
fn put(g: &mut Game, p: IVec3, id: BlockId) {
    edit(g, |e| e.set(p, id));
}

fn name_at(g: &Game, p: IVec3) -> &'static str {
    reg().block(g.world.block(p)).name
}

/// 这一格某个属性的数值；没有这个属性是 None。
fn prop(g: &Game, p: IVec3, name: &str) -> Option<u32> {
    reg().get(g.world.block(p), name).map(|v| v.parse().unwrap_or_else(|_| panic!("{name} 不是数：{v}")))
}

/// 方块名和 `level`（流体：0 是源）。
fn cell(g: &Game, p: IVec3) -> (&'static str, Option<u32>) {
    (name_at(g, p), prop(g, p, "level"))
}

/// `lo..=hi` 这一块里名字是 `name` 的格子。
fn find(g: &Game, lo: IVec3, hi: IVec3, name: &str) -> Vec<IVec3> {
    let mut out = Vec::new();
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                if name_at(g, at(x, y, z)) == name {
                    out.push(at(x, y, z));
                }
            }
        }
    }
    out
}

/// 到现在为止掉在地上的东西：(名字, 个数)。
fn dropped(g: &Game) -> Vec<(&'static str, u8)> {
    g.drops().iter().map(|s| (s.name(), s.count)).collect()
}

/// 掉在地上的东西一共几个。
fn dropped_total(g: &Game) -> u32 {
    g.drops().iter().map(|s| s.count as u32).sum()
}

/// 玩家所在区块里、地面上面的区段：x 0..16、y 64..80、z 0..16。标成"有随机刻的方块"以后里面的方块才有随机刻。
const SECTION: IVec3 = IVec3::new(0, 4, 0);

/// 把 [`SECTION`] 标成有随机刻的方块（里面照旧是空气）。
fn mark_section(g: &mut Game) {
    g.fill_section(SECTION, AIR);
    assert_eq!(g.world.block(at(8, 70, 8)), AIR, "前提：标过的区段里还是空气");
}

// ---------------- 天气 ----------------

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：天气不变（规则经 `gamerule` 命令改）
#[test]
fn advance_weather_off_freezes_weather() {
    let mut c = CommandGame::new();
    assert_eq!(c.ok("gamerule advance_weather false"), 0, "gamerule advance_weather false 的返回值");
    assert!(!c.host.game.lv.game_rules.on(Rule::ADVANCE_WEATHER), "命令把规则改成了 false");
    // 晴天，还剩 10 刻就该下雨
    c.host.game.lv.weather.set(0, 10);
    let w = &c.host.game.lv.weather;
    assert!(!w.raining && !w.is_raining() && w.rain_time == 10 && w.thunder_time == 10, "前提：晴天，雨和雷都还剩 10 刻：{w:?}");
    let time = c.host.game.lv.time;
    c.tick(100);
    let lv = &c.host.game.lv;
    assert_eq!(lv.time, time + 100, "游戏刻照走");
    assert!(!lv.weather.raining && !lv.weather.is_raining(), "advance_weather 关着，100 刻以后还是晴天：{:?}", lv.weather);
    assert_eq!(lv.weather.rain_time, 10, "下雨的倒计时没走");
    assert!(!lv.weather.thundering, "也没有打雷");
    assert_eq!(lv.weather.thunder_time, 10, "打雷的倒计时没走");
    assert_eq!(lv.weather.rain, 0.0, "雨的强度还是 0");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：天气不变（对照：默认值时到点就下雨）
#[test]
fn advance_weather_default_changes_weather() {
    let mut g = game();
    assert!(g.lv.game_rules.on(Rule::ADVANCE_WEATHER), "前提：advance_weather 默认是 true");
    g.lv.weather.set(0, 10);
    g.tick(100);
    let w = &g.lv.weather;
    assert!(w.raining, "默认值下 10 刻以后开始下雨：{w:?}");
    assert!(w.is_raining(), "再过 90 刻雨已经下起来了（强度 {}）", w.rain);
    assert_ne!(w.rain_time, 10, "倒计时走过了");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：天气不变（正在下雨时也不自己停）
#[test]
fn advance_weather_off_keeps_rain() {
    let run = |advance: bool| {
        let mut g = game();
        rule(&mut g, Rule::ADVANCE_WEATHER, advance as i32);
        // 雨天，还剩 10 刻就该停
        g.lv.weather.set(1, 10);
        g.lv.weather.rain = 1.0;
        assert!(g.lv.weather.raining && g.lv.weather.is_raining(), "前提：正在下雨");
        g.tick(100);
        g.lv.weather.clone()
    };
    let off = run(false);
    assert!(off.raining && off.is_raining(), "advance_weather 关着，雨不自己停：{off:?}");
    assert_eq!(off.rain_time, 10, "下雨的倒计时没走");
    let on = run(true);
    assert!(!on.raining, "对照：默认值下 10 刻以后雨停了：{on:?}");
}

// ---------------- 随机刻 ----------------

const WHEAT: IVec3 = IVec3::new(8, 64, 8);

/// 在 [`SECTION`] 里种一棵刚种下的小麦（下面一圈 3×3 湿的耕地），`speed` 是 `random_tick_speed`（None = 默认），
/// 过 `ticks` 刻，返回小麦的 age。
fn wheat_after(speed: Option<i32>, ticks: u32) -> u32 {
    let mut g = game();
    maybe(&mut g, Rule::RANDOM_TICK_SPEED, speed);
    mark_section(&mut g);
    let farmland = reg().with(block("farmland"), "moisture", "7");
    for x in 7..=9 {
        for z in 7..=9 {
            g.world.set(at(x, 63, z), farmland);
        }
    }
    g.world.set(WHEAT, block("wheat"));
    assert_eq!((name_at(&g, WHEAT), prop(&g, WHEAT, "age")), ("wheat", Some(0)), "前提：一棵刚种下的小麦");
    assert_eq!((name_at(&g, WHEAT - IVec3::Y), prop(&g, WHEAT - IVec3::Y, "moisture")), ("farmland", Some(7)), "前提：下面是湿的耕地");
    assert!(reg().state(g.world.block(WHEAT)).flag(flag::RANDOM_TICK), "前提：小麦是随机刻的方块");
    assert_eq!(g.world.growing(0, 0) >> SECTION.y & 1, 1, "前提：小麦所在的区段有随机刻");
    g.tick(ticks);
    assert_eq!(name_at(&g, WHEAT), "wheat", "小麦还在");
    prop(&g, WHEAT, "age").expect("小麦有 age")
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：随机刻的速度
#[test]
fn random_tick_speed_zero_stops_growth() {
    assert_eq!(game().lv.game_rules.get(Rule::RANDOM_TICK_SPEED), 3, "前提：random_tick_speed 默认是 3");
    assert_eq!(wheat_after(Some(0), 20000), 0, "random_tick_speed 是 0，小麦 20000 刻没有长");
    assert!(wheat_after(None, 20000) > 0, "对照：默认值下同样的 20000 刻里小麦长了");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：随机刻的速度（调大以后长得快）
#[test]
fn random_tick_speed_higher_grows_faster() {
    let slow = wheat_after(None, 2000);
    let fast = wheat_after(Some(300), 2000);
    assert_eq!(fast, 7, "random_tick_speed 是 300，2000 刻里小麦长熟了");
    assert!(slow < fast, "对照：默认值下同样的 2000 刻里长得慢（age {slow}）");
}

// ---------------- 水源、岩浆源 ----------------

/// 石头里挖一条 3 格的沟（y = 63，下面和四周都是石头），两头各放一个 `fluid` 的源，中间空着；规则 `r` 是 `v`（None = 默认），
/// 过 `ticks` 刻。返回中间那一格和两头。
fn trench(fluid: &str, r: Rule, v: Option<i32>, ticks: u32) -> [(&'static str, Option<u32>); 3] {
    let mut g = game();
    maybe(&mut g, r, v);
    let (left, mid, right) = (at(4, 63, 10), at(5, 63, 10), at(6, 63, 10));
    g.world.set(mid, AIR);
    put(&mut g, left, block(fluid));
    put(&mut g, right, block(fluid));
    assert_eq!(cell(&g, left), (fluid, Some(0)), "前提：左边是 {fluid} 源");
    assert_eq!(cell(&g, right), (fluid, Some(0)), "前提：右边是 {fluid} 源");
    assert_eq!(g.world.block(mid), AIR, "前提：中间是空位");
    assert_eq!(g.world.block(mid - IVec3::Y), STONE, "前提：空位下面是实心方块");
    for p in [left, mid, right] {
        assert_eq!(g.world.block(p + IVec3::Y), AIR, "前提：沟的上面是空气");
        for d in [IVec3::Z, -IVec3::Z] {
            assert_eq!(g.world.block(p + d), STONE, "前提：沟的两侧是石头");
        }
    }
    g.tick(ticks);
    [cell(&g, mid), cell(&g, left), cell(&g, right)]
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：水源不再生成
#[test]
fn water_source_conversion() {
    assert!(game().lv.game_rules.on(Rule::WATER_SOURCE_CONVERSION), "前提：water_source_conversion 默认是 true");
    let [mid, left, right] = trench("water", Rule::WATER_SOURCE_CONVERSION, Some(0), 100);
    // 源旁边的流动水：量 7，`level` 是 1
    assert_eq!(mid, ("water", Some(1)), "water_source_conversion 关着，空位里是流动的水，不是水源");
    assert_eq!((left, right), (("water", Some(0)), ("water", Some(0))), "两头还是水源");
    let [mid, left, right] = trench("water", Rule::WATER_SOURCE_CONVERSION, None, 100);
    assert_eq!(mid, ("water", Some(0)), "对照：默认值下空位里生成了水源");
    assert_eq!((left, right), (("water", Some(0)), ("water", Some(0))), "两头还是水源");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：岩浆源能生成
#[test]
fn lava_source_conversion() {
    assert!(!game().lv.game_rules.on(Rule::LAVA_SOURCE_CONVERSION), "前提：lava_source_conversion 默认是 false");
    let [mid, left, right] = trench("lava", Rule::LAVA_SOURCE_CONVERSION, Some(1), 200);
    assert_eq!(mid, ("lava", Some(0)), "lava_source_conversion 开着，空位里生成了岩浆源");
    assert_eq!((left, right), (("lava", Some(0)), ("lava", Some(0))), "两头还是岩浆源");
    let [mid, left, right] = trench("lava", Rule::LAVA_SOURCE_CONVERSION, None, 200);
    // 主世界的岩浆每格少 2：量 6，`level` 是 2
    assert_eq!(mid, ("lava", Some(2)), "对照：默认值下空位里是流动的岩浆，不是岩浆源");
    assert_eq!((left, right), (("lava", Some(0)), ("lava", Some(0))), "两头还是岩浆源");
}

// ---------------- 火 ----------------

/// 一堆木板（5×5×5）的正中间。离玩家 (0.5, 64, 0.5) 约 22.9 格。
const FIRE: IVec3 = IVec3::new(22, 66, 6);
const PILE: (IVec3, IVec3) = (IVec3::new(20, 64, 4), IVec3::new(24, 68, 8));
/// 找火和木板的范围：木板堆往外 6 格。
const AROUND: (IVec3, IVec3) = (IVec3::new(14, 58, -2), IVec3::new(30, 74, 14));

/// 一堆木板中间有一格火，`radius` 是 `fire_spread_radius_around_player`（None = 默认），玩家是 `mode`，过 2000 刻。
/// 返回 (还剩几块木板, 火在哪几格, 中间那格的状态变没变)。
fn burn(radius: Option<i32>, mode: GameMode) -> (usize, Vec<IVec3>, bool) {
    let mut g = game();
    maybe(&mut g, Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER, radius);
    g.player.mode = mode;
    let planks = block("oak_planks");
    for y in PILE.0.y..=PILE.1.y {
        for z in PILE.0.z..=PILE.1.z {
            for x in PILE.0.x..=PILE.1.x {
                g.world.set(at(x, y, z), planks);
            }
        }
    }
    put(&mut g, FIRE, block("fire"));
    // 火自己的计划刻（放下时排没排都再排一次，同一格只排一个）
    g.lv.schedule(FIRE, 1, 0, false);
    let lit = g.world.block(FIRE);
    assert_eq!(name_at(&g, FIRE), "fire", "前提：木板堆中间是火");
    assert_eq!(find(&g, AROUND.0, AROUND.1, "oak_planks").len(), 124, "前提：火周围是 124 块木板");
    assert_eq!(find(&g, AROUND.0, AROUND.1, "fire"), vec![FIRE], "前提：只有一格火");
    let far = g.player.pos.distance(FIRE.as_dvec3());
    assert!(far > 16.0 && far < 32.0, "前提：玩家离火 {far} 格，在 16 和 32 之间");
    g.tick(2000);
    (find(&g, AROUND.0, AROUND.1, "oak_planks").len(), find(&g, AROUND.0, AROUND.1, "fire"), g.world.block(FIRE) != lit)
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：火不蔓延
#[test]
fn fire_spread_radius_zero_stops_fire() {
    let (planks, fires, changed) = burn(Some(0), GameMode::Survival);
    assert_eq!(planks, 124, "fire_spread_radius_around_player 是 0，2000 刻里没有木板被烧掉");
    assert_eq!(fires, vec![FIRE], "也没有多出火，原来那格火还在");
    assert!(!changed, "原来那格火的状态没变");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：火不蔓延（对照：默认值、玩家在 128 格以内）
#[test]
fn fire_spread_radius_default_burns_near_player() {
    assert_eq!(game().lv.game_rules.get(Rule::FIRE_SPREAD_RADIUS_AROUND_PLAYER), 128, "前提：fire_spread_radius_around_player 默认是 128");
    let (planks, ..) = burn(None, GameMode::Survival);
    assert!(planks < 124, "默认值、玩家在 128 格以内，2000 刻里有木板被烧掉（还剩 {planks} 块）");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：火不蔓延（其余的值：只在离玩家这么多格以内蔓延）
#[test]
fn fire_spread_radius_counts_distance_to_player() {
    // 玩家离火约 22.9 格
    let (planks, fires, changed) = burn(Some(16), GameMode::Survival);
    assert_eq!((planks, fires, changed), (124, vec![FIRE], false), "半径 16、玩家在 22.9 格外：火不蔓延也不变");
    let (planks, ..) = burn(Some(32), GameMode::Survival);
    assert!(planks < 124, "半径 32、玩家在 22.9 格外：火照常蔓延（还剩 {planks} 块）");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：火不蔓延（−1 不限：不看玩家；旁观的玩家不算）
#[test]
fn fire_spread_radius_minus_one_ignores_players() {
    let (planks, fires, changed) = burn(None, GameMode::Spectator);
    assert_eq!((planks, fires, changed), (124, vec![FIRE], false), "默认 128、附近只有旁观的玩家：火不蔓延也不变");
    let (planks, ..) = burn(Some(-1), GameMode::Spectator);
    assert!(planks < 124, "半径 −1、附近只有旁观的玩家：火照常蔓延（还剩 {planks} 块）");
}

// ---------------- 藤蔓 ----------------

/// 八处藤蔓，每处一格、贴着南面的一小片石头墙（5×5），互相离得够远（水平 8 格、上下 7 格），谁也不在谁的"附近太挤"范围里。
fn vine_spots() -> Vec<IVec3> {
    let mut out = Vec::new();
    for y in [67, 74] {
        for z in [3, 11] {
            for x in [3, 11] {
                out.push(at(x, y, z));
            }
        }
    }
    out
}

/// 每处种一格藤蔓，`spread` 是 `spread_vines`（None = 默认），过 20000 刻。返回每处周围（左右上下各 3 格）有几格藤蔓。
fn vines_after(spread: Option<i32>) -> Vec<usize> {
    let mut g = game();
    maybe(&mut g, Rule::SPREAD_VINES, spread);
    mark_section(&mut g);
    let south = sim::place::dir_of(IVec3::Z);
    let vine = reg().with(block("vine"), DIR_NAMES[south], "true");
    for v in vine_spots() {
        for dy in -2..=2 {
            for dx in -2..=2 {
                g.world.set(v + at(dx, dy, 1), STONE);
            }
        }
        g.world.set(v, vine);
    }
    let near = |g: &Game, v: IVec3| find(g, v - at(3, 3, 3), v + at(3, 3, 3), "vine");
    for v in vine_spots() {
        assert_eq!(near(&g, v), vec![v], "前提：{v} 这一处只有一格藤蔓");
        assert_eq!(g.world.block(v + IVec3::Z), STONE, "前提：藤蔓贴着石头墙");
        assert_eq!(reg().get(g.world.block(v), DIR_NAMES[south]), Some("true"), "前提：藤蔓朝墙的那一面是长着的");
        assert!(reg().state(g.world.block(v)).flag(flag::RANDOM_TICK), "前提：藤蔓是随机刻的方块");
        // 能长的位置：左右两格是空气、背后有墙，下面一格是空气
        for d in [IVec3::X, -IVec3::X, -IVec3::Y] {
            assert_eq!(g.world.block(v + d), AIR, "前提：藤蔓旁边 {d} 是空的");
        }
        for d in [IVec3::X, -IVec3::X] {
            assert_eq!(g.world.block(v + d + IVec3::Z), STONE, "前提：旁边那格背后也有墙");
        }
    }
    assert_eq!(g.world.growing(0, 0) >> SECTION.y & 1, 1, "前提：藤蔓所在的区段有随机刻");
    g.tick(20000);
    vine_spots().into_iter().map(|v| near(&g, v).len()).collect()
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：藤蔓不蔓延
#[test]
fn spread_vines_off_stops_vines() {
    assert!(game().lv.game_rules.on(Rule::SPREAD_VINES), "前提：spread_vines 默认是 true");
    assert_eq!(vines_after(Some(0)), vec![1; 8], "spread_vines 关着，20000 刻以后每处藤蔓还是一格");
    let grown = vines_after(None);
    assert!(grown.iter().all(|&n| n >= 1), "对照：默认值下原来的藤蔓都还在：{grown:?}");
    assert!(grown.iter().any(|&n| n > 1), "对照：默认值下 20000 刻以后有的地方藤蔓多了：{grown:?}");
}

// ---------------- 积雪 ----------------

/// 同一个测试世界，气候换成冷的（会下雪）。地面的高度用 `View::roof` 的默认算法（挡东西的方块或水面上面一格）。
struct Cold<'a>(&'a Flat);

const FROZEN: Climate = Climate { temp: 0.0, rain: true, lapse: 0.0, from: 80 };

impl View for Cold<'_> {
    fn block(&self, p: IVec3) -> BlockId {
        self.0.block(p)
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        self.0.light(p)
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.0.growing(cx, cz)
    }
    fn climate(&self, _x: i32, _z: i32) -> Climate {
        FROZEN
    }
}

/// 寒冷的地方下雪 `ticks` 刻，`max` 是 `max_snow_accumulation_height`、`speed` 是 `random_tick_speed`（None = 默认）。
/// 返回玩家周围 5×5 个区块里地面上（y = 64）每格雪的层数，和别的高度上有几格雪。
fn snowfall(max: Option<i32>, speed: Option<i32>, ticks: u32) -> (Vec<u32>, usize) {
    let mut g = game();
    maybe(&mut g, Rule::MAX_SNOW_ACCUMULATION_HEIGHT, max);
    maybe(&mut g, Rule::RANDOM_TICK_SPEED, speed);
    // 一直下雨（冷的地方就是下雪），强度直接拉满
    g.lv.weather.set(1, 100_000_000);
    g.lv.weather.rain = 1.0;
    assert!(g.lv.weather.is_raining(), "前提：正在下雨");
    assert!(FROZEN.rain && FROZEN.cold(64), "前提：这里冷到下雪");
    let (lo, hi) = (at(-32, 64, -32), at(47, 64, 47));
    assert_eq!(Cold(&g.world).roof(5, 5), 64, "前提：地面在 y = 64");
    assert!(find(&g, lo - IVec3::Y, hi + IVec3::Y * 2, "snow").is_empty(), "前提：地上没有雪");
    let center = g.player.pos.floor().as_ivec3();
    for _ in 0..ticks {
        let changed = g.lv.tick(&Cold(&g.world), center, 2);
        for (p, id) in changed {
            g.world.set(IVec3::from(p), id);
        }
    }
    assert!(g.lv.weather.is_raining(), "下到最后还在下");
    let layers = find(&g, lo, hi, "snow").into_iter().map(|p| prop(&g, p, "layers").expect("雪有 layers")).collect();
    let elsewhere = find(&g, lo - IVec3::Y, hi - IVec3::Y, "snow").len() + find(&g, lo + IVec3::Y, hi + IVec3::Y * 2, "snow").len();
    (layers, elsewhere)
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：不积雪
#[test]
fn max_snow_accumulation_height_zero_means_no_snow() {
    let (layers, elsewhere) = snowfall(Some(0), None, 6000);
    assert_eq!((layers.len(), elsewhere), (0, 0), "max_snow_accumulation_height 是 0，下雪 6000 刻地上没有雪");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：不积雪（规则是 3：有的地方积到 2 层以上，没有超过 3 层的）
#[test]
fn max_snow_accumulation_height_three_caps_layers() {
    let (layers, elsewhere) = snowfall(Some(3), None, 6000);
    assert!(!layers.is_empty(), "规则是 3，下雪 6000 刻地上有雪");
    assert!(layers.iter().any(|&n| n >= 2), "有的地方雪积到 2 层以上");
    assert!(layers.contains(&3), "有的地方雪积到了 3 层（6000 刻里落到同一格 3 次以上的不少）");
    assert_eq!(layers.iter().copied().max(), Some(3), "没有超过 3 层的");
    assert_eq!(elsewhere, 0, "雪都在地面那一层，没有叠到上面一格去");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：不积雪（对照：默认值 1 只积一层）
#[test]
fn max_snow_accumulation_height_default_is_one_layer() {
    assert_eq!(game().lv.game_rules.get(Rule::MAX_SNOW_ACCUMULATION_HEIGHT), 1, "前提：max_snow_accumulation_height 默认是 1");
    let (layers, elsewhere) = snowfall(None, None, 6000);
    assert!(layers.len() > 1000, "默认值下 6000 刻以后大半的地面有雪（{} 格）", layers.len());
    assert!(layers.iter().all(|&n| n == 1), "默认值下雪都只有一层");
    assert_eq!(elsewhere, 0, "雪都在地面那一层");
}

/// 能力 commands-world-rules / 需求：关于世界更新的规则起作用 / 场景：随机刻的速度（积雪的次数也跟着 `random_tick_speed`，
/// 照 `ServerLevel.tickChunk`：每刻试 `random_tick_speed` 次、每次 1/48）
#[test]
fn random_tick_speed_drives_snowfall() {
    let (none, _) = snowfall(None, Some(0), 3000);
    assert_eq!(none.len(), 0, "random_tick_speed 是 0，下雪 3000 刻地上没有雪");
    let (normal, _) = snowfall(None, None, 3000);
    let (fast, _) = snowfall(None, Some(30), 3000);
    assert!(!normal.is_empty(), "对照：默认值下 3000 刻以后地上有雪");
    assert!(fast.len() > normal.len(), "random_tick_speed 是 30 时同样的时间里有雪的格子更多（{} 比 {}）", fast.len(), normal.len());
}

// ---------------- 挖方块 ----------------

/// 生存模式的玩家拿铁镐挖掉 (3, 63, 0) 的石头，`drops` 是 `block_drops`（None = 默认）。返回 (那一格现在是什么, 掉落物)。
fn dig_stone(drops: Option<i32>) -> (&'static str, Vec<(&'static str, u8)>) {
    let mut g = game();
    maybe(&mut g, Rule::BLOCK_DROPS, drops);
    let p = at(3, 63, 0);
    g.held = Some(stack("iron_pickaxe", 1));
    assert_eq!(g.player.mode, GameMode::Survival, "前提：玩家是生存模式");
    assert_eq!(g.world.block(p), STONE, "前提：要挖的是石头");
    assert!(dropped(&g).is_empty(), "前提：地上没有掉落物");
    assert!(g.dig(p), "挖掉了");
    (name_at(&g, p), dropped(&g))
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：挖方块不掉东西
#[test]
fn block_drops_off_digging_drops_nothing() {
    assert!(game().lv.game_rules.on(Rule::BLOCK_DROPS), "前提：block_drops 默认是 true");
    assert_eq!(dig_stone(Some(0)), ("air", vec![]), "block_drops 关着：石头没了，地上没有掉落物");
    assert_eq!(dig_stone(None), ("air", vec![("cobblestone", 1)]), "对照：默认值下石头没了，掉一个圆石");
}

// ---------------- 展示框、盔甲架、下落的方块 ----------------

/// 墙上挂一个展示框、放进一颗钻石，然后打两下（第一下打出里面的东西，第二下打掉框）。`drops` 是 `entity_drops`（None = 默认）。
/// 返回 (还剩几个展示框, 掉落物)。
fn knock_frame(drops: Option<i32>) -> (usize, Vec<(&'static str, u8)>) {
    let mut g = game();
    maybe(&mut g, Rule::ENTITY_DROPS, drops);
    // 框在 (4, 65, 3)，背后的墙在 (4, 65, 4)
    let (p, wall) = (at(4, 65, 3), at(4, 65, 4));
    g.world.set(wall, STONE);
    let dir = sim::place::dir_of(p - wall);
    assert!(edit(&mut g, |e| e.hang(p, dir, false)), "前提：展示框挂上了");
    assert_eq!(edit(&mut g, |e| e.use_frame(0, Some(stack("diamond", 1)))), (true, true), "前提：钻石放进去了");
    assert_eq!(g.lv.frames.len(), 1, "前提：有一个展示框");
    assert_eq!(g.lv.frames[0].item.clone().map(|s| s.name()), Some("diamond"), "前提：展示框里放着钻石");
    assert!(dropped(&g).is_empty(), "前提：地上没有掉落物");
    edit(&mut g, |e| e.hit_frame(0, false));
    assert_eq!(g.lv.frames.len(), 1, "打第一下框还在");
    assert_eq!(g.lv.frames[0].item, None, "打第一下里面的东西没了");
    edit(&mut g, |e| e.hit_frame(0, false));
    (g.lv.frames.len(), dropped(&g))
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：实体不掉东西
#[test]
fn entity_drops_off_item_frame_drops_nothing() {
    assert!(game().lv.game_rules.on(Rule::ENTITY_DROPS), "前提：entity_drops 默认是 true");
    assert_eq!(knock_frame(Some(0)), (0, vec![]), "entity_drops 关着：展示框没了，地上没有掉落物（里面的钻石和框都不掉）");
    assert_eq!(knock_frame(None), (0, vec![("diamond", 1), ("item_frame", 1)]), "对照：默认值下先掉钻石、再掉框");
}

/// 展示框背后的墙没了，框自己掉下来（每 10 刻看一眼）。返回 (还剩几个展示框, 掉落物)。
fn unsupported_frame(drops: Option<i32>) -> (usize, Vec<(&'static str, u8)>) {
    let mut g = game();
    maybe(&mut g, Rule::ENTITY_DROPS, drops);
    let (p, wall) = (at(4, 65, 3), at(4, 65, 4));
    g.world.set(wall, STONE);
    let dir = sim::place::dir_of(p - wall);
    assert!(edit(&mut g, |e| e.hang(p, dir, false)), "前提：展示框挂上了");
    assert_eq!(edit(&mut g, |e| e.use_frame(0, Some(stack("diamond", 1)))), (true, true), "前提：钻石放进去了");
    g.world.set(wall, AIR);
    g.tick(20);
    (g.lv.frames.len(), dropped(&g))
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：实体不掉东西（墙没了自己掉下来的展示框）
#[test]
fn entity_drops_off_unsupported_frame_drops_nothing() {
    assert_eq!(unsupported_frame(Some(0)), (0, vec![]), "entity_drops 关着：墙没了，展示框没了，什么也不掉");
    let (left, drops) = unsupported_frame(None);
    assert_eq!(left, 0, "对照：默认值下墙没了展示框也没了");
    let mut names: Vec<_> = drops.clone();
    names.sort();
    assert_eq!(names, vec![("diamond", 1), ("item_frame", 1)], "对照：默认值下框和钻石都掉：{drops:?}");
}

/// 放一个盔甲架，连打两下打掉。返回 (还剩几个盔甲架, 掉落物)。
fn knock_stand(r: Option<(Rule, i32)>) -> (usize, Vec<(&'static str, u8)>) {
    let mut g = game();
    if let Some((r, v)) = r {
        rule(&mut g, r, v);
    }
    assert!(edit(&mut g, |e| e.put_stand(at(4, 64, 4), 0.0)), "前提：盔甲架放下了");
    assert_eq!(g.lv.stands.len(), 1, "前提：有一个盔甲架");
    assert!(dropped(&g).is_empty(), "前提：地上没有掉落物");
    edit(&mut g, |e| e.hit_stand(0, false));
    assert_eq!(g.lv.stands.len(), 1, "打第一下盔甲架还在");
    edit(&mut g, |e| e.hit_stand(0, false));
    (g.lv.stands.len(), dropped(&g))
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用（盔甲架不归 `entity_drops` 管：26.3 `ArmorStand.brokenByPlayer`
/// 用 `Block.popResource`，只看 `block_drops`）
#[test]
fn entity_drops_does_not_cover_armor_stand() {
    assert_eq!(knock_stand(None), (0, vec![("armor_stand", 1)]), "对照：默认值下盔甲架被打掉，掉一个盔甲架");
    assert_eq!(knock_stand(Some((Rule::ENTITY_DROPS, 0))), (0, vec![("armor_stand", 1)]), "entity_drops 关着：盔甲架照样掉");
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：挖方块不掉东西（盔甲架的掉落走 `Block.popResource`，
/// `block_drops` 关着时也不掉）
#[test]
fn block_drops_off_armor_stand_drops_nothing() {
    assert_eq!(knock_stand(Some((Rule::BLOCK_DROPS, 0))), (0, vec![]), "block_drops 关着：盔甲架没了，地上没有掉落物");
}

/// 一格下落的沙子掉在下半砖上（落不下，原版变成掉落物）。返回 (还在下落的有几个, 掉落物, 附近有没有沙子方块)。
fn sand_on_slab(drops: Option<i32>) -> (usize, Vec<(&'static str, u8)>, bool) {
    let mut g = game();
    maybe(&mut g, Rule::ENTITY_DROPS, drops);
    let slab = at(8, 64, 8);
    g.world.set(slab, block("stone_slab"));
    assert_eq!(reg().get(g.world.block(slab), "type"), Some("bottom"), "前提：(8,64,8) 是下半砖");
    let pos = DVec3::new(8.5, 67.0, 8.5);
    g.lv.falling.push(Falling { pos, old: pos, vel: DVec3::ZERO, id: block("sand"), time: 0, fall: 0.0, key: 0 });
    assert_eq!(g.lv.falling.len(), 1, "前提：有一格下落的沙子");
    assert!(dropped(&g).is_empty(), "前提：地上没有掉落物");
    g.tick(60);
    (g.lv.falling.len(), dropped(&g), !find(&g, at(6, 62, 6), at(10, 68, 10), "sand").is_empty())
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：实体不掉东西（落不下的下落方块，
/// 照 `FallingBlockEntity.tick`）
#[test]
fn entity_drops_off_falling_block_drops_nothing() {
    assert_eq!(sand_on_slab(None), (0, vec![("sand", 1)], false), "对照：默认值下落不下的沙子变成一个掉落物");
    assert_eq!(sand_on_slab(Some(0)), (0, vec![], false), "entity_drops 关着：落不下的沙子没了，不掉东西");
}

// ---------------- TNT ----------------

/// 用打火石点 (3, 64, 0) 的 TNT，给 (6, 64, 0) 的 TNT 旁边放一块红石块。`explodes` 是 `tnt_explodes`（None = 默认）。
/// 返回 (两格现在是什么, 点着的 TNT 有几个)。
fn light_tnt(explodes: Option<i32>) -> ([&'static str; 2], usize) {
    let mut g = game();
    maybe(&mut g, Rule::TNT_EXPLODES, explodes);
    let (a, b) = (at(3, 64, 0), at(6, 64, 0));
    g.world.set(a, block("tnt"));
    g.world.set(b, block("tnt"));
    assert_eq!([name_at(&g, a), name_at(&g, b)], ["tnt", "tnt"], "前提：两格都是 TNT");
    assert!(g.lv.tnt.is_empty(), "前提：没有点着的 TNT");
    // 打火石点第一块的顶面
    g.held = Some(stack("flint_and_steel", 1));
    g.right_click(a, sim::place::UP, a.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
    // 第二块旁边放红石块
    put(&mut g, b + IVec3::X, block("redstone_block"));
    assert_eq!(name_at(&g, b + IVec3::X), "redstone_block", "前提：第二块 TNT 旁边是红石块");
    g.tick(5);
    ([name_at(&g, a), name_at(&g, b)], g.lv.tnt.len())
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：TNT 点不着
#[test]
fn tnt_explodes_off_tnt_stays() {
    assert!(game().lv.game_rules.on(Rule::TNT_EXPLODES), "前提：tnt_explodes 默认是 true");
    assert_eq!(light_tnt(Some(0)), (["tnt", "tnt"], 0), "tnt_explodes 关着：两块 TNT 都还是方块，没有点着的 TNT");
    assert_eq!(light_tnt(None), (["air", "air"], 2), "对照：默认值下两块都点着了，方块没了");
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：TNT 点不着（一格一格分开看：打火石、红石各自点不着）
#[test]
fn tnt_explodes_off_each_way() {
    for flint in [true, false] {
        for explodes in [true, false] {
            let mut g = game();
            rule(&mut g, Rule::TNT_EXPLODES, explodes as i32);
            let p = at(5, 64, 5);
            g.world.set(p, block("tnt"));
            assert_eq!(name_at(&g, p), "tnt", "前提：这一格是 TNT");
            if flint {
                g.held = Some(stack("flint_and_steel", 1));
                g.right_click(p, sim::place::UP, p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
            } else {
                put(&mut g, p - IVec3::Z, block("redstone_block"));
            }
            let how = if flint { "打火石" } else { "红石信号" };
            if explodes {
                assert_eq!((name_at(&g, p), g.lv.tnt.len()), ("air", 1), "对照：tnt_explodes 开着，{how}点着了 TNT");
            } else {
                assert_eq!((name_at(&g, p), g.lv.tnt.len()), ("tnt", 0), "tnt_explodes 关着，{how}点不着 TNT，方块留着");
            }
        }
    }
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：TNT 点不着（已经点着的，规则关了以后到点不炸，
/// 照 `PrimedTnt.explode`）
#[test]
fn tnt_explodes_off_primed_tnt_fizzles() {
    let run = |off: bool| {
        let mut g = game();
        let p = at(8, 64, 8);
        let tnt = block("tnt");
        assert!(edit(&mut g, |e| e.prime(p, tnt, 20)), "前提：规则开着时点着了");
        assert_eq!(g.lv.tnt.len(), 1, "前提：有一个点着的 TNT");
        if off {
            rule(&mut g, Rule::TNT_EXPLODES, 0);
        }
        g.tick(40);
        assert!(g.lv.tnt.is_empty(), "引信走完，点着的 TNT 没了");
        find(&g, at(3, 59, 3), at(13, 63, 13), "air").len()
    };
    assert_eq!(run(true), 0, "点着以后规则关了：到点不炸，地面一格没少");
    assert!(run(false) > 0, "对照：规则开着时到点炸掉了地面的石头");
}

// ---------------- 爆炸的掉落 ----------------

/// 爆炸的中心格，在石头中间（上面离地面 7 格，威力 4 的爆炸炸不到地面）。
const BLAST: IVec3 = IVec3::new(8, 56, 8);

/// 中心周围 6 格里不是石头的有几格。
fn holes(g: &Game) -> usize {
    let (lo, hi) = (BLAST - IVec3::splat(6), BLAST + IVec3::splat(6));
    assert!(hi.y < 64, "数的范围都在地面以下");
    (hi - lo + 1).element_product() as usize - find(g, lo, hi, "stone").len()
}

/// 一块 TNT 在一片石头中间炸开，规则 `rules` 先改好。返回 (炸掉几格石头, 掉在地上的圆石一共几个)。
fn tnt_in_stone(rules: &[(Rule, i32)]) -> (usize, u32) {
    let mut g = game();
    for &(r, v) in rules {
        rule(&mut g, r, v);
    }
    let tnt = block("tnt");
    g.world.set(BLAST, tnt);
    assert_eq!(holes(&g), 1, "前提：TNT 周围全是石头");
    // 点着：方块拿掉，变成点着的 TNT
    assert!(edit(&mut g, |e| {
        e.set(BLAST, AIR);
        e.prime(BLAST, tnt, 20)
    }), "前提：TNT 点着了");
    assert!(dropped(&g).is_empty(), "前提：地上没有掉落物");
    g.tick(40);
    assert!(g.lv.tnt.is_empty(), "前提：TNT 炸完了");
    let destroyed = holes(&g) - 1;
    assert!(destroyed >= 8, "前提：炸掉了一片石头（{destroyed} 格）");
    assert!(dropped(&g).iter().all(|d| d.0 == "cobblestone"), "石头炸出来的都是圆石：{:?}", dropped(&g));
    (destroyed, dropped_total(&g))
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：TNT 爆炸的掉落衰减
#[test]
fn tnt_explosion_drop_decay() {
    assert!(!game().lv.game_rules.on(Rule::TNT_EXPLOSION_DROP_DECAY), "前提：tnt_explosion_drop_decay 默认是 false");
    let (destroyed, drops) = tnt_in_stone(&[(Rule::TNT_EXPLOSION_DROP_DECAY, 1)]);
    assert!((drops as usize) < destroyed, "tnt_explosion_drop_decay 开着：掉在地上的（{drops}）比炸掉的（{destroyed}）少");
    let (destroyed, drops) = tnt_in_stone(&[]);
    assert_eq!(drops as usize, destroyed, "对照：默认值下掉在地上的和炸掉的一样多");
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：TNT 爆炸的掉落衰减（另外两条衰减规则不管 TNT 的爆炸）
#[test]
fn tnt_explosion_ignores_other_decay_rules() {
    // block、mob 两条默认是开着的，TNT 的爆炸照样全掉；关掉也一样
    let (destroyed, drops) = tnt_in_stone(&[(Rule::BLOCK_EXPLOSION_DROP_DECAY, 0), (Rule::MOB_EXPLOSION_DROP_DECAY, 0)]);
    assert_eq!(drops as usize, destroyed, "block、mob 的衰减关着，TNT 的爆炸掉的和炸掉的一样多");
}

/// 一次来源是 `kind` 的爆炸（威力 4）在石头中间炸开。返回 (炸掉几格石头, 掉在地上的一共几个)。
fn blast_in_stone(kind: ExplosionInteraction, rules: &[(Rule, i32)]) -> (usize, u32) {
    let mut g = game();
    for &(r, v) in rules {
        rule(&mut g, r, v);
    }
    // 中心那一格先挖空（像 TNT 原来占着的那一格），爆炸从空格里炸开
    g.world.set(BLAST, AIR);
    assert_eq!(holes(&g), 1, "前提：中心一格是空的，周围全是石头");
    assert!(dropped(&g).is_empty(), "前提：地上没有掉落物");
    edit(&mut g, |e| e.explode_with(BLAST.as_dvec3() + 0.5, 4.0, 4.0, kind, 0, true));
    let destroyed = holes(&g) - 1;
    assert!(dropped(&g).iter().all(|d| d.0 == "cobblestone"), "石头炸出来的都是圆石：{:?}", dropped(&g));
    (destroyed, dropped_total(&g))
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：TNT 爆炸的掉落衰减（来源是方块的爆炸看
/// `block_explosion_drop_decay`）
#[test]
fn block_explosion_drop_decay() {
    assert!(game().lv.game_rules.on(Rule::BLOCK_EXPLOSION_DROP_DECAY), "前提：block_explosion_drop_decay 默认是 true");
    let (destroyed, drops) = blast_in_stone(ExplosionInteraction::Block, &[]);
    assert!(destroyed >= 8, "前提：炸掉了一片石头（{destroyed} 格）");
    assert!((drops as usize) < destroyed, "默认值（开着）：掉在地上的（{drops}）比炸掉的（{destroyed}）少");
    let (destroyed, drops) = blast_in_stone(ExplosionInteraction::Block, &[(Rule::BLOCK_EXPLOSION_DROP_DECAY, 0)]);
    assert!(destroyed >= 8, "前提：炸掉了一片石头（{destroyed} 格）");
    assert_eq!(drops as usize, destroyed, "block_explosion_drop_decay 关着：掉在地上的和炸掉的一样多");
    // 别的两条不管它
    let (destroyed, drops) = blast_in_stone(ExplosionInteraction::Block, &[(Rule::MOB_EXPLOSION_DROP_DECAY, 0), (Rule::TNT_EXPLOSION_DROP_DECAY, 0)]);
    assert!((drops as usize) < destroyed, "mob、tnt 的衰减关着不影响方块的爆炸（{drops} 比 {destroyed}）");
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：TNT 爆炸的掉落衰减（来源是生物的爆炸看
/// `mob_explosion_drop_decay`）
#[test]
fn mob_explosion_drop_decay() {
    assert!(game().lv.game_rules.on(Rule::MOB_EXPLOSION_DROP_DECAY), "前提：mob_explosion_drop_decay 默认是 true");
    let (destroyed, drops) = blast_in_stone(ExplosionInteraction::Mob, &[]);
    assert!(destroyed >= 8, "前提：炸掉了一片石头（{destroyed} 格）");
    assert!((drops as usize) < destroyed, "默认值（开着）：掉在地上的（{drops}）比炸掉的（{destroyed}）少");
    let (destroyed, drops) = blast_in_stone(ExplosionInteraction::Mob, &[(Rule::MOB_EXPLOSION_DROP_DECAY, 0)]);
    assert!(destroyed >= 8, "前提：炸掉了一片石头（{destroyed} 格）");
    assert_eq!(drops as usize, destroyed, "mob_explosion_drop_decay 关着：掉在地上的和炸掉的一样多");
    let (destroyed, drops) = blast_in_stone(ExplosionInteraction::Mob, &[(Rule::BLOCK_EXPLOSION_DROP_DECAY, 0), (Rule::TNT_EXPLOSION_DROP_DECAY, 0)]);
    assert!((drops as usize) < destroyed, "block、tnt 的衰减关着不影响生物的爆炸（{drops} 比 {destroyed}）");
}

/// 能力 commands-world-rules / 需求：关于掉落和爆炸的规则起作用 / 场景：挖方块不掉东西（炸掉的方块也走 `Block.popResource`）
#[test]
fn block_drops_off_explosion_drops_nothing() {
    let (destroyed, drops) = tnt_in_stone(&[(Rule::BLOCK_DROPS, 0)]);
    assert!(destroyed >= 8, "前提：炸掉了一片石头（{destroyed} 格）");
    assert_eq!(drops, 0, "block_drops 关着：炸掉的石头不掉东西");
}
