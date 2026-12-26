//! 能力 `account-server` 的场景测试：每条起一个真的服务器，用 HTTP 请求它。
//! 时间都用手动时钟拨，不真的等。

use crate::common;

use std::io::Write;
use std::net::TcpListener;
use std::process::{Command, Output, Stdio};

use account_server::{Clock, Config, Permission};
use common::*;
use rsa::pkcs8::{DecodePrivateKey, DecodePublicKey};
use rsa::traits::PublicKeyParts;
use rsa::{PrivateKey, PublicKey};
use serde_json::{Value, json};
use sha1::Sha1;
use sha2::{Digest, Sha256};

const ALI: &str = "X-Authlib-Injector-API-Location";
/// 没有哪个角色会是它（版本位是 0）。
const NO_SUCH_UUID: &str = "00000000000000000000000000000001";

/// 材质网址最后一段。
fn hash_of(url: &Value) -> String {
    string(url).rsplit('/').next().unwrap().to_owned()
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn contains(data: &[u8], part: &[u8]) -> bool {
    data.windows(part.len()).any(|w| w == part)
}

fn names(profiles: &Value) -> Vec<String> {
    let mut names: Vec<_> = profiles.as_array().expect("应该是数组").iter().map(|p| string(&p["name"])).collect();
    names.sort();
    names
}

// ---------------------------------------------------------------- 启动和关闭

/// account-server / 启动和关闭 / 重启以后数据还在
/// 目录里不放私钥，顺便测服务器自己生成。
#[test]
fn data_survives_restart() {
    let mut s = TestServer::in_dir(TestDir::empty());
    let key_file = s.dir.path().join(KEY_FILE);
    let key_text = std::fs::read_to_string(&key_file).expect("没有生成私钥");
    let key = PrivateKey::from_pkcs8_pem(&key_text).expect("生成的私钥读不出来");
    let pem = s.public_pem();
    assert_eq!(PublicKey::from_public_key_pem(&pem).unwrap(), key.to_public_key(), "公钥和私钥文件不是一对");

    s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    let id = session.uuid().to_owned();
    s.upload(Some(&session.access), &id, "skin", None, &Image::pattern(64, 64, 1).png()).expect_empty();
    let hash = hash_of(&s.textures(&id)["SKIN"]["url"]);
    let file = s.get_page(&format!("textures/{hash}")).expect(200).body;

    s.restart();
    s.assert_valid(&session.access);
    assert_eq!(s.public_pem(), pem);
    assert_eq!(s.uuid("Steve"), id);
    assert_eq!(hash_of(&s.textures(&id)["SKIN"]["url"]), hash);
    assert_eq!(s.get_page(&format!("textures/{hash}")).expect(200).body, file);
    assert_eq!(std::fs::read_to_string(&key_file).unwrap(), key_text, "私钥文件被改了");
}

/// account-server / 启动和关闭 / 关掉以后端口放开
#[test]
fn port_is_released() {
    let mut s = TestServer::new();
    let addr = s.server().local_addr();
    assert_ne!(addr.port(), 0);
    assert_eq!(s.server().api_root(), format!("http://{addr}/api/yggdrasil/"));
    s.get_api("").expect(200);
    s.stop();
    TcpListener::bind(addr).expect("端口没有放开");
}

/// account-server / 启动和关闭 / 私钥坏了不启动
#[test]
fn broken_key_refuses_to_start() {
    let dir = TestDir::empty();
    let key_file = dir.path().join(KEY_FILE);
    std::fs::write(&key_file, "not a key\n").unwrap();
    let Err(e) = account_server::start(config(dir.path(), &Clock::manual(START))) else { panic!("不该启动成功") };
    assert!(e.to_string().contains(KEY_FILE), "错误里没有文件名：{e}");
    assert_eq!(std::fs::read_to_string(&key_file).unwrap(), "not a key\n");
}

/// account-server / 启动和关闭 / 配置里有认不得的键
#[test]
fn unknown_config_key_is_an_error() {
    let dir = TestDir::empty();
    std::fs::write(dir.path().join(Config::FILE), r#"{"listen":"127.0.0.1:0"}"#).unwrap();
    let Err(e) = Config::load(dir.path()) else { panic!("不该读成功") };
    assert!(e.to_string().contains("listen"), "错误里没有键名：{e}");
}

// ---------------------------------------------------------------- 接口根元数据

/// account-server / 接口根元数据 / 元数据
#[test]
fn metadata() {
    let s = TestServer::new();
    s.set_option("site_name", "Test Site");
    s.set_option("site_url", "https://skin.example.com");
    s.set_option("ygg_skin_domain", "cdn.example.com, .example.org");
    let reply = s.get_api("").expect(200);
    assert_eq!(reply.header("content-type"), Some("application/json; charset=utf-8"));
    let body = reply.json();

    let meta = &body["meta"];
    assert_eq!(meta["serverName"], "Test Site");
    assert!(!string(&meta["implementationName"]).is_empty());
    assert!(!string(&meta["implementationVersion"]).is_empty());
    assert_eq!(meta["links"]["homepage"], "https://skin.example.com/");
    assert!(string(&meta["links"]["register"]).starts_with("https://skin.example.com/"), "{meta}");
    assert_eq!(meta["feature.non_email_login"], true);

    let domains: Vec<_> = body["skinDomains"].as_array().expect("skinDomains 不是数组").iter().map(string).collect();
    for domain in ["skin.example.com", "127.0.0.1", "cdn.example.com", ".example.org"] {
        assert!(domains.iter().any(|d| d == domain), "没有 {domain}：{domains:?}");
    }
    assert!(domains.iter().all(|d| !d.contains(':')), "域名不该带端口：{domains:?}");

    let pem = string(&body["signaturePublickey"]);
    assert!(pem.starts_with("-----BEGIN PUBLIC KEY-----"), "{pem}");
    PublicKey::from_public_key_pem(&pem).expect("公钥解析不了");
}

/// account-server / 接口根元数据 / 关掉注册
#[test]
fn metadata_without_registration() {
    let s = TestServer::new();
    let links = |s: &TestServer| s.get_api("").expect(200).json()["meta"]["links"].clone();
    s.set_option("allow_registration", "true");
    assert!(links(&s)["register"].is_string());
    s.set_option("allow_registration", "false");
    assert!(links(&s).get("register").is_none(), "{}", links(&s));
    assert!(links(&s)["homepage"].is_string());
}

/// account-server / 接口根元数据 / API 地址指示
#[test]
fn api_location_header() {
    let s = TestServer::new();
    assert_eq!(s.get_page("").header(ALI), Some("/api/yggdrasil/"));
    // 所有响应都带，包括出错的。
    for reply in [s.get_api(""), s.get_api("nosuch"), s.get_page("nosuch"), s.get_page("textures/0"), s.validate("x")] {
        assert_eq!(reply.header(ALI), Some("/api/yggdrasil/"), "{reply:?}");
    }
}

// ---------------------------------------------------------------- 错误格式

/// account-server / 错误格式 / 没有的路径和不对的方法
#[test]
fn unknown_path_and_wrong_method() {
    let s = TestServer::new();
    s.get_api("nosuch").expect_error(404, "Not Found");
    s.get_api("authserver/authenticate").expect_error(405, "Method Not Allowed");
}

/// account-server / 错误格式 / 请求体不对
#[test]
fn bad_request_body() {
    let s = TestServer::new();
    let send = |content_type: &str, body: &str| {
        let url = s.api("authserver/authenticate");
        s.http.send("POST", &url, &[("Content-Type", content_type)], Some(body.as_bytes()))
    };
    send("text/plain", "hello").expect_error(415, "Unsupported Media Type");
    send("application/json", "{").expect_error(400, ILLEGAL);
}

// ---------------------------------------------------------------- 登录

/// account-server / 登录 / 一个角色
#[test]
fn login_with_one_player() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let body = s
        .post(
            "authserver/authenticate",
            json!({"username": "a@example.com", "password": PASSWORD, "clientToken": "abc", "requestUser": true}),
        )
        .expect(200)
        .json();
    assert!(!string(&body["accessToken"]).is_empty());
    assert_eq!(body["clientToken"], "abc");
    assert_eq!(body["selectedProfile"]["name"], "Steve");
    let id = string(&body["selectedProfile"]["id"]);
    assert!(is_hex(&id, 32), "{id}");
    assert_eq!(names(&body["availableProfiles"]), ["Steve"]);
    assert_eq!(body["availableProfiles"][0]["id"], id);
    let user = string(&body["user"]["id"]);
    assert!(is_hex(&user, 32), "{user}");
}

/// account-server / 登录 / 一个角色
/// 没给 `clientToken` 就生成一个；没要用户信息就不给；同一个用户的编号每次一样。
#[test]
fn login_defaults() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let body = s.try_login("a@example.com", PASSWORD).expect(200).json();
    let client = string(&body["clientToken"]);
    assert!(is_hex(&client, 32), "clientToken 不是无符号 UUID：{client}");
    assert!(body.get("user").is_none(), "{body}");

    let user_id = || {
        let request = json!({"username": "a@example.com", "password": PASSWORD, "requestUser": true});
        string(&s.post("authserver/authenticate", request).expect(200).json()["user"]["id"])
    };
    assert_eq!(user_id(), user_id());
}

