//! 场景测试：聊天、命令、标题、命令树和补全走包，服务端这一半（openspec 变更 net-commands，`specs/net-commands/spec.md`）。
//! 单人用内存连接；专用服务器在临时目录起真的，用真的 QUIC 客户端连，只用回环地址，端口由系统分配。
//! 客户端怎么显示、怎么照收到的树补全，在 `client` 的场景测试里。

use game::access::EditWorld;
use game::{Game, NoHost};
use glam::DVec3;
use net::{Address, ClientConfig, Net, NetConfig, Scheme, ServerAuth, Target};
use protocol::game::chat::{ClientboundPlayerInfoRemove, ClientboundPlayerInfoUpdate, ClientboundSystemChat, ServerboundChat, ServerboundChatCommand};
use protocol::game::commands::{ClientboundCommandSuggestions, ClientboundCommands, CommandNode, CommandNodeStub, ServerboundCommandSuggestion};
use protocol::game::hud::{ClientboundClearTitles, ClientboundSetActionBarText, ClientboundSetSubtitleText, ClientboundSetTitleText, ClientboundSetTitlesAnimation};
use protocol::{ClientConnection, ClientEvent, ClientOptions, Component, ConnectionProtocol, GameProfile, HANDSHAKE_VERSION, PacketFlow, Protocols, Received};
use server::{DedicatedServer, EmbeddedHooks, Server, Tuning, WorldSetup};
use sim::Blocks;
use sim::commands::{Commands, Me};
use sim::hooks::command::{ArgumentType, PermissionLevel, argument, literal};
use sim::hooks::{Env, ModDef, Registrar, build};
use sim::player::GameMode;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use world::{AIR, BlockId, STONE};

const RED: Option<u32> = Some(0xFF5555);
const ASK_SERVER: Option<&str> = Some("minecraft:ask_server");

// ---------------- 临时目录 ----------------

/// 丢掉时删掉。要比用它的服务器先建，这样服务器先丢。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("rmc-test-net-commands-{}-{n}", std::process::id()));
        // 以前同一个进程号的测试被强行结束时会留下
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("建不了临时目录");
        TempDir(path)
    }

    fn write(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().expect("有上级目录")).expect("建不了目录");
        std::fs::write(path, text).expect("写不了文件");
    }

    /// 一个空的数据包。
    fn pack(&self, name: &str) {
        self.write(&format!("{name}/pack.mcmeta"), r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#);
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("临时目录删不掉：{}", self.0.display());
    }
}

// ---------------- 单人 ----------------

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

/// 名叫 Alice 的玩家的单人世界。
struct Single {
    g: Game,
    w: Flat,
    s: Server,
    c: ClientConnection,
}

impl Single {
    fn new(allow_commands: bool) -> Single {
        let alice = GameProfile::offline("Alice");
        let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
        g.allow_commands = allow_commands;
        g.set_me(Me::new(&alice.name, alice.id.0));
        // `say` 的话在服务端就写成字
        g.cmd.words = Arc::new(HashMap::from([("chat.type.announcement".to_string(), "[%s] %s".to_string())]));
        let (s, c) = Server::embedded(alice).expect("内嵌的服务端应建得起来");
        Single { g, w: Flat::default(), s, c }
    }

    fn with_packs(dir: &TempDir) -> Single {
        let mut a = Single::new(true);
        a.g.cmd.engine = Commands::new(Some(dir.0.clone()), &a.g.lv.hooks);
        a.g.set_me(a.g.cmd.me.clone());
        a
    }

    fn with_mod(m: &ModDef) -> Single {
        let mut a = Single::new(true);
        a.g.lv.set_hooks(Arc::new(build(&[m], &Env::default()).expect("建事件总线应当成功")));
        a
    }

    fn send<T: std::any::Any + Send + Sync>(&self, packet: T) {
        self.c.send(packet).unwrap_or_else(|e| panic!("发不出去：{e:?}"));
    }

