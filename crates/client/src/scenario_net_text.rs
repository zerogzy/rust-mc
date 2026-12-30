//! 场景测试：文字由客户端翻译，带样式（openspec 变更 net-text，`specs/net-text/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! - 要两个人、两种语言的用真的专用服务器加两个客户端（[`Guest`]），超平坦，不读官方 jar，只用回环地址；
//! - 只看一个人聊天栏的用单人的 `Controller`（[`Single`]），也走同进程的服务端和包；
//! - 服务端的语言表填成「服务端:键」，甲、乙的翻译是「甲:键(参数)」「乙:键(参数)」，谁翻译的一看就知道；
//! - 样式比的是画出来的每个字（`font::styled`），不比格式码怎么写。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ::game::Game;
use glam::{DVec3, IVec3};
use protocol::game::player::ServerboundUseItemOn;
use protocol::game::types::{BlockHitResult, Direction, InteractionHand};
use protocol::{ClientOptions, Component, GameProfile};
use server::{DedicatedServer, Tuning, WorldSetup};
use sim::hooks::command::{PLAYER_NAME, Text, literal};
use sim::hooks::{Cmd, Env, Hooks, ModDef, Registrar, build};
use sim::player::GameMode;

use crate::camera::Controller;
use crate::component::{line, text};
use crate::gui::Gui;
use crate::gui::font::styled;
use crate::multiplayer::{Link, Multiplayer};
use crate::replica::chat::Title;
use crate::replica::deliver;
use crate::scenario_remote_world::{LONG, TempDir, nap};
use crate::testkit::Flat;

const ALICE: DVec3 = DVec3::new(0.5, 64.0, 0.5);
const BOB: DVec3 = DVec3::new(-2.5, 64.0, 0.5);

const WHITE: u32 = 0xFFFF_FFFF;
const RED: u32 = 0xFFFF_5555;
const BLUE: u32 = 0xFF55_55FF;
const GOLD: u32 = 0xFFFF_AA00;
const GRAY: u32 = 0xFFAA_AAAA;

type Tr<'a> = &'a dyn Fn(&str, &[String]) -> String;

// ---------------------------------------------------------------- 语言

fn say_key(who: &str, key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("{who}:{key}") } else { format!("{who}:{key}({})", args.join(",")) }
}

fn tr_a(key: &str, args: &[String]) -> String {
    say_key("甲", key, args)
}

fn tr_b(key: &str, args: &[String]) -> String {
    say_key("乙", key, args)
}

/// 服务端语言表里有的键。
const KEYS: &[&str] = &[
    "attribute.name.movement_speed",
    "block.minecraft.air",
    "chat.square_brackets",
    "chat.type.announcement",
    "chat.type.emote",
    "chat.type.team.sent",
    "chat.type.team.text",
    "commands.attribute.value.get.success",
    "commands.difficulty.success",
    "commands.drop.success.single",
    "commands.effect.give.success.single",
    "commands.enchant.success.single",
    "commands.gamemode.success.other",
    "commands.gamemode.success.self",
    "commands.kill.success.single",
    "commands.list.nameAndId",
    "commands.list.players",
    "commands.message.display.incoming",
    "commands.message.display.outgoing",
    "commands.random.roll",
    "commands.version.build_time",
    "commands.version.data",
    "commands.version.header",
    "commands.version.id",
    "commands.version.name",
    "commands.version.pack.data",
    "commands.version.pack.resource",
    "commands.version.protocol",
    "commands.version.series",
    "commands.version.stable.yes",
    "effect.minecraft.speed",
    "enchantment.level.2",
    "entity.minecraft.cow",
    "entity.minecraft.pig",
    "gameMode.changed",
    "gameMode.creative",
    "gameMode.spectator",
    "gameMode.survival",
    "item.minecraft.iron_sword",
    "item.minecraft.stick",
    "options.difficulty.easy",
    "rmc.note",
    "rmc.team",
    "rmc.zap",
];

fn server_words() -> HashMap<String, String> {
    KEYS.iter().map(|k| (k.to_string(), format!("服务端:{k}"))).collect()
}

