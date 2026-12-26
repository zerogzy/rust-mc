//! 能力 `account-oauth` 的场景测试，第一部分：应用管理、授权页、换令牌、撤销授权。
//! 每条起一个真的服务器：用户的一边用带 cookie 的浏览器，应用的一边（换令牌、取 `/api`）用不带 cookie 的请求。
//! 回调地址都是假的，只看 `Location`，不跟过去。时间用手动时钟拨。
//! 设计没写明的响应格式照 Laravel Passport 11.x 和 league/oauth2-server 8.5。

mod common;
#[path = "common/web.rs"]
mod web;

use std::collections::BTreeMap;

use account_server::Permission;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use common::*;
use serde_json::{Value, json};
use web::*;

const MINUTE: i64 = 60;
const YEAR: i64 = 365 * DAY;
const CALLBACK: &str = "https://app.example/callback";
/// RFC 7636 附录 B 的例子。
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
/// 长度合格，但和 [`CHALLENGE`] 对不上。
const OTHER_VERIFIER: &str = "rmc-test-verifier-that-does-not-match-anything-0";
/// 没有哪个应用用的编号。
const NO_APP: &str = "999999";

// ---------------------------------------------------------------- 参数和表单

/// 百分号编码，只留 RFC 3986 的非保留字符。
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(b).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// 解开查询串里的一段，`+` 是空格。
#[track_caller]
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        match bytes[at] {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = text.get(at + 1..at + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
                out.push(hex.unwrap_or_else(|| panic!("百分号编码不对：{text}")));
                at += 2;
            }
            other => out.push(other),
        }
        at += 1;
    }
    String::from_utf8(out).expect("解出来不是 UTF-8")
}

/// 解开查询串，同一个名字出现两次就算错。
#[track_caller]
fn parse_query(query: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for part in query.split('&').filter(|p| !p.is_empty()) {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let old = found.insert(decode(name), decode(value));
        assert!(old.is_none(), "{name} 出现了两次：{query}");
    }
    found
}

/// 一组参数，查询串和表单都用它。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Params(BTreeMap<String, String>);

impl Params {
    fn new(fields: &[(&str, &str)]) -> Params {
        Params(fields.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect())
    }

    /// 加上或者换掉一项。
    fn with(&self, name: &str, value: &str) -> Params {
        let mut new = self.clone();
        new.0.insert(name.to_owned(), value.to_owned());
        new
    }

    #[track_caller]
    fn without(&self, name: &str) -> Params {
        let mut new = self.clone();
        assert!(new.0.remove(name).is_some(), "本来就没有 {name}");
        new
    }

    /// 带上 [`CHALLENGE`]。
    fn with_challenge(&self) -> Params {
        self.with("code_challenge", CHALLENGE).with("code_challenge_method", "S256")
    }

    fn form(&self) -> String {
        self.0.iter().map(|(n, v)| format!("{}={}", encode(n), encode(v))).collect::<Vec<_>>().join("&")
    }

    /// 带着这些参数的授权页。
    fn authorize_path(&self) -> String {
        format!("/oauth/authorize?{}", self.form())
    }
}

fn unescape(text: &str) -> String {
    [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#34;", "\""), ("&#39;", "'"), ("&#x27;", "'"), ("&amp;", "&")]
        .iter()
        .fold(text.to_owned(), |text, (from, to)| text.replace(from, to))
}

/// 读一个标签的属性，`rest` 从标签名后面开始，读到标签结束。
#[track_caller]
fn attributes(mut rest: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() || rest.starts_with('>') {
            return found;
        }
        let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/')).unwrap_or(rest.len());
        let name = rest[..end].to_ascii_lowercase();
        rest = &rest[end..];
        let mut value = "";
        if let Some(after) = rest.strip_prefix('=') {
            (value, rest) = match after.strip_prefix('"') {
                Some(quoted) => quoted.split_once('"').expect("属性的引号没有关上"),
                None => after.split_at(after.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(after.len())),
            };
        }
        found.insert(name, unescape(value));
    }
}

/// 授权页上"授权"那个表单的隐藏字段，不用 JS 点按钮时浏览器交的就是它们。
/// 拒绝可以是同一个表单里的按钮，也可以另有一个表单。
#[track_caller]
fn approve_form(html: &str) -> Params {
    for form in html.split("<form").skip(1) {
        let form = form.split("</form>").next().unwrap();
        let fields: BTreeMap<String, String> = form
            .split("<input")
            .skip(1)
            .map(attributes)
            .filter(|a| a.get("type").is_some_and(|t| t == "hidden"))
            .map(|a| (a["name"].clone(), a.get("value").cloned().unwrap_or_default()))
            .collect();
        let denies = fields.get("decision").is_some_and(|d| d == "deny")
            || fields.get("_method").is_some_and(|m| m.eq_ignore_ascii_case("DELETE"));
        if denies || !fields.contains_key("client_id") {
            continue;
        }
        let tag = attributes(form);
        assert!(tag.get("method").is_some_and(|m| m.eq_ignore_ascii_case("post")), "表单不是 POST：{tag:?}");
        assert!(tag.get("action").is_some_and(|a| a.ends_with("/oauth/authorize")), "表单交到别处去了：{tag:?}");
        assert!(fields.get("_token").is_some_and(|t| !t.is_empty()), "表单里没有防跨站令牌：{fields:?}");
        return Params(fields);
    }
    panic!("页面里没有授权的表单：{html}");
}

/// 像浏览器交表单那样发，什么都不自动加。
#[track_caller]
fn send_form(browser: &Browser, method: &str, fields: &Params) -> WebReply {
    let headers = [("Content-Type", "application/x-www-form-urlencoded"), ("Accept", "text/html")];
    browser.send(method, "/oauth/authorize", &headers, Some(fields.form().as_bytes()))
}

/// 不经过授权页，直接带着防跨站令牌交这组参数。
#[track_caller]
fn send_decision(browser: &Browser, method: &str, params: &Params) -> WebReply {
    send_form(browser, method, &params.with("_token", &browser.token()))
}

// ---------------------------------------------------------------- 响应

