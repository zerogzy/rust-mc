//! 场景测试：enchantment-effects 的「装备的属性」「踩着方块的附魔」（openspec 变更 enchantment-effects，任务 4.1）。附魔从官方
//! 26.3 jar 里读，找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。
//!
//! 「联机挖方块」要真的专用服务器和客户端，在 `crates/client/src/scenario_net_enchantments.rs`。
//! 附魔和属性都走完整刻再看，不管实现是在一刻的哪一段算的。

use crate::enchantment_effects_jar::{Ench, FEET, NONE, Play, near};
use game::access::EditWorld;
use game::{Action, PlayerAct};
use glam::{DVec3, IVec3};
use modtest::sim;
use sim::Blocks;
use sim::attribute::{
    Attribute, MINING_EFFICIENCY, MOVEMENT_EFFICIENCY, OXYGEN_BONUS, SNEAKING_SPEED, SUBMERGED_MINING_SPEED, WATER_MOVEMENT_EFFICIENCY,
};
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::mob::Kind;
use sim::player::{GameMode, Keys};
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

const EFFICIENCY: Ench<'static> = &[("efficiency", 5)];
const SOUL_SPEED: Ench<'static> = &[("soul_speed", 3)];
/// 挖的方块放在这一格，玩家够得着、不挡着站的地方。
const ROCK: IVec3 = IVec3::new(0, 65, 2);

fn id(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("前提：有方块 {name}"))
}

/// 玩家身上这种属性的值。
fn value(p: &Play, a: Attribute) -> f32 {
    p.g.player.attribute_value(a) as f32
}

/// 按住左键挖一块 `name`，要几刻。前提是蓄好了、手上没有别的事。
#[track_caller]
pub(crate) fn dig(p: &mut Play, name: &str) -> u32 {
    // 挖完一块要歇 5 刻才挖下一块（`MultiPlayerGameMode.destroyDelay`），换一双手免得算进来
    p.g.hands_on = Default::default();
    p.w.apply(&[(ROCK.to_array(), id(name))]);
    let act = |p: &mut Play, action| {
        p.g.act(Action::PlayerAction { action, pos: ROCK, direction: IVec3::NEG_Z }, &mut p.w);
    };
    act(p, PlayerAct::StartDestroyBlock);
    assert_ne!(p.w.block(ROCK.x, ROCK.y, ROCK.z), AIR, "前提：{name} 不是一下就挖掉");
    for n in 1..=400 {
        p.tick();
        if p.w.block(ROCK.x, ROCK.y, ROCK.z) == AIR {
            act(p, PlayerAct::AbortDestroyBlock);
            return n;
        }
    }
    panic!("400 刻没挖掉 {name}");
}

/// 按住前进走到 z 过了 `until`，返回最后一刻走了多远。
#[track_caller]
fn walk(p: &mut Play, until: f64) -> f64 {
    (p.g.player.y_rot, p.g.player.x_rot) = (0.0, 0.0);
    let keys = Keys { forward: true, ..Default::default() };
    p.g.act(Action::PlayerInput { keys, aim: None, shift: false, look: None }, &mut p.w);
    for _ in 0..1000 {
        let from = p.g.player.pos.z;
        p.tick();
        if p.g.player.pos.z >= until {
            assert!(p.g.player.on_ground && !p.g.player.sprinting, "前提：在地上走");
            return p.g.player.pos.z - from;
        }
    }
    panic!("1000 刻没走到 z = {until}，在 {}", p.g.player.pos);
}

/// 一下子站到 `at`，走一刻。
fn stand(p: &mut Play, at: DVec3) {
    let me = &mut p.g.player;
    (me.pos, me.old_pos, me.delta, me.on_ground, me.fall_distance) = (at, at, DVec3::ZERO, true, 0.0);
    p.tick();
}

/// 一片方块，两头都含。
fn fill(p: &mut Play, from: [i32; 3], to: [i32; 3], block: BlockId) {
    let list: Vec<_> = (from[0]..=to[0])
        .flat_map(|x| (from[1]..=to[1]).flat_map(move |y| (from[2]..=to[2]).map(move |z| ([x, y, z], block))))
        .collect();
    p.w.apply(&list);
}

// ---------------- 装备的属性 ----------------

