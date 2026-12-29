//! 能力 account-auth「启动器传来的账号」「游戏里没有登录」「单人游戏的身份」的场景测试（openspec 变更 launcher-account）。
//!
//! 「单人游戏的身份」从聊天栏的 `commands::say` 发命令，和游戏里同一条路；翻译是假的（[`tr`]）。
//! 账号服务器是进程里的假的（回环地址、随机端口），走真的 HTTP。没有官方 jar 也能跑。
//! 进服务器在 `gui/menu/scenario_multiplayer_screens.rs`，对局域网开放在 `scenario_lan_guests.rs`，
//! 「留着旧文件」在 `net_acceptance` 的 `account` 一轮，查皮肤、登记在 `crates/account/tests/scenario/launcher_account.rs`。

use crate::camera::Controller;
use crate::commands::{Reply, say};
use crate::gui::Gui;
use crate::gui::chat::{RED, WHITE};
use crate::gui::menu::Menu;
use crate::options::Options;
use crate::testkit::{Flat, hints};
use crate::user::{LaunchUser, split};
use account::fake::{FakeProfile, FakeServer};
use account::{Api, Secret};
use glam::DVec3;
use protocol::{GameProfile, Uuid};
use sim::player::GameMode;

const EMAIL: &str = "alice@example.test";
const PASSWORD: &str = "right-password";
const ALICE: Uuid = Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);
const DASHED: &str = "11112222-3333-4444-8555-666677778888";
const UNDASHED: &str = "11112222333344448555666677778888";
const ROOT: &str = "https://accounts.example.test/api/yggdrasil/";
/// 别处都没有的字，打印出来就是露了。
const TOKEN: &str = "s3cr3t-t0k3n";

fn args(line: &[&str]) -> Vec<String> {
    line.iter().map(|s| s.to_string()).collect()
}

#[track_caller]
fn user(line: &[&str]) -> LaunchUser {
    let (user, rest) = split(&args(line)).unwrap_or_else(|e| panic!("{line:?} 应能启动：{e}"));
    assert_eq!(rest, Vec::<String>::new(), "账号的参数都该挑走");
    user
}

/// 有一个角色 Alice 的账号服务器，和启动器会传来的参数。
fn launched() -> (FakeServer, LaunchUser) {
    let fake = FakeServer::start();
    fake.add_user(EMAIL, PASSWORD, vec![FakeProfile::new(ALICE, "Alice")]);
    let session = Api::at_root(&fake.root()).unwrap().authenticate(EMAIL, &Secret::new(PASSWORD), None).expect("启动器登录");
    let u = user(&["--username", "Alice", "--uuid", DASHED, "--accessToken", session.access_token.expose(), "--yggdrasilRoot", &fake.root()]);
    (fake, u)
}

// ---------------- 启动器传来的账号 ----------------

/// account-auth / 启动器传来的账号 / 四个都给；两种写法
#[test]
fn all_four_arguments_in_both_spellings() {
    let want = LaunchUser { name: "Alice".into(), id: ALICE, account: Some((ROOT.into(), Secret::new(TOKEN))) };
    assert_eq!(user(&["--username", "Alice", "--uuid", DASHED, "--accessToken", TOKEN, "--yggdrasilRoot", ROOT]), want);
    let joined = ["--username=Alice".to_string(), format!("--uuid={UNDASHED}"), format!("--accessToken={TOKEN}"), format!("--yggdrasilRoot={ROOT}")];
    assert_eq!(user(&joined.each_ref().map(String::as_str)), want);
    let started = want.start();
    assert!(started.is_online());
    assert_eq!((started.profile().id, started.profile().name.as_str()), (ALICE, "Alice"));
}

/// account-auth / 启动器传来的账号 / 什么都不给
#[test]
fn no_arguments_is_the_offline_player() {
    let u = user(&[]);
    assert_eq!(u, LaunchUser { name: "Player".into(), id: Uuid::offline_player("Player"), account: None });
    assert_eq!(*u.start().profile(), GameProfile::offline("Player"));
}

/// account-auth / 启动器传来的账号 / 离线账号
#[test]
fn offline_account_keeps_name_and_uuid() {
    assert_eq!(user(&["--username", "Bob"]), LaunchUser { name: "Bob".into(), id: Uuid::offline_player("Bob"), account: None });
    let u = user(&["--username", "Bob", "--uuid", DASHED, "--accessToken", "0"]);
    assert_eq!(u, LaunchUser { name: "Bob".into(), id: ALICE, account: None });
    // 只有接口根地址、令牌是空的，也是离线
    assert_eq!(user(&["--username", "Bob", "--yggdrasilRoot", ROOT]).account, None);
    assert_eq!(user(&["--username", "Bob", "--yggdrasilRoot", ROOT, "--accessToken", ""]).account, None);
    assert!(!u.start().is_online());
}

/// account-auth / 启动器传来的账号 / UUID 写坏了
#[test]
fn broken_uuid_falls_back_to_the_name() {
    for bad in ["not-a-uuid", "", "1111222233334444855566667777888"] {
        assert_eq!(user(&["--username", "Bob", "--uuid", bad]).id, Uuid::offline_player("Bob"), "「{bad}」");
    }
}

