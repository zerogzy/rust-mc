//! 能力 account-auth「客户端登录」的场景测试（openspec 变更 account-client）：对着进程里的假账号服务器走真的 HTTP。
//! 只用回环地址，端口由系统分配；邮箱、密码、令牌都是现编的。

use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use account::fake::{Answer, FakeProfile, FakeServer};
use account::{Api, Error, Image, Login, Problem, ProfileName, Secret, Skins, Status};
use protocol::Uuid;
use serde_json::Value;

const ALEX: Uuid = Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);
const BLAKE: Uuid = Uuid(0x9999_aaaa_bbbb_4ccc_8ddd_eeee_ffff_0001);

const EMAIL: &str = "alex@example.test";
/// 只用字母数字和连字符，转义以后也还是原样，漏了一定找得到。
const PASSWORD: &str = "SENTINEL-password-7f3a";

// ---------------------------------------------------------------- 辅助

/// 测试自己的临时目录，丢掉就删。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-account-login-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("account.json")
    }

    /// 目录里全部文件的内容，临时文件也算。
    fn contents(&self) -> Vec<(PathBuf, String)> {
        let files = std::fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().path());
        files.map(|p| (p.clone(), String::from_utf8_lossy(&std::fs::read(&p).unwrap()).into_owned())).collect()
    }

    fn assert_nowhere(&self, secret: &str, what: &str) {
        for (path, text) in self.contents() {
            assert!(!text.contains(secret), "{} 里有{what}", path.display());
        }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 每隔几毫秒看一次，10 秒还不成立就失败。
fn wait(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "等了 10 秒还没有：{what}");
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// 等登录或者选角色的请求做完。
fn settle(login: &mut Login) {
    wait("请求做完", || {
        login.poll();
        login.status() != Status::Busy
    });
}

/// 重开以后真的连上过账号服务器：上次存的介绍里没有主页，现读的才有。
fn connected(login: &Login) -> bool {
    login.server().is_some_and(|s| s.1.homepage.is_some())
}

/// 一个账号、一个角色 `Alex` 的服务器。
fn one_role() -> FakeServer {
    let server = FakeServer::start();
    server.add_user(EMAIL, PASSWORD, vec![FakeProfile::new(ALEX, "Alex")]);
    server
}

fn sign_in(path: &Path, address: &str, password: &str) -> Login {
    let mut login = Login::load(path.to_owned());
    assert_eq!(login.status(), Status::SignedOut, "对照：一开始没登录");
    login.sign_in(address, EMAIL, Secret::new(password));
    settle(&mut login);
    login
}

/// 登录好 Alex，存了盘。
fn signed_in(dir: &TempDir, server: &FakeServer) -> Login {
    let login = sign_in(&dir.file(), &server.root(), PASSWORD);
    assert_alex(&login);
    login
}

fn assert_role(login: &Login, id: Uuid, name: &str) {
    assert_eq!(login.status(), Status::SignedIn, "应该已登录，出错原因：{:?}", login.problem);
    let p = &login.account().expect("已登录就有账号").profile;
    assert_eq!((p.id, p.name.as_str()), (id, name));
}

fn assert_alex(login: &Login) {
    assert_role(login, ALEX, "Alex");
}

fn assert_signed_out(login: &Login, case: &str) {
    assert_eq!(login.status(), Status::SignedOut, "{case}");
    assert!(login.account().is_none(), "{case}：没登录不该有账号");
}

fn saved(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).expect("账号文件在")).expect("账号文件是 JSON")
}

/// 文件里的访问令牌和客户端令牌。
fn saved_tokens(path: &Path) -> [Secret; 2] {
    let v = saved(path);
    ["accessToken", "clientToken"].map(|k| Secret::new(v[k].as_str().unwrap_or_else(|| panic!("文件里没有 {k}"))))
}

/// 账号服务器认不认这对令牌。
fn is_valid(server: &FakeServer, [access, client]: &[Secret; 2]) -> bool {
    Api::at_root(&server.root()).unwrap().validate(access, client).expect("验证令牌")
}

/// 一张 64×64、每个像素颜色不同、都不透明的皮肤（这样的不会被处理改动），和它的 PNG。
fn skin() -> (Image, Vec<u8>) {
    let pixels = (0..64u8).flat_map(|y| (0..64u8).flat_map(move |x| [x, y, 7, 255])).collect();
    let image = Image { width: 64, height: 64, pixels };
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, 64, 64);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    let mut w = e.write_header().unwrap();
    w.write_image_data(&image.pixels).unwrap();
    w.finish().unwrap();
    (image, out)
}

