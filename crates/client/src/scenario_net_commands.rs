//! 场景测试：聊天、命令和补全都走包（openspec 变更 net-commands，`specs/net-commands/spec.md`），单人的客户端这一侧。
//! 专用服务器的、只看发了什么包的，在 `crates/server/tests/scenario/`。
//!
//! 约定：
//! - 整个应用（`App`）在测试里建不出来：发一行从 `Controller::send_line`、`pump` 走（`commands::say` 就是这两步加翻译），
//!   输入框是真的 `Chat`，逐个字打，每打一个字照 `App::chat_frame` 走一次 `Controller::ask`、`Chat::refresh`；
//! - 收到的行直接看 `Component` 的翻译键；要看聊天栏里的字和颜色时用假翻译 [`tr`]，不依赖本机的语言文件；
//! - 要从服务端发特别的包时，用内嵌服务端那一头的连接发；
//! - 数据包写在系统临时目录的 `rmc-test-` 目录里，由 [`Temp`] 丢掉时（断言失败也算）删掉。

use crate::camera::Controller;
use crate::commands::{Reply, hints, say};
use crate::gui::chat::{Chat, RED, WHITE};
use crate::replica::chat::Title;
use crate::save::testkit::temp_root;
use crate::testkit::Flat;
use glam::DVec3;
use protocol::game::chat::ClientboundSystemChat;
use protocol::{Component, GameProfile, Uuid};
use sim::commands::share::{SharedArg, SharedNode, SharedTree};
use sim::commands::{Commands, TitleCmd};
use sim::hooks::command::{ArgumentType, argument, literal};
use sim::hooks::{Env, ModDef, Registrar, build};
use sim::player::GameMode;
use std::path::PathBuf;
use std::sync::Arc;
use winit::keyboard::KeyCode;

// ---------------- 辅助 ----------------

/// 假翻译：没有参数时 `<键>`，有参数时 `<键:参数,参数>`。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("<{key}>") } else { format!("<{key}:{}>", args.join(",")) }
}

fn has(list: &[String], want: &str) -> bool {
    list.iter().any(|s| s == want)
}

/// 临时目录，丢掉时删除。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 数据包 `file/rmc-test-pack` 的名字，补全里带引号（有 `/`）。
const PACK: &str = "\"file/rmc-test-pack\"";

/// 单人的一局游戏，和聊天栏。
struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
    chat: Chat,
}

