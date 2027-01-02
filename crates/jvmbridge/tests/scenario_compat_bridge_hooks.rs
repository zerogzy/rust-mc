//! 场景测试：compat-bridge-hooks 里方块和物品的需求（openspec 变更 bridge-hooks，specs/compat-bridge-hooks/spec.md）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_hooks`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 约定：
//! - 测试方块和物品在 `testmod/rmc_test_hooks`，由桥装上；都用 [`shared`] 的世界，锁拿到测试结束；
//! - 测试模组说的话（[`said`]）的写法见它的 `HooksMod.java`；
//! - 出错的日志同一个方块、物品的同一个方法整个进程只写一次，所以 `throws`、`named_literal` 各只在一个测试里用；
//! - 期望值来自规格。

mod common;

use common::*;
use glam::{DVec3, IVec3};
use modtest::Game;
use sim::behavior::{Animate, of_state};
use sim::components::name_text;
use sim::item::{Slot, Stack};
use sim::item_behavior;
use sim::item_use::{self, Used};
use sim::level::View;
use sim::mob::{Kind, PLAYER};
use sim::place::{E, Edits, UP, W};
use sim::player::{GameMode, Keys, Player};
use sim::text::Text;
use sim::vitals::Effect;
use std::sync::Arc;
use world::blocks::reg;
use world::light::light_column;
use world::log::Capture;
use world::mesh::Neighborhood;
use world::{AIR, BlockId, Column, LevelHeight, STONE};

/// 测试模组的 modId。
const MOD: &str = "rmc_test_hooks";

/// 放测试方块的格子，下面是石头（测试世界 y < 64 是石头），离玩家几格远。
const P: IVec3 = IVec3::new(5, 64, 5);

/// 玩家出生时脚下的那一格。
const UNDER: IVec3 = IVec3::new(0, 63, 0);

// ---------------- 建局和操作 ----------------

/// 测试模组的 `name` 的全名。
fn own(name: &str) -> String {
    format!("{MOD}:{name}")
}

/// 方块 `name`（全名）的默认状态。
fn state(s: &Started, name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("注册表里没有方块 {name}，启动日志：{:#?}", s.log))
}

/// `n` 个 `name`（全名）。
fn stack(s: &Started, name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("注册表里没有物品 {name}，启动日志：{:#?}", s.log))
}

/// `p` 这一格是不是方块 `name`（不管状态）。
fn is_block(s: &Started, g: &Game, p: IVec3, name: &str) -> bool {
    reg().same_block(g.world.block(p), state(s, name))
}

/// `p` 这一格的属性 `prop`。
fn prop(g: &Game, p: IVec3, prop: &str) -> Option<&'static str> {
    reg().get(g.world.block(p), prop)
}

/// `p` 这一格完整的样子，报错用。
fn show(g: &Game, p: IVec3) -> String {
    reg().full_id(g.world.block(p))
}

/// 把 `name` 放到 `p`（点下面那格的顶面），确认真的放下了。
#[track_caller]
fn put(s: &Started, g: &mut Game, name: &str, p: IVec3) {
    let r = g.place(state(s, name), p - IVec3::Y);
    assert_eq!(r.map(|r| r.0), Some(p), "{name} 应放到 {p}");
    assert!(is_block(s, g, p, name), "{p} 应是 {name}，是 {}", show(g, p));
}

/// 右键 `p` 的 `face` 面正中（按整格算），手里的东西用 `g.held`。
#[track_caller]
fn click(g: &mut Game, p: IVec3, face: usize) {
    let point = p.as_dvec3() + DVec3::splat(0.5) + sim::place::vec(face).as_dvec3() * 0.5;
    let fired = g.right_click(p, face, point);
    assert!(!fired.cancelled, "没有模组取消右键");
}

/// 在这一局的世界里做一次操作，改动写回世界。`f` 拿到玩家和主手那一格。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits, &Player, &mut Slot) -> R) -> R {
    let Game { world, lv, player, held, .. } = g;
    let mut e = Edits::new(&*world, lv);
    let r = f(&mut e, player, held);
    e.flush();
    let changed = e.finish();
    drop(e);
    for (p, b) in changed {
        world.set(IVec3::from(p), b);
    }
    r
}

/// 玩家不按键走 `n` 刻，返回落地的记录（踩着哪格，落了多远）。
///
/// `Game::walk` 只走玩家，不管落地；这里照 `game::tick` 的做法，每刻拿走 `Player::landed`（玩家真的落了多远）交给 `Edits::fall_on`。
fn stand(g: &mut Game, n: u32) -> Vec<(IVec3, f64)> {
    let mut out = Vec::new();
    for _ in 0..n {
        g.walk(Keys::default(), 1);
        if let Some((at, d)) = g.player.landed.take() {
            edit(g, |e, _, _| e.fall_on(at, d));
            out.push((at, d));
        }
    }
    out
}

/// 主手对空使用。没带行为的物品是 None。
fn use_air(g: &mut Game) -> Option<Used> {
    edit(g, |e, who, held| e.mod_item_use(held, who, false, false))
}