/// account-server / 登录 / 几个角色
#[test]
fn login_with_several_players() {
    let s = TestServer::new();
    let uid = s.user("a@example.com", Some("Steve"));
    s.add_player(uid, "Alex");
    let body = s.try_login("a@example.com", PASSWORD).expect(200).json();
    assert_eq!(names(&body["availableProfiles"]), ["Alex", "Steve"]);
    assert!(body.get("selectedProfile").is_none(), "{body}");

    let body = s.try_login("alex", PASSWORD).expect(200).json();
    assert_eq!(body["selectedProfile"], json!({"id": s.uuid("Alex"), "name": "Alex"}));
    assert_eq!(names(&body["availableProfiles"]), ["Alex", "Steve"]);
}

/// account-server / 登录 / 没有这个用户和密码不对
#[test]
fn unknown_user_and_wrong_password_look_the_same() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let unknown = s.try_login("nobody@example.com", PASSWORD);
    let wrong = s.try_login("a@example.com", "wrong password");
    assert_eq!(unknown.status, wrong.status);
    assert_eq!(unknown.text(), wrong.text());
    unknown.expect_forbidden(BAD_CREDENTIALS);
    wrong.expect_forbidden(BAD_CREDENTIALS);
}

/// account-server / 登录 / 没有这个用户和密码不对
/// 缺用户名或密码是请求不对，不是密码不对。
#[test]
fn login_without_username_or_password() {
    let s = TestServer::new();
    s.post("authserver/authenticate", json!({"username": "a@example.com"})).expect_error(400, ILLEGAL);
    s.post("authserver/authenticate", json!({"password": PASSWORD})).expect_error(400, ILLEGAL);
}

