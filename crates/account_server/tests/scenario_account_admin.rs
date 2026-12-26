//! 能力 `account-admin` 的场景测试：真的跑 `account_server <命令>`，再用 HTTP 和库看结果。
//!
//! 多数测试经 [`both`] 做两遍：服务器关着时程序自己开数据目录，开着时转给正在跑的服务器，两遍的要求一样。
//! 开着时数据目录被占着，程序只有转过去才做得成，所以退出码 0 就说明走了转发。

mod common;
#[path = "common/web.rs"]
mod web;

use std::ffi::OsString;
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use account_server::{Clock, CommandError, Encryption, Mail, Permission, Site, command};
use common::*;
use serde_json::{Value, json};
use web::*;

const NEW_PASSWORD: &str = "another good password";
const CONTROL: &str = "control.json";
/// 程序最多跑多久，过了就当卡住。
const PROGRAM: Duration = Duration::from_secs(120);
/// 套接字最多等多久。服务器自己 10 秒断开没发完的，这里要比它长。
const SOCKET: Duration = Duration::from_secs(30);

// ---------------------------------------------------------------- 跑程序

/// 程序跑完的结果。
#[derive(Debug)]
struct Ran {
    code: Option<i32>,
    out: String,
    err: String,
}

impl Ran {
    /// 断言做成了，返回标准输出。
    #[track_caller]
    fn ok(self) -> String {
        assert_eq!(self.code, Some(0), "{self:?}");
        self.out
    }

    /// 断言做不成：退出码 1，原因在标准错误，标准输出是空的。返回原因。
    #[track_caller]
    fn refused(self) -> String {
        assert_eq!(self.code, Some(1), "{self:?}");
        assert_eq!(self.out, "", "做不成时标准输出该是空的：{self:?}");
        assert!(!self.err.trim().is_empty(), "没有说原因");
        self.err
    }

    /// 断言用法错：退出码 2，用法在标准错误里，标准输出是空的。
    #[track_caller]
    fn usage(self) {
        assert_eq!(self.code, Some(2), "{self:?}");
        assert_eq!(self.out, "", "{self:?}");
        for name in ["serve", "install", "register", "option"] {
            assert!(self.err.contains(name), "打印的不是用法，没有 {name}：{self:?}");
        }
    }
}

/// 照给的参数跑程序，等它结束。`input` 写进标准输入，`None` 时标准输入是空的。
#[track_caller]
fn launch(args: Vec<OsString>, input: Option<&str>) -> Ran {
    let mut child = Command::new(env!("CARGO_BIN_EXE_account_server"))
        .args(&args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("程序起不来");
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        // 程序可能没读密码就退出了，写不进去不算错。
        let _ = stdin.write_all(input.as_bytes());
    }
    // 两个线程一直读着，输出多了也不会把程序堵住。
    let out = drain(child.stdout.take().unwrap());
    let err = drain(child.stderr.take().unwrap());
    let deadline = Instant::now() + PROGRAM;
    let status = loop {
        if let Some(status) = child.try_wait().expect("等程序结束") {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("程序 {PROGRAM:?} 还没结束：{args:?}\n标准错误：{}", err.join().unwrap());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    Ran { code: status.code(), out: out.join().unwrap(), err: err.join().unwrap() }
}

fn drain(mut pipe: impl Read + Send + 'static) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut all = Vec::new();
        pipe.read_to_end(&mut all).expect("读程序的输出");
        String::from_utf8(all).expect("程序的输出不是 UTF-8")
    })
}

/// 跑 `account_server <args[0]> <目录> <其余的 args>`，给了密码就从标准输入写一行。
#[track_caller]
fn exe(dir: &Path, args: &[&str], password: Option<&str>) -> Ran {
    let mut all: Vec<OsString> = vec![args[0].into(), dir.into()];
    all.extend(args[1..].iter().map(OsString::from));
    launch(all, password.map(|p| format!("{p}\n")).as_deref())
}

// ---------------------------------------------------------------- 开着、关着各一遍

/// 一个站点。`open` 是假的时候，每条命令前关掉服务器、之后再启动，所以查结果时服务器总是开着的。
struct Place {
    s: TestServer,
    open: bool,
}

impl Place {
    #[track_caller]
    fn run(&mut self, args: &[&str], password: Option<&str>) -> Ran {
        if self.open {
            return exe(self.s.dir.path(), args, password);
        }
        self.s.stop();
        let ran = exe(self.s.dir.path(), args, password);
        self.s.restart();
        ran
    }

    #[track_caller]
    fn permission(&self, uid: u64) -> Permission {
        self.s.site().user(uid).unwrap_or_else(|| panic!("没有用户 {uid}")).permission
    }

    #[track_caller]
    fn verified(&self, uid: u64) -> bool {
        self.s.site().user(uid).unwrap_or_else(|| panic!("没有用户 {uid}")).verified
    }

    /// 登录网页，返回会话号。重启以后端口会变，所以不留浏览器。
    #[track_caller]
    fn web_session(&self, who: &str) -> String {
        self.s.log_in(who).session().expect("登录以后没有会话 cookie")
    }

    /// 这个会话还登录着没有。
    #[track_caller]
    fn session_works(&self, session: &str) -> bool {
        let cookie = format!("{SESSION}={session}");
        let reply = self.s.browser().send("GET", "/user", &[("Accept", "text/html"), ("Cookie", &cookie)], None);
        if reply.status == 200 {
            return true;
        }
        reply.redirects_to("/auth/login");
        false
    }
}

