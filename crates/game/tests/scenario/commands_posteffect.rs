//! 场景测试：`/posteffect` 和玩家身上的后处理效果怎么存（openspec 变更 commands-display，
//! `specs/commands-display/spec.md`「后处理效果命令」里命令的部分、「状态随存档」里效果的部分）。画面在 `gfx` 测。
//!
//! 命令都从 `Game::command` 发，外面套一层 `execute store`，成没成、返回几从记分板读；反馈用假翻译，得到 `键(参数, 参数)`。
//! 期望值照原版 26.3 的 `PostEffectCommand`、`ServerPlayer`（`addPostEffect` 等）、`PlayerList.respawn`。

use game::access::EditWorld;
use game::command::{RED, WHITE};
use game::{Game, NoHost};
use glam::DVec3;
use sim::Blocks;
use sim::commands::Commands;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::player::GameMode;
use sim::vitals::Cause;
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

// ---------------- 世界、游戏和命令 ----------------

/// y < 64 是石头。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 生存玩家站在平地上，允许命令，身上没有效果。
fn start() -> (Game, Flat) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    (g.player.on_ground, g.spawned, g.allow_commands) = (true, true, true);
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    g.cmd.engine = Commands::new(None, &g.lv.hooks);
    let mut w = Flat::default();
    plain(&mut g, &mut w, "scoreboard objectives add t dummy");
    (g, w)
}

/// 假翻译：`键(参数, 参数)`，没有参数时只有键。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { key.to_string() } else { format!("{key}({})", args.join(", ")) }
}

/// 发一行准备用的命令，要成功。
fn plain(g: &mut Game, w: &mut Flat, line: &str) {
    let lines = g.command(&format!("/{line}"), w, &tr);
    assert!(!lines.is_empty() && lines.iter().all(|l| l.1 == WHITE), "{line}：{lines:?}");
}

/// 命令没跑到时记分板上留着的数。
const UNSET: i32 = -777;

/// 发一行命令：(成没成，没跑起来是 None；返回几；反馈)。
fn run(g: &mut Game, w: &mut Flat, line: &str) -> (Option<bool>, i32, Vec<(String, u32)>) {
    for holder in ["ok", "value"] {
        plain(g, w, &format!("scoreboard players set {holder} t {UNSET}"));
    }
    let lines = g.command(&format!("/execute store success score ok t store result score value t run {line}"), w, &tr);
    let score = |holder: &str| g.cmd.engine.scoreboard.get(holder, "t").expect("前面设过分数");
    let ok = match score("ok") {
        UNSET => None,
        v => Some(v != 0),
    };
    (ok, score("value"), lines)
}

/// 要成功、只有一行反馈：(返回几, 反馈)。
fn ok(g: &mut Game, w: &mut Flat, line: &str) -> (i32, String) {
    let (done, value, lines) = run(g, w, line);
    assert_eq!(done, Some(true), "{line} 应成功：{lines:?}");
    let [(text, WHITE)] = &lines[..] else { panic!("{line} 应只有一行白字：{lines:?}") };
    (value, text.clone())
}

/// 要执行时报错、只有一行反馈：报的什么。
fn fail(g: &mut Game, w: &mut Flat, line: &str) -> String {
    let (done, value, lines) = run(g, w, line);
    assert_eq!((done, value), (Some(false), 0), "{line} 应报错：{lines:?}");
    let [(text, RED)] = &lines[..] else { panic!("{line} 应只有一行红字：{lines:?}") };
    text.clone()
}

/// 要解析就不过：报的什么（不带参数）。
fn bad(g: &mut Game, w: &mut Flat, line: &str) -> String {
    let (done, value, lines) = run(g, w, line);
    assert_eq!((done, value), (None, UNSET), "{line} 应解析不过：{lines:?}");
    assert_eq!(lines[0].1, RED, "{line}：{lines:?}");
    lines[0].0.split('(').next().unwrap().to_string()
}

/// 玩家身上的效果，按次序。
fn effects(g: &Game) -> Vec<&str> {
    g.cmd.engine.post_effects().iter().map(String::as_str).collect()
}

/// 依次加上这些。
fn add(g: &mut Game, w: &mut Flat, list: &[&str]) {
    for id in list {
        assert_eq!(ok(g, w, &format!("posteffect add @s {id}")).0, 1, "{id}");
    }
}

/// 三个效果，次序不是字母序。
const THREE: [&str; 3] = ["minecraft:spider", "minecraft:blur", "minecraft:invert"];

fn list_of(n: usize, names: &str) -> (i32, String) {
    (n as i32, format!("commands.posteffect.list.success(Player, {n}, {names})"))
}

// ---------------- 命令 ----------------