impl Stage {
    /// `cheats` = 世界允不允许作弊。命令树已经收到。
    fn new(mods: &[&ModDef], cheats: bool) -> Self {
        let hooks = build(mods, &Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
        c.game.allow_commands = cheats;
        c.game.time.set(6000.0);
        c.game.lv.set_hooks(Arc::new(hooks));
        let fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        let mut s = Self { c, w: Flat::default(), fx, chat: Chat::default() };
        s.c.news();
        assert!(s.c.replica.chat.lines.is_empty(), "前提：还没有收到什么话");
        s
    }

    /// 装上一个数据包，里面有 `files`（路径, 内容）。返回的目录要留到用完。
    fn with_pack(&mut self, tag: &str, files: &[(&str, &str)]) -> Temp {
        let root = Temp(temp_root(tag));
        let meta = ("pack.mcmeta", r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#);
        for (path, text) in std::iter::once(meta).chain(files.iter().copied()) {
            let f = root.0.join("rmc-test-pack").join(path);
            std::fs::create_dir_all(f.parent().expect("应有上级目录")).expect("建数据包目录");
            std::fs::write(f, text).expect("写数据包文件");
        }
        self.c.game.cmd.engine = Commands::new(Some(root.0.clone()), &self.c.game.lv.hooks);
        assert!(self.c.game.cmd.engine.packs().is_enabled("file/rmc-test-pack"), "前提：新放的数据包是启用的");
        root
    }

    /// 走一刻。
    fn tick(&mut self) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
    }

    /// 收到还没显示的话。
    fn received(&mut self) -> Vec<Component> {
        std::mem::take(&mut self.c.replica.chat.lines)
    }

    /// 发一行，不走刻，返回当场收到的话。
    fn send(&mut self, line: &str) -> Vec<Component> {
        let before = self.c.game.ticks;
        self.c.send_line(line);
        self.c.pump(&mut self.w);
        assert_eq!(self.c.game.ticks, before, "前提：没有走刻");
        self.received()
    }

    /// 发一行，返回聊天栏多出来的几行（文字、颜色）。
    fn say(&mut self, line: &str) -> Vec<(String, u32)> {
        match say(line, &mut self.c, &mut self.w, &tr) {
            Reply::Lines(l) => l,
            Reply::Builtin => panic!("`{line}` 应当直接给出聊天栏的行"),
        }
    }

    /// 服务端直接发一个包给玩家，客户端收下。
    fn deliver<T: std::any::Any + Send + Sync>(&mut self, packet: T) {
        self.c.local.server.players[0].connection.send(packet).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
        self.c.news();
    }

    /// 打开输入框，里面已经有 `text`；不去问服务端。
    fn open(&mut self, text: &str) {
        self.chat.start(text, &|b| hints(b, &self.c));
    }

    /// 接着一个字一个字打，每个字走一帧。返回这些帧里几次收到了新的回答。
    fn types(&mut self, text: &str) -> u32 {
        let mut answered = 0;
        for ch in text.chars() {
            self.chat.key(KeyCode::KeyA, Some(&ch.to_string()), false, false, &mut || None, &|b| hints(b, &self.c));
            if self.c.ask(&mut self.w) {
                answered += 1;
                self.refresh();
            }
        }
        answered
    }

    fn refresh(&mut self) {
        self.chat.refresh(&|b| hints(b, &self.c));
    }

    fn typed(&self) -> String {
        self.chat.open.as_ref().expect("输入框应开着").edit.text()
    }

    /// 输入框现在给出的全部候选：一直按 Tab，转回头一个为止。之后输入框里的字就变了。
    fn offers(&mut self) -> Vec<String> {
        let text = self.typed();
        let head = text.rfind(' ').map_or(1, |i| i + 1);
        let mut out: Vec<String> = Vec::new();
        loop {
            self.chat.key(KeyCode::Tab, None, false, false, &mut || None, &|b| hints(b, &self.c));
            let now = self.typed();
            let word = now[head..].to_string();
            if (out.is_empty() && now == text) || out.first() == Some(&word) {
                return out;
            }
            out.push(word);
        }
    }

    /// 到现在一共问过服务端几次：再问一个新的，看它的编号。
    fn asked(&mut self) -> i32 {
        self.open("/damage @s 3 ");
        let p = self.c.replica.commands.ask().expect("前提：伤害种类要问服务端");
        assert_eq!(p.command, "/damage @s 3 ");
        p.id - 1
    }

    fn known(&self) {
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }
}

// ---------------- 聊天栏的一行走上行包 ----------------

// net-commands / 聊天栏的一行走上行包 / 单人执行命令
#[test]
fn 单人执行命令() {
    let mut s = Stage::new(&[], true);
    assert_ne!(s.c.game.time.now(), 1000.0, "前提：世界时间原来不是 1000");
    let got = s.send("/time set 1000");
    assert_eq!(s.c.game.time.now(), 1000.0, "不走刻，世界时间就该是 1000");
    assert_eq!(got.len(), 1, "应正好收到一条：{got:?}");
    assert_eq!(got[0].key(), Some("commands.time.set.absolute"));
    assert_eq!(got[0].color(), None, "成功的不是红字");
    s.known();
}

// net-commands / 聊天栏的一行走上行包 / 单人说话
#[test]
fn 单人说话() {
    let mut s = Stage::new(&[], false);
    s.c.set_me(GameProfile::offline("Alice")).expect("换成 Alice 应当成功");
    assert_eq!(s.send("hello"), [Component::translatable_with("chat.type.text", ["Alice", "hello"])]);
    assert_eq!(s.say("hello"), [("<chat.type.text:Alice,hello>".to_string(), WHITE)], "聊天栏里的样子");
    s.known();
}

// net-commands / 聊天栏的一行走上行包 / 不允许的字符
#[test]
fn 不允许的字符去掉() {
    let mut s = Stage::new(&[], true);
    let said = |text: &str| Component::translatable_with("chat.type.text", [sim::hooks::command::PLAYER_NAME, text]);
    assert_eq!(s.send("a§cb"), [said("acb")], "只去掉那个字符，其余照常");
    assert!(s.send("§").is_empty(), "只有不允许的字符时没有东西可发");
    // 命令也一样
    assert_ne!(s.c.game.time.now(), 1000.0, "前提：世界时间原来不是 1000");
    s.send("/time set 10§00");
    assert_eq!(s.c.game.time.now(), 1000.0, "命令里的也去掉，其余照常执行");
    // 连接没断：服务端那头玩家还在，再说一句照样收得到
    assert_eq!(s.send("ok"), [said("ok")]);
    assert_eq!(s.c.local.server.players.len(), 1, "连接不该断");
    s.known();
}

// ---------------- 反馈走系统消息 ----------------

// net-commands / 反馈走系统消息 / 不认识的命令
#[test]
fn 不认识的命令两行红字() {
    let mut s = Stage::new(&[], true);
    let got = s.send("/nosuchcommand");
    assert_eq!(got.len(), 2, "应正好多两行：{got:?}");
    assert_eq!(got[0].key(), Some("command.unknown.command"));
    let shown = s.say("/nosuchcommand");
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown.iter().all(|l| l.1 == RED), "两行都是红的：{shown:?}");
    assert_eq!(shown[0].0, "<command.unknown.command>");
    s.known();
}