    /// 两刻之间收发一次，不走刻。返回客户端收到的。
    fn pump(&mut self) -> Vec<Received> {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        self.s.requests(&mut self.g, &mut self.w);
        self.s.chat(&mut self.g);
        self.s.send_changes(&mut self.g);
        self.received()
    }

    /// 走一刻，返回客户端收到的。
    fn tick(&mut self) -> Vec<Received> {
        self.s.receive(&mut self.g, &mut EmbeddedHooks);
        self.s.requests(&mut self.g, &mut self.w);
        self.g.tick(&mut self.w, &mut NoHost::default());
        self.s.chat(&mut self.g);
        self.s.send(&mut self.g);
        self.received()
    }

    fn received(&mut self) -> Vec<Received> {
        self.c.tick(&mut ());
        let mut out = Vec::new();
        self.c.process(&mut out, |out: &mut Vec<Received>, e| match e {
            ClientEvent::Packet(p) => out.push(p),
            ClientEvent::Bundle(all) => out.extend(all),
            ClientEvent::Disconnected { reason, .. } => panic!("断开了：{reason}"),
            _ => {}
        });
        out
    }

    /// 发一条命令（不带 `/`），当场办，返回收到的。
    fn command(&mut self, command: &str) -> Vec<Received> {
        self.send(ServerboundChatCommand { command: command.into() });
        self.pump()
    }

    /// 问一次补全，应当正好有一个回答：(编号, 起点, 长度, 候选)。
    fn ask(&mut self, id: i32, command: &str) -> (i32, i32, i32, Vec<String>) {
        self.send(ServerboundCommandSuggestion { id, command: command.into() });
        let list = self.pump();
        let answers: Vec<_> = list.iter().filter_map(|p| p.get::<ClientboundCommandSuggestions>()).collect();
        let [a] = answers.as_slice() else { panic!("{command} 要正好一个回答：{answers:?}") };
        (a.id, a.start, a.length, a.suggestions.iter().map(|s| s.text.clone()).collect())
    }

    /// 刚进来时收到的命令树。
    fn first_tree(&mut self) -> ClientboundCommands {
        only_tree(&self.pump())
    }
}

/// 进聊天栏的系统消息，按次序。
fn said(list: &[Received]) -> Vec<Component> {
    let all = list.iter().filter_map(|p| p.get::<ClientboundSystemChat>());
    all.map(|m| {
        assert!(!m.overlay, "该进聊天栏：{m:?}");
        m.content.clone()
    })
    .collect()
}

/// 照收到的包，玩家列表里有谁，按进来的先后。
fn player_list(list: &[Received]) -> Vec<GameProfile> {
    let mut out: Vec<GameProfile> = Vec::new();
    for p in list {
        if let Some(p) = p.get::<ClientboundPlayerInfoUpdate>() {
            for e in p.new_entries() {
                out.retain(|o| o.id != e.profile_id);
                out.push(e.profile.clone().expect("加人要有档案"));
            }
        } else if let Some(p) = p.get::<ClientboundPlayerInfoRemove>() {
            out.retain(|o| !p.profile_ids.contains(&o.id));
        }
    }
    out
}

// ---------------- 命令树 ----------------

fn trees(list: &[Received]) -> Vec<&ClientboundCommands> {
    list.iter().filter_map(|p| p.get()).collect()
}

fn only_tree(list: &[Received]) -> ClientboundCommands {
    let all = trees(list);
    assert_eq!(all.len(), 1, "要正好发一次命令树");
    all[0].clone()
}

fn name(n: &CommandNode) -> &str {
    match &n.stub {
        CommandNodeStub::Root => "",
        CommandNodeStub::Literal { id } | CommandNodeStub::Argument { id, .. } => id,
    }
}

/// 从根起依次叫这些名字的节点的下标。
fn find(t: &ClientboundCommands, path: &[&str]) -> Option<u32> {
    path.iter().try_fold(t.root_index, |at, want| {
        let children = &t.entries[at as usize].children;
        children.iter().copied().find(|c| name(&t.entries[*c as usize]) == *want)
    })
}