/// 服务器关着、开着各做一遍，每遍一个没装过的新站点。
fn both_empty(check: fn(&mut Place)) {
    for open in [false, true] {
        eprintln!("—— 服务器{}着", if open { "开" } else { "关" });
        check(&mut Place { s: TestServer::new(), open });
    }
}

/// 同 [`both_empty`]，不过站点装好了，超级管理员是 [`SUPER_EMAIL`]。
fn both(check: fn(&mut Place)) {
    for open in [false, true] {
        eprintln!("—— 服务器{}着", if open { "开" } else { "关" });
        check(&mut Place { s: installed(), open });
    }
}

/// 打印的是一个编号，别的什么也没有。
#[track_caller]
fn id_in(out: &str) -> u64 {
    out.trim().parse().unwrap_or_else(|_| panic!("该只打印一个编号：{out:?}"))
}

// ---------------------------------------------------------------- 安装

/// account-admin / 命令行管理 / 命令行安装
#[test]
fn install_then_log_in() {
    let dir = TestDir::with_key();
    let out = exe(dir.path(), &["install", "root@example.com", "Boss", "我的站"], Some(PASSWORD)).ok();
    let uid = id_in(&out);

    let s = TestServer::in_dir(dir);
    assert_eq!(s.server().setup_code(), None, "还没装好");
    assert_eq!(s.site().option("site_name"), "我的站");
    let user = s.site().user(uid).expect("打印的编号没有这个用户");
    assert_eq!((user.email.as_str(), user.nickname.as_str()), ("root@example.com", "Boss"));
    assert_eq!(user.permission, Permission::SuperAdmin);
    s.log_in("root@example.com").page("/admin").expect(200);
    s.browser().page("/setup").expect(403);

    // 再装一次：先开着试，再关掉试。
    let again = ["install", "second@example.com", "Second", "别的站"];
    exe(s.dir.path(), &again, Some(PASSWORD)).refused();
    let dir = s.into_dir();
    exe(dir.path(), &again, Some(PASSWORD)).refused();
    let s = TestServer::in_dir(dir);
    assert_eq!(s.site().option("site_name"), "我的站");
    s.try_login("second@example.com", PASSWORD).expect_forbidden(BAD_CREDENTIALS);
}

/// account-admin / 命令行管理 / 命令行安装
/// 不写站名时站名不变；开着的服务器马上算装过了；做不成时什么都没建。
#[test]
fn install_without_a_site_name() {
    both_empty(|p| {
        let name = p.s.site().option("site_name");
        p.run(&["install", "root@example.com", "Boss", "坏的"], Some("short")).refused();
        p.run(&["install", "not-an-email", "Boss", "坏的"], Some(PASSWORD)).refused();
        assert!(p.s.server().setup_code().is_some(), "做不成却算装过了");
        assert_eq!(p.s.site().option("site_name"), name, "做不成却改了站名");
        p.s.try_login("root@example.com", PASSWORD).expect_forbidden(BAD_CREDENTIALS);

        let uid = id_in(&p.run(&["install", "root@example.com", "Boss"], Some(PASSWORD)).ok());
        assert_eq!(p.permission(uid), Permission::SuperAdmin);
        assert_eq!(p.s.server().setup_code(), None);
        assert_eq!(p.s.site().option("site_name"), name);
        p.s.log_in("root@example.com").page("/admin").expect(200);
    });
}

// ---------------------------------------------------------------- 建账号

/// account-admin / 服务器开着时也能用 / 开着时建账号
/// account-admin / 服务器开着时也能用 / 开着时做不成
#[test]
fn register_new_and_taken() {
    both(|p| {
        let uid = id_in(&p.run(&["register", "a@example.com", "Steve"], Some(PASSWORD)).ok());
        // 开着的那一遍到这里没有重启过。
        assert_eq!(p.s.login("a@example.com").selected.expect("没有绑角色").1, "Steve");
        assert_eq!(p.s.site().user(uid).expect("打印的编号没有这个用户").email, "a@example.com");

        p.run(&["register", "A@example.com", "Alex"], Some(PASSWORD)).refused();
        p.run(&["register", "b@example.com", "steve"], Some(PASSWORD)).refused();
        p.run(&["register", "b@example.com", "Alex"], Some("short")).refused();
        assert_eq!(p.s.find("Alex"), None, "做不成却建了角色");
        p.s.try_login("b@example.com", PASSWORD).expect_forbidden(BAD_CREDENTIALS);
    });
}

// ---------------------------------------------------------------- 改用户

/// account-admin / 命令行管理 / 改密码
#[test]
fn change_password() {
    both(|p| {
        p.s.create("a@example.com", Some("Steve"), Permission::Normal);
        let token = p.s.login("a@example.com").access;
        let session = p.web_session("a@example.com");

        p.run(&["password", "Steve"], Some("short")).refused();
        p.s.assert_valid(&token);
        assert!(p.session_works(&session), "做不成却退出了网页");
        p.s.login("a@example.com");

        let out = p.run(&["password", "Steve"], Some(NEW_PASSWORD)).ok();
        assert!(!out.contains(NEW_PASSWORD), "把密码打出来了：{out}");
        p.s.assert_invalid(&token);
        assert!(!p.session_works(&session), "旧的网页会话还能用");
        p.s.try_login("a@example.com", NEW_PASSWORD).expect(200);
        p.s.try_login("a@example.com", PASSWORD).expect_forbidden(BAD_CREDENTIALS);

        // 标准输入的行尾是 \r\n 时，\r 不算在密码里。
        p.run(&["password", "Steve"], Some("password with crlf\r")).ok();
        p.s.try_login("a@example.com", "password with crlf").expect(200);
    });
}

