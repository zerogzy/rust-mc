//! 能力 `account-oauth` 的场景测试，应用用的那一半：权限范围、`/api` 下的接口、次数限制。
//! 路由照 blessing-skin-server 的 `routes/api.php`，请求字段和响应同网页接口。
//! 每条起一个真的服务器，令牌走一遍真的授权拿到，时间都用手动时钟拨，不真的等。

mod common;
#[path = "common/web.rs"]
mod web;

use std::collections::BTreeMap;

use account_server::Permission;
use common::*;
use serde_json::{Value, json};
use web::*;

/// `/api` 和 `/oauth/token` 合起来，每个地址每分钟能请求多少次。
const LIMIT: usize = 60;
/// 令牌的有效期：一年。时钟从 2026-12-26 走到 2027-12-26，中间没有闰日。
const YEAR: i64 = 365 * DAY;
/// 应用登记的回调地址，不会真的去连。
const REDIRECT: &str = "https://app.example.com/callback";
const ADMIN: &str = "admin@example.com";
const TARGET: &str = "target@example.com";
const NEW_PASSWORD: &str = "changed-pass-1";

/// 全部权限范围，`Closet.ReadWrite` 用正确的拼法。
const ALL_SCOPES: [&str; 15] = [
    "User.Read",
    "Notification.Read",
    "Notification.ReadWrite",
    "Player.Read",
    "Player.ReadWrite",
    "Closet.Read",
    "Closet.ReadWrite",
    "UsersManagement.Read",
    "UsersManagement.ReadWrite",
    "PlayersManagement.Read",
    "PlayersManagement.ReadWrite",
    "ClosetManagement.Read",
    "ClosetManagement.ReadWrite",
    "ReportsManagement.Read",
    "ReportsManagement.ReadWrite",
];

// ---------------------------------------------------------------- 拿令牌

/// 表单和查询串里的值：字母和数字以外的字节全部写成 `%XX`。
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// 查询串里的值解回来。
#[track_caller]
fn decode(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        out.push(match b {
            b'+' => b' ',
            b'%' => {
                let digits = [bytes.next().expect("% 后面不够"), bytes.next().expect("% 后面不够")];
                u8::from_str_radix(std::str::from_utf8(&digits).unwrap(), 16).expect("% 后面不是十六进制")
            }
            other => other,
        });
    }
    String::from_utf8(out).expect("不是 UTF-8")
}

/// 编号是数还是字符串规格没写，都换成文字。
#[track_caller]
fn plain(id: &Value) -> String {
    assert!(id.is_string() || id.is_number(), "没有编号：{id}");
    id.as_str().map_or_else(|| id.to_string(), str::to_owned)
}

/// `browser` 登录的用户新建一个应用，给它授权 `scopes`，换到访问令牌。`scopes` 空着就不带 `scope`。
/// 换令牌算一次次数。
#[track_caller]
fn token(s: &impl WebHost, browser: &Browser, scopes: &[&str]) -> String {
    let reply = browser.post("/oauth/clients", json!({"name": "rmc-test-app", "redirect": REDIRECT}));
    assert!(matches!(reply.status, 200 | 201), "建应用回 {}：{}", reply.status, reply.text());
    let client = reply.json();
    let (id, secret) = (plain(&client["id"]), string(&client["secret"]));

    let mut form = format!(
        "response_type=code&client_id={}&redirect_uri={}&state=rmc-test-state",
        encode(&id),
        encode(REDIRECT)
    );
    if !scopes.is_empty() {
        form += &format!("&scope={}", encode(&scopes.join(" ")));
    }
    let csrf = browser.token();
    let headers = [
        ("Accept", "text/html,application/xhtml+xml"),
        ("Content-Type", "application/x-www-form-urlencoded"),
        ("X-CSRF-TOKEN", csrf.as_str()),
    ];
    let reply = browser.send("POST", "/oauth/authorize", &headers, Some(form.as_bytes())).expect(303);
    let to = reply.header("location").expect("同意以后没有 Location");
    let query = to.strip_prefix(REDIRECT).and_then(|rest| rest.strip_prefix('?'));
    let query = query.unwrap_or_else(|| panic!("没有转到回调地址：{to}"));
    let code = query.split('&').find_map(|pair| pair.strip_prefix("code="));
    let code = decode(code.unwrap_or_else(|| panic!("回调地址里没有 code：{to}")));

    let body = json!({
        "grant_type": "authorization_code",
        "client_id": id,
        "client_secret": secret,
        "redirect_uri": REDIRECT,
        "code": code,
    });
    string(&s.browser().post_without_token("/oauth/token", body).expect(200).json()["access_token"])
}

/// 过一分钟，次数从头算。
fn next_minute(s: &TestServer) {
    s.clock.advance(60);
}

/// 拿着令牌的第三方应用：没有会话 cookie，也不带防跨站令牌。
struct App(Browser);

impl App {
    /// 用 `browser` 登录的用户的授权。
    #[track_caller]
    fn new(s: &impl WebHost, browser: &Browser, scopes: &[&str]) -> App {
        App::with(s, &token(s, browser, scopes))
    }

    fn with(s: &impl WebHost, token: &str) -> App {
        App(s.browser().with_header("Authorization", &format!("Bearer {token}")))
    }

