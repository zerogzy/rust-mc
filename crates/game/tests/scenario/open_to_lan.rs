//! 场景测试：`publish`、`unpublish` 命令，世界选项里局域网几项的应用（openspec 变更 open-to-lan，`specs/open-to-lan/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写；规格场景之外的写「（补充）……」。
//! 开端口的那一侧是假的（[`Host`]），真的在 `crates/server/tests/scenario/open_to_lan.rs`；页面在
//! `crates/client/src/gui/menu/scenario_open_to_lan.rs`。

use game::Game;
use game::access::EditWorld;
use game::command::{Lines, RED};
use game::lan::LanHost;
use game::world_options::{Values, WorldEdits};
use glam::DVec3;
use sim::Blocks;
use sim::gamerules::Difficulty;
use sim::hooks::command::PermissionLevel;
use sim::player::GameMode;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use world::{AIR, BlockId, STONE};

/// 端口写 0 时假的系统分配的。
const GIVEN: u16 = 50123;
/// 假装被别的程序占着的端口。
const TAKEN: u16 = 40000;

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

#[derive(Default)]
struct State {
    port: Option<u16>,
    /// 真的要它做过什么，按次序。
    log: Vec<String>,
}

/// 假的开端口的那一侧；测试留一份看它做过什么。
#[derive(Clone, Default)]
struct Host(Arc<Mutex<State>>);

impl Host {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    fn port(&self) -> Option<u16> {
        self.state().port
    }

    /// 取走做过的事。
    fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.state().log)
    }
}

impl LanHost for Host {
    fn port(&self) -> Option<u16> {
        self.state().port
    }

    fn publish(&mut self, port: u16) -> Result<u16, String> {
        let mut s = self.state();
        s.log.push(format!("publish {port}"));
        if s.port.is_some() || port == TAKEN {
            return Err("开不了".into());
        }
        let port = if port == 0 { GIVEN } else { port };
        s.port = Some(port);
        Ok(port)
    }

    fn unpublish(&mut self) -> bool {
        let mut s = self.state();
        s.log.push("unpublish".into());
        s.port.take().is_some()
    }
}

/// 没开放的生存世界；`commands` = 允不允许命令。
fn game(commands: bool) -> (Game, Host) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.player.on_ground = true;
    g.spawned = true;
    g.allow_commands = commands;
    let words = [
        ("menu.multiplayerOptions.publish.started.lan", "opened on %s"),
        ("menu.multiplayerOptions.publish.stopped", "closed"),
        ("commands.publish.failed", "failed"),
    ];
    g.cmd.words = Arc::new(words.map(|(k, v)| (k.to_string(), v.to_string())).into());
    let host = Host::default();
    g.lan.host = Some(Box::new(host.clone()));
    assert_eq!((g.lan.guest_commands, g.lan.force_mode), (false, true), "前提：照原版的默认值");
    (g, host)
}

/// 发一行命令；假翻译是 `键` 或者 `键:参数`。
fn run(g: &mut Game, line: &str) -> Lines {
    g.command(line, &mut Flat::default(), &|key: &str, args: &[String]| if args.is_empty() { key.to_string() } else { format!("{key}:{}", args.join(",")) })
}

/// 聊天栏上正好是一行报错。
#[track_caller]
fn assert_error(lines: Lines, want: &str) {
    assert_eq!(lines, [(want.to_string(), RED)]);
}

fn unknown(lines: &Lines) -> bool {
    lines.first() == Some(&("command.unknown.command".to_string(), RED))
}

/// 4 级权限执行一行的返回值；没成功是 None。
fn result(g: &mut Game, line: &str) -> Option<i32> {
    match g.execute(line, PermissionLevel::Owners, &mut Flat::default()).results[..] {
        [(true, n)] => Some(n),
        _ => None,
    }
}