/// account-admin / 命令行管理 / 封号和解封
#[test]
fn ban_and_unban() {
    both(|p| {
        let uid = p.s.create("a@example.com", Some("Steve"), Permission::Normal);
        let token = p.s.login("a@example.com").access;
        let session = p.web_session("a@example.com");

        p.run(&["ban", "Steve"], None).ok();
        assert_eq!(p.permission(uid), Permission::Banned);
        p.s.try_login("a@example.com", PASSWORD).expect_error(403, FORBIDDEN);
        p.s.assert_invalid(&token);
        assert!(!p.session_works(&session), "封了以后网页会话还能用");

        p.run(&["unban", "Steve"], None).ok();
        assert_eq!(p.permission(uid), Permission::Normal);
        p.s.login("a@example.com");
    });
}

/// account-admin / 命令行管理 / 封号和解封
/// `unban` 只对封着的有用（design D1）：管理员不能被它降成普通用户。
#[test]
fn unban_needs_a_banned_user() {
    both(|p| {
        let admin = p.s.create("admin@example.com", None, Permission::Admin);
        let normal = p.s.create("a@example.com", None, Permission::Normal);
        for who in [SUPER_EMAIL, "admin@example.com", "a@example.com"] {
            p.run(&["unban", who], None).refused();
        }
        assert_eq!(p.permission(admin), Permission::Admin);
        assert_eq!(p.permission(normal), Permission::Normal);
        assert!(p.s.site().is_installed(), "超级管理员被降级了");
    });
}

/// account-admin / 命令行管理 / 最后一个超级管理员
#[test]
fn last_super_admin_stays() {
    both(|p| {
        let first = p.s.site().list_users("", 1)["data"][0]["uid"].as_u64().expect("没有超级管理员");
        let token = p.s.login(SUPER_EMAIL).access;
        let attempts: [&[&str]; 5] = [
            &["delete", SUPER_EMAIL],
            &["ban", SUPER_EMAIL],
            &["permission", SUPER_EMAIL, "normal"],
            &["permission", SUPER_EMAIL, "admin"],
            &["permission", SUPER_EMAIL, "banned"],
        ];
        for args in attempts {
            p.run(args, None).refused();
            assert_eq!(p.permission(first), Permission::SuperAdmin, "{args:?}");
        }
        p.s.assert_valid(&token);

        // 有两个时，前一个就能降了；剩下的那个又成了最后一个。
        let second = p.s.create("b@example.com", None, Permission::Normal);
        p.run(&["permission", "b@example.com", "super-admin"], None).ok();
        assert_eq!(p.permission(second), Permission::SuperAdmin);
        p.run(&["permission", SUPER_EMAIL, "normal"], None).ok();
        assert_eq!(p.permission(first), Permission::Normal);
        p.run(&["delete", "b@example.com"], None).refused();
        assert_eq!(p.permission(second), Permission::SuperAdmin);
    });
}

/// account-admin / 命令行管理（需求正文，没有单独的场景）
/// `permission` 的四个名字都认，别的名字不认。
#[test]
fn set_permission() {
    both(|p| {
        let uid = p.s.create("a@example.com", Some("Steve"), Permission::Normal);
        let token = p.s.login("a@example.com").access;
        for (name, permission) in [
            ("admin", Permission::Admin),
            ("super-admin", Permission::SuperAdmin),
            ("normal", Permission::Normal),
            ("banned", Permission::Banned),
        ] {
            p.run(&["permission", "Steve", name], None).ok();
            assert_eq!(p.permission(uid), permission, "{name}");
        }
        // 用 permission 封的也要退出游戏。
        p.s.assert_invalid(&token);

        p.run(&["permission", "Steve", "king"], None).refused();
        assert_eq!(p.permission(uid), Permission::Banned);
    });
}

/// account-admin / 命令行管理（需求正文，没有单独的场景）
/// 标已验证，重复做也成功，不会变回没验证（design D1）。
#[test]
fn verify_twice() {
    both(|p| {
        let uid = p.s.create("a@example.com", Some("Steve"), Permission::Normal);
        assert!(!p.verified(uid), "一开始就验证过，下面就白测了");
        for _ in 0..2 {
            p.run(&["verify", "Steve"], None).ok();
            assert!(p.verified(uid));
        }
    });
}

/// account-admin / 命令行管理（需求正文，没有单独的场景）
/// 删用户：角色、令牌一起没了，别人不受影响。
#[test]
fn delete_user() {
    both(|p| {
        let uid = p.s.create("a@example.com", Some("Steve"), Permission::Normal);
        let other = p.s.create("b@example.com", Some("Alex"), Permission::Normal);
        let token = p.s.login("a@example.com").access;
        let kept = p.s.login("b@example.com").access;

        p.run(&["delete", "Steve"], None).ok();
        assert!(p.s.site().user(uid).is_none(), "用户还在");
        assert_eq!(p.s.find("Steve"), None, "角色还在");
        p.s.assert_invalid(&token);
        p.s.try_login("a@example.com", PASSWORD).expect_forbidden(BAD_CREDENTIALS);

        assert!(p.s.site().user(other).is_some());
        assert!(p.s.find("Alex").is_some());
        p.s.assert_valid(&kept);

        p.run(&["delete", "Steve"], None).refused();
    });
}

