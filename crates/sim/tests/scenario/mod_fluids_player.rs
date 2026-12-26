//! 能力 mod-fluids / 需求「玩家在模组流体里的移动」的场景测试（openspec 变更 mod-fluids，design.md D5）。
//!
//! 流体用测试模组 `rmc_test_fluid` 的三种：`syrup` 登记了自己的 `move`、不能游泳；`spring` 像水；`glue` 全是默认值。
//! 测试世界 y < 64 是石头，玩家朝南（+z）。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, block, testfluid};
use sim::level::View;
use sim::player::{GameMode, Keys};
use world::BlockId;
use world::blocks::reg;

const SYRUP: &str = "rmc_test_fluid:syrup";
const SPRING: &str = "rmc_test_fluid:spring";
const GLUE: &str = "rmc_test_fluid:glue";

/// 池子的半边长：比玩家在任何一条测试里走的都远。
const R: i32 = 20;

fn game() -> Game {
    modtest::install_test_mods_with(&[&testfluid::MOD]);
    let rules = RulesDir::new();
    Game::new(&[], rules.path()).expect("建一局")
}

/// 地面上一片 `depth` 格深的流体源。
fn pool(fluid: &str, depth: i32) -> Game {
    let g = game();
    let b = block(fluid);
    for y in 64..64 + depth {
        for z in -R..=R {
            for x in -R..=R {
                g.world.set(IVec3::new(x, y, z), b);
            }
        }
    }
    g
}

/// 往东流的 `depth` 层 `spring`：x < 0 是源，x = 0～6 的 level 是 1～7（越往东越浅）。
fn stream(depth: i32) -> Game {
    let g = pool(SPRING, depth);
    let b = block(SPRING);
    for y in 64..64 + depth {
        for z in -R..=R {
            for x in 0..=R {
                let id = if x < 7 { reg().with(b, "level", &(x + 1).to_string()) } else { world::AIR };
                g.world.set(IVec3::new(x, y, z), id);
            }
        }
    }
    g
}

fn forward() -> Keys {
    Keys { forward: true, ..Default::default() }
}

fn sprint() -> Keys {
    Keys { forward: true, sprint: true, ..Default::default() }
}

/// 玩家脚往上 `dy` 那一格的方块。
fn at(g: &Game, dy: f64) -> BlockId {
    g.world.block((g.player.pos + DVec3::Y * dy).floor().as_ivec3())
}

fn horizontal(d: DVec3) -> f64 {
    d.x.hypot(d.z)
}

/// 能力 mod-fluids / 需求 玩家在模组流体里的移动 / 场景 自带的减速
#[test]
fn syrup_slows_by_its_own_move() {
    let walked = |mut g: Game| {
        // 先站稳，两边都从站在地上开始
        g.walk(Keys::default(), 5);
        assert!(g.player.on_ground, "先站在地上");
        let from = g.player.pos;
        g.walk(forward(), 40);
        horizontal(g.player.pos - from)
    };
    let syrup = walked(pool(SYRUP, 2));
    let open = walked(game());
    assert!(syrup > 0.0, "在 syrup 里能走动，走了 {syrup}");
    assert!(syrup < open / 3.0, "syrup 里走 {syrup}，空地上走 {open}，应小于三分之一");
}

/// 能力 mod-fluids / 需求 玩家在模组流体里的移动 / 场景 默认的动不了
#[test]
fn glue_holds_the_player() {
    let mut g = pool(GLUE, 1);
    assert_eq!(at(&g, 0.0), block(GLUE), "脚在 glue 里");
    let from = g.player.pos;
    g.walk(forward(), 20);
    assert_eq!(g.player.pos, from, "在 glue 里按住前进，位置不变");
}

/// 能力 mod-fluids / 需求 玩家在模组流体里的移动 / 场景 像水的能游泳
#[test]
fn spring_swims_like_water() {
    let swim = |fluid: &str| {
        let mut g = pool(fluid, 8);
        g.player.pos = DVec3::new(0.5, 67.0, 0.5);
        assert_eq!((at(&g, 0.0), at(&g, 1.8)), (block(fluid), block(fluid)), "整个人在 {fluid} 里");
        g.walk(sprint(), 10);
        g
    };
    let spring = swim(SPRING);
    let water = swim("water");
    assert!(spring.player.swimming, "在 spring 里疾跑着前进应在游泳");
    assert!(water.player.swimming, "在水里疾跑着前进应在游泳");
    assert!(spring.player.pos.z > 0.5, "往前游了：{:?}", spring.player.pos);
    assert_eq!(spring.player.pos, water.player.pos, "10 刻后的位置和水里相同");
    assert_eq!(spring.player.delta, water.player.delta, "10 刻后的速度和水里相同");
}

/// 能力 mod-fluids / 需求 玩家在模组流体里的移动 / 场景 不能游泳的
#[test]
fn syrup_cannot_be_swum() {
    let mut g = pool(SYRUP, 8);
    g.player.pos = DVec3::new(0.5, 67.0, 0.5);
    for t in 1..=10 {
        g.walk(sprint(), 1);
        assert_eq!((at(&g, 0.0), at(&g, 1.8)), (block(SYRUP), block(SYRUP)), "第 {t} 刻整个人还在 syrup 里");
        assert!(!g.player.swimming, "第 {t} 刻在 syrup 里游泳了");
    }
}

/// 能力 mod-fluids / 需求 玩家在模组流体里的移动 / 场景 被推着走
#[test]
fn flowing_spring_pushes_east() {
    let mut g = stream(1);
    let from = g.player.pos;
    g.walk(Keys::default(), 20);
    assert!(g.player.pos.x > from.x, "往东流的 spring 应把人往东推：{from:?} → {:?}", g.player.pos);
    assert_eq!(g.player.pos.z, from.z, "只往东推");

    // 对照：不流动的 spring 不推人
    let mut g = pool(SPRING, 1);
    g.walk(Keys::default(), 20);
    assert_eq!((g.player.pos.x, g.player.pos.z), (from.x, from.z), "静止的 spring 不推人");
}

/// 能力 mod-fluids / 需求 玩家在模组流体里的移动 / 正文「飞行的玩家不受影响」（规格没有单独的场景）
#[test]
fn flying_player_is_unaffected() {
    // 离地两格飞着，整个人在 5 格深的流体里
    let fly = |mut g: Game, keys: Keys| {
        g.player.set_mode(GameMode::Creative);
        g.player.flying = true;
        g.player.pos = DVec3::new(0.5, 66.0, 0.5);
        g.walk(keys, 20);
        assert!(g.player.flying, "一直在飞");
        (g.player.pos, g.player.delta)
    };
    let open = fly(game(), forward());
    assert!(open.0.z > 0.5, "空中按住前进会往前飞：{open:?}");
    for fluid in [SYRUP, SPRING, GLUE] {
        assert_eq!(fly(pool(fluid, 5), forward()), open, "在 {fluid} 里飞和在空中飞相同");
    }
    // 流动的 spring 也不推飞着的人
    assert_eq!(fly(stream(5), Keys::default()), fly(game(), Keys::default()), "流动的 spring 不推飞着的人");
    // 对照：同一处不飞的人被往东推
    let mut g = stream(5);
    g.player.pos = DVec3::new(0.5, 66.0, 0.5);
    g.walk(Keys::default(), 20);
    assert!(g.player.pos.x > 0.5, "不飞的人被往东推：{:?}", g.player.pos);
}