    /// `body` 是 `null` 就不带请求体。
    #[track_caller]
    fn call(&self, method: &str, path: &str, body: Value) -> WebReply {
        call(&self.0, method, path, body)
    }

    #[track_caller]
    fn get(&self, path: &str) -> WebReply {
        self.call("GET", path, Value::Null)
    }

    #[track_caller]
    fn post(&self, path: &str, body: Value) -> WebReply {
        self.call("POST", path, body)
    }

    #[track_caller]
    fn put(&self, path: &str, body: Value) -> WebReply {
        self.call("PUT", path, body)
    }

    #[track_caller]
    fn delete(&self, path: &str, body: Value) -> WebReply {
        self.call("DELETE", path, body)
    }
}

/// 发请求，不带防跨站令牌。`body` 是 `null` 就不带请求体。
#[track_caller]
fn call(browser: &Browser, method: &str, path: &str, body: Value) -> WebReply {
    if body.is_null() { browser.send(method, path, &[], None) } else { browser.send_json(method, path, &[], body) }
}

/// 断言是"权限范围不够"：HTTP 200，`code` 是 403，有 `message`（design D6）。
#[track_caller]
fn assert_out_of_scope(reply: WebReply, what: &str) {
    assert_eq!(reply.status, 200, "{what}：{}", reply.text());
    let body = reply.json();
    assert_eq!(body["code"], 403, "{what}：{body}");
    assert!(body["message"].as_str().is_some_and(|m| !m.is_empty()), "{what} 没有 message：{body}");
}

// ---------------------------------------------------------------- 数据

#[track_caller]
fn number(value: &Value) -> u64 {
    value.as_u64().unwrap_or_else(|| panic!("应该是非负整数：{value}"))
}

/// 数组里 `field` 等于 `value` 的那一行，没有就是 `None`。
#[track_caller]
fn find_row(list: &Value, field: &str, value: impl Into<Value>) -> Option<Value> {
    let value = value.into();
    let rows = list.as_array().unwrap_or_else(|| panic!("应该是数组：{list}"));
    rows.iter().find(|row| row[field] == value).cloned()
}

#[track_caller]
fn row(list: &Value, field: &str, value: impl Into<Value>) -> Value {
    find_row(list, field, value).unwrap_or_else(|| panic!("没有要找的那一行（按 {field}）：{list}"))
}