/// 照页面上改了 `change` 说的几项应用，返回聊天栏多出来的行。
fn apply(g: &mut Game, change: impl FnOnce(&mut Values)) -> Vec<String> {
    let from = Values::from(&g.world_options());
    let mut want = from;
    change(&mut want);
    WorldEdits { from, want }.apply(g, &mut Flat::default());
    let chat = std::mem::take(&mut g.cmd.chat);
    assert!(chat.iter().all(|t| t.outer_color().is_none()), "{chat:?}");
    let words = g.cmd.words.clone();
    chat.into_iter().map(|t| t.render(&|key, args| game::command::fill(words.get(key).cloned().unwrap_or_else(|| key.to_string()), args))).collect()
}

// ---------------- publish 和 unpublish 命令 ----------------

// open-to-lan / publish 和 unpublish 命令 / （补充）开放前后踢自己，原因不一样（`KickCommand.kickPlayers`）
#[test]
fn 踢不了房主() {
    let (mut g, _host) = game(true);
    assert_error(run(&mut g, "kick @s"), "commands.kick.singleplayer.failed");
    assert_eq!(result(&mut g, "publish"), Some(i32::from(GIVEN)));
    assert_error(run(&mut g, "kick @s"), "commands.kick.owner.failed");
}

// open-to-lan / publish 和 unpublish 命令 / 开放
#[test]
fn 开放() {
    let (mut g, host) = game(true);
    let lines = run(&mut g, "/publish true");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].0, format!("commands.publish.started.lan:{GIVEN}"));
    assert_eq!(host.port(), Some(GIVEN));
    assert!(g.lan.guest_commands, "来客的命令权限要打开");

    let (mut g, host) = game(true);
    assert_eq!(result(&mut g, "publish true"), Some(GIVEN as i32));
    assert_eq!(host.port(), Some(GIVEN));
}

// open-to-lan / publish 和 unpublish 命令 / 开放（`publish [allowCommands] [port]` 的各种写法）
#[test]
fn 开放的各种写法() {
    for (line, port, guests) in [("publish", GIVEN, false), ("publish false", GIVEN, false), ("publish true 30000", 30000, true), ("publish false 0", GIVEN, false), ("publish false 65535", 65535, false)] {
        let (mut g, host) = game(true);
        // 上一次留下来的权限照这一次的改
        g.set_guest_commands(!guests);
        assert_eq!(result(&mut g, line), Some(port as i32), "{line}");
        assert_eq!((host.port(), g.lan.guest_commands), (Some(port), guests), "{line}");
    }
    for line in ["publish 30000", "publish true 65536", "publish true -1", "publish true 1 2", "unpublish 1"] {
        let (mut g, host) = game(true);
        let lines = run(&mut g, line);
        assert!(lines.iter().any(|l| l.1 == RED), "{line}：{lines:?}");
        assert_eq!((host.port(), host.log()), (None, vec![]), "{line}");
    }
}

// open-to-lan / publish 和 unpublish 命令 / 已经开放
#[test]
fn 已经开放() {
    let (mut g, host) = game(true);
    run(&mut g, "/publish true 30000");
    host.log();
    for line in ["/publish", "/publish false 30001", "/publish false 30000"] {
        assert_error(run(&mut g, line), "commands.publish.alreadyPublished.lan:30000");
        assert_eq!((host.port(), host.log()), (Some(30000), vec![]), "{line}：不该动原来的");
        assert!(g.lan.guest_commands, "{line}：来客的权限也不该变");
    }
}

// open-to-lan / publish 和 unpublish 命令 / 端口被占用
#[test]
fn 端口被占用() {
    let (mut g, host) = game(true);
    assert_error(run(&mut g, &format!("/publish false {TAKEN}")), "commands.publish.failed");
    assert_eq!(host.port(), None);
    // 换一个能开
    run(&mut g, "/publish false 30000");
    assert_eq!(host.port(), Some(30000));
}

