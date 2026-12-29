//! 能力 account-auth「启动器传来的账号」「用传来的账号联机」的场景测试（openspec 变更 launcher-account）：
//! `User` 对着进程里的假账号服务器走真的 HTTP。命令行怎么变成 `User`、进真的服务器在 client 的 `scenario_launch_account.rs`。
//! 只用回环地址，端口由系统分配；邮箱、密码、令牌都是现编的。

use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use account::fake::{FakeProfile, FakeServer};
use account::{Api, Image, Secret, Skins, User};
use protocol::{Component, Uuid};

const ALEX: Uuid = Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);
const EMAIL: &str = "alex@example.test";
const PASSWORD: &str = "right-password";

/// 皮肤缓存用的临时目录，丢掉就删。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-launcher-account-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[track_caller]
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "等了 10 秒：{what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// 一张 64×64、每个像素颜色不同、都不透明的皮肤（这样的不会被处理改动），和它的 PNG。
fn skin() -> (Image, Vec<u8>) {
    let pixels = (0..64u8).flat_map(|y| (0..64u8).flat_map(move |x| [x, y, 7, 255])).collect();
    let image = Image { width: 64, height: 64, pixels };
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 64, 64);
    e.set_color(png::ColorType::Rgba);
    let mut w = e.write_header().unwrap();
    w.write_image_data(&image.pixels).unwrap();
    w.finish().unwrap();
    (image, out)
}

/// 账号服务器上有角色 `Alex`，带皮肤。
fn one_role() -> (FakeServer, Image) {
    let (image, png) = skin();
    let server = FakeServer::start();
    server.add_user(EMAIL, PASSWORD, vec![FakeProfile { skin: Some(png), ..FakeProfile::new(ALEX, "Alex") }]);
    (server, image)
}

/// 启动器那边登录，得到访问令牌。
fn token(server: &FakeServer) -> Secret {
    let api = Api::at_root(&server.root()).unwrap();
    api.authenticate(EMAIL, &Secret::new(PASSWORD), None).expect("启动器登录").access_token
}

/// 客户端对账号服务器说过的话里，和令牌有关的；启动器自己登录的那次不算。
fn token_requests(server: &FakeServer) -> Vec<String> {
    server.requests().into_iter().filter(|r| r.contains("/authserver/") && !r.ends_with("/authenticate")).collect()
}

fn own_skin(user: &User, cache: &TempDir) -> Option<Image> {
    let mut skins = Skins::new(cache.0.clone());
    skins.get(user.profile(), user.server(), false);
    wait("皮肤做完", || {
        skins.poll();
        !skins.busy()
    });
    skins.get(user.profile(), user.server(), false).body.map(|b| (*b).clone())
}

fn refused(why: &'static str) -> Component {
    Component::translatable_with("disconnect.loginFailedInfo", [Component::translatable(why)])
}

/// account-auth / 启动器传来的账号 / 四个都给
#[test]
fn profile_at_once_and_skin_later() {
    let ((server, image), cache) = (one_role(), TempDir::new());
    // 名字以传来的为准，和账号服务器上的不一样才看得出
    let mut user = User::online(ALEX, "Launcher", &server.root(), token(&server));
    assert!(user.is_online());
    assert_eq!((user.profile().id, user.profile().name.as_str()), (ALEX, "Launcher"), "不等账号服务器");

    wait("查到自己的档案", || {
        user.poll();
        user.server().is_some()
    });
    assert_eq!((user.profile().id, user.profile().name.as_str()), (ALEX, "Launcher"));
    assert!(own_skin(&user, &cache).as_ref() == Some(&image), "画的应是账号服务器上的皮肤");
}

/// account-auth / 启动器传来的账号 / 四个都给（开世界时要的档案：等皮肤查完再给）
#[test]
fn game_profile_waits_for_the_skin() {
    let (server, _) = one_role();
    let mut user = User::online(ALEX, "Alex", &server.root(), token(&server));
    let me = user.game_profile();
    assert_eq!(me.id, ALEX);
    assert_eq!(me.properties.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["textures"]);
    assert_eq!(user.game_profile(), me, "再要一次也一样");
}

/// account-auth / 启动器传来的账号 / 离线账号
#[test]
fn offline_user_has_no_account() {
    let mut user = User::offline(ALEX, "Bob");
    user.poll();
    assert_eq!((user.game_profile().id, user.game_profile().name.as_str()), (ALEX, "Bob"));
    assert!(!user.is_online() && user.server().is_none() && user.account_server().is_none() && user.joiner().is_none());
}

/// account-auth / 启动器传来的账号 / 账号服务器连不上
#[test]
fn unreachable_server_keeps_the_identity() {
    // 端口被一条连接的本地端占着，并行的测试不会分到它，也没有人在听
    let peer = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let held = TcpStream::connect(peer.local_addr().unwrap()).unwrap();
    let cache = TempDir::new();
    let mut user = User::online(ALEX, "Alex", &format!("http://{}/", held.local_addr().unwrap()), Secret::new("t"));
    let me = user.game_profile();
    assert_eq!((me.id, me.name.as_str(), me.properties.len()), (ALEX, "Alex", 0));
    assert!(user.server().is_none(), "对照：真的没连上");
    assert!(own_skin(&user, &cache).is_none(), "画默认皮肤");
    let e = user.joiner().expect("还是有账号的").join("hash").expect_err("登记不了");
    assert_eq!(e, refused("disconnect.loginFailedInfo.serversUnavailable"));
}

/// account-auth / 用传来的账号联机 / 进服务器（登记这一半）
#[test]
fn joins_with_the_given_token() {
    let (server, _) = one_role();
    let user = User::online(ALEX, "Alex", &server.root(), token(&server));
    user.joiner().expect("有账号").join("some-hash").expect("登记应成功");
    let found = Api::at_root(&server.root()).unwrap().has_joined("Alex", "some-hash", None).expect("查登记");
    assert_eq!(found.map(|p| p.id), Some(ALEX));
    assert_eq!(token_requests(&server), Vec::<String>::new());
}

/// account-auth / 用传来的账号联机 / 令牌失效（登记这一半）：不刷新、不吊销，原因是无效会话
#[test]
fn dead_token_is_refused_and_not_refreshed() {
    let (server, _) = one_role();
    let mut user = User::online(ALEX, "Alex", &server.root(), token(&server));
    server.expire_tokens();
    assert!(!user.game_profile().properties.is_empty(), "看皮肤不要令牌");
    let e = user.joiner().expect("有账号").join("some-hash").expect_err("失效的令牌登记不了");
    assert_eq!(e, refused("disconnect.loginFailedInfo.invalidSession"));
    drop(user);
    assert_eq!(token_requests(&server), Vec::<String>::new());
    assert_eq!(server.token_count(), 1, "令牌还在，由启动器去刷新");
}

/// account-auth / 启动器传来的账号（需求正文：令牌不写进日志和错误）
#[test]
fn token_is_never_printed() {
    let (server, _) = one_role();
    let token = token(&server);
    let mut user = User::online(ALEX, "Alex", &server.root(), token.clone());
    user.game_profile();
    let shown = format!("{user:?}");
    assert!(shown.contains("Alex"), "对照：打印出来的是这个人：{shown}");
    assert!(!shown.contains(token.expose()), "{shown}");
}