/// 用网页上传一张材质，返回编号。`seed` 不同图就不同。
#[track_caller]
fn upload(browser: &Browser, name: &str, kind: &str, public: bool, seed: u8) -> u64 {
    const BOUNDARY: &str = "rmc-test-boundary-oauth-api";
    let mut body = Vec::new();
    for (field, value) in [("name", name), ("type", kind), ("public", if public { "1" } else { "0" })] {
        body.extend(
            format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    }
    body.extend(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.png\"\r\n\
             Content-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    let height = if kind == "cape" { 32 } else { 64 };
    body.extend(Image::pattern(64, height, seed).png());
    body.extend(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let csrf = browser.token();
    let content_type = format!("multipart/form-data; boundary={BOUNDARY}");
    let headers = [("X-CSRF-TOKEN", csrf.as_str()), ("Content-Type", content_type.as_str())];
    number(&browser.send("POST", "/texture", &headers, Some(&body)).ok()["data"]["tid"])
}

/// 一条路由，编号都换成真的，请求体是能成功的那种。
struct Route {
    method: &'static str,
    path: String,
    /// 有其中一个就能用。
    accepts: &'static [&'static str],
    body: Value,
}

/// 一个管理员、一个普通用户，各有角色、材质、没读的通知，还有一条没处理的举报。
/// 每条路由要是真的做了，[`World::snapshot`] 都会变（除了改密码，另外查）。
struct World {
    s: TestServer,
    admin_uid: u64,
    admin: Browser,
    /// 管理员的角色 Boss。
    admin_player: u64,
    target_uid: u64,
    target: Browser,
    /// 普通用户的角色 Steve。
    target_player: u64,
    /// 管理员衣柜里的皮肤，没有穿。
    own: u64,
    /// 普通用户传的皮肤，管理员没有收藏，被举报了。
    other: u64,
    report: u64,
    /// 管理员没读的通知。
    notice: String,
}

impl World {
    #[track_caller]
    fn new() -> World {
        let s = installed();
        for name in ["score_per_storage", "private_score_per_storage", "score_per_closet_item"] {
            s.set_option(name, "0");
        }
        let (admin_uid, admin) = s.admin_user(ADMIN);
        let (target_uid, target) = s.normal_user(TARGET, None);
        let (_, reporter) = s.normal_user("reporter@example.com", None);
        let admin_player = s.add_player(admin_uid, "Boss");
        let target_player = s.add_player(target_uid, "Steve");
        let own = upload(&admin, "own", "steve", true, 1);
        let worn = upload(&admin, "worn", "steve", true, 2);
        let other = upload(&target, "other", "steve", true, 3);
        admin.put(&format!("/user/player/{admin_player}/textures"), json!({"skin": worn})).ok();
        reporter.post("/skinlib/report", json!({"tid": other, "reason": "bad picture"})).ok();
        let reports = admin.get("/admin/reports/list").expect(200).json();
        let report = number(&row(&reports["data"], "tid", other)["id"]);
        let message = json!({"receiver": "all", "title": "first notice", "content": "**hello**"});
        admin.post("/admin/notifications/send", message).ok();
        let notices = admin.get("/user/notifications").expect(200).json();
        let notice = plain(&row(&notices, "title", "first notice")["id"]);
        World { s, admin_uid, admin, admin_player, target_uid, target, target_player, own, other, report, notice }
    }

    /// `routes/api.php` 里除了 `/api` 本身的全部路由，令牌算管理员的。
    fn routes(&self) -> Vec<Route> {
        const PLAYER_WRITE: &[&str] = &["Player.ReadWrite"];
        const CLOSET_WRITE: &[&str] = &["Closet.ReadWrite"];
        const USERS_WRITE: &[&str] = &["UsersManagement.ReadWrite"];
        const PLAYERS_WRITE: &[&str] = &["PlayersManagement.ReadWrite"];
        const CLOSETS_WRITE: &[&str] = &["ClosetManagement.ReadWrite"];
        let (own, other) = (self.own, self.other);
        let mine = format!("/api/players/{}", self.admin_player);
        let user = format!("/api/admin/users/{}", self.target_uid);
        let player = format!("/api/admin/players/{}", self.target_player);
        let closet = format!("/api/admin/closet/{}", self.target_uid);
        let notice = format!("/api/user/notifications/{}", self.notice);
        let message = json!({"receiver": "all", "title": "second notice", "content": "x"});
        let route = |method: &'static str, path: &str, accepts: &'static [&'static str], body: Value| Route {
            method,
            path: path.to_owned(),
            accepts,
            body,
        };
        vec![
            route("GET", "/api/user", &["User.Read"], Value::Null),
            // `Notification.ReadWrite` 不能读，只能发。
            route("GET", "/api/user/notifications", &["Notification.Read"], Value::Null),
            route("POST", &notice, &["Notification.Read"], json!({})),
            route("GET", "/api/players", &["Player.Read", "Player.ReadWrite"], Value::Null),
            route("POST", "/api/players", PLAYER_WRITE, json!({"name": "Alex"})),
            route("DELETE", &mine, PLAYER_WRITE, json!({})),
            route("PUT", &format!("{mine}/name"), PLAYER_WRITE, json!({"name": "Renamed"})),
            route("PUT", &format!("{mine}/textures"), PLAYER_WRITE, json!({"skin": own})),
            route("DELETE", &format!("{mine}/textures"), PLAYER_WRITE, json!({"type": ["skin"]})),
            route("GET", "/api/closet", &["Closet.Read", "Closet.ReadWrite"], Value::Null),
            route("POST", "/api/closet", CLOSET_WRITE, json!({"tid": other, "name": "collected"})),
            route("PUT", &format!("/api/closet/{own}"), CLOSET_WRITE, json!({"name": "renamed"})),
            route("DELETE", &format!("/api/closet/{own}"), CLOSET_WRITE, json!({})),
            route("GET", "/api/admin/users", &["UsersManagement.Read", "UsersManagement.ReadWrite"], Value::Null),
            route("PUT", &format!("{user}/email"), USERS_WRITE, json!({"email": "new@example.com"})),
            route("PUT", &format!("{user}/verification"), USERS_WRITE, json!({})),
            route("PUT", &format!("{user}/nickname"), USERS_WRITE, json!({"nickname": "changed"})),
            route("PUT", &format!("{user}/password"), USERS_WRITE, json!({"password": NEW_PASSWORD})),
            route("PUT", &format!("{user}/score"), USERS_WRITE, json!({"score": 4321})),
            route("PUT", &format!("{user}/permission"), USERS_WRITE, json!({"permission": -1})),
            route("DELETE", &user, USERS_WRITE, json!({})),
            route(
                "GET",
                "/api/admin/players",
                &["PlayersManagement.Read", "PlayersManagement.ReadWrite"],
                Value::Null,
            ),
            route("PUT", &format!("{player}/name"), PLAYERS_WRITE, json!({"player_name": "Renamed"})),
            route("PUT", &format!("{player}/owner"), PLAYERS_WRITE, json!({"uid": self.admin_uid})),
            route("PUT", &format!("{player}/textures"), PLAYERS_WRITE, json!({"tid": own, "type": "skin"})),
            route("DELETE", &player, PLAYERS_WRITE, json!({})),
            route("GET", &closet, &["ClosetManagement.Read", "ClosetManagement.ReadWrite"], Value::Null),
            route("POST", &closet, CLOSETS_WRITE, json!({"tid": own})),
            route("DELETE", &closet, CLOSETS_WRITE, json!({"tid": other})),
            route("GET", "/api/admin/reports", &["ReportsManagement.Read", "ReportsManagement.ReadWrite"], Value::Null),
            route(
                "PUT",
                &format!("/api/admin/reports/{}", self.report),
                &["ReportsManagement.ReadWrite"],
                json!({"action": "reject"}),
            ),
            route("POST", "/api/admin/notifications", &["Notification.ReadWrite"], message),
        ]
    }

    /// 从网页接口看到的全部数据，不占 `/api` 的次数。
    #[track_caller]
    fn snapshot(&self) -> Value {
        let get = |browser: &Browser, path: &str| browser.get(path).expect(200).json();
        json!({
            "users": get(&self.admin, "/admin/users/list"),
            "players": get(&self.admin, "/admin/players/list"),
            "reports": get(&self.admin, "/admin/reports/list"),
            "admin closet": get(&self.admin, "/user/closet/list"),
            "admin notices": get(&self.admin, "/user/notifications"),
            "target closet": get(&self.target, "/user/closet/list"),
            "target notices": get(&self.target, "/user/notifications"),
        })
    }

    /// 断言和 `before` 比什么都没改，密码也没有。
    #[track_caller]
    fn assert_untouched(&self, before: &Value) {
        assert_eq!(&self.snapshot(), before);
        assert!(self.s.can_log_in(TARGET, PASSWORD), "密码变了");
    }
}

// ---------------------------------------------------------------- 权限范围

/// account-oauth / 权限范围 / 权限不够
#[test]
fn read_scope_cannot_add_players() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::new(&s, &browser, &["Player.Read"]);
    assert_out_of_scope(app.post("/api/players", json!({"name": "Steve"})), "建角色");
    assert_eq!(app.get("/api/players").expect(200).json(), json!([]));
    assert!(s.find("Steve").is_none(), "角色建出来了");
}

/// account-oauth / 权限范围 / 权限不够
/// `routes/api.php` 的每一条：令牌有别的全部权限范围，唯独没有这条要的，都回 `code` 403，什么都没改。
#[test]
fn every_route_checks_its_scope() {
    let w = World::new();
    let before = w.snapshot();
    let mut groups: BTreeMap<&[&str], Vec<Route>> = BTreeMap::new();
    for route in w.routes() {
        groups.entry(route.accepts).or_default().push(route);
    }
    for (accepts, routes) in groups {
        next_minute(&w.s);
        let others: Vec<&str> = ALL_SCOPES.into_iter().filter(|scope| !accepts.contains(scope)).collect();
        assert_eq!(others.len(), ALL_SCOPES.len() - accepts.len(), "{accepts:?} 里有写错的名字");
        let app = App::new(&w.s, &w.admin, &others);
        for route in routes {
            let what = format!("{} {}", route.method, route.path);
            assert_out_of_scope(app.call(route.method, &route.path, route.body), &what);
        }
        assert_eq!(w.snapshot(), before, "缺 {accepts:?} 却改了东西");
    }
    w.assert_untouched(&before);
}

/// account-oauth / 权限范围 / 只读和读写的范围都能读（design D5、D6，没有单独的场景）
/// 令牌只有这一个范围。
#[test]
fn read_and_write_scopes_can_both_read() {
    let w = World::new();
    let closet = format!("/api/admin/closet/{}", w.target_uid);
    // 路径、权限范围的前半截、是不是分页、按哪个字段找、应该有的编号。
    let lists = [
        ("/api/players", "Player", false, "pid", w.admin_player),
        ("/api/closet", "Closet", true, "tid", w.own),
        ("/api/admin/users", "UsersManagement", true, "uid", w.target_uid),
        ("/api/admin/players", "PlayersManagement", true, "pid", w.target_player),
        (closet.as_str(), "ClosetManagement", false, "tid", w.other),
        ("/api/admin/reports", "ReportsManagement", true, "id", w.report),
    ];
    for (path, scope, paged, field, id) in lists {
        for access in ["Read", "ReadWrite"] {
            let scope = format!("{scope}.{access}");
            let body = App::new(&w.s, &w.admin, &[&scope]).get(path).expect(200).json();
            let list = if paged { &body["data"] } else { &body };
            assert!(find_row(list, field, id).is_some(), "{scope} 取 {path} 没有 {field} {id}：{body}");
        }
    }
}

/// account-oauth / 权限范围 / 没写时是 `User.Read`（需求正文，没有单独的场景）
#[test]
fn default_scope_is_user_read() {
    let s = installed();
    let (uid, browser) = s.normal_user("a@example.com", None);
    let app = App::new(&s, &browser, &[]);
    assert_eq!(app.get("/api/user").expect(200).json()["uid"], uid);
    for path in ["/api/user/notifications", "/api/players", "/api/closet"] {
        assert_out_of_scope(app.get(path), path);
    }
}

/// account-oauth / 权限范围 / 原版拼错的 `Closet.ReadWrtie`（需求正文和 design D5，没有单独的场景）
#[test]
fn misspelled_closet_scope_works() {
    let w = World::new();
    let app = App::new(&w.s, &w.admin, &["Closet.ReadWrtie"]);
    app.post("/api/closet", json!({"tid": w.other, "name": "collected"})).ok();
    let list = app.get("/api/closet").expect(200).json();
    assert_eq!(row(&list["data"], "tid", w.other)["pivot"]["item_name"], "collected");
    // 只当成衣柜的，不多给。
    assert_out_of_scope(app.get("/api/players"), "取角色");
}

/// account-oauth / 权限范围 / 不是管理员
/// 普通用户的令牌带着全部权限范围，管理员接口一条都用不了，什么都没改。
#[test]
fn normal_user_cannot_use_admin_routes() {
    let w = World::new();
    App::new(&w.s, &w.target, &["UsersManagement.ReadWrite"]).get("/api/admin/users").expect(403);

    let before = w.snapshot();
    let app = App::new(&w.s, &w.target, &ALL_SCOPES);
    let mut tried = 0;
    for route in w.routes().into_iter().filter(|route| route.path.starts_with("/api/admin/")) {
        let reply = app.call(route.method, &route.path, route.body);
        assert_eq!(reply.status, 403, "{} {}：{}", route.method, route.path, reply.text());
        tried += 1;
    }
    assert_eq!(tried, 19, "管理员接口的条数不对");
    w.assert_untouched(&before);
    // 先查管理员，再查权限范围（design D6）：范围也不够的，状态码还是 403。
    App::new(&w.s, &w.target, &["User.Read"]).get("/api/admin/users").expect(403);
}

/// account-oauth / 权限范围 / 不是管理员
/// 看的是用户现在的权限，不是授权的时候的。
#[test]
fn demoted_admin_loses_admin_routes() {
    let w = World::new();
    let app = App::new(&w.s, &w.admin, &["User.Read", "UsersManagement.Read"]);
    app.get("/api/admin/users").expect(200);
    w.s.site().set_permission(w.admin_uid, Permission::Normal).expect("降成普通用户");
    app.get("/api/admin/users").expect(403);
    assert_eq!(app.get("/api/user").expect(200).json()["uid"], w.admin_uid);
    w.s.site().set_permission(w.admin_uid, Permission::Admin).expect("升回管理员");
    app.get("/api/admin/users").expect(200);
}

// ---------------------------------------------------------------- 应用用的接口：认人

/// account-oauth / 应用用的接口 / `GET /api`（design D6，没有单独的场景）
/// 不要令牌；原版是 `Route::any`，POST 也一样。
#[test]
fn api_root() {
    let s = installed();
    s.set_option("site_name", "测试皮肤站");
    let browser = s.browser();
    let body = browser.get("/api").expect(200).json();
    assert_eq!(body, json!({"blessing_skin": "6.0.2", "spec": 0, "copyright": "", "site_name": "测试皮肤站"}));
    assert_eq!(call(&browser, "POST", "/api", json!({})).expect(200).json(), body);
}

/// account-oauth / 应用用的接口 / 没有令牌（需求正文，没有单独的场景）
/// 每一条都回 401 和 JSON，像浏览器那样要 HTML 时也不跳去登录页。
#[test]
fn every_route_needs_a_token() {
    let w = World::new();
    let before = w.snapshot();
    let nobody = w.s.browser();
    let routes = w.routes();
    assert_eq!(routes.len(), 32, "routes/api.php 除了 /api 有 32 条");
    for route in routes {
        let reply = call(&nobody, route.method, &route.path, route.body);
        assert_eq!(reply.status, 401, "{} {}：{}", route.method, route.path, reply.text());
        assert!(reply.json().is_object(), "{}", reply.text());
    }
    assert!(nobody.page("/api/user").expect(401).json().is_object());
    w.assert_untouched(&before);
}

/// account-oauth / 应用用的接口 / 令牌不对（需求正文，没有单独的场景）
/// 乱写的、没写 `Bearer` 的、游戏登录的令牌都不行；反过来，应用的令牌也不能当游戏的用。
#[test]
fn only_oauth_bearer_tokens_count() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", Some("Steve"));
    let token = token(&s, &browser, &["User.Read"]);
    App::with(&s, &token).get("/api/user").expect(200);
    let game = s.login("a@example.com").access;
    for value in ["Bearer nonsense", &format!("Basic {token}"), &token, &format!("Bearer {game}")] {
        let reply = s.browser().with_header("Authorization", value).get("/api/user");
        assert_eq!(reply.status, 401, "Authorization: {value}");
    }
    s.assert_invalid(&token);
}

