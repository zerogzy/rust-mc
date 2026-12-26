//! 能力 `account-web` 的场景测试：页面里的文字不会变成代码；每个页面都能打开，引用的静态文件都在。
//! 列表是脚本取 JSON 画的，这里不跑脚本，只看服务器直接出的 HTML 和 JSON 的 `Content-Type`。

mod common;
#[path = "common/web.rs"]
mod web;

use std::collections::BTreeSet;

use account_server::{NewUser, Permission};
use common::*;
use serde_json::{Value, json};
use web::*;

/// 没登录就能看的页面。
const GUEST_PAGES: [&str; 4] = ["/", "/auth/login", "/auth/register", "/skinlib"];
/// 登录以后看的页面。
const USER_PAGES: [&str; 10] = [
    "/",
    "/user",
    "/user/reports",
    "/user/profile",
    "/user/player",
    "/user/closet",
    "/user/ygg",
    "/user/ygg-log",
    "/skinlib",
    "/skinlib/upload",
];
/// 管理员看的页面。
const ADMIN_PAGES: [&str; 11] = [
    "/admin",
    "/admin/users",
    "/admin/players",
    "/admin/reports",
    "/admin/i18n",
    "/admin/customize",
    "/admin/score",
    "/admin/options",
    "/admin/resource",
    "/admin/status",
    "/admin/ygg-log",
];

/// 规格场景里的昵称。
const NICKNAME: &str = "<img src=x onerror=alert(1)>";
/// 更难缠的一段：先闭合双引号或单引号的属性，再闭合 `<script>`，再开新标签。没有空白，角色名也能用。
const PAYLOAD: &str = "\"'/data-rmc-test=1/></script><img/src=x/onerror=alert(1)>";

// ---------------------------------------------------------------- 打开页面

/// 打开一个页面，断言 200、`text/html`、有标题、有防跨站令牌，返回 HTML。
#[track_caller]
fn open(browser: &Browser, path: &str) -> String {
    let reply = browser.page(path);
    assert_eq!(reply.status, 200, "{path}：{}", reply.text());
    let kind = reply.header("content-type").unwrap_or_else(|| panic!("{path} 没有 Content-Type"));
    assert!(kind.starts_with("text/html"), "{path}：{kind}");
    let html = reply.text();
    let title = html.split_once("<title>").and_then(|(_, rest)| rest.split_once("</title>"));
    let (title, _) = title.unwrap_or_else(|| panic!("{path} 没有 <title>：{html}"));
    assert!(!title.trim().is_empty(), "{path} 的 <title> 是空的");
    csrf_token(&html);
    html
}

/// 用普通用户传一张公开的皮肤，返回编号。用户是 `<player>@example.com`。
#[track_caller]
fn public_skin(s: &TestServer, player: &str) -> u64 {
    let email = format!("{player}@example.com");
    s.create(&email, Some(player), Permission::Normal);
    let session = s.login(&email);
    s.upload(Some(&session.access), session.uuid(), "skin", None, &Image::pattern(64, 64, 1).png()).expect_empty();
    // 服务器里只有这一份材质，编号从几开始没写，在前几个里找。
    s.set_option("allow_downloading_texture", "true");
    let tid = (0..10).find(|tid| s.get_page(&format!("raw/{tid}")).status == 200).expect("找不到刚传的材质的编号");
    // 游戏接口传的是私有的，改成公开。
    s.log_in(&email).put(&format!("/texture/{tid}/privacy"), json!({})).ok();
    tid
}

/// 装好的服务器上的全部页面：(路径, HTML)，每页都过了 [`open`] 的检查。
#[track_caller]
fn all_pages(s: &TestServer) -> Vec<(String, String)> {
    let tid = public_skin(s, "Steve");
    let show = format!("/skinlib/show/{tid}");
    let (guest, user, admin) = (s.browser(), s.log_in("Steve@example.com"), s.super_admin());
    let visits = GUEST_PAGES.iter().map(|&path| (&guest, path));
    let visits = visits.chain(USER_PAGES.iter().map(|&path| (&user, path)));
    let visits = visits.chain(ADMIN_PAGES.iter().map(|&path| (&admin, path)));
    let visits = visits.chain([(&guest, show.as_str()), (&user, show.as_str())]);
    visits.map(|(browser, path)| (path.to_owned(), open(browser, path))).collect()
}

/// account-web / 每个页面都能打开（tasks 6.1，没有单独的场景）
#[test]
fn every_page_opens() {
    let s = installed();
    all_pages(&s);
}