// enchantment-effects / 装备的属性 / 效率
// efficiency.json：等级² + 1 = 26，加在 `mining_efficiency` 上；`Player.getDestroySpeed` 只加给比空手快的工具。
// 每刻挖 速度 / 硬度 / 30：黑曜石（50）8 / 1500 是 188 刻，(8 + 26) / 1500 是 45 刻（44.1）；石头（1.5）8 / 45 是 6 刻（5.6），
// 34 / 45 是 2 刻；泥土（0.5）镐不管，1 / 15 是 15 刻，不变
#[test]
fn 效率() {
    let mut p = Play::new();
    for (ench, bonus, [obsidian, stone]) in [(NONE, 0.0, [188, 6]), (EFFICIENCY, 26.0, [45, 2])] {
        p.hold("diamond_pickaxe", ench);
        near(value(&p, MINING_EFFICIENCY), bonus);
        assert_eq!(dig(&mut p, "obsidian"), obsidian, "{ench:?} 挖黑曜石");
        assert_eq!(dig(&mut p, "stone"), stone, "{ench:?} 挖石头");
        assert_eq!(dig(&mut p, "dirt"), 15, "{ench:?} 挖泥土");
    }
    // 名字照 `EnchantmentAttributeEffect.idForSlot`：json 里的 id 加格子
    p.ok("attribute @s minecraft:mining_efficiency modifier value get minecraft:enchantment.efficiency/mainhand");
    assert!(p.g.player.vitals.attrs.save().is_empty(), "不进存档");

    // 放下就没了；json 的 `slots` 只有主手，放在副手不算
    let pickaxe = p.g.inv.items[0].take();
    p.tick();
    near(value(&p, MINING_EFFICIENCY), 0.0);
    p.g.inv.offhand = pickaxe.clone();
    p.tick();
    near(value(&p, MINING_EFFICIENCY), 0.0);
    // 换到另一格、再选中它
    (p.g.inv.offhand, p.g.inv.items[3]) = (None, pickaxe);
    p.tick();
    near(value(&p, MINING_EFFICIENCY), 0.0);
    p.g.inv.selected = 3;
    p.tick();
    near(value(&p, MINING_EFFICIENCY), 26.0);
}

// enchantment-effects / 装备的属性 / 脚上和头上的
// 数值从各自的 json：深海探索者 0.33333334 × 3 = 1；迅捷潜行 0.3 + 0.15 × 3 = 0.75；水下呼吸 1 × 3；
// 水下速掘 0.2 × (1 + 4) = 1（`add_multiplied_total`）。没穿时的是 `Attributes.java` 的默认值
#[test]
fn 脚上和头上的() {
    let mut p = Play::new();
    for (slot, item, name, level, attribute, bare, want) in [
        ("feet", "diamond_boots", "depth_strider", 3, WATER_MOVEMENT_EFFICIENCY, 0.0, 1.0),
        ("feet", "diamond_boots", "depth_strider", 1, WATER_MOVEMENT_EFFICIENCY, 0.0, 0.33333334),
        ("legs", "diamond_leggings", "swift_sneak", 3, SNEAKING_SPEED, 0.3, 0.75),
        ("head", "diamond_helmet", "respiration", 3, OXYGEN_BONUS, 0.0, 3.0),
        ("head", "diamond_helmet", "aqua_affinity", 1, SUBMERGED_MINING_SPEED, 0.2, 1.0),
    ] {
        p.tick();
        near(value(&p, attribute), bare);
        p.wear(slot, item, &[(name, level)]);
        p.tick();
        near(value(&p, attribute), want);
        p.ok(&format!("attribute @s {} modifier value get minecraft:enchantment.{name}/{slot}", attribute.id()));
        assert!(p.g.player.vitals.attrs.save().is_empty(), "{name}：不进存档");

        // 脱下来拿在手里：变回去，手上的不算
        let piece = p.g.inv.armor.iter_mut().find_map(|s| s.take());
        p.g.inv.items[0] = piece;
        p.tick();
        near(value(&p, attribute), bare);
        p.g.inv.items[0] = None;
    }
}

