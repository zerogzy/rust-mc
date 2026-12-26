//! 场景测试：聊天和信息类的命令（openspec 变更 commands-chat，specs/commands-chat/spec.md）。
//!
//! 管 6 条需求：「help 列出能用的指令」（「聊天栏里有模组的」「不允许作弊时」两个场景在客户端测）、「list 命令」「me 命令」
//! 「msg、tell、w 命令」「version 命令」「fetchprofile 命令」。
//!
//! 用 `modtest::commandhost::CommandGame`：文字不翻译，是 `键(参数…)`；聊天栏的话在 `host.chat`，命令的反馈在
//! `Outcome::feedback`。期望值照规格和 26.3 的 `HelpCommand`、`ListPlayersCommand`、`EmoteCommands`、`MsgCommand`、
//! `VersionCommand`、`FetchProfileCommand`，次序照 `Commands` 的构造函数。

use glam::DVec3;
use modtest::commandhost::{CommandGame, text};
use sim::hooks::command::{CommandError, Feedback, PLAYER_NAME, PermissionLevel};
use sim::mob::Kind;

// ---------------- 辅助 ----------------

const ALL: PermissionLevel = PermissionLevel::All;
const GM: PermissionLevel = PermissionLevel::Gamemasters;
const OWNER: PermissionLevel = PermissionLevel::Owners;

/// `ChatFormatting.GRAY`、`ChatFormatting.RED` 的颜色。
const GRAY: Option<u32> = Some(0xAAAAAA);
const RED: Option<u32> = Some(0xFF5555);

/// 离线玩家 `Player` 的 UUID：`UUID.nameUUIDFromBytes("OfflinePlayer:Player")`，另外算好的。
const PLAYER_UUID: &str = "a01e3843-e521-3998-958a-f459800e4d11";

/// 执行一行，要成功：没有错误，正好一个成功的结果。得到返回值和反馈的字。
fn go(c: &mut CommandGame, level: PermissionLevel, line: &str) -> (i32, Vec<String>) {
    let o = c.run_as(level, line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results.len(), 1, "{line} 的结果不是正好一个：{:?}", o.results);
    assert!(o.results[0].0, "{line} 没有成功：{:?}", o.results);
    (o.results[0].1, o.feedback.iter().map(text).collect())
}

/// 执行一行，要报错，得到那个错误；不能有成功的结果和成功的反馈，聊天栏不能多出来。
fn bad(c: &mut CommandGame, level: PermissionLevel, line: &str) -> CommandError {
    let before = c.host.chat.len();
    let o = c.run_as(level, line);
    let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
    assert!(o.results.iter().all(|r| !r.0), "{line} 报了错还有成功的结果：{:?}", o.results);
    // 错误自己的字是 `Failure`（`sendFailure`），不算
    assert!(o.feedback.iter().all(|f| matches!(f, Feedback::Failure(_))), "{line} 报了错还有成功的反馈：{:?}", o.feedback);
    assert_eq!(c.host.chat.len(), before, "{line} 报了错，聊天栏多了：{:?}", c.host.chat);
    e
}

/// 执行一行，要报错，得到语言键。
fn key(c: &mut CommandGame, level: PermissionLevel, line: &str) -> String {
    bad(c, level, line).key().unwrap_or("").to_string()
}

/// 取出聊天栏里的话，清空。
fn chat(c: &mut CommandGame) -> Vec<(String, Option<u32>)> {
    std::mem::take(&mut c.host.chat)
}

/// 用法的第一个词是不是这条命令（`/say <message>` 是 `say`）。
fn is_command(line: &str, name: &str) -> bool {
    line.strip_prefix('/').and_then(|l| l.split(' ').next()) == Some(name)
}

/// 这条命令在第几行；要正好一行。
fn row(lines: &[String], name: &str) -> usize {
    let at: Vec<usize> = (0..lines.len()).filter(|&i| is_command(&lines[i], name)).collect();
    assert_eq!(at.len(), 1, "{name} 不是正好一行：{lines:?}");
    at[0]
}

// ---------------- help 命令 ----------------

// commands-chat / help 列出能用的指令 /只列有权限的
#[test]
fn help_lists_only_permitted() {
    let mut c = CommandGame::new();
    let (n, lines) = go(&mut c, ALL, "help");
    for want in ["/help [<command>]", "/list [uuids]", "/me <action>"] {
        assert_eq!(lines.iter().filter(|l| *l == want).count(), 1, "{want}：{lines:?}");
    }
    for no in ["setblock", "gamemode"] {
        assert!(!lines.iter().any(|l| is_command(l, no)), "0 级不该有 {no}：{lines:?}");
    }
    assert!(lines.iter().all(|l| l.starts_with('/')), "{lines:?}");
    assert_eq!(n as usize, lines.len());

    // 对照：2 级有这两条，返回值还是行数
    let (n, more) = go(&mut c, GM, "help");
    row(&more, "setblock");
    row(&more, "gamemode");
    assert_eq!(n as usize, more.len());
    assert!(more.len() > lines.len());
}