/// 断言转到了回调地址 `to`，返回带过去的参数。
#[track_caller]
fn callback(reply: &WebReply, to: &str) -> BTreeMap<String, String> {
    assert!(matches!(reply.status, 302 | 303), "应该转走，状态 {}：{}", reply.status, reply.text());
    let location = reply.header("location").expect("跳转没有 Location");
    let (address, query) = location.split_once('?').unwrap_or((location, ""));
    assert_eq!(address, to, "转错了地方：{location}");
    parse_query(query)
}

/// 断言带着 `error` 转到了回调地址，没有给授权码。返回带过去的参数。
#[track_caller]
fn callback_error(reply: &WebReply, to: &str, error: &str) -> BTreeMap<String, String> {
    let query = callback(reply, to);
    assert_eq!(query.get("error").map(String::as_str), Some(error), "{query:?}");
    assert!(!query.contains_key("code"), "出错了还给授权码：{query:?}");
    query
}

/// 断言带着授权码转到了回调地址，返回授权码。
#[track_caller]
fn callback_code(reply: &WebReply, to: &str) -> String {
    let query = callback(reply, to);
    assert!(!query.contains_key("error"), "{query:?}");
    query.get("code").filter(|c| !c.is_empty()).unwrap_or_else(|| panic!("没有 code：{query:?}")).clone()
}

/// 断言是 401 的出错页，没有转走。
#[track_caller]
fn stays_here(reply: WebReply) {
    let reply = reply.expect(401);
    assert_eq!(reply.header("location"), None, "不该有 Location");
}

/// 断言是 league 格式的错误（design D4）。
#[track_caller]
fn oauth_error(reply: Reply, status: u16, error: &str) {
    let body = reply.expect(status).json();
    assert_eq!(body["error"], error, "{body}");
    let description = body["error_description"].as_str().unwrap_or_else(|| panic!("没有 error_description：{body}"));
    assert!(!description.is_empty(), "{body}");
    assert_eq!(body["message"], description, "message 和 error_description 应该一样：{body}");
    assert!(body.get("access_token").is_none(), "出错了还给令牌：{body}");
}

/// 编号写成文字，JSON 里是数还是字符串都行。
#[track_caller]
fn id_of(row: &Value) -> String {
    match &row["id"] {
        Value::Number(n) => n.to_string(),
        Value::String(s) if !s.is_empty() => s.clone(),
        _ => panic!("没有 id：{row}"),
    }
}

/// 取一个返回数组的接口。
#[track_caller]
fn rows(browser: &Browser, path: &str) -> Vec<Value> {
    let body = browser.get(path).expect(200).json();
    body.as_array().unwrap_or_else(|| panic!("{path} 应该是数组：{body}")).clone()
}

// ---------------------------------------------------------------- 应用

#[derive(Debug, Clone)]
struct App {
    id: String,
    /// 公开应用没有。
    secret: Option<String>,
    redirect: String,
}

/// 发建应用的请求。
#[track_caller]
fn try_create(browser: &Browser, name: &str, redirect: &str) -> WebReply {
    browser.post("/oauth/clients", json!({"name": name, "redirect": redirect}))
}

/// 断言建成了，返回整个 JSON。Passport 回 201，设计没写，200 也算。
#[track_caller]
fn created(reply: WebReply) -> Value {
    assert!(matches!(reply.status, 200 | 201), "没建成，状态 {}：{}", reply.status, reply.text());
    reply.json()
}

impl App {
    /// 有密钥的应用。
    #[track_caller]
    fn create(browser: &Browser, redirect: &str) -> App {
        let body = created(try_create(browser, "Test App", redirect));
        let secret = string(&body["secret"]);
        assert!(!secret.is_empty(), "密钥是空的");
        App { id: id_of(&body), secret: Some(secret), redirect: redirect.to_owned() }
    }

    /// 公开应用。
    #[track_caller]
    fn create_public(browser: &Browser, redirect: &str) -> App {
        let new = json!({"name": "Public App", "redirect": redirect, "confidential": false});
        let body = created(browser.post("/oauth/clients", new));
        assert!(body["secret"].as_str().unwrap_or_default().is_empty(), "公开应用不该有密钥：{body}");
        App { id: id_of(&body), secret: None, redirect: redirect.to_owned() }
    }

    fn path(&self) -> String {
        format!("/oauth/clients/{}", self.id)
    }

    /// 授权页的参数，不写 `scope`。
    fn authorize(&self) -> Params {
        Params::new(&[("response_type", "code"), ("client_id", &self.id), ("redirect_uri", &self.redirect)])
    }

    fn credentials(&self, grant_type: &str) -> Params {
        let params = Params::new(&[("grant_type", grant_type), ("client_id", &self.id)]);
        match &self.secret {
            Some(secret) => params.with("client_secret", secret),
            None => params,
        }
    }

    fn exchange(&self, code: &str) -> Params {
        self.credentials("authorization_code").with("code", code).with("redirect_uri", &self.redirect)
    }

    fn refresh(&self, token: &str) -> Params {
        self.credentials("refresh_token").with("refresh_token", token)
    }
}

/// 打开授权页点"授权"，返回授权码。带 `prompt=consent`，授权过的也走一遍页面。
#[track_caller]
fn approve(browser: &Browser, params: &Params) -> String {
    let html = browser.page(&params.with("prompt", "consent").authorize_path()).expect(200).text();
    callback_code(&send_form(browser, "POST", &approve_form(&html)), &params.0["redirect_uri"])
}

// ---------------------------------------------------------------- 令牌

struct Pair {
    access: String,
    refresh: String,
}

/// 应用发的换令牌请求，表单格式，没有 cookie。
fn token(s: &TestServer, params: &Params) -> Reply {
    token_with(s, params, &[])
}

fn token_with(s: &TestServer, params: &Params, headers: &[(&str, &str)]) -> Reply {
    let mut all = vec![("Content-Type", "application/x-www-form-urlencoded"), ("Accept", "application/json")];
    all.extend(headers);
    s.http.send("POST", &s.page("oauth/token"), &all, Some(params.form().as_bytes()))
}