// enchantment-effects / 装备的属性 / 只换了附魔
#[test]
fn 只换了附魔() {
    let mut p = Play::new();
    p.hold("diamond_pickaxe", NONE);
    near(value(&p, MINING_EFFICIENCY), 0.0);
    p.ok("enchant @s minecraft:efficiency 5");
    p.tick();
    near(value(&p, MINING_EFFICIENCY), 26.0);
    assert_eq!(dig(&mut p, "stone"), 2, "没附魔时要 6 刻");
    // 换成低一级的、再换成没附魔的：4² + 1 = 17
    for (ench, want) in [(&[("efficiency", 4)][..], 17.0), (NONE, 0.0)] {
        p.ok(&format!("item replace entity @s weapon.mainhand with {}", crate::enchantment_effects_jar::text("diamond_pickaxe", ench)));
        p.tick();
        near(value(&p, MINING_EFFICIENCY), want);
    }
}

// ---------------- 灵魂疾行 ----------------

/// 走快了多少倍：soul_speed.json III 级加 0.0405 + 0.0105 × 2 = 0.0615，玩家平常的 `movement_speed` 是 0.1。
const FASTER: f32 = 1.615;

// enchantment-effects / 踩着方块的附魔 / 灵魂疾行
// vanilla-extra-soul-soil / 灵魂疾行在灵魂沙和灵魂土上 / 走上去再走开
// 走稳以后每刻的位移 d = a + d × 方块的速度系数 × 0.6 × 0.91，a 和 `movement_speed` 成正比：
// 灵魂沙的系数是 0.4，没附魔时是石头上的 (1 − 0.546) / (1 − 0.4 × 0.546) = 0.58086；灵魂土不拖慢。
// 灵魂疾行还给 `movement_efficiency` 加 1，系数变成 1（`LivingEntity.getBlockSpeedFactor`），只剩快的 1.615 倍。
// 灵魂沙、灵魂土不装数据包；蜂蜜块（系数同灵魂沙）、安山岩（同灵魂土）由数据包加进 `soul_speed_blocks`
#[test]
fn 灵魂疾行() {
    for (pack, soil, ench, ratio) in [
        (false, "soul_sand", NONE, 0.58086),
        (false, "soul_sand", SOUL_SPEED, FASTER),
        (false, "soul_soil", NONE, 1.0),
        (false, "soul_soil", SOUL_SPEED, FASTER),
        (true, "honey_block", NONE, 0.58086),
        (true, "honey_block", SOUL_SPEED, FASTER),
        (true, "andesite", NONE, 1.0),
        (true, "andesite", SOUL_SPEED, FASTER),
    ] {
        let what = format!("{soil}，{ench:?}");
        let mut p = if pack { with_tag_pack() } else { Play::new() };
        p.wear("feet", "diamond_boots", ench);
        p.ready();
        // 石头 → 这种方块（z 从 10 到 39）→ 石头
        fill(&mut p, [-2, 63, 10], [2, 63, 39], id(soil));
        let stone = walk(&mut p, 9.0);
        near(value(&p, Attribute::MovementSpeed), 0.1);
        near(value(&p, MOVEMENT_EFFICIENCY), 0.0);

        let soul = walk(&mut p, 36.0);
        assert!((soul / stone - ratio as f64).abs() < 1e-4, "{what}：是石头上的 {} 倍，应是 {ratio}", soul / stone);
        let on = !ench.is_empty();
        near(value(&p, Attribute::MovementSpeed), if on { 0.1615 } else { 0.1 });
        near(value(&p, MOVEMENT_EFFICIENCY), on as u8 as f32);

        let back = walk(&mut p, 55.0);
        assert!((back / stone - 1.0).abs() < 1e-4, "{what}：回到石头上是原来的 {} 倍", back / stone);
        near(value(&p, Attribute::MovementSpeed), 0.1);
        near(value(&p, MOVEMENT_EFFICIENCY), 0.0);
    }
}

/// 装着把蜂蜜块、安山岩加进 `soul_speed_blocks` 的数据包的一局。
fn with_tag_pack() -> Play {
    Play::over(crate::enchantments::soul_game(&crate::enchantments_jar::jar()))
}

/// 穿着灵魂疾行 III 站在一片灵魂土上。
fn on_soul_soil() -> Play {
    let mut p = Play::new();
    fill(&mut p, [-2, 63, -2], [2, 63, 2], id("soul_soil"));
    p.ready();
    near(value(&p, Attribute::MovementSpeed), 0.1);
    p.wear("feet", "diamond_boots", SOUL_SPEED);
    // 穿上那一遍可能磨 1 点（4%），磨了又算一遍：走到不再算为止，0.04^11 不到 1e-15
    for _ in 0..12 {
        p.tick();
    }
    p
}

