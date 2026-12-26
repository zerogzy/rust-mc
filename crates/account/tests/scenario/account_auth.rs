//! 能力 account-auth 的场景测试（openspec 变更 account-login）：对着进程里的假账号服务器走真的 HTTP。
//! 只用回环地址，端口由系统分配；邮箱、密码、令牌都是现编的。

use std::fmt::Debug;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use account::fake::{Answer, FakeProfile, FakeServer};
use account::{
    AccountServer, Api, Error, Joiner, ProfileName, PublicKey, Secret, Session, SignatureState, SkinModel, Textures,
    is_allowed_domain,
};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use protocol::{Property, Uuid};
use serde_json::{Value, json};

const ALEX: Uuid = Uuid(0x1111_2222_3333_4444_8555_6666_7777_8888);
const BLAKE: Uuid = Uuid(0x9999_aaaa_bbbb_4ccc_8ddd_eeee_ffff_0001);
const CASEY: Uuid = Uuid(0x0123_4567_89ab_4def_8123_4567_89ab_cdef);

const FORBIDDEN: &str = "ForbiddenOperationException";

// ---------------------------------------------------------------- 辅助

/// 一个账号、一个角色 `Alex` 的服务器。
fn one_role() -> (FakeServer, Api) {
    let server = FakeServer::start();
    server.add_user("alex@example.test", "right-password", vec![FakeProfile::new(ALEX, "Alex")]);
    let api = Api::at_root(&server.root()).unwrap();
    (server, api)
}

fn login(api: &Api, email: &str, password: &str) -> Session {
    api.authenticate(email, &Secret::new(password), None).unwrap_or_else(|e| panic!("{email} 登录失败：{e}"))
}

fn is_valid(api: &Api, s: &Session) -> bool {
    api.validate(&s.access_token, &s.client_token).expect("验证令牌")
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

    fn address(&self) -> String {
        let addr: SocketAddr = self.held.local_addr().unwrap();
        format!("http://{addr}/")
    }
}

/// 一个完整的 HTTP 响应，`Content-Length` 是对的。
fn http(status: u16, kind: &str, body: &str) -> Vec<u8> {
    let length = body.len();
    format!("HTTP/1.1 {status} X\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}")
        .into_bytes()
}

fn key() -> PublicKey {
    PublicKey::from_pem(&FakeServer::public_key()).expect("假服务器的公钥能读")
}

fn domains(list: &[&str]) -> Vec<String> {
    list.iter().map(|d| d.to_string()).collect()
}

/// `textures` 属性的内容，还没编 Base64。
fn payload(textures: Value) -> Value {
    json!({ "timestamp": 0, "profileId": "11112222333344448555666677778888", "profileName": "Alex", "textures": textures })
}

/// 签好名的 `textures` 属性。
fn signed(textures: Value) -> Property {
    FakeServer::sign("textures", &STANDARD.encode(payload(textures).to_string()))
}

// ---------------------------------------------------------------- 找到账号服务器

/// account-auth / 找到账号服务器 / 直接写接口地址
#[test]
fn discover_from_api_root() {
    let server = FakeServer::start();
    let (api, meta) = Api::discover(&server.root()).unwrap();
    assert_eq!(api.root(), server.root());
    assert_eq!(meta.server_name.as_deref(), Some("测试账号服务器"));
    assert_eq!(meta.skin_domains, ["127.0.0.1"]);
    assert_eq!(meta.public_key, Some(key()));
}

/// account-auth / 找到账号服务器 / 从首页找
#[test]
fn discover_from_homepage() {
    let server = FakeServer::start();
    let home = server.homepage();
    let (api, meta) = Api::discover(&home).unwrap();
    assert_eq!(api.root(), format!("{}/api/yggdrasil/", home.trim_end_matches('/')));
    // 首页自己不是 JSON，读得到这些说明是从接口根读的
    assert_eq!(meta.server_name.as_deref(), Some("测试账号服务器"));
    assert_eq!(meta.skin_domains, ["127.0.0.1"]);
    assert_eq!(meta.public_key, Some(key()));
}