/// 按住右键 `down` 刻再松开，返回从开始用到交给 `release` 过了几刻。
///
/// 照 `game::interact` 的 `Interact::eat` 里按住用的那一段：按着、没用满就每刻 `on_use_tick` 再减一；松手了或者用满了，
/// 这一刻交给 `release`，手上换成它返回的。
#[track_caller]
fn hold(g: &mut Game, total: u32, down: u32) -> u32 {
    let id = g.held.clone().expect("手里应有东西").id;
    let behaviour = item_behavior::of(id).expect("重写了方法，应带行为");
    let (mut left, mut now) = (total, 0);
    loop {
        let held = g.held.clone().filter(|s| s.id == id).expect("按住时手里的东西不该变");
        if now == down || left == 0 {
            g.held = item_use::release(&g.player, PLAYER, &mut g.lv, held, total - left);
            return now;
        }
        behaviour.on_use_tick(&held, &g.player, &mut g.lv, left);
        left -= 1;
        now += 1;
    }
}

// ---------------- 没重写的不进 JVM ----------------

/// compat-bridge-hooks / 没重写的不进 JVM / 什么都没重写（方块和物品；生物的另写）
#[test]
fn nothing_overridden_stays_out_of_jvm() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let before = jvmbridge::upcalls();

    // 放下
    g.held = Some(stack(s, &own("plain"), 2));
    click(&mut g, P - IVec3::Y, UP);
    assert!(is_block(s, &g, P, &own("plain")), "应放下 plain，是 {}", show(&g, P));
    // 点它、旁边放红石灯：问过能不能顶掉、有没有信号
    g.held = Some(stack(s, "minecraft:redstone_lamp", 1));
    click(&mut g, P, E);
    assert!(is_block(s, &g, P + IVec3::X, "minecraft:redstone_lamp"), "灯应放在旁边，是 {}", show(&g, P + IVec3::X));
    assert!(!of_state(g.world.block(P)).is_some_and(|b| b.animates()), "没重写 animateTick，客户端不该调它");
    // 摔上去，再踩着
    g.player.pos = P.as_dvec3() + DVec3::new(0.5, 4.0, 0.5);
    let landed = stand(&mut g, 40);
    assert!(landed.iter().any(|&(at, d)| at == P && d > 2.0), "前提：摔到了 plain 上：{landed:?}");
    assert!(g.player.on_ground, "前提：踩着 plain");
    // 拿着物品：对空使用、问名字
    g.held = Some(stack(s, &own("plain_item"), 1));
    let u = use_air(&mut g);
    assert!(u.is_none_or(|u| u.hold.is_none() && !u.eat), "没重写的物品用不起来：{u:?}");
    assert_eq!(name_text(&g.held.clone().unwrap()), None, "没重写 getName，用默认的名字");
    stand(&mut g, 5);
    // 拆掉
    assert!(g.dig(P), "应挖得掉 plain");
    assert_eq!(g.world.block(P), AIR);

    assert_eq!(jvmbridge::upcalls(), before, "什么都没重写，不该进 JVM");

    // 重写了的计数要变，上面的"不变"才算数
    g.held = Some(stack(s, &own("needs_floor"), 1));
    click(&mut g, P - IVec3::Y, UP);
    assert!(is_block(s, &g, P, &own("needs_floor")), "应放下 needs_floor，是 {}", show(&g, P));
    assert!(jvmbridge::upcalls() > before, "放重写了 canSurvive 的方块应进 JVM");
}

/// compat-bridge-hooks / 没重写的不进 JVM / 抛异常
#[test]
fn throwing_can_survive_counts_as_not_overridden() {
    let (s, _g) = shared(MOD);
    let log = Capture::start();
    let mut g = game(s);
    let name = own("throws");
    g.held = Some(stack(s, &name, 2));
    for p in [P, P + IVec3::new(2, 0, 0)] {
        click(&mut g, p - IVec3::Y, UP);
        assert!(is_block(s, &g, p, &name), "{p} 应放下 throws，是 {}", show(&g, p));
    }
    assert_eq!(g.held, None, "两个都放下了");
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &[&name, "canSurvive"]), 1, "应只有一条错误：{lines:#?}");
}

// ---------------- 能不能待在这里 ----------------

/// 一面墙：对着它的西面放，放到 [`HANGING`]，那下面是空气。
const WALL: IVec3 = IVec3::new(5, 66, 5);
const HANGING: IVec3 = IVec3::new(4, 66, 5);

/// 拿 3 个 `name` 对着墙的侧面放一次；`floor` = 要放的那格下面垫石头。
fn place_on_wall(s: &Started, name: &str, floor: bool) -> Game {
    let mut g = game(s);
    g.world.set(WALL, STONE);
    if floor {
        g.world.set(HANGING - IVec3::Y, STONE);
    }
    assert_eq!(g.world.block(HANGING), AIR, "前提：要放的那格是空的");
    assert_eq!(g.world.block(HANGING - IVec3::Y), if floor { STONE } else { AIR }, "前提：下面那格");
    g.held = Some(stack(s, name, 3));
    click(&mut g, WALL, W);
    g
}

/// compat-bridge-hooks / 能不能待在这里 / 悬空放不下
#[test]
fn hanging_block_cannot_be_placed() {
    let (s, _g) = shared(MOD);
    // 需求正文：引擎里有的类（栅栏）的子类也一样
    for name in [own("needs_floor"), own("needs_floor_fence")] {
        let g = place_on_wall(s, &name, false);
        assert_eq!(g.world.block(HANGING), AIR, "{name} 下面是空气，不该放下，是 {}", show(&g, HANGING));
        assert_eq!(g.held, Some(stack(s, &name, 3)), "{name} 没放下，数量不变");

        let g = place_on_wall(s, &name, true);
        assert!(is_block(s, &g, HANGING, &name), "{name} 下面是石头，应放下，是 {}", show(&g, HANGING));
        assert_eq!(g.held, Some(stack(s, &name, 2)), "{name} 放下了一个");
    }
}

