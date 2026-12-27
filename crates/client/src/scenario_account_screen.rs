//! 能力 account-auth「账号页」「单人游戏的身份」的场景测试（openspec 变更 account-client）。
//!
//! 「单人游戏的身份」从聊天栏的 `commands::say` 发命令，和游戏里同一条路；翻译是假的（[`tr`]）。
//! 输入走菜单真的处理函数（鼠标按下、按键、输入法），登录走真的 HTTP，对面是进程里的假账号服务器（回环地址、随机端口）。
//! 没有官方 jar 也能跑：每个字都画成缺字框，但是各占图集里自己的一格，所以从画出来的四边形认得出是哪个字。

use crate::camera::Controller;
use crate::commands::{Reply, say};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::chat::{RED, WHITE};
use crate::gui::menu::{Cmd, Menu, Page};
use crate::options::Options;
use crate::testkit::{Flat, hints};
use account::Status;
use account::fake::{FakeProfile, FakeServer};
use glam::DVec3;
use protocol::{GameProfile, Uuid};
use sim::player::GameMode;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use winit::keyboard::KeyCode;

const EMAIL: &str = "alice@example.test";
/// 这几个字页面上别处都没有，画出来一个就是露了。
const PASSWORD: &str = "ΨζΩξ";
const ALICE: Uuid = Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);
const BLAKE: Uuid = Uuid(0x9999_aaaa_bbbb_4ccc_8ddd_eeee_ffff_0001);

/// 测试自己的临时目录，丢掉就删。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-account-screen-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 每几毫秒看一次，10 秒还不成就失败。
#[track_caller]
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "等了 10 秒：{what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// 开着的菜单，停在标题画面，没有登录。
struct Stage {
    g: Gui,
    o: Options,
    m: Menu,
    _dir: TempDir,
}

impl Stage {
    fn new() -> Stage {
        let dir = TempDir::new();
        let o = Options::default();
        assert_eq!(o.language, "zh_cn", "前提：默认语言是中文");
        let mut g = Gui::new(None, None, "zh_cn");
        g.resize(1280, 720);
        g.login = Some(account::Login::load(dir.0.join("account.json")));
        let m = Menu::title(&mut g, &o, false);
        Stage { g, o, m, _dir: dir }
    }

    /// 从标题画面点进账号页。
    fn open() -> Stage {
        let mut s = Stage::new();
        s.click("Open(Account)");
        assert!(s.m.page() == Page::Account, "标题画面的按钮应打开账号页");
        s
    }

    /// 鼠标点一个控件。
    #[track_caller]
    fn click(&mut self, id: &str) {
        self.g.mouse = self.m.test_center(&mut self.g, &self.o, id);
        self.m.mouse_down(&mut self.g, &mut self.o, 0, false);
        self.m.mouse_up();
    }

    fn key(&mut self, code: KeyCode, ctrl: bool) {
        self.m.key(&mut self.g, &mut self.o, code, None, false, ctrl, false, &mut || None);
    }

    /// 一个字一个字按出来。哪个键不要紧，菜单看的是它打出的字。
    fn type_text(&mut self, s: &str) {
        for c in s.chars() {
            let t = c.to_string();
            self.m.key(&mut self.g, &mut self.o, KeyCode::KeyQ, Some(&t), false, false, false, &mut || None);
        }
    }

    fn status(&self) -> Status {
        self.g.login.as_ref().unwrap().status()
    }

    /// 像每帧那样收结果，等到不忙。
    #[track_caller]
    fn settle(&mut self) {
        let l = self.g.login.as_mut().unwrap();
        wait("登录还没有结果", || {
            l.poll();
            l.status() != Status::Busy
        });
    }

    fn labels(&mut self) -> Vec<String> {
        self.m.test_widgets(&mut self.g, &self.o).into_iter().map(|w| w.2).collect()
    }

    /// 输入框里真正的字（密码框也是原文）。先排一遍版，刚换了页面也找得到框。
    #[track_caller]
    fn field(&mut self, id: &str) -> String {
        self.labels();
        self.m.test_field(id)
    }

    #[track_caller]
    fn assert_shows(&mut self, text: &str) {
        let all = self.labels();
        assert!(all.iter().any(|l| l == text), "页面上应有「{text}」，现在是 {all:?}，原因 {:?}", self.g.login.as_ref().unwrap().problem);
    }