/// account-oauth / 应用用的接口 / 会话 cookie 不能代替令牌（需求正文"不要会话"，没有单独的场景）
/// 反过来，令牌也不能进网页接口，用了令牌也不会得到会话。
#[test]
fn sessions_and_tokens_do_not_mix() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    browser.get("/user/player/list").expect(200);
    browser.get("/api/user").expect(401);
    // 这个带着防跨站令牌。
    browser.post("/api/players", json!({"name": "Steve"})).expect(401);
    assert!(s.find("Steve").is_none(), "靠会话建出了角色");

    let app = App::new(&s, &browser, &ALL_SCOPES);
    app.get("/api/user").expect(200);
    assert_eq!(app.0.session(), None, "/api 不该给会话 cookie");
    app.get("/user/player/list").expect(401);
}

/// account-oauth / 应用用的接口 / 令牌过期（需求正文，期限在 design D4，没有单独的场景）
#[test]
fn token_expires_after_a_year() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::new(&s, &browser, &["User.Read"]);
    s.clock.advance(YEAR - 60);
    app.get("/api/user").expect(200);
    s.clock.advance(120);
    app.get("/api/user").expect(401);
}

/// account-oauth / 应用用的接口 / 封禁以后
/// 令牌还在，解封后又能用（design D4）；封禁比权限范围先查（design D6）。
#[test]
fn banned_user_is_refused() {
    let s = installed();
    let (uid, browser) = s.normal_user("a@example.com", None);
    let app = App::new(&s, &browser, &["User.Read"]);
    app.get("/api/user").expect(200);
    s.site().set_permission(uid, Permission::Banned).expect("封禁");
    let text = app.get("/api/user").expect(403).text();
    assert!(!text.contains("a@example.com"), "还是给了资料：{text}");
    app.get("/api/players").expect(403);
    s.site().set_permission(uid, Permission::Normal).expect("解封");
    app.get("/api/user").expect(200);
}