// commands-display / 后处理效果命令 / 加和查（边界：要 2 级权限）
#[test]
fn needs_gamemaster_level() {
    let (mut g, mut w) = start();
    for line in ["posteffect add @s minecraft:invert", "posteffect list @s", "posteffect remove @s minecraft:invert"] {
        let e = g.execute(line, PermissionLevel::Moderators, &mut w).error.unwrap_or_else(|| panic!("{line} 1 级权限不该能用"));
        assert_eq!(e.key(), Some("command.unknown.command"), "{line}");
        let e = g.execute(line, PermissionLevel::Gamemasters, &mut w).error;
        assert!(e.is_none(), "{line} 2 级权限应能用：{e:?}");
    }
    let e = g.execute("posteffect clear @s", PermissionLevel::Moderators, &mut w).error.expect("clear 1 级权限不该能用");
    assert_eq!(e.key(), Some("command.unknown.command"));
}

// commands-display / 后处理效果命令 / 加和查
#[test]
fn add_and_list() {
    let (mut g, mut w) = start();
    assert_eq!(ok(&mut g, &mut w, "posteffect list @s"), (0, "commands.posteffect.list.empty(Player)".to_string()));
    let added = "commands.posteffect.add.success.single(minecraft:invert, Player)";
    assert_eq!(ok(&mut g, &mut w, "posteffect add @s minecraft:invert"), (1, added.to_string()));
    assert_eq!(effects(&g), ["minecraft:invert"]);
    assert_eq!(ok(&mut g, &mut w, "posteffect list @s"), list_of(1, "minecraft:invert"));
}

// commands-display / 后处理效果命令 / 加和查（几个一起时按加的次序；删了再加排到最后）
#[test]
fn effects_keep_added_order() {
    let (mut g, mut w) = start();
    add(&mut g, &mut w, &THREE);
    assert_eq!(effects(&g), THREE);
    assert_eq!(ok(&mut g, &mut w, "posteffect list @s"), list_of(3, "minecraft:spider, minecraft:blur, minecraft:invert"));
    ok(&mut g, &mut w, "posteffect remove @s minecraft:spider");
    add(&mut g, &mut w, &["minecraft:spider"]);
    assert_eq!(effects(&g), ["minecraft:blur", "minecraft:invert", "minecraft:spider"]);
}

// commands-display / 后处理效果命令 / 重复加
#[test]
fn add_twice_fails() {
    let (mut g, mut w) = start();
    add(&mut g, &mut w, &["minecraft:invert", "minecraft:blur"]);
    // 不写命名空间也是同一个
    for id in ["minecraft:invert", "invert"] {
        assert_eq!(fail(&mut g, &mut w, &format!("posteffect add @s {id}")), "commands.posteffect.add.failed", "{id}");
        assert_eq!(effects(&g), ["minecraft:invert", "minecraft:blur"], "{id}：不该变");
    }
}

// commands-display / 后处理效果命令 / 删和清空
#[test]
fn remove_then_clear() {
    let (mut g, mut w) = start();
    add(&mut g, &mut w, &["minecraft:invert"]);
    let removed = "commands.posteffect.remove.success.single(minecraft:invert, Player)";
    assert_eq!(ok(&mut g, &mut w, "posteffect remove @s minecraft:invert"), (1, removed.to_string()));
    assert!(effects(&g).is_empty());
    assert_eq!(fail(&mut g, &mut w, "posteffect clear @s"), "commands.posteffect.clear.failed");
}

// commands-display / 后处理效果命令 / 删和清空（删没有的报错、别的不动；清空一次全没了，返回的是几个玩家）
#[test]
fn remove_missing_and_clear_all() {
    let (mut g, mut w) = start();
    assert_eq!(fail(&mut g, &mut w, "posteffect remove @s minecraft:invert"), "commands.posteffect.remove.failed");
    add(&mut g, &mut w, &THREE);
    assert_eq!(fail(&mut g, &mut w, "posteffect remove @s minecraft:creeper"), "commands.posteffect.remove.failed");
    assert_eq!(effects(&g), THREE);
    let cleared = "commands.posteffect.clear.success.single(Player)";
    assert_eq!(ok(&mut g, &mut w, "posteffect clear @s"), (1, cleared.to_string()));
    assert!(effects(&g).is_empty());
    assert_eq!(ok(&mut g, &mut w, "posteffect list @s").0, 0);
}