/// compat-bridge-hooks / 能不能待在这里 / 支撑没了
#[test]
fn block_goes_when_its_support_goes() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    put(s, &mut g, &own("needs_floor"), P);
    let floor = P - IVec3::Y;
    assert_eq!(g.world.block(floor), STONE, "前提：下面是石头");
    assert!(g.dig(floor), "应挖得掉下面的石头");
    assert_eq!(g.world.block(floor), AIR);
    assert_eq!(g.world.block(P), AIR, "支撑没了，应一起没了，是 {}", show(&g, P));
}

/// compat-bridge-hooks / 能不能待在这里（原版类自己的放法：贴着墙的朝外，灯笼站着或挂着，原木顺着点的面）
#[test]
fn placement_follows_the_vanilla_class() {
    let (s, _g) = shared(MOD);
    // miskeyed_peg 的 setId 抄了 peg 的，放下的还是它自己
    for name in ["peg", "miskeyed_peg"] {
        let g = place_on_wall(s, &own(name), false);
        assert!(is_block(s, &g, HANGING, &own(name)), "墙是石头，应贴得上，是 {}", show(&g, HANGING));
        assert_eq!((prop(&g, HANGING, "face"), prop(&g, HANGING, "facing")), (Some("wall"), Some("west")));
    }

    let g = place_on_wall(s, &own("pillar"), false);
    assert_eq!(prop(&g, HANGING, "axis"), Some("x"), "点的是西面");

    let g = place_on_wall(s, &own("lamp"), false);
    assert_eq!(g.world.block(HANGING), AIR, "上下都是空气，灯笼放不下");
    let g = place_on_wall(s, &own("lamp"), true);
    assert_eq!(prop(&g, HANGING, "hanging"), Some("false"));
}

/// compat-bridge-hooks / 能不能待在这里（原版类怎么处理支撑没了：台阶不问 `canSurvive`，灯笼掉）
#[test]
fn support_loss_follows_the_vanilla_class() {
    let (s, _g) = shared(MOD);
    for (name, stays) in [("needs_floor_slab", true), ("lamp", false), ("peg", false)] {
        let mut g = game(s);
        put(s, &mut g, &own(name), P);
        assert!(g.dig(P - IVec3::Y), "应挖得掉下面的石头");
        assert_eq!(is_block(s, &g, P, &own(name)), stays, "{name}：是 {}", show(&g, P));
    }
}

/// compat-bridge-hooks / 能不能待在这里 / 带比较器输出的门
#[test]
fn comparator_door_survives_like_vanilla_door() {
    let (s, _g) = shared(MOD);
    for name in ["minecraft:oak_door".to_string(), own("comparator_door")] {
        let g = place_on_wall(s, &name, false);
        assert_eq!(g.world.block(HANGING), AIR, "{name} 下面是空气，不该放下，是 {}", show(&g, HANGING));
        assert_eq!(g.world.block(HANGING + IVec3::Y), AIR, "{name} 的上半也没有");
        assert_eq!(g.held, Some(stack(s, &name, 3)), "{name} 没放下，数量不变");

        // 下面是石头时放得下，上面的"放不下"才是因为没有支撑
        let g = place_on_wall(s, &name, true);
        for (p, half) in [(HANGING, "lower"), (HANGING + IVec3::Y, "upper")] {
            assert!(is_block(s, &g, p, &name), "{p} 应是 {name}，是 {}", show(&g, p));
            assert_eq!(prop(&g, p, "half"), Some(half));
        }
    }
}

// ---------------- 能不能被顶掉 ----------------

/// compat-bridge-hooks / 能不能被顶掉 / 叠层
#[test]
fn layers_stack_only_with_themselves() {
    let (s, _g) = shared(MOD);
    let (layers, above) = (own("layers"), P + IVec3::Y);
    let mut g = game(s);
    put(s, &mut g, &layers, P);
    assert_eq!(prop(&g, P, "count"), Some("1"), "前提：先是一层");

    g.held = Some(stack(s, &layers, 3));
    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "count"), Some("2"), "拿着它自己点，应叠在这一格里，是 {}", show(&g, P));
    assert_eq!(g.world.block(above), AIR, "不该放到旁边");
    assert_eq!(g.held, Some(stack(s, &layers, 2)));

    g.held = Some(stack(s, "minecraft:stone", 3));
    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "count"), Some("2"), "拿着石头点，这一格不变，是 {}", show(&g, P));
    assert_eq!(g.world.block(above), STONE, "石头应放在旁边一格，是 {}", show(&g, above));

    // 潜行着拿它自己点：canBeReplaced 为假，放在旁边一格
    let mut g = game(s);
    put(s, &mut g, &layers, P);
    g.held = Some(stack(s, &layers, 3));
    g.sneak(true);
    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "count"), Some("1"), "潜行时这一格不变，是 {}", show(&g, P));
    assert!(is_block(s, &g, above, &layers), "潜行时应放在旁边一格，是 {}", show(&g, above));
}