fn has(t: &ClientboundCommands, command: &str) -> bool {
    find(t, &[command]).is_some()
}

fn node<'a>(t: &'a ClientboundCommands, path: &[&str]) -> &'a CommandNode {
    &t.entries[find(t, path).unwrap_or_else(|| panic!("树里没有 {path:?}")) as usize]
}

/// 参数的 (类型, 属性, 候选从哪来)。
fn arg(t: &ClientboundCommands, path: &[&str]) -> (String, Vec<u8>, Option<String>) {
    match &node(t, path).stub {
        CommandNodeStub::Argument { argument_type, properties, suggestion_id, .. } => (argument_type.to_string(), properties.to_vec(), suggestion_id.map(|s| s.to_string())),
        other => panic!("{path:?} 不是参数：{other:?}"),
    }
}

// ---------------- 聊天栏的一行走上行包 ----------------

// net-commands / 聊天栏的一行走上行包 / 单人执行命令
#[test]
fn 单人执行命令() {
    let mut a = Single::new(true);
    a.pump();
    assert_ne!(a.g.time.now(), 1000.0, "前提：原来不是 1000");
    let ticks = a.g.ticks;
    let list = a.command("time set 1000");
    assert_eq!(a.g.time.now(), 1000.0);
    assert_eq!(a.g.ticks, ticks, "没有走刻");
    let out = said(&list);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].key(), Some("commands.time.set.absolute"));
}

// net-commands / 聊天栏的一行走上行包 / 单人说话
#[test]
fn 单人说话() {
    let mut a = Single::new(false);
    assert_eq!(said(&a.pump()), [], "前提：还没有人说话");
    a.send(ServerboundChat { message: "hello".into(), time_stamp: 0 });
    assert_eq!(said(&a.pump()), [Component::translatable_with("chat.type.text", ["Alice", "hello"])]);
}

// net-commands / 聊天栏的一行走上行包 / 服务端不收不允许的字符
#[test]
fn 服务端不收不允许的字符() {
    for bad in ["ban Dave a§b", "ban Dave a\nb"] {
        let dir = TempDir::new();
        let mut server = dedicated(&dir);
        server.player_list_mut().op(&GameProfile::offline("Bob"), 4);
        let mut bob = enter(&mut server, ["Bob"]);
        bob[0].command("ban Carol ab");
        wait(&mut server, &mut bob, "前提：没有那种字符的执行得了", |s, _| !s.player_list().bans.is_empty());
        let bans = || std::fs::read_to_string(dir.0.join("banned-players.json")).expect("读不了封禁名单");
        let before = bans();
        assert!(before.contains("ab"), "前提：封了 Carol：{before}");

        bob[0].command(bad);
        wait(&mut server, &mut bob, "断开", |s, c| c[0].reason.is_some() && s.online().is_empty());
        let reason = bob[0].reason.as_ref().and_then(Component::key);
        assert_eq!(reason, Some("multiplayer.disconnect.illegal_characters"), "{bad:?}");
        assert_eq!(bans(), before, "{bad:?} 不该执行");
    }
}

// ---------------- 反馈走系统消息 ----------------

// net-commands / 反馈走系统消息 / 不认识的命令
#[test]
fn 不认识的命令() {
    let mut a = Single::new(true);
    a.pump();
    let out = said(&a.command("nosuchcommand"));
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!(out[0].key(), Some("command.unknown.command"));
    assert_eq!([out[0].color(), out[1].color()], [RED, RED], "两行都是红的：{out:?}");
}