/// account-server / 登录 / 封禁
#[test]
fn banned_user_cannot_login() {
    let s = TestServer::new();
    let uid = s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    s.site().set_permission(uid, Permission::Banned).unwrap();
    let message = s.try_login("a@example.com", PASSWORD).expect_error(403, FORBIDDEN);
    assert_ne!(message, BAD_CREDENTIALS);
    assert!(message.contains("封禁"), "没有说明被封禁：{message}");

    // design.md D4：封禁以后手里的令牌也不能刷新、验证、进服。
    s.validate(&session.access).expect_error(403, FORBIDDEN);
    s.refresh(&session.access).expect_error(403, FORBIDDEN);
    join(&s, &session.access, session.uuid(), "abc").expect_error(403, FORBIDDEN);
}

// ---------------------------------------------------------------- 登录限速

/// account-server / 登录限速 / 连续失败
#[test]
fn repeated_failures_lock_the_user() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    for name in ["a@example.com", "a@example.com", "a@example.com", "Steve", "Steve"] {
        s.try_login(name, "wrong password").expect_forbidden(BAD_CREDENTIALS);
    }
    s.try_login("a@example.com", PASSWORD).expect_forbidden(BAD_CREDENTIALS);
    s.clock.advance(61);
    s.try_login("a@example.com", PASSWORD).expect(200);
}

/// account-server / 登录限速 / 连续失败
/// 登出也被拒绝；没满 60 秒不恢复；别的用户不受影响。
#[test]
fn lock_covers_signout_and_lasts_a_minute() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    s.user("b@example.com", Some("Alex"));
    let session = s.login("a@example.com");
    for _ in 0..5 {
        s.try_login("a@example.com", "wrong password").expect_forbidden(BAD_CREDENTIALS);
    }
    s.clock.advance(59);
    signout(&s, "a@example.com", PASSWORD).expect_forbidden(BAD_CREDENTIALS);
    s.try_login("Steve", PASSWORD).expect_forbidden(BAD_CREDENTIALS);
    s.assert_valid(&session.access);
    s.login("b@example.com");
}

/// account-server / 登录限速 / 正常的连续操作不受影响
#[test]
fn login_signout_login_in_a_row() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    s.try_login("a@example.com", PASSWORD).expect(200);
    signout(&s, "a@example.com", PASSWORD).expect_empty();
    s.try_login("a@example.com", PASSWORD).expect(200);
}

/// account-server / 登录限速 / 正常的连续操作不受影响
/// 登录成功清掉失败次数；隔了 5 分钟以上的失败不算在一起。
#[test]
fn failures_are_forgotten() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let fail = |times: u32| {
        for _ in 0..times {
            s.try_login("a@example.com", "wrong password").expect_forbidden(BAD_CREDENTIALS);
        }
    };
    fail(4);
    s.login("a@example.com");
    fail(4);
    s.clock.advance(5 * 60 + 1);
    fail(1);
    s.login("a@example.com");
}

// ---------------------------------------------------------------- 刷新

/// account-server / 刷新 / 换新的
#[test]
fn refresh_replaces_the_token() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let old = s.login("a@example.com");
    let body = s.refresh(&old.access).expect(200).json();
    let new = Session::from(&body);
    assert_ne!(new.access, old.access);
    assert_eq!(new.client, old.client);
    assert_eq!(new.selected, old.selected);
    assert!(new.selected.is_some());
    assert_eq!(names(&body["availableProfiles"]), ["Steve"]);
    s.assert_invalid(&old.access);
    s.assert_valid(&new.access);
}

/// account-server / 刷新 / 换新的
/// `clientToken` 对不上、令牌乱写都是令牌无效，原令牌照旧能用。
#[test]
fn refresh_checks_the_client_token() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    let refresh = |client: &str| {
        s.post("authserver/refresh", json!({"accessToken": session.access, "clientToken": client, "requestUser": true}))
    };
    refresh("wrong").expect_forbidden(BAD_TOKEN);
    s.refresh("nosuchtoken").expect_forbidden(BAD_TOKEN);
    s.assert_valid(&session.access);
    let body = refresh(&session.client).expect(200).json();
    assert!(is_hex(&string(&body["user"]["id"]), 32), "{body}");
}

/// account-server / 刷新 / 选角色
#[test]
fn refresh_selects_a_player_once() {
    let s = TestServer::new();
    let uid = s.user("a@example.com", Some("Steve"));
    s.add_player(uid, "Alex");
    let (steve, alex) = (s.uuid("Steve"), s.uuid("Alex"));
    let unbound = s.login("a@example.com");
    assert_eq!(unbound.selected, None);

    let bound = Session::from(&s.refresh_with(&unbound.access, &alex, "Alex").expect(200).json());
    assert_eq!(bound.selected, Some((alex, "Alex".to_owned())));
    let message = s.refresh_with(&bound.access, &steve, "Steve").expect_error(400, ILLEGAL);
    assert_eq!(message, "Access token already has a profile assigned.");
    s.assert_valid(&bound.access);
}

/// account-server / 刷新 / 选别人的角色
#[test]
fn refresh_cannot_select_someone_elses_player() {
    let s = TestServer::new();
    let uid = s.user("a@example.com", Some("Steve"));
    s.add_player(uid, "Alex");
    s.user("b@example.com", Some("Notch"));
    let session = s.login("a@example.com");
    s.refresh_with(&session.access, &s.uuid("Notch"), "Notch").expect_error(403, FORBIDDEN);
    s.assert_valid(&session.access);
}

// ---------------------------------------------------------------- 令牌的状态