/// compat-bridge-hooks / 能不能被顶掉（需求正文：重写的说了算，方块本来能被顶掉也一样）
#[test]
fn override_wins_over_replaceable() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    put(s, &mut g, &own("stubborn"), P);
    assert!(world::blocks::reg().state(g.world.block(P)).flag(world::blocks::flag::REPLACEABLE), "前提：它本来能被顶掉");
    g.held = Some(stack(s, "minecraft:stone", 3));
    click(&mut g, P, UP);
    assert!(is_block(s, &g, P, &own("stubborn")), "它说不能顶掉，应还在，是 {}", show(&g, P));
    assert_eq!(g.world.block(P + IVec3::Y), STONE, "石头应放在旁边一格");
}

/// compat-bridge-hooks / 能不能被顶掉（`Properties.replaceable()`，没重写 `canBeReplaced` 的）
#[test]
fn replaceable_property_reaches_the_engine() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    put(s, &mut g, &own("weed"), P);
    g.held = Some(stack(s, "minecraft:stone", 3));
    click(&mut g, P, UP);
    assert_eq!(g.world.block(P), STONE, "应直接顶掉，是 {}", show(&g, P));
    assert_eq!(g.world.block(P + IVec3::Y), AIR, "不该放到上面");
}

// ---------------- 玩家拆之前 ----------------

/// compat-bridge-hooks / 玩家拆之前 / 多掉一份
#[test]
fn player_will_destroy_drops_extra() {
    let (s, _g) = shared(MOD);
    let name = own("extra_drop");
    // 需求正文：创造模式也调（那时模组自己不掉，战利品表也不掉）
    let survival = vec![stack(s, &name, 1), stack(s, "minecraft:redstone_torch", 1)];
    for (mode, creative, want) in [(GameMode::Survival, false, survival), (GameMode::Creative, true, vec![])] {
        let mut g = game(s);
        put(s, &mut g, &name, P);
        g.player.mode = mode;
        g.lv.events.clear();
        let log = Capture::start();
        assert!(g.dig(P), "应挖得掉");
        assert_eq!(g.world.block(P), AIR);
        assert_eq!(said(&log.lines()), [format!("destroy 5 64 5 true {creative}")], "{mode:?}：应调一次，那时方块还在");
        let drops = g.drops();
        assert_eq!(drops.len(), want.len(), "{mode:?} 掉的东西：{drops:?}");
        assert!(want.iter().all(|w| drops.contains(w)), "{mode:?} 应掉 {want:?}，掉了 {drops:?}");
    }
}

/// compat-bridge-hooks / 玩家拆之前 / 不是玩家拆的
#[test]
fn explosion_does_not_call_player_will_destroy() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let name = own("extra_drop");
    put(s, &mut g, &name, P);
    let log = Capture::start();
    g.explode(P.as_dvec3() + 0.5, 4.0);
    assert_eq!(g.world.block(P), AIR, "前提：炸掉了");
    assert_eq!(said(&log.lines()), [""; 0], "爆炸不该调 playerWillDestroy");

    // 玩家拆的要调，上面的"没有"才算数
    let p = P + IVec3::new(-10, 0, 0);
    put(s, &mut g, &name, p);
    assert!(g.dig(p), "应挖得掉");
    assert_eq!(said(&log.lines()), ["destroy -5 64 5 true false"], "玩家拆的应调一次");
}

/// compat-bridge-hooks / 玩家拆之前 / 栅栏的子类
#[test]
fn fence_subclass_player_will_destroy() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    put(s, &mut g, &own("counted_fence"), P);
    let log = Capture::start();
    assert!(g.dig(P), "应挖得掉");
    assert_eq!(g.world.block(P), AIR);
    assert_eq!(said(&log.lines()), ["destroy fence 5 64 5"], "应记一笔");
}

// ---------------- 身子在方块里 ----------------

/// 玩家贴着的、猪贴着的那一根带刺的栅栏，离得远，各只有一个碰得着。
const FENCE: IVec3 = IVec3::new(3, 64, 0);
const PIG_FENCE: IVec3 = IVec3::new(3, 64, 10);

/// 宽 `width` 的身子站在哪算贴着栅栏 `fence`：在它西边，身子伸进那一格 0.2。单独一根栅栏的碰撞箱从格子里 6/16 处开始，碰不着。
fn beside(fence: IVec3, width: f64) -> DVec3 {
    fence.as_dvec3() + DVec3::new(0.2 - width / 2.0, 0.0, 0.5)
}

/// 玩家贴着 [`FENCE`] 站稳了，还没走过碰着它的一刻。饥饿值 10：不会自己回血。
fn by_the_fence(s: &Started) -> Game {
    let mut g = game(s);
    g.world.set(FENCE, state(s, &own("barbed_fence")));
    g.world.set(PIG_FENCE, state(s, &own("barbed_fence")));
    stand(&mut g, 5);
    g.player.vitals.food = 10;
    g.player.pos = beside(FENCE, 0.6);
    assert!(g.player.on_ground, "前提：站在地上");
    assert_eq!((g.player.mode, g.player.vitals.health), (GameMode::Survival, 20.0), "前提：生存模式，满血");
    g
}