// open-to-lan / publish 和 unpublish 命令 / 关闭
#[test]
fn 关闭() {
    let (mut g, host) = game(true);
    run(&mut g, "/publish");
    let lines = run(&mut g, "/unpublish");
    assert_eq!((lines.len(), lines[0].0.as_str()), (1, "commands.unpublish.success"), "{lines:?}");
    assert_eq!(host.port(), None);
    assert_error(run(&mut g, "/unpublish"), "commands.unpublish.notPublished");

    run(&mut g, "/publish");
    assert_eq!(result(&mut g, "unpublish"), Some(1));
    assert_eq!(host.port(), None);
}

// open-to-lan / publish 和 unpublish 命令（需求正文：要 4 级权限）
#[test]
fn 要四级权限() {
    let (mut g, host) = game(false);
    assert!(unknown(&run(&mut g, "/publish true")));
    g.publish(30000);
    host.log();
    assert!(unknown(&run(&mut g, "/unpublish")));
    assert_eq!((host.port(), host.log()), (Some(30000), vec![]));
    assert!(!g.lan.guest_commands);

    for (name, line) in [("publish", "publish true 30000"), ("unpublish", "unpublish")] {
        let e = &g.cmd.engine;
        assert!(!e.has_command(name, PermissionLevel::Admins) && e.parse(line, PermissionLevel::Admins).is_err(), "{name}：3 级不够");
        assert!(e.has_command(name, PermissionLevel::Owners) && e.parse(line, PermissionLevel::Owners).is_ok(), "{name}：4 级能用");
    }
}

// open-to-lan / publish 和 unpublish 命令 / （补充）专用服务器没有这两条，照 `CommandSelection.includeIntegrated`
#[test]
fn 专用服务器没有这两条() {
    let (mut g, host) = game(true);
    g.cmd.engine.set_dedicated(true);
    for name in ["publish", "unpublish"] {
        assert!(!g.cmd.engine.has_command(name, PermissionLevel::Owners), "{name}");
        assert!(unknown(&run(&mut g, name)), "{name}");
    }
    assert_eq!(host.log(), Vec::<String>::new());
    assert!(g.cmd.engine.has_command("time", PermissionLevel::Owners), "对照：别的命令还在");
}

// open-to-lan / publish 和 unpublish 命令 / （补充）开不了端口的世界：报失败、报没开放（design.md D1）
#[test]
fn 开不了端口的世界() {
    let (mut g, _) = game(true);
    g.lan.host = None;
    assert_error(run(&mut g, "/publish"), "commands.publish.failed");
    assert_error(run(&mut g, "/unpublish"), "commands.unpublish.notPublished");
    assert_eq!(g.world_options().lan, None);
}

// ---------------- 世界选项的应用 ----------------

// open-to-lan / 世界选项页的多人游戏一节 / 打开开关（权威一侧）；关掉；开不了
#[test]
fn 三种提示() {
    let (mut g, host) = game(true);
    assert_eq!(apply(&mut g, |v| v.lan = Some(30000)), ["opened on 30000"]);
    assert_eq!((host.port(), g.world_options().lan), (Some(30000), Some(30000)));
    assert_eq!(apply(&mut g, |v| v.lan = None), ["closed"]);
    assert_eq!((host.port(), g.world_options().lan), (None, None));
    assert_eq!(apply(&mut g, |v| v.lan = Some(TAKEN)), ["failed"]);
    assert_eq!(host.port(), None);
}