/// account-admin / 命令行管理（需求正文，没有单独的场景）
/// `<用户>` 能写编号、邮箱、角色名；全是数字的先当编号，没有这个编号才当角色名（design D1）。
#[test]
fn ways_to_name_a_user() {
    both(|p| {
        p.s.set_option("player_name_length_min", "1");
        let by_id = p.s.create("id@example.com", None, Permission::Normal);
        let by_email = p.s.create("mail@example.com", None, Permission::Normal);
        let by_player = p.s.create("player@example.com", Some("Steve"), Permission::Normal);
        let digits = p.s.create("digits@example.com", Some("98765"), Permission::Normal);
        // 角色名正好是别人的编号。
        let shadowed = p.s.create("shadowed@example.com", Some(&by_id.to_string()), Permission::Normal);

        let id = by_id.to_string();
        let all = [by_id, by_email, by_player, digits, shadowed];
        for (who, uid) in [(id.as_str(), by_id), ("mail@example.com", by_email), ("Steve", by_player), ("98765", digits)] {
            let before: Vec<bool> = all.iter().map(|u| p.verified(*u)).collect();
            p.run(&["verify", who], None).ok();
            for (user, was) in all.iter().zip(before) {
                assert_eq!(p.verified(*user), was || *user == uid, "verify {who} 以后用户 {user} 不对");
            }
        }
        assert!(!p.verified(shadowed), "编号该排在角色名前面");
    });
}

/// account-admin / 命令行管理（需求正文，没有单独的场景）
/// 没有这个用户时每条命令都是退出码 1。
#[test]
fn no_such_user() {
    let s = installed();
    let commands: [&[&str]; 6] = [
        &["password", "WHO"],
        &["permission", "WHO", "normal"],
        &["ban", "WHO"],
        &["unban", "WHO"],
        &["verify", "WHO"],
        &["delete", "WHO"],
    ];
    for args in commands {
        for who in ["Nobody", "nobody@example.com", "99999"] {
            let args: Vec<&str> = args.iter().map(|a| if *a == "WHO" { who } else { *a }).collect();
            exe(s.dir.path(), &args, Some(PASSWORD)).refused();
        }
    }
    assert_eq!(s.site().list_users("", 1)["total"], 1);
}

// ---------------------------------------------------------------- 列用户

/// `list` 的一行拆成各列，断言至少有编号、邮箱、昵称、权限四列，最多再有一列角色名。
#[track_caller]
fn columns(line: &str) -> Vec<&str> {
    let columns: Vec<&str> = line.split('\t').collect();
    assert!((4..=5).contains(&columns.len()), "列数不对：{line:?}");
    columns
}

/// 邮箱是 `email` 的那一行。
#[track_caller]
fn row_of<'a>(out: &'a str, email: &str) -> Vec<&'a str> {
    let found: Vec<_> = out.lines().filter(|l| l.split('\t').nth(1) == Some(email)).collect();
    assert_eq!(found.len(), 1, "{email} 该正好一行：{out}");
    columns(found[0])
}

/// account-admin / 命令行管理 / 列用户
#[test]
fn list_users() {
    both(|p| {
        let a = p.s.create("a@example.com", Some("Steve"), Permission::Admin);
        p.s.add_player(a, "Alex");
        let b = p.s.create("b@example.com", None, Permission::Banned);
        p.s.site().set_nickname(b, "小明").unwrap();

        let out = p.run(&["list"], None).ok();
        assert_eq!(out.lines().count(), 3, "三个用户该是三行：{out}");
        let row = row_of(&out, "a@example.com");
        assert_eq!(row[..4], [a.to_string().as_str(), "a@example.com", "tester", "admin"]);
        // 几个角色名之间用什么隔开没有写明，只要不连在一起。
        let players = row.get(4).expect("没有角色名");
        let mut names: Vec<_> = players.split(|c: char| !c.is_ascii_alphanumeric()).filter(|n| !n.is_empty()).collect();
        names.sort();
        assert_eq!(names, ["Alex", "Steve"], "{players}");

        let row = row_of(&out, "b@example.com");
        assert_eq!(row[..4], [b.to_string().as_str(), "b@example.com", "小明", "banned"]);
        assert_eq!(row_of(&out, SUPER_EMAIL)[3], "super-admin");
        assert!(!out.contains("$argon2") && !out.contains(PASSWORD), "打出了密码：{out}");
    });
}

/// 放进查询串。
fn encode(text: &str) -> String {
    text.bytes().map(|b| format!("%{b:02X}")).collect()
}

/// account-admin / 命令行管理 / 列用户
/// 搜索语句和网页上的一样（design D1）：同一句话两边搜出来的人和次序都一样。
#[test]
fn list_with_a_search() {
    both(|p| {
        let boss = p.s.site().list_users("", 1)["data"][0]["uid"].as_u64().expect("没有超级管理员");
        for (email, player, permission, score) in [
            ("admin@example.com", None, Permission::Admin, 800),
            ("low@example.com", None, Permission::Normal, 500),
            ("mid@example.com", None, Permission::Normal, 600),
            ("high@example.com", Some("Zombie"), Permission::Normal, 900),
        ] {
            let uid = p.s.create(email, player, permission);
            p.s.site().set_user_score(boss, uid, score).unwrap();
        }
        let expected: [(&str, &[&str]); 3] = [
            ("score>500 and permission:0 sort:-score", &["high@example.com", "mid@example.com"]),
            ("not (permission:0 or permission:2)", &["admin@example.com"]),
            ("Zombie", &["high@example.com"]),
        ];
        for (q, emails) in expected {
            let out = p.run(&["list", q], None).ok();
            let listed: Vec<_> = out.lines().map(|line| columns(line)[1].to_owned()).collect();
            assert_eq!(listed, emails, "{q}");
            let page = p.s.super_admin().get(&format!("/admin/users/list?q={}", encode(q))).expect(200).json();
            let web: Vec<_> = page["data"].as_array().unwrap().iter().map(|row| string(&row["email"])).collect();
            assert_eq!(listed, web, "{q} 和网页搜出来的不一样");
        }
        let out = p.run(&["list", "nobodyhasthis"], None).ok();
        assert!(!out.contains('\t'), "不该有人：{out}");
    });
}