    /// 画一帧，返回画出来的字；给了 `id` 就只要那个控件里面的。带阴影的字先画一遍阴影，所以出现两次。
    fn drawn(&mut self, id: Option<&str>) -> String {
        let mut cv = Canvas::new(self.g.scale as f32, self.g.atlas.white);
        self.m.draw(&mut self.g, &mut cv, &self.o);
        let within = id.map(|id| {
            let all = self.m.test_detail(&mut self.g, &self.o);
            all.iter().find(|w| w.id == id).unwrap_or_else(|| panic!("没有控件 {id}")).r.map(|v| v * cv.scale)
        });
        // 每个字在图集里的哪一格
        let mut alphabet: Vec<char> = self.labels().concat().chars().chain(EMAIL.chars()).chain(PASSWORD.chars()).chain("*_".chars()).collect();
        alphabet.sort_unstable();
        alphabet.dedup();
        let mut cells = Vec::new();
        for c in alphabet {
            let mut one = Canvas::new(1.0, self.g.atlas.white);
            self.g.text(&mut one, &c.to_string(), 0.0, 0.0, 0xFFFF_FFFF, false);
            if let [a, _, b, ..] = one.verts[..] {
                cells.push((c, a.uv, b.uv));
            }
        }
        let mid = |a: [f32; 2], b: [f32; 2]| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let mut out = String::new();
        for q in cv.verts.chunks(6) {
            let (at, uv) = (mid(q[0].pos, q[2].pos), mid(q[0].uv, q[2].uv));
            if within.is_some_and(|[x, y, w, h]| at[0] < x || at[1] < y || at[0] > x + w || at[1] > y + h) {
                continue;
            }
            let hit = cells.iter().find(|(_, a, b)| (0..2).all(|k| uv[k] > a[k] && uv[k] < b[k]));
            out.extend(hit.map(|h| h.0));
        }
        out
    }

    /// 密码框里画出来的字，去掉光标。整页都不能有密码里的字。
    #[track_caller]
    fn assert_masked(&mut self, stars: usize, when: &str) {
        let page = self.drawn(None);
        assert!(!page.contains(|c: char| PASSWORD.contains(c)), "{when}：密码画出来了：{page}");
        let field = self.drawn(Some("Field(Password)")).replace('_', "");
        assert_eq!(field, "*".repeat(stars * 2), "{when}：密码框里应画 {stars} 个星号（带阴影）");
    }

    fn take_copies(&mut self) -> Vec<String> {
        let all = std::mem::take(&mut self.m.cmds);
        all.into_iter().filter_map(|c| if let Cmd::Copy(s) = c { Some(s) } else { None }).collect()
    }
}

/// account-auth / 账号页 / 用键盘登录
#[test]
fn sign_in_with_keyboard() {
    let fake = FakeServer::start();
    fake.add_user(EMAIL, PASSWORD, vec![FakeProfile::new(ALICE, "Alice")]);
    let mut s = Stage::open();
    // 打开时光标就在地址框里
    s.type_text(&fake.root());
    s.key(KeyCode::Tab, false);
    s.type_text(EMAIL);
    s.key(KeyCode::Tab, false);
    s.type_text(PASSWORD);
    assert!(s.status() == Status::SignedOut, "还没有按回车");
    s.key(KeyCode::Enter, false);
    assert!(s.status() == Status::Busy, "按了回车应开始登录");
    s.settle();
    s.assert_shows("Alice");
    s.assert_shows("测试账号服务器");
    assert!(s.status() == Status::SignedIn);
    // 回到标题画面，按钮上是角色名
    s.key(KeyCode::Escape, false);
    assert!(s.m.page() == Page::Title);
    s.assert_shows("Alice");
}

/// account-auth / 账号页（需求正文：用鼠标登录、选角色、退出）
#[test]
fn choose_and_sign_out_with_mouse() {
    let fake = FakeServer::start();
    fake.add_user(EMAIL, PASSWORD, vec![FakeProfile::new(ALICE, "Alice"), FakeProfile::new(BLAKE, "Blake")]);
    let mut s = Stage::open();
    for (field, text) in [("Field(Address)", fake.root()), ("Field(Email)", EMAIL.into()), ("Field(Password)", PASSWORD.into())] {
        s.click(field);
        s.m.ime(&text);
    }
    s.click("SignIn");
    s.settle();
    s.assert_shows("Alice");
    s.assert_shows("Blake");
    s.click("Profile(1)");
    s.settle();
    assert!(s.status() == Status::SignedIn, "选了角色应登录好：{:?}", s.g.login.as_ref().unwrap().problem);
    s.assert_shows("Blake");
    assert!(!s.labels().iter().any(|l| l == "Alice"), "没选的角色不该还在");
    s.click("SignOut");
    assert!(s.status() == Status::SignedOut);
    assert_eq!(s.field("Field(Password)"), "", "退出以后密码框是空的");
    wait("退出以后令牌还没吊销", || fake.token_count() == 0);
}