// ---------------------------------------------------------------- 应用用的接口：用户自己的

/// account-oauth / 应用用的接口 / 取自己的资料
#[test]
fn own_profile() {
    let s = installed();
    let (uid, browser) = s.normal_user("a@example.com", None);
    let score = browser.get("/user/score-info").expect(200).json()["user"]["score"].clone();
    assert!(score.is_i64(), "网页接口里没有积分");
    let body = App::new(&s, &browser, &["User.Read"]).get("/api/user").expect(200).json();
    assert_eq!(body["uid"], uid, "{body}");
    assert_eq!(body["email"], "a@example.com", "{body}");
    assert_eq!(body["nickname"], "tester", "{body}");
    assert_eq!(body["score"], score, "{body}");
    for secret in ["password", "ip", "remember_token", "verification_token"] {
        assert!(body.get(secret).is_none(), "不该有 {secret}：{body}");
    }
    assert!(!body.to_string().contains("argon2"), "资料里有密码：{body}");
}

/// account-oauth / 应用用的接口 / 列出通知、读通知（没有单独的场景）
#[test]
fn notifications() {
    let w = World::new();
    let app = App::new(&w.s, &w.admin, &["Notification.Read"]);
    let list = app.get("/api/user/notifications").expect(200).json();
    assert_eq!(list.as_array().map(Vec::len), Some(1), "{list}");
    assert_eq!(plain(&row(&list, "title", "first notice")["id"]), w.notice);

    let body = app.post(&format!("/api/user/notifications/{}", w.notice), json!({})).expect(200).json();
    assert_eq!(body["title"], "first notice", "{body}");
    assert!(string(&body["content"]).contains("<strong>hello</strong>"), "{body}");
    assert!(body["time"].is_string(), "{body}");
    assert_eq!(app.get("/api/user/notifications").expect(200).json(), json!([]), "读过的还在");
}

