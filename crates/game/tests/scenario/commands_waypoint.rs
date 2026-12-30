//! 场景测试：`/waypoint`、定位栏上有哪些点（openspec 变更 commands-display，`specs/commands-display/spec.md` 的「路标命令」
//! 「定位栏」「状态随存档」）。画图的部分不在这里。
//!
//! 命令都从 `Game::command` 发，外面套一层 `execute store`，成没成、返回几从记分板读；反馈用假翻译，得到 `键(参数, 参数)`。
//! 期望值照原版 26.3 的 `WaypointCommand`、`WaypointArgument`、`WaypointTransmitter`、`Waypoint.Icon`、`TrackedWaypoint`、`LocatorBar`。
//! 召唤的猪都带 `NoAI`，除了写明的都不走刻，位置就是召唤的地方。

use game::access::EditWorld;
use game::command::{RED, WHITE};
use game::{Action, Game, NoHost};
use glam::DVec3;
use serde_json::Value;
use sim::Blocks;
use sim::commands::Commands;
use sim::commands::display::{Waypoint, bearing};
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::player::{GameMode, Keys};
use std::cmp::Ordering;
use std::collections::HashMap;
use world::{AIR, BlockId, STONE};

// ---------------- 游戏和命令 ----------------

/// y < 64 是石头，改过的格子记在表里。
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

/// 生存玩家站在 (0.5, 64, 0.5)，朝南（z 变大），什么也没穿，允许命令，没有自然生成的生物。
fn start() -> (Game, Flat) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.player.flying = false;
    g.player.on_ground = true;
    (g.player.y_rot, g.player.x_rot) = (0.0, 0.0);
    g.spawned = true;
    g.allow_commands = true;
    (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
    g.cmd.engine = Commands::new(None, &g.lv.hooks);
    let mut w = Flat::default();
    plain(&mut g, &mut w, "gamerule spawn_mobs false");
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
    let done = match score("ok") {
        UNSET => None,
        v => Some(v != 0),
    };
    (done, score("value"), lines)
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
    assert_eq!(lines[0].1, RED);
    lines[0].0.split('(').next().unwrap().to_string()
}

/// `(返回几, 反馈)`，和 [`ok`] 的结果比。
fn said(n: i32, text: &str) -> (i32, String) {
    (n, text.to_string())
}

// ---------------- 猪和点 ----------------