// net-commands / 反馈走系统消息 / 说话在反馈前面
#[test]
fn 说话在反馈前面() {
    let dir = TempDir::new();
    dir.pack("a");
    dir.write("a/data/t/function/f.mcfunction", "say hi\nreturn 7\n");
    let mut a = Single::with_packs(&dir);
    assert_eq!(a.g.cmd.engine.functions(), ["t:f"], "前提：函数载入了");
    a.pump();
    let out = said(&a.command("function t:f"));
    assert_eq!(out.first(), Some(&Component::translatable_with("chat.type.announcement", ["Alice", "hi"])), "{out:?}");
    let feedback: Vec<_> = out[1..].iter().map(|c| c.key().unwrap_or_default()).collect();
    assert!(feedback.contains(&"commands.function.result"), "要有执行完的反馈：{out:?}");
    assert!(feedback.iter().all(|k| k.starts_with("commands.function.")), "say 只有一行，后面都是反馈：{out:?}");
}

// net-commands / 反馈走系统消息 / 带颜色的字
#[test]
fn 带颜色的字() {
    let mut a = Single::new(true);
    a.pump();
    let out = said(&a.command(r#"tellraw @s {"text":"hi","color":"gold"}"#));
    assert_eq!(out, [Component::literal("hi").with_color(0xFFAA00)]);
}

// net-commands / 反馈走系统消息 / 函数说的话
#[test]
fn 函数说的话() {
    let dir = TempDir::new();
    dir.pack("a");
    dir.write("a/data/minecraft/tags/function/tick.json", r#"{"values":["t:tick"]}"#);
    dir.write("a/data/t/function/tick.mcfunction", "say hi\n");
    let mut a = Single::with_packs(&dir);
    assert_eq!(said(&a.pump()), [], "前提：没走刻就没有话");
    let line = Component::translatable_with("chat.type.announcement", ["Server", "hi"]);
    assert_eq!(said(&a.tick()), [line.clone()], "这一刻走完就收到，只有一次");
    assert_eq!(said(&a.pump()), [], "两刻之间不再发一遍");
    assert_eq!(said(&a.tick()), [line], "下一刻又跑一次函数，又是一行");
}

// ---------------- 标题走包 ----------------

#[derive(Debug, PartialEq)]
enum Shown {
    Times(i32, i32, i32),
    Subtitle(Component),
    Title(Component),
    ActionBar(Component),
    Clear { reset_times: bool },
}

fn shown(p: &Received) -> Option<Shown> {
    if let Some(p) = p.get::<ClientboundSetTitlesAnimation>() {
        return Some(Shown::Times(p.fade_in, p.stay, p.fade_out));
    }
    if let Some(p) = p.get::<ClientboundSetSubtitleText>() {
        return Some(Shown::Subtitle(p.text.clone()));
    }
    if let Some(p) = p.get::<ClientboundSetTitleText>() {
        return Some(Shown::Title(p.text.clone()));
    }
    if let Some(p) = p.get::<ClientboundSetActionBarText>() {
        return Some(Shown::ActionBar(p.text.clone()));
    }
    p.get::<ClientboundClearTitles>().map(|p| Shown::Clear { reset_times: p.reset_times })
}

// net-commands / 标题走包 / 标题
#[test]
fn 标题() {
    let mut a = Single::new(true);
    assert_eq!(a.pump().iter().filter_map(shown).count(), 0, "前提：还没有标题");
    let steps = [
        ("title @s times 1 2 3", Shown::Times(1, 2, 3)),
        (r#"title @s subtitle "b""#, Shown::Subtitle(Component::literal("b"))),
        (r#"title @s title "a""#, Shown::Title(Component::literal("a"))),
        (r#"title @s actionbar "c""#, Shown::ActionBar(Component::literal("c"))),
        ("title @s clear", Shown::Clear { reset_times: false }),
        ("title @s reset", Shown::Clear { reset_times: true }),
    ];
    // 一起发，一次收：次序也要对
    for (command, _) in &steps {
        a.send(ServerboundChatCommand { command: command.to_string() });
    }
    let got: Vec<Shown> = a.pump().iter().filter_map(shown).collect();
    assert_eq!(got, steps.map(|s| s.1));
}

// ---------------- 命令树发给客户端 ----------------

// net-commands / 命令树发给客户端 / 只有能用的
#[test]
fn 只有能用的() {
    let mut a = Single::new(false);
    let t = a.first_tree();
    assert!(has(&t, "help") && has(&t, "me"));
    assert!(!has(&t, "time") && !has(&t, "give"));
}

// net-commands / 命令树发给客户端 / 打开作弊
#[test]
fn 打开作弊() {
    let mut a = Single::new(false);
    assert!(!has(&a.first_tree(), "time"), "前提：原来没有 time");
    assert!(trees(&a.pump()).is_empty(), "前提：没改就不发");
    a.g.allow_commands = true;
    let t = only_tree(&a.pump());
    assert!(has(&t, "time") && has(&t, "give"));
    for _ in 0..3 {
        assert!(trees(&a.tick()).is_empty() && trees(&a.pump()).is_empty(), "没有再改就不再发");
    }
}

// net-commands / 命令树发给客户端 / 重定向
#[test]
fn 重定向() {
    let mut a = Single::new(true);
    let t = a.first_tree();
    assert_eq!(node(&t, &["execute", "run"]).redirect, Some(t.root_index));
    let execute = find(&t, &["execute"]);
    assert!(execute.is_some());
    assert_eq!(node(&t, &["execute", "as", "targets"]).redirect, execute);

    // 单人的内存连接不编码，这里真的编一次
    let protocols = Protocols::game(Arc::default()).expect("包表应建得起来");
    let info = protocols.get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None);
    let bytes = info.encode(&t).unwrap_or_else(|e| panic!("编不了：{e:?}"));
    let back = info.decode(&bytes).unwrap_or_else(|e| panic!("解不了：{e:?}"));
    // 整棵树太长，不一样时不打印
    assert!(back.get::<ClientboundCommands>() == Some(&t), "解码后和原来不一样");
}

// net-commands / 命令树发给客户端 / 参数类型
#[test]
fn 参数类型() {
    let mut a = Single::new(true);
    let t = a.first_tree();
    let (ty, properties, _) = arg(&t, &["time", "set", "time"]);
    assert_eq!((ty.as_str(), properties), ("minecraft:time", vec![0; 4]));
}

// net-commands / 命令树发给客户端 / 专用服务器的权限
#[test]
fn 专用服务器的权限() {
    let dir = TempDir::new();
    let mut server = dedicated(&dir);
    assert!(server.player_list().ops.is_empty(), "前提：没有管理员");
    let mut alice = enter(&mut server, ["Alice"]);
    wait(&mut server, &mut alice, "进来时的命令树", |_, c| !trees(&c[0].packets).is_empty());
    server.execute_console("op Alice");
    wait(&mut server, &mut alice, "升级后的命令树", |_, c| trees(&c[0].packets).len() >= 2);
    server.execute_console("deop Alice");
    wait(&mut server, &mut alice, "降级后的命令树", |_, c| trees(&c[0].packets).len() >= 3);
    let all = trees(&alice[0].packets);
    for command in ["ban", "give"] {
        assert_eq!(all.iter().map(|t| has(t, command)).collect::<Vec<_>>(), [false, true, false], "{command}");
    }
    assert!(all.iter().all(|t| has(t, "help")), "前提：不是空的树");
}

fn init_time(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("time").then(literal("rmctest").executes(|_| Ok(1))));
    });
}

/// 和原版 `/time` 重名的指令。
static TIME: ModDef = ModDef { id: "rmc_test_time", deps: &[], init: init_time };

// net-commands / 命令树发给客户端 / 需求正文：模组指令在内，和它重名的原版命令不在内
#[test]
fn 模组指令盖掉重名的() {
    let mut a = Single::with_mod(&TIME);
    let t = a.first_tree();
    let root = &t.entries[t.root_index as usize];
    assert_eq!(root.children.iter().filter(|c| name(&t.entries[**c as usize]) == "time").count(), 1);
    assert!(find(&t, &["time", "rmctest"]).is_some(), "是模组的那个");
    assert!(find(&t, &["time", "set"]).is_none(), "不是原版的那个");
    assert!(has(&t, "give"), "别的原版命令还在");
}

fn init_random(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("random").requires(|s| s.has_permission(PermissionLevel::Gamemasters)).executes(|_| Ok(1)));
    });
}