// net-commands / 反馈走系统消息 / 带颜色的字
#[test]
fn 带颜色的字() {
    let mut s = Stage::new(&[], true);
    assert_eq!(s.say(r#"/tellraw @s {"text":"hi","color":"gold"}"#), [("hi".to_string(), 0xFFFF_AA00)]);
    s.known();
}

// net-commands / 反馈走系统消息 / 函数说的话
#[test]
fn 函数说的话当刻收到一次() {
    let mut s = Stage::new(&[], true);
    let _pack = s.with_pack(
        "net-commands-say",
        &[("data/minecraft/tags/function/tick.json", r#"{"values":["t:tick"]}"#), ("data/t/function/tick.mcfunction", "say rmc-hi\n")],
    );
    assert_eq!(s.c.game.cmd.engine.functions(), ["t:tick"], "前提：每刻的函数载入了");
    // `say` 的字是权威一侧写好的，给它一份语言表
    s.c.game.cmd.words = Arc::new([("chat.type.announcement".to_string(), "[%s] %s".to_string())].into());
    s.c.news();
    assert!(s.received().is_empty(), "前提：还没走刻，没有话");
    for i in 0..3 {
        s.tick();
        let got: Vec<String> = s.c.take_lines(&tr).into_iter().map(|l| l.0).collect();
        assert_eq!(got.len(), 1, "第 {i} 刻走完应正好收到一行：{got:?}");
        assert!(got[0].ends_with("] rmc-hi"), "应是函数里 say 的那一行：{got:?}");
        // 两刻之间不会再来一次
        s.c.news();
        assert!(s.received().is_empty(), "第 {i} 刻的话只该收到一次");
    }
    s.known();
}

// ---------------- 标题走包 ----------------

// net-commands / 标题走包 / 标题
#[test]
fn 标题依次收到() {
    let mut s = Stage::new(&[], true);
    assert!(s.c.replica.chat.titles.is_empty(), "前提：还没有标题");
    for line in ["/title @s times 1 2 3", r#"/title @s subtitle "b""#, r#"/title @s title "a""#, r#"/title @s actionbar "c""#, "/title @s clear", "/title @s reset"] {
        let got = s.say(line);
        assert!(got.iter().all(|l| l.1 != RED), "前提：`{line}` 不该报错：{got:?}");
    }
    let c = |s: &str| Component::literal(s);
    let want = [Title::Times(1, 2, 3), Title::Subtitle(c("b")), Title::Title(c("a")), Title::Overlay(c("c")), Title::Clear, Title::Reset];
    assert_eq!(s.c.replica.chat.titles, want);
    let shown: Vec<TitleCmd> = s.c.replica.chat.titles.iter().map(|t| t.shown(&tr)).collect();
    let want = [
        TitleCmd::Times(1, 2, 3),
        TitleCmd::Subtitle("b".into(), None),
        TitleCmd::Title("a".into(), None),
        TitleCmd::Actionbar("c".into(), None),
        TitleCmd::Clear,
        TitleCmd::Reset,
    ];
    assert_eq!(shown, want, "交给界面的");
    s.known();
}

// net-commands / 标题走包 / 快捷栏上方的消息
#[test]
fn 快捷栏上方的消息不进聊天栏() {
    let mut s = Stage::new(&[], true);
    let content = Component::translatable_with("k", ["x"]).with_color(0x12_3456);
    // 对照：不是 overlay 的进聊天栏
    s.deliver(ClientboundSystemChat { content: content.clone(), overlay: false });
    assert_eq!(s.received(), [content.clone()]);
    assert!(s.c.replica.chat.titles.is_empty());

    s.deliver(ClientboundSystemChat { content, overlay: true });
    assert!(s.received().is_empty(), "聊天栏不该多行");
    let shown: Vec<TitleCmd> = s.c.replica.chat.titles.iter().map(|t| t.shown(&tr)).collect();
    assert_eq!(shown, [TitleCmd::Actionbar("<k:x>".into(), Some(0x12_3456))], "应显示在快捷栏上方");
    s.known();
}

// ---------------- 命令树 ----------------

// net-commands / 命令树发给客户端 / 打开作弊
// net-commands / 命令树发给客户端 / 只有能用的
#[test]
fn 打开作弊以后补全跟着变() {
    let mut s = Stage::new(&[], false);
    let list = hints("", &s.c);
    assert!(has(&list, "help") && has(&list, "me"), "谁都能用的应在：{list:?}");
    assert!(!has(&list, "time") && !has(&list, "give"), "要权限的不该在：{list:?}");

    s.c.game.allow_commands = true;
    s.tick();
    let list = hints("", &s.c);
    for name in ["help", "me", "time", "give"] {
        assert!(has(&list, name), "打开作弊以后应有 {name}：{list:?}");
    }

    // 没有再改就不再发：重发会让问过的回答作废
    let _pack = s.with_pack("net-commands-resend", &[]);
    s.say(&format!("/datapack disable {PACK}"));
    s.open("/");
    assert_eq!(s.types("datapack enable "), 1, "前提：问到了一次");
    for _ in 0..20 {
        s.tick();
        assert!(!s.c.replica.commands.take_answered(), "没有再改，命令树不该重发");
    }
    assert!(has(&hints("datapack enable", &s.c), PACK), "问过的回答还在");

    // 对照：再改一次就重发，回答作废
    s.c.game.allow_commands = false;
    s.tick();
    assert!(s.c.replica.commands.take_answered(), "对照：改了就重发");
    assert!(!has(&hints("", &s.c), "time"), "关掉作弊以后又没有了");
    s.known();
}

// ---------------- 补全 ----------------

// net-commands / 补全读收到的命令树 / 本地就知道的
#[test]
fn 本地就知道的不问服务端() {
    let mut s = Stage::new(&[], true);
    s.open("/");
    assert_eq!(s.types("gamemode "), 0);
    let list = s.offers();
    assert!(has(&list, "creative"), "应有 creative：{list:?}");

    s.open("/");
    assert_eq!(s.types("execute as @s run ti"), 0);
    let list = s.offers();
    assert!(has(&list, "time") && has(&list, "title"), "应有 time、title：{list:?}");
    assert!(list.iter().all(|n| n.starts_with("ti")), "只该有 ti 开头的：{list:?}");
    assert_eq!(s.asked(), 0, "不该问服务端");
    s.known();
}

// net-commands / 补全读收到的命令树 / 要问服务端的
#[test]
fn 要问服务端的只问一次() {
    let mut s = Stage::new(&[], true);
    let _pack = s.with_pack("net-commands-ask", &[]);
    s.say(&format!("/datapack disable {PACK}"));
    assert!(!s.c.game.cmd.engine.packs().is_enabled("file/rmc-test-pack"), "前提：数据包停用了");

    s.open("/");
    assert_eq!(s.types("datapack enable"), 0, "前提：这个词打完空格之前没有要问的");
    assert_eq!(s.types(" "), 1, "打完空格的这一帧就该有回答");
    let list = hints("datapack enable", &s.c);
    assert!(has(&list, PACK), "候选应有没启用的数据包：{list:?}");
    assert!(!has(&list, "vanilla"), "启用着的不该在：{list:?}");

    assert_eq!(s.types("\"file/rm"), 0, "接着打这个词的几个字不该再问");
    assert_eq!(s.offers(), [PACK], "按 Tab 补出来的");
    assert_eq!(s.asked(), 1, "一共只该问一次");
    s.known();
}

// net-commands / 补全读收到的命令树 / 过时的回答
#[test]
fn 过时的回答不用() {
    let mut s = Stage::new(&[], true);
    s.open("/datapack enable ");
    let first = s.c.replica.commands.ask().expect("应有要问的");
    assert_eq!(first.command, "/datapack enable ");
    assert!(s.c.replica.commands.ask().is_none(), "还没回答，同一个词不再问");
    s.open("/damage @s 3 ");
    let second = s.c.replica.commands.ask().expect("改了以后应另问一次");
    assert_eq!(second.command, "/damage @s 3 ");
    assert_ne!(first.id, second.id, "前提：两次的编号不同");

    s.deliver(server::chat::suggestions(first.id, &first.command, vec!["old".into()]));
    assert!(!s.c.replica.commands.take_answered(), "前一个的回答不该用");
    assert!(!has(&hints("damage @s 3", &s.c), "old"));

    s.deliver(server::chat::suggestions(second.id, &second.command, vec!["new".into()]));
    assert!(s.c.replica.commands.take_answered(), "后一个的回答应更新候选");
    s.refresh();
    let list = s.offers();
    assert!(has(&list, "new") && !has(&list, "old"), "只该有后一个的：{list:?}");
    s.known();
}

/// `/rmcpick <what>`，候选是模组自己给的。
fn init_pick(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("rmcpick").then(argument("what", ArgumentType::Word).suggests(|_| vec!["apple".into(), "banana".into()]).executes(|_| Ok(1))));
    });
}

static PICK: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_pick };

