//! 场景测试：advancements（openspec 变更 advancements，specs/advancements/spec.md）。一个场景至少一个测试。
//! 不在本文件的：要玩家真实动作的触发器（点方块、放方块、吃东西、合成……）在
//! `crates/game/tests/scenario/advancement_triggers.rs`；「右上角的提示」的画面在客户端，这里只查要弹的内容。
//!
//! 用 `modtest::commandhost::CommandGame`：文字不翻译（`键(参数…)`），没有官方 jar，进度全由测试写进数据包。
//! 写法和语言键照原版 26.3 `advancements/{Advancement,DisplayInfo,AdvancementRewards}`、`advancements/triggers/*`、
//! `server/commands/AdvancementCommands`。

use glam::{DVec3, IVec3};
use modtest::block;
use modtest::commandhost::CommandGame;
use sim::commands::Frame;
use sim::hooks::command::{PLAYER_NAME, PermissionLevel};
use sim::item::Stack;
use sim::level::Event;
use sim::mob::{Kind, PLAYER, flag};
use sim::player::Keys;
use sim::vitals::Cause;

// ---------------- 辅助 ----------------

/// 只能由命令给的条件。
const NEVER: &str = r#"{"trigger":"minecraft:impossible"}"#;
const EVERY_TICK: &str = r#"{"trigger":"minecraft:tick"}"#;