/// 和原版 `/random`（谁都能用）重名，但是要 2 级。
static RANDOM: ModDef = ModDef { id: "rmc_test_random", deps: &[], init: init_random };

// net-commands / 命令树发给客户端 / 需求正文：重名的归模组，模组的他用不了时也不露出原版的
#[test]
fn 重名的模组指令用不了时不给原版的() {
    let mut plain = Single::new(false);
    assert!(has(&plain.first_tree(), "random"), "前提：原版的不用权限");
    let mut a = Single::with_mod(&RANDOM);
    a.g.allow_commands = false;
    assert!(!has(&a.first_tree(), "random"));
}

// ---------------- 补全读收到的命令树 ----------------

// net-commands / 补全读收到的命令树 / 在线的人（服务端给的东西够不够；候选的计算在 client 测）
#[test]
fn 在线的人() {
    let dir = TempDir::new();
    let mut server = dedicated(&dir);
    server.player_list_mut().op(&GameProfile::offline("Alice"), 4);
    let mut clients = enter(&mut server, ["Alice", "Bob"]);
    wait(&mut server, &mut clients, "Alice 收到命令树和两个人", |_, c| !trees(&c[0].packets).is_empty() && player_list(&c[0].packets).len() >= 2);
    let mut online = player_list(&clients[0].packets);
    online.sort_by(|a, b| a.name.cmp(&b.name));
    assert_eq!(online, ["Alice", "Bob"].map(GameProfile::offline));

    let t = only_tree(&clients[0].packets);
    let (ty, properties, suggestions) = arg(&t, &["kick", "targets"]);
    // 标志：1 只能选一个，2 只能选玩家
    assert_eq!((ty.as_str(), properties), ("minecraft:entity", vec![2]));
    assert_eq!(suggestions, None, "候选客户端自己就知道，不用问");
}