// commands-chat / help 列出能用的指令 /一条命令的用法
#[test]
fn help_one_command() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, OWNER, "help list"), (1, vec!["/list [uuids]".to_string()]));
}

// commands-chat / help 列出能用的指令 /没有这条命令
#[test]
fn help_unknown_command() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, OWNER, "help nosuch"), "commands.help.failed");
}

// commands-chat / help 列出能用的指令 /没有权限的命令
#[test]
fn help_command_without_permission() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, ALL, "help setblock"), "commands.help.failed");
    // 对照：有权限时查得到
    assert!(go(&mut c, GM, "help setblock").0 > 0);
}

// commands-chat / help 列出能用的指令 /边界：次序是原版注册的次序
#[test]
fn help_order_is_vanilla() {
    let mut c = CommandGame::new();
    let (_, lines) = go(&mut c, OWNER, "help");
    // `Commands` 构造函数里的先后，只挑几条
    let names = ["execute", "clear", "me", "gamemode", "help", "list", "msg", "tell", "w", "say", "version", "setblock"];
    let rows: Vec<usize> = names.iter().map(|n| row(&lines, n)).collect();
    assert!(rows.is_sorted(), "次序不对：{names:?} 在第 {rows:?} 行");
}

// commands-chat / help 列出能用的指令 /边界：引擎还没做的部分不列（整条没做的命令已经没有了，只剩 `data modify … compute`）
#[test]
fn help_skips_undone_commands() {
    let mut c = CommandGame::new();
    let (_, lines) = go(&mut c, OWNER, "help data modify storage a:b c set");
    assert!(lines.iter().any(|l| l.contains("value <value>")), "前提：列的是 set 往下的来源：{lines:?}");
    assert!(!lines.iter().any(|l| l.contains("compute")), "{lines:?}");
    // 做完了的 `experience`、`xp` 要列
    let (_, lines) = go(&mut c, OWNER, "help");
    for name in ["experience", "xp"] {
        row(&lines, name);
    }
    // 0 级：没有权限的不列；`trigger` 谁都能用，要列
    let (_, lines) = go(&mut c, ALL, "help");
    assert!(!lines.iter().any(|l| is_command(l, "experience")), "{lines:?}");
    assert!(lines.iter().any(|l| is_command(l, "trigger")), "{lines:?}");
}

// commands-chat / help 列出能用的指令 /边界：宿主别的指令接在最后，也能单独查
#[test]
fn help_appends_host_commands() {
    let mut c = CommandGame::new();
    let (before, own) = go(&mut c, GM, "help");
    c.host.more_usage = vec![
        ("heal".to_string(), vec!["heal [<player>]".to_string()]),
        ("rmctest".to_string(), vec!["rmctest a".to_string(), "rmctest b <n>".to_string()]),
    ];
    let (n, lines) = go(&mut c, GM, "help");
    let mut want = own;
    want.extend(["/heal [<player>]", "/rmctest a", "/rmctest b <n>"].map(String::from));
    assert_eq!(lines, want);
    assert_eq!(n, before + 3);

    assert_eq!(go(&mut c, GM, "help heal"), (1, vec!["/heal [<player>]".to_string()]));
    assert_eq!(go(&mut c, GM, "help rmctest"), (2, vec!["/rmctest a".to_string(), "/rmctest b <n>".to_string()]));
    // 两边都没有的照样报错
    assert_eq!(key(&mut c, GM, "help nosuch"), "commands.help.failed");
}

// commands-chat / help 列出能用的指令 /边界：几层参数接着写
#[test]
fn help_msg_usage() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, ALL, "help msg"), (1, vec!["/msg <targets> <message>".to_string()]));
}

// commands-chat / help 列出能用的指令 /边界：重定向的节点自己没有子节点，一行也没有
#[test]
fn help_redirected_command() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, ALL, "help tell"), (0, vec![]));
    assert_eq!(go(&mut c, ALL, "help w"), (0, vec![]));
    // 总表里写成 `-> msg`
    let (_, lines) = go(&mut c, ALL, "help");
    assert_eq!(lines[row(&lines, "tell")], "/tell -> msg");
    assert_eq!(lines[row(&lines, "w")], "/w -> msg");
}

// ---------------- list 命令 ----------------

// commands-chat / list 命令 / 单人
#[test]
fn list_single_player() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, ALL, "list"), (1, vec![format!("commands.list.players(1, 8, {PLAYER_NAME})")]));
}

