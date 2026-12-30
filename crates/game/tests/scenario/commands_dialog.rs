//! 场景测试：`/dialog` 和对话框的写法（openspec 变更 commands-display，`specs/commands-display/spec.md`「对话框命令」，
//! 和「对话框界面」里解析出来就能看的部分）。
//!
//! 命令都从 `Game::command` 发，外面套一层 `execute store`，成没成、返回几从记分板读；反馈用假翻译，得到 `键(参数, 参数)`。
//! 打开、关掉了什么看 `game.cmd.dialogs`。数据包写在 `rmc-test-` 开头的临时目录里，读完就删；不读官方 jar。
//! 期望值照原版 26.3 的 `DialogCommand`、`ResourceOrIdArgument`、`server/dialog/*`、`StringTemplate`、`HolderSetCodec`。

use game::access::EditWorld;
use game::command::{RED, WHITE};
use game::{Game, NoHost};
use glam::DVec3;
use sim::Blocks;
use sim::commands::Commands;
use sim::commands::dialog::{Action, After, Body, Button, Choice, Control, Dialog, Kind, Link, Listed, Range};
use sim::commands::nbt::Tag;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::player::GameMode;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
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

/// 临时的 `datapacks` 目录，丢掉时删掉。
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-game-dialog-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建不了临时目录");
        Self(dir)
    }

    /// 在数据包 `pack` 里写 `data/<path>`。
    fn write(&self, pack: &str, path: &str, content: &str) {
        let root = self.0.join(pack);
        let file = root.join("data").join(path);
        std::fs::create_dir_all(file.parent().expect("有上级目录")).expect("建不了目录");
        std::fs::write(root.join("pack.mcmeta"), r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#).expect("写不了 pack.mcmeta");
        std::fs::write(file, content).expect("写不了文件");
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 生存玩家站在平地上，允许命令；数据包里有这些文件：(包, `data/` 下的路径, 内容)。
fn start_with(files: &[(&str, &str, &str)]) -> (Game, Flat) {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    (g.player.on_ground, g.spawned, g.allow_commands) = (true, true, true);
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    let dir = Temp::new();
    for (pack, path, content) in files {
        dir.write(pack, path, content);
    }
    g.cmd.engine = Commands::new(Some(dir.0.clone()), &g.lv.hooks);
    let mut w = Flat::default();
    plain(&mut g, &mut w, "scoreboard objectives add t dummy");
    (g, w)
}

fn start() -> (Game, Flat) {
    start_with(&[])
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

/// 要解析就不过：报的什么（不带参数）。界面不能变。
fn bad(g: &mut Game, w: &mut Flat, line: &str) -> String {
    let (done, value, lines) = run(g, w, line);
    assert_eq!((done, value), (None, UNSET), "{line} 应解析不过：{lines:?}");
    assert_eq!(lines[0].1, RED, "{line}：{lines:?}");
    assert!(g.cmd.dialogs.is_empty(), "{line}：报错时界面不该变");
    lines[0].0.split('(').next().unwrap().to_string()
}

const SHOWN: &str = "commands.dialog.show.single(Player)";
const CLEARED: &str = "commands.dialog.clear.single(Player)";
const NOT_PARSED: &str = "argument.resource_or_id.failed_to_parse";

/// 打开 `what`（id 或者内容），要成功，得到打开的那个对话框。
fn open(g: &mut Game, w: &mut Flat, what: &str) -> Arc<Dialog> {
    assert_eq!(ok(g, w, &format!("dialog show @s {what}")), (1, SHOWN.to_string()), "{what}");
    let mut list = std::mem::take(&mut g.cmd.dialogs);
    assert_eq!(list.len(), 1, "{what}：应正好打开一个");
    list.remove(0).unwrap_or_else(|| panic!("{what}：应是打开，不是关掉"))
}

/// 新开一局，打开写在命令里的对话框。
fn read(what: &str) -> Arc<Dialog> {
    let (mut g, mut w) = start();
    open(&mut g, &mut w, what)
}

/// 这些都要报"读不懂"。
fn all_rejected(list: &[&str]) {
    let (mut g, mut w) = start();
    for what in list {
        assert_eq!(bad(&mut g, &mut w, &format!("dialog show @s {what}")), NOT_PARSED, "{what}");
    }
}

/// 一个 `notice`，多写这几个键。
fn notice(more: &str) -> String {
    format!("{{type:notice,title:t,{more}}}")
}

/// 一个 `notice`，按钮的动作是这个。
fn with_action(action: &str) -> String {
    notice(&format!("action:{{label:x,action:{action}}}"))
}

/// 读一个动作。
fn action(what: &str) -> Action {
    let d = read(&with_action(what));
    let Kind::Notice(Button { action: Some(a), .. }) = &d.kind else { panic!("{what}：应是带动作的 notice：{d:?}") };
    a.clone()
}

/// 读一个输入：名字、标签、内容。
fn input(what: &str) -> (String, Tag, Control) {
    let d = read(&notice(&format!("inputs:[{what}]")));
    let [i] = &d.inputs[..] else { panic!("{what}：应正好一个输入：{d:?}") };
    (i.key.clone(), i.label.clone(), i.control.clone())
}

fn s(text: &str) -> Tag {
    Tag::String(text.into())
}

/// 只有字的按钮，宽是默认的。
fn button(label: &str) -> Button {
    Button { label: s(label), tooltip: None, width: 150, action: None }
}

/// 这些对话框的标题。
fn titles(list: &[Arc<Dialog>]) -> Vec<&str> {
    list.iter().map(|d| d.title.as_str().expect("标题应是字符串")).collect()
}

const HI: &str = r#"{"type":"minecraft:notice","title":"hi"}"#;

// ---------------- 命令 ----------------

// commands-display / 对话框命令 / 按 id 打开（边界：要 2 级权限）
#[test]
fn needs_gamemaster_level() {
    let (mut g, mut w) = start_with(&[("a", "rmc/dialog/hi.json", HI)]);
    for line in ["dialog show @s rmc:hi", "dialog clear @s"] {
        let e = g.execute(line, PermissionLevel::Moderators, &mut w).error.unwrap_or_else(|| panic!("{line} 1 级权限不该能用"));
        assert_eq!(e.key(), Some("command.unknown.command"), "{line}");
        assert!(g.cmd.dialogs.is_empty(), "{line}：没权限时界面不该变");
        let e = g.execute(line, PermissionLevel::Gamemasters, &mut w).error;
        assert!(e.is_none(), "{line} 2 级权限应能用：{e:?}");
        assert_eq!(std::mem::take(&mut g.cmd.dialogs).len(), 1, "{line}");
    }
}

// commands-display / 对话框命令 / 按 id 打开
#[test]
fn show_by_id() {
    let (mut g, mut w) = start_with(&[
        ("a", "rmc/dialog/hi.json", HI),
        ("a", "rmc/dialog/sub/deep.json", r#"{"type":"notice","title":"deep"}"#),
        ("a", "minecraft/dialog/own.json", r#"{"type":"notice","title":"own"}"#),
    ]);
    // 不写命名空间是 minecraft
    for (id, title) in [("rmc:hi", "hi"), ("rmc:sub/deep", "deep"), ("minecraft:own", "own"), ("own", "own")] {
        assert_eq!(open(&mut g, &mut w, id).title, s(title), "{id}");
    }
}

// commands-display / 对话框命令 / 按 id 打开（边界：两个包都有时用后面那个包的）
#[test]
fn later_pack_wins() {
    let (mut g, mut w) = start_with(&[("a", "rmc/dialog/hi.json", HI), ("b", "rmc/dialog/hi.json", r#"{"type":"notice","title":"b"}"#)]);
    assert_eq!(open(&mut g, &mut w, "rmc:hi").title, s("b"));
}

// commands-display / 对话框命令 / 写在命令里
#[test]
fn show_inline() {
    let d = read(r#"{type:"minecraft:notice",title:"你好"}"#);
    assert_eq!(d.title, s("你好"));
    let Kind::Notice(b) = &d.kind else { panic!("应是 notice：{d:?}") };
    // `NoticeDialog.DEFAULT_ACTION`：gui.ok，宽 150，没有动作
    assert_eq!(b.label.as_compound().and_then(|c| c.get("translate")).and_then(Tag::as_str), Some("gui.ok"), "默认的按钮是“确定”");
    assert_eq!((b.width, &b.tooltip, &b.action), (150, &None, &None));
    // `CommonDialogData` 的默认值
    assert_eq!((d.escape, d.pause, d.after, &d.external_title), (true, true, After::Close, &None));
    assert!(d.body.is_empty() && d.inputs.is_empty());
}

// commands-display / 对话框命令 / 没有这个 id
#[test]
fn unknown_id() {
    let (mut g, mut w) = start_with(&[("a", "rmc/dialog/hi.json", HI)]);
    assert_eq!(bad(&mut g, &mut w, "dialog show @s rmc:none"), "argument.resource_or_id.no_such_element");
    let e = g.execute("dialog show @s rmc:none", PermissionLevel::Gamemasters, &mut w).error.expect("应报错");
    assert_eq!(e.args(), ["rmc:none", "minecraft:dialog"]);
    // 开着别的时，报错不关掉它
    open(&mut g, &mut w, "rmc:hi");
    bad(&mut g, &mut w, "dialog show @s hi");
}

// commands-display / 对话框命令 / 写错了
#[test]
fn malformed_dialogs() {
    all_rejected(&[
        "{type:nope,title:t}",
        "{title:t}",
        "{type:notice}",
        "{type:notice,title:5}",
        "{type:confirmation,title:t,no:{label:n}}",
        "{type:confirmation,title:t,yes:{label:y}}",
        "{type:multi_action,title:t}",
        "{type:multi_action,title:t,actions:[]}",
        "{type:multi_action,title:t,actions:[{label:a}],columns:0}",
        "{type:dialog_list,title:t}",
        "{type:dialog_list,title:t,dialogs:[],button_width:0}",
        "{type:server_links,title:t,columns:-1}",
        "{type:server_links,title:t,button_width:1025}",
        // 按钮
        "{type:notice,title:t,action:{width:20}}",
        "{type:notice,title:t,action:{label:x,width:0}}",
        "{type:notice,title:t,action:{label:x,width:1025}}",
    ]);
}

// commands-display / 对话框命令 / 关掉
#[test]
fn clear_closes() {
    let (mut g, mut w) = start_with(&[("a", "rmc/dialog/hi.json", HI)]);
    ok(&mut g, &mut w, "dialog show @s rmc:hi");
    assert_eq!(ok(&mut g, &mut w, "dialog clear @s"), (1, CLEARED.to_string()));
    // 没有开着的也照样发、照样算成功
    assert_eq!(ok(&mut g, &mut w, "dialog clear @a"), (1, CLEARED.to_string()));
    let seen: Vec<Option<Tag>> = g.cmd.dialogs.iter().map(|d| d.as_ref().map(|d| d.title.clone())).collect();
    assert_eq!(seen, [Some(s("hi")), None, None]);
}

// commands-display / 对话框命令 / 按 id 打开（边界：选不中玩家）
#[test]
fn targets_must_be_players() {
    let (mut g, mut w) = start_with(&[("a", "rmc/dialog/hi.json", HI)]);
    for line in ["dialog show @e rmc:hi", "dialog clear @e"] {
        assert_eq!(bad(&mut g, &mut w, line), "argument.player.entities", "{line}");
    }
    for line in ["dialog show @a[name=nobody] rmc:hi", "dialog clear @a[name=nobody]"] {
        assert_eq!(fail(&mut g, &mut w, line), "argument.entity.notfound.player", "{line}");
        assert!(g.cmd.dialogs.is_empty(), "{line}");
    }
    assert_eq!(ok(&mut g, &mut w, "dialog show Player rmc:hi").0, 1);
}

// ---------------- 五种类型 ----------------

// commands-display / 对话框界面 / 五种类型：confirmation
#[test]
fn reads_confirmation() {
    let d = read("{type:confirmation,title:t,external_title:out,can_close_with_escape:false,pause:false,yes:{label:y,tooltip:tip,width:1024},no:{label:n,action:{type:run_command,command:\"say n\"}}}");
    let no = Button { action: Some(Action::RunCommand("say n".into())), ..button("n") };
    assert_eq!(d.kind, Kind::Confirmation(Button { tooltip: Some(s("tip")), width: 1024, ..button("y") }, no));
    assert_eq!((&d.external_title, d.escape, d.pause), (&Some(s("out")), false, false));
}

// commands-display / 对话框界面 / 五种类型：multi_action
#[test]
fn reads_multi_action() {
    let d = read("{type:multi_action,title:t,actions:[{label:a},{label:b},{label:c}]}");
    assert_eq!(d.kind, Kind::MultiAction { actions: vec![button("a"), button("b"), button("c")], exit: None, columns: 2 });
    let d = read("{type:\"minecraft:multi_action\",title:t,actions:[{label:a}],columns:5,exit_action:{label:bye,width:200}}");
    assert_eq!(d.kind, Kind::MultiAction { actions: vec![button("a")], exit: Some(Button { width: 200, ..button("bye") }), columns: 5 });
}

// commands-display / 对话框界面 / 五种类型：server_links
#[test]
fn reads_server_links() {
    assert_eq!(read("{type:server_links,title:t}").kind, Kind::ServerLinks { exit: None, columns: 2, width: 150 });
    let d = read("{type:server_links,title:t,columns:1,button_width:310,exit_action:{label:back}}");
    assert_eq!(d.kind, Kind::ServerLinks { exit: Some(button("back")), columns: 1, width: 310 });
}

// commands-display / 对话框界面 / 五种类型：dialog_list（一个、几个、名字和直接写的混着）
#[test]
fn reads_dialog_list() {
    let (mut g, mut w) = start_with(&[("a", "rmc/dialog/a.json", r#"{"type":"notice","title":"a"}"#), ("a", "rmc/dialog/b.json", r#"{"type":"notice","title":"b"}"#)]);
    for (dialogs, want) in [
        ("\"rmc:b\"", vec!["b"]),
        ("[\"rmc:b\",\"rmc:a\"]", vec!["b", "a"]),
        ("{type:notice,title:in}", vec!["in"]),
        ("[\"rmc:a\",{type:notice,title:in},\"rmc:b\"]", vec!["a", "in", "b"]),
        ("[]", vec![]),
    ] {
        let d = open(&mut g, &mut w, &format!("{{type:dialog_list,title:t,dialogs:{dialogs}}}"));
        let Kind::List { dialogs: list, exit: None, columns: 2, width: 150 } = &d.kind else { panic!("{dialogs}：{d:?}") };
        assert_eq!(titles(&g.cmd.engine.dialogs().listed(list)), want, "{dialogs}");
    }
    // 提到没有的
    for dialogs in ["\"rmc:none\"", "[\"rmc:a\",\"rmc:none\"]", "[{type:notice}]"] {
        assert_eq!(bad(&mut g, &mut w, &format!("dialog show @s {{type:dialog_list,title:t,dialogs:{dialogs}}}")), NOT_PARSED, "{dialogs}");
    }
}

// commands-display / 对话框界面 / 按 Esc（退出动作是哪个：`onCancel`）
#[test]
fn escape_action() {
    let quit = "{label:q,action:{type:run_command,command:q}}";
    let other = "{label:o,action:{type:run_command,command:o}}";
    for what in [
        format!("{{type:notice,title:t,action:{quit}}}"),
        format!("{{type:confirmation,title:t,yes:{other},no:{quit}}}"),
        format!("{{type:multi_action,title:t,actions:[{other}],exit_action:{quit}}}"),
        format!("{{type:dialog_list,title:t,dialogs:[],exit_action:{quit}}}"),
        format!("{{type:server_links,title:t,exit_action:{quit}}}"),
    ] {
        assert_eq!(read(&what).on_cancel(), Some(&Action::RunCommand("q".into())), "{what}");
    }
    for what in [
        "{type:notice,title:t}".to_string(),
        format!("{{type:confirmation,title:t,yes:{other},no:{{label:n}}}}"),
        format!("{{type:multi_action,title:t,actions:[{other}]}}"),
        format!("{{type:multi_action,title:t,actions:[{other}],exit_action:{{label:x}}}}"),
    ] {
        assert_eq!(read(&what).on_cancel(), None, "{what}");
    }
}

// commands-display / 对话框界面 / 不关（`after_action` 的三种写法；会暂停游戏的不能是 none）
#[test]
fn after_action() {
    for (more, want) in [
        ("after_action:close", After::Close),
        ("after_action:wait_for_response", After::Wait),
        ("after_action:none,pause:false", After::None),
        ("after_action:wait_for_response,pause:false", After::Wait),
    ] {
        assert_eq!(read(&notice(more)).after, want, "{more}");
    }
    all_rejected(&[&notice("after_action:none"), &notice("after_action:none,pause:true"), &notice("after_action:stay")]);
}

// ---------------- 正文 ----------------

// commands-display / 对话框界面 / 正文的文字
#[test]
fn reads_message_body() {
    let text = |t: Tag, width| Body::Message { text: t, width };
    // 只有一个时可以不写成列表
    assert_eq!(read(&notice("body:{type:plain_message,contents:hi}")).body, [text(s("hi"), 200)]);
    let d = read(&notice("body:[{type:\"minecraft:plain_message\",contents:a,width:1},{type:plain_message,contents:{text:b,color:red},width:1024}]"));
    let [Body::Message { width: 1, .. }, Body::Message { text: b, width: 1024 }] = &d.body[..] else { panic!("{:?}", d.body) };
    assert_eq!(b.as_compound().and_then(|c| c.get("color")).and_then(Tag::as_str), Some("red"), "颜色要留着");
    assert!(read(&notice("body:[]")).body.is_empty());
    all_rejected(&[
        &notice("body:{type:plain_message}"),
        &notice("body:{type:nope,contents:a}"),
        &notice("body:{contents:a}"),
        &notice("body:hi"),
        &notice("body:{type:plain_message,contents:a,width:0}"),
        &notice("body:[{type:plain_message,contents:a},{type:plain_message}]"),
    ]);
}

// commands-display / 对话框界面 / 正文的物品
#[test]
fn reads_item_body() {
    let d = read(&notice("body:{type:item,item:{id:\"minecraft:diamond\",count:3}}"));
    assert_eq!(d.body, [Body::Item { item: Stack::named("diamond", 3), text: None, count: true, tooltip: true, size: [16, 16] }]);
    assert!(Stack::named("diamond", 3).is_some(), "前提：引擎有钻石");
    // 旁边的字可以直接写，也可以带宽度
    for (description, want) in [("hi", (s("hi"), 200)), ("{contents:hi,width:50}", (s("hi"), 50))] {
        let d = read(&notice(&format!(
            "body:{{type:item,item:{{id:diamond}},description:{description},show_decorations:false,show_tooltip:false,width:256,height:1}}"
        )));
        assert_eq!(d.body, [Body::Item { item: Stack::named("diamond", 1), text: Some(want), count: false, tooltip: false, size: [256, 1] }], "{description}");
    }
    all_rejected(&[
        &notice("body:{type:item}"),
        &notice("body:{type:item,item:{count:1}}"),
        &notice("body:{type:item,item:{id:diamond},width:257}"),
        &notice("body:{type:item,item:{id:diamond},height:0}"),
        &notice("body:{type:item,item:{id:diamond},description:{contents:hi,width:0}}"),
    ]);
}

// commands-display / 对话框界面 / 正文的物品（`ItemStackTemplate.CODEC` 也收只写一个 id 的）
#[test]
fn item_body_accepts_a_bare_id() {
    let d = read(&notice("body:{type:item,item:\"minecraft:diamond\"}"));
    let [Body::Item { item, .. }] = &d.body[..] else { panic!("{:?}", d.body) };
    assert_eq!(*item, Stack::named("diamond", 1));
}

// commands-display / 对话框命令 / 写错了（正文的物品：原版没有的、空气、个数不在 1 到 99）
#[test]
fn item_body_rejects_bad_stacks() {
    all_rejected(&[
        &notice("body:{type:item,item:{id:\"rmc:nothing\"}}"),
        &notice("body:{type:item,item:{id:air}}"),
        &notice("body:{type:item,item:{id:diamond,count:0}}"),
        &notice("body:{type:item,item:{id:diamond,count:100}}"),
    ]);
}

// ---------------- 输入 ----------------

// commands-display / 对话框界面 / 输入的文字
#[test]
fn reads_text_input() {
    let (key, label, control) = input("{key:who,label:l,type:text}");
    assert_eq!((key.as_str(), label), ("who", s("l")));
    assert_eq!(control, Control::Text { width: 200, labelled: true, initial: String::new(), max: 32, lines: None });
    let (_, _, control) = input("{key:who,label:l,type:\"minecraft:text\",width:300,label_visible:false,initial:abc,max_length:3,multiline:{max_lines:4,height:512}}");
    assert_eq!(control, Control::Text { width: 300, labelled: false, initial: "abc".into(), max: 3, lines: Some((Some(4), Some(512))) });
    let (_, _, control) = input("{key:who,label:l,type:text,multiline:{}}");
    assert!(matches!(control, Control::Text { lines: Some((None, None)), .. }), "空的 multiline 也是多行：{control:?}");
    all_rejected(&[
        &notice("inputs:[{key:a,label:l,type:text,initial:abc,max_length:2}]"),
        // Java 的 `String.length` 按 UTF-16 数
        &notice("inputs:[{key:a,label:l,type:text,initial:\"😀\",max_length:1}]"),
        &notice("inputs:[{key:a,label:l,type:text,max_length:0}]"),
        &notice("inputs:[{key:a,label:l,type:text,multiline:{height:513}}]"),
        &notice("inputs:[{key:a,label:l,type:text,multiline:{max_lines:0}}]"),
    ]);
}

// commands-display / 对话框界面 / 开关的值
#[test]
fn reads_boolean_input() {
    let (.., control) = input("{key:a,label:l,type:boolean}");
    assert_eq!(control, Control::Boolean { initial: false, on_true: "true".into(), on_false: "false".into() });
    let (.., control) = input("{key:a,label:l,type:boolean,initial:true,on_true:\"yes\",on_false:\"no\"}");
    assert_eq!(control, Control::Boolean { initial: true, on_true: "yes".into(), on_false: "no".into() });
}

// commands-display / 对话框界面 / 输入的单选
#[test]
fn reads_single_option_input() {
    let choice = |id: &str, display: Option<&str>| Choice { id: id.into(), display: display.map(s) };
    let (.., control) = input("{key:a,label:l,type:single_option,options:[x,{id:y,display:Y},{id:z}]}");
    let entries = vec![choice("x", None), choice("y", Some("Y")), choice("z", None)];
    assert_eq!(control, Control::Options { width: 200, labelled: true, entries: entries.clone(), initial: 0 });
    let (.., control) = input("{key:a,label:l,type:single_option,width:90,label_visible:false,options:[x,{id:y,display:Y,initial:true},{id:z,initial:false}]}");
    assert_eq!(control, Control::Options { width: 90, labelled: false, entries, initial: 1 });
    all_rejected(&[
        &notice("inputs:[{key:a,label:l,type:single_option}]"),
        &notice("inputs:[{key:a,label:l,type:single_option,options:[]}]"),
        &notice("inputs:[{key:a,label:l,type:single_option,options:[{display:Y}]}]"),
        &notice("inputs:[{key:a,label:l,type:single_option,options:[{id:x,initial:true},{id:y,initial:true}]}]"),
    ]);
}

/// 读一个数值输入，`range` 是范围那几个键。
fn range(range: &str) -> Range {
    let (.., control) = input(&format!("{{key:a,label:l,type:number_range,{range}}}"));
    let Control::Range(r) = control else { panic!("{range}：应是数值：{control:?}") };
    r
}

// commands-display / 对话框界面 / 输入的数值
#[test]
fn reads_number_range_input() {
    let r = range("start:0,end:10");
    assert_eq!(r, Range { width: 200, format: "options.generic_value".into(), start: 0.0, end: 10.0, initial: None, step: None });
    let r = range("start:1.5,end:-1,initial:0.5,step:0.25,width:80,label_format:\"%s: %s\"");
    assert_eq!(r, Range { width: 80, format: "%s: %s".into(), start: 1.5, end: -1.0, initial: Some(0.5), step: Some(0.25) });
    all_rejected(&[
        &notice("inputs:[{key:a,label:l,type:number_range,end:1}]"),
        &notice("inputs:[{key:a,label:l,type:number_range,start:0}]"),
        &notice("inputs:[{key:a,label:l,type:number_range,start:0,end:1,initial:1.5}]"),
        // 反着写的范围也查
        &notice("inputs:[{key:a,label:l,type:number_range,start:1,end:0,initial:-1}]"),
        &notice("inputs:[{key:a,label:l,type:number_range,start:0,end:1,step:0}]"),
        &notice("inputs:[{key:a,label:l,type:number_range,start:0,end:1,step:-1}]"),
    ]);
}

// commands-display / 对话框界面 / 输入的数值（`RangeInfo.computeScaledValue`：从开头的值按步长走，出了范围少走一步）
#[test]
fn number_range_values() {
    // 没写 initial 从正中间开始
    let r = range("start:0,end:10,step:3");
    assert_eq!(r.slider(), 0.5);
    assert_eq!([0.0, 0.5, 0.7, 1.0].map(|at| r.value(at)), [2.0, 5.0, 8.0, 8.0]);
    let r = range("start:0,end:10,initial:2.5");
    assert_eq!((r.slider(), r.value(0.0), r.value(0.75), r.value(1.0)), (0.25, 0.0, 7.5, 10.0));
    // 反着的，和两头一样的
    let r = range("start:10,end:0");
    assert_eq!((r.value(0.0), r.value(0.25), r.value(1.0)), (10.0, 7.5, 0.0));
    assert_eq!(range("start:4,end:4").slider(), 0.5);
}

// commands-display / 对话框命令 / 写错了（输入：名字不合法、缺键、类型不认识）
#[test]
fn malformed_inputs() {
    all_rejected(&[
        &notice("inputs:[{label:l,type:boolean}]"),
        &notice("inputs:[{key:\"a b\",label:l,type:boolean}]"),
        &notice("inputs:[{key:\"a-b\",label:l,type:boolean}]"),
        &notice("inputs:[{key:a,type:boolean}]"),
        &notice("inputs:[{key:a,label:l}]"),
        &notice("inputs:[{key:a,label:l,type:nope}]"),
        // 这个键不能省掉列表
        &notice("inputs:{key:a,label:l,type:boolean}"),
    ]);
    // `StringTemplate.isValidVariableName`：字母、数字、下划线，别的文字的字母也行；次序照写的
    let d = read(&notice("inputs:[{key:b_1,label:l,type:boolean},{key:\"名字\",label:l,type:boolean},{key:A,label:l,type:boolean}]"));
    assert_eq!(d.inputs.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(), ["b_1", "名字", "A"]);
}

// ---------------- 动作 ----------------

// commands-display / 对话框界面 / 按钮的动作（固定的几种）
#[test]
fn reads_static_actions() {
    for (what, want) in [
        ("{type:open_url,url:\"https://example.com/a?b=c\"}", Action::OpenUrl("https://example.com/a?b=c".into())),
        ("{type:open_url,url:\"HTTP://example.com\"}", Action::OpenUrl("HTTP://example.com".into())),
        ("{type:run_command,command:\"say $(who)\"}", Action::RunCommand("say $(who)".into())),
        ("{type:\"minecraft:suggest_command\",command:\"/say\"}", Action::SuggestCommand("/say".into())),
        ("{type:copy_to_clipboard,value:v}", Action::CopyToClipboard("v".into())),
        // 单人时没有地方收，不做事
        ("{type:change_page,page:1}", Action::Nothing),
        ("{type:custom,id:\"rmc:x\",payload:{a:1}}", Action::Nothing),
        ("{type:\"dynamic/custom\",id:\"rmc:x\",additions:{a:1}}", Action::Nothing),
    ] {
        let got = action(what);
        assert_eq!(got, want, "{what}");
        // 固定的动作不看输入
        assert_eq!(got.fill(&|_| Some("甲".into())), want, "{what}");
    }
    all_rejected(&[
        &with_action("{type:nope}"),
        &with_action("{command:x}"),
        &with_action("{type:open_file,path:x}"),
        &with_action("{type:open_url,url:\"file:///c\"}"),
        &with_action("{type:open_url,url:\"example.com\"}"),
        &with_action("{type:run_command}"),
        &with_action("{type:suggest_command}"),
        &with_action("{type:copy_to_clipboard}"),
        &with_action("{type:change_page,page:0}"),
        &with_action("{type:custom}"),
        &with_action("{type:\"dynamic/custom\"}"),
        &with_action("{type:show_dialog}"),
    ]);
}

// commands-display / 对话框界面 / 按钮的动作（打开别的对话框）
#[test]
fn reads_show_dialog_action() {
    let (mut g, mut w) = start_with(&[("a", "rmc/dialog/hi.json", HI)]);
    for (link, title) in [("\"rmc:hi\"", "hi"), ("{type:notice,title:in}", "in")] {
        let d = open(&mut g, &mut w, &with_action(&format!("{{type:show_dialog,dialog:{link}}}")));
        let Some(Action::ShowDialog(l)) = d.on_cancel() else { panic!("{link}：{d:?}") };
        assert_eq!(matches!(l, Link::Inline(_)), title == "in", "{link}");
        assert_eq!(g.cmd.engine.dialogs().follow(l).expect("应找得到").title, s(title), "{link}");
    }
    let nested = with_action("{type:show_dialog,dialog:\"rmc:none\"}");
    for link in ["\"rmc:none\"", "{type:notice}", nested.as_str()] {
        let line = format!("dialog show @s {}", with_action(&format!("{{type:show_dialog,dialog:{link}}}")));
        assert_eq!(bad(&mut g, &mut w, &line), NOT_PARSED, "{link}");
    }
}

// commands-display / 对话框界面 / 带输入的命令
#[test]
fn template_takes_input_values() {
    let run = |s: &str| Action::RunCommand(s.into());
    let value = |k: &str| match k {
        "who" => Some("甲".to_string()),
        "b" => Some("$(who)".to_string()),
        _ => None,
    };
    for (template, want) in [
        ("say $(who)", "say 甲"),
        ("$(who)$(who) x", "甲甲 x"),
        // 没有的输入是空的；后面不是括号的 $ 原样；代进去的不再代
        ("say $(none)!", "say !"),
        ("$5 $ $(who) $", "$5 $ 甲 $"),
        ("$(b)", "$(who)"),
    ] {
        let a = action(&format!("{{type:\"dynamic/run_command\",template:\"{template}\"}}"));
        assert_eq!(a.fill(&value), run(want), "{template}");
    }
    all_rejected(&[
        &with_action("{type:\"dynamic/run_command\"}"),
        &with_action("{type:\"dynamic/run_command\",template:\"say hi\"}"),
        &with_action("{type:\"dynamic/run_command\",template:\"say $(who\"}"),
        &with_action("{type:\"dynamic/run_command\",template:\"say $(a b)\"}"),
    ]);
}

// commands-display / 对话框命令 / 写错了（命令里有聊天栏不许的字：`ExtraCodecs.CHAT_STRING`）
#[test]
fn command_text_rejects_disallowed_characters() {
    all_rejected(&[
        &with_action("{type:run_command,command:\"say \u{a7}a\"}"),
        &with_action("{type:suggest_command,command:\"say \u{a7}a\"}"),
        &with_action("{type:run_command,command:\"say \u{7f}\"}"),
    ]);
}

// commands-display / 对话框命令 / 写错了（网址不合语法：`Util.parseAndValidateUntrustedUri`）
#[test]
fn malformed_url() {
    all_rejected(&[&with_action("{type:open_url,url:\"https://example.com/a b\"}")]);
}

// commands-display / 对话框命令 / 写错了（自定义动作的 id 不合法：`Identifier.CODEC`）
#[test]
fn malformed_custom_id() {
    all_rejected(&[&with_action("{type:custom,id:\"Bad Id\"}"), &with_action("{type:\"dynamic/custom\",id:\"Bad Id\"}")]);
}

// ---------------- 数据包和标签 ----------------

/// 标题就是名字的 `notice`。
const ABCD: [(&str, &str, &str); 4] = [
    ("a", "rmc/dialog/a.json", r#"{"type":"notice","title":"a"}"#),
    ("a", "rmc/dialog/b.json", r#"{"type":"notice","title":"b"}"#),
    ("a", "rmc/dialog/c.json", r#"{"type":"notice","title":"c"}"#),
    ("z", "rmc/dialog/d.json", r#"{"type":"notice","title":"d"}"#),
];

// commands-display / 对话框界面 / dialog_list 用标签（照写的次序、不重复，后面的包接着加）
#[test]
fn tag_keeps_written_order() {
    let mut files = ABCD.to_vec();
    files.extend([
        ("a", "rmc/tags/dialog/all.json", r##"{"values":["rmc:c","#rmc:more","rmc:c"]}"##),
        ("a", "rmc/tags/dialog/more.json", r#"{"values":["rmc:b","rmc:a",{"id":"rmc:none","required":false}]}"#),
        ("z", "rmc/tags/dialog/all.json", r#"{"values":["rmc:d"]}"#),
        ("a", "rmc/dialog/list.json", r##"{"type":"dialog_list","title":"list","dialogs":"#rmc:all"}"##),
    ]);
    let (mut g, mut w) = start_with(&files);
    for what in ["rmc:list", "{type:dialog_list,title:list,dialogs:\"#rmc:all\"}"] {
        let d = open(&mut g, &mut w, what);
        let Kind::List { dialogs, .. } = &d.kind else { panic!("{what}：{d:?}") };
        assert_eq!(*dialogs, Listed::Tag("rmc:all".into()), "{what}");
        assert_eq!(titles(&g.cmd.engine.dialogs().listed(dialogs)), ["c", "b", "a", "d"], "{what}");
    }
    assert_eq!(titles(&g.cmd.engine.dialogs().tagged("rmc:more")), ["b", "a"]);
}

// commands-display / 对话框界面 / dialog_list 用标签（`replace` 换掉前面的包的；缺了必需的整个不要）
#[test]
fn tag_replace_and_missing_entries() {
    let mut files = ABCD.to_vec();
    files.extend([
        ("a", "rmc/tags/dialog/all.json", r#"{"values":["rmc:a","rmc:b"]}"#),
        ("z", "rmc/tags/dialog/all.json", r#"{"replace":true,"values":["rmc:d","rmc:b"]}"#),
        ("a", "rmc/tags/dialog/broken.json", r#"{"values":["rmc:a","rmc:none"]}"#),
    ]);
    let (g, _) = start_with(&files);
    let dialogs = g.cmd.engine.dialogs();
    assert_eq!(titles(&dialogs.tagged("rmc:all")), ["d", "b"]);
    assert_eq!(titles(&dialogs.tagged("rmc:broken")), Vec::<&str>::new());
}

// commands-display / 对话框命令 / 写错了（命令里写了没有的标签：`HolderSetCodec.lookupTag`）
#[test]
fn unknown_tag_in_command() {
    all_rejected(&["{type:dialog_list,title:t,dialogs:\"#rmc:none\"}"]);
}

// commands-display / 对话框命令 / 写错了（数据包里的：坏的和提到坏的都没有，别的照用）
#[test]
fn broken_pack_dialogs_are_not_loaded() {
    let show = |id: &str| format!(r#"{{"type":"notice","title":"t","action":{{"label":"x","action":{{"type":"show_dialog","dialog":"{id}"}}}}}}"#);
    let (to_hi, to_none, to_lost) = (show("rmc:hi"), show("rmc:none"), show("rmc:lost"));
    let (mut g, mut w) = start_with(&[
        ("a", "rmc/dialog/hi.json", HI),
        ("a", "rmc/dialog/to_hi.json", to_hi.as_str()),
        ("a", "rmc/dialog/not_json.json", "{"),
        ("a", "rmc/dialog/no_title.json", r#"{"type":"notice"}"#),
        ("a", "rmc/dialog/lost.json", to_none.as_str()),
        ("a", "rmc/dialog/to_lost.json", to_lost.as_str()),
    ]);
    let names: Vec<&str> = g.cmd.engine.dialogs().names().map(String::as_str).collect();
    assert_eq!(names, ["rmc:hi", "rmc:to_hi"]);
    for id in ["rmc:not_json", "rmc:no_title", "rmc:lost", "rmc:to_lost"] {
        assert_eq!(bad(&mut g, &mut w, &format!("dialog show @s {id}")), "argument.resource_or_id.no_such_element", "{id}");
    }
    open(&mut g, &mut w, "rmc:to_hi");
}

// commands-display / 对话框命令 / 按 id 打开（边界：数据包里的 id 命名空间很长，原版 `Identifier` 不限长度）
#[test]
fn very_long_namespace_in_a_pack() {
    let long = "a".repeat(70_000);
    let custom = |id: &str| format!(r#"{{"type":"notice","title":"t","action":{{"label":"x","action":{{"type":"custom","id":"{id}"}}}}}}"#);
    let (good, bad) = (custom(&format!("{long}:x")), custom(&format!("{long}A:x")));
    let (mut g, mut w) = start_with(&[("a", "rmc/dialog/long.json", &good), ("a", "rmc/dialog/bad.json", &bad)]);
    let names: Vec<&str> = g.cmd.engine.dialogs().names().map(String::as_str).collect();
    assert_eq!(names, ["rmc:long"], "名字不合格的照旧不要");
    open(&mut g, &mut w, "rmc:long");
}

// commands-display / 对话框命令 / 按 id 打开（边界：从函数里开，一刻里的几次依次来）
#[test]
fn show_from_a_function() {
    let (mut g, mut w) = start_with(&[
        ("a", "rmc/dialog/hi.json", HI),
        ("a", "minecraft/tags/function/tick.json", r#"{"values":["rmc:f"]}"#),
        ("a", "rmc/function/f.mcfunction", "dialog clear @a\ndialog show @a rmc:hi\n"),
    ]);
    g.cmd.dialogs.clear();
    g.tick(&mut w, &mut NoHost::default());
    let seen: Vec<bool> = g.cmd.dialogs.iter().map(Option::is_some).collect();
    assert_eq!(seen, [false, true]);
}