// net-commands / 补全读收到的命令树 / 模组自己的候选
#[test]
fn 模组自己的候选() {
    let mut s = Stage::new(&[&PICK], true);
    s.open("/");
    assert_eq!(s.types("rmcpick "), 1, "模组给的候选要问服务端");
    assert_eq!(s.offers(), ["apple", "banana"]);

    s.open("/");
    s.types("rmcpick b");
    assert_eq!(s.offers(), ["banana"], "打了开头的按开头筛");
    s.known();
}

// net-commands / 补全读收到的命令树 / 不认识的参数类型
#[test]
fn 不认识的参数类型当成一个词() {
    let mut s = Stage::new(&[], true);
    // /rmctest <v> after，`v` 的类型客户端不认识
    let node = |name: &str, arg, children| SharedNode { name: name.into(), arg, executable: true, restricted: false, redirect: None, children };
    let odd = SharedArg { ty: "rmc_test_a:odd".into(), properties: vec![1, 2, 3], suggestions: None };
    let nodes = vec![node("", None, vec![1]), node("rmctest", None, vec![2]), node("v", Some(odd), vec![3]), node("after", None, vec![])];
    s.deliver(server::chat::commands(SharedTree { nodes, root: 0 }));
    assert_eq!(hints("", &s.c), ["rmctest"], "前提：换成了这棵树");

    s.open("/rmctest 随便{写 ");
    assert!(s.c.replica.commands.ask().is_none(), "字面量不用问");
    assert_eq!(s.offers(), ["after"], "它后面的字面量照常补全");

    s.open("/rmctest ");
    let p = s.c.replica.commands.ask().expect("它自己的候选要去问服务端");
    assert_eq!(p.command, "/rmctest ");
    s.deliver(server::chat::suggestions(p.id, &p.command, vec!["mine".into()]));
    assert!(s.c.replica.commands.take_answered());
    s.refresh();
    assert_eq!(s.offers(), ["mine"]);
    s.known();
}