// commands-chat / list 命令 / 带 UUID
#[test]
fn list_uuids() {
    let mut c = CommandGame::new();
    assert_eq!(PLAYER_NAME, "Player", "PLAYER_UUID 是按这个名字算的");
    let want = format!("commands.list.players(1, 8, commands.list.nameAndId({PLAYER_NAME}, {PLAYER_UUID}))");
    assert_eq!(go(&mut c, ALL, "list uuids"), (1, vec![want]));
}

// commands-chat / list 命令 / 多写了字
#[test]
fn list_extra_word() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, ALL, "list foo"), "command.unknown.argument");
}

// commands-chat / list 命令、msg 命令 / 边界：规则 send_command_feedback 关着时 list 没有反馈，msg 照样出两行
#[test]
fn feedback_rule_off() {
    let mut c = CommandGame::new();
    go(&mut c, GM, "gamerule send_command_feedback false");
    chat(&mut c);
    assert_eq!(go(&mut c, ALL, "list"), (1, vec![]));
    assert_eq!(chat(&mut c), vec![]);
    assert_eq!(go(&mut c, GM, "msg @s 你好"), (1, vec![]));
    assert_eq!(chat(&mut c), whisper("你好"));
}

// ---------------- me 命令 ----------------

// commands-chat / me 命令 / 说一句
#[test]
fn me_says_one_line() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, ALL, "me 挥挥手"), (1, vec![]), "没有别的反馈");
    assert_eq!(chat(&mut c), vec![(format!("chat.type.emote({PLAYER_NAME}, 挥挥手)"), None)]);
}

// commands-chat / me 命令 / 有权限时解析选择器
#[test]
fn me_resolves_selector_with_permission() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "me 看着 @s").0, 1);
    assert_eq!(chat(&mut c), vec![(format!("chat.type.emote({PLAYER_NAME}, 看着 {PLAYER_NAME})"), None)]);
}

// commands-chat / me 命令 / 没有权限时当原文
#[test]
fn me_keeps_selector_without_permission() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, ALL, "me 看着 @s").0, 1);
    assert_eq!(chat(&mut c), vec![(format!("chat.type.emote({PLAYER_NAME}, 看着 @s)"), None)]);
}

// commands-chat / me 命令 / 太长
#[test]
fn me_too_long() {
    let mut c = CommandGame::new();
    // `bad` 里查了聊天栏没有多出来
    let e = bad(&mut c, ALL, &format!("me {}", "字".repeat(257)));
    assert_eq!(e.key(), Some("argument.message.too_long"));
    assert_eq!(e.args(), ["257", "256"]);
    // `getRemainingLength` 是 Java 的 `String.length`：一个表情算 2
    let e = bad(&mut c, ALL, &format!("me {}", "😀".repeat(129)));
    assert_eq!(e.args(), ["258", "256"]);
}

// commands-chat / me 命令 / 边界：正好 256 个字能过
#[test]
fn me_longest() {
    let mut c = CommandGame::new();
    let words = "字".repeat(256);
    assert_eq!(go(&mut c, ALL, &format!("me {words}")).0, 1);
    assert_eq!(chat(&mut c), vec![(format!("chat.type.emote({PLAYER_NAME}, {words})"), None)]);
}

// ---------------- msg、tell、w 命令 ----------------

/// 发给自己的两行：先是发出去的，再是收到的，都是灰色。
fn whisper(words: &str) -> Vec<(String, Option<u32>)> {
    ["outgoing", "incoming"].map(|k| (format!("commands.message.display.{k}({PLAYER_NAME}, {words})"), GRAY)).to_vec()
}

// commands-chat / msg、tell、w 命令 / 发给自己
#[test]
fn msg_to_self() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "msg @s 你好"), (1, vec![]));
    assert_eq!(chat(&mut c), whisper("你好"));
    // 不到 2 级写玩家名
    assert_eq!(go(&mut c, ALL, &format!("msg {PLAYER_NAME} 你好")), (1, vec![]));
    assert_eq!(chat(&mut c), whisper("你好"));
}

// commands-chat / msg、tell、w 命令 / 另外两个名字
#[test]
fn tell_and_w_are_msg() {
    for name in ["tell", "w"] {
        let mut c = CommandGame::new();
        assert_eq!(go(&mut c, GM, &format!("{name} @s 你好")), (1, vec![]), "{name}");
        assert_eq!(chat(&mut c), whisper("你好"), "{name}");
        assert_eq!(go(&mut c, ALL, &format!("{name} {PLAYER_NAME} 你好")), (1, vec![]), "{name}");
        assert_eq!(chat(&mut c), whisper("你好"), "{name}");
    }
}