/// compat-bridge-hooks / 身子在方块里 / 带刺的栅栏
#[test]
fn barbed_fence_hurts_player_and_pig() {
    let (s, _g) = shared(MOD);
    let mut g = by_the_fence(s);

    // 玩家：贴着站 1 刻
    let log = Capture::start();
    g.walk(Keys::default(), 1);
    assert_eq!(said(&log.lines()), ["inside 3 64 0 false"], "玩家碰着的那一根，调一次");
    assert_eq!(g.player.vitals.health, 18.0, "玩家掉 2 点血");
    // 离开一格远；走过无敌时间（Player::live 里每刻减，client 每刻在移动之后调它）
    drop(log);
    let log = Capture::start();
    g.player.pos.x -= 1.0;
    for _ in 0..25 {
        g.walk(Keys::default(), 1);
        g.player.live(&g.world);
    }
    assert_eq!(said(&log.lines()), [""; 0], "离开以后不该再调");
    assert_eq!(g.player.vitals.health, 18.0, "离开以后不再掉血");
    drop(log);

    // 猪：贴着另一根站 1 刻。玩家只在 `Game::walk` 里走，这里不动
    let at = beside(PIG_FENCE, 0.9);
    let pig = g.mobs.spawn(Kind::Pig, at, false, false);
    let full = g.mobs.get(pig).expect("猪应在").health;
    let log = Capture::start();
    g.mob_ticks(1);
    assert_eq!(said(&log.lines()), ["inside 3 64 10 false"], "猪碰着的那一根，调一次");
    assert_eq!(g.mobs.get(pig).expect("猪应在").health, full - 2.0, "猪掉 2 点血");
    drop(log);
    let log = Capture::start();
    for _ in 0..25 {
        // 猪受了惊会乱跑，每刻放回一格远的地方，不让它自己又碰上
        let i = g.mobs.find(pig).expect("猪应在");
        let m = &mut g.mobs.list[i];
        (m.pos, m.vel) = (at - DVec3::X, DVec3::ZERO);
        g.mob_ticks(1);
    }
    assert_eq!(said(&log.lines()), [""; 0], "离开以后不该再调");
    assert_eq!(g.mobs.get(pig).expect("猪应在").health, full - 2.0, "离开以后不再掉血");
}

/// compat-bridge-hooks / 身子在方块里 / 客户端先走一遍
#[test]
fn barbed_fence_on_predicting_client() {
    let (s, _g) = shared(MOD);
    let mut g = by_the_fence(s);
    let log = Capture::start();
    {
        // 代替客户端自己走的那一刻
        let _side = jvmbridge::predicting();
        g.walk(Keys::default(), 1);
    }
    assert_eq!(said(&log.lines()), ["inside 3 64 0 true"], "客户端也调，level.isClientSide() 是真");
    assert_eq!(g.player.vitals.health, 20.0, "客户端的血不变");

    // 同一个地方服务端走一刻要掉血，上面的"不变"才算数
    g.walk(Keys::default(), 1);
    assert_eq!(said(&log.lines()), ["inside 3 64 0 true", "inside 3 64 0 false"]);
    assert_eq!(g.player.vitals.health, 18.0, "服务端那一遍掉 2 点血");
}

/// compat-bridge-hooks / 身子在方块里（需求正文：飞着的也算，旁观的不算）
#[test]
fn flying_player_is_inside_too() {
    let (s, _g) = shared(MOD);
    let mut g = by_the_fence(s);
    g.player.flying = true;
    let log = Capture::start();
    g.walk(Keys::default(), 1);
    assert_eq!(said(&log.lines()), ["inside 3 64 0 false"], "飞着碰到也应调一次");
}

/// compat-bridge-hooks / 身子在方块里（需求正文：没有 AI 的、飞的生物也算，照原版 `aiStep`：`applyEffectsFromBlocks` 不看 AI）
#[test]
fn mobs_that_do_not_walk_are_inside_too() {
    let (s, _g) = shared(MOD);
    for (kind, width, no_ai) in [(Kind::Pig, 0.9, true), (Kind::Bee, 0.7, false)] {
        let mut g = by_the_fence(s);
        let id = g.mobs.spawn(kind, beside(PIG_FENCE, width), false, false);
        let i = g.mobs.find(id).expect("刚放的");
        g.mobs.list[i].set(sim::mob::flag::NO_AI, no_ai);
        let log = Capture::start();
        g.mob_ticks(1);
        assert_eq!(said(&log.lines()), ["inside 3 64 10 false"], "{kind:?} 调一次");
    }
}

/// compat-bridge-hooks / 身子在方块里（`Entity.hurtServer` 的返回：无敌时间里是 false）
#[test]
fn hurt_server_tells_whether_it_landed() {
    let (s, _g) = shared(MOD);
    let mut g = by_the_fence(s);
    g.world.set(FENCE, state(s, &own("spikes")));
    g.world.set(PIG_FENCE, state(s, &own("spikes")));
    let log = Capture::start();
    g.walk(Keys::default(), 3);
    assert_eq!(said(&log.lines()), ["hurt true", "hurt false", "hurt false"], "玩家");
    drop(log);
    let at = beside(PIG_FENCE, 0.9);
    let pig = g.mobs.spawn(Kind::Pig, at, false, false);
    let log = Capture::start();
    for _ in 0..2 {
        let i = g.mobs.find(pig).expect("猪应在");
        (g.mobs.list[i].pos, g.mobs.list[i].vel) = (at, DVec3::ZERO);
        g.mob_ticks(1);
    }
    assert_eq!(said(&log.lines()), ["hurt true", "hurt false"], "猪");
}

// ---------------- 踩上去和摔上去 ----------------