/// account-oauth / 应用用的接口 / 管理角色
#[test]
fn manage_players() {
    let s = installed();
    let (uid, browser) = s.normal_user("a@example.com", None);
    let app = App::new(&s, &browser, &["Player.ReadWrite"]);
    let list = || app.get("/api/players").expect(200).json();
    assert_eq!(list(), json!([]));

    app.post("/api/players", json!({})).invalid("name");
    let body = app.post("/api/players", json!({"name": "Steve"})).ok();
    let steve = row(&list(), "name", "Steve");
    assert_eq!(steve["uid"], uid, "{steve}");
    assert_eq!(steve["pid"], body["data"]["pid"], "{body}");
    let path = format!("/api/players/{}", number(&steve["pid"]));

    app.put(&format!("{path}/name"), json!({"name": "Alex"})).ok();
    assert_eq!(row(&list(), "pid", steve["pid"].clone())["name"], "Alex");
    assert!(s.find("Alex").is_some() && s.find("Steve").is_none(), "游戏里的名字没跟着改");

    app.delete(&path, json!({})).ok();
    assert_eq!(list(), json!([]));
    assert!(s.find("Alex").is_none(), "删掉的角色还查得到");
}

/// account-oauth / 应用用的接口 / 管理角色
/// 设材质、清材质；别人的角色和网页上一样动不了。
#[test]
fn player_textures() {
    let w = World::new();
    let app = App::new(&w.s, &w.admin, &["Player.ReadWrite"]);
    let cape = upload(&w.admin, "cape", "cape", true, 4);
    let path = format!("/api/players/{}/textures", w.admin_player);
    let wearing = || {
        let player = row(&app.get("/api/players").expect(200).json(), "pid", w.admin_player);
        (number(&player["tid_skin"]), number(&player["tid_cape"]))
    };
    app.put(&path, json!({"skin": w.own, "cape": cape})).ok();
    assert_eq!(wearing(), (w.own, cape));
    app.delete(&path, json!({"type": ["skin"]})).ok();
    assert_eq!(wearing(), (0, cape));

    let before = w.snapshot();
    let others = format!("/api/players/{}", w.target_player);
    app.put(&format!("{others}/textures"), json!({"skin": w.own})).expect(403);
    app.put(&format!("{others}/name"), json!({"name": "Stolen"})).expect(403);
    app.delete(&others, json!({})).expect(403);
    assert_eq!(w.snapshot(), before, "动了别人的角色");
}

/// account-oauth / 应用用的接口 / 管理衣柜（没有单独的场景）
#[test]
fn manage_closet() {
    let w = World::new();
    let app = App::new(&w.s, &w.admin, &["Closet.ReadWrite"]);
    let item = || find_row(&app.get("/api/closet").expect(200).json()["data"], "tid", w.other);
    assert_eq!(item(), None);
    app.post("/api/closet", json!({"tid": w.other, "name": "collected"})).ok();
    assert_eq!(item().expect("没收藏进去")["pivot"]["item_name"], "collected");
    app.post("/api/closet", json!({"tid": w.other, "name": "again"})).refused();

    let path = format!("/api/closet/{}", w.other);
    app.put(&path, json!({"name": "Winter Coat"})).ok();
    assert_eq!(item().expect("改名后没了")["pivot"]["item_name"], "Winter Coat");
    // 查询串和网页接口一样。
    let found = app.get("/api/closet?q=Coat").expect(200).json();
    assert_eq!(found["total"], 1, "{found}");
    assert_eq!(found["data"][0]["tid"], w.other, "{found}");

    app.delete(&path, json!({})).ok();
    assert_eq!(item(), None);
    app.delete(&path, json!({})).refused();
}