/// account-admin / 命令行管理 / 列用户
/// 昵称里的控制字符换成空格（design D1），一个用户还是一行，列也不会多。
#[test]
fn list_keeps_one_line_per_user() {
    both(|p| {
        let uid = p.s.create("a@example.com", Some("Steve"), Permission::Normal);
        p.s.site().set_nickname(uid, "evil\r\n99\tfake@example.com\u{1b}[31m").unwrap();
        let out = p.run(&["list"], None).ok();
        assert_eq!(out.lines().count(), 2, "{out:?}");
        let row = row_of(&out, "a@example.com");
        assert_eq!(row, [uid.to_string().as_str(), "a@example.com", "evil  99 fake@example.com [31m", "normal", "Steve"]);
        assert!(!out.contains('\u{1b}'), "{out:?}");
    });
}

/// account-admin / 命令行管理 / 列用户
/// 最多列 200 个，多的在最后一行说一声（design D1）。
#[test]
fn list_stops_at_200() {
    let s = installed();
    for i in 1..200 {
        s.user(&format!("u{i}@example.com"), None);
    }
    let out = exe(s.dir.path(), &["list"], None).ok();
    assert_eq!(out.lines().count(), 200, "正好 200 个时不用多说");
    assert!(out.lines().all(|l| l.contains('\t')), "{out}");

    s.user("one-more@example.com", None);
    let out = exe(s.dir.path(), &["list"], None).ok();
    let lines: Vec<_> = out.lines().collect();
    assert_eq!(lines.len(), 201);
    assert!(lines[..200].iter().all(|l| l.contains('\t')), "{out}");
    assert!(!lines[200].contains('\t') && !lines[200].trim().is_empty(), "最后一行没说还有：{:?}", lines[200]);
}

// ---------------------------------------------------------------- 站点设置

/// 去掉打印时加的换行。
fn line(out: &str) -> &str {
    out.trim_end_matches(['\r', '\n'])
}

/// account-admin / 命令行管理 / 改站点设置
#[test]
fn change_options() {
    both(|p| {
        p.run(&["option", "site_name", "新名字"], None).ok();
        assert_eq!(p.s.site().option("site_name"), "新名字");
        assert_eq!(line(&p.run(&["option", "site_name"], None).ok()), "新名字");

        // 名字不认识，读和改都不行；值不合要求时不变。
        p.run(&["option", "nosuch"], None).refused();
        p.run(&["option", "nosuch", "1"], None).refused();
        for (name, value) in [("ygg_tokens_limit", "0"), ("ygg_tokens_limit", "abc"), ("allow_registration", "maybe")] {
            let before = p.s.site().option(name);
            p.run(&["option", name, value], None).refused();
            assert_eq!(p.s.site().option(name), before, "{name}={value}");
        }

        // 空的也是值，能把设置清掉。
        p.run(&["option", "site_description", "一句话"], None).ok();
        p.run(&["option", "site_description", ""], None).ok();
        assert_eq!(p.s.site().option("site_description"), "");
    });
}

/// account-admin / 命令行管理 / 改站点设置
/// 都不写时列全部；`recaptcha_secretkey` 只有点名要才打印（design D1）。
#[test]
fn list_options() {
    const SECRET: &str = "rmc-test-fake-secret";
    both(|p| {
        p.s.set_option("site_name", "新名字");
        let out = p.run(&["option"], None).ok();
        let has = |out: &str, wanted: &str| out.lines().filter(|l| *l == wanted).count() == 1;
        for wanted in ["site_name=新名字", "regs_per_ip=3", "ygg_uuid_algorithm=v3", "recaptcha_secretkey="] {
            assert!(has(&out, wanted), "没有 {wanted:?} 这一行：{out}");
        }

        p.s.set_option("recaptcha_secretkey", SECRET);
        let out = p.run(&["option"], None).ok();
        assert!(!out.contains(SECRET), "列全部时露出了密钥：{out}");
        assert!(has(&out, "recaptcha_secretkey=……"), "{out}");
        assert_eq!(line(&p.run(&["option", "recaptcha_secretkey"], None).ok()), SECRET);
    });
}

// ---------------------------------------------------------------- 用法

/// account-admin / 命令行管理（需求正文，没有单独的场景）
/// 命令不认识、参数个数不对：打印用法，退出码 2。
#[test]
fn wrong_usage() {
    launch(vec![], None).usage();
    for name in ["serve", "list", "install", "nosuch"] {
        launch(vec![name.into()], None).usage();
    }
    let wrong: [&[&str]; 23] = [
        &["nosuch"],
        &["nosuch", "a@example.com"],
        &["serve", "more"],
        &["install"],
        &["install", "x@example.com"],
        &["install", "x@example.com", "X", "站", "more"],
        &["register"],
        &["register", "x@example.com"],
        &["register", "x@example.com", "Xavier", "more"],
        &["password"],
        &["password", "Steve", "password-in-args"],
        &["permission"],
        &["permission", "Steve"],
        &["permission", "Steve", "admin", "more"],
        &["ban"],
        &["ban", "Steve", "more"],
        &["unban", "Steve", "more"],
        &["verify", "Steve", "more"],
        &["delete"],
        &["delete", "Steve", "more"],
        &["list", "score>1", "more"],
        &["option", "site_name", "改了", "more"],
        &["test-mail"],
    ];
    let s = installed();
    let uid = s.create("a@example.com", Some("Steve"), Permission::Normal);
    let name = s.site().option("site_name");
    for args in wrong {
        exe(s.dir.path(), args, Some(PASSWORD)).usage();
    }
    let dir = s.into_dir();
    for args in wrong {
        exe(dir.path(), args, Some(PASSWORD)).usage();
    }

    let s = TestServer::in_dir(dir);
    assert_eq!(s.site().list_users("", 1)["total"], 2, "用户多了或者少了");
    let user = s.site().user(uid).unwrap();
    assert_eq!((user.permission, user.verified), (Permission::Normal, false));
    assert_eq!(s.site().option("site_name"), name);
    s.login("a@example.com");
}