/// account-auth / 账号页 / 密码不露出来
#[test]
fn password_stays_hidden() {
    let mut s = Stage::open();
    // 对照：同样的操作在邮箱框里，画的是原文，复制、剪切都到剪贴板
    s.click("Field(Email)");
    s.type_text(EMAIL);
    s.key(KeyCode::KeyA, true);
    s.key(KeyCode::KeyC, true);
    s.key(KeyCode::KeyX, true);
    assert_eq!(s.take_copies(), [EMAIL, EMAIL], "对照：邮箱能复制、剪切");
    s.type_text(EMAIL);

    s.click("Field(Password)");
    s.assert_masked(0, "还没输入");
    assert_eq!(s.drawn(Some("Field(Email)")), EMAIL.repeat(2), "对照：邮箱画的是原文，说明认得出画的字");
    // 输入法还没选定的字也不能露
    s.m.preedit(PASSWORD);
    s.assert_masked(PASSWORD.chars().count(), "输入法正在拼");
    s.m.preedit("");
    s.type_text(PASSWORD);
    s.assert_masked(PASSWORD.chars().count(), "按键输入以后");

    s.key(KeyCode::KeyA, true);
    s.assert_masked(PASSWORD.chars().count(), "全选以后");
    s.key(KeyCode::KeyC, true);
    s.key(KeyCode::KeyX, true);
    assert_eq!(s.take_copies(), Vec::<String>::new(), "密码框里复制、剪切都不碰剪贴板");
    assert_eq!(s.field("Field(Password)"), PASSWORD, "剪切不成，字也不该没了");

    // 离开的两种办法：Esc 和「完成」
    s.key(KeyCode::Escape, false);
    assert!(s.m.page() == Page::Title, "Esc 应回标题画面");
    s.click("Open(Account)");
    s.assert_masked(0, "按 Esc 离开再回来");
    assert_eq!(s.field("Field(Password)"), "", "按 Esc 离开再回来，框是空的");

    s.click("Field(Password)");
    s.type_text(PASSWORD);
    s.click("Back");
    assert!(s.m.page() == Page::Title, "「完成」应回标题画面");
    s.click("Open(Account)");
    assert_eq!(s.field("Field(Password)"), "", "点「完成」离开再回来，框是空的");
}

/// account-auth / 账号页 / 明文地址
#[test]
fn plain_http_address_warns() {
    let mut s = Stage::open();
    // 只填地址，不登录，不会真的去连
    let mut warned = |address: &str| {
        s.click("Field(Address)");
        s.key(KeyCode::KeyA, true);
        s.type_text(address);
        assert_eq!(s.field("Field(Address)"), address, "前提：框里是这个地址");
        s.labels().iter().any(|l| l.contains("明文"))
    };
    assert!(warned("http://accounts.example.test/"), "外网的 http 地址要警告");
    assert!(!warned("http://127.0.0.1"), "本机的不用");
    assert!(warned("http://203.0.113.7:8080/api/yggdrasil/"), "外网的 IP 也要警告");
    assert!(!warned("https://accounts.example.test/"), "加密的不用");
}

// ---------------- 单人游戏的身份 ----------------

/// 假翻译：没有参数时 `<键>`，有参数时 `<键:参数,参数>`。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("<{key}>") } else { format!("<{key}:{}>", args.join(",")) }
}

/// 刚开的单人世界，允许作弊，没有模组。
fn world() -> Controller {
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    c.game.allow_commands = true;
    // `list uuids` 里每个人的写法由命令那一侧翻译，用的是这张表
    c.game.cmd.words = std::sync::Arc::new([("commands.list.nameAndId".to_string(), "%s (%s)".to_string())].into());
    c
}

/// 发一行命令，聊天栏应正好多一行 `want`。
#[track_caller]
fn check(c: &mut Controller, line: &str, want: &str, color: u32) {
    let Reply::Lines(out) = say(line, c, &mut Flat::default(), &tr) else { panic!("`{line}` 应直接给出聊天栏的行") };
    assert_eq!(out, [(want.to_string(), color)], "`{line}` 的反馈");
}