// ---------------------------------------------------------------- 应用用的接口：管理员的

/// account-oauth / 应用用的接口 / 管理用户（没有单独的场景）
#[test]
fn admin_manages_users() {
    let w = World::new();
    let app = App::new(&w.s, &w.admin, &["UsersManagement.ReadWrite"]);
    let find = || find_row(&app.get("/api/admin/users").expect(200).json()["data"], "uid", w.target_uid);
    let user = || find().expect("用户列表里没有他");
    let path = format!("/api/admin/users/{}", w.target_uid);

    let verified = user()["verified"].clone();
    app.put(&format!("{path}/verification"), json!({})).ok();
    assert_ne!(user()["verified"], verified);
    app.put(&format!("{path}/nickname"), json!({"nickname": "新昵称"})).ok();
    assert_eq!(user()["nickname"], "新昵称");
    app.put(&format!("{path}/score"), json!({"score": 4321})).ok();
    assert_eq!(user()["score"], 4321);
    app.put(&format!("{path}/score"), json!({"score": "many"})).invalid("score");
    app.put(&format!("{path}/password"), json!({"password": NEW_PASSWORD})).ok();
    assert!(!w.s.can_log_in(TARGET, PASSWORD), "旧密码还能用");
    app.put(&format!("{path}/email"), json!({"email": "new@example.com"})).ok();
    assert_eq!(user()["email"], "new@example.com");
    assert!(w.s.can_log_in("new@example.com", NEW_PASSWORD));
    let found = app.get("/api/admin/users?q=email%3Anew%40example.com").expect(200).json();
    assert_eq!((&found["total"], &found["data"][0]["uid"]), (&json!(1), &json!(w.target_uid)), "{found}");

    app.put(&format!("{path}/permission"), json!({"permission": -1})).ok();
    assert_eq!(user()["permission"], -1);
    // 越级和网页上一样不行：只有超级管理员能任命管理员。
    app.put(&format!("{path}/permission"), json!({"permission": 1})).expect(403);
    assert_eq!(user()["permission"], -1);

    app.delete(&path, json!({})).ok();
    assert_eq!(find(), None);
}

/// account-oauth / 应用用的接口 / 管理员管理角色（没有单独的场景）
#[test]
fn admin_manages_players() {
    let w = World::new();
    let app = App::new(&w.s, &w.admin, &["PlayersManagement.ReadWrite"]);
    let find = || find_row(&app.get("/api/admin/players").expect(200).json()["data"], "pid", w.target_player);
    let player = || find().expect("角色列表里没有它");
    let path = format!("/api/admin/players/{}", w.target_player);

    app.put(&format!("{path}/name"), json!({"player_name": "Herobrine"})).ok();
    assert_eq!(player()["name"], "Herobrine");
    assert!(w.s.find("Herobrine").is_some() && w.s.find("Steve").is_none(), "游戏里的名字没跟着改");
    app.put(&format!("{path}/textures"), json!({"tid": w.own, "type": "skin"})).ok();
    assert_eq!(player()["tid_skin"], w.own);
    assert_eq!(player()["uid"], w.target_uid);
    app.put(&format!("{path}/owner"), json!({"uid": w.admin_uid})).ok();
    assert_eq!(player()["uid"], w.admin_uid);
    app.delete(&path, json!({})).ok();
    assert_eq!(find(), None);
    assert!(w.s.find("Herobrine").is_none(), "删掉的角色还查得到");
}

/// account-oauth / 应用用的接口 / 管理员管理衣柜（没有单独的场景）
/// `GET` 是网页接口里没有的，回全部材质：不分页（网页上一页 6 个），皮肤、披风、私有的都有（design D6）。
#[test]
fn admin_manages_closets() {
    let w = World::new();
    let app = App::new(&w.s, &w.admin, &["ClosetManagement.ReadWrite"]);
    let mut expected = vec![w.other];
    expected.extend((10..17).map(|seed| upload(&w.target, &format!("skin{seed}"), "alex", true, seed)));
    expected.push(upload(&w.target, "secret", "steve", false, 20));
    expected.push(upload(&w.target, "cloak", "cape", true, 21));
    let path = format!("/api/admin/closet/{}", w.target_uid);
    let list = || app.get(&path).expect(200).json();
    let ids = || {
        let list = list();
        let rows = list.as_array().unwrap_or_else(|| panic!("应该是数组：{list}"));
        let mut ids: Vec<u64> = rows.iter().map(|row| number(&row["tid"])).collect();
        ids.sort_unstable();
        ids
    };
    expected.sort_unstable();
    assert_eq!(ids(), expected);
    let cloak = row(&list(), "name", "cloak");
    assert_eq!(cloak["type"], "cape", "{cloak}");
    assert_eq!(cloak["uploader"], w.target_uid, "{cloak}");

    app.post(&path, json!({"tid": w.own})).ok();
    app.post(&path, json!({"tid": w.own})).refused();
    let mut more = [expected.clone(), vec![w.own]].concat();
    more.sort_unstable();
    assert_eq!(ids(), more);
    app.delete(&path, json!({"tid": w.own})).ok();
    app.delete(&path, json!({"tid": w.own})).refused();
    assert_eq!(ids(), expected);
}