// ---------------------------------------------------------------- 测试信

/// 只收一个连接的假 SMTP 服务器，返回端口和线程，线程结束时交出收到的每一行。
/// `refuse` 是对 RCPT TO 回 550 时说的话，`None` 就收下。
fn fake_smtp(refuse: Option<&'static str>) -> (u16, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("假 SMTP 监听");
    let port = listener.local_addr().unwrap().port();
    // 不阻塞地等，一直没人来也会结束。
    listener.set_nonblocking(true).unwrap();
    let thread = std::thread::spawn(move || {
        let deadline = Instant::now() + PROGRAM;
        let mut stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    assert!(Instant::now() < deadline, "没有人来发信");
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(e) => panic!("假 SMTP 收不了连接：{e}"),
            }
        };
        stream.set_nonblocking(false).unwrap();
        stream.set_read_timeout(Some(SOCKET)).unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut lines = Vec::new();
        let mut in_letter = false;
        let mut answer = "220 rmc-test.example ready".to_owned();
        loop {
            if !answer.is_empty() && stream.write_all(format!("{answer}\r\n").as_bytes()).is_err() {
                return lines;
            }
            let mut text = String::new();
            // 对方断开就算完了。
            if reader.read_line(&mut text).unwrap_or(0) == 0 {
                return lines;
            }
            let text = text.trim_end().to_owned();
            answer = if in_letter {
                in_letter = text != ".";
                String::from(if in_letter { "" } else { "250 accepted" })
            } else if text.starts_with("DATA") {
                in_letter = true;
                "354 go ahead".to_owned()
            } else if let (true, Some(why)) = (text.starts_with("RCPT TO"), refuse) {
                format!("550 {why}")
            } else if text.starts_with("QUIT") {
                "221 bye".to_owned()
            } else {
                "250 ok".to_owned()
            };
            lines.push(text);
        }
    });
    (port, thread)
}

/// 跑 `test-mail someone@example.com`，发信用 `port` 上的服务器。
#[track_caller]
fn test_mail(port: u16, open: bool) -> Ran {
    let from = "noreply@rmc-test.example";
    let args = ["test-mail", "someone@example.com"];
    if open {
        let s = WebServer::start(|config| {
            config.mail = Some(Mail {
                host: "127.0.0.1".into(),
                port: Some(port),
                encryption: Encryption::None,
                username: None,
                password: None,
                from_address: from.into(),
                from_name: None,
            });
        });
        s.set_option("site_url", "https://skin.example.com");
        return exe(s.dir.path(), &args, None);
    }
    let dir = TestDir::with_key();
    let mail = json!({"host": "127.0.0.1", "port": port, "encryption": "none", "from_address": from});
    std::fs::write(dir.path().join("config.json"), json!({"mail": mail}).to_string()).unwrap();
    exe(dir.path(), &["option", "site_url", "https://skin.example.com"], None).ok();
    exe(dir.path(), &args, None)
}

/// account-admin / 命令行管理（design D1 的 `test-mail`，没有单独的场景）
/// 没配发信时退出码 1。
#[test]
fn test_mail_without_a_mail_server() {
    both(|p| {
        p.run(&["test-mail", "someone@example.com"], None).refused();
    });
}

/// account-admin / 命令行管理（design D1 的 `test-mail`，没有单独的场景）
/// 配好了真的发一封；对方不收时打出对方说的原因。
#[test]
fn test_mail_is_sent_or_explained() {
    const DETAIL: &str = "rmc-test-no-such-mailbox";
    for open in [false, true] {
        eprintln!("—— 服务器{}着", if open { "开" } else { "关" });
        let (port, smtp) = fake_smtp(None);
        test_mail(port, open).ok();
        let lines = smtp.join().expect("假 SMTP 出错");
        assert!(lines.iter().any(|l| l.starts_with("RCPT TO:<someone@example.com>")), "{lines:?}");
        assert!(lines.iter().any(|l| l == "."), "信没发完：{lines:?}");

        let (port, smtp) = fake_smtp(Some(DETAIL));
        let why = test_mail(port, open).refused();
        assert!(why.contains(DETAIL), "没有打出发不出去的原因：{why}");
        smtp.join().expect("假 SMTP 出错");
    }
}

// ---------------------------------------------------------------- 转给开着的服务器

/// `control.json` 里的端口和口令。
#[track_caller]
fn control(dir: &Path) -> (u16, String) {
    let text = std::fs::read_to_string(dir.join(CONTROL)).expect("读 control.json");
    let value: Value = serde_json::from_str(&text).expect("control.json 不是 JSON");
    let port = value["port"].as_u64().and_then(|p| p.try_into().ok()).unwrap_or_else(|| panic!("端口不对：{value}"));
    (port, string(&value["token"]))
}

fn write_control(dir: &Path, port: u16, token: &str) {
    std::fs::write(dir.join(CONTROL), json!({"port": port, "token": token}).to_string()).unwrap();
}