/// 断言换到了，字段照 design D4。
#[track_caller]
fn pair(reply: Reply) -> Pair {
    let reply = reply.expect(200);
    let cache = reply.header("cache-control").expect("没有 Cache-Control");
    assert!(cache.contains("no-store"), "{cache}");
    let body = reply.json();
    assert_eq!(body["token_type"], "Bearer", "{body}");
    assert_eq!(body["expires_in"], YEAR, "{body}");
    let pair = Pair { access: string(&body["access_token"]), refresh: string(&body["refresh_token"]) };
    assert!(!pair.access.is_empty() && !pair.refresh.is_empty() && pair.access != pair.refresh, "{body}");
    pair
}

/// 用户授权，应用换到令牌。
#[track_caller]
fn grant(s: &TestServer, browser: &Browser, app: &App, scope: &str) -> Pair {
    let code = approve(browser, &app.authorize().with("scope", scope));
    pair(token(s, &app.exchange(&code)))
}

/// 拿令牌取 `/api` 下的接口。
fn api(s: &TestServer, access: &str, path: &str) -> Reply {
    let bearer = format!("Bearer {access}");
    s.http.send("GET", &s.page(path), &[("Authorization", &bearer), ("Accept", "application/json")], None)
}

/// 断言令牌能取 `path`：200，有 `code` 的话是 0。
#[track_caller]
fn can_read(s: &TestServer, access: &str, path: &str) -> Reply {
    let reply = api(s, access, path).expect(200);
    let body = reply.json();
    assert!(body.get("code").is_none_or(|code| *code == 0), "{path}：{body}");
    reply
}

/// 断言令牌有效，但是没有取 `path` 的权限（design D6：200，`code` 403）。
#[track_caller]
fn lacks_scope(s: &TestServer, access: &str, path: &str) {
    let body = api(s, access, path).expect(200).json();
    assert_eq!(body["code"], 403, "{path}：{body}");
}

/// 断言访问令牌作废了。
#[track_caller]
fn is_dead(s: &TestServer, access: &str) {
    api(s, access, "api/user").expect(401);
}

// ---------------------------------------------------------------- 应用管理

/// account-oauth / 应用管理 / 建应用
#[test]
fn create_app() {
    let s = installed();
    let (uid, browser) = s.normal_user("a@example.com", None);
    assert!(rows(&browser, "/oauth/clients").is_empty());
    let new = created(try_create(&browser, "My App", CALLBACK));
    assert!(!string(&new["secret"]).is_empty(), "{new}");
    assert_eq!((&new["name"], &new["redirect"]), (&json!("My App"), &json!(CALLBACK)), "{new}");
    assert_eq!(new["user_id"], uid, "{new}");
    assert_eq!(new["revoked"], false, "{new}");

    // 列表里也有密钥，管理页要显示（design D1）。
    let listed = rows(&browser, "/oauth/clients");
    assert_eq!(listed.len(), 1, "{listed:?}");
    for field in ["id", "user_id", "name", "secret", "redirect"] {
        assert_eq!(listed[0][field], new[field], "{field} 和建的时候不一样");
    }

    // 要登录，要防跨站令牌。
    s.browser().get("/oauth/clients").expect(401);
    browser.post_without_token("/oauth/clients", json!({"name": "x", "redirect": CALLBACK})).expect(419);
    assert_eq!(rows(&browser, "/oauth/clients").len(), 1);
}

/// account-oauth / 应用管理 / 不收的回调地址
/// 除了场景里的 `javascript:`，还有 design D1 列的几种。
#[test]
fn bad_redirects_are_refused() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    for redirect in [
        "javascript:alert(1)",
        "JavaScript:alert(1)",
        "data:text/html,hi",
        "vbscript:hi",
        "file:///c:/hi.html",
        "blob:https://app.example/1",
        "https://app.example/callback#part",
        "/callback",
        "app.example/callback",
        "https://",
        "https:///callback",
        "https://app.example/call back",
        "https://app.example/call\u{7}back",
        "",
        // 几个地址里有一个不行，整个不收。
        "https://app.example/callback,javascript:alert(1)",
    ] {
        try_create(&browser, "My App", redirect).invalid("redirect");
    }
    browser.post("/oauth/clients", json!({"name": "My App"})).invalid("redirect");
    assert!(rows(&browser, "/oauth/clients").is_empty(), "不该建应用");

    // 桌面程序自己的协议头、几个地址都收。
    for redirect in ["rmctest://callback", "com.example.app:/callback", "https://a.example/1,https://b.example/2"] {
        assert_eq!(created(try_create(&browser, "My App", redirect))["redirect"], redirect);
    }
}

/// account-oauth / 应用管理 / 名字必填，最多 191 字（design D1，没有单独的场景）
#[test]
fn app_name_is_checked() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    browser.post("/oauth/clients", json!({"redirect": CALLBACK})).invalid("name");
    try_create(&browser, "", CALLBACK).invalid("name");
    try_create(&browser, &"字".repeat(192), CALLBACK).invalid("name");
    assert!(rows(&browser, "/oauth/clients").is_empty(), "不该建应用");
    created(try_create(&browser, &"字".repeat(191), CALLBACK));
}

/// account-oauth / 应用管理 / 别人的应用
#[test]
fn apps_of_others_are_404() {
    let s = installed();
    let (_, owner) = s.normal_user("a@example.com", None);
    let (_, other) = s.normal_user("b@example.com", None);
    let app = App::create(&owner, CALLBACK);
    let before = rows(&owner, "/oauth/clients");

    let change = json!({"name": "Stolen", "redirect": "https://evil.example/"});
    other.put(&app.path(), change.clone()).expect(404);
    other.delete(&app.path(), json!({})).expect(404);
    // 管理员也一样，没有的应用也是 404。
    s.super_admin().put(&app.path(), change.clone()).expect(404);
    owner.put(&format!("/oauth/clients/{NO_APP}"), change).expect(404);
    owner.delete(&format!("/oauth/clients/{NO_APP}"), json!({})).expect(404);

    assert!(rows(&other, "/oauth/clients").is_empty(), "列出了别人的应用");
    assert_eq!(rows(&owner, "/oauth/clients"), before, "应用变了");
}