/// account-auth / 找到账号服务器 / 不是账号服务器
#[test]
fn discover_not_an_account_server() {
    let server = FakeServer::start();
    server.set_answer(Answer::Raw(http(200, "text/html", "<html>别的网站</html>")));
    let e = Api::discover(&server.homepage()).expect_err("回的不是 JSON");
    assert!(matches!(e, Error::NotAccountServer(_)), "应该报不是账号服务器：{e:?}");

    let nobody = NobodyListens::new();
    let e = Api::discover(&nobody.address()).expect_err("没有人在听");
    assert!(matches!(e, Error::Unavailable(_)), "应该报连不上：{e:?}");
}

// ---------------------------------------------------------------- 登录和令牌

/// account-auth / 登录和令牌 / 一个角色
#[test]
fn login_with_one_role() {
    let (_server, api) = one_role();
    let s = login(&api, "alex@example.test", "right-password");
    assert!(!s.access_token.expose().is_empty());
    assert_eq!(s.selected, Some(ProfileName { id: ALEX, name: "Alex".into() }));
    assert!(is_valid(&api, &s));
}

/// account-auth / 登录和令牌 / 几个角色
#[test]
fn login_with_two_roles_then_select() {
    let server = FakeServer::start();
    let (first, second) = (FakeProfile::new(ALEX, "Alex"), FakeProfile::new(BLAKE, "Blake"));
    let (first_name, second_name) = (first.name(), second.name());
    server.add_user("two@example.test", "two-password", vec![first, second]);
    let api = Api::at_root(&server.root()).unwrap();

    let old = login(&api, "two@example.test", "two-password");
    assert_eq!(old.selected, None);
    assert_eq!(old.available, [first_name, second_name.clone()]);

    let new = api.refresh(&old.access_token, &old.client_token, Some(&second_name)).unwrap();
    assert_eq!(new.selected, Some(second_name));
    assert_ne!(new.access_token, old.access_token);
    assert!(is_valid(&api, &new));
    assert!(!is_valid(&api, &old), "旧令牌还能用");
}

/// account-auth / 登录和令牌 / 密码不对
#[test]
fn login_with_wrong_password() {
    let (_server, api) = one_role();
    let e = api.authenticate("alex@example.test", &Secret::new("wrong-password"), None).expect_err("密码是错的");
    let Error::Rejected { error, message, .. } = &e else { panic!("应该是账号服务器说不行：{e:?}") };
    assert_eq!(error, FORBIDDEN);
    assert_eq!(message, "Invalid credentials. Invalid username or password.");
    assert!(e.to_string().contains(message.as_str()), "显示的文字里没有说明：{e}");
}

/// account-auth / 登录和令牌 / 吊销
#[test]
fn revoke_tokens() {
    let (server, api) = one_role();
    server.add_user("blake@example.test", "blake-password", vec![FakeProfile::new(BLAKE, "Blake")]);
    let revoked = login(&api, "alex@example.test", "right-password");
    let kept = login(&api, "alex@example.test", "right-password");
    let others = [(); 2].map(|()| login(&api, "blake@example.test", "blake-password"));
    for s in [&revoked, &kept, &others[0], &others[1]] {
        assert!(is_valid(&api, s), "吊销之前都能用");
    }

    api.invalidate(&revoked.access_token, &revoked.client_token).unwrap();
    assert!(!is_valid(&api, &revoked));

    api.signout("blake@example.test", &Secret::new("blake-password")).unwrap();
    for s in &others {
        assert!(!is_valid(&api, s), "登出全部以后还能用");
    }
    assert!(is_valid(&api, &kept), "没吊销的令牌不受影响");
}