/// 现在没有人听的端口。
fn dead_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0)).expect("找一个空端口").local_addr().unwrap().port()
}

fn connect(port: u16) -> TcpStream {
    let stream = TcpStream::connect(("127.0.0.1", port)).expect("连不上 control.json 里的端口");
    stream.set_read_timeout(Some(SOCKET)).unwrap();
    stream.set_write_timeout(Some(SOCKET)).unwrap();
    stream
}

/// 读到对方断开为止。
#[track_caller]
fn read_to_close(stream: &mut TcpStream) -> Vec<u8> {
    let mut got = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => return got,
            Ok(n) => got.extend(&buffer[..n]),
            // 对方没读完就关，这边看到的是重置。
            Err(e) if matches!(e.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted) => return got,
            Err(e) => panic!("对方没有断开：{e}"),
        }
    }
}

/// 发一段，返回断开前收到的全部。
#[track_caller]
fn talk(port: u16, message: &str) -> Vec<u8> {
    let mut stream = connect(port);
    // 太长的那条，对方可能没收完就断了。
    let _ = stream.write_all(message.as_bytes());
    read_to_close(&mut stream)
}

/// 发一条命令，返回回的那行 JSON。
#[track_caller]
fn ask(port: u16, token: &str, args: &[&str]) -> Value {
    let message = json!({"token": token, "args": args, "password": null});
    let got = String::from_utf8(talk(port, &format!("{message}\n"))).expect("回话不是 UTF-8");
    assert_eq!(got.trim_end().lines().count(), 1, "该正好回一行：{got:?}");
    serde_json::from_str(&got).unwrap_or_else(|e| panic!("回话不是 JSON（{e}）：{got:?}"))
}

/// account-admin / 服务器开着时也能用（design D4 的协议，没有单独的场景）
/// 口令对时照做并回一行；这也说明下面"口令不对"的测试发的格式没错。
#[test]
fn control_protocol() {
    let s = installed();
    let (port, token) = control(s.dir.path());
    assert!(token.len() == 64 && token.bytes().all(|b| b.is_ascii_hexdigit()), "口令不是 32 字节的十六进制");
    assert_ne!(port, s.server().local_addr().port(), "不该接在网页的端口上");

    let reply = ask(port, &token, &["option", "site_name", "新名字"]);
    assert_eq!((&reply["ok"], &reply["usage"]), (&json!(true), &json!(false)), "{reply}");
    assert_eq!(s.site().option("site_name"), "新名字");
    let reply = ask(port, &token, &["option", "site_name"]);
    assert_eq!(reply["ok"], true, "{reply}");
    assert_eq!(line(&string(&reply["text"])), "新名字");

    let reply = ask(port, &token, &["option", "nosuch"]);
    assert_eq!((&reply["ok"], &reply["usage"]), (&json!(false), &json!(false)), "{reply}");
    assert!(!string(&reply["text"]).trim().is_empty(), "没有原因");
    let reply = ask(port, &token, &["nosuch"]);
    assert_eq!((&reply["ok"], &reply["usage"]), (&json!(false), &json!(true)), "{reply}");
}

/// account-admin / 服务器开着时也能用 / 口令不对
/// 发来的不是 JSON、一行超过 64 KB 也一样：断开，不回话，什么都不做（design D4）。
#[test]
fn wrong_token_is_cut_off() {
    let s = installed();
    let name = s.site().option("site_name");
    let (port, token) = control(s.dir.path());
    let args = json!(["option", "site_name", "黑掉了"]);
    let other = if token.starts_with('0') { "1" } else { "0" }.to_owned() + &token[1..];
    let messages = [
        json!({"token": other, "args": args, "password": null}).to_string(),
        json!({"token": "", "args": args, "password": null}).to_string(),
        json!({"token": token[..32], "args": args, "password": null}).to_string(),
        json!({"token": null, "args": args, "password": null}).to_string(),
        json!({"args": args, "password": null}).to_string(),
        "option site_name 黑掉了".to_owned(),
        format!("{token} option site_name 黑掉了"),
        String::new(),
        json!({"token": token, "args": ["option", "site_name", "x".repeat(70_000)], "password": null}).to_string(),
    ];
    for message in messages {
        let shown: String = message.chars().take(60).collect();
        let got = talk(port, &format!("{message}\n"));
        assert!(got.is_empty(), "不该回话，发的是 {shown:?}：{:?}", String::from_utf8_lossy(&got));
        assert_eq!(s.site().option("site_name"), name, "发的是 {shown:?}");
    }
    // 端口还好好的。
    assert_eq!(ask(port, &token, &["option", "site_name"])["ok"], true);
}

/// account-admin / 服务器开着时也能用（design D4，没有单独的场景）
/// 同时最多 8 个连接；10 秒发不完的断开，位子让出来，之后的命令照样做。
#[test]
fn slow_connections_are_cut_off() {
    let s = installed();
    let (port, token) = control(s.dir.path());
    let half = json!({"token": token, "args": ["option", "site_name", "黑掉了"], "password": null}).to_string();
    let mut streams: Vec<TcpStream> = (0..8).map(|_| connect(port)).collect();
    for stream in &mut streams {
        // 整条都发了，只差换行。
        stream.write_all(half.as_bytes()).expect("发半条");
    }
    for stream in &mut streams {
        assert!(read_to_close(stream).is_empty(), "没发完的不该回话");
    }
    assert_ne!(s.site().option("site_name"), "黑掉了");
    exe(s.dir.path(), &["option", "site_name", "新名字"], None).ok();
    assert_eq!(s.site().option("site_name"), "新名字");
}