/// 召唤 NBT 里的一段：信号传这么远。
fn range(n: f64) -> String {
    format!(r#"attributes:[{{id:"minecraft:waypoint_transmit_range",base:{n}}}]"#)
}

/// 在 `at` 召唤一只不动的猪，带标签 `tag` 和 `nbt` 里的键；返回编号。
fn pig(g: &mut Game, w: &mut Flat, at: [f64; 3], tag: &str, nbt: &str) -> u32 {
    let ([x, y, z], comma) = (at, if nbt.is_empty() { "" } else { "," });
    let before = g.mobs.list.len();
    plain(g, w, &format!("summon minecraft:pig {x} {y} {z} {{NoAI:1b,Tags:[\"{tag}\"]{comma}{nbt}}}"));
    assert_eq!(g.mobs.list.len(), before + 1, "前提：多了一只猪");
    let m = g.mobs.list.last().expect("刚召唤了一只");
    assert_eq!(m.pos, DVec3::from(at), "前提：猪在召唤的地方");
    m.id
}

/// 正南 5 格。
const SOUTH: [f64; 3] = [0.5, 64.0, 5.5];

/// 一只在正南 5 格、信号传 100 格的猪，标签是 a。
fn with_pig() -> (Game, Flat, u32) {
    let (mut g, mut w) = start();
    let id = pig(&mut g, &mut w, SOUTH, "a", &range(100.0));
    (g, w, id)
}

/// 选标签是 a 的那一个。
const A: &str = "@e[tag=a,limit=1]";

fn modify(g: &mut Game, w: &mut Flat, tail: &str) -> (i32, String) {
    ok(g, w, &format!("waypoint modify {A} {tail}"))
}

/// 玩家的定位栏上有哪些点。
fn points(g: &Game) -> Vec<Waypoint> {
    g.cmd.engine.waypoints(&g.lv, &g.player, &g.mobs, g.ride)
}

/// 定位栏上哪几只生物。
fn shown(g: &Game) -> Vec<u32> {
    points(g).iter().map(|p| p.mob).collect()
}

/// 正好有一个点：它的颜色和样式。
fn icon(g: &Game) -> (u32, String) {
    let list = points(g);
    let [p] = &list[..] else { panic!("定位栏上应正好有一个点：{list:?}") };
    (p.color, p.style.clone())
}

/// `/waypoint list` 返回几。
fn listed(g: &mut Game, w: &mut Flat) -> i32 {
    ok(g, w, "waypoint list").0
}

/// 从玩家的眼睛看这只生物在哪：偏离正前方几度，画面的上面、里面还是下面。
fn seen_at(g: &Game, id: u32) -> (f64, Ordering) {
    let m = g.mobs.get(id).expect("生物还在");
    let eye = g.player.pos + DVec3::Y * g.player.eye_height_target() as f64;
    bearing(eye, g.player.y_rot, g.player.x_rot, 70.0, m.pos + DVec3::Y * m.height() * 0.85)
}

/// 差不到千分之一度。
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

// ---------------- 路标命令 ----------------

// commands-display / 路标命令 / 权限（2 级）
#[test]
fn waypoint_needs_gamemaster_level() {
    let (mut g, mut w, _) = with_pig();
    // 选择器本身也要 2 级，这里用名字
    for line in ["waypoint list", "waypoint modify Player color red", "waypoint modify Player color reset", "waypoint modify Player style reset"] {
        for level in [PermissionLevel::All, PermissionLevel::Moderators] {
            let e = g.execute(line, level, &mut w).error.unwrap_or_else(|| panic!("{line} 权限不够不该能用"));
            assert_eq!(e.key(), Some("command.unknown.command"), "{line}");
        }
        let e = g.execute(line, PermissionLevel::Gamemasters, &mut w).error;
        assert!(e.is_none(), "{line} 2 级权限应能用：{e:?}");
    }
    g.allow_commands = false;
    let lines = g.command("/waypoint list", &mut w, &tr);
    assert_eq!(lines[0], ("command.unknown.command".to_string(), RED), "不允许作弊的世界里用不了");
}

// commands-display / 路标命令 / 列出
#[test]
fn list_has_only_the_player() {
    let (mut g, mut w) = start();
    assert_eq!(ok(&mut g, &mut w, "waypoint list"), said(1, "commands.waypoint.list.success(1, minecraft:overworld, Player)"));
}

// commands-display / 路标命令 / 列出（玩家蹲着时不发，一个都没有；`ServerPlayer.updatePlayerAttributes`）
#[test]
fn list_is_empty_while_crouching() {
    let (mut g, mut w) = start();
    let mut press = |g: &mut Game, shift: bool| {
        let keys = Keys { shift, ..Default::default() };
        g.act(Action::PlayerInput { keys, aim: None, shift, look: None }, &mut w);
        for _ in 0..5 {
            g.tick(&mut w, &mut NoHost::default());
        }
        ok(g, &mut w, "waypoint list")
    };
    assert_eq!(press(&mut g, true), said(0, "commands.waypoint.list.empty(minecraft:overworld)"));
    assert_eq!(press(&mut g, false).0, 1, "站起来又发了");
}

// commands-display / 路标命令 / 列出（玩家头上戴着雕刻南瓜时不发；`Items.CARVED_PUMPKIN` 的 `Waypoint.addHideAttribute`）
#[test]
fn list_is_empty_while_wearing_a_pumpkin() {
    let (mut g, mut w) = start();
    let pumpkin = Stack::named("carved_pumpkin", 1).expect("前提：有雕刻南瓜");
    // 盔甲的次序是脚、腿、胸、头
    g.inv.armor[3] = Some(pumpkin.clone());
    for _ in 0..2 {
        g.tick(&mut w, &mut NoHost::default());
    }
    assert_eq!(g.inv.armor[3], Some(pumpkin), "前提：南瓜还戴着");
    assert_eq!(ok(&mut g, &mut w, "waypoint list"), said(0, "commands.waypoint.list.empty(minecraft:overworld)"));
}

// commands-display / 路标命令 / 生物发信号
#[test]
fn transmitting_mob_is_listed() {
    let (mut g, mut w) = start();
    pig(&mut g, &mut w, [3.5, 64.0, 3.5], "plain", "");
    assert_eq!(listed(&mut g, &mut w), 1, "没带属性的猪不算");
    assert!(shown(&g).is_empty());
    let id = pig(&mut g, &mut w, SOUTH, "a", &range(100.0));
    let (n, text) = ok(&mut g, &mut w, "waypoint list");
    assert_eq!(n, 2);
    // 原版是 HashSet，次序不定
    let either = ["Player, entity.minecraft.pig", "entity.minecraft.pig, Player"].map(|l| format!("commands.waypoint.list.success(2, minecraft:overworld, {l})"));
    assert!(either.contains(&text), "{text}");
    assert_eq!(shown(&g), [id]);
}

// commands-display / 路标命令 / 生物发信号（属性大于 0 才算：写成 0、被修饰符乘成 0 的不算）
#[test]
fn zero_range_does_not_transmit() {
    let (mut g, mut w) = start();
    pig(&mut g, &mut w, SOUTH, "zero", &range(0.0));
    let hidden = r#"attributes:[{id:"minecraft:waypoint_transmit_range",base:100,modifiers:[{id:"rmc:hide",amount:-1,operation:"add_multiplied_total"}]}]"#;
    pig(&mut g, &mut w, [2.5, 64.0, 5.5], "hidden", hidden);
    assert_eq!((listed(&mut g, &mut w), shown(&g)), (1, Vec::new()));
}

// commands-display / 路标命令 / 改颜色
#[test]
fn modify_color() {
    let (mut g, mut w, _) = with_pig();
    let own = icon(&g);
    assert_eq!(modify(&mut g, &mut w, "color red"), said(0, "commands.waypoint.modify.color(red)"));
    assert_eq!(icon(&g).0, 0xFF_5555, "红色是 TeamColor.RED");
    assert_eq!(modify(&mut g, &mut w, "color hex 12AB34"), said(0, "commands.waypoint.modify.color(12AB34)"));
    assert_eq!(icon(&g).0, 0x12_AB34);
    assert_eq!(modify(&mut g, &mut w, "color reset"), said(0, "commands.waypoint.modify.color.reset"));
    assert_eq!(icon(&g), own, "没有自己的颜色，回到按 UUID 算的");
    // 改成和现在一样的不报错
    assert_eq!(modify(&mut g, &mut w, "color reset").0, 0);
    assert_eq!(modify(&mut g, &mut w, "color black").0, 0);
    assert_eq!(icon(&g).0, 0, "自己写的黑色不换成深灰");
}

// commands-display / 路标命令 / 改颜色（三位的每位写两遍，小写也行；反馈是六位大写）
#[test]
fn modify_color_hex_forms() {
    let (mut g, mut w, _) = with_pig();
    for (hex, rgb, shown) in [("F0a", 0xFF_00AA, "FF00AA"), ("00000f", 0x00_000F, "00000F"), ("000", 0, "000000")] {
        assert_eq!(modify(&mut g, &mut w, &format!("color hex {hex}")), said(0, &format!("commands.waypoint.modify.color({shown})")), "{hex}");
        assert_eq!(icon(&g).0, rgb, "{hex}");
    }
}

// commands-display / 路标命令 / 改颜色（`/help` 里两种写法的参数都叫 color，同 `WaypointCommand`）
#[test]
fn both_color_arguments_have_the_vanilla_name() {
    let (mut g, mut w) = start();
    let help = |g: &mut Game, w: &mut Flat, line: &str| g.command(&format!("/help {line}"), w, &tr).into_iter().map(|l| l.0).collect::<Vec<_>>();
    assert_eq!(help(&mut g, &mut w, "waypoint modify @s color hex"), ["/waypoint modify @s color hex <color>"]);
    let mut all = help(&mut g, &mut w, "waypoint modify @s color");
    all.sort();
    assert_eq!(all, ["/waypoint modify @s color <color>", "/waypoint modify @s color hex <color>", "/waypoint modify @s color reset"]);
}

// commands-display / 路标命令 / 改颜色（存在实体 NBT 里的数：`hex` 写的带不透明的高 8 位，有名字的颜色不带；`HexColorArgument`、`TeamColor.rgb`）
#[test]
fn icon_color_in_entity_data() {
    let (mut g, mut w, _) = with_pig();
    let color = format!("data get entity {A} locator_bar_icon.color");
    modify(&mut g, &mut w, "color hex 12AB34");
    assert_eq!(ok(&mut g, &mut w, &color).0, 0xFF12_AB34_u32 as i32);
    modify(&mut g, &mut w, "color red");
    assert_eq!(ok(&mut g, &mut w, &color).0, 0xFF_5555);
}

// commands-display / 路标命令 / 改样式
#[test]
fn modify_style() {
    let (mut g, mut w, _) = with_pig();
    assert_eq!(icon(&g).1, "minecraft:default");
    for (tail, style) in [
        ("style set minecraft:bowtie", "minecraft:bowtie"),
        ("style reset", "minecraft:default"),
        // 不写命名空间是 minecraft；资源里有没有这个样式不检查
        ("style set bowtie", "minecraft:bowtie"),
        ("style set rmc:none", "rmc:none"),
        ("style set minecraft:default", "minecraft:default"),
    ] {
        assert_eq!(modify(&mut g, &mut w, tail), said(0, "commands.waypoint.modify.style"), "{tail}");
        assert_eq!(icon(&g).1, style, "{tail}");
    }
}

// commands-display / 路标命令 / 改样式（颜色和样式各改各的；不发信号的活物、玩家自己也能改）
#[test]
fn modify_keeps_the_other_half() {
    let (mut g, mut w, _) = with_pig();
    modify(&mut g, &mut w, "color hex 12AB34");
    modify(&mut g, &mut w, "style set bowtie");
    assert_eq!(icon(&g), (0x12_AB34, "minecraft:bowtie".to_string()));
    modify(&mut g, &mut w, "style reset");
    assert_eq!(icon(&g), (0x12_AB34, "minecraft:default".to_string()));
    modify(&mut g, &mut w, "style set bowtie");
    modify(&mut g, &mut w, "color reset");
    assert_eq!(icon(&g).1, "minecraft:bowtie");

    pig(&mut g, &mut w, [3.5, 64.0, 3.5], "quiet", "");
    for target in ["@e[tag=quiet,limit=1]", "@s", "Player"] {
        assert_eq!(ok(&mut g, &mut w, &format!("waypoint modify {target} style set bowtie")).0, 0, "{target}");
        // `data get` 一个字符串返回它有几个字
        let style = ok(&mut g, &mut w, &format!("data get entity {target} locator_bar_icon.style")).0;
        assert_eq!(style, "minecraft:bowtie".len() as i32, "{target}");
    }
    assert_eq!(listed(&mut g, &mut w), 2, "改了图标也不会开始发信号");
}

// commands-display / 路标命令 / 不是活物
#[test]
fn modify_rejects_non_living() {
    let (mut g, mut w) = start();
    plain(&mut g, &mut w, r#"summon minecraft:item 0.5 64 3.5 {Tags:["a"],Item:{id:"minecraft:stone",count:1}}"#);
    plain(&mut g, &mut w, r#"summon minecraft:marker 0.5 64 4.5 {Tags:["m"]}"#);
    let extra = |g: &Game| {
        let items: Vec<u32> = g.drops.list.iter().map(|i| i.id).collect();
        g.cmd.engine.save(&[], &items, g.lv.time).get("extra").cloned()
    };
    let before = extra(&g);
    for target in [A, "@e[tag=m,limit=1]"] {
        for tail in ["color red", "color hex 12AB34", "color reset", "style set bowtie", "style reset"] {
            assert_eq!(fail(&mut g, &mut w, &format!("waypoint modify {target} {tail}")), "argument.waypoint.invalid", "{target} {tail}");
        }
        let o = g.execute(&format!("data get entity {target} locator_bar_icon"), PermissionLevel::Owners, &mut w);
        assert!(o.error.is_some(), "{target} 不该有图标：{o:?}");
    }
    assert_eq!(extra(&g), before, "什么也没改");
}

// commands-display / 路标命令 / 参数不对（没选到、选到好几个、颜色和 id 写错）
#[test]
fn modify_rejects_bad_arguments() {
    let (mut g, mut w, _) = with_pig();
    let before = points(&g);
    assert_eq!(fail(&mut g, &mut w, "waypoint modify @e[tag=none,limit=1] color red"), "argument.entity.notfound.entity");
    for (tail, key) in [
        ("@e color red".to_string(), "argument.entity.toomany"),
        (format!("{A} color pink"), "argument.color.invalid"),
        (format!("{A} color hex 12AB3"), "argument.hexcolor.invalid"),
        (format!("{A} color hex 12AB345"), "argument.hexcolor.invalid"),
        (format!("{A} style set a:b:c"), "argument.id.invalid"),
        (format!("{A} color"), "command.unknown.command"),
    ] {
        assert_eq!(bad(&mut g, &mut w, &format!("waypoint modify {tail}")), key, "{tail}");
    }
    assert_eq!(points(&g), before);
}

// ---------------- 定位栏 ----------------

// commands-display / 定位栏 / 正前方
#[test]
fn point_straight_ahead() {
    let (mut g, _, id) = with_pig();
    assert_eq!(shown(&g), [id]);
    let (angle, side) = seen_at(&g, id);
    assert!(close(angle, 0.0) && side == Ordering::Equal, "应在正中：{angle}，{side:?}");
    // 转头：往右转 30 度，猪就到了左边 30 度
    g.player.y_rot = 30.0;
    assert!(close(seen_at(&g, id).0, -30.0), "{:?}", seen_at(&g, id));
    // 转了好几圈也一样
    g.player.y_rot = -30.0 - 720.0;
    assert!(close(seen_at(&g, id).0, 30.0), "{:?}", seen_at(&g, id));
}

// commands-display / 定位栏 / 正前方（左右各 60 度，西边在朝南的人右手）
#[test]
fn points_to_the_sides() {
    let (mut g, mut w) = start();
    let west = pig(&mut g, &mut w, [-4.5, 64.0, 5.5], "west", &range(100.0));
    let east = pig(&mut g, &mut w, [5.5, 64.0, 5.5], "east", &range(100.0));
    assert_eq!(shown(&g), [west, east]);
    assert!(close(seen_at(&g, west).0, 45.0) && close(seen_at(&g, east).0, -45.0), "{:?} {:?}", seen_at(&g, west), seen_at(&g, east));
}

// commands-display / 定位栏 / 背后
#[test]
fn point_behind_keeps_the_bar() {
    let (mut g, _, id) = with_pig();
    g.player.y_rot = 180.0;
    assert_eq!(shown(&g), [id], "有栏");
    let (angle, _) = seen_at(&g, id);
    assert!(angle.abs() > 60.0 && close(angle.abs(), 180.0), "不在左右 60 度里：{angle}");
}

// commands-display / 定位栏 / 高出或低于视野（需求正文）
#[test]
fn points_above_and_below_the_view() {
    let (mut g, mut w) = start();
    let high = pig(&mut g, &mut w, [0.5, 80.0, 10.5], "high", &range(100.0));
    let low = pig(&mut g, &mut w, [0.5, 40.0, 10.5], "low", &range(100.0));
    let level = pig(&mut g, &mut w, [0.5, 64.0, 10.5], "level", &range(100.0));
    assert_eq!([high, low, level].map(|id| seen_at(&g, id).1), [Ordering::Greater, Ordering::Less, Ordering::Equal]);
    // 低头看脚下，平着的那只就在画面上面了；抬头看天，在下面
    g.player.x_rot = 80.0;
    assert_eq!(seen_at(&g, level).1, Ordering::Greater);
    g.player.x_rot = -80.0;
    assert_eq!(seen_at(&g, level).1, Ordering::Less);
}

// commands-display / 定位栏 / 高出或低于视野（332 格外只认方向：只看地平线在不在画面里）
#[test]
fn far_points_only_have_a_direction() {
    let (mut g, mut w) = start();
    let id = pig(&mut g, &mut w, [0.5, 300.0, 300.5], "high", &range(1000.0));
    assert_eq!(shown(&g), [id]);
    let (angle, side) = seen_at(&g, id);
    assert!(close(angle, 0.0) && side == Ordering::Equal, "{angle}，{side:?}");
    g.player.x_rot = 80.0;
    assert_eq!(seen_at(&g, id).1, Ordering::Greater);
}

// commands-display / 定位栏 / 不发给玩家（规则关着）
#[test]
fn rule_off_hides_everything() {
    let (mut g, mut w, id) = with_pig();
    plain(&mut g, &mut w, "gamerule locator_bar false");
    assert!(shown(&g).is_empty());
    assert_eq!(listed(&mut g, &mut w), 2, "规则不管 `/waypoint list`");
    plain(&mut g, &mut w, "gamerule locator_bar true");
    assert_eq!(shown(&g), [id]);
}

// commands-display / 定位栏 / 不发给玩家（比它的发送范围远；正好等于也不行）
#[test]
fn out_of_range_is_hidden() {
    let (mut g, mut w) = start();
    // 都在正南 5 格
    for (tag, n) in [("near", 4.0), ("edge", 5.0)] {
        pig(&mut g, &mut w, SOUTH, tag, &range(n));
    }
    let id = pig(&mut g, &mut w, SOUTH, "a", &range(5.01));
    assert_eq!(shown(&g), [id]);
    assert_eq!(listed(&mut g, &mut w), 4, "超出范围的也还在发");
    // 玩家走开一格就都收不到，一个都没有
    g.player.pos.z -= 1.0;
    assert!(shown(&g).is_empty());
}

// commands-display / 定位栏 / 不发给玩家（隐身）
#[test]
fn invisible_mob_is_hidden() {
    let (mut g, mut w, id) = with_pig();
    assert_eq!(shown(&g), [id], "前提：隐身前看得见");
    plain(&mut g, &mut w, &format!("effect give {A} minecraft:invisibility 10"));
    assert_eq!((shown(&g), listed(&mut g, &mut w)), (Vec::new(), 1));
}

// commands-display / 定位栏 / 不发给玩家（自己骑着的；旁观者不看范围；`WaypointTransmitter.doesSourceIgnoreReceiver`）
#[test]
fn ridden_mob_is_hidden_and_spectators_see_all() {
    let (mut g, mut w, id) = with_pig();
    let far = pig(&mut g, &mut w, [0.5, 64.0, 50.5], "far", &range(10.0));
    let see = |g: &Game, ride| g.cmd.engine.waypoints(&g.lv, &g.player, &g.mobs, ride).iter().map(|p| p.mob).collect::<Vec<_>>();
    assert_eq!(see(&g, None), [id]);
    assert!(see(&g, Some(id)).is_empty());
    assert_eq!(see(&g, Some(far)), [id]);
    plain(&mut g, &mut w, "gamemode spectator");
    assert_eq!(see(&g, None), [id, far]);
    // 规则关了旁观者也没有
    plain(&mut g, &mut w, "gamerule locator_bar false");
    assert!(see(&g, None).is_empty());
}

// commands-display / 定位栏 / 颜色依次取自己的、队伍的、按 UUID 算的（需求正文）
#[test]
fn color_order() {
    let (mut g, mut w) = start();
    // 四段异或起来是 4（`UUID.hashCode`），当颜色是很暗的蓝；`ARGB.setBrightness` 把明度换成 0.9
    pig(&mut g, &mut w, SOUTH, "a", &format!("UUID:[I;1,3,2,4],{}", range(100.0)));
    assert_eq!(icon(&g).0, 0x00_00E6);
    // 没有颜色的队不算
    plain(&mut g, &mut w, "team add t");
    plain(&mut g, &mut w, &format!("team join t {A}"));
    assert_eq!(icon(&g).0, 0x00_00E6);
    plain(&mut g, &mut w, "team modify t color gold");
    assert_eq!(icon(&g).0, 0xFF_AA00);
    // 黑队换成深灰
    plain(&mut g, &mut w, "team modify t color black");
    assert_eq!(icon(&g).0, 0x30_3030);
    modify(&mut g, &mut w, "color hex 12AB34");
    assert_eq!(icon(&g).0, 0x12_AB34);
    modify(&mut g, &mut w, "color reset");
    assert_eq!(icon(&g).0, 0x30_3030);
}

// commands-display / 定位栏 / 按 UUID 算的颜色（召唤时没写 UUID 的，颜色也从头到尾不变；原版实体一出来就有 UUID）
#[test]
fn default_color_is_stable() {
    let (mut g, mut w, _) = with_pig();
    let before = icon(&g);
    plain(&mut g, &mut w, &format!("data get entity {A} UUID"));
    assert_eq!(icon(&g), before, "看一眼它的 UUID，颜色不该变");
}

// ---------------- 存档 ----------------

fn mob_ids(g: &Game) -> Vec<u32> {
    g.mobs.list.iter().map(|m| m.id).collect()
}

fn save(g: &Game) -> Value {
    g.cmd.engine.save(&mob_ids(g), &[], g.lv.time)
}

// commands-display / 状态随存档 / 存了再读（图标的颜色和样式，活物读档后编号变了也跟着）
#[test]
fn icons_survive_save() {
    let (mut g, mut w) = start();
    let signal = range(100.0);
    pig(&mut g, &mut w, SOUTH, "a", &signal);
    pig(&mut g, &mut w, [3.5, 64.0, 5.5], "b", &signal);
    pig(&mut g, &mut w, [-2.5, 64.0, 5.5], "c", &format!("UUID:[I;1,3,2,4],{signal}"));
    modify(&mut g, &mut w, "color hex 12AB34");
    modify(&mut g, &mut w, "style set bowtie");
    plain(&mut g, &mut w, "waypoint modify @e[tag=b,limit=1] color red");
    plain(&mut g, &mut w, "waypoint modify @s style set bowtie");
    let look = |g: &Game| points(g).into_iter().map(|p| (p.color, p.style)).collect::<Vec<_>>();
    let before = look(&g);
    assert_eq!(before[0], (0x12_AB34, "minecraft:bowtie".to_string()), "前提");
    assert_eq!(before[1], (0xFF_5555, "minecraft:default".to_string()), "前提");
    assert_eq!(before.len(), 3, "前提");
    let saved: Value = serde_json::from_str(&save(&g).to_string()).expect("存档应是合法的 json");

    // 另开一局：先多召唤一只再去掉，三只猪的编号都和原来不一样
    let old = mob_ids(&g);
    let (mut g, mut w) = start();
    pig(&mut g, &mut w, [9.5, 64.0, 9.5], "gone", "");
    g.mobs.list.clear();
    // 发送范围跟着生物自己存，这里照样写上
    for x in [0.5, 3.5, -2.5] {
        pig(&mut g, &mut w, [x, 64.0, 5.5], "new", &signal);
    }
    let new = mob_ids(&g);
    assert!(new.iter().zip(&old).all(|(a, b)| a != b), "前提：编号变了，{old:?} → {new:?}");
    g.cmd.engine = Commands::new(None, &g.lv.hooks);
    g.cmd.engine.restore(&saved, &new, &[], g.lv.time);
    assert_eq!(shown(&g), new);
    // 第三只没有自己的颜色，按 UUID 算的也一样
    assert_eq!(look(&g), before);
    let style = ok(&mut g, &mut w, "data get entity @s locator_bar_icon.style").0;
    assert_eq!(style, "minecraft:bowtie".len() as i32, "玩家自己的图标也在");
}

// commands-display / 状态随存档 / 没有时不多写东西（需求正文；`Waypoint.Icon.hasData`）
#[test]
fn default_icons_are_not_saved() {
    let (mut g, mut w, _) = with_pig();
    let has_icon = |g: &Game| save(g).to_string().contains("locator_bar_icon");
    assert!(!has_icon(&g));
    modify(&mut g, &mut w, "color red");
    modify(&mut g, &mut w, "style set bowtie");
    assert!(has_icon(&g));
    modify(&mut g, &mut w, "color reset");
    assert!(has_icon(&g), "样式还不是默认的");
    modify(&mut g, &mut w, "style reset");
    assert!(!has_icon(&g), "都改回默认的就不写了");
    let icon = format!("data get entity {A} locator_bar_icon");
    assert!(g.execute(&icon, PermissionLevel::Owners, &mut w).error.is_some(), "实体 NBT 里也没有");
}

// commands-display / 定位栏 / 不发给玩家（玩家自己的接收范围；`WaypointTransmitter.doesSourceIgnoreReceiver` 取两边小的）
#[test]
fn receive_range_limits_too() {
    let (mut g, mut w, id) = with_pig();
    assert_eq!(shown(&g), [id], "前提：默认看得见");
    plain(&mut g, &mut w, "attribute @s minecraft:waypoint_receive_range base set 5");
    assert!(shown(&g).is_empty(), "正好等于也不行");
    plain(&mut g, &mut w, "attribute @s minecraft:waypoint_receive_range base set 5.01");
    assert_eq!(shown(&g), [id]);
}

// commands-display / 路标命令 / 列出（玩家的发送范围改成 0 就不算在发）
#[test]
fn player_without_range_is_not_listed() {
    let (mut g, mut w, _) = with_pig();
    let before = listed(&mut g, &mut w);
    plain(&mut g, &mut w, "attribute @s minecraft:waypoint_transmit_range base set 0");
    assert_eq!(listed(&mut g, &mut w), before - 1);
}