/// compat-bridge-hooks / 踩上去和摔上去 / 踩着
#[test]
fn step_on_every_tick() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    g.world.set(UNDER, state(s, &own("stepped")));
    stand(&mut g, 5);
    assert!(g.player.on_ground, "前提：已经站稳");
    let log = Capture::start();
    stand(&mut g, 10);
    assert!(g.player.on_ground && is_block(s, &g, UNDER, &own("stepped")), "前提：一直踩着它");
    assert_eq!(said(&log.lines()), ["step 0 63 0"; 10], "每刻一次，都是脚下那一格");
}

/// compat-bridge-hooks / 踩上去和摔上去（不是有限数的速度不理，照原版 `Entity.setDeltaMovement`）
#[test]
fn step_on_ignores_non_finite_motion() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    g.world.set(UNDER, state(s, &own("bad_step")));
    let log = Capture::start();
    stand(&mut g, 5);
    assert!(said(&log.lines()).contains(&"bad step".to_string()), "前提：踩到了");
    assert!(g.player.pos.is_finite() && g.player.delta.is_finite(), "位置 {}，速度 {}", g.player.pos, g.player.delta);
    assert!(g.player.on_ground, "应还站着");
}

/// compat-bridge-hooks / 踩上去和摔上去（需求正文：踩着哪一格照原版 `getOnPosLegacy`：托着人的那一格，栅栏是栅栏自己）
#[test]
fn step_on_finds_the_supporting_block() {
    let (s, _g) = shared(MOD);
    // 站在边上，中心在旁边的空气上面；站在一格半高的栅栏上（原版看 `minecraft:fences` 标签）
    for (name, at) in [("stepped", DVec3::new(-0.2, 1.0, 0.5)), ("stepped_fence", DVec3::new(0.5, 1.5, 0.5))] {
        let mut g = game(s);
        g.world.set(P, state(s, &own(name)));
        g.player.pos = P.as_dvec3() + at;
        stand(&mut g, 5);
        assert!(g.player.on_ground && g.player.pos.y > P.y as f64 + 0.9, "前提：站在 {name} 上，在 {}", g.player.pos);
        let log = Capture::start();
        stand(&mut g, 3);
        assert_eq!(said(&log.lines()), ["step 5 64 5"; 3], "{name} 每刻一次");
    }
}

/// compat-bridge-hooks / 踩上去和摔上去 / 摔上去
#[test]
fn fall_on_once_with_distance() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    g.world.set(UNDER, state(s, &own("fallen")));
    // 方块顶面是 y = 64，脚在它上面 5 格
    g.player.pos = DVec3::new(0.5, 69.0, 0.5);
    let log = Capture::start();
    let landed = stand(&mut g, 60);
    assert!(g.player.on_ground, "前提：落了地");
    assert_eq!(landed.len(), 1, "前提：只落地一次：{landed:?}");
    assert_eq!(landed[0].0, UNDER, "前提：落在测试方块上");

    let calls = said(&log.lines());
    assert_eq!(calls.len(), 1, "应只调一次：{calls:?}");
    let distance: f64 = calls[0].strip_prefix("fall 0 63 0 ").and_then(|d| d.parse().ok()).unwrap_or_else(|| panic!("位置应是脚下那一格：{calls:?}"));
    assert!((4.5..=5.5).contains(&distance), "从 5 格高摔下来，距离是 {distance}");
    assert_eq!(g.world.block(UNDER), STONE, "fallOn 把它换成了石头，是 {}", show(&g, UNDER));
}

// ---------------- 红石信号 ----------------

/// compat-bridge-hooks / 红石信号 / 点亮红石灯
#[test]
fn signal_lights_lamp() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let lamp = P + IVec3::X;
    put(s, &mut g, "minecraft:redstone_lamp", lamp);
    put(s, &mut g, &own("switch"), P);
    assert_eq!(prop(&g, P, "powered"), Some("false"), "前提：没开");
    assert_eq!(prop(&g, lamp, "lit"), Some("false"), "前提：灯不亮");

    // 模组空手右键时自己 setBlock 换 powered
    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "powered"), Some("true"), "前提：开了");
    assert_eq!(prop(&g, lamp, "lit"), Some("true"), "灯应亮");

    click(&mut g, P, UP);
    assert_eq!(prop(&g, P, "powered"), Some("false"), "前提：关了");
    // 原版的红石灯晚 4 刻灭
    g.tick(5);
    assert_eq!(prop(&g, lamp, "lit"), Some("false"), "灯应灭");
}

/// compat-bridge-hooks / 红石信号 / 隔着一格的强信号
#[test]
fn strong_signal_passes_through_stone() {
    let (s, _g) = shared(MOD);
    // 石头在 P，测试方块在它上面，`through` 贴着石头、不贴测试方块，`beside` 贴着测试方块、不贴石头
    let (source, through) = (P + IVec3::Y, P + IVec3::X);
    let beside = source - IVec3::X;
    for (name, want_through, want_beside) in [("strong", "true", "false"), ("weak", "false", "true")] {
        let mut g = game(s);
        g.world.set(P, STONE);
        g.world.set(beside - IVec3::Y, STONE);
        for lamp in [through, beside] {
            put(s, &mut g, "minecraft:redstone_lamp", lamp);
            assert_eq!(prop(&g, lamp, "lit"), Some("false"), "前提：{lamp} 的灯先不亮");
        }
        // 灯先摆好，测试方块最后放：引擎放下灯时不看有没有信号
        put(s, &mut g, &own(name), source);
        assert_eq!(prop(&g, beside, "lit"), Some(want_beside), "{name}：贴着测试方块的灯");
        assert_eq!(prop(&g, through, "lit"), Some(want_through), "{name}：隔着石头的灯");
    }
}