/// account-admin / 服务器开着时也能用（需求正文，没有单独的场景）
/// 关掉以后 `control.json` 不在了，再启动换新的口令；上次断电留下的不碍事（design 的 Risks）。
#[test]
fn control_file_goes_away() {
    let mut s = installed();
    let path = s.dir.path().join(CONTROL);
    let (_, first) = control(s.dir.path());
    s.stop();
    assert!(!path.exists(), "关掉以后 control.json 还在");

    // 留下的文件：没启动时命令行不看它，启动时覆盖它。
    write_control(s.dir.path(), dead_port(), &first);
    exe(s.dir.path(), &["option", "site_name", "关着改的"], None).ok();
    s.restart();
    assert_eq!(s.site().option("site_name"), "关着改的");
    let (_, second) = control(s.dir.path());
    assert_ne!(first, second, "每次启动该换一个口令");
    exe(s.dir.path(), &["option", "site_name", "开着改的"], None).ok();
    assert_eq!(s.site().option("site_name"), "开着改的");
    s.stop();
    assert!(!path.exists(), "关掉以后 control.json 还在");
}

/// 断言原因里说了目录正被用着。
#[track_caller]
fn assert_says_in_use(why: &str) {
    assert!(["正被", "占着", "用着"].iter().any(|w| why.contains(w)), "没说目录正被用着：{why}");
}

/// account-admin / 服务器开着时也能用 / 联系不上
/// 还没有 `control.json`（正在启动）时也一样。
#[test]
fn server_cannot_be_reached() {
    let dir = TestDir::with_key();
    // 只占着数据目录，不听端口。
    let site = Site::open(&config(dir.path(), &Clock::manual(START))).expect("打开数据目录");
    let name = site.option("site_name");
    let args = ["option", "site_name", "新名字"];
    assert_says_in_use(&exe(dir.path(), &args, None).refused());
    write_control(dir.path(), dead_port(), &"0".repeat(64));
    assert_says_in_use(&exe(dir.path(), &args, None).refused());
    assert_eq!(site.option("site_name"), name);
}

/// account-admin / 服务器开着时也能用 / 口令不对
/// `control.json` 里的口令不对时，程序得不到回话，不能当成做成了。
#[test]
fn program_with_wrong_token_fails() {
    let s = installed();
    let name = s.site().option("site_name");
    let (port, _) = control(s.dir.path());
    write_control(s.dir.path(), port, &"0".repeat(64));
    exe(s.dir.path(), &["option", "site_name", "新名字"], None).refused();
    assert_eq!(s.site().option("site_name"), name);
}

// ---------------------------------------------------------------- 库

/// 返回的文字里那个 16 个字符的密码：按空白、中文和常见的标点拆开，正好 16 个字符的那段。
#[track_caller]
fn password_in(text: &str) -> String {
    let parts = text.split(|c: char| !c.is_ascii_graphic() || ":=,;@\"'()".contains(c));
    let found: Vec<_> = parts.filter(|p| p.len() == 16).collect();
    assert_eq!(found.len(), 1, "该正好有一个 16 个字符的密码：{text:?}");
    found[0].to_owned()
}

/// account-admin / 库里的管理命令 / 没给密码
#[test]
fn command_makes_up_a_password() {
    let s = TestServer::new();
    let done = |args: &[&str]| command(s.site(), args, None).unwrap_or_else(|e| panic!("{args:?}：{e:?}"));

    let root = password_in(&done(&["install", "root@example.com", "Boss"]));
    s.browser().try_log_in("root@example.com", &root).ok();
    let first = password_in(&done(&["register", "a@example.com", "Steve"]));
    let second = password_in(&done(&["register", "b@example.com", "Alex"]));
    s.try_login("a@example.com", &first).expect(200);
    s.try_login("b@example.com", &second).expect(200);

    let changed = password_in(&done(&["password", "Steve"]));
    s.try_login("a@example.com", &changed).expect(200);
    s.try_login("a@example.com", &first).expect_forbidden(BAD_CREDENTIALS);

    let mut all = vec![root, first, second, changed];
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 4, "生成的密码有一样的");
}

/// account-admin / 库里的管理命令（需求正文，没有单独的场景）
/// 做的事和命令行一样；用法错和做不成分得开。
#[test]
fn command_does_the_same() {
    let s = installed();
    let site = s.site();
    let text = command(site, &["register", "a@example.com", "Steve"], Some(PASSWORD)).expect("建账号");
    let uid = id_in(&text);
    s.login("a@example.com");
    command(site, &["ban", "Steve"], None).expect("封号");
    assert_eq!(site.user(uid).unwrap().permission, Permission::Banned);
    assert_eq!(row_of(&command(site, &["list"], None).expect("列用户"), "a@example.com")[3], "banned");

    for args in [&[] as &[&str], &["nosuch"], &["ban"], &["ban", "Steve", "more"], &["register", "b@example.com"]] {
        match command(site, args, None) {
            Err(CommandError::Usage(text)) => assert!(!text.trim().is_empty(), "{args:?} 没有打印用法"),
            other => panic!("{args:?} 该是用法错：{other:?}"),
        }
    }
    for args in [&["ban", "Nobody"][..], &["ban", SUPER_EMAIL], &["option", "nosuch"], &["register", "A@example.com", "Alex"]] {
        match command(site, args, None) {
            Err(CommandError::Refused(why)) => assert!(!why.trim().is_empty(), "{args:?} 没有说原因"),
            other => panic!("{args:?} 该做不成：{other:?}"),
        }
    }
    assert_eq!(site.list_users("", 1)["total"], 2);
}