/// account-server / 令牌的状态 / 过期
#[test]
fn tokens_expire() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let first = s.login("a@example.com");
    let second = s.login("a@example.com");

    s.clock.advance(3 * DAY - 1);
    s.assert_valid(&first.access);
    s.clock.advance(2);
    s.assert_invalid(&first.access);
    let renewed = Session::from(&s.refresh(&first.access).expect(200).json());
    s.assert_valid(&renewed.access);

    // 第二个令牌到这里是 7 天零 1 秒。
    s.clock.advance(4 * DAY);
    s.refresh(&second.access).expect_forbidden(BAD_TOKEN);
}

/// account-server / 令牌的状态 / 改名
#[test]
fn rename_makes_the_token_refresh_only() {
    let s = TestServer::new();
    let uid = s.user("a@example.com", None);
    let pid = s.add_player(uid, "Steve");
    let session = s.login("a@example.com");
    assert_eq!(session.selected.as_ref().unwrap().1, "Steve");
    s.site().rename_player(pid, "Steve2").unwrap();

    s.assert_invalid(&session.access);
    let renewed = Session::from(&s.refresh(&session.access).expect(200).json());
    assert_eq!(renewed.selected, Some((s.uuid("Steve2"), "Steve2".to_owned())));
    s.assert_valid(&renewed.access);
}

/// account-server / 令牌的状态 / 数量上限
#[test]
fn oldest_token_is_dropped_over_the_limit() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let tokens: Vec<_> = (0..11).map(|_| s.login("a@example.com").access).collect();
    s.assert_invalid(&tokens[0]);
    s.assert_valid(&tokens[1]);
    s.assert_valid(&tokens[10]);
}

/// account-server / 令牌的状态 / 改密码
#[test]
fn changing_the_password_revokes_tokens() {
    let s = TestServer::new();
    let uid = s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    s.site().change_password(uid, "another password").unwrap();
    s.assert_invalid(&session.access);
    s.try_login("a@example.com", PASSWORD).expect_forbidden(BAD_CREDENTIALS);
    s.try_login("a@example.com", "another password").expect(200);
}

// ---------------------------------------------------------------- 验证、吊销、登出

fn signout(s: &TestServer, username: &str, password: &str) -> Reply {
    s.post("authserver/signout", json!({"username": username, "password": password}))
}

/// account-server / 验证、吊销、登出 / 吊销
#[test]
fn invalidate_ignores_the_client_token() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    let with_client = |path: &str, access: &str, client: &str| {
        s.post(path, json!({"accessToken": access, "clientToken": client}))
    };
    // 验证是看 clientToken 的。
    with_client("authserver/validate", &session.access, &session.client).expect_empty();
    with_client("authserver/validate", &session.access, "wrong").expect_forbidden(BAD_TOKEN);
    s.assert_valid(&session.access);

    with_client("authserver/invalidate", &session.access, "wrong").expect_empty();
    s.post("authserver/invalidate", json!({"accessToken": "nosuchtoken"})).expect_empty();
    s.assert_invalid(&session.access);
}

/// account-server / 验证、吊销、登出 / 登出
#[test]
fn signout_revokes_all_tokens() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let sessions = [s.login("a@example.com"), s.login("a@example.com")];
    signout(&s, "a@example.com", "wrong password").expect_forbidden(BAD_CREDENTIALS);
    sessions.iter().for_each(|t| s.assert_valid(&t.access));
    signout(&s, "a@example.com", PASSWORD).expect_empty();
    sessions.iter().for_each(|t| s.assert_invalid(&t.access));
}

// ---------------------------------------------------------------- 进服验证

fn join(s: &TestServer, access: &str, uuid: &str, server_id: &str) -> Reply {
    let body = json!({"accessToken": access, "selectedProfile": uuid, "serverId": server_id});
    s.post("sessionserver/session/minecraft/join", body)
}

fn has_joined(s: &TestServer, username: &str, server_id: &str, ip: Option<&str>) -> Reply {
    let ip = ip.map_or(String::new(), |ip| format!("&ip={ip}"));
    s.get_api(&format!("sessionserver/session/minecraft/hasJoined?username={username}&serverId={server_id}{ip}"))
}

/// account-server / 进服验证 / 进服
#[test]
fn join_then_has_joined() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    let server_id = "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1";
    join(&s, &session.access, session.uuid(), server_id).expect_empty();
    let profile = has_joined(&s, "Steve", server_id, Some("127.0.0.1")).expect(200).json();
    assert_eq!(profile["id"], session.uuid());
    assert_eq!(profile["name"], "Steve");
    s.assert_signed(&property(&profile, "textures"));
    let textures = decode_textures(&profile);
    assert_eq!(textures["profileId"], session.uuid());
    assert_eq!(textures["profileName"], "Steve");
}

/// account-server / 进服验证 / 对不上
#[test]
fn has_joined_mismatches() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    join(&s, &session.access, session.uuid(), "server-one").expect_empty();
    join(&s, &session.access, session.uuid(), "server-two").expect_empty();
    has_joined(&s, "Steve", "other-server", Some("127.0.0.1")).expect_empty();
    has_joined(&s, "Alex", "server-one", Some("127.0.0.1")).expect_empty();
    has_joined(&s, "steve", "server-one", Some("127.0.0.1")).expect_empty();
    has_joined(&s, "Steve", "server-one", Some("10.0.0.1")).expect_empty();
    // 对的能过，说明上面几次是因为对不上，不是没记下来；不给 ip 就不查 ip。
    s.clock.advance(29);
    has_joined(&s, "Steve", "server-one", None).expect(200);
    // 第二条没被查过，只因为超时才没有。
    s.clock.advance(2);
    has_joined(&s, "Steve", "server-two", Some("127.0.0.1")).expect_empty();
}