// commands-display / 后处理效果命令 / 加和查（边界：`list` 只要一个玩家，别的要玩家；id 不合法）
#[test]
fn bad_arguments() {
    let (mut g, mut w) = start();
    assert_eq!(bad(&mut g, &mut w, "posteffect list @a"), "argument.player.toomany");
    for line in ["posteffect add @e minecraft:invert", "posteffect remove @e minecraft:invert", "posteffect clear @e"] {
        assert_eq!(bad(&mut g, &mut w, line), "argument.player.entities", "{line}");
    }
    for line in ["posteffect add @a[name=nobody] minecraft:invert", "posteffect clear @a[name=nobody]"] {
        assert_eq!(fail(&mut g, &mut w, line), "argument.entity.notfound.player", "{line}");
    }
    assert_eq!(bad(&mut g, &mut w, "posteffect add @s a:b:c"), "argument.id.invalid");
    assert!(effects(&g).is_empty());
    assert_eq!(ok(&mut g, &mut w, "posteffect add @a minecraft:invert").0, 1);
    assert_eq!(ok(&mut g, &mut w, "posteffect list Player").0, 1);
}

// commands-display / 后处理效果命令 / 重生后还在
#[test]
fn effects_survive_respawn() {
    let (mut g, mut w) = start();
    add(&mut g, &mut w, &THREE);
    g.player.hurt(Cause::Void, 99.0);
    assert!(!g.player.alive(), "前提：玩家死了");
    g.tick(&mut w, &mut NoHost::default());
    assert_eq!(effects(&g), THREE, "死着的时候");
    g.respawn();
    assert!(g.ready(&w) && g.player.alive(), "前提：重生了");
    assert_eq!(effects(&g), THREE, "重生以后");
    g.tick(&mut w, &mut NoHost::default());
    assert_eq!(ok(&mut g, &mut w, "posteffect list @s"), list_of(3, "minecraft:spider, minecraft:blur, minecraft:invert"));
}

// commands-display / 后处理效果命令 / 不认识的效果
#[test]
fn unknown_effect_is_accepted() {
    let (mut g, mut w) = start();
    let added = "commands.posteffect.add.success.single(rmc:none, Player)";
    assert_eq!(ok(&mut g, &mut w, "posteffect add @s rmc:none"), (1, added.to_string()));
    assert_eq!(ok(&mut g, &mut w, "posteffect list @s"), list_of(1, "rmc:none"));
    assert_eq!(ok(&mut g, &mut w, "posteffect remove @s rmc:none").0, 1);
}

// ---------------- 存档 ----------------

/// 引擎的状态存成的文字。
fn saved(g: &Game) -> String {
    g.cmd.engine.save(&[], &[], g.lv.time).to_string()
}

/// 另开一局，读回存的。
fn load(text: &str) -> (Game, Flat) {
    let (mut g, w) = start();
    let v: serde_json::Value = serde_json::from_str(text).expect("存的应是合格的 json");
    g.cmd.engine.restore(&v, &[], &[], g.lv.time);
    (g, w)
}

// commands-display / 状态随存档 / 存了再读
#[test]
fn effects_are_saved_in_order() {
    let (mut g, mut w) = start();
    add(&mut g, &mut w, &THREE);
    add(&mut g, &mut w, &["rmc:none"]);
    let (mut g, mut w) = load(&saved(&g));
    let all = ["minecraft:spider", "minecraft:blur", "minecraft:invert", "rmc:none"];
    assert_eq!(effects(&g), all);
    // 读回来的接着能改
    assert_eq!(fail(&mut g, &mut w, "posteffect add @s minecraft:blur"), "commands.posteffect.add.failed");
    ok(&mut g, &mut w, "posteffect remove @s minecraft:blur");
    let (g, _) = load(&saved(&g));
    assert_eq!(effects(&g), ["minecraft:spider", "minecraft:invert", "rmc:none"]);
}

// commands-display / 状态随存档 / 存了再读（没有时不多写东西；没有这一项的旧存档读出来是空的）
#[test]
fn nothing_is_written_without_effects() {
    let (mut g, mut w) = start();
    let empty = saved(&g);
    add(&mut g, &mut w, &["minecraft:invert"]);
    assert!(saved(&g).contains("minecraft:invert"), "对照：有效果时要写");
    ok(&mut g, &mut w, "posteffect clear @s");
    let keys = |text: &str| -> Vec<String> {
        let v: serde_json::Value = serde_json::from_str(text).expect("存的应是合格的 json");
        v.as_object().expect("存的应是一个对象").keys().cloned().collect()
    };
    assert_eq!(keys(&saved(&g)), keys(&empty), "清空以后和从来没有过一样");
    assert!(!keys(&empty).contains(&"display".to_string()), "没有时不写这一项");
    // 读的时候换掉原来的，不是接着加
    add(&mut g, &mut w, &["minecraft:invert"]);
    let v: serde_json::Value = serde_json::from_str(&empty).expect("存的应是合格的 json");
    g.cmd.engine.restore(&v, &[], &[], 0);
    assert!(effects(&g).is_empty());
}