/// account-auth / 登录和令牌 / 不泄密
#[test]
fn secrets_never_printed() {
    // 只用字母数字和连字符，转义以后也还是原样，漏了一定找得到
    const PASSWORD: &str = "SENTINEL-password-7f3a";
    const TOKEN: &str = "SENTINEL-access-91bc";
    const CLIENT: &str = "SENTINEL-client-d204";

    let (server, api) = one_role();
    let mut printed: Vec<(&str, String)> = Vec::new();
    fn show(printed: &mut Vec<(&str, String)>, what: &'static str, v: &dyn Debug) {
        printed.push((what, format!("{v:?}\n{v:#?}")));
    }
    let (password, token, client) = (Secret::new(PASSWORD), Secret::new(TOKEN), Secret::new(CLIENT));

    // 账号服务器说不行、回的东西看不懂（里面还照抄了密码和令牌），两种失败都看
    let echo = http(200, "text/html", &format!("<html>{PASSWORD} {TOKEN} {CLIENT}</html>"));
    for answer in [Answer::Normal, Answer::Raw(echo)] {
        server.set_answer(answer);
        let errors = [
            ("登录失败", api.authenticate("alex@example.test", &password, Some(&client)).expect_err("密码是错的")),
            ("登出失败", api.signout("alex@example.test", &password).expect_err("密码是错的")),
            ("刷新失败", api.refresh(&token, &client, None).expect_err("令牌是错的")),
            ("登记失败", api.join(&token, ALEX, "some-server").expect_err("令牌是错的")),
        ];
        for (what, e) in errors {
            show(&mut printed, what, &e);
            printed.push((what, e.to_string()));
        }
    }
    server.set_answer(Answer::Normal);

    // 各个公开类型
    let session = login(&api, "alex@example.test", "right-password");
    show(&mut printed, "Secret", &password);
    show(&mut printed, "Session", &session);
    show(
        &mut printed,
        "装着特别令牌的 Session",
        &Session { access_token: token.clone(), client_token: client.clone(), ..session.clone() },
    );
    show(&mut printed, "Joiner", &Joiner { api: api.clone(), access_token: token.clone(), profile: ALEX });
    show(&mut printed, "Api", &api);
    let account_server = AccountServer::new(server.root());
    account_server.get().unwrap();
    show(&mut printed, "AccountServer", &account_server);
    show(&mut printed, "Api 和 Meta", &Api::discover(&server.root()).unwrap());

    let secrets =
        [PASSWORD, TOKEN, CLIENT, "right-password", session.access_token.expose(), session.client_token.expose()];
    for (what, text) in &printed {
        for s in secrets {
            assert!(!text.contains(s), "{what} 打印出了 {s}：{text}");
        }
    }
}

/// account-auth / 登录和令牌 / 坏的响应
///
/// 每种坏响应都是回完就断，不靠挂到请求时限；总时间另有上限，超过就算一直在等。
#[test]
fn broken_responses_are_unavailable() {
    let (done, finished) = channel();
    let work = std::thread::spawn(move || {
        check_broken_responses();
        let _ = done.send(());
    });
    match finished.recv_timeout(Duration::from_secs(10)) {
        Err(RecvTimeoutError::Timeout) => panic!("10 秒还没回来，在一直等"),
        // 断开说明里面断言失败，把它的 panic 带出来
        _ => work.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
    }
}