/// 这个世界里的玩家处处都是 `me`，没有叫 `other` 的人。
#[track_caller]
fn assert_plays_as(c: &mut Controller, me: &GameProfile, other: &str) {
    let name = &me.name;
    // 命令跑到一半引擎不在 `Game` 里，这时也要拿得到
    check(c, "/list uuids", &format!("<commands.list.players:1,8,<commands.list.nameAndId:{name},{}>>", me.id), WHITE);
    let [a, b, d, e] = [96, 64, 32, 0].map(|n| (me.id.0 >> n) as i32);
    check(c, "/data get entity @s UUID", &format!("<commands.data.entity.query:{name},[I; {a}, {b}, {d}, {e}]>"), WHITE);

    // 直接写名字
    check(c, &format!("/tag {name} add seen"), &format!("<commands.tag.add.success.single:seen,{name}>"), WHITE);
    check(c, "/execute if entity @s[tag=seen]", "<commands.execute.conditional.pass_count:1>", WHITE);

    // 选择器的 name=
    check(c, &format!("/execute if entity @a[name={name}]"), "<commands.execute.conditional.pass_count:1>", WHITE);
    check(c, &format!("/execute if entity @a[name={other}]"), "<commands.execute.conditional.fail>", RED);

    // 分数记在名字下：用 @s 写，按名字读得到，别的名字下没有
    let score = |c: &mut Controller, line: &str| {
        let Reply::Lines(out) = say(line, c, &mut Flat::default(), &tr) else { panic!("`{line}` 应直接给出聊天栏的行") };
        assert_eq!(out.len(), 1, "`{line}` 应正好一行：{out:?}");
        out.into_iter().next().unwrap()
    };
    score(c, "/scoreboard objectives add kills dummy");
    assert_eq!(score(c, "/scoreboard players set @s kills 7").1, WHITE);
    let (text, color) = score(c, &format!("/scoreboard players get {name} kills"));
    assert!(color == WHITE && text.starts_with(&format!("<commands.scoreboard.players.get.success:{name},7,")), "按名字应读到 7：{text}");
    let (text, color) = score(c, &format!("/scoreboard players get {other} kills"));
    assert!(color == RED && text.starts_with("<commands.scoreboard.players.get.null:"), "{other} 名下不该有分数：{text}");

    // 补全
    for before in ["tag", "scoreboard players get"] {
        let all = hints(before, c);
        assert!(all.iter().any(|s| s == name), "`/{before} ` 的补全里应有 {name}：{all:?}");
        assert!(!all.iter().any(|s| s == other), "`/{before} ` 的补全里不该有 {other}：{all:?}");
    }

    // 内嵌的服务端认得的也是这个人
    let online: Vec<&GameProfile> = c.local.server.players.iter().map(|p| &p.profile).collect();
    assert_eq!(online.len(), 1, "只有本地玩家：{online:?}");
    assert_eq!((&online[0].name, online[0].id), (name, me.id), "内嵌服务端里的档案");
}

/// account-auth / 单人游戏的身份 / 登录后进世界
#[test]
fn signed_in_player_enters_as_account() {
    let fake = FakeServer::start();
    fake.add_user(EMAIL, PASSWORD, vec![FakeProfile::new(ALICE, "Alice")]);
    let mut s = Stage::open();
    for (field, text) in [("Field(Address)", fake.root()), ("Field(Email)", EMAIL.into()), ("Field(Password)", PASSWORD.into())] {
        s.click(field);
        s.m.ime(&text);
    }
    s.click("SignIn");
    s.settle();
    assert!(s.status() == Status::SignedIn, "前提：登录好了");
    assert_ne!(ALICE, Uuid::offline_player("Alice"), "前提：账号给的 UUID 和按名字算的离线 UUID 不同");

    // 开世界时做的两步：从登录取档案，换上
    let me = crate::who(s.g.login.as_ref().unwrap());
    assert_eq!((me.name.as_str(), me.id), ("Alice", ALICE), "取到的应是账号的角色");
    let mut c = world();
    c.set_me(me.clone()).expect("应能换成账号的角色");
    assert_plays_as(&mut c, &me, "Player");
}

/// account-auth / 单人游戏的身份 / 没登录进世界
#[test]
fn offline_player_keeps_identity() {
    let s = Stage::new();
    assert!(s.status() == Status::SignedOut, "前提：没有登录");
    let me = GameProfile::offline("Player");
    assert_eq!(crate::who(s.g.login.as_ref().unwrap()), me, "没登录取到的应是离线身份");
    // 有账号登录以前就是这个 UUID，不能变
    assert_eq!([96, 64, 32, 0].map(|n| (me.id.0 >> n) as i32), [-1608632253, -450807400, -1786055591, -2146546415]);
    assert_plays_as(&mut world(), &me, "Alice");
}