/// account-server / 进服验证 / 用别的角色进服
#[test]
fn join_with_another_player() {
    let s = TestServer::new();
    let uid = s.user("a@example.com", Some("Steve"));
    s.add_player(uid, "Alex");
    let session = s.login("Alex");
    assert_eq!(session.uuid(), s.uuid("Alex"));
    join(&s, &session.access, &s.uuid("Steve"), "abc").expect_forbidden(BAD_TOKEN);
    has_joined(&s, "Steve", "abc", None).expect_empty();
    has_joined(&s, "Alex", "abc", None).expect_empty();
    join(&s, "nosuchtoken", session.uuid(), "abc").expect_forbidden(BAD_TOKEN);
}

// ---------------------------------------------------------------- 查档案

/// account-server / 查档案 / 带不带签名
#[test]
fn profile_with_and_without_signature() {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    let id = session.uuid();
    s.upload(Some(&session.access), id, "skin", Some("slim"), &Image::pattern(64, 64, 1).png()).expect_empty();

    let plain = s.profile(id);
    assert_eq!(plain["id"], id);
    assert_eq!(plain["name"], "Steve");
    for name in ["textures", "uploadableTextures"] {
        assert!(property(&plain, name).get("signature").is_none(), "{plain}");
    }
    assert_eq!(property(&plain, "uploadableTextures")["value"], "skin,cape");

    let signed = s.get_api(&format!("sessionserver/session/minecraft/profile/{id}?unsigned=false")).expect(200).json();
    for name in ["textures", "uploadableTextures"] {
        s.assert_signed(&property(&signed, name));
    }

    for profile in [&plain, &signed] {
        let payload = decode_textures(profile);
        assert_eq!(payload["timestamp"], START * 1000);
        assert_eq!(payload["profileId"], id);
        assert_eq!(payload["profileName"], "Steve");
        let textures = &payload["textures"];
        assert_eq!(textures["SKIN"]["metadata"]["model"], "slim");
        let url = string(&textures["SKIN"]["url"]);
        let (_, hash) = url.rsplit_once("/textures/").unwrap_or_else(|| panic!("网址不对：{url}"));
        assert!(is_hex(hash, 64), "{url}");
        assert!(textures.get("CAPE").is_none(), "{textures}");
    }
}

/// account-server / 查档案 / 批量查
#[test]
fn look_up_several_names() {
    let s = TestServer::new();
    let uid = s.user("a@example.com", Some("Steve"));
    s.add_player(uid, "Alex");
    let look_up = |names: &[&str]| s.post("api/profiles/minecraft", json!(names));

    let body = look_up(&["steve", "Nobody", "Alex", "Alex"]).expect(200).json();
    assert_eq!(names(&body), ["Alex", "Steve"]);
    for profile in body.as_array().unwrap() {
        let keys: Vec<_> = profile.as_object().unwrap().keys().collect();
        assert_eq!(keys.len(), 2, "只该有 id 和 name：{profile}");
        assert_eq!(string(&profile["id"]), s.uuid(&string(&profile["name"])));
    }

    // 默认上限是 5 个，正好 5 个可以。
    look_up(&["n1", "n2", "n3", "n4", "n5"]).expect(200);
    look_up(&["n1", "n2", "n3", "n4", "n5", "n6"]).expect_error(403, FORBIDDEN);
    s.set_option("ygg_search_profile_max", "2");
    look_up(&["n1", "n2"]).expect(200);
    look_up(&["n1", "n2", "n3"]).expect_error(403, FORBIDDEN);
}

/// account-server / 查档案 / 没有这个角色
#[test]
fn look_up_unknown_player() {
    let s = TestServer::new();
    let mut random = [0; 16];
    getrandom::fill(&mut random).unwrap();
    let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
    s.get_api(&format!("sessionserver/session/minecraft/profile/{id}")).expect_empty();
    s.get_api("api/users/profiles/minecraft/Nobody").expect_empty();
}

// ---------------------------------------------------------------- 角色 UUID

/// account-server / 角色 UUID / 离线算法
#[test]
fn offline_uuid() {
    const NOTCH: &str = "b50ad385829d3141a2167e7d7539ba7f";
    let s = TestServer::new();
    let uid = s.user("a@example.com", Some("Notch"));
    assert_eq!(s.uuid("Notch"), NOTCH);

    // 改名时按新名字重算。
    let pid = s.add_player(uid, "Steve");
    let steve = s.uuid("Steve");
    s.site().rename_player(pid, "Steve2").unwrap();
    let steve2 = s.uuid("Steve2");
    assert_ne!(steve2, steve);
    s.site().rename_player(pid, "Steve").unwrap();
    assert_eq!(s.uuid("Steve"), steve);
}

/// account-server / 角色 UUID / 随机算法改名不变
#[test]
fn random_uuid_survives_rename() {
    let s = TestServer::new();
    s.set_option("ygg_uuid_algorithm", "v4");
    let uid = s.user("a@example.com", None);
    let pid = s.add_player(uid, "Steve");
    let id = s.uuid("Steve");
    assert!(is_hex(&id, 32), "{id}");
    assert_eq!(id.as_bytes()[12], b'4', "{id}");
    s.site().rename_player(pid, "Steve2").unwrap();
    assert_eq!(s.uuid("Steve2"), id);
    assert_eq!(s.find("Steve"), None);
}