fn check_broken_responses() {
    let server = FakeServer::start();
    let api = Api::at_root(&server.root()).unwrap();
    let (password, access, client) = (Secret::new("any-password"), Secret::new("any-access"), Secret::new("any-client"));

    // 内容本身是对的登录响应，这样后面失败只能是因为断了或者太大
    let good = json!({ "accessToken": "a", "clientToken": "c", "availableProfiles": [] });
    server.set_answer(Answer::Raw(http(200, "application/json", &good.to_string())));
    api.authenticate("any@example.test", &password, None).expect("对照：完整的响应能用");

    let mut big = good.clone();
    big["padding"] = "x".repeat(1 << 20).into();
    let whole = http(200, "application/json", &good.to_string());
    let half_body = whole[..whole.len() - good.to_string().len() / 2].to_vec();
    let error = json!({ "error": "InternalError", "errorMessage": "坏了" }).to_string();
    let cases = [
        ("500", http(500, "text/html", "<html>坏了</html>")),
        ("500 带 JSON", http(500, "application/json", &error)),
        ("正文回一半就断", half_body),
        ("响应头回一半就断", b"HTTP/1.1 200 OK\r\nContent-Ty".to_vec()),
        ("不是 JSON", http(200, "text/html", "<html>维护中</html>")),
        ("超过 1 MB", http(200, "application/json", &big.to_string())),
    ];
    for (case, bytes) in cases {
        server.set_answer(Answer::Raw(bytes));
        let results = [
            ("authenticate", api.authenticate("any@example.test", &password, None).map(drop)),
            ("refresh", api.refresh(&access, &client, None).map(drop)),
            ("validate", api.validate(&access, &client).map(drop)),
            ("invalidate", api.invalidate(&access, &client)),
            ("signout", api.signout("any@example.test", &password)),
            ("join", api.join(&access, ALEX, "some-server")),
            ("has_joined", api.has_joined("Alex", "some-server", None).map(drop)),
            ("profile", api.profile(ALEX).map(drop)),
            ("profiles_by_name", api.profiles_by_name(&["Alex"]).map(drop)),
        ];
        for (call, r) in results {
            assert!(matches!(r, Err(Error::Unavailable(_))), "{case}，{call} 应该报不可用：{r:?}");
        }
    }
}

// ---------------------------------------------------------------- 登记和查询会话

/// account-auth / 登记和查询会话 / 登记后查得到
#[test]
fn joined_session_is_found() {
    const HASH: &str = "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1";
    let (server, api) = one_role();
    server.add_user("blake@example.test", "blake-password", vec![FakeProfile::new(BLAKE, "Blake")]);
    let s = login(&api, "alex@example.test", "right-password");
    api.join(&s.access_token, ALEX, HASH).unwrap();

    let p = api.has_joined("Alex", HASH, None).unwrap().expect("登记过，应该查得到");
    assert_eq!((p.id, p.name.as_str()), (ALEX, "Alex"));
    let textures = p.properties.iter().find(|p| p.name == "textures").expect("有 textures 属性");
    assert!(textures.signature.is_some(), "属性没有签名");
    assert_eq!(Textures::unpack(textures, Some(&key()), &[]).signature, SignatureState::Signed);

    assert_eq!(api.has_joined("Alex", "7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1", None).unwrap(), None, "换了字符串");
    assert_eq!(api.has_joined("Blake", HASH, None).unwrap(), None, "换了名字");
}

/// account-auth / 登记和查询会话 / 令牌无效
#[test]
fn join_with_revoked_token_is_rejected() {
    let (server, api) = one_role();
    let s = login(&api, "alex@example.test", "right-password");
    api.invalidate(&s.access_token, &s.client_token).unwrap();

    let e = api.join(&s.access_token, ALEX, "some-server").expect_err("令牌吊销了");
    assert!(matches!(&e, Error::Rejected { error, .. } if error == FORBIDDEN), "应该是被拒绝：{e:?}");
    assert_eq!(server.joined(), Vec::<String>::new());
}

/// account-auth / 登记和查询会话 / 按名字查
#[test]
fn look_up_three_names() {
    let (server, api) = one_role();
    server.add_user("casey@example.test", "casey-password", vec![FakeProfile::new(CASEY, "Casey")]);
    let mut found = api.profiles_by_name(&["Alex", "Nobody", "Casey"]).unwrap();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    let expected = [(ALEX, "Alex"), (CASEY, "Casey")].map(|(id, name)| ProfileName { id, name: name.into() });
    assert_eq!(found, expected);
}

