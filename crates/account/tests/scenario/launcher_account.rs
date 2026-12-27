//! 能力 game-directory「启动器交账号」的场景测试（openspec 变更 launcher-support）：`account.json` 照规格手写，
//! 不用 `Login::save` 生成，这样客户端改了字段名会失败。对着进程里的假账号服务器走真的 HTTP。
//! 只用回环地址，端口由系统分配；邮箱、密码、令牌都是现编的。

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use account::fake::{FakeProfile, FakeServer};
use account::{Api, Login, Secret, Status};
use protocol::Uuid;
use serde_json::{Value, json};

const ALEX: Uuid = Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);
const DASHED: &str = "11112222-3333-4444-8555-666677778888";
const UNDASHED: &str = "11112222333344448555666677778888";

const EMAIL: &str = "alex@example.test";
const PASSWORD: &str = "right-password";
/// 启动器自己定的客户端令牌。
const CLIENT: &str = "launcher-client-token";

// ---------------------------------------------------------------- 辅助

/// 当游戏目录用的临时目录，丢掉就删。
struct GameDir(PathBuf);

impl GameDir {
    fn new() -> GameDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-launcher-account-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        GameDir(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("account.json")
    }

    fn write(&self, v: &Value) {
        std::fs::write(self.file(), v.to_string()).unwrap();
    }

    /// 启动器下次启动前读回来的。
    fn read(&self) -> Value {
        serde_json::from_slice(&std::fs::read(self.file()).expect("账号文件在")).expect("账号文件是 JSON")
    }
}

impl Drop for GameDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 一个账号、一个角色 `Alex` 的服务器。
fn one_role() -> FakeServer {
    let server = FakeServer::start();
    server.add_user(EMAIL, PASSWORD, vec![FakeProfile::new(ALEX, "Alex")]);
    server
}

/// 启动器那边登录，得到访问令牌。
fn launcher_token(server: &FakeServer) -> String {
    let api = Api::at_root(&server.root()).unwrap();
    let s = api.authenticate(EMAIL, &Secret::new(PASSWORD), Some(&Secret::new(CLIENT))).expect("启动器登录");
    assert_eq!(s.client_token.expose(), CLIENT, "对照：客户端令牌是启动器给的那个");
    s.access_token.expose().to_owned()
}

/// 只有规格里必须的字段，`skinDomains` 是空数组。
fn required_only(server: &FakeServer, token: &str, id: &str) -> Value {
    json!({
        "server": server.root(),
        "serverName": "测试账号服务器",
        "username": EMAIL,
        "accessToken": token,
        "clientToken": CLIENT,
        "skinDomains": [],
        "profile": { "id": id, "name": "Alex" },
    })
}

fn is_valid(server: &FakeServer, access: &str) -> bool {
    Api::at_root(&server.root()).unwrap().validate(&Secret::new(access), &Secret::new(CLIENT)).expect("验证令牌")
}

fn assert_alex(login: &Login) {
    assert_eq!(login.status(), Status::SignedIn, "应该已登录，出错原因：{:?}", login.problem);
    let p = &login.account().expect("已登录就有账号").profile;
    assert_eq!((p.id, p.name.as_str()), (ALEX, "Alex"));
}

/// 等启动时在后台做的检查做完：文件里没有主页，连上过账号服务器才有。10 秒还没有就失败。
fn finish_check(login: &mut Login) {
    let start = Instant::now();
    loop {
        login.poll();
        assert_alex(login);
        if login.server().is_some_and(|s| s.1.homepage.is_some()) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "等了 10 秒，启动时的检查还没做完");
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// 照进服务器时那样登记，服务器那边查得到是 Alex。
fn assert_joins_with(login: &Login, server: &FakeServer, token: &str, hash: &str) {
    let joiner = login.joiner().expect("已登录就能登记");
    assert_eq!(joiner.access_token.expose(), token, "登记用的不是文件里的令牌");
    assert_eq!(joiner.profile, ALEX);
    joiner.api.join(&joiner.access_token, joiner.profile, hash).expect("登记应成功");
    let found = Api::at_root(&server.root()).unwrap().has_joined("Alex", hash, None).expect("查登记");
    assert_eq!(found.map(|p| p.id), Some(ALEX), "登记以后服务器应查得到");
}

// ---------------------------------------------------------------- 启动器交账号

/// game-directory / 启动器交账号 / 只有必须的字段
#[test]
fn required_fields_are_enough() {
    let (dir, server) = (GameDir::new(), one_role());
    let token = launcher_token(&server);
    dir.write(&required_only(&server, &token, DASHED));

    let mut login = Login::load(dir.file());
    // 一启动就是，不等账号服务器
    assert_alex(&login);
    assert_joins_with(&login, &server, &token, "before-check");
    // 账号服务器认这个令牌，检查完也不变
    finish_check(&mut login);
    assert_eq!(login.problem, None);
    assert_joins_with(&login, &server, &token, "after-check");
    assert_eq!(dir.read()["accessToken"], json!(token), "没过期的令牌不该换");
}

/// game-directory / 启动器交账号（需求正文：`profile.id` 带不带连字符都认）
#[test]
fn undashed_profile_id_is_accepted() {
    let (dir, server) = (GameDir::new(), one_role());
    let token = launcher_token(&server);
    dir.write(&required_only(&server, &token, UNDASHED));

    let mut login = Login::load(dir.file());
    assert_alex(&login);
    finish_check(&mut login);
    assert_joins_with(&login, &server, &token, "undashed");
}

/// game-directory / 启动器交账号 / 令牌换过
#[test]
fn refreshed_token_is_written_back() {
    let (dir, server) = (GameDir::new(), one_role());
    let old = launcher_token(&server);
    let given = required_only(&server, &old, DASHED);
    dir.write(&given);
    server.expire_tokens();
    assert!(!is_valid(&server, &old), "对照：文件里的令牌已经过期");

    let mut login = Login::load(dir.file());
    finish_check(&mut login);
    assert_eq!(login.problem, None);

    // 启动器只看文件
    let back = dir.read();
    let new = back["accessToken"].as_str().expect("accessToken 是字符串").to_owned();
    assert_ne!(new, old, "文件里还是旧令牌");
    assert!(is_valid(&server, &new), "写回的新令牌应能用");
    for key in ["clientToken", "server", "username"] {
        assert_eq!(back[key], given[key], "{key} 不该变");
    }
    assert_eq!(back["profile"]["name"], "Alex");
    assert_joins_with(&login, &server, &new, "after-refresh");
    drop(login);

    // 启动器拿读到的令牌再写一次、再启动，还是已登录，不用再刷新
    dir.write(&required_only(&server, &new, DASHED));
    let mut again = Login::load(dir.file());
    finish_check(&mut again);
    assert_eq!(dir.read()["accessToken"], json!(new));
}

/// game-directory / 启动器交账号 / 没有账号
///
/// 单人游戏能进：没登录时用离线身份，在 client 的 `scenario_account_screen.rs`「单人游戏的身份」里测。
#[test]
fn no_file_means_signed_out_without_error() {
    let dir = GameDir::new();
    let mut login = Login::load(dir.file());
    for when in ["刚启动", "收过一次后台结果"] {
        assert_eq!(login.status(), Status::SignedOut, "{when}");
        assert!(login.account().is_none() && login.joiner().is_none(), "{when}：没登录不该有账号");
        assert_eq!(login.problem, None, "{when}：不该报错");
        login.poll();
    }
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0, "没登录不该写文件");
}