/// 一条条件。`conditions` 是 json。
fn on(trigger: &str, conditions: &str) -> String {
    format!(r#"{{"trigger":"minecraft:{trigger}","conditions":{conditions}}}"#)
}

/// 物品栏里有了 `item`。
fn has(item: &str) -> String {
    on("inventory_changed", &format!(r#"{{"items":[{{"items":"minecraft:{item}"}}]}}"#))
}

/// 一个进度：几条条件，`rest` 是别的字段（`"parent":"t:a"`，几个用逗号隔开；没有写空的）。
fn body(criteria: &[(&str, &str)], rest: &str) -> String {
    let list: Vec<String> = criteria.iter().map(|(n, c)| format!(r#""{n}":{c}"#)).collect();
    let comma = if rest.is_empty() { "" } else { "," };
    format!(r#"{{"criteria":{{{}}}{comma}{rest}}}"#, list.join(","))
}

/// 根进度的画面；`more` 是别的字段，以逗号开头。
fn display(title: &str, more: &str) -> String {
    format!(r#""display":{{"icon":{{"id":"minecraft:diamond"}},"title":"{title}","description":"说明","background":"minecraft:gui/x"{more}}}"#)
}

fn write(g: &CommandGame, id: &str, json: &str) {
    g.write(&format!("data/t/advancement/{id}.json"), json);
}

/// 载入 `t:<名字>` 这几个进度，都要写得对；走一刻，引擎就知道该听什么。
fn game(list: &[(&str, String)]) -> CommandGame {
    let mut g = CommandGame::new();
    for (id, json) in list {
        write(&g, id, json);
    }
    load(&mut g);
    g.tick(1);
    g
}

fn load(g: &mut CommandGame) {
    g.reload();
    assert!(g.commands.failed().is_empty(), "前提：都写得对：{:?}", g.commands.failed());
}

/// `t:<id>` 完成了没有。
fn done(g: &CommandGame, id: &str) -> bool {
    g.commands.advancement_done(&format!("t:{id}")).unwrap_or_else(|| panic!("没有进度 t:{id}"))
}

/// 主栏里这种物品有几个。
fn count(g: &CommandGame, name: &str) -> u32 {
    g.host.items.iter().flatten().filter(|s| s.name() == name).map(|s| s.count as u32).sum()
}

/// 玩家打编号 `id` 的生物一下，要打得着。
fn strike(g: &mut CommandGame, id: u32, damage: f32) {
    let game = &mut g.host.game;
    let i = game.mobs.find(id).expect("没有这只生物");
    assert!(game.mobs.hurt_from(&game.world, i, damage, Cause::PlayerAttack, PLAYER, None, 0.0), "前提：打着了");
}

const FAIL: &str = "commands.execute.conditional.fail";

// ---------------- 读进度文件 ----------------

/// 能力 advancements / 读进度文件 / 载入
#[test]
fn loads_from_data_pack() {
    let mut g = game(&[("a", body(&[("x", NEVER)], "")), ("b", body(&[("x", NEVER)], r#""parent":"t:a""#))]);
    assert!(!done(&g, "a") && !done(&g, "b"));
    assert_eq!(g.ok("advancement grant @s from t:a"), 2, "返回给了几个");
    assert!(done(&g, "a") && done(&g, "b"));
}

/// 能力 advancements / 读进度文件 / 写错的
#[test]
fn malformed_files_are_skipped_with_reasons() {
    let mut g = CommandGame::new();
    write(&g, "no_criteria", r#"{"requirements":[]}"#);
    write(&g, "mismatch", &body(&[("x", NEVER)], r#""requirements":[["y"]]"#));
    write(&g, "bad_trigger", &body(&[("x", r#"{"trigger":"minecraft:nosuch"}"#)], ""));
    write(&g, "no_background", &body(&[("x", NEVER)], r#""display":{"icon":{"id":"minecraft:diamond"},"title":"a","description":"b"}"#));
    write(&g, "good", &body(&[("x", NEVER)], &display("好", "")));
    g.reload();

    let ours: Vec<&str> = g.commands.advancements().into_iter().filter(|id| id.starts_with("t:")).collect();
    assert_eq!(ours, ["t:good"]);
    let failed = g.commands.failed();
    assert_eq!(failed.len(), 4, "{failed:?}");
    // 说法照原版的编解码器
    for (id, why) in [
        ("t:no_criteria", "No key criteria"),
        ("t:mismatch", "Advancement completion requirements did not exactly match specified criteria. Missing: [x]. Unknown: [y]"),
        ("t:bad_trigger", "minecraft:nosuch"),
        ("t:no_background", "Visible advancement roots must have background"),
    ] {
        let (_, got) = failed.iter().find(|f| f.0.contains(id)).unwrap_or_else(|| panic!("{id} 不在写错的里面：{failed:?}"));
        assert!(got.contains(why), "{id} 的原因是 {got:?}");
        assert_eq!(g.commands.advancement_done(id), None, "{id}");
    }
}

/// 能力 advancements / 读进度文件 / 父进度不存在
#[test]
fn missing_parent_is_alone() {
    let mut g = game(&[("b", body(&[("x", NEVER)], r#""parent":"t:nosuch""#)), ("c", body(&[("x", NEVER)], r#""parent":"t:b""#))]);
    assert!(!done(&g, "b"));
    assert_eq!(g.feedback("advancement grant @s through t:b"), [format!("commands.advancement.grant.one.to.one.success(t:b, {PLAYER_NAME})")]);
    assert!(done(&g, "b"));
    assert!(!done(&g, "c"), "不在树里的没有子进度");
}

/// 能力 advancements / 读进度文件（后面的包盖掉前面的）
#[test]
fn later_pack_wins() {
    let mut g = CommandGame::new();
    write(&g, "a", &body(&[("x", NEVER)], ""));
    g.write_pack("zz", "data/t/advancement/a.json", &body(&[("y", NEVER)], ""));
    load(&mut g);
    assert_eq!(g.fail("advancement grant @s only t:a x"), "commands.advancement.criterionNotFound");
    assert!(!done(&g, "a"));
    g.ok("advancement grant @s only t:a y");
    assert!(done(&g, "a"));
}

// ---------------- 进度的条件 ----------------

/// 能力 advancements / 进度的条件 / 几组要求
#[test]
fn requirement_groups() {
    let (a, b, c) = (has("dirt"), has("stick"), has("diamond"));
    let mut g = game(&[("a", body(&[("a", &a), ("b", &b), ("c", &c)], r#""requirements":[["a","b"],["c"]]"#))]);
    assert!(g.commands.advancement_criteria("t:a").is_empty());
    g.ok("give @s stick");
    g.tick(1);
    assert_eq!(g.commands.advancement_criteria("t:a"), ["b"]);
    assert!(!done(&g, "a"));
    g.ok("give @s diamond");
    g.tick(1);
    assert_eq!(g.commands.advancement_criteria("t:a"), ["b", "c"], "a 一直没有达成");
    assert!(done(&g, "a"));
}

/// 能力 advancements / 进度的条件 / 收回以后再来
#[test]
fn revoked_in_reward_fires_again() {
    let mut g = CommandGame::new();
    write(&g, "a", &body(&[("x", EVERY_TICK)], r#""rewards":{"function":"t:f"}"#));
    g.write_function("t:f", "advancement revoke @s only t:a\nscoreboard players add @s n 1");
    load(&mut g);
    g.ok("scoreboard objectives add n dummy");
    assert_eq!(g.score(PLAYER_NAME, "n"), None);
    g.tick(5);
    assert_eq!(g.score(PLAYER_NAME, "n"), Some(5));
    assert!(!done(&g, "a"), "收回了");
}

/// 能力 advancements / 进度的条件（达成过的不再触发）
#[test]
fn achieved_does_not_fire_again() {
    let mut g = CommandGame::new();
    write(&g, "a", &body(&[("x", EVERY_TICK)], r#""rewards":{"function":"t:f"}"#));
    g.write_function("t:f", "scoreboard players add @s n 1");
    load(&mut g);
    g.ok("scoreboard objectives add n dummy");
    assert!(!done(&g, "a"));
    g.tick(5);
    assert!(done(&g, "a"));
    assert_eq!(g.score(PLAYER_NAME, "n"), Some(1));
}

// ---------------- 起作用的触发器 ----------------

/// 能力 advancements / 起作用的触发器 / 物品栏
#[test]
fn inventory_changed_one_item() {
    let mut g = game(&[("a", body(&[("x", &has("diamond"))], ""))]);
    g.ok("give @s dirt");
    g.tick(1);
    assert!(!done(&g, "a"), "泥土不算");
    g.ok("give @s diamond");
    assert!(!done(&g, "a"), "下一刻才判断");
    g.tick(1);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器 / 物品栏里要有几样
#[test]
fn inventory_changed_several_items() {
    let both = on("inventory_changed", r#"{"items":[{"items":"minecraft:diamond"},{"items":"minecraft:stick"}]}"#);
    let mut g = game(&[("a", body(&[("x", &both)], ""))]);
    g.ok("give @s stick");
    g.tick(1);
    assert!(!done(&g, "a"), "只有木棍");
    g.ok("give @s diamond");
    g.tick(1);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器 / 打死生物
#[test]
fn player_killed_entity() {
    let pig = on("player_killed_entity", r#"{"entity":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:pig"}}}"#);
    let mut g = game(&[("a", body(&[("x", &pig)], ""))]);
    let cow = g.mob(Kind::Cow, DVec3::new(3.5, 64.0, 0.5));
    // 刚挨过打的有无敌时间，打伤、打死各用一只
    let [hurt, pig] = [-3.5, -5.5].map(|x| g.mob(Kind::Pig, DVec3::new(x, 64.0, 0.5)));
    strike(&mut g, cow, 1000.0);
    g.tick(1);
    assert!(!done(&g, "a"), "牛不算");
    strike(&mut g, hurt, 1.0);
    g.tick(1);
    assert!(!done(&g, "a"), "没打死不算");
    strike(&mut g, pig, 1000.0);
    g.tick(1);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器 / 走进方块
#[test]
fn enter_block() {
    let mut g = game(&[("a", body(&[("x", &on("enter_block", r#"{"blocks":"minecraft:water"}"#))], ""))]);
    g.host.game.world.set(IVec3::new(5, 64, 0), block("water"));
    g.tick(1);
    assert!(!done(&g, "a"), "还没走进去");
    g.host.game.player.pos = DVec3::new(5.5, 64.0, 0.5);
    g.tick(1);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器 / 引擎没有的事
#[test]
fn absent_system_loads_but_never_fires() {
    let mut g = game(&[("a", body(&[("x", &on("villager_trade", r#"{"item":{"items":"minecraft:emerald"}}"#))], ""))]);
    g.ok("give @s emerald");
    g.tick(40);
    assert!(!done(&g, "a"));
    assert_eq!(g.ok("advancement grant @s only t:a"), 1);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器（位置：每 20 刻看一次）
#[test]
fn location() {
    let high = on("location", r#"{"player":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:location":{"position":{"y":{"min":100}}}}}}"#);
    let mut g = game(&[("a", body(&[("x", &high)], ""))]);
    g.tick(40);
    assert!(!done(&g, "a"), "站得低");
    g.host.game.player.pos.y = 120.0;
    g.tick(20);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器（学会配方）
#[test]
fn recipe_unlocked() {
    let mut g = game(&[("a", body(&[("x", &on("recipe_unlocked", r#"{"recipes":"minecraft:stick"}"#))], ""))]);
    g.ok("recipe give @s oak_planks");
    g.tick(1);
    assert!(!done(&g, "a"), "别的配方不算");
    g.ok("recipe give @s stick");
    g.tick(1);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器（打伤生物）
#[test]
fn player_hurt_entity() {
    let hard = on("player_hurt_entity", r#"{"damage":{"dealt":{"min":3}},"entity":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:pig"}}}"#);
    let mut g = game(&[("a", body(&[("x", &hard)], ""))]);
    let [weak, strong] = [3.5, -3.5].map(|x| g.mob(Kind::Pig, DVec3::new(x, 64.0, 0.5)));
    let cow = g.mob(Kind::Cow, DVec3::new(0.5, 64.0, 5.5));
    strike(&mut g, weak, 1.0);
    strike(&mut g, cow, 4.0);
    g.tick(1);
    assert!(!done(&g, "a"), "打猪打得太轻、打重了的是牛");
    strike(&mut g, strong, 4.0);
    assert!(g.host.game.mobs.get(strong).is_some_and(|m| m.alive()), "前提：没打死");
    g.tick(1);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器（被生物打死）
#[test]
fn entity_killed_player() {
    let by = |kind: &str| on("entity_killed_player", &format!(r#"{{"entity":{{"type":"minecraft:entity_properties","entity":"this","predicate":{{"minecraft:entity_type":"minecraft:{kind}"}}}}}}"#));
    let mut g = game(&[("wolf", body(&[("x", &by("wolf"))], "")), ("pig", body(&[("x", &by("pig"))], ""))]);
    g.mob(Kind::Wolf, DVec3::new(1.5, 64.0, 0.5));
    g.mob(Kind::Pig, DVec3::new(0.5, 64.0, 1.0));
    assert!(g.host.game.hurt_player(Cause::Mob(Kind::Wolf), 1.0));
    g.tick(2);
    assert!(!done(&g, "wolf"), "只受了伤");
    g.host.game.player.vitals.cooldown = 0;
    assert!(g.host.game.hurt_player(Cause::Mob(Kind::Wolf), 1000.0));
    assert!(!g.host.game.player.alive(), "前提：死了");
    // 这一刻分发受伤，下一刻开头判断
    g.tick(2);
    assert!(done(&g, "wolf"));
    assert!(!done(&g, "pig"));
}

/// 能力 advancements / 起作用的触发器（药水效果变了）
#[test]
fn effects_changed() {
    let fast = on("effects_changed", r#"{"effects":{"minecraft:speed":{"amplifier":{"min":1}}}}"#);
    let mut g = game(&[("a", body(&[("x", &fast)], ""))]);
    g.ok("effect give @s speed 30 0");
    g.tick(1);
    assert!(!done(&g, "a"), "一级不够");
    g.ok("effect give @s speed 30 1");
    g.tick(1);
    assert!(done(&g, "a"));
}

/// 从高 `height` 的地方掉到地上，每刻身体走一步。
fn fall(g: &mut CommandGame, height: f64) {
    let p = &mut g.host.game.player;
    (p.flying, p.on_ground, p.delta) = (false, false, DVec3::ZERO);
    p.pos.y = 64.0 + height;
    for _ in 0..100 {
        g.host.game.walk(Keys::default(), 1);
        g.tick(1);
    }
    let p = &g.host.game.player;
    assert!(p.on_ground && p.pos.y == 64.0 && p.alive(), "前提：活着落到了地上，现在在 {}", p.pos);
}

/// 能力 advancements / 起作用的触发器（摔落）
#[test]
fn fall_from_height() {
    let mut g = game(&[("a", body(&[("x", &on("fall_from_height", r#"{"distance":{"y":{"min":5}}}"#))], ""))]);
    fall(&mut g, 3.0);
    assert!(!done(&g, "a"), "三格不够高");
    fall(&mut g, 8.0);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器（耐久变了）
#[test]
fn item_durability_changed() {
    // 还剩多少；差是“磨损前的磨损 - 磨损后的磨损”，所以是负的（`ItemDurabilityTrigger.matches`）
    let worn = on("item_durability_changed", r#"{"item":{"items":"minecraft:iron_pickaxe"},"durability":{"max":248},"delta":{"max":-2}}"#);
    let mut g = game(&[("a", body(&[("x", &worn)], ""))]);
    g.ok("give @s iron_pickaxe");
    g.tick(1);
    let wear = |g: &mut CommandGame, n: u32| {
        let s = g.host.items[0].clone().expect("前提：手里有镐子");
        g.host.items[0] = Some(Stack { damage: s.damage + n as u16, ..s });
    };
    wear(&mut g, 1);
    g.tick(1);
    assert!(!done(&g, "a"), "还剩 249，一次磨了 1");
    wear(&mut g, 1);
    g.tick(1);
    assert!(!done(&g, "a"), "还剩 248，一次只磨了 1");
    wear(&mut g, 2);
    g.tick(1);
    assert!(done(&g, "a"), "还剩 246，一次磨了 2");
}

/// 能力 advancements / 起作用的触发器（驯服）
#[test]
fn tame_animal() {
    let of = |kind: &str| on("tame_animal", &format!(r#"{{"entity":{{"type":"minecraft:entity_properties","entity":"this","predicate":{{"minecraft:entity_type":"minecraft:{kind}"}}}}}}"#));
    let mut g = game(&[("wolf", body(&[("x", &of("wolf"))], "")), ("cat", body(&[("x", &of("cat"))], ""))]);
    let id = g.mob(Kind::Wolf, DVec3::new(2.5, 64.0, 0.5));
    // 每根骨头三分之一的机会
    for n in 0.. {
        assert!(n < 200, "喂了 200 根骨头还没驯服");
        assert!(!done(&g, "wolf"), "还没驯服");
        let game = &mut g.host.game;
        let env = game.env();
        let i = game.mobs.find(id).expect("前提：狼还在");
        game.mobs.interact(i, Some("bone"), &env, &|p| sim::level::View::block(&game.world, p));
        let tame = game.mobs.list[i].has(flag::TAME);
        g.tick(1);
        if tame {
            break;
        }
    }
    assert!(done(&g, "wolf"));
    assert!(!done(&g, "cat"));
}

/// 能力 advancements / 起作用的触发器（繁殖）
#[test]
fn bred_animals() {
    let child = |kind: &str| on("bred_animals", &format!(r#"{{"child":{{"type":"minecraft:entity_properties","entity":"this","predicate":{{"minecraft:entity_type":"minecraft:{kind}","minecraft:flags":{{"is_baby":true}}}}}}}}"#));
    let mut g = game(&[("cow", body(&[("x", &child("cow"))], "")), ("pig", body(&[("x", &child("pig"))], ""))]);
    for x in [3.0, 4.5] {
        let id = g.mob(Kind::Cow, DVec3::new(x, 64.0, 3.5));
        let i = g.host.game.mobs.find(id).expect("前提：牛在");
        g.host.game.mobs.list[i].love = 600;
    }
    for n in 0.. {
        assert!(n < 400, "400 刻还没生");
        assert!(!done(&g, "cow"), "还没生");
        g.host.game.mob_ticks(1);
        let born = g.host.game.mobs.list.iter().any(|m| m.kind == Kind::Cow && m.baby());
        g.tick(1);
        if born {
            break;
        }
    }
    assert!(done(&g, "cow"));
    assert!(!done(&g, "pig"));
}

/// 能力 advancements / 起作用的触发器（打开战利品箱）
#[test]
fn player_generates_container_loot() {
    let mut g = CommandGame::new();
    write(&g, "a", &body(&[("x", &on("player_generates_container_loot", r#"{"loot_tables":"t:chest"}"#))], ""));
    for t in ["chest", "other"] {
        g.write(&format!("data/t/loot_table/{t}.json"), r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stone"}]}]}"#);
    }
    load(&mut g);
    g.tick(1);
    for (x, t) in [(2, "other"), (4, "chest")] {
        g.ok(&format!(r#"setblock {x} 70 2 chest{{LootTable:"t:{t}"}}"#));
    }
    g.tick(1);
    assert!(!done(&g, "a"), "还没打开");
    g.commands.unpack_loot(&mut g.host, IVec3::new(2, 70, 2));
    g.tick(1);
    assert!(!done(&g, "a"), "打开的是别的表");
    g.commands.unpack_loot(&mut g.host, IVec3::new(4, 70, 2));
    g.tick(1);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 起作用的触发器（上床、骑上）
#[test]
fn slept_and_rode() {
    let mut g = game(&[("bed", body(&[("x", &on("slept_in_bed", "{}"))], "")), ("ride", body(&[("x", &on("started_riding", "{}"))], ""))]);
    g.tick(1);
    assert!(!done(&g, "bed") && !done(&g, "ride"));
    g.host.game.player.vitals.asleep = true;
    g.tick(1);
    assert!(done(&g, "bed") && !done(&g, "ride"));
    g.host.game.player.vitals.asleep = false;
    let pig = g.mob(Kind::Pig, DVec3::new(0.5, 64.0, 0.5));
    g.host.riding = Some(pig);
    g.tick(1);
    assert!(done(&g, "ride"));
}

// ---------------- 完成时 ----------------

const GEMS: &str = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:diamond","modifier":{"type":"minecraft:set_count","count":3}}]}]}"#;

/// 进度 `t:a` 只能由命令给；奖励是 3 个钻石、配方 `stick`、函数（计分 `n` 加 1，`d` 记下那时身上有几个钻石）。
fn rewarding() -> CommandGame {
    let mut g = CommandGame::new();
    write(&g, "a", &body(&[("x", NEVER)], r#""rewards":{"loot":["t:gems"],"recipes":["minecraft:stick"],"function":"t:f"}"#));
    g.write("data/t/loot_table/gems.json", GEMS);
    g.write_function("t:f", "scoreboard players add @s n 1\nexecute store result score @s d run clear @s diamond 0");
    load(&mut g);
    g.ok("scoreboard objectives add n dummy");
    g.ok("scoreboard objectives add d dummy");
    g.tick(1);
    g
}

/// 能力 advancements / 完成时 / 奖励
#[test]
fn rewards() {
    let mut g = rewarding();
    assert_eq!((count(&g, "diamond"), g.commands.knows_recipe("minecraft:stick"), g.score(PLAYER_NAME, "n")), (0, false, None));
    // 函数不回话：只有命令自己的反馈
    assert_eq!(g.feedback("advancement grant @s only t:a"), [format!("commands.advancement.grant.one.to.one.success(t:a, {PLAYER_NAME})")]);
    assert_eq!(count(&g, "diamond"), 3);
    assert!(g.commands.knows_recipe("minecraft:stick"));
    assert_eq!(g.score(PLAYER_NAME, "n"), Some(1), "函数里的 @s 是玩家");
    assert_eq!(g.score(PLAYER_NAME, "d"), Some(3), "先给东西再跑函数");
}

/// 能力 advancements / 完成时（放不下的掉在脚下）
#[test]
fn rewards_that_do_not_fit_are_dropped() {
    let mut g = rewarding();
    g.host.items = std::array::from_fn::<_, 36, _>(|_| Stack::named("dirt", 64));
    let dropped = |g: &mut CommandGame| {
        let list = g.events();
        list.iter().filter_map(|e| if let Event::Throw { stack, .. } = e { Some((stack.name(), stack.count)) } else { None }).collect::<Vec<_>>()
    };
    assert_eq!(dropped(&mut g), []);
    g.ok("advancement grant @s only t:a");
    assert_eq!(dropped(&mut g), [("diamond", 3)]);
    assert_eq!(count(&g, "diamond"), 0);
}

/// 能力 advancements / 完成时 / 只给一次
#[test]
fn rewards_only_once() {
    let mut g = rewarding();
    g.ok("advancement grant @s only t:a");
    assert_eq!(count(&g, "diamond"), 3);
    assert_eq!(g.fail("advancement grant @s only t:a"), "commands.advancement.grant.one.to.one.failure");
    g.tick(5);
    assert_eq!((count(&g, "diamond"), g.score(PLAYER_NAME, "n")), (3, Some(1)));
}

/// 能力 advancements / 完成时 / 聊天栏
#[test]
fn announced_in_chat() {
    let mut g = game(&[
        ("a", body(&[("x", NEVER)], &display("甲", r#","frame":"challenge""#))),
        ("b", body(&[("x", NEVER)], &display("乙", ""))),
        ("quiet", body(&[("x", NEVER)], &display("丙", r#","announce_to_chat":false"#))),
        ("plain", body(&[("x", NEVER)], "")),
    ]);
    let chat = |g: &CommandGame| g.host.chat.iter().map(|c| c.0.clone()).collect::<Vec<_>>();
    // 关掉 announce_to_chat 的、没有画面的不说
    g.ok("advancement grant @s only t:quiet");
    g.ok("advancement grant @s only t:plain");
    g.tick(1);
    assert_eq!(chat(&g), Vec::<String>::new());
    g.ok("advancement grant @s only t:a");
    let want = [format!("chat.type.advancement.challenge({PLAYER_NAME}, [甲])")];
    assert_eq!(chat(&g), want);

    g.ok("gamerule show_advancement_messages false");
    g.ok("advancement grant @s only t:b");
    g.tick(1);
    assert!(done(&g, "b"));
    assert_eq!(chat(&g), want, "规则关了就不说");
}

/// 能力 advancements / 完成时 / 右上角的提示（只查内容，画面在客户端）
#[test]
fn toast_content() {
    let mut g = game(&[
        ("a", body(&[("x", &has("dirt"))], &display("甲", r#","frame":"goal""#))),
        ("quiet", body(&[("x", &has("dirt"))], &display("乙", r#","show_toast":false"#))),
        ("plain", body(&[("x", &has("dirt"))], "")),
    ]);
    assert_eq!(g.commands.take_toasts(), []);
    g.ok("give @s dirt");
    g.tick(1);
    assert!(done(&g, "a") && done(&g, "quiet") && done(&g, "plain"));
    let toasts = g.commands.take_toasts();
    let titles: Vec<String> = toasts.iter().map(|t| t.title.render(&|key, _| key.to_string())).collect();
    let seen: Vec<_> = toasts.iter().zip(&titles).map(|(t, title)| (t.icon.clone().map(|s| (s.name(), s.count)), title.as_str(), t.frame)).collect();
    assert_eq!(seen, [(Some(("diamond", 1)), "甲", Frame::Goal)]);
    g.tick(1);
    assert_eq!(g.commands.take_toasts(), [], "只弹一次");
}

// ---------------- 进度的存档 ----------------

/// 能力 advancements / 进度的存档 / 存和读
#[test]
fn saved_and_restored() {
    let mut g = CommandGame::new();
    write(&g, "a", &body(&[("x", &has("dirt")), ("y", &has("diamond"))], r#""rewards":{"function":"t:fa"}"#));
    let title = display("乙", "");
    write(&g, "b", &body(&[("x", &has("dirt"))], &format!(r#"{title},"rewards":{{"function":"t:fb"}}"#)));
    g.write_function("t:fa", "scoreboard players add a n 1");
    g.write_function("t:fb", "scoreboard players add b n 1");
    load(&mut g);
    g.ok("scoreboard objectives add n dummy");
    g.ok("give @s dirt");
    g.tick(1);
    assert_eq!(g.commands.advancement_criteria("t:a"), ["x"]);
    assert_eq!((done(&g, "a"), done(&g, "b"), g.score("b", "n")), (false, true, Some(1)));

    g.save_and_load();
    assert_eq!(g.commands.advancement_criteria("t:a"), ["x"], "读回来还是达成的");
    assert_eq!((done(&g, "a"), done(&g, "b")), (false, true));
    g.tick(2);
    assert_eq!(g.score("b", "n"), Some(1), "给过的奖励不再给");
    assert_eq!(g.commands.take_toasts(), [], "读档不弹提示");
    assert!(!done(&g, "a"));
    g.ok("give @s diamond");
    g.tick(1);
    assert!(done(&g, "a"));
    assert_eq!((g.score("a", "n"), g.score("b", "n")), (Some(1), Some(1)));
}

/// 能力 advancements / 进度的存档 / 重载
#[test]
fn reload_recomputes() {
    let mut g = game(&[("a", body(&[("x", NEVER)], ""))]);
    g.ok("advancement grant @s only t:a");
    assert!(done(&g, "a"));
    write(&g, "a", &body(&[("x", NEVER), ("y", &has("dirt"))], ""));
    load(&mut g);
    assert!(!done(&g, "a"));
    assert_eq!(g.commands.advancement_criteria("t:a"), ["x"]);
    // 新加的那条接着听
    g.tick(1);
    g.ok("give @s dirt");
    g.tick(1);
    assert!(done(&g, "a"));
}

/// 能力 advancements / 进度的存档（文件没有了的不算完成，回来以后还在）
#[test]
fn progress_survives_a_missing_file() {
    let mut g = game(&[("a", body(&[("x", NEVER)], ""))]);
    let line = "execute if entity @a[advancements={t:a=true}]";
    assert_eq!(g.fail(line), FAIL);
    g.ok("advancement grant @s only t:a");
    assert_eq!(g.ok(line), 1);
    g.ok(r#"datapack disable "file/test""#);
    assert_eq!(g.commands.advancement_done("t:a"), None, "前提：文件没有了");
    assert_eq!(g.fail(line), FAIL);
    g.save_and_load();
    g.ok(r#"datapack enable "file/test""#);
    assert!(done(&g, "a"));
    assert_eq!(g.ok(line), 1);
}

// ---------------- advancement 命令 ----------------

/// 能力 advancements / advancement 命令 / 给和收
#[test]
fn grant_and_revoke() {
    let mut g = game(&[("a", body(&[("x", NEVER)], ""))]);
    assert!(!done(&g, "a"));
    assert_eq!(g.feedback("advancement grant @s only t:a"), [format!("commands.advancement.grant.one.to.one.success(t:a, {PLAYER_NAME})")]);
    assert!(done(&g, "a"));
    assert_eq!(g.feedback("advancement revoke @s only t:a"), [format!("commands.advancement.revoke.one.to.one.success(t:a, {PLAYER_NAME})")]);
    assert!(!done(&g, "a"));
}

/// 能力 advancements / advancement 命令（2 级权限）
#[test]
fn needs_permission_level_two() {
    let mut g = game(&[("a", body(&[("x", NEVER)], ""))]);
    let line = "advancement grant @s only t:a";
    assert!(g.run_as(PermissionLevel::Moderators, line).error.is_some());
    assert!(!done(&g, "a"));
    assert!(g.run_as(PermissionLevel::Gamemasters, line).error.is_none());
    assert!(done(&g, "a"));
}

/// 能力 advancements / advancement 命令 / 一条条件
#[test]
fn single_criterion() {
    let mut g = game(&[("a", body(&[("x", NEVER), ("y", NEVER)], ""))]);
    let line = "advancement grant @s only t:a x";
    assert_eq!(g.feedback(line), [format!("commands.advancement.grant.criterion.to.one.success(x, t:a, {PLAYER_NAME})")]);
    assert_eq!(g.commands.advancement_criteria("t:a"), ["x"]);
    assert!(!done(&g, "a"));
    assert_eq!(g.fail(line), "commands.advancement.grant.criterion.to.one.failure");
    let e = g.run("advancement grant @s only t:a z").error.expect("没有这条条件");
    assert_eq!((e.key(), e.args()), (Some("commands.advancement.criterionNotFound"), &["t:a".to_string(), "z".to_string()][..]));
    // 收回一条
    assert_eq!(g.feedback("advancement revoke @s only t:a x"), [format!("commands.advancement.revoke.criterion.to.one.success(x, t:a, {PLAYER_NAME})")]);
    assert!(g.commands.advancement_criteria("t:a").is_empty());
    assert_eq!(g.fail("advancement revoke @s only t:a x"), "commands.advancement.revoke.criterion.to.one.failure");
}

/// 能力 advancements / advancement 命令 / 一条线
#[test]
fn lines_of_the_tree() {
    let child = |p: &str| body(&[("x", NEVER)], &format!(r#""parent":"t:{p}""#));
    let mut g = game(&[("a", body(&[("x", NEVER)], "")), ("b", child("a")), ("c", child("b")), ("d", child("b"))]);
    let all = |g: &CommandGame| ["a", "b", "c", "d"].map(|id| done(g, id));
    assert_eq!(all(&g), [false; 4]);
    assert_eq!(g.feedback("advancement grant @s until t:b"), [format!("commands.advancement.grant.many.to.one.success(2, {PLAYER_NAME})")]);
    assert_eq!(all(&g), [true, true, false, false]);
    let through = g.ok("advancement grant @s through t:b");
    assert_eq!(all(&g), [true; 4]);
    // `from` 不带祖先；返回收回了几个（`AdvancementCommands.Action.perform` 的 `count`）
    assert_eq!(g.ok("advancement revoke @s from t:b"), 3);
    assert_eq!(all(&g), [true, false, false, false]);
    assert_eq!(through, 2, "新给了 c、d 两个");
}

/// 能力 advancements / advancement 命令 / 没有可做的
#[test]
fn nothing_to_do() {
    let mut g = game(&[("a", body(&[("x", NEVER)], "")), ("b", body(&[("x", NEVER)], ""))]);
    assert_eq!(g.fail("advancement revoke @s everything"), "commands.advancement.revoke.many.to.one.failure");
    let e = g.run("advancement grant @s only t:nosuch").error.expect("没有这个进度");
    assert_eq!((e.key(), e.args()), (Some("advancement.advancementNotFound"), &["t:nosuch".to_string()][..]));
    // 对照：有得做
    assert!(!done(&g, "a") && !done(&g, "b"));
    assert_eq!(g.ok("advancement grant @s everything"), 2);
    assert!(done(&g, "a") && done(&g, "b"));
    assert_eq!(g.ok("advancement revoke @s everything"), 2);
    assert!(!done(&g, "a") && !done(&g, "b"));
}

// ---------------- 按进度选玩家 ----------------

/// 能力 advancements / 按进度选玩家 / 选择器
#[test]
fn selector() {
    let mut g = game(&[("a", body(&[("x", NEVER)], "")), ("b", body(&[("x", NEVER)], ""))]);
    let line = "execute if entity @a[advancements={t:a=true,t:b=false}]";
    assert_eq!(g.fail(line), FAIL, "还没完成");
    g.ok("advancement grant @s only t:a");
    assert_eq!(g.ok(line), 1);
    assert_eq!(g.fail("execute if entity @a[advancements={t:b=true}]"), FAIL);
    assert_eq!(g.fail("execute if entity @a[advancements={t:nosuch=false}]"), FAIL);
}

/// 能力 advancements / 按进度选玩家 / 选择器里的条件
#[test]
fn selector_with_criteria() {
    let mut g = game(&[("a", body(&[("x", NEVER), ("y", NEVER)], ""))]);
    let line = "execute if entity @a[advancements={t:a={x=true,y=false}}]";
    assert_eq!(g.fail(line), FAIL, "x 还没达成");
    g.ok("advancement grant @s only t:a x");
    assert_eq!(g.ok(line), 1);
    g.ok("advancement grant @s only t:a y");
    assert_eq!(g.fail(line), FAIL, "y 也达成了");
}

/// 能力 advancements / 按进度选玩家 / 谓词
#[test]
fn player_predicate() {
    let mut g = CommandGame::new();
    write(&g, "a", &body(&[("x", NEVER), ("y", NEVER)], ""));
    for (name, want) in [("whole", "true"), ("part", r#"{"x":true,"y":false}"#)] {
        g.write(
            &format!("data/t/predicate/{name}.json"),
            &format!(r#"{{"type":"minecraft:entity_properties","entity":"this","predicate":{{"minecraft:type_specific/player":{{"advancements":{{"t:a":{want}}}}}}}}}"#),
        );
    }
    load(&mut g);
    let (whole, part) = ("execute if predicate t:whole", "execute if predicate t:part");
    assert_eq!((g.fail(whole), g.fail(part)), (FAIL.to_string(), FAIL.to_string()));
    g.ok("advancement grant @s only t:a x");
    assert_eq!((g.fail(whole), g.ok(part)), (FAIL.to_string(), 1));
    g.ok("advancement grant @s only t:a y");
    assert_eq!((g.ok(whole), g.fail(part)), (1, FAIL.to_string()));
}

/// 选择器的 `predicate=`（和进度的一起做的）：有、反过来写；没有这个谓词时两种写法都选不到。
#[test]
fn selector_predicate() {
    let mut g = CommandGame::new();
    g.write("data/t/predicate/pig.json", r#"{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:pig"}}"#);
    load(&mut g);
    assert_eq!(g.fail("execute if entity @e[predicate=t:pig]"), FAIL, "还没有猪");
    g.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    g.mob(Kind::Cow, DVec3::new(-3.5, 64.0, 0.5));
    assert_eq!(g.ok("execute if entity @e[predicate=t:pig]"), 1);
    assert_eq!(g.ok("execute if entity @e[predicate=!t:pig]"), 2, "玩家和牛");
    assert_eq!(g.fail("execute if entity @e[predicate=t:nosuch]"), FAIL);
    assert_eq!(g.fail("execute if entity @e[predicate=!t:nosuch]"), FAIL);
}