// ---------------------------------------------------------------- 材质属性

const SKIN: &str = "https://example.com/textures/aaaa";
const CAPE: &str = "http://example.com/textures/bbbb";

fn slim_skin_and_cape() -> Value {
    json!({ "SKIN": { "url": SKIN, "metadata": { "model": "slim" } }, "CAPE": { "url": CAPE } })
}

/// account-auth / 材质属性 / 签名对
#[test]
fn signed_textures() {
    let t = Textures::unpack(&signed(slim_skin_and_cape()), Some(&key()), &domains(&["example.com"]));
    assert_eq!(t.signature, SignatureState::Signed);
    assert_eq!(t.skin.expect("有皮肤").url, SKIN);
    assert_eq!(t.model, SkinModel::Slim);
    assert_eq!(t.cape.expect("有披风").url, CAPE);
}

/// account-auth / 材质属性 / 签名不对
#[test]
fn bad_or_missing_signature() {
    let good = signed(slim_skin_and_cape());
    let state = |p: &Property| Textures::unpack(p, Some(&key()), &domains(&["example.com"])).signature;
    assert_eq!(state(&good), SignatureState::Signed, "对照：没改过的是对的");

    // 改一位再编回 Base64，长度和格式都还对
    let mut bytes = STANDARD.decode(good.signature.as_ref().unwrap()).unwrap();
    bytes[100] ^= 1;
    let changed_signature = Property { signature: Some(STANDARD.encode(bytes)), ..good.clone() };
    assert_eq!(state(&changed_signature), SignatureState::Invalid, "签名被改过");

    let other = signed(json!({ "SKIN": { "url": "https://example.com/textures/cccc" } }));
    let changed_value = Property { value: other.value, ..good.clone() };
    assert_eq!(state(&changed_value), SignatureState::Invalid, "值被改过");

    let unsigned = Property { signature: None, ..good };
    assert_eq!(state(&unsigned), SignatureState::Unsigned, "没有签名");
}

/// account-auth / 材质属性 / 域名白名单
#[test]
fn texture_domain_whitelist() {
    let allowed = domains(&["example.com", ".skin.test"]);
    for (host, accepted) in [("example.com", true), ("a.example.com", false), ("a.skin.test", true), ("skin.test", false)]
    {
        let url = format!("https://{host}/textures/aaaa");
        assert_eq!(is_allowed_domain(&url, &allowed), accepted, "{host}");
        let t = Textures::unpack(&signed(json!({ "SKIN": { "url": url } })), Some(&key()), &allowed);
        assert_eq!(t.skin.map(|s| s.url), accepted.then_some(url), "{host}");
    }
}

/// account-auth / 材质属性 / 坏数据
#[test]
fn malformed_textures() {
    let sign = |value: &str| FakeServer::sign("textures", value);
    let skin = |url: &str| signed(json!({ "SKIN": { "url": url }, "CAPE": { "url": url } }));
    let unpack = |p: &Property| Textures::unpack(p, Some(&key()), &domains(&["example.com"]));
    assert!(unpack(&skin(SKIN)).skin.is_some(), "对照：好的能读出来");

    // 都签过名、域名也在白名单里，读不出来只能是因为内容坏
    let cases = [
        ("不是 Base64", sign("这不是 Base64!")),
        ("空的", sign("")),
        ("不是 JSON", sign(&STANDARD.encode("not json {"))),
        ("不是 UTF-8", sign(&STANDARD.encode([0xff_u8, 0xfe, 0x00]))),
        ("JSON 不是对象", sign(&STANDARD.encode("[1, 2]"))),
        ("ftp", skin("ftp://example.com/textures/aaaa")),
        ("file", skin("file://example.com/textures/aaaa")),
        ("不是网址", skin("example.com")),
    ];
    for (case, p) in cases {
        let t = unpack(&p);
        assert_eq!((t.skin, t.cape, t.elytra), (None, None, None), "{case}");
    }
}