/// account-web / 安装向导的页面能打开（tasks 6.1，没有单独的场景）
#[test]
fn setup_page_opens() {
    let s = TestServer::new();
    open(&s.browser(), "/setup");
}

// ---------------------------------------------------------------- 静态文件

/// 页面里引用的 `/static/` 下的网址，带着查询串。
fn static_files(root: &str, html: &str) -> BTreeSet<String> {
    html.split(['"', '\''])
        .map(|piece| piece.strip_prefix(root).unwrap_or(piece))
        .filter(|piece| piece.starts_with("/static/"))
        .map(|piece| piece.replace("&amp;", "&"))
        .collect()
}

/// 每个页面都引用了静态文件（样式和脚本都在那里，design D1），每个都取得到、能长期缓存。
#[track_caller]
fn check_static_files(s: &TestServer, pages: &[(String, String)]) {
    let root = s.page("");
    let root = root.trim_end_matches('/');
    let mut all = BTreeSet::new();
    for (path, html) in pages {
        let files = static_files(root, html);
        assert!(!files.is_empty(), "{path} 没有引用静态文件：{html}");
        all.extend(files);
    }
    for file in all {
        let reply = s.browser().get(&file);
        assert_eq!(reply.status, 200, "{file}");
        assert!(!reply.body.is_empty(), "{file} 是空的");
        let cache = reply.header("cache-control").unwrap_or_else(|| panic!("{file} 没有 Cache-Control"));
        let max_age = cache.split(',').find_map(|p| p.trim().strip_prefix("max-age=")).and_then(|n| n.parse::<i64>().ok());
        assert!(max_age.is_some_and(|n| n >= DAY), "{file} 不是长期缓存：{cache}");
    }
}

/// account-web / 引用的静态文件都在（tasks 6.1、design D1，没有单独的场景）
#[test]
fn static_files_exist() {
    let s = installed();
    check_static_files(&s, &all_pages(&s));
}

/// account-web / 安装向导引用的静态文件都在（没装过时静态文件不转到 `/setup`，design D9）
#[test]
fn setup_static_files_exist() {
    let s = TestServer::new();
    let html = open(&s.browser(), "/setup");
    check_static_files(&s, &[("/setup".to_owned(), html)]);
}

// ---------------------------------------------------------------- 语言、深色模式、跳转

/// account-web / 语言 / 五种语言都能打开同一页（需求正文，没有单独的场景）
/// 认语言用各自的 `auth.login.title`，互相不包含。
#[test]
fn five_languages() {
    const TITLES: [(&str, &str); 5] =
        [("zh_CN", "登录"), ("zh_TW", "登入"), ("en", "Log In"), ("es_ES", "Iniciar sesión"), ("ru_RU", "Вход")];
    let s = installed();
    s.create("a@example.com", None, Permission::Normal);
    for (lang, _) in TITLES {
        let html = open(&s.browser(), &format!("/auth/login?lang={lang}"));
        for (other, title) in TITLES {
            assert_eq!(html.contains(title), other == lang, "lang={lang}，找 {other} 的“{title}”：{html}");
        }
        open(&s.log_in("a@example.com"), &format!("/user?lang={lang}"));
    }
}

/// `<html>` 标签上有没有 `class="dark"`。
#[track_caller]
fn is_dark(html: &str) -> bool {
    let (_, rest) = html.split_once("<html").unwrap_or_else(|| panic!("没有 <html>：{html}"));
    rest.split('>').next().unwrap().contains("class=\"dark\"")
}

/// account-web / 深色模式（没有单独的场景）
/// 记在用户身上、再发一次换回来，照 `UserController::toggleDarkMode`。
#[test]
fn dark_mode() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let (_, other) = s.normal_user("b@example.com", None);
    let toggle = || {
        let reply = browser.put("/user/dark-mode", json!({}));
        assert!((200..300).contains(&reply.status), "状态 {}：{}", reply.status, reply.text());
    };
    assert!(!is_dark(&open(&browser, "/user")), "默认就是深色");
    toggle();
    assert!(is_dark(&open(&browser, "/user")));
    assert!(is_dark(&open(&browser, "/skinlib")), "别的页面没有变");
    assert!(is_dark(&open(&s.log_in("a@example.com"), "/user")), "重新登录后没了");
    assert!(!is_dark(&open(&other, "/user")), "别的用户也变了");
    toggle();
    assert!(!is_dark(&open(&browser, "/user")), "换不回来");
}