/// account-oauth / 应用管理 / 改名和回调地址（design D1，没有单独的场景）
#[test]
fn edit_app() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let new_redirect = "https://app.example/new";

    browser.put(&app.path(), json!({"name": "Bad", "redirect": "javascript:alert(1)"})).invalid("redirect");
    browser.put(&app.path(), json!({"name": "", "redirect": new_redirect})).invalid("name");
    let before = rows(&browser, "/oauth/clients").remove(0);
    assert_eq!((&before["name"], &before["redirect"]), (&json!("Test App"), &json!(CALLBACK)), "没改成也变了");

    // 原版的管理页把整个应用发回来，只换要改的。
    let mut change = before;
    change["name"] = json!("Renamed");
    change["redirect"] = json!(new_redirect);
    let reply = browser.put(&app.path(), change).expect(200).json();
    assert_eq!(id_of(&reply), app.id, "{reply}");
    let after = rows(&browser, "/oauth/clients").remove(0);
    assert_eq!((&after["name"], &after["redirect"]), (&json!("Renamed"), &json!(new_redirect)), "{after}");
    assert_eq!(after["secret"].as_str(), app.secret.as_deref(), "改名换了密钥");

    // 授权页马上照新的查。
    stays_here(browser.page(&app.authorize().authorize_path()));
    let params = app.authorize().with("redirect_uri", new_redirect);
    let html = browser.page(&params.authorize_path()).expect(200).text();
    assert!(html.contains("Renamed"), "授权页不是新名字：{html}");
}

/// account-oauth / 应用管理 / 删应用时它的令牌一起作废（需求正文，没有单独的场景）
/// 别的应用的令牌不受影响，还没换的授权码也不能用了。
#[test]
fn deleting_app_kills_its_tokens() {
    let s = installed();
    let (_, owner) = s.normal_user("a@example.com", None);
    let (_, user) = s.normal_user("b@example.com", None);
    let (app, kept) = (App::create(&owner, CALLBACK), App::create(&owner, CALLBACK));
    let (dead, alive) = (grant(&s, &user, &app, "User.Read"), grant(&s, &user, &kept, "User.Read"));
    let code = approve(&user, &app.authorize());
    can_read(&s, &dead.access, "api/user");

    owner.delete(&app.path(), json!({})).expect(204);
    let left: Vec<_> = rows(&owner, "/oauth/clients").iter().map(id_of).collect();
    assert_eq!(left, [kept.id.as_str()]);
    is_dead(&s, &dead.access);
    oauth_error(token(&s, &app.refresh(&dead.refresh)), 401, "invalid_client");
    oauth_error(token(&s, &app.exchange(&code)), 401, "invalid_client");
    assert_eq!(rows(&user, "/oauth/tokens").len(), 1);
    stays_here(user.page(&app.authorize().authorize_path()));
    can_read(&s, &alive.access, "api/user");
}

/// account-oauth / 应用管理 / 删用户，他的应用和令牌一起删（design D1，没有单独的场景）
#[test]
fn deleting_user_kills_apps_and_tokens() {
    let s = installed();
    let (_, owner) = s.normal_user("a@example.com", None);
    let (_, user) = s.normal_user("b@example.com", None);
    let (_, leaving) = s.normal_user("c@example.com", None);
    let owned = App::create(&owner, CALLBACK);
    let kept = App::create(&user, CALLBACK);
    let of_owned = grant(&s, &user, &owned, "User.Read");
    let of_leaving = grant(&s, &leaving, &kept, "User.Read");
    let alive = grant(&s, &user, &kept, "User.Read");

    let delete = json!({"action": "delete", "password": PASSWORD});
    leaving.post("/user/profile", delete.clone()).ok();
    is_dead(&s, &of_leaving.access);
    owner.post("/user/profile", delete).ok();
    is_dead(&s, &of_owned.access);
    oauth_error(token(&s, &owned.refresh(&of_owned.refresh)), 401, "invalid_client");
    can_read(&s, &alive.access, "api/user");
}

// ---------------------------------------------------------------- 授权页

/// account-oauth / 授权页 / 同意
#[test]
fn approve_returns_code_and_state() {
    let s = installed();
    let (_, owner) = s.normal_user("a@example.com", None);
    let (_, user) = s.normal_user("b@example.com", None);
    let app = App::create(&owner, CALLBACK);
    let params = app.authorize().with("state", "a&b=c").with("scope", "User.Read");
    let html = user.page(&params.authorize_path()).expect(200).text();
    let form = approve_form(&html);

    // 没有防跨站令牌的不算用户自己点的。
    let refused = send_form(&user, "POST", &form.without("_token")).expect(419);
    assert_eq!(refused.header("location"), None);

    let reply = send_form(&user, "POST", &form);
    let query = callback(&reply, CALLBACK);
    assert_eq!(query["state"], "a&b=c");
    let pair = pair(token(&s, &app.exchange(&callback_code(&reply, CALLBACK))));
    // 令牌是点授权的那个人的，不是应用主人的。
    let profile = can_read(&s, &pair.access, "api/user").text();
    assert!(profile.contains("b@example.com") && !profile.contains("a@example.com"), "{profile}");
}

/// account-oauth / 授权页 / 显示应用名和要的权限（需求正文，没有单独的场景）
/// 权限的说明和 `GET /oauth/scopes` 里的一样。
#[test]
fn page_shows_app_and_scopes() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let scopes = rows(&browser, "/oauth/scopes");
    let description = |id: &str| {
        let row = scopes.iter().find(|r| r["id"] == id).unwrap_or_else(|| panic!("没有 {id}：{scopes:?}"));
        string(&row["description"])
    };

    let params = app.authorize().with("scope", "User.Read Player.ReadWrite");
    let html = unescape(&browser.page(&params.authorize_path()).expect(200).text());
    assert!(html.contains("Test App"), "没有应用名：{html}");
    for asked in ["User.Read", "Player.ReadWrite"] {
        assert!(html.contains(&description(asked)), "没有写要 {asked}：{html}");
    }
    assert!(!html.contains(&description("UsersManagement.ReadWrite")), "写了没要的权限：{html}");
}