/// account-auth / 启动器传来的账号 / 启动不了的写法
#[test]
fn mistakes_stop_the_start_and_name_the_argument() {
    let long = "a".repeat(17);
    let cases: [(&str, &[&str]); 12] = [
        ("--username", &["--accessToken", TOKEN, "--username", "小 明"]),
        ("--username", &["--accessToken", TOKEN, "--username", "小\u{200b}明"]),
        ("--username", &["--accessToken", TOKEN, "--username", "§c小明"]),
        ("--username", &["--accessToken", TOKEN, "--username"]),
        ("--uuid", &["--accessToken", TOKEN, "--uuid", "--fov", "90"]),
        ("--accessToken", &["--username", "Alice", "--accessToken", "--uuid", DASHED]),
        ("--yggdrasilRoot", &["--accessToken", TOKEN, "--yggdrasilRoot"]),
        ("--username", &["--accessToken", TOKEN, "--username", ""]),
        ("--username", &["--accessToken", TOKEN, "--username", &long]),
        ("--yggdrasilRoot", &["--accessToken", TOKEN, "--yggdrasilRoot", ""]),
        ("--yggdrasilRoot", &["--accessToken", TOKEN, "--yggdrasilRoot", "ftp://example.test/"]),
        ("--yggdrasilRoot", &["--accessToken", TOKEN, "--yggdrasilRoot", "a b"]),
    ];
    for (which, line) in cases {
        let e = split(&args(line)).expect_err(&format!("{line:?} 不该启动"));
        assert!(e.contains(which), "{line:?} 的原因里要有 {which}：{e}");
        assert!(!e.contains(TOKEN), "原因里有令牌：{e}");
    }
    // 对照：正好 16 个字、别的文字的名字可以
    assert_eq!(user(&["--username", &long[1..]]).name, long[1..]);
    assert_eq!(user(&["--username", "小明"]).name, "小明");
}

/// account-auth / 启动器传来的账号 / 别的参数照旧
#[test]
fn other_arguments_are_left_alone() {
    let line = ["--fov", "90", "--userType", "msa", "--username", "Alice", "--xuid", "1", "--accessToken", TOKEN, "--clientId", "2", "--offscreen", "--what=x"];
    let (u, rest) = split(&args(&line)).unwrap();
    assert_eq!(u.name, "Alice");
    // 不认得的由后面的人打印，所以令牌不能在里面
    assert_eq!(rest, ["--fov", "90", "--offscreen", "--what=x"]);
    // 没有值的、写成一个参数的也一样
    let (_, rest) = split(&args(&["--xuid", "--clientId=", "--userType", "--fov", "90"])).unwrap();
    assert_eq!(rest, ["--fov", "90"]);
}

/// account-auth / 启动器传来的账号（需求正文：令牌不进日志）
#[test]
fn token_is_not_in_the_debug_output() {
    let shown = format!("{:?}", user(&["--username", "Alice", "--accessToken", TOKEN, "--yggdrasilRoot", ROOT]));
    assert!(shown.contains(ROOT) && !shown.contains(TOKEN), "{shown}");
}

// ---------------- 游戏里没有登录 ----------------

/// account-auth / 游戏里没有登录 / 标题画面
#[test]
fn title_screen_is_the_same_with_and_without_an_account() {
    let (_fake, online) = launched();
    let o = Options::default();
    let widgets = |u: &LaunchUser| {
        let mut g = Gui::new(None, None, "zh_cn");
        g.resize(1280, 720);
        g.user = u.start();
        g.user.game_profile();
        let all: Vec<_> = Menu::title(&mut g, &o, false).test_detail(&mut g, &o).into_iter().map(|w| (w.id, w.label, w.tip, w.r)).collect();
        (all, g.size)
    };
    let (offline, size) = widgets(&LaunchUser::default());
    assert_eq!(widgets(&online).0, offline, "有没有账号都一样");
    assert!(offline.iter().any(|w| w.0 == "Quit"), "对照：标题画面的按钮都在：{offline:?}");
    let corner: Vec<_> = offline.iter().filter(|(.., [x, y, w, _])| x + w > size.0 / 2.0 + 110.0 && *y < size.1 / 4.0).collect();
    assert!(corner.is_empty(), "右上角不该有东西：{corner:?}");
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
fn launched_player_enters_as_account() {
    let (_fake, u) = launched();
    assert_ne!(ALICE, Uuid::offline_player("Alice"), "前提：账号给的 UUID 和按名字算的离线 UUID 不同");
    // 开世界时做的两步：取档案，换上
    let me = u.start().game_profile();
    assert_eq!((me.name.as_str(), me.id), ("Alice", ALICE), "取到的应是账号的角色");
    let mut c = world();
    c.set_me(me.clone()).expect("应能换成账号的角色");
    assert_plays_as(&mut c, &me, "Player");
}

/// account-auth / 单人游戏的身份 / 中文名字进世界；net-protocol / 登录 / 命令里的中文名字（不加引号，选择器里也一样，补全里有）
#[test]
fn chinese_name_plays_and_works_in_commands() {
    for name in ["小明", "一二三四五六七八九十一二三四五六"] {
        let me = user(&["--username", name]).start().game_profile();
        assert_eq!(me, GameProfile::offline(name));
        let mut c = world();
        c.set_me(me.clone()).expect("中文名字应能进单人世界");
        assert_plays_as(&mut c, &me, "小红");
        // 加引号的写法照旧
        check(&mut c, &format!("/execute if entity @a[name=\"{name}\"]"), "<commands.execute.conditional.pass_count:1>", WHITE);
        check(&mut c, &format!("/tag \"{name}\" remove seen"), &format!("<commands.tag.remove.success.single:seen,{name}>"), WHITE);
    }
}

/// account-auth / 单人游戏的身份 / 没登录进世界
#[test]
fn offline_player_keeps_identity() {
    let me = GameProfile::offline("Player");
    assert_eq!(LaunchUser::default().start().game_profile(), me, "没有账号参数取到的应是离线身份");
    // 有账号参数以前就是这个 UUID，不能变
    assert_eq!([96, 64, 32, 0].map(|n| (me.id.0 >> n) as i32), [-1608632253, -450807400, -1786055591, -2146546415]);
    assert_plays_as(&mut world(), &me, "Alice");
}