/// 直接执行命令、直接问引擎补全、直接取权威攒着的话和标题的写法。
const DIRECT: &[&str] = &["engine.suggest", "suggest_mod", ".completions(", "game.command(", ".run_line(", "cmd.chat", "cmd.titles"];

/// 允许的（文件，那一行里的字）。冲刺结束时把结果往权威的话里放：每帧循环里这一段是权威一侧的，还没搬走；
/// 放进去以后照样由服务端发包，客户端不从这里读。
const ALLOWED: &[(&str, &str)] = &[("tick_rate.rs", "self.game.cmd.chat.push((text, ")];

/// `file` 的这一行直接碰命令引擎吗。
fn direct(file: &str, line: &str) -> bool {
    let code = line.split("//").next().unwrap();
    DIRECT.iter().any(|k| code.contains(k)) && !ALLOWED.iter().any(|a| a.0 == file && code.contains(a.1))
}

// net-commands / 补全读收到的命令树 / 客户端不碰命令引擎
#[test]
fn 客户端不碰命令引擎() {
    assert!(direct("a.rs", "let l = self.camera.game.command(line, w, tr);"));
    assert!(!direct("a.rs", "let l = c.replica.commands.hints(before, &names); // 不用 engine.suggest"));
    let sprint = "self.game.cmd.chat.push((text, crate::gui::chat::WHITE));";
    assert!(!direct("tick_rate.rs", sprint) && direct("main.rs", sprint), "例外只给那个文件");
    assert!(direct("tick_rate.rs", "for l in self.game.cmd.chat.drain(..) {"), "例外只给往里放的那一行");

    let mut bad = Vec::new();
    let mut files = 0;
    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            // 测试和测试视图要摆场景，直接调
            if !name.ends_with(".rs") || name.starts_with("scenario_") || name.ends_with("_play.rs") || name.ends_with("_view.rs") || name == "testkit.rs" {
                continue;
            }
            files += 1;
            let text = std::fs::read_to_string(&p).unwrap();
            // 文件末尾的单元测试不算
            let text = text.split("\n#[cfg(test)]\nmod tests").next().unwrap();
            bad.extend(text.lines().enumerate().filter(|(_, l)| direct(&name, l)).map(|(i, l)| format!("{name}:{}: {}", i + 1, l.trim())));
        }
    }
    assert!(files > 50, "前提：扫到了源码，只有 {files} 个文件");
    assert!(bad.is_empty(), "命令发包给服务端执行，补全、话和标题从 Controller::replica 读：\n{}", bad.join("\n"));
}

// ---------------- 玩家列表 ----------------

// net-commands / 单人也有玩家列表 / 自己在里面
#[test]
fn 玩家列表里有自己() {
    let mut s = Stage::new(&[], true);
    s.c.set_me(GameProfile::offline("Alice")).expect("换成 Alice 应当成功");
    assert!(s.c.replica.chat.players.is_empty(), "前提：刚连上还没收到");
    s.tick();
    assert_eq!(s.c.replica.chat.players, [(Uuid::offline_player("Alice"), "Alice".to_string())]);
    // 补全的玩家名从这里来
    let list = hints("gamemode creative", &s.c);
    assert!(has(&list, "Alice"), "补全里应有自己：{list:?}");
    s.known();
}