/// 用登录的角色和账号服务器，向一个新的 `Skins` 要自己的皮肤，等它做完。
fn own_skin(login: &Login, cache: &TempDir) -> Option<Image> {
    let me = &login.account().expect("已登录").profile;
    let mut skins = Skins::new(cache.0.clone());
    skins.get(me, login.server(), false);
    wait("皮肤做完", || {
        skins.poll();
        !skins.busy()
    });
    skins.get(me, login.server(), false).body.map(|b| (*b).clone())
}

/// 一个没有人在听的端口。端口被一条连接的本地端占着，并行的测试不会分到它。
struct NobodyListens {
    held: TcpStream,
    _peer: TcpListener,
}

impl NobodyListens {
    fn new() -> NobodyListens {
        let peer = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let held = TcpStream::connect(peer.local_addr().unwrap()).unwrap();
        NobodyListens { held, _peer: peer }
    }

    /// 把文件里账号服务器的地址换成这个端口，等于那台服务器关着。
    /// 不真的关掉再连原来的端口：它可能马上被并行测试的服务器占去。
    fn take_over(&self, path: &Path, server: &FakeServer) {
        let text = std::fs::read_to_string(path).unwrap();
        let new = text.replace(&server.homepage(), &format!("http://{}/", self.held.local_addr().unwrap()));
        assert_ne!(new, text, "文件里没有账号服务器的地址");
        std::fs::write(path, new).unwrap();
    }
}

// ---------------------------------------------------------------- 客户端登录

/// account-auth / 客户端登录 / 登录并记住
#[test]
fn sign_in_is_remembered() {
    let (dir, server) = (TempDir::new(), one_role());
    drop(signed_in(&dir, &server));
    assert!(is_valid(&server, &saved_tokens(&dir.file())), "文件里的令牌应该能用");
    dir.assert_nowhere(PASSWORD, "密码");

    let mut again = Login::load(dir.file());
    assert_alex(&again);
    // 后台检查完也还是
    wait("启动时的检查做完", || {
        again.poll();
        connected(&again)
    });
    assert_alex(&again);
    assert_eq!(again.problem, None);
    assert!(is_valid(&server, &saved_tokens(&dir.file())), "重开以后令牌还能用");
    dir.assert_nowhere(PASSWORD, "密码");
}

/// account-auth / 客户端登录 / 选角色
#[test]
fn choose_the_second_role() {
    let (dir, server) = (TempDir::new(), FakeServer::start());
    let roles = vec![FakeProfile::new(ALEX, "Alex"), FakeProfile::new(BLAKE, "Blake")];
    let names: Vec<ProfileName> = roles.iter().map(FakeProfile::name).collect();
    server.add_user(EMAIL, PASSWORD, roles);

    let mut login = sign_in(&dir.file(), &server.root(), PASSWORD);
    assert_eq!(login.status(), Status::Choosing(names), "几个角色要停下来选");
    login.choose(1);
    settle(&mut login);
    assert_role(&login, BLAKE, "Blake");
    drop(login);

    let mut again = Login::load(dir.file());
    assert_role(&again, BLAKE, "Blake");
    wait("启动时的检查做完", || {
        again.poll();
        connected(&again)
    });
    assert_role(&again, BLAKE, "Blake");
}

/// account-auth / 客户端登录 / 登录失败
#[test]
fn failed_sign_in_says_why_and_writes_nothing() {
    let fail = |server: &FakeServer, password: &str, case: &str| {
        let dir = TempDir::new();
        let login = sign_in(&dir.file(), &server.root(), password);
        assert_signed_out(&login, case);
        assert!(dir.contents().is_empty(), "{case}：不该写文件");
        login.problem.unwrap_or_else(|| panic!("{case}：没有原因"))
    };

    let wrong = fail(&one_role(), "wrong-password", "密码不对");
    assert!(matches!(wrong, Problem::Failed(Error::Rejected { .. })), "应该是账号服务器说不行：{wrong:?}");
    // 假服务器对错密码回的 errorMessage
    let message = "Invalid credentials. Invalid username or password.";
    assert!(wrong.to_string().contains(message), "没带账号服务器的说明文字：{wrong}");

    let server = FakeServer::start();
    server.add_user(EMAIL, PASSWORD, Vec::new());
    let empty = fail(&server, PASSWORD, "一个角色也没有");
    assert_eq!(empty, Problem::NoProfiles);

    let server = FakeServer::start();
    let page = "<html>别的网站</html>";
    let head = format!("HTTP/1.1 200 X\r\nContent-Type: text/html\r\nContent-Length: {}\r\n", page.len());
    server.set_answer(Answer::Raw(format!("{head}Connection: close\r\n\r\n{page}").into_bytes()));
    let other = fail(&server, PASSWORD, "不是账号服务器");
    assert!(matches!(other, Problem::Failed(Error::NotAccountServer(_))), "应该报不是账号服务器：{other:?}");

    let [a, b, c] = [wrong, empty, other].map(|p| p.to_string());
    assert!(a != b && b != c && a != c, "三种的原因要分得开：{a}｜{b}｜{c}");
}