// ---------------------------------------------------------------- 材质上传

/// 建好一个用户、一个角色，已经登录。
fn with_steve() -> (TestServer, Session) {
    let s = TestServer::new();
    s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    (s, session)
}

/// account-server / 材质上传 / 上传再清掉
#[test]
fn upload_then_clear() {
    let (s, session) = with_steve();
    let (token, id) = (Some(session.access.as_str()), session.uuid());
    let skin = Image::pattern(64, 64, 1);
    s.upload(token, id, "skin", Some("slim"), &skin.png()).expect_empty();
    let textures = s.textures(id);
    assert_eq!(textures["SKIN"]["metadata"]["model"], "slim");
    let file = s.get(&string(&textures["SKIN"]["url"])).expect(200).body;
    assert_eq!(Image::decode(&file), skin);

    // 清皮肤不动披风。
    s.upload(token, id, "cape", None, &Image::pattern(64, 32, 2).png()).expect_empty();
    s.clear(token, id, "skin").expect_empty();
    let textures = s.textures(id);
    assert!(textures.get("SKIN").is_none(), "{textures}");
    assert!(textures["CAPE"]["url"].is_string(), "{textures}");
    s.clear(token, id, "cape").expect_empty();
    assert!(s.textures(id).get("CAPE").is_none());
}

/// account-server / 材质上传 / 去掉夹带的数据
#[test]
fn upload_strips_extra_data() {
    let (s, session) = with_steve();
    let (in_chunk, at_end) = ("hidden-in-text-chunk", "hidden-after-the-end");
    let mut png = Image::pattern(64, 64, 1).png_with_text(Some(("Comment", in_chunk)));
    png.extend(at_end.as_bytes());
    assert!(contains(&png, b"tEXt") && contains(&png, in_chunk.as_bytes()), "造的图里没有要藏的文字");

    s.upload(Some(&session.access), session.uuid(), "skin", None, &png).expect_empty();
    let url = s.textures(session.uuid())["SKIN"]["url"].clone();
    let file = s.get(&string(&url)).expect(200).body;
    assert!(!contains(&file, in_chunk.as_bytes()) && !contains(&file, b"tEXt"));
    assert!(!contains(&file, at_end.as_bytes()));
    assert!(file.ends_with(b"IEND\xAE\x42\x60\x82"), "文件末尾有多余的数据");
    assert_eq!(Image::decode(&file), Image::pattern(64, 64, 1));
    assert_eq!(hash_of(&url), sha256_hex(&file));
}

/// account-server / 材质上传 / 尺寸不对
#[test]
fn upload_rejects_bad_sizes() {
    let (s, session) = with_steve();
    let image = |w, h| Image::pattern(w, h, 1).png();
    let cases = [
        ("63x64 的皮肤", "skin", None, image(63, 64)),
        ("细手臂的 64x32 皮肤", "skin", Some("slim"), image(64, 32)),
        ("64x64 的披风", "cape", None, image(64, 64)),
        ("头里写着 60000x60000", "skin", None, png_claiming(60000, 60000)),
        // 比例对、只是太大的，也不能解码。
        ("头里写着 65536x65536", "skin", None, png_claiming(65536, 65536)),
        ("一段文字", "skin", None, b"this is not a png".to_vec()),
    ];
    for (what, kind, model, file) in cases {
        let reply = s.upload(Some(&session.access), session.uuid(), kind, model, &file);
        assert_eq!(reply.status, 400, "{what}：{}", reply.text());
        reply.expect_error(400, ILLEGAL);
    }
    assert_eq!(s.textures(session.uuid()), json!({}));
}

/// account-server / 材质上传 / 22x17 的披风
#[test]
fn small_cape_is_padded() {
    let (s, session) = with_steve();
    let cape = Image::pattern(22, 17, 200);
    s.upload(Some(&session.access), session.uuid(), "cape", None, &cape.png()).expect_empty();
    let url = string(&s.textures(session.uuid())["CAPE"]["url"]);
    let got = Image::decode(&s.get(&url).expect(200).body);
    assert_eq!((got.width, got.height), (64, 32));
    for y in 0..32 {
        for x in 0..64 {
            if x < 22 && y < 17 {
                assert_eq!(got.pixel(x, y), cape.pixel(x, y), "({x}, {y})");
            } else {
                assert_eq!(got.pixel(x, y)[3], 0, "({x}, {y}) 应该是透明的");
            }
        }
    }
}

/// account-server / 材质上传 / 没有权限
#[test]
fn upload_needs_permission() {
    let (s, session) = with_steve();
    s.user("b@example.com", Some("Alex"));
    let other = s.login("b@example.com");
    let alex = other.uuid();
    let png = Image::pattern(64, 64, 1).png();
    s.upload(Some(&other.access), alex, "skin", None, &Image::pattern(64, 64, 2).png()).expect_empty();
    let before = s.textures(alex);
    assert!(before["SKIN"]["url"].is_string());

    for token in [None, Some("nosuchtoken")] {
        s.upload(token, session.uuid(), "skin", None, &png).expect_error(401, "UnauthorizedException");
        s.clear(token, alex, "skin").expect_error(401, "UnauthorizedException");
    }
    s.upload(Some(&session.access), alex, "skin", None, &png).expect_error(403, FORBIDDEN);
    s.clear(Some(&session.access), alex, "skin").expect_error(403, FORBIDDEN);
    s.upload(Some(&session.access), NO_SUCH_UUID, "skin", None, &png).expect_error(404, "NotFoundException");
    assert_eq!(s.textures(alex), before);
    assert_eq!(s.textures(session.uuid()), json!({}));
}