// net-commands / 补全读收到的命令树 / 要问服务端的（服务端的回答；什么时候问在 client 测）
#[test]
fn 要问服务端的() {
    let dir = TempDir::new();
    dir.pack("a");
    dir.pack("b");
    let mut a = Single::with_packs(&dir);
    let t = a.first_tree();
    assert_eq!(arg(&t, &["datapack", "enable", "name"]).2.as_deref(), ASK_SERVER);

    a.command(r#"datapack disable "file/b""#);
    let packs = a.g.cmd.engine.packs();
    assert!(packs.is_enabled("file/a") && !packs.is_enabled("file/b"), "前提：只停用了 b");
    let b = vec![r#""file/b""#.to_string()];
    assert_eq!(a.ask(42, "/datapack enable "), (42, 17, 0, b.clone()));
    // 打了几个字：换掉的是这几个字
    assert_eq!(a.ask(43, r#"/datapack enable "fi"#), (43, 17, 3, b));
}

fn init_pick(r: &mut Registrar) {
    r.register_commands(|d| {
        let what = argument("what", ArgumentType::Word).suggests(|_| vec!["alpha".to_string(), "beta".to_string()]);
        d.register(literal("rmctest").then(literal("pick").then(what.executes(|_| Ok(1)))));
    });
}

/// `/rmctest pick <what>`，候选是自己给的。
static PICK: ModDef = ModDef { id: "rmc_test_pick", deps: &[], init: init_pick };

// net-commands / 补全读收到的命令树 / 模组自己的候选（树里写着去问，服务端答模组给的）
#[test]
fn 模组自己的候选() {
    let mut a = Single::with_mod(&PICK);
    let t = a.first_tree();
    assert_eq!(arg(&t, &["rmctest", "pick", "what"]).2.as_deref(), ASK_SERVER);
    assert_eq!(a.ask(7, "/rmctest pick "), (7, 14, 0, vec!["alpha".to_string(), "beta".to_string()]));
}

// ---------------- 单人也有玩家列表 ----------------

// net-commands / 单人也有玩家列表 / 自己在里面
#[test]
fn 自己在里面() {
    let mut a = Single::new(false);
    assert_eq!(player_list(&a.tick()), [GameProfile::offline("Alice")]);
}

// ---------------- 专用服务器 ----------------

/// 等一件一定会发生的事最多等多久。只是防止卡死，不是性能要求。
const LONG: Duration = Duration::from_secs(20);

/// 客户端用的网络线程，各条测试共用。
static NET: LazyLock<Net> = LazyLock::new(|| Net::new(NetConfig::default()).unwrap());

fn dedicated(dir: &TempDir) -> DedicatedServer {
    // 没有官方 jar 只开得了超平坦；视距取最小的，少加载些用不着的
    dir.write("server.properties", "server-ip=127.0.0.1\nserver-port=0\nrmc-websocket-port=-1\nwhite-list=false\nlevel-type=minecraft:flat\nview-distance=2\n");
    DedicatedServer::start(&dir.0, Tuning { log: false, ..Tuning::default() }, WorldSetup::plain()).unwrap_or_else(|e| panic!("服务器起不来：{e}"))
}

struct Client {
    inner: ClientConnection,
    playing: bool,
    /// 按次序收到的游戏包，成包的拆开。
    packets: Vec<Received>,
    /// 断开的原因。
    reason: Option<Component>,
}

impl Client {
    fn connect(server: &DedicatedServer, name: &str) -> Client {
        let addr = server.quic_addr().expect("没有听 QUIC");
        let address = Address { scheme: Scheme::Quic, host: addr.ip().to_string(), port: addr.port(), path: String::new() };
        let mut config = ClientConfig::new(HANDSHAKE_VERSION);
        config.quic_timeout = LONG;
        let mut pending = NET.connect(vec![Target { address, auth: ServerAuth::Insecure }], config);
        // 比客户端自己的时限多留一点，让它先报出原因
        let result = pending.wait_timeout(LONG + Duration::from_secs(5)).expect("连接一直没有结果");
        let connection = result.unwrap_or_else(|e| panic!("连不上：{e}"));
        let inner = ClientConnection::new(connection, Protocols::game(Arc::default()).unwrap(), ClientOptions::new(name));
        Client { inner, playing: false, packets: Vec::new(), reason: None }
    }

    fn step(&mut self) {
        self.inner.tick(&mut ());
        let Client { inner, playing, packets, reason } = self;
        inner.process(&mut (), |_, e| match e {
            ClientEvent::Joined { .. } => *playing = true,
            ClientEvent::Reconfiguring => *playing = false,
            ClientEvent::Packet(p) => packets.push(p),
            ClientEvent::Bundle(all) => packets.extend(all),
            ClientEvent::Disconnected { reason: r, .. } => *reason = Some(r),
        });
    }

    fn command(&self, command: &str) {
        self.inner.send(ServerboundChatCommand { command: command.into() }).unwrap_or_else(|e| panic!("命令发不出去：{e}"));
    }
}

/// 轮流推进服务器和客户端，直到条件成立。
fn wait(server: &mut DedicatedServer, clients: &mut [Client], what: &str, mut done: impl FnMut(&DedicatedServer, &[Client]) -> bool) {
    let end = Instant::now() + LONG;
    loop {
        server.tick();
        clients.iter_mut().for_each(Client::step);
        if done(server, clients) {
            return;
        }
        if Instant::now() >= end {
            let reasons: Vec<_> = clients.iter().map(|c| &c.reason).collect();
            panic!("等不到：{what}\n各客户端的断开原因：{reasons:?}\n服务器日志：{:#?}", server.log_lines());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// 这些人用离线模式进游戏。
fn enter<const N: usize>(server: &mut DedicatedServer, names: [&str; N]) -> [Client; N] {
    let mut clients = names.map(|name| Client::connect(server, name));
    wait(server, &mut clients, "都进了游戏", |s, c| c.iter().all(|c| c.playing) && s.online().len() == N);
    clients
}