/// account-auth / 客户端登录 / 令牌要刷新
#[test]
fn stale_token_is_refreshed() {
    let (dir, server) = (TempDir::new(), one_role());
    drop(signed_in(&dir, &server));
    let old = saved_tokens(&dir.file());
    server.expire_tokens();
    assert!(!is_valid(&server, &old), "对照：旧令牌已经失效");

    let mut login = Login::load(dir.file());
    wait("启动时的检查做完", || {
        login.poll();
        assert_alex(&login);
        connected(&login)
    });
    assert_alex(&login);
    assert_eq!(login.problem, None);
    let new = saved_tokens(&dir.file());
    assert_ne!(new[0], old[0], "文件里还是旧令牌");
    assert!(is_valid(&server, &new), "文件里的新令牌不能用");
    assert_eq!(login.joiner().expect("已登录").access_token, new[0], "进服务器要用新令牌");
}

/// account-auth / 客户端登录 / 令牌被吊销
#[test]
fn revoked_token_signs_out_but_keeps_the_name() {
    let (dir, server) = (TempDir::new(), one_role());
    drop(signed_in(&dir, &server));
    let old = saved_tokens(&dir.file());
    Api::at_root(&server.root()).unwrap().signout(EMAIL, &Secret::new(PASSWORD)).unwrap();
    assert_eq!(server.token_count(), 0, "对照：令牌都吊销了，不能刷新");

    let mut login = Login::load(dir.file());
    wait("变成没登录", || {
        login.poll();
        login.status() == Status::SignedOut
    });
    assert_signed_out(&login, "令牌被吊销");
    let problem = login.problem.clone().expect("要有提示");
    assert_eq!(problem, Problem::Expired);
    assert!(problem.to_string().contains("重新登录"), "提示里没说要重新登录：{problem}");
    assert_eq!((login.address.as_str(), login.username.as_str()), (server.root().as_str(), EMAIL));
    drop(login);

    // 再开一次：令牌已经清掉，地址和登录名还在
    dir.assert_nowhere(old[0].expose(), "吊销了的令牌");
    let again = Login::load(dir.file());
    assert_signed_out(&again, "再开一次");
    assert_eq!((again.address.as_str(), again.username.as_str()), (server.root().as_str(), EMAIL));
}

/// account-auth / 客户端登录 / 账号服务器连不上
#[test]
fn unreachable_server_keeps_the_login() {
    let (dir, cache, server, nobody) = (TempDir::new(), TempDir::new(), FakeServer::start(), NobodyListens::new());
    let (image, png) = skin();
    server.add_user(EMAIL, PASSWORD, vec![FakeProfile { skin: Some(png), ..FakeProfile::new(ALEX, "Alex") }]);
    let login = signed_in(&dir, &server);
    assert!(own_skin(&login, &cache).as_ref() == Some(&image), "对照：开着时下载到自己的皮肤");
    drop(login);
    let tokens = saved_tokens(&dir.file());
    nobody.take_over(&dir.file(), &server);

    let mut login = Login::load(dir.file());
    assert_alex(&login);
    wait("启动时的检查失败", || login.poll());
    assert!(!connected(&login), "对照：真的没连上");
    assert_alex(&login);
    // 属性里的贴图网址还指着原来那台，它其实开着：下载次数没变才说明是从缓存来的
    assert!(own_skin(&login, &cache).as_ref() == Some(&image), "以前下载过的皮肤没了，或者不是同一张");
    let downloads = server.requests().iter().filter(|r| r.starts_with("/textures/")).count();
    assert_eq!(downloads, 1, "第二次不该再下载");
    assert_eq!(login.joiner().expect("已登录").access_token, tokens[0], "内存里的令牌丢了");
    assert_eq!(saved_tokens(&dir.file()), tokens, "文件里的令牌丢了");
    assert!(is_valid(&server, &tokens), "令牌没有被吊销");
}