/// account-oauth / 授权页 / 应用名和参数要转义（没有单独的场景）
#[test]
fn page_escapes_app_name_and_state() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = created(try_create(&browser, "<script>alert(1)</script>", CALLBACK));
    let state = "\"><script>alert(2)</script>";
    let params = Params::new(&[
        ("response_type", "code"),
        ("client_id", &id_of(&app)),
        ("redirect_uri", CALLBACK),
        ("state", state),
    ]);
    let html = browser.page(&params.authorize_path()).expect(200).text();
    assert!(html.contains("&lt;script&gt;alert(1)"), "页面上没有转义过的应用名：{html}");
    assert!(!html.contains("<script>alert("), "没有转义：{html}");
    let reply = send_form(&browser, "POST", &approve_form(&html));
    assert_eq!(callback(&reply, CALLBACK)["state"], state);
}

/// account-oauth / 授权页 / 拒绝（需求正文，没有单独的场景）
/// 带 `decision=deny` 的 `POST` 和 `DELETE` 都行（design D2）。
#[test]
fn deny() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let params = app.authorize().with("state", "a&b=c");
    let form = approve_form(&browser.page(&params.authorize_path()).expect(200).text());
    for reply in
        [send_form(&browser, "POST", &form.with("decision", "deny")), send_decision(&browser, "DELETE", &params)]
    {
        assert_eq!(callback_error(&reply, CALLBACK, "access_denied")["state"], "a&b=c");
    }
    assert!(rows(&browser, "/oauth/tokens").is_empty());
}

/// account-oauth / 授权页 / 回调地址不对
/// 应用不存在也一样；同意和拒绝的时候从头再查一遍（design D2）。
#[test]
fn wrong_redirect_stays_here() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let mut wrong: Vec<_> = [
        "https://evil.example/",
        "http://app.example/callback",
        "https://app.example:8443/callback",
        "https://app.example/callback/more",
        "https://app.example/callback?x=1",
        "https://app.example/CALLBACK",
        "https://app.example.evil.example/callback",
    ]
    .iter()
    .map(|to| app.authorize().with("redirect_uri", to))
    .collect();
    wrong.push(app.authorize().with("client_id", NO_APP));
    // 别的参数也错的时候，照样不能转过去。
    wrong.push(app.authorize().with("redirect_uri", "https://evil.example/").with("scope", "No.Such"));
    for params in wrong {
        stays_here(browser.page(&params.authorize_path()));
        stays_here(send_decision(&browser, "POST", &params));
        stays_here(send_decision(&browser, "POST", &params.with("decision", "deny")));
    }
}

/// account-oauth / 授权页 / 回环地址端口可以不同（需求正文，没有单独的场景）
#[test]
fn loopback_port_may_differ() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    for (registered, asked) in [
        ("http://127.0.0.1/callback", "http://127.0.0.1:51234/callback"),
        ("http://127.0.0.1:3000/callback", "http://127.0.0.1:51234/callback"),
        ("http://[::1]/callback", "http://[::1]:51234/callback"),
    ] {
        let mut app = App::create(&browser, registered);
        app.redirect = asked.to_owned();
        // 转到请求里写的那个端口，换令牌时也写它。
        let code = approve(&browser, &app.authorize());
        pair(token(&s, &app.exchange(&code)));
    }

    let app = App::create(&browser, "http://127.0.0.1/callback");
    for wrong in [
        "http://127.0.0.1:51234/other",
        "https://127.0.0.1:51234/callback",
        "http://127.0.0.2:51234/callback",
        "http://[::1]:51234/callback",
        "http://127.0.0.1.evil.example/callback",
        "http://127.0.0.1:51234@evil.example/callback",
    ] {
        stays_here(browser.page(&app.authorize().with("redirect_uri", wrong).authorize_path()));
    }
    // 别的地址端口要一样，`localhost` 也算别的（design D2 只写了两个）。
    let app = App::create(&browser, "http://localhost/callback");
    let params = app.authorize().with("redirect_uri", "http://localhost:51234/callback");
    stays_here(browser.page(&params.authorize_path()));
}

/// account-oauth / 授权页 / 登记几个地址时必须写明 `redirect_uri`（design D2，没有单独的场景）
#[test]
fn redirect_may_be_omitted_when_there_is_one() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    // 登记的地址自己带着参数，要留着。
    let app = App::create(&browser, "https://app.example/callback?from=rmc");
    let html = browser.page(&app.authorize().without("redirect_uri").authorize_path()).expect(200).text();
    let reply = send_form(&browser, "POST", &approve_form(&html));
    let query = callback(&reply, CALLBACK);
    assert_eq!(query["from"], "rmc", "{query:?}");
    assert!(!query.contains_key("state"), "没给 state 却带回来了：{query:?}");
    // 授权时没给，换的时候也可以不给。
    pair(token(&s, &app.exchange(&query["code"]).without("redirect_uri")));

    let app = App::create(&browser, "https://a.example/1,https://b.example/2");
    stays_here(browser.page(&app.authorize().without("redirect_uri").authorize_path()));
    // 整串当成一个地址也不行。
    stays_here(browser.page(&app.authorize().authorize_path()));
    for to in ["https://a.example/1", "https://b.example/2"] {
        approve(&browser, &app.authorize().with("redirect_uri", to));
    }
}

/// account-oauth / 授权页 / 没登录
#[test]
fn login_returns_to_authorize_page() {
    let s = installed();
    let (_, owner) = s.normal_user("a@example.com", None);
    s.create("b@example.com", None, Permission::Normal);
    let app = App::create(&owner, CALLBACK);
    let params = app.authorize().with("scope", "User.Read Player.Read").with("state", "a&b=c").with_challenge();

    let browser = s.browser();
    browser.page(&params.authorize_path()).redirects_to("/auth/login");
    let body = browser.try_log_in("b@example.com", PASSWORD).ok();
    let to = string(&body["data"]["redirectTo"]);
    let (path, query) = to.split_once('?').unwrap_or_else(|| panic!("参数丢了：{to}"));
    assert_eq!(path, "/oauth/authorize");
    assert_eq!(parse_query(query), params.0);
    let reply = send_form(&browser, "POST", &approve_form(&browser.page(&to).expect(200).text()));
    assert_eq!(callback(&reply, CALLBACK)["state"], "a&b=c");
}