// enchantment-effects / 踩着方块的附魔（需求正文：照 `EnchantmentHelper.runLocationChangedEffects` 算）
// 不用走动，穿上的时候就算一遍，脱下来就停（`LivingEntity.collectEquipmentChanges`）
#[test]
fn 站在灵魂土上穿脱() {
    let mut p = on_soul_soil();
    near(value(&p, Attribute::MovementSpeed), 0.1615);
    p.ok("attribute @s minecraft:movement_speed modifier value get minecraft:enchantment.soul_speed/feet");
    assert!(p.g.player.vitals.attrs.save().is_empty(), "不进存档");
    let boots = p.g.inv.armor[0].take();
    p.tick();
    near(value(&p, Attribute::MovementSpeed), 0.1);
    near(value(&p, MOVEMENT_EFFICIENCY), 0.0);
    p.g.inv.armor[0] = boots;
    p.tick();
    near(value(&p, Attribute::MovementSpeed), 0.1615);
}

// enchantment-effects / 踩着方块的附魔（需求正文：条件不成立以后去掉）
// soul_speed.json 的条件：已经起作用的，跳起来（不在地上）也还算；飞着不算
#[test]
fn 跳起来还算飞着不算() {
    let mut p = on_soul_soil();
    let input = |jump| Action::PlayerInput { keys: Keys { jump, ..Default::default() }, aim: None, shift: false, look: None };
    p.g.act(input(true), &mut p.w);
    p.tick();
    p.g.act(input(false), &mut p.w);
    let mut top = 0.0f64;
    let mut aloft = 0;
    while !p.g.player.on_ground {
        near(value(&p, Attribute::MovementSpeed), 0.1615);
        top = top.max(p.g.player.pos.y);
        aloft += 1;
        assert!(aloft < 40, "一直没落地");
        p.tick();
    }
    assert!(top > 65.0, "前提：跳过了一格高，换过方块，最高 {top}");
    near(value(&p, Attribute::MovementSpeed), 0.1615);

    p.g.player.set_mode(GameMode::Creative);
    p.g.player.flying = true;
    let up = FEET + DVec3::Y * 2.0;
    (p.g.player.pos, p.g.player.old_pos, p.g.player.on_ground) = (up, up, false);
    for _ in 0..2 {
        p.tick();
    }
    assert!(p.g.player.flying, "前提：在飞");
    near(value(&p, Attribute::MovementSpeed), 0.1);
}

// enchantment-effects / 踩着方块的附魔（需求正文：在脚下的方块变了时算）
// 看的是玩家所在的格子换了没有（`LivingEntity.baseTick` 的 `lastPos`）：站着不动，脚下的灵魂土换成石头，不重算；走开一格才去掉
#[test]
fn 站着不动不重算() {
    let mut p = on_soul_soil();
    fill(&mut p, [-2, 63, -2], [2, 63, 2], STONE);
    for _ in 0..10 {
        p.tick();
        near(value(&p, Attribute::MovementSpeed), 0.1615);
    }
    stand(&mut p, FEET + DVec3::X);
    p.tick();
    near(value(&p, Attribute::MovementSpeed), 0.1);
}

// enchantment-effects / 踩着方块的附魔（需求正文：照 `runLocationChangedEffects` 算）
// vanilla-extra-soul-soil / 灵魂疾行在灵魂沙和灵魂土上 / 磨靴子
// soul_speed.json 的第二条：站在灵魂土上每换一格有 4% 磨 1 点（`amount` 是常数，不乘等级）。磨了的靴子算换了装备，又算一遍
// （`equipmentHasChanged` 比整叠），所以每格平均 0.04 / 0.96 = 0.0417 点，方差 0.04 / 0.96² = 0.0434。
// 1000 格：平均 41.7，标准差 6.6，下面留 5 个、上面留 6 个标准差
#[test]
fn 灵魂疾行磨靴子() {
    let mut p = on_soul_soil();
    let pace = |p: &mut Play, n: i32, step: f64| {
        p.g.inv.armor[0].as_mut().expect("靴子没了").damage = 0;
        for k in 0..n {
            stand(p, FEET + DVec3::X * step * (k % 2) as f64);
        }
        p.g.inv.armor[0].clone().expect("靴子没了").damage
    };
    // 先站定，把改耐久引起的那一遍过掉
    pace(&mut p, 10, 0.0);
    let worn = pace(&mut p, 1000, 1.0);
    assert!((9..=81).contains(&worn), "换 1000 格磨了 {worn} 点");
    fill(&mut p, [-2, 63, -2], [2, 63, 2], STONE);
    pace(&mut p, 10, 1.0);
    assert_eq!(pace(&mut p, 300, 1.0), 0, "石头上不磨");
}