/// account-auth / 客户端登录 / 退出
#[test]
fn sign_out_clears_everything() {
    let check = |login: &mut Login, dir: &TempDir, tokens: &[Secret; 2], case: &str| {
        login.sign_out();
        assert_signed_out(login, case);
        assert!(login.joiner().is_none(), "{case}：还能拿去登记");
        assert_eq!((login.address.as_str(), login.username.as_str()), ("", ""), "{case}");
        for t in tokens {
            dir.assert_nowhere(t.expose(), "退出了的令牌");
        }
        assert_signed_out(&Login::load(dir.file()), case);
    };

    // 开着
    let (dir, server) = (TempDir::new(), one_role());
    let mut login = signed_in(&dir, &server);
    let tokens = saved_tokens(&dir.file());
    assert!(is_valid(&server, &tokens), "对照：退出之前能用");
    check(&mut login, &dir, &tokens, "账号服务器开着");
    wait("令牌失效", || !is_valid(&server, &tokens));

    // 关着
    let (dir, server, nobody) = (TempDir::new(), one_role(), NobodyListens::new());
    drop(signed_in(&dir, &server));
    let tokens = saved_tokens(&dir.file());
    nobody.take_over(&dir.file(), &server);
    let mut login = Login::load(dir.file());
    assert_alex(&login);
    check(&mut login, &dir, &tokens, "账号服务器关着");
}

/// account-auth / 客户端登录 / 旧请求回来晚了
#[test]
fn late_answer_after_cancel_is_dropped() {
    let (dir, server) = (TempDir::new(), one_role());
    let mut login = Login::load(dir.file());
    server.set_answer(Answer::Hang);
    login.sign_in(&server.root(), EMAIL, Secret::new(PASSWORD));
    wait("服务器收到请求", || !server.requests().is_empty());
    login.poll();
    assert_eq!(login.status(), Status::Busy, "对照：服务器没回，还在等");
    login.cancel();
    assert_signed_out(&login, "取消以后");

    // 放行。登录会成功，结果没人要才去吊销，所以收到吊销就说明成功的结果已经回来过了
    server.set_answer(Answer::Normal);
    wait("没人要的令牌被吊销", || {
        login.poll();
        assert_signed_out(&login, "旧请求回来的时候");
        server.requests().iter().any(|r| r.ends_with("/authserver/invalidate"))
    });
    assert!(server.requests().iter().any(|r| r.ends_with("/authserver/authenticate")), "对照：真的登录过");
    wait("服务器上不剩令牌", || server.token_count() == 0);
    login.poll();
    assert_signed_out(&login, "旧请求回来以后");
    assert_eq!(login.problem, None);
    assert!(dir.contents().is_empty(), "不该写文件");
}

/// account-auth / 客户端登录 / 文件坏了
#[test]
fn broken_file_means_signed_out() {
    let (dir, server) = (TempDir::new(), one_role());
    drop(signed_in(&dir, &server));
    let good = saved(&dir.file());

    let load = |bytes: &[u8]| {
        std::fs::write(dir.file(), bytes).unwrap();
        let mut login = Login::load(dir.file());
        let status = login.status();
        login.poll();
        status
    };
    assert_eq!(load(good.to_string().as_bytes()), Status::SignedIn, "对照：好的文件是已登录");

    let half = &good.to_string().into_bytes()[..40];
    for bytes in [&b""[..], b"not json {", b"\xff\xfe\x00", b"null", b"[1, 2]", b"\"x\"", b"{}", half] {
        assert_eq!(load(bytes), Status::SignedOut, "{:?}", String::from_utf8_lossy(bytes));
    }

    // design.md D1 列出的字段，去掉或者是空的都算缺。公钥和 textures 属性不在内：账号服务器本来就可以没有
    let fields = [
        ("", "server"),
        ("", "serverName"),
        ("", "username"),
        ("", "accessToken"),
        ("", "clientToken"),
        ("", "skinDomains"),
        ("", "profile"),
        ("/profile", "id"),
        ("/profile", "name"),
    ];
    // 全部试完再断言，一个不对不盖住别的
    let mut accepted = Vec::new();
    for (parent, key) in fields {
        for null in [false, true] {
            let mut v = good.clone();
            let object = v.pointer_mut(parent).and_then(Value::as_object_mut).expect("上一级是对象");
            assert!(object.remove(key).is_some(), "对照：好的文件里有 {parent}/{key}");
            if null {
                object.insert(key.into(), Value::Null);
            }
            if load(v.to_string().as_bytes()) != Status::SignedOut {
                accepted.push(format!("{parent}/{key}{}", if null { " 是 null" } else { "" }));
            }
        }
    }
    assert_eq!(accepted, Vec::<String>::new(), "缺了这些字段还当成已登录");
}