/// account-server / 材质上传 / 没有权限
/// 积分用完了不能上传。
#[test]
fn upload_needs_score() {
    let (s, session) = with_steve();
    let uid = s.user("b@example.com", None);
    // 1000 分，一个角色 100 分：一直加到加不了，积分就是 0。
    let added = (0..20).take_while(|i| s.site().add_player(uid, &format!("Player{i}")).is_ok()).count();
    assert_eq!(added, 10);
    let poor = s.login("Player0");
    let png = Image::pattern(64, 64, 1).png();
    s.upload(Some(&poor.access), poor.uuid(), "skin", None, &png).expect_error(403, FORBIDDEN);
    assert_eq!(s.textures(poor.uuid()), json!({}));
    // 同一张图，有积分的人能传。
    s.upload(Some(&session.access), session.uuid(), "skin", None, &png).expect_empty();
}

// ---------------------------------------------------------------- 签名公钥和玩家证书

/// account-server / 签名公钥和玩家证书 / 公钥一致
#[test]
fn public_keys_match() {
    let s = TestServer::new();
    let expected = pem_body(&s.public_pem(), "PUBLIC KEY");
    let keys = s.get_api("minecraftservices/publickeys").expect(200).json();
    for name in ["profilePropertyKeys", "playerCertificateKeys"] {
        let list = keys[name].as_array().unwrap_or_else(|| panic!("没有 {name}：{keys}"));
        assert_eq!(list.len(), 1, "{keys}");
        assert_eq!(list[0]["publicKey"], expected, "{name}");
    }
}

/// account-server / 签名公钥和玩家证书 / 玩家证书
#[test]
fn player_certificate() {
    let (s, session) = with_steve();
    let fetch = |token: Option<&str>| {
        let bearer = token.map(|t| format!("Bearer {t}"));
        let headers: Vec<_> = bearer.iter().map(|b| ("Authorization", b.as_str())).collect();
        s.http.send("POST", &s.api("minecraftservices/player/certificates"), &headers, Some(b""))
    };
    let cert = fetch(Some(&session.access)).expect(200).json();
    let again = fetch(Some(&session.access)).expect(200).json();
    assert_eq!(cert["keyPair"]["publicKey"], again["keyPair"]["publicKey"]);

    // 头尾照原版 Crypt：写的是 RSA PUBLIC KEY、RSA PRIVATE KEY，里面却是 X.509 和 PKCS#8 的 DER。
    let public_der = decode64(&pem_body(&string(&cert["keyPair"]["publicKey"]), "RSA PUBLIC KEY"));
    let private_der = decode64(&pem_body(&string(&cert["keyPair"]["privateKey"]), "RSA PRIVATE KEY"));
    let public = PublicKey::from_public_key_der(&public_der).expect("公钥解析不了");
    let private = PrivateKey::from_pkcs8_der(&private_der).expect("私钥解析不了");
    assert_eq!(private.to_public_key(), public, "不是一对");
    assert_eq!(public.size(), 256, "玩家的密钥是 2048 位");

    // design.md D7：48 小时过期，36 小时后可以换。
    let expires = parse_instant_ms(&string(&cert["expiresAt"]));
    assert_eq!(expires, (START + 48 * 3600) * 1000);
    assert_eq!(parse_instant_ms(&string(&cert["refreshedAfter"])), (START + 36 * 3600) * 1000);

    let mut payload = from_hex(session.uuid());
    payload.extend(expires.to_be_bytes());
    payload.extend(&public_der);
    let signature = decode64(&string(&cert["publicKeySignatureV2"]));
    let site_key = PublicKey::from_public_key_pem(&s.public_pem()).unwrap();
    site_key.pkcs1v15_verify::<Sha1>(&payload, &signature).expect("证书的签名验不过");

    assert_eq!(fetch(None).status, 401);
    assert_eq!(fetch(Some("nosuchtoken")).status, 401);
}

// ---------------------------------------------------------------- 材质文件和 CustomSkinAPI

/// account-server / 材质文件和 CustomSkinAPI / 材质文件
#[test]
fn texture_files() {
    let (s, session) = with_steve();
    s.upload(Some(&session.access), session.uuid(), "skin", None, &Image::pattern(64, 64, 1).png()).expect_empty();
    let url = string(&s.textures(session.uuid())["SKIN"]["url"]);
    let reply = s.get(&url).expect(200);
    assert_eq!(reply.header("content-type"), Some("image/png"));
    let cache = reply.header("cache-control").expect("没有 Cache-Control");
    let max_age = cache.split(',').find_map(|p| p.trim().strip_prefix("max-age=")).and_then(|n| n.parse::<i64>().ok());
    assert!(max_age.is_some_and(|n| n >= DAY), "不是长期缓存：{cache}");

    let etag = reply.header("etag").expect("没有 ETag");
    let cached = s.http.send("GET", &url, &[("If-None-Match", etag)], None).expect(304);
    assert!(cached.body.is_empty());

    let hash = hash_of(&json!(url));
    assert_eq!(s.get_page(&format!("csl/textures/{hash}")).expect(200).body, reply.body);
    s.get_page(&format!("textures/{}", "0".repeat(64))).expect(404);
    assert!(s.dir.path().join("data.redb").is_file(), "数据库不叫这个名字，下面一条就白测了");
    s.get_page("textures/..%2Fdata.redb").expect(404);
    s.get_page("csl/textures/..%2Fdata.redb").expect(404);
}