/// account-oauth / 应用用的接口 / 管理员处理举报（没有单独的场景）
#[test]
fn admin_reviews_reports() {
    // 举报的状态照 `app/Models/Report.php`：0 没处理，1 通过，2 拒绝。
    for (action, status, texture) in [("reject", 2, 200), ("delete", 1, 404)] {
        let w = World::new();
        let app = App::new(&w.s, &w.admin, &["ReportsManagement.ReadWrite"]);
        let report = || row(&app.get("/api/admin/reports").expect(200).json()["data"], "id", w.report);
        assert_eq!((&report()["tid"], &report()["status"]), (&json!(w.other), &json!(0)));
        let path = format!("/api/admin/reports/{}", w.report);
        app.put(&path, json!({"action": "nonsense"})).invalid("action");
        app.put(&path, json!({"action": action})).ok();
        assert_eq!(report()["status"], status, "{action}");
        w.admin.get(&format!("/texture/{}", w.other)).expect(texture);
    }
}

/// account-oauth / 应用用的接口 / 管理员发通知（没有单独的场景）
/// 只有 `Notification.ReadWrite` 的能发、不能读。
#[test]
fn admin_sends_notifications() {
    let w = World::new();
    let app = App::new(&w.s, &w.admin, &["Notification.ReadWrite"]);
    let message = json!({"receiver": "uid", "uid": w.target_uid, "title": "from an app", "content": "x"});
    app.post("/api/admin/notifications", message).ok();
    app.post("/api/admin/notifications", json!({"receiver": "all", "content": "x"})).invalid("title");
    assert_out_of_scope(app.get("/api/user/notifications"), "取通知");

    let unread = |browser: &Browser| browser.get("/user/notifications").expect(200).json();
    assert!(find_row(&unread(&w.target), "title", "from an app").is_some(), "没有收到");
    assert_eq!(unread(&w.admin).as_array().map(Vec::len), Some(1), "发给别人的，自己也收到了");
}

// ---------------------------------------------------------------- 次数限制

/// 断言是 429，返回 `Retry-After` 的秒数。
#[track_caller]
fn retry_after(reply: WebReply) -> i64 {
    let reply = reply.expect(429);
    assert!(reply.json().is_object(), "{}", reply.text());
    let seconds = reply.header("retry-after").expect("429 没有 Retry-After");
    let seconds: i64 = seconds.parse().unwrap_or_else(|_| panic!("Retry-After 不是秒数：{seconds}"));
    assert!((1..=60).contains(&seconds), "Retry-After 是 {seconds}");
    seconds
}

/// account-oauth / 应用用的接口 / 请求太多
/// 等 `Retry-After` 说的那么久就恢复，早一点不行。
#[test]
fn sixty_first_request_is_refused() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::new(&s, &browser, &["User.Read"]);
    next_minute(&s);
    for n in 1..=LIMIT {
        assert_eq!(app.get("/api").status, 200, "第 {n} 次");
    }
    let wait = retry_after(app.get("/api"));
    // 有令牌的接口也一样；游戏的接口和网页不受影响。
    retry_after(app.get("/api/user"));
    s.get_api("").expect(200);
    browser.get("/user/player/list").expect(200);

    s.clock.advance(wait - 1);
    if wait > 1 {
        retry_after(app.get("/api"));
    }
    s.clock.advance(1);
    app.get("/api").expect(200);
    app.get("/api/user").expect(200);
}

/// account-oauth / 应用用的接口 / 请求太多
/// 游戏的接口不占次数。
#[test]
fn game_requests_do_not_use_up_the_limit() {
    let s = installed();
    for _ in 0..=LIMIT {
        s.get_api("").expect(200);
    }
    s.browser().get("/api").expect(200);
}

/// account-oauth / 应用用的接口 / 请求太多
/// 次数比令牌先查，没有令牌的也算；和 `/oauth/token` 合起来算（design D6）。
#[test]
fn limit_is_shared_with_the_token_endpoint() {
    let s = installed();
    let browser = s.browser();
    let exchange = || {
        let body = json!({
            "grant_type": "authorization_code",
            "client_id": "999999",
            "client_secret": "rmc-test-wrong",
            "redirect_uri": REDIRECT,
            "code": "rmc-test-wrong",
        });
        browser.post_without_token("/oauth/token", body)
    };
    for _ in 0..LIMIT / 2 {
        browser.get("/api/user").expect(401);
        exchange().expect(401);
    }
    retry_after(browser.get("/api/user"));
    retry_after(exchange());
    next_minute(&s);
    browser.get("/api/user").expect(401);
    exchange().expect(401);
}

/// account-oauth / 应用用的接口 / 请求太多
/// 每个地址各算各的。
#[test]
fn limit_is_per_address() {
    let s = WebServer::start(|c| c.trust_proxy = true);
    s.install();
    let from = |ip: &str| s.browser().from_address(ip);
    let busy = from("192.0.2.1");
    for _ in 0..LIMIT {
        busy.get("/api").expect(200);
    }
    retry_after(busy.get("/api"));
    from("192.0.2.2").get("/api").expect(200);
}