/// 一段文字里全部的语言键和原文，参数、后备的写法都算。
fn walk(c: &Component, keys: &mut Vec<String>, literals: &mut Vec<String>) {
    match c {
        Component::Literal(s) => literals.push(s.clone()),
        Component::Translatable { key, args } => {
            keys.push(key.to_string());
            args.iter().for_each(|a| walk(a, keys, literals));
        }
        Component::Compound(parts) => parts.iter().for_each(|p| walk(p, keys, literals)),
        Component::Styled { text, .. } => walk(text, keys, literals),
        Component::OrElse { text, fallback } => {
            walk(text, keys, literals);
            literals.push(fallback.clone());
        }
    }
}

fn keys_of(c: &Component) -> Vec<String> {
    let (mut keys, mut literals) = Default::default();
    walk(c, &mut keys, &mut literals);
    keys
}

/// 原文里是服务端翻译过的字，或者翻译不出来剩下的语言键。
fn translated_by_server(c: &Component) -> Vec<String> {
    let (mut keys, mut literals) = Default::default();
    walk(c, &mut keys, &mut literals);
    literals.retain(|s| s.contains("服务端:") || s.contains("commands.") || KEYS.iter().any(|k| s.contains(k)));
    literals
}

// ---------------------------------------------------------------- 画出来的样子

/// 样子一样的一段：字、颜色、[粗, 斜, 下划线, 删除线]。
type Run = (String, u32, [bool; 4]);

const PLAIN: [bool; 4] = [false; 4];
const BOLD: [bool; 4] = [true, false, false, false];
const ITALIC: [bool; 4] = [false, true, false, false];

fn run(s: &str, color: u32, look: [bool; 4]) -> Run {
    (s.into(), color, look)
}

/// 带格式码的几行，接起来，样子一样的并成一段。
fn runs<'a>(rows: impl IntoIterator<Item = &'a str>, base: u32) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for (c, st) in rows.into_iter().flat_map(|r| styled(r, base)) {
        let look = [st.bold, st.italic, st.under, st.strike];
        match out.last_mut() {
            Some(l) if (l.1, l.2) == (st.color, look) => l.0.push(c),
            _ => out.push((c.into(), st.color, look)),
        }
    }
    out
}

/// 聊天栏里这一行画成什么样。
fn drawn(c: &Component, tr: Tr) -> Vec<Run> {
    let (s, base) = line(c, tr);
    runs([s.as_str()], base)
}

// ---------------------------------------------------------------- 单人

struct Single {
    c: Controller,
    w: Flat,
}

impl Single {
    fn new() -> Single {
        let mut c = Controller::new(ALICE, GameMode::Creative);
        c.game.allow_commands = true;
        c.game.cmd.words = Arc::new(server_words());
        c.news();
        assert!(c.replica.chat.lines.is_empty(), "前提：还没有收到什么话");
        Single { c, w: Flat::default() }
    }

    /// 发一行，返回当场收到的话。
    #[track_caller]
    fn send(&mut self, line: &str) -> Vec<Component> {
        self.c.send_line(line);
        self.c.pump(&mut self.w);
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
        std::mem::take(&mut self.c.replica.chat.lines)
    }

    /// 发一行，应当正好收到一句。
    #[track_caller]
    fn one(&mut self, line: &str) -> Component {
        let mut got = self.send(line);
        assert_eq!(got.len(), 1, "`{line}` 应正好收到一句：{got:?}");
        got.remove(0)
    }

    /// 摆场景用的一行：不许报错（报错的是红字）。
    #[track_caller]
    fn setup(&mut self, line: &str) {
        let got = self.send(line);
        assert!(!got.is_empty() && got.iter().all(|c| c.color() != Some(RED & 0xFF_FFFF)), "前提：`{line}` 应当成功：{got:?}");
    }
}

// ---------------------------------------------------------------- 专用服务器