/// account-server / 材质文件和 CustomSkinAPI / CustomSkinAPI
#[test]
fn custom_skin_api() {
    let s = TestServer::new();
    let uid = s.user("a@example.com", Some("Steve"));
    let session = s.login("a@example.com");
    let (token, id) = (Some(session.access.as_str()), session.uuid());
    s.upload(token, id, "skin", Some(""), &Image::pattern(64, 64, 1).png()).expect_empty();
    let textures = s.textures(id);
    assert_ne!(textures["SKIN"]["metadata"]["model"], "slim");
    let skin = hash_of(&textures["SKIN"]["url"]);

    let expected = json!({"username": "Steve", "skins": {"default": skin}, "cape": null});
    for path in ["csl/Steve.json", "Steve.json"] {
        let body = s.get_page(path).expect(200).json();
        for key in ["username", "skins", "cape"] {
            assert_eq!(body.get(key), expected.get(key), "{path}：{body}");
        }
    }

    // 细手臂的键是 slim；有披风时给哈希。
    s.upload(token, id, "skin", Some("slim"), &Image::pattern(64, 64, 2).png()).expect_empty();
    s.upload(token, id, "cape", None, &Image::pattern(64, 32, 3).png()).expect_empty();
    let textures = s.textures(id);
    let body = s.get_page("csl/Steve.json").expect(200).json();
    assert_eq!(body["skins"], json!({"slim": hash_of(&textures["SKIN"]["url"])}));
    assert_eq!(body["cape"], hash_of(&textures["CAPE"]["url"]));

    s.site().set_permission(uid, Permission::Banned).unwrap();
    for path in ["csl/Steve.json", "Steve.json"] {
        s.get_page(path).expect(403);
    }
    for path in ["csl/Nobody.json", "Nobody.json"] {
        s.get_page(path).expect(404);
    }
}

/// account-server / 材质文件和 CustomSkinAPI / 材质文件
/// `/raw/<编号>` 看站点设置允不允许下载。
#[test]
fn raw_texture_needs_the_option() {
    let (s, session) = with_steve();
    s.upload(Some(&session.access), session.uuid(), "skin", None, &Image::pattern(64, 64, 1).png()).expect_empty();
    let file = s.get(&string(&s.textures(session.uuid())["SKIN"]["url"])).expect(200).body;
    s.set_option("allow_downloading_texture", "true");
    // 编号从几开始规格没写，在前几个里找。
    let tid = (0..10).find(|tid| s.get_page(&format!("raw/{tid}")).status == 200).expect("哪个编号都下载不了");
    let reply = s.get_page(&format!("raw/{tid}"));
    assert_eq!(reply.header("content-type"), Some("image/png"));
    assert_eq!(reply.body, file);
    s.set_option("allow_downloading_texture", "false");
    s.get_page(&format!("raw/{tid}")).expect(403);
}

// ---------------------------------------------------------------- 命令行建账号

/// 跑 `account_server register`，密码从标准输入给。
fn register(dir: &TestDir, email: &str, player: &str, password: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_account_server"))
        .arg("register")
        .arg(dir.path())
        .args([email, player])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("程序起不来");
    // 程序可能没读密码就退出了，写不进去不算错。
    let _ = child.stdin.take().unwrap().write_all(format!("{password}\n").as_bytes());
    child.wait_with_output().expect("等程序结束")
}

/// 断言退出码是 1，而且说了原因。
#[track_caller]
fn assert_refused(output: &Output) {
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let said = [&output.stdout[..], &output.stderr[..]].concat();
    assert!(!String::from_utf8_lossy(&said).trim().is_empty(), "没有打印原因");
}

/// account-server / 命令行建账号 / 建账号再登录
#[test]
fn register_then_login() {
    let dir = TestDir::with_key();
    let output = register(&dir, "a@example.com", "Steve", PASSWORD);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(printed.bytes().any(|b| b.is_ascii_digit()), "没有打印用户编号：{printed}");

    let s = TestServer::in_dir(dir);
    assert_eq!(s.login("a@example.com").selected.expect("没有绑角色").1, "Steve");
}

/// account-server / 命令行建账号 / 名字被占用
#[test]
fn register_taken_name() {
    let dir = TestDir::with_key();
    assert_eq!(register(&dir, "a@example.com", "Steve", PASSWORD).status.code(), Some(0));
    assert_refused(&register(&dir, "b@example.com", "steve", PASSWORD));
    let s = TestServer::in_dir(dir);
    s.try_login("b@example.com", PASSWORD).expect_forbidden(BAD_CREDENTIALS);
}

/// account-server / 命令行建账号 / 名字被占用
/// 别的几种拒绝：邮箱被占用、密码太短、角色名不合规则，都什么也不建。
#[test]
fn register_refusals_create_nothing() {
    let dir = TestDir::with_key();
    assert_eq!(register(&dir, "a@example.com", "Steve", PASSWORD).status.code(), Some(0));
    assert_refused(&register(&dir, "A@example.com", "Alex", PASSWORD));
    assert_refused(&register(&dir, "b@example.com", "Alex", "1234567"));
    assert_refused(&register(&dir, "b@example.com", "bad name!", PASSWORD));

    let s = TestServer::in_dir(dir);
    assert_eq!(s.find("Alex"), None);
    // 邮箱和角色名都还空着，8 个字符的密码可以。
    let dir = s.into_dir();
    let output = register(&dir, "b@example.com", "Alex", "12345678");
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}