/// account-web / `/.well-known/change-password`（照 `routes/web.php`，没有单独的场景）
#[test]
fn change_password_address() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    browser.page("/.well-known/change-password").redirects_to("/user/profile");
}

// ---------------------------------------------------------------- 页面里的文字不会变成代码

/// 每个标签里引号外面的文字：标签名、属性名、没加引号的值。`<script>`、`<style>` 里面的不看。
/// 引号照 HTML 的规则，只有紧跟在 `=` 后面才算开始一个值。
fn bare_tags(html: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if !rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
            continue;
        }
        let (mut bare, mut quote, mut after_equals, mut end) = (String::new(), None, false, rest.len());
        for (i, c) in rest.char_indices() {
            if let Some(q) = quote {
                if c == q {
                    quote = None;
                }
            } else if after_equals && (c == '"' || c == '\'') {
                quote = Some(c);
                after_equals = false;
            } else if c == '>' {
                end = i;
                break;
            } else {
                bare.push(c);
                after_equals = c == '=' || (after_equals && c.is_whitespace());
            }
        }
        rest = &rest[end..];
        for name in ["script", "style"] {
            if bare.split_whitespace().next() == Some(name) {
                rest = rest.find(&format!("</{name}")).map_or("", |at| &rest[at..]);
            }
        }
        tags.push(bare);
    }
    tags
}

/// 上面那个函数自己对不对：转义过的不报，从属性里跑出来的能看出来。
#[test]
fn bare_tags_sees_broken_attributes() {
    let leaks = |html: &str| bare_tags(html).iter().any(|tag| tag.contains("data-rmc-test"));
    let escaped = PAYLOAD.replace('"', "&quot;").replace('\'', "&#39;").replace('<', "&lt;").replace('>', "&gt;");
    assert!(!leaks(&format!("<p title=\"{escaped}\" class='{escaped}'>{escaped}</p>")));
    let only_brackets = PAYLOAD.replace('<', "&lt;").replace('>', "&gt;");
    assert!(!leaks(&format!("<p>{only_brackets}</p>")), "文字里的引号不用转义");
    assert!(leaks(&format!("<p title=\"{only_brackets}\">")));
    assert!(leaks(&format!("<p title='{only_brackets}'>")));
    assert!(!leaks("<script>let a = '<b data-rmc-test=1>';</script><p>"));
}

/// 断言页面源码里没有没转义的 [`NICKNAME`]、[`PAYLOAD`]。
#[track_caller]
fn assert_escaped(path: &str, html: &str) {
    for raw in ["<img src=x", "<img/src=x"] {
        assert!(!html.contains(raw), "{path} 里有没转义的标签：{html}");
    }
    for tag in bare_tags(html) {
        assert!(!tag.contains("data-rmc-test"), "{path} 里从属性的引号里跑出来了：<{tag}>");
    }
}

/// 用两个浏览器把登录后的页面和 `tid` 的详情都打开一遍，管理员再打开后台，每页都断言转义了。
#[track_caller]
fn assert_all_escaped(user: &Browser, admin: &Browser, tid: u64) {
    let show = format!("/skinlib/show/{tid}");
    for browser in [user, admin] {
        for path in USER_PAGES.into_iter().chain([show.as_str()]) {
            assert_escaped(path, &open(browser, path));
        }
    }
    for path in ADMIN_PAGES {
        assert_escaped(path, &open(admin, path));
    }
}

/// JSON 里有没有一条字符串正好是 `text`。
fn has_string(value: &Value, text: &str) -> bool {
    match value {
        Value::String(s) => s == text,
        Value::Array(items) => items.iter().any(|v| has_string(v, text)),
        Value::Object(fields) => fields.values().any(|v| has_string(v, text)),
        _ => false,
    }
}

/// 断言列表接口的 `Content-Type` 是 JSON，直接打开也不会当成网页；里面原样有 `text`，证明真的测到了。
#[track_caller]
fn assert_json_list(browser: &Browser, path: &str, text: &str) {
    // 像直接在地址栏里打开那样，也要是 JSON。
    for reply in [browser.get(path), browser.page(path)] {
        assert_eq!(reply.status, 200, "{path}：{}", reply.text());
        let kind = reply.header("content-type").unwrap_or_else(|| panic!("{path} 没有 Content-Type"));
        assert!(kind.starts_with("application/json"), "{path}：{kind}");
        let body = reply.json();
        assert!(has_string(&body, text), "{path} 里没有 {text}：{body}");
    }
}