/// account-oauth / 授权页 / 授权过的不再问
/// 多要权限、撤销以后要重新问（design D2：要已经有同样权限范围的令牌）。
#[test]
fn granted_app_is_not_asked_again() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let params = app.authorize().with("scope", "User.Read Player.Read").with("state", "a&b=c");
    grant(&s, &browser, &app, "User.Read Player.Read");

    let reply = browser.page(&params.authorize_path());
    assert_eq!(callback(&reply, CALLBACK)["state"], "a&b=c");
    pair(token(&s, &app.exchange(&callback_code(&reply, CALLBACK))));
    let asks = |params: &Params| {
        approve_form(&browser.page(&params.authorize_path()).expect(200).text());
    };
    asks(&params.with("prompt", "consent"));
    asks(&params.with("scope", "User.Read Player.Read Closet.Read"));

    for row in rows(&browser, "/oauth/tokens") {
        browser.delete(&format!("/oauth/tokens/{}", id_of(&row)), json!({})).expect(204);
    }
    asks(&params);

    // 别人授权过不算。
    grant(&s, &browser, &app, "User.Read Player.Read");
    let (_, other) = s.normal_user("b@example.com", None);
    approve_form(&other.page(&params.authorize_path()).expect(200).text());
}

/// account-oauth / 授权页 / `prompt=none`（design D2，没有单独的场景）
#[test]
fn prompt_none_never_asks() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let params = app.authorize().with("prompt", "none").with("state", "a&b=c");
    let query = callback_error(&browser.page(&params.authorize_path()), CALLBACK, "access_denied");
    assert_eq!(query["state"], "a&b=c");
    grant(&s, &browser, &app, "User.Read");
    callback_code(&browser.page(&params.authorize_path()), CALLBACK);
}

/// account-oauth / 授权页 / 别的错转回去（design D2，没有单独的场景）
#[test]
fn other_errors_go_back_to_the_app() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let good = app.authorize().with("state", "a&b=c");
    for (params, error) in [
        (good.with("scope", "User.Read No.Such"), "invalid_scope"),
        (good.with("response_type", "token"), "unsupported_response_type"),
        (good.with_challenge().with("code_challenge_method", "S512"), "invalid_request"),
    ] {
        for reply in [browser.page(&params.authorize_path()), send_decision(&browser, "POST", &params)] {
            let query = callback_error(&reply, CALLBACK, error);
            assert_eq!(query["state"], "a&b=c");
            assert!(query.get("error_description").is_some_and(|d| !d.is_empty()), "{query:?}");
        }
    }
}

/// account-oauth / 授权页 / 公开应用必须带 `code_challenge`（需求正文，没有单独的场景）
/// 公开应用没有密钥，靠 `code_verifier` 换令牌；授权过也总是问（design D2）。
#[test]
fn public_app() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create_public(&browser, CALLBACK);
    for reply in
        [browser.page(&app.authorize().authorize_path()), send_decision(&browser, "POST", &app.authorize())]
    {
        callback_error(&reply, CALLBACK, "invalid_request");
    }

    let params = app.authorize().with_challenge();
    let code = approve(&browser, &params);
    oauth_error(token(&s, &app.exchange(&code).with("code_verifier", OTHER_VERIFIER)), 400, "invalid_grant");
    let code = approve(&browser, &params);
    let first = pair(token(&s, &app.exchange(&code).with("code_verifier", VERIFIER)));
    can_read(&s, &first.access, "api/user");
    let second = pair(token(&s, &app.refresh(&first.refresh)));
    can_read(&s, &second.access, "api/user");

    approve_form(&browser.page(&params.authorize_path()).expect(200).text());
    let none = browser.page(&params.with("prompt", "none").authorize_path());
    callback_error(&none, CALLBACK, "access_denied");
}

/// account-oauth / 授权页 / 开着邮箱验证时要验证过（design D2，没有单独的场景）
#[test]
fn unverified_user_cannot_authorize() {
    let s = installed();
    let (uid, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    s.set_option("require_verification", "true");
    for reply in
        [browser.page(&app.authorize().authorize_path()), send_decision(&browser, "POST", &app.authorize())]
    {
        assert_eq!(reply.expect(403).header("location"), None);
    }
    s.super_admin().put(&format!("/admin/users/{uid}/verification"), json!({})).ok();
    approve(&browser, &app.authorize());
}

/// account-oauth / 权限范围的列表（design D4 的 `GET /oauth/scopes`，没有单独的场景）
#[test]
fn scopes_are_listed() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let scopes = rows(&browser, "/oauth/scopes");
    for row in &scopes {
        assert!(!string(&row["description"]).is_empty(), "{row}");
    }
    let mut names: Vec<_> = scopes.iter().map(|r| string(&r["id"])).collect();
    names.sort();
    // 照 AuthServiceProvider，`Closet.ReadWrtie` 改成正确的拼法（design D5）。
    let expected = [
        "Closet.Read",
        "Closet.ReadWrite",
        "ClosetManagement.Read",
        "ClosetManagement.ReadWrite",
        "Notification.Read",
        "Notification.ReadWrite",
        "Player.Read",
        "Player.ReadWrite",
        "PlayersManagement.Read",
        "PlayersManagement.ReadWrite",
        "ReportsManagement.Read",
        "ReportsManagement.ReadWrite",
        "User.Read",
        "UsersManagement.Read",
        "UsersManagement.ReadWrite",
    ];
    assert_eq!(names, expected);
    s.browser().get("/oauth/scopes").expect(401);
}

// ---------------------------------------------------------------- 换令牌

/// account-oauth / 换令牌 / 授权码只能用一次
/// 没换成的那次也算用过（design D3）。
#[test]
fn code_works_once() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let code = approve(&browser, &app.authorize());
    pair(token(&s, &app.exchange(&code)));
    oauth_error(token(&s, &app.exchange(&code)), 400, "invalid_request");

    let code = approve(&browser, &app.authorize().with_challenge());
    oauth_error(token(&s, &app.exchange(&code).with("code_verifier", OTHER_VERIFIER)), 400, "invalid_grant");
    oauth_error(token(&s, &app.exchange(&code).with("code_verifier", VERIFIER)), 400, "invalid_request");
    oauth_error(token(&s, &app.exchange("no-such-code")), 400, "invalid_request");
}