/// compat-bridge-hooks / 红石信号 / 楼梯给信号
#[test]
fn stairs_subclass_gives_signal() {
    let (s, _g) = shared(MOD);
    let lamp = P + IVec3::X;
    // 原版的楼梯不给，灯亮才是因为重写了的方法
    for (name, lit) in [("minecraft:oak_stairs".to_string(), "false"), (own("signal_stairs"), "true")] {
        let mut g = game(s);
        put(s, &mut g, "minecraft:redstone_lamp", lamp);
        assert_eq!(prop(&g, lamp, "lit"), Some("false"), "前提：灯先不亮");
        put(s, &mut g, &name, P);
        assert_eq!(prop(&g, lamp, "lit"), Some(lit), "{name} 旁边的灯");
    }
}

/// compat-bridge-hooks / 红石信号（需求正文：`isSignalSource` 决定红石线连不连它，没有单独的场景）
#[test]
fn wire_connects_to_signal_source() {
    let (s, _g) = shared(MOD);
    // 原版：四周都不连的红石线是十字；只连着东边时，东西成一条线，南北断开
    for (name, across) in [("plain", "side"), ("switch", "none")] {
        let mut g = game(s);
        put(s, &mut g, &own(name), P + IVec3::X);
        put(s, &mut g, "minecraft:redstone_wire", P);
        let sides = ["east", "west", "north", "south"].map(|d| prop(&g, P, d));
        assert_eq!(sides, [Some("side"), Some("side"), Some(across), Some(across)], "旁边是 {name}：{}", show(&g, P));
    }
}

// ---------------- 摆着时的动静 ----------------

/// compat-bridge-hooks / 摆着时的动静 / 火苗
#[test]
fn animate_tick_adds_particles() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    put(s, &mut g, &own("flame"), P);
    let id = g.world.block(P);
    let b = of_state(id).expect("模组方块应带行为");

    // 需求正文：服务端不调
    let before = jvmbridge::upcalls();
    g.tick(40);
    assert_eq!(jvmbridge::upcalls(), before, "服务端走刻不该调 animateTick");

    assert!(b.animates(), "重写了 animateTick，客户端应会调它");
    let mut random = || 0.5f32;
    let mut a = Animate::new(&mut random);
    // 方块中心上方 0.2 格
    let want = P.as_dvec3() + DVec3::new(0.5, 0.7, 0.5);
    for n in 1..=3 {
        b.animate_tick(&mut a, id, P);
        assert_eq!(a.particles.len(), n * 2, "调第 {n} 次应多两颗：{:?}", a.particles);
        let new = &a.particles[(n - 1) * 2..];
        for kind in ["minecraft:flame", "minecraft:smoke"] {
            let c = new.iter().find(|c| c.particle.as_str() == kind).unwrap_or_else(|| panic!("第 {n} 次没有 {kind}：{new:?}"));
            assert!((c.pos - want).length() < 1e-6, "{kind} 应在 {want}，在 {}", c.pos);
        }
    }
}

/// compat-bridge-hooks / 摆着时的动静（需求正文：`playLocalSound` 放的声音出现在给的位置，没有单独的场景）
#[test]
fn animate_tick_plays_local_sound() {
    let (s, _g) = shared(MOD);
    let id = state(s, &own("crackle"));
    let b = of_state(id).expect("模组方块应带行为");
    assert!(b.animates(), "重写了 animateTick，客户端应会调它");
    let mut random = || 0.5f32;
    let mut a = Animate::new(&mut random);
    b.animate_tick(&mut a, id, P);
    assert_eq!(a.sounds.len(), 1, "应有一个声音：{:?}", a.sounds);
    let (name, pos, volume, pitch) = &a.sounds[0];
    assert_eq!((name.as_str(), *volume, *pitch), ("minecraft:block.lever.click", 0.5, 1.5));
    let want = P.as_dvec3() + DVec3::new(0.25, 0.75, 0.5);
    assert!((*pos - want).length() < 1e-6, "声音应在 {want}，在 {pos}");
}

// ---------------- 遮光用自己的形状 ----------------

/// 石头地面（最高一层 y = 63）上挖一格坑，坑口上面盖 `cover`：（坑里的天空光，盖子那格的天空光）。用的是游戏算光照的 `light_column`。
fn sky_under(cover: BlockId) -> [u16; 2] {
    let mut ground = Column::with_height(LevelHeight::new(-64, 384).expect("原版世界的高度"));
    for i in 0..256 {
        for y in 48..64 {
            ground.set(i % 16, y, i / 16, STONE);
        }
    }
    let mut center = ground.clone();
    center.set(8, 63, 8, AIR);
    center.set(8, 64, 8, cover);
    let ground = Arc::new(ground);
    let mut n = [0; 3].map(|_| [0; 3].map(|_| ground.clone()));
    n[1][1] = Arc::new(center);
    let l = light_column(&Neighborhood(n));
    [63, 64].map(|y| l.get(8, y, 8) >> 4 & 15)
}