/// account-web / 页面里的文字不会变成代码 / 带标签的昵称
#[test]
fn nickname_with_a_tag() {
    let s = installed();
    let new = NewUser { email: "a@example.com", password: PASSWORD, nickname: NICKNAME, player: None, ip: None };
    s.site().register(new).unwrap_or_else(|e| panic!("注册：{e}"));
    let html = open(&s.log_in("a@example.com"), "/user");
    assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;"), "页面里没有转义后的昵称：{html}");
    assert_escaped("/user", &html);
}

/// account-web / 页面里的文字不会变成代码 / 带标签的昵称
/// 每个页面都看，包括昵称难缠的管理员看的后台，和别人看他传的材质。
#[test]
fn nickname_is_escaped_everywhere() {
    let s = installed();
    let tid = public_skin(&s, "Steve");
    let (user, admin) = (s.log_in("Steve@example.com"), s.super_admin());
    for browser in [&user, &admin] {
        browser.post("/user/profile", json!({"action": "nickname", "new_nickname": PAYLOAD})).ok();
    }
    assert_all_escaped(&user, &admin, tid);
    let show = format!("/skinlib/show/{tid}");
    assert_escaped(&show, &open(&s.browser(), &show));
    assert_json_list(&admin, "/admin/users/list", PAYLOAD);
}

/// account-web / 页面里的文字不会变成代码 / 角色名（需求正文，没有单独的场景）
#[test]
fn player_name_is_escaped() {
    let s = installed();
    let tid = public_skin(&s, "Steve");
    s.set_option("player_name_rule", "utf8");
    s.set_option("player_name_length_max", "255");
    let (user, admin) = (s.log_in("Steve@example.com"), s.super_admin());
    user.post("/user/player", json!({"name": PAYLOAD})).ok();
    assert_all_escaped(&user, &admin, tid);
    assert_json_list(&user, "/user/player/list", PAYLOAD);
    assert_json_list(&admin, "/admin/players/list", PAYLOAD);
}

/// account-web / 页面里的文字不会变成代码 / 材质名（需求正文，没有单独的场景）
/// 皮肤库里的名字和衣柜里自己起的名字都算。
#[test]
fn texture_name_is_escaped() {
    let s = installed();
    let tid = public_skin(&s, "Steve");
    let (user, admin) = (s.log_in("Steve@example.com"), s.super_admin());
    user.put(&format!("/texture/{tid}/name"), json!({"name": PAYLOAD})).ok();
    admin.post("/user/closet", json!({"tid": tid, "name": PAYLOAD})).ok();
    assert_all_escaped(&user, &admin, tid);
    let show = format!("/skinlib/show/{tid}");
    assert_escaped(&show, &open(&s.browser(), &show));
    assert_json_list(&s.browser(), "/skinlib/list", PAYLOAD);
    assert_json_list(&admin, "/user/closet/list", PAYLOAD);
}

/// account-web / 页面里的文字不会变成代码 / 举报原因（需求正文，没有单独的场景）
#[test]
fn report_reason_is_escaped() {
    let s = installed();
    let tid = public_skin(&s, "Steve");
    let (_, reporter) = s.normal_user("b@example.com", None);
    reporter.post("/skinlib/report", json!({"tid": tid, "reason": PAYLOAD})).ok();
    let admin = s.super_admin();
    assert_all_escaped(&reporter, &admin, tid);
    assert_json_list(&admin, "/admin/reports/list", PAYLOAD);
}

// ---------------------------------------------------------------- 没有的网址

/// account-web / 没有的网址：浏览器打开得到出错页，照它选的语言；不要 HTML 的照旧是空的 404
#[test]
fn missing_page_shows_an_error_page() {
    let s = installed();
    let browser = s.browser();
    let reply = browser.page("/nothing/here");
    assert_eq!(reply.status, 404);
    let html = reply.text();
    assert!(html.contains("<title>") && html.contains("/static/app.css"), "{html}");
    assert!(browser.get("/nothing/here").expect(404).text().is_empty());

    let page_in = |lang: &str| {
        browser.page(&format!("/?lang={lang}"));
        browser.page("/nothing/here").text()
    };
    assert!(page_in("en").contains(r#"<html lang="en""#));
    assert!(page_in("ru_RU").contains(r#"<html lang="ru-RU""#));
}