// commands-chat / msg、tell、w 命令 / 没有这个人
#[test]
fn msg_nobody() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, GM, "msg Nobody 你好"), "argument.entity.notfound.player");
    assert_eq!(key(&mut c, ALL, "msg Nobody 你好"), "argument.entity.notfound.player");
}

// commands-chat / msg、tell、w 命令 / 没有权限时不能用选择器
#[test]
fn msg_selector_without_permission() {
    let mut c = CommandGame::new();
    for name in ["msg", "tell", "w"] {
        assert_eq!(key(&mut c, ALL, &format!("{name} @a 你好")), "argument.entity.selector.not_allowed", "{name}");
        // 解析到 `@` 就报，不看后面写得对不对
        assert_eq!(key(&mut c, ALL, &format!("{name} @a[nosuch=1] 你好")), "argument.entity.selector.not_allowed", "{name}");
    }
}

// ---------------- version 命令 ----------------

// commands-chat / version 命令 / 单人
#[test]
fn version_single_player() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, ALL, "version"), (1, vec![]));
    let said = chat(&mut c);
    assert!(said.iter().all(|l| l.1.is_none()), "没有颜色：{said:?}");
    let mut lines: Vec<String> = said.into_iter().map(|l| l.0).collect();
    assert_eq!(lines.len(), 10, "{lines:?}");
    // 时间的写法跟着时区走，只看有没有
    let built = lines.remove(6);
    assert!(built.starts_with("commands.version.build_time(") && built.contains("2026"), "{built}");
    let want = [
        "commands.version.header",
        "commands.version.id(26.3)",
        "commands.version.name(26.3)",
        "commands.version.data(5023)",
        "commands.version.series(main)",
        "commands.version.protocol(777, 0x309)",
        "commands.version.pack.resource(97.1)",
        "commands.version.pack.data(121.0)",
        "commands.version.stable.yes",
    ];
    assert_eq!(lines, want);
}

// commands-chat / version 命令 / 专用服务器上没有权限
#[test]
fn version_dedicated_needs_permission() {
    let mut c = CommandGame::dedicated();
    assert_eq!(key(&mut c, ALL, "version"), "command.unknown.command");
    // 对照：2 级能用
    assert_eq!(go(&mut c, GM, "version").0, 1);
    assert_eq!(chat(&mut c).len(), 10);
}

// ---------------- fetchprofile 命令 ----------------

// commands-chat / fetchprofile 命令 / 自己的档案
#[test]
fn fetchprofile_self() {
    let mut c = CommandGame::new();
    let (n, lines) = go(&mut c, GM, "fetchprofile entity @s");
    assert_eq!(n, 1);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with(&format!("commands.fetchprofile.entity.success({PLAYER_NAME}, ")), "{lines:?}");
    // 四个方括号，次序照原版
    let at: Vec<Option<usize>> = ["copy_component", "give_item", "summon_mannequin", "copy_text"].iter().map(|k| lines[0].find(&format!("[commands.fetchprofile.{k}"))).collect();
    assert!(at.iter().all(Option::is_some) && at.is_sorted(), "{lines:?}");
}

// commands-chat / fetchprofile 命令 / 不是玩家
#[test]
fn fetchprofile_pig() {
    let mut c = CommandGame::new();
    c.mob(Kind::Pig, DVec3::new(3.5, 64.0, 0.5));
    assert_eq!(key(&mut c, GM, "fetchprofile entity @e[type=pig,limit=1]"), "commands.fetchprofile.no_profile");
}

// commands-chat / fetchprofile 命令 / 按名字查不到
#[test]
fn fetchprofile_unknown_name() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "fetchprofile name Somebody"), (1, vec![]));
    assert_eq!(chat(&mut c), vec![("commands.fetchprofile.name.failure(Somebody)".to_string(), RED)]);
}

// commands-chat / fetchprofile 命令 / 编号写错
#[test]
fn fetchprofile_bad_id() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, GM, "fetchprofile id xyz"), "argument.uuid.invalid");
}

// commands-chat / fetchprofile 命令 / 边界：编号写对了也查不到，反馈里是 `UUID.toString` 的写法
#[test]
fn fetchprofile_unknown_id() {
    let mut c = CommandGame::new();
    assert_eq!(go(&mut c, GM, "fetchprofile id 1-2-3-4-5"), (1, vec![]));
    assert_eq!(chat(&mut c), vec![("commands.fetchprofile.id.failure(00000001-0002-0003-0004-000000000005)".to_string(), RED)]);
}

// commands-chat / fetchprofile 命令 / 边界：要 2 级
#[test]
fn fetchprofile_needs_permission() {
    let mut c = CommandGame::new();
    assert_eq!(key(&mut c, ALL, "fetchprofile entity @s"), "command.unknown.command");
}