// ---------------- 冰霜行者 ----------------

/// 水面在 y = 63 这一层，z 从 2 到 9，岸是石头。
fn lake(p: &mut Play) {
    fill(p, [-7, 63, 2], [7, 63, 9], id("water"));
}

/// 岸边，离水 1 格。
const SHORE: DVec3 = DVec3::new(0.5, 64.0, 1.5);

/// 湖里结成霜冰的格子 (x, z)，按次序。
fn frozen(p: &Play) -> Vec<(i32, i32)> {
    let ice = |x, z| reg().block(p.w.block(x, 63, z)).name == "frosted_ice";
    (-7..=7).flat_map(|x| (0..=9).map(move |z| (x, z))).filter(|&(x, z)| ice(x, z)).collect()
}

/// `ReplaceDisk.apply`：格子中心到玩家的水平距离小于 `radius`（不含）。
fn disk(radius: i32) -> Vec<(i32, i32)> {
    let c = SHORE.floor().as_ivec3();
    (-7..=7).flat_map(|x| (2..=9).map(move |z| (x, z))).filter(|&(x, z): &(i32, i32)| (x - c.x).pow(2) + (z - c.z).pow(2) < radius * radius).collect()
}

/// 穿着冰霜行者站到岸边结好冰；时刻停在 `time`。
#[track_caller]
fn at_shore(level: i32, time: f64) -> Play {
    let mut p = Play::new();
    p.g.time.set(time);
    p.g.time.paused = true;
    p.wear("feet", "diamond_boots", &[("frost_walker", level)]);
    p.ready();
    lake(&mut p);
    for _ in 0..3 {
        p.tick();
    }
    assert!(frozen(&p).is_empty(), "没换格子时不结");
    p
}

// enchantment-effects / 踩着方块的附魔 / 冰霜行者（结冰）
// frost_walker.json：半径 3 + (级数 − 1)，II 级是 4；只结脚下那一层（`offset` −1，`height` 1）
#[test]
fn 冰霜行者() {
    for (level, radius, cells) in [(1, 3, 10), (2, 4, 19)] {
        let mut p = at_shore(level, 6000.0);
        stand(&mut p, SHORE);
        let want = disk(radius);
        assert_eq!(want.len(), cells, "前提：手数的格子数");
        assert_eq!(frozen(&p), want, "{level} 级");
        for &(x, z) in &want {
            assert_eq!(reg().get(p.w.block(x, 63, z), "age"), Some("0"), "({x}, {z}) 刚结的");
        }
    }
    // 没附魔的靴子不结
    let mut p = Play::new();
    p.wear("feet", "diamond_boots", NONE);
    p.ready();
    lake(&mut p);
    stand(&mut p, SHORE);
    assert!(frozen(&p).is_empty());
}

// enchantment-effects / 踩着方块的附魔 / 冰霜行者（上面是空气的静止水面；有生物站着的那格不结）
// frost_walker.json 的 `predicate`：上面是空气、是 `minecraft:water` 的源（流动的是 `flowing_water`）、`unobstructed`
#[test]
fn 结不了冰的格子() {
    let mut p = at_shore(2, 6000.0);
    let flowing = reg().with(id("water"), "level", "1");
    assert_ne!(flowing, id("water"), "前提：水有 level 属性");
    p.w.apply(&[([2, 64, 3], STONE), ([1, 63, 2], flowing)]);
    // 鸡宽 0.4、高 0.7，漂两刻出不了这一格
    p.mob(Kind::Chicken, DVec3::new(-0.5, 63.0, 3.5));
    // 挡不挡看上一刻收集的身子
    p.tick();
    assert!(frozen(&p).is_empty(), "前提：还没走到岸边");
    stand(&mut p, SHORE);
    assert_eq!(p.g.mobs.list[0].pos.floor().as_ivec3(), IVec3::new(-1, 63, 3), "前提：鸡还在那一格");
    let want: Vec<_> = disk(4).into_iter().filter(|c| ![(2, 3), (1, 2), (-1, 3)].contains(c)).collect();
    assert_eq!(want.len(), 16);
    assert_eq!(frozen(&p), want);
}