/// 甲有 4 级权限。
fn start(dir: &TempDir, hooks: Arc<Hooks>) -> DedicatedServer {
    let setup = WorldSetup { hooks, words: server_words(), ..WorldSetup::plain() };
    let mut server = DedicatedServer::start(&dir.0, Tuning { log: false, ..Tuning::default() }, setup).unwrap_or_else(|e| panic!("服务器起不来：{e}"));
    server.player_list_mut().op(&GameProfile::offline("Alice"), 4);
    assert_eq!(server.game().cmd.words.get("rmc.team").map(String::as_str), Some("服务端:rmc.team"), "前提：服务端用的是测试的语言表");
    server
}

/// 服务器那边的这个人。
#[track_caller]
fn person<R>(server: &mut DedicatedServer, name: &str, f: impl FnOnce(&mut Game) -> R) -> R {
    let g = server.game_mut();
    let id = g.ids().into_iter().find(|&id| g.as_player(id, |g| g.cmd.me.name == name) == Some(true)).unwrap_or_else(|| panic!("{name} 不在"));
    g.as_player(id, f).expect("在")
}

/// 一个客户端：真的 `Controller`，没有窗口。
struct Guest {
    name: &'static str,
    c: Controller,
    /// 收到的话，按先后。
    lines: Vec<Component>,
    sequence: i32,
    /// 网络线程在它手里，要比连接后丢。
    _online: Multiplayer,
    _home: TempDir,
}

impl Guest {
    /// 连进去，站到 `at`，等到两边都有那里的地面。
    #[track_caller]
    fn enter(server: &mut DedicatedServer, name: &'static str, at: DVec3) -> Guest {
        let address = format!("quic://{}", server.quic_addr().expect("没有听 QUIC"));
        let mut options = ClientOptions::new(name);
        options.information.view_distance = 4;
        options.timeouts.read = Duration::from_secs(600);
        let home = TempDir::new();
        let mut link = Multiplayer::new(home.0.clone());
        link.join(&address, options);
        let end = Instant::now() + LONG;
        let s = loop {
            server.tick();
            link.poll();
            if let Some(s) = link.take_ready() {
                break s;
            }
            if let Link::Failed(f) = &link.link {
                panic!("{name} 进不去：{f:?}");
            }
            assert!(Instant::now() < end, "{name} 一直进不去：{:#?}", server.log_lines());
            nap();
        };
        let mut c = Controller::new(at, GameMode::Creative);
        c.join(s.connection, s.replica);
        let mut g = Guest { name, c, lines: Vec::new(), sequence: 0, _online: link, _home: home };
        g.wait(server, "进了服务器的世界", |s, _| person(s, name, |g| g.player.pos.y) > 0.0);
        let out = server.execute_console(&format!("tp {name} {:?} {:?} {:?}", at.x, at.y, at.z));
        assert_eq!(person(server, name, |g| g.player.pos), at, "前提：tp 成了：{out:?}");
        let ground = [0, 63, 3];
        g.wait(server, "那里的区块到了", |s, g| s.block(ground[0], ground[1], ground[2]).is_some() && g.c.replica.chunk.block(ground) != world::AIR);
        g
    }

    #[track_caller]
    fn receive(&mut self) {
        deliver(&mut self.c.local.connection, &mut self.c.replica);
        assert_eq!(self.c.replica.lost, None, "{} 断开了", self.name);
        self.lines.append(&mut self.c.replica.chat.lines);
    }

    /// 服务器走，自己收，直到 `done`。
    #[track_caller]
    fn wait(&mut self, server: &mut DedicatedServer, what: &str, mut done: impl FnMut(&mut DedicatedServer, &mut Guest) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            server.tick();
            self.receive();
            if done(server, self) {
                return;
            }
            assert!(Instant::now() < end, "{} 等不到：{what}\n收到的话：{:#?}\n{:#?}", self.name, self.lines, server.log_lines());
            nap();
        }
    }

    /// 快捷栏上方收到过的。
    fn overlays(&self) -> Vec<Component> {
        let one = |t: &Title| if let Title::Overlay(c) = t { Some(c.clone()) } else { None };
        self.c.replica.chat.titles.iter().filter_map(one).collect()
    }

    /// 右键一格朝着自己的那一面。
    fn click(&mut self, p: IVec3) {
        self.sequence += 1;
        let location = (p.as_dvec3() + DVec3::new(0.5, 0.25, 0.0)).to_array();
        let hit_result = BlockHitResult { block_pos: p.to_array(), direction: Direction::North, location, inside: false, world_border_hit: false };
        let packet = ServerboundUseItemOn { hand: InteractionHand::MainHand, hit_result, sequence: self.sequence };
        self.c.local.connection.send(packet).unwrap_or_else(|e| panic!("{} 的包发不出去：{e:?}", self.name));
    }
}