// open-to-lan / 世界选项页的多人游戏一节 / 换端口（权威一侧：先关再开）
#[test]
fn 换端口先关再开() {
    let (mut g, host) = game(true);
    apply(&mut g, |v| v.lan = Some(30000));
    host.log();
    assert_eq!(apply(&mut g, |v| v.lan = Some(30001)), ["closed", "opened on 30001"]);
    assert_eq!(host.log(), ["unpublish", "publish 30001"]);
    assert_eq!(host.port(), Some(30001));
    // 新端口开不了：旧的已经关了，照原版不恢复
    assert_eq!(apply(&mut g, |v| v.lan = Some(TAKEN)), ["closed", "failed"]);
    assert_eq!(host.port(), None);
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）没改局域网那一项：不关、不开、不说话
#[test]
fn 没改局域网就不动它() {
    let (mut g, host) = game(true);
    apply(&mut g, |v| v.lan = Some(30000));
    host.log();
    let chat = apply(&mut g, |v| (v.guest_commands, v.force_mode, v.difficulty) = (true, false, Difficulty::Hard));
    assert_eq!((chat, host.log()), (vec![], vec![]));
    assert_eq!((g.lan.guest_commands, g.lan.force_mode, g.lv.difficulty), (true, false, Difficulty::Hard));
    assert_eq!(host.port(), Some(30000));
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）应用的次序照 `WorldOptionsScreen.applyChanges`，每一段换了次序结果都不一样
#[test]
fn 应用的次序() {
    const S: GameMode = GameMode::Survival;
    const C: GameMode = GameMode::Creative;
    const P: GameMode = GameMode::Spectator;

    // 难度在锁前面：锁上以后改不动
    let (mut g, _) = game(true);
    apply(&mut g, |v| (v.difficulty, v.locked) = (Difficulty::Hard, true));
    assert_eq!((g.lv.difficulty, g.lv.difficulty_locked), (Difficulty::Hard, true));

    // 允许命令在强制模式前面：关命令的时候还强制着，换回默认模式
    let (mut g, _) = game(true);
    g.set_personal_game_type(C);
    apply(&mut g, |v| (v.allow_commands, v.force_mode) = (false, false));
    assert_eq!((g.player.mode, g.lv.default_mode), (S, S), "允许命令先于强制模式");

    // 强制模式在默认模式前面：改默认模式时已经不强制了
    let (mut g, _) = game(false);
    apply(&mut g, |v| (v.force_mode, v.default_mode) = (false, P));
    assert_eq!((g.player.mode, g.lv.default_mode), (S, P), "强制模式先于默认模式");

    // 默认模式在个人模式前面
    let (mut g, _) = game(false);
    apply(&mut g, |v| (v.default_mode, v.personal_mode) = (P, C));
    assert_eq!((g.player.mode, g.lv.default_mode), (C, P), "默认模式先于个人模式");

    // 个人模式在来客权限前面：改来客权限会再照默认模式算一遍
    let (mut g, _) = game(false);
    g.lan.guest_commands = true;
    apply(&mut g, |v| (v.personal_mode, v.guest_commands) = (C, false));
    assert_eq!((g.player.mode, g.lan.guest_commands), (S, false), "个人模式先于来客权限");
}

// ---------------- 来客权限和强制模式 ----------------

// open-to-lan / 世界选项页的多人游戏一节 / （补充）强制模式关着时，不改没有权限的玩家的模式
#[test]
fn 不强制时不改没权限玩家的模式() {
    let (mut g, _) = game(true);
    g.set_personal_game_type(GameMode::Creative);
    g.set_force_mode(false);
    g.set_world_allow_commands(false);
    g.set_world_game_type(GameMode::Spectator);
    assert_eq!(g.player.mode, GameMode::Creative, "不强制时都不该换");
    // 打开的当时就换成默认模式（`setForceGameMode`）
    g.set_force_mode(true);
    assert_eq!(g.player.mode, GameMode::Spectator);
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）强制模式不管有权限的玩家
#[test]
fn 强制时不动有权限的玩家() {
    let (mut g, _) = game(true);
    g.set_personal_game_type(GameMode::Creative);
    g.set_force_mode(false);
    g.set_force_mode(true);
    g.set_guest_commands(true);
    assert_eq!((g.player.mode, g.lv.default_mode), (GameMode::Creative, GameMode::Survival));
}

// open-to-lan / 世界选项页的多人游戏一节 / （补充）来客的命令权限只给来客，不给房主
#[test]
fn 来客权限不给房主() {
    let (mut g, _) = game(false);
    g.set_guest_commands(true);
    let now = g.world_options();
    assert_eq!((now.guest_commands, now.allow_commands, now.gamemaster), (true, false, false));
    assert!(unknown(&run(&mut g, "/time set day")));
}