// enchantment-effects / 踩着方块的附魔 / 冰霜行者（要站在地上）
// frost_walker.json 的 `is_on_ground`
#[test]
fn 在空中不结冰() {
    let mut p = at_shore(2, 6000.0);
    let up = SHORE + DVec3::Y * 2.0;
    (p.g.player.pos, p.g.player.old_pos, p.g.player.on_ground, p.g.player.delta) = (up, up, false, DVec3::ZERO);
    for _ in 0..4 {
        p.tick();
        assert!(!p.g.player.on_ground, "前提：还没落地");
        assert!(frozen(&p).is_empty());
    }
}

// enchantment-effects / 踩着方块的附魔 / 冰霜行者（一路走过去）：踩着自己结的冰过湖；没附魔的掉进水里
#[test]
fn 走过水面() {
    for ench in [&[("frost_walker", 2)][..], NONE] {
        let mut p = Play::new();
        p.wear("feet", "diamond_boots", ench);
        p.ready();
        fill(&mut p, [-7, 62, 2], [7, 63, 30], id("water"));
        if ench.is_empty() {
            for _ in 0..60 {
                p.g.act(Action::PlayerInput { keys: Keys { forward: true, ..Default::default() }, aim: None, shift: false, look: None }, &mut p.w);
                p.tick();
            }
            assert!(p.g.player.pos.y < 63.9, "前提：没附魔的掉进水里，在 {}", p.g.player.pos);
            continue;
        }
        for z in 2..=20 {
            walk(&mut p, z as f64 + 0.5);
            assert_eq!(p.g.player.pos.y, 64.0, "在 z = {z} 掉下去了");
        }
    }
}

// enchantment-effects / 踩着方块的附魔 / 冰霜行者（过一会儿化掉）
// `FrostedIceBlock`：放下 60 到 120 刻后看第一次；旁边的霜冰不到 4 块就老一级，够 4 块的三分之一机会。没老的 20 到 40 刻后再看，
// 老了一级的又算放下（`LevelChunk.setBlockState` 调 `onPlace`），等 60 到 120 刻。0、1、2、3 四级，再老就变回水，
// 所以最早 4 × 60 = 240 刻才化一块。4000 刻里每块至少老得了几十次，老不到 4 次的机会不到 1e-9
#[test]
fn 霜冰化掉() {
    let mut p = at_shore(2, 6000.0);
    stand(&mut p, SHORE);
    let ice = disk(4);
    let mut ages = std::collections::BTreeSet::new();
    let mut n = 0;
    while !frozen(&p).is_empty() {
        // 结冰以后已经走了几刻
        if n < 230 {
            assert_eq!(frozen(&p), ice, "第 {n} 刻就化了");
        }
        ages.extend(ice.iter().filter_map(|&(x, z)| reg().get(p.w.block(x, 63, z), "age")));
        assert!(n < 4000, "4000 刻还没化完：{:?}", frozen(&p));
        p.tick();
        n += 1;
    }
    assert_eq!(ages.into_iter().collect::<Vec<_>>(), ["0", "1", "2", "3"], "一级一级地化");
    for (x, z) in ice {
        assert_eq!(p.w.block(x, 63, z), id("water"), "({x}, {z}) 变回静止的水");
    }
}

// 审查 4.3 第 8 条：`LivingEntity.onChangedBlock` 不分玩家和生物
#[test]
fn 生物穿着冰霜行者() {
    let mut p = Play::new();
    p.g.time.set(18_000.0);
    p.g.time.paused = true;
    let boots = crate::enchantment_wear_jar::make(&mut p, "diamond_boots", &[("frost_walker", 2)]);
    p.ready();
    lake(&mut p);
    let id = p.mob(crate::vanilla_extra::kind("zombie"), SHORE);
    let m = p.g.mobs.get_mut(id).unwrap();
    m.set_attribute_base(Attribute::MovementSpeed, Some(0.0));
    m.set_item_slot(modapi::EquipmentSlot::Feet, boots);
    for _ in 0..3 {
        let m = p.g.mobs.get_mut(id).unwrap();
        (m.pos, m.vel, m.on_ground) = (SHORE, DVec3::ZERO, true);
        p.tick();
    }
    assert_eq!(frozen(&p), disk(4));
}