/// account-oauth / 换令牌 / 授权码 10 分钟过期（需求正文，没有单独的场景）
#[test]
fn code_expires_after_ten_minutes() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let (first, second) = (approve(&browser, &app.authorize()), approve(&browser, &app.authorize()));
    s.clock.advance(10 * MINUTE - 1);
    pair(token(&s, &app.exchange(&first)));
    s.clock.advance(2);
    oauth_error(token(&s, &app.exchange(&second)), 400, "invalid_request");
}

/// account-oauth / 换令牌 / 重启后授权码作废，令牌还在（design D3、D4，没有单独的场景）
#[test]
fn restart_keeps_tokens_but_not_codes() {
    let mut s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let old = grant(&s, &browser, &app, "User.Read");
    let code = approve(&browser, &app.authorize());
    s.restart();
    oauth_error(token(&s, &app.exchange(&code)), 400, "invalid_request");
    can_read(&s, &old.access, "api/user");
    pair(token(&s, &app.refresh(&old.refresh)));
}

/// account-oauth / 换令牌 / 回调地址要和授权时一样，授权码要是这个应用的（design D4，没有单独的场景）
#[test]
fn code_is_bound_to_redirect_and_app() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    // 两个地址都登记过，但是授权时用的是第一个。
    let mut app = App::create(&browser, "https://app.example/callback,https://app.example/other");
    app.redirect = CALLBACK.to_owned();
    let code = approve(&browser, &app.authorize());
    let wrong = app.exchange(&code).with("redirect_uri", "https://app.example/other");
    oauth_error(token(&s, &wrong), 400, "invalid_request");
    let code = approve(&browser, &app.authorize());
    oauth_error(token(&s, &app.exchange(&code).without("redirect_uri")), 400, "invalid_request");

    let other = App::create(&browser, CALLBACK);
    let code = approve(&browser, &app.authorize());
    oauth_error(token(&s, &other.exchange(&code)), 400, "invalid_request");
}

/// account-oauth / 换令牌 / 密钥不对
/// 放在 `Authorization: Basic` 里、没给密钥、应用不存在也一样。
#[test]
fn wrong_secret_is_invalid_client() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let good = app.exchange(&approve(&browser, &app.authorize()));
    let basic = format!("Basic {}", STANDARD.encode(format!("{}:wrong", app.id)));

    oauth_error(token(&s, &good.with("client_secret", "wrong")), 401, "invalid_client");
    oauth_error(token(&s, &good.with("client_secret", "")), 401, "invalid_client");
    oauth_error(token(&s, &good.without("client_secret")), 401, "invalid_client");
    oauth_error(token(&s, &good.with("client_id", NO_APP)), 401, "invalid_client");
    let bare = good.without("client_id").without("client_secret");
    oauth_error(token_with(&s, &bare, &[("Authorization", &basic)]), 401, "invalid_client");
    assert!(rows(&browser, "/oauth/tokens").is_empty(), "发了令牌");

    // 刷新也要查密钥，查不过的不能把令牌弄没。
    let old = grant(&s, &browser, &app, "User.Read");
    oauth_error(token(&s, &app.refresh(&old.refresh).with("client_secret", "wrong")), 401, "invalid_client");
    can_read(&s, &old.access, "api/user");
    pair(token(&s, &app.refresh(&old.refresh)));
}

/// account-oauth / 换令牌 / `Authorization: Basic`、JSON 请求体（需求正文和 design D4，没有单独的场景）
#[test]
fn basic_auth_and_json_body() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let secret = app.secret.as_deref().unwrap();
    let basic = format!("Basic {}", STANDARD.encode(format!("{}:{secret}", app.id)));
    let bare = |params: Params| params.without("client_id").without("client_secret");

    let code = approve(&browser, &app.authorize());
    let first = pair(token_with(&s, &bare(app.exchange(&code)), &[("Authorization", &basic)]));
    let second = pair(token_with(&s, &bare(app.refresh(&first.refresh)), &[("Authorization", &basic)]));
    can_read(&s, &second.access, "api/user");

    let body = json!(app.exchange(&approve(&browser, &app.authorize())).0).to_string();
    let headers = [("Content-Type", "application/json")];
    let third = pair(s.http.send("POST", &s.page("oauth/token"), &headers, Some(body.as_bytes())));
    can_read(&s, &third.access, "api/user");
}

/// account-oauth / 换令牌 / PKCE 对不上
/// 对得上的能换；授权时带了、换的时候没给的不行（league 是 `invalid_request`）。
#[test]
fn pkce() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let exchange = || app.exchange(&approve(&browser, &app.authorize().with_challenge()));
    oauth_error(token(&s, &exchange().with("code_verifier", OTHER_VERIFIER)), 400, "invalid_grant");
    // 把 `code_challenge` 当成 `plain` 的原文交上来。
    oauth_error(token(&s, &exchange().with("code_verifier", CHALLENGE)), 400, "invalid_grant");
    oauth_error(token(&s, &exchange()), 400, "invalid_request");
    pair(token(&s, &exchange().with("code_verifier", VERIFIER)));
}

/// account-oauth / 换令牌 / 不支持的模式（design D4，没有单独的场景）
#[test]
fn unsupported_grant_types() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    for kind in ["password", "client_credentials", "no_such_grant"] {
        let params = app.credentials(kind).with("username", "a@example.com").with("password", PASSWORD);
        oauth_error(token(&s, &params), 400, "unsupported_grant_type");
    }
}

/// account-oauth / 换令牌 / 没写 `scope` 的是 `User.Read`（design D2，没有单独的场景）
#[test]
fn default_scope_is_user_read() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let pair = pair(token(&s, &app.exchange(&approve(&browser, &app.authorize()))));
    can_read(&s, &pair.access, "api/user");
    lacks_scope(&s, &pair.access, "api/players");
}

/// account-oauth / 换令牌 / 刷新
#[test]
fn refresh_replaces_both_tokens() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let old = grant(&s, &browser, &app, "User.Read");
    can_read(&s, &old.access, "api/user");

    let new = pair(token(&s, &app.refresh(&old.refresh)));
    can_read(&s, &new.access, "api/user");
    is_dead(&s, &old.access);
    oauth_error(token(&s, &app.refresh(&old.refresh)), 401, "invalid_request");
    can_read(&s, &new.access, "api/user");
    assert_eq!(rows(&browser, "/oauth/tokens").len(), 1, "旧的还列着");

    // 访问令牌不能当刷新令牌，反过来也不行；别的应用不能刷新。
    oauth_error(token(&s, &app.refresh(&new.access)), 401, "invalid_request");
    is_dead(&s, &new.refresh);
    let other = App::create(&browser, CALLBACK);
    oauth_error(token(&s, &other.refresh(&new.refresh)), 401, "invalid_request");
    pair(token(&s, &app.refresh(&new.refresh)));
}