/// 甲对所有人说一句记号，两边都收到为止：在它之前的都已经到了。返回这之前甲、乙收到的话，取走。
#[track_caller]
fn fence(server: &mut DedicatedServer, alice: &mut Guest, bob: &mut Guest) -> [Vec<Component>; 2] {
    const MARK: &str = "rmc-到此为止";
    alice.c.send_line(&format!(r#"/tellraw @a {{"text":"{MARK}"}}"#));
    [alice, bob].map(|g| {
        let marked = |g: &Guest| g.lines.iter().position(|c| text(c, &tr_a) == MARK);
        g.wait(server, "记号", |_, g| marked(g).is_some());
        let mut got = std::mem::take(&mut g.lines);
        got.pop().filter(|c| text(c, &tr_a) == MARK).expect("前提：记号是最后一句");
        got
    })
}

fn two(server: &mut DedicatedServer) -> (Guest, Guest) {
    (Guest::enter(server, "Alice", ALICE), Guest::enter(server, "Bob", BOB))
}

// ---------------------------------------------------------------- 服务端不替玩家翻译

/// 一条会说话的命令：甲执行，甲、乙该收到哪一句（最外面的键），里面还该有哪些键。
struct Talk {
    line: &'static str,
    alice: &'static str,
    bob: Option<&'static str>,
    inside: &'static [&'static str],
}

const fn talk(line: &'static str, alice: &'static str, bob: Option<&'static str>, inside: &'static [&'static str]) -> Talk {
    Talk { line, alice, bob, inside }
}

const PIG: &str = "entity.minecraft.pig";

const TALKS: &[Talk] = &[
    talk("/say @e[type=pig,limit=1]", "chat.type.announcement", Some("chat.type.announcement"), &[PIG]),
    talk("/me 看着 @e[type=pig,limit=1]", "chat.type.emote", Some("chat.type.emote"), &[PIG]),
    talk("/msg Bob @e[type=pig,limit=1]", "commands.message.display.outgoing", Some("commands.message.display.incoming"), &[PIG]),
    talk("/teammsg @e[type=pig,limit=1]", "chat.type.team.sent", Some("chat.type.team.text"), &[PIG, "rmc.team"]),
    talk("/gamemode survival", "commands.gamemode.success.self", None, &["gameMode.survival"]),
    talk("/gamemode spectator Bob", "commands.gamemode.success.other", Some("gameMode.changed"), &["gameMode.spectator"]),
    talk("/difficulty easy", "commands.difficulty.success", None, &["options.difficulty.easy"]),
    talk("/effect give @s minecraft:speed 10", "commands.effect.give.success.single", None, &["effect.minecraft.speed"]),
    talk("/enchant @s t:zap 2", "commands.enchant.success.single", None, &["rmc.zap", "enchantment.level.2"]),
    talk("/kill @e[type=pig,limit=1]", "commands.kill.success.single", None, &[PIG]),
    talk("/loot give @s loot t:one", "commands.drop.success.single", None, &["item.minecraft.stick"]),
    talk("/attribute @s minecraft:movement_speed get", "commands.attribute.value.get.success", None, &["attribute.name.movement_speed"]),
    talk("/random roll 1..6", "commands.random.roll", Some("commands.random.roll"), &[]),
    talk("/version", "commands.version.header", None, &["commands.version.id", "commands.version.stable.yes"]),
    talk("/list uuids", "commands.list.players", None, &["commands.list.nameAndId"]),
];

/// 这个人收到的对不对；返回哪里不对。
fn wrong(who: &str, got: &[Component], key: &str, inside: &[&str], tr: Tr) -> Vec<String> {
    let mut out = Vec::new();
    if !got.iter().any(|c| c.key() == Some(key)) {
        out.push(format!("{who}没有收到 {key}"));
    }
    let keys: Vec<String> = got.iter().flat_map(keys_of).collect();
    out.extend(inside.iter().filter(|k| !keys.iter().any(|h| h == *k)).map(|k| format!("{who}收到的里面没有语言键 {k}")));
    for c in got {
        out.extend(translated_by_server(c).into_iter().map(|s| format!("{who}收到了服务端写好的字「{s}」")));
        let shown = text(c, tr);
        if !shown.contains(&format!("{who}:")) || shown.contains("服务端:") {
            out.push(format!("{who}看到的不是自己的语言「{shown}」"));
        }
    }
    if !out.is_empty() {
        out.push(format!("{who}收到的：{got:?}"));
    }
    out
}

/// 数据包：一种附魔、一张战利品表。
fn write_pack(dir: &TempDir) {
    let zap = r#"{"description":{"translate":"rmc.zap"},"supported_items":"minecraft:iron_sword","weight":1,"max_level":2,"anvil_cost":1,"slots":["mainhand"],
        "min_cost":{"base":1,"per_level_above_first":1},"max_cost":{"base":10,"per_level_above_first":1}}"#;
    let one = r#"{"pools":[{"rolls":1,"entries":[{"type":"minecraft:item","name":"minecraft:stick"}]}]}"#;
    let meta = r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#;
    for (path, text) in [("pack.mcmeta", meta), ("data/t/enchantment/zap.json", zap), ("data/t/loot_table/one.json", one)] {
        let f = dir.0.join("world/datapacks/rmc-test-pack").join(path);
        std::fs::create_dir_all(f.parent().expect("有上级目录")).expect("建不了目录");
        std::fs::write(f, text).expect("写不了文件");
    }
}

// net-text / 服务端不替玩家翻译 / 语言不同
#[test]
fn 语言不同() {
    let dir = TempDir::thick("level-name=world");
    write_pack(&dir);
    let mut server = start(&dir, Hooks::shared_empty());
    assert!(server.game().cmd.engine.packs().is_enabled("file/rmc-test-pack"), "前提：数据包启用了");
    let (mut alice, mut bob) = two(&mut server);
    let setup = [
        r#"team add r {"translate":"rmc.team"}"#,
        "team join r Alice",
        "team join r Bob",
        "summon minecraft:pig 2 64 2",
        "item replace entity Alice weapon.mainhand with minecraft:iron_sword",
    ];
    let outs: Vec<_> = setup.iter().map(|l| server.execute_console(l)).collect();
    assert!(server.game().mobs.list.iter().any(|m| m.kind == sim::mob::Kind::Pig), "前提：有一只猪：{outs:?}");
    let held = person(&mut server, "Alice", |g| g.inv.items[g.inv.selected].clone().map(|s| s.name()));
    assert_eq!(held, Some("iron_sword"), "前提：甲拿着铁剑：{outs:?}");
    fence(&mut server, &mut alice, &mut bob);

    let mut bad = Vec::new();
    for t in TALKS {
        alice.c.send_line(t.line);
        let [a, b] = fence(&mut server, &mut alice, &mut bob);
        let mut why = wrong("甲", &a, t.alice, t.inside, &tr_a);
        if let Some(key) = t.bob {
            why.extend(wrong("乙", &b, key, t.inside, &tr_b));
        }
        if !why.is_empty() {
            bad.push(format!("`{}`：\n  {}", t.line, why.join("\n  ")));
        }
    }
    assert!(bad.is_empty(), "这几条命令不对：\n{}", bad.join("\n"));
}

// net-text / 服务端不替玩家翻译 / 实体的名字
#[test]
fn 实体的名字() {
    let mut s = Single::new();
    s.setup("/summon minecraft:pig 2 64 2");
    s.setup("/summon minecraft:cow -2 64 2");
    let killed = s.one("/kill @e[type=pig]");
    assert_eq!(killed.key(), Some("commands.kill.success.single"), "前提：正好一只猪");
    assert_eq!(killed.args().first().and_then(Component::key), Some("entity.minecraft.pig"), "{killed:?}");
    let told = s.one(r#"/tellraw @s {"selector":"@e[type=cow]"}"#);
    assert_eq!(keys_of(&told), ["entity.minecraft.cow"], "{told:?}");
    for c in [&killed, &told] {
        assert!(translated_by_server(c).is_empty(), "{c:?}");
    }
    assert_eq!(text(&told, &tr_a), "甲:entity.minecraft.cow");
}

// net-text / 服务端不替玩家翻译 / tellraw 的语言键
#[test]
fn tellraw的语言键() {
    let mut s = Single::new();
    let c = s.one(r#"/tellraw @s {"translate":"a.b","fallback":"备用 %s","with":["x"]}"#);
    let without = |key: &str, _: &[String]| key.to_string();
    let with = |key: &str, args: &[String]| if key == "a.b" { crate::commands::fill("译文是 %s".into(), args) } else { key.to_string() };
    assert_eq!(line(&c, &without), ("备用 x".to_string(), WHITE), "{c:?}");
    assert_eq!(line(&c, &with), ("译文是 x".to_string(), WHITE), "{c:?}");
}

// net-text / 服务端不替玩家翻译 / 记分项的名字
#[test]
fn 记分项的名字() {
    let dir = TempDir::thick("level-name=world");
    let mut server = start(&dir, Hooks::shared_empty());
    let (alice, bob) = two(&mut server);
    for l in [r#"scoreboard objectives add a dummy {"translate":"item.minecraft.stick"}"#, "scoreboard objectives setdisplay sidebar a", "scoreboard players set x a 1"] {
        server.execute_console(l);
    }
    assert_eq!(server.game().cmd.engine.scoreboard.get("x", "a"), Some(1), "前提：记分项建好了");

    let check = |server: &mut DedicatedServer, guests: [Guest; 2], when: &str| {
        let languages: [(Tr, &str); 2] = [(&tr_a, "甲:item.minecraft.stick"), (&tr_b, "乙:item.minecraft.stick")];
        for (mut g, (tr, want)) in guests.into_iter().zip(languages) {
            let name = g.name;
            g.wait(server, "侧边栏", |_, g| g.c.replica.hud.board.sidebar(name).is_some_and(|s| s.lines.len() == 1));
            let title = g.c.replica.hud.board.sidebar(name).expect("刚等到").title;
            assert_eq!(title.render(tr), want, "{when}，{name} 看到的标题");
        }
    };
    check(&mut server, [alice, bob], "建好以后");

    // 关掉会存盘；同一个目录再开
    server.halt();
    drop(server);
    let mut server = start(&dir, Hooks::shared_empty());
    let (alice, bob) = two(&mut server);
    check(&mut server, [alice, bob], "存盘再读以后");
}

// net-text / 服务端不替玩家翻译 / 旧存档的名字
#[test]
fn 旧存档的名字() {
    let old = [
        (serde_json::json!("旧名字"), vec![run("旧名字", WHITE, PLAIN)]),
        (serde_json::json!([["红", 0xFF5555], ["蓝", 0x5555FF], ["尾", null]]), vec![run("红", RED, PLAIN), run("蓝", BLUE, PLAIN), run("尾", WHITE, PLAIN)]),
    ];
    for (display, want) in old {
        let mut s = Single::new();
        let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        for l in ["/scoreboard objectives add a dummy \"新名字\"", "/scoreboard objectives setdisplay sidebar a", "/scoreboard players set x a 1"] {
            s.setup(l);
        }
        let now = s.c.game.lv.time;
        let mut saved = s.c.game.cmd.engine.save(&[], &[], now);
        let place = saved.pointer_mut("/scoreboard/objectives/a/display").expect("前提：存档里有记分项的显示名");
        *place = display.clone();
        s.c.game.cmd.engine.restore(&saved, &[], &[], now);
        assert_eq!(s.c.game.cmd.engine.scoreboard.get("x", "a"), Some(1), "前提：别的读出来了");
        s.c.frame(0.05, &mut s.w, &mut fx);
        let me = s.c.game.cmd.me.name.clone();
        let title = s.c.replica.hud.board.sidebar(&me).unwrap_or_else(|| panic!("{display}：应有侧边栏")).title;
        assert_eq!(drawn(&server::chat::component(&title), &tr_a), want, "{display}");
    }
}

// ---------------------------------------------------------------- 文字带样式

// net-text / 文字带样式 / 几段各是各的
#[test]
fn 几段各是各的() {
    let mut s = Single::new();
    let c = s.one(r#"/tellraw @s [{"text":"红","color":"red","bold":true},{"text":"蓝","color":"blue"},"尾"]"#);
    // 列表里第一个是后面几个的外层：「蓝」没写粗不粗，跟着它是粗的
    assert_eq!(drawn(&c, &tr_a), [run("红", RED, BOLD), run("蓝", BLUE, BOLD), run("尾", RED, BOLD)], "{c:?}");
}

// net-text / 文字带样式 / 参数有自己的样式
#[test]
fn 参数有自己的样式() {
    let mut s = Single::new();
    let c = s.one(r#"/tellraw @s {"translate":"k","color":"gold","with":[{"text":"x","color":"gray","italic":true}]}"#);
    let tr = |key: &str, args: &[String]| if key == "k" { crate::commands::fill("a %s b".into(), args) } else { key.to_string() };
    assert_eq!(drawn(&c, &tr), [run("a ", GOLD, PLAIN), run("x", GRAY, ITALIC), run(" b", GOLD, PLAIN)], "{c:?}");
}

// net-text / 文字带样式 / 关掉外面的
#[test]
fn 关掉外面的() {
    let mut s = Single::new();
    let c = s.one(r#"/tellraw @s [{"text":"外","italic":true},{"text":"里","italic":false},"后"]"#);
    assert_eq!(drawn(&c, &tr_a), [run("外", WHITE, ITALIC), run("里", WHITE, PLAIN), run("后", WHITE, ITALIC)], "{c:?}");
}

// net-text / 文字带样式 / 折行
#[test]
fn 折行() {
    let mut s = Single::new();
    let c = s.one(r#"/tellraw @s ["",{"text":"一二三四五六七","color":"red","underlined":true},{"text":"八九十","color":"blue","italic":true,"strikethrough":true},"尾巴"]"#);
    let want = [run("一二三四五六七", RED, [false, false, true, false]), run("八九十", BLUE, [false, true, false, true]), run("尾巴", WHITE, PLAIN)];
    assert_eq!(drawn(&c, &tr_a), want, "前提：没折的时候：{c:?}");

    // 没有字体时每个字宽 6，这几种样式不加宽
    let mut g = Gui::new(None, None, "zh_cn");
    let (coded, base) = line(&c, &tr_a);
    let rows = g.wrap_coded(&coded, 30.0);
    assert_eq!(runs(rows.iter().map(String::as_str), base), want, "折完样式不变：{rows:?}");
    let shown: Vec<String> = rows.iter().map(|r| styled(r, base).into_iter().map(|x| x.0).collect()).collect();
    assert_eq!(shown, ["一二三四五", "六七八九十", "尾巴"], "格式码不占宽：{rows:?}");
}

// net-text / 文字带样式 / 报错是红的
#[test]
fn 报错是红的() {
    let mut s = Single::new();
    for l in ["/team add b", "/team modify b color blue", "/team join b @s"] {
        s.setup(l);
    }
    let c = s.one("/attribute @s minecraft:movement_speed modifier value get rmc:none");
    assert_eq!(c.key(), Some("commands.attribute.failed.no_modifier"), "前提：报的是带名字的错");
    let tr = |key: &str, args: &[String]| match key {
        "commands.attribute.failed.no_modifier" => crate::commands::fill("属性 %s，名字 %s，没有 %s".into(), args),
        "attribute.name.movement_speed" => "速度".into(),
        _ => key.to_string(),
    };
    assert_eq!(drawn(&c, &tr), [run("属性 速度，名字 ", RED, PLAIN), run(PLAYER_NAME, BLUE, PLAIN), run("，没有 rmc:none", RED, PLAIN)], "{c:?}");
}

// net-text / 文字带样式 / 队伍的颜色
#[test]
fn 队伍的颜色() {
    let mut s = Single::new();
    for l in ["/team add r", "/team modify r color red", "/team modify r prefix \"[红]\"", "/team join r @s"] {
        s.setup(l);
    }
    let c = s.one("/say hi");
    let tr = |key: &str, args: &[String]| if key == "chat.type.announcement" { crate::commands::fill("<%s> %s".into(), args) } else { key.to_string() };
    assert_eq!(drawn(&c, &tr), [run("<", WHITE, PLAIN), run(&format!("[红]{PLAYER_NAME}"), RED, PLAIN), run("> hi", WHITE, PLAIN)], "{c:?}");
}

// ---------------------------------------------------------------- 快捷栏上方的提示发给联机的玩家

// net-text / 快捷栏上方的提示发给联机的玩家 / 床用不了
#[test]
fn 床用不了() {
    let head = IVec3::new(0, 64, 3);
    let dir = TempDir::thick("");
    let mut server = start(&dir, Hooks::shared_empty());
    let (mut alice, mut bob) = two(&mut server);
    server.execute_console("time set 1000");
    // 朝北：脚在头的南边
    for (p, part) in [(head, "head"), (head + IVec3::Z, "foot")] {
        let out = server.execute_console(&format!("setblock {} {} {} minecraft:red_bed[facing=north,part={part}] strict", p.x, p.y, p.z));
        assert_eq!(server.block(p.x, p.y, p.z), world::id_of(&format!("red_bed[facing=north,part={part}]")), "前提：床放上了：{out:?}");
    }
    fence(&mut server, &mut alice, &mut bob);
    assert!(!server.game().lv.is_night(), "前提：是白天");
    assert!(alice.overlays().is_empty() && bob.overlays().is_empty(), "前提：还没有提示");

    // 每次点都在快捷栏上方说睡不了；第一次点还定了重生点，那句进聊天栏，再点就不说了
    for chat in [vec![Some("block.minecraft.set_spawn")], vec![]] {
        alice.c.replica.chat.titles.clear();
        alice.click(head);
        alice.wait(&mut server, "睡不了的提示", |_, g| !g.overlays().is_empty());
        let got = alice.overlays();
        assert_eq!(got.iter().map(Component::key).collect::<Vec<_>>(), [Some("block.minecraft.bed.no_sleep")], "{got:?}");
        let [a, b] = fence(&mut server, &mut alice, &mut bob);
        assert_eq!(a.iter().map(Component::key).collect::<Vec<_>>(), chat, "聊天栏：{a:?}");
        assert!(b.is_empty(), "别人的聊天栏里没有：{b:?}");
    }
    assert_eq!(bob.overlays(), [], "别人收不到");
}

/// `/rmcnote`：在快捷栏上方显示一行字。
fn init_note(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("rmcnote").executes(|c| {
            c.ctx.cmd(Cmd::Overlay(Text::translatable("rmc.note", &["x"])));
            Ok(1)
        }));
    });
}

static NOTE: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_note };

// net-text / 快捷栏上方的提示发给联机的玩家 / 模组的提示
#[test]
fn 模组的提示() {
    let hooks = build(&[&NOTE], &Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
    let dir = TempDir::thick("");
    let mut server = start(&dir, Arc::new(hooks));
    let (mut alice, mut bob) = two(&mut server);
    fence(&mut server, &mut alice, &mut bob);
    assert!(alice.overlays().is_empty() && bob.overlays().is_empty(), "前提：还没有提示");

    alice.c.send_line("/rmcnote");
    alice.wait(&mut server, "模组的提示", |_, g| !g.overlays().is_empty());
    let got = alice.overlays();
    assert_eq!(got.iter().map(|c| text(c, &tr_a)).collect::<Vec<_>>(), ["甲:rmc.note(x)"], "{got:?}");
    fence(&mut server, &mut alice, &mut bob);
    assert_eq!(bob.overlays(), [], "别人收不到");
}