// 审查 4.3 第 7 条：`BlockPredicate.unobstructed` 连点着的 TNT 也算挡着（`PrimedTnt.blocksBuilding`）
#[test]
fn 有点着的_tnt_的格子不结冰() {
    let mut p = Play::new();
    p.wear("feet", "diamond_boots", &[("frost_walker", 2)]);
    p.ready();
    lake(&mut p);
    let pos = DVec3::new(0.5, 63.0, 3.5);
    p.g.lv.tnt.push(sim::level::Tnt { pos, old: pos, vel: DVec3::ZERO, fuse: 200, barrel: false, key: 0, by: 0 });
    stand(&mut p, SHORE);
    p.tick();
    assert!(p.g.lv.tnt[0].pos.distance(pos) < 0.2, "前提：TNT 没挪走");
    assert_eq!(frozen(&p), disk(4).into_iter().filter(|c| *c != (0, 3)).collect::<Vec<_>>());
}

// 审查 4.3 第 3 条：`Blocks.FROSTED_ICE` 是 `isRedstoneConductor(Blocks::never)`，碰撞照样是整格
#[test]
fn 霜冰不传红石() {
    use world::blocks::flag::{COLLISION_FULL, CONDUCTOR};
    crate::vanilla_extra::setup();
    let s = reg().state(id("frosted_ice"));
    assert!(s.flag(COLLISION_FULL) && !s.flag(CONDUCTOR));
}

// enchantment-effects / 踩着方块的附魔 / 冰霜行者（化不化看光照）
// `FrostedIceBlock.tick`：亮度要大于 11 − 级数 − 1（它自己挡 1 级光）；半夜露天是 15 − 11 = 4，不化
#[test]
fn 半夜霜冰不化() {
    let mut p = at_shore(2, 18_000.0);
    stand(&mut p, SHORE);
    for _ in 0..600 {
        p.tick();
    }
    assert_eq!(p.g.lv.sky_darken(), 11, "前提：半夜");
    assert_eq!(frozen(&p), disk(4));
    for (x, z) in disk(4) {
        assert_eq!(reg().get(p.w.block(x, 63, z), "age"), Some("0"), "({x}, {z}) 没有变老");
    }
}

// enchantment-effects / 踩着方块的附魔 / 踩着烫的
// frost_walker.json 的 `damage_immunity`：标签 `burn_from_stepping`（jar 里有 campfire、hot_floor）的不受，别的火照样受。
// 皮靴护甲 1：8 × (1 − max(1 − 8 / 2, 1 × 0.2) / 25) = 7.936（`CombatRules.getDamageAfterAbsorb`）
#[test]
fn 踩着烫的() {
    let mut p = Play::new();
    for (ench, stepping) in [(NONE, 7.936), (&[("frost_walker", 1)][..], 0.0)] {
        p.wear("feet", "leather_boots", ench);
        for (ty, want) in [("hot_floor", stepping), ("campfire", stepping), ("lava", 7.936)] {
            p.ready();
            // 不受伤时命令报「打不伤」，不能用 `ok`
            let o = p.g.execute(&format!("damage @s 8 minecraft:{ty}"), PermissionLevel::Gamemasters, &mut p.w);
            assert_eq!(o.error.is_some(), want == 0.0, "{ench:?}，{ty}：{:?}", o.error);
            near(20.0 - p.g.player.vitals.health, want);
        }
    }
    // 只有穿在脚上的算
    p.g.inv.items[0] = p.g.inv.armor[0].take();
    assert_eq!(p.g.inv.items[0].clone().map(|s: Stack| s.name()), Some("leather_boots"), "前提：拿在手里");
    p.ready();
    p.ok("damage @s 8 minecraft:hot_floor");
    near(20.0 - p.g.player.vitals.health, 8.0);
}

// 审查 4.3 第 6 条：重生是一副新身体（`PlayerList.respawn` 新建 `ServerPlayer`），留着的靴子重新算
#[test]
fn 重生以后重新算() {
    let mut p = on_soul_soil();
    near(value(&p, Attribute::MovementSpeed), 0.1615);
    assert!(p.g.lv.game_rules.set(sim::gamerules::Rule::KEEP_INVENTORY, 1));
    p.g.respawn();
    near(value(&p, Attribute::MovementSpeed), 0.1);
    for _ in 0..3 {
        stand(&mut p, FEET);
    }
    assert!(p.g.inv.armor[0].is_some(), "前提：靴子留着");
    near(value(&p, Attribute::MovementSpeed), 0.1615);
}