/// account-oauth / 换令牌 / 刷新时想多要权限
#[test]
fn refresh_cannot_widen_scope() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let old = grant(&s, &browser, &app, "User.Read");
    for scope in ["Player.ReadWrite", "User.Read Player.ReadWrite", "No.Such"] {
        // 每次都用新授权的，免得前一次的失败影响后一次。
        let pair = grant(&s, &browser, &app, "User.Read");
        oauth_error(token(&s, &app.refresh(&pair.refresh).with("scope", scope)), 400, "invalid_scope");
    }
    can_read(&s, &old.access, "api/user");
}

/// account-oauth / 换令牌 / 刷新时缩小权限（design D4，没有单独的场景）
#[test]
fn refresh_can_narrow_scope() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let wide = grant(&s, &browser, &app, "User.Read Player.Read");
    can_read(&s, &wide.access, "api/user");
    can_read(&s, &wide.access, "api/players");

    // 不写 `scope` 的和原来一样。
    let same = pair(token(&s, &app.refresh(&wide.refresh)));
    can_read(&s, &same.access, "api/players");
    let narrow = pair(token(&s, &app.refresh(&same.refresh).with("scope", "Player.Read")));
    can_read(&s, &narrow.access, "api/players");
    lacks_scope(&s, &narrow.access, "api/user");
    // 缩小以后不能再变回来。
    let widen = app.refresh(&narrow.refresh).with("scope", "User.Read Player.Read");
    oauth_error(token(&s, &widen), 400, "invalid_scope");
}

/// account-oauth / 换令牌 / 令牌一年过期（design D4，没有单独的场景）
#[test]
fn tokens_expire_after_a_year() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let pair = grant(&s, &browser, &app, "User.Read");
    s.clock.advance(YEAR - 1);
    can_read(&s, &pair.access, "api/user");
    s.clock.advance(2);
    is_dead(&s, &pair.access);
    oauth_error(token(&s, &app.refresh(&pair.refresh)), 401, "invalid_request");
}

/// account-oauth / 换令牌 / 同一个用户对同一个应用最多 20 对（design D4，没有单独的场景）
#[test]
fn oldest_of_too_many_tokens_is_dropped() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let (_, other) = s.normal_user("b@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let others = grant(&s, &other, &app, "User.Read");
    let pairs: Vec<_> = (0..21)
        .map(|_| {
            // 时间错开，才分得出哪个最旧。
            s.clock.advance(1);
            grant(&s, &browser, &app, "User.Read")
        })
        .collect();
    is_dead(&s, &pairs[0].access);
    oauth_error(token(&s, &app.refresh(&pairs[0].refresh)), 401, "invalid_request");
    can_read(&s, &pairs[1].access, "api/user");
    can_read(&s, &pairs[20].access, "api/user");
    assert_eq!(rows(&browser, "/oauth/tokens").len(), 20);
    // 别的用户的不算在一起。
    can_read(&s, &others.access, "api/user");
}

// ---------------------------------------------------------------- 撤销授权

/// account-oauth / 撤销授权 / 撤销
#[test]
fn revoke() {
    let s = installed();
    let (_, owner) = s.normal_user("a@example.com", None);
    let (_, user) = s.normal_user("b@example.com", None);
    let (app, kept) = (App::create(&owner, CALLBACK), App::create(&owner, CALLBACK));
    owner.put(&app.path(), json!({"name": "Revoked App", "redirect": CALLBACK})).expect(200);
    let pair = grant(&s, &user, &app, "User.Read Player.Read");
    let other = grant(&s, &user, &kept, "User.Read");
    can_read(&s, &pair.access, "api/user");

    // 列表照 Passport：应用在 `client` 里。应用的密钥不能给授权的人看，令牌也不能列出来。
    let listed = rows(&user, "/oauth/tokens");
    assert_eq!(listed.len(), 2, "{listed:?}");
    let row = listed.iter().find(|r| r["client"]["name"] == "Revoked App").expect("没有列出授权过的应用");
    let mut scopes: Vec<_> = row["scopes"].as_array().expect("没有 scopes").iter().map(string).collect();
    scopes.sort();
    assert_eq!(scopes, ["Player.Read", "User.Read"]);
    let text = json!(listed).to_string();
    for secret in [app.secret.as_deref().unwrap(), kept.secret.as_deref().unwrap(), &pair.access, &pair.refresh] {
        assert!(!text.contains(secret), "列表里有密钥或令牌：{text}");
    }
    assert!(rows(&owner, "/oauth/tokens").is_empty(), "应用的主人看到了别人的授权");

    // 只能撤销自己的，要防跨站令牌。
    let path = format!("/oauth/tokens/{}", id_of(row));
    owner.delete(&path, json!({})).expect(404);
    user.send("DELETE", &path, &[], None).expect(419);
    s.browser().get("/oauth/tokens").expect(401);
    can_read(&s, &pair.access, "api/user");

    user.delete(&path, json!({})).expect(204);
    is_dead(&s, &pair.access);
    oauth_error(token(&s, &app.refresh(&pair.refresh)), 401, "invalid_request");
    assert_eq!(rows(&user, "/oauth/tokens").len(), 1);
    can_read(&s, &other.access, "api/user");
}

/// account-oauth / 撤销授权 / 改密码不撤销（design D4，没有单独的场景）
#[test]
fn changing_password_keeps_tokens() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let app = App::create(&browser, CALLBACK);
    let pair = grant(&s, &browser, &app, "User.Read");
    let change = json!({"action": "password", "current_password": PASSWORD, "new_password": "another good password"});
    browser.post("/user/profile", change).ok();
    assert!(!browser.is_logged_in());
    can_read(&s, &pair.access, "api/user");
}