/// compat-bridge-hooks / 遮光用自己的形状 / 屋顶
#[test]
fn roof_blocks_light_like_slab() {
    let (s, _g) = shared(MOD);
    let slab = reg().with(state(s, "minecraft:stone_slab"), "type", "bottom");
    assert_eq!(reg().get(slab, "type"), Some("bottom"), "前提：是下半砖");
    let (half, roof) = (state(s, &own("half")), state(s, &own("roof")));
    assert_eq!(reg().outline(roof), reg().outline(slab), "前提：形状和下半砖一样");

    let want = sky_under(slab);
    assert_eq!(sky_under(AIR)[0], 15, "前提：没盖时坑里是露天的");
    assert_ne!(sky_under(half)[0], want[0], "前提：形状一样、没重写的，坑里的光和下半砖不同，这样摆才看得出来");
    assert_eq!(sky_under(roof), want, "应和下半砖一样（坑里，盖子那格）");
}

// ---------------- 按住使用的物品 ----------------

/// compat-bridge-hooks / 按住使用的物品 / 拉弓
#[test]
fn release_after_twenty_ticks() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let bow = stack(s, &own("bow"), 1);
    g.held = Some(bow.clone());
    let log = Capture::start();
    let u = use_air(&mut g).expect("重写了 use，应带行为");
    assert!(u.result.consumes_action() && !u.eat, "应算用掉了，不是吃：{u:?}");
    assert_eq!(u.hold, Some(72000), "应开始按住用，时长是 getUseDuration");
    assert_eq!(said(&log.lines()), [""; 0], "刚开始用，还没到 onUseTick");

    assert_eq!(hold(&mut g, 72000, 20), 20, "前提：按了 20 刻");
    // 照 26.3 LivingEntity.updateUsingItem：先调 onUseTick，再减一，所以第一次是整个时长
    let mut want: Vec<String> = (0..20).map(|n| format!("tick {}", 72000 - n)).collect();
    want.push("release 20".into());
    assert_eq!(said(&log.lines()), want, "onUseTick 每刻一次，最后 releaseUsing 一次");

    assert!(g.player.vitals.effects.is_empty(), "前提：命令还没执行");
    let cmds = g.take_cmds();
    g.apply(cmds);
    assert_eq!(g.player.vitals.effects, [(Effect::Speed, 100, 0)], "玩家身上应有速度");
    assert_eq!(g.held, Some(bow), "手里还是它");
}

/// compat-bridge-hooks / 按住使用的物品 / 用到头
#[test]
fn finish_when_time_is_used_up() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let item = stack(s, &own("ten_ticks"), 1);
    g.held = Some(item.clone());
    let log = Capture::start();
    let u = use_air(&mut g).expect("重写了 use，应带行为");
    assert_eq!(u.hold, Some(10), "应开始按住用，时长是 getUseDuration");
    assert_eq!(hold(&mut g, 10, u32::MAX), 10, "一直按着，10 刻后用满");
    let mut want: Vec<String> = (1..=10).rev().map(|n| format!("tick {n}")).collect();
    want.push("finish".into());
    assert_eq!(said(&log.lines()), want, "用满了调 finishUsingItem 一次，不调 releaseUsing");
    assert_eq!(g.held, Some(item), "finishUsingItem 原样返回，手里还是它");

    // 需求正文：时长是 0 的下一刻就用完，不调 onUseTick（照 NeoForge）
    g.held = Some(stack(s, &own("no_ticks"), 1));
    let u = use_air(&mut g).expect("重写了 use，应带行为");
    let log = Capture::start();
    hold(&mut g, u.hold.expect("时长是 0 也应开始"), u32::MAX);
    assert_eq!(said(&log.lines()), ["finish"], "应只调 finishUsingItem");

    // 需求正文：吃得下的食物照引擎的吃法
    g.player.vitals.food = 0;
    g.held = Some(stack(s, &own("snack"), 1));
    let u = use_air(&mut g).expect("重写了 use，应带行为");
    assert!(u.eat && u.hold.is_none(), "食物应走引擎的吃，吃完才加饥饿值：{u:?}");
}

// ---------------- 按物品算的名字 ----------------

/// compat-bridge-hooks / 按物品算的名字 / 随组件变的名字
///
/// 规格写的是按 `CUSTOM_DATA` 里的数；桥的 `ItemStack` 还没有这个组件，这里按磨损（`DAMAGE`）分，一样是一份物品自己带的数。
#[test]
fn name_follows_stack_data() {
    let (s, _g) = shared(MOD);
    let fresh = stack(s, &own("named"), 1);
    let worn = Stack { damage: 20, ..fresh.clone() };
    assert_eq!(name_text(&fresh), Some(Text::key("item.rmc_test_hooks.named.fresh")), "没磨损的");
    assert_eq!(name_text(&worn), Some(Text::key("item.rmc_test_hooks.named.worn")), "磨损了 20 的");
}

/// compat-bridge-hooks / 按物品算的名字（需求正文：返回别的组件时用默认的名字，写一次日志，没有单独的场景）
#[test]
fn literal_name_falls_back_to_default() {
    let (s, _g) = shared(MOD);
    let log = Capture::start();
    let item = stack(s, &own("named_literal"), 1);
    for _ in 0..2 {
        assert_eq!(name_text(&item), None, "不是翻译键，应用默认的名字");
    }
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &[&own("named_literal"), "getName"]), 1, "应只写一次日志：{lines:#?}");
}
