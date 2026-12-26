//! 能力 `account-web` 的场景测试，第一部分：网页接口的格式、登录、验证码、注册、安装向导、换语言。
//! 每条起一个真的服务器，像浏览器那样请求它。时间都用手动时钟拨，不真的等。

mod common;
#[path = "common/web.rs"]
mod web;

use account_server::Permission;
use common::*;
use serde_json::{Value, json};
use web::*;

const HOUR: i64 = 60 * 60;
/// 不是任何人的密码，长度合格。
const WRONG: &str = "wrong password";
/// 测试里现写的假私钥。
const FAKE_SECRET: &str = "rmc-test-recaptcha-secret";

/// 用昵称注册的请求体，密码是 [`PASSWORD`]。
fn with_nickname(email: &str, captcha: &str) -> Value {
    json!({"email": email, "password": PASSWORD, "nickname": "newbie", "captcha": captcha})
}

/// 用角色名注册的请求体，密码是 [`PASSWORD`]。
fn with_player(email: &str, player: &str, captcha: &str) -> Value {
    json!({"email": email, "password": PASSWORD, "player_name": player, "captcha": captcha})
}

/// 取一张验证码，用昵称注册。
#[track_caller]
fn register(s: &impl WebHost, browser: &Browser, email: &str) -> WebReply {
    let captcha = s.captcha(browser);
    browser.post("/auth/register", with_nickname(email, &captcha))
}

/// 用户现在的积分。
#[track_caller]
fn score(browser: &Browser) -> i64 {
    let body = browser.get("/user/score-info").expect(200).json();
    body["user"]["score"].as_i64().unwrap_or_else(|| panic!("没有 user.score：{body}"))
}

/// 错 4 次密码，断言每次都还没要验证码。
#[track_caller]
fn fail_four_times(browser: &Browser, email: &str) {
    for _ in 0..4 {
        browser.try_log_in(email, WRONG).refused();
    }
}

// ---------------------------------------------------------------- 网页接口的格式

/// account-web / 网页接口的格式 / 没带防跨站令牌
#[test]
fn sign_without_token_is_419() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let before = score(&browser);
    browser.post_without_token("/user/sign", json!({})).expect(419);
    assert_eq!(score(&browser), before, "积分变了");
}

/// account-web / 网页接口的格式 / 没带防跨站令牌
/// 令牌不对也不行；放在头里、放在 `_token` 字段里都行；登录和注册也要带（design D3）。
#[test]
fn csrf_token_is_checked() {
    let s = installed();
    s.create("a@example.com", None, Permission::Normal);
    let browser = s.browser().with_header("Accept-Language", "en");
    let token = browser.token();
    let login = json!({"identification": "a@example.com", "password": PASSWORD, "keep": false});

    let reply = browser.post_without_token("/auth/login", login.clone()).expect(419);
    assert!(reply.text().contains("Token does not match"), "{}", reply.text());
    browser.post_without_token("/auth/register", json!({})).expect(419);
    let wrong = "0".repeat(token.len());
    browser.send_json("POST", "/auth/login", &[("X-CSRF-TOKEN", &wrong)], login.clone()).expect(419);
    // 别的会话的令牌也不行。
    let other = s.browser().token();
    browser.send_json("POST", "/auth/login", &[("X-CSRF-TOKEN", &other)], login.clone()).expect(419);
    assert!(!browser.is_logged_in());

    // 上面打开 /user 可能换了会话，令牌重新取。
    let mut with_field = login;
    with_field["_token"] = json!(browser.token());
    browser.post_without_token("/auth/login", with_field).ok();

    browser.post_without_token("/auth/logout", json!({})).expect(419);
    assert!(browser.is_logged_in(), "没带令牌也登出了");
    browser.post("/auth/logout", json!({})).ok();
    assert!(!browser.is_logged_in());
}

/// account-web / 网页接口的格式 / 没登录
#[test]
fn anonymous_json_request_is_401() {
    let s = installed();
    s.browser().get("/user/player/list").expect(401);
    // 要页面的转到登录页。
    s.browser().page("/user").redirects_to("/auth/login");
}

/// account-web / 网页接口的格式 / 登录后回到原来的页
#[test]
fn login_returns_to_requested_page() {
    let s = installed();
    s.create("a@example.com", None, Permission::Normal);
    let browser = s.browser();
    browser.page("/user/closet").redirects_to("/auth/login");
    let body = browser.try_log_in("a@example.com", PASSWORD).ok();
    assert_eq!(body["data"]["redirectTo"], "/user/closet", "{body}");
}

/// account-web / 网页接口的格式 / 字段不对回 422（需求正文，没有单独的场景）
#[test]
fn missing_fields_are_422() {
    let s = installed();
    let browser = s.browser();
    browser.post("/auth/login", json!({"password": PASSWORD})).invalid("identification");
    browser.post("/auth/login", json!({"identification": SUPER_EMAIL})).invalid("password");
}

/// account-web / 网页接口的格式 / 权限不够回 403（需求正文，没有单独的场景）
#[test]
fn normal_user_cannot_open_admin() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    browser.page("/admin").expect(403);
    s.super_admin().page("/admin").expect(200);
}

// ---------------------------------------------------------------- 网页登录

/// account-web / 网页登录 / 用角色名登录
#[test]
fn login_with_player_name() {
    let s = installed();
    s.create("a@example.com", Some("Steve"), Permission::Normal);
    let browser = s.browser();
    browser.token();
    let visitor = browser.session().expect("取了令牌却没有会话");
    let reply = browser.try_log_in("Steve", PASSWORD);
    let cookies = reply.headers("set-cookie").join("\n");
    reply.ok();
    assert_ne!(browser.session().expect("登录后没有会话"), visitor, "登录后没有换会话号");
    assert!(browser.is_logged_in());

    // cookie 的属性照 design D2；这里是 http，不该有 Secure。
    let line = cookies.lines().find(|l| l.starts_with(SESSION)).expect("登录没有发会话 cookie").to_lowercase();
    let attributes: Vec<_> = line.split(';').map(str::trim).skip(1).collect();
    assert!(attributes.contains(&"httponly"), "{line}");
    assert!(attributes.contains(&"samesite=lax"), "{line}");
    assert!(!attributes.contains(&"secure"), "{line}");
}

/// account-web / 网页登录 / 用邮箱登录、密码不对（需求正文，没有单独的场景）
#[test]
fn login_with_email() {
    let s = installed();
    s.create("a@example.com", None, Permission::Normal);
    let browser = s.browser();
    browser.try_log_in("a@example.com", WRONG).refused();
    assert!(!browser.is_logged_in());
    browser.try_log_in("a@example.com", PASSWORD).ok();
    assert!(browser.is_logged_in());
}

/// account-web / 网页登录 / 错多了要验证码
#[test]
fn captcha_after_four_failures() {
    let s = installed();
    s.create("a@example.com", None, Permission::Normal);
    let browser = s.browser();
    fail_four_times(&browser, "a@example.com");
    browser.try_log_in("a@example.com", PASSWORD).invalid("captcha");
    assert!(!browser.is_logged_in());

    // 填对验证码就能登录。
    let captcha = s.captcha(&browser);
    let login = json!({"identification": "a@example.com", "password": PASSWORD, "keep": false, "captcha": captcha});
    browser.post("/auth/login", login).ok();
    assert!(browser.is_logged_in());
}

/// account-web / 网页登录 / 错多了要验证码
/// 次数按地址算：换个浏览器一样要，换个地址不用；一小时后不再要。
#[test]
fn failures_are_counted_per_address_for_an_hour() {
    let s = WebServer::start(|c| c.trust_proxy = true);
    s.install();
    s.create("a@example.com", None, Permission::Normal);
    let from = |ip: &str| s.browser().from_address(ip);
    fail_four_times(&from("192.0.2.1"), "a@example.com");

    from("192.0.2.1").try_log_in("a@example.com", PASSWORD).invalid("captcha");
    from("192.0.2.2").try_log_in("a@example.com", PASSWORD).ok();

    s.clock.advance(HOUR - 60);
    from("192.0.2.1").try_log_in("a@example.com", PASSWORD).invalid("captcha");
    s.clock.advance(61);
    from("192.0.2.1").try_log_in("a@example.com", PASSWORD).ok();
}

/// account-web / 网页登录 / 改密码后旧会话失效
#[test]
fn changing_password_ends_all_sessions() {
    let s = installed();
    let (_, first) = s.normal_user("a@example.com", None);
    let second = s.log_in("a@example.com");
    // 留一份改之前的 cookie：响应里就算删了 cookie，旧的会话号自己也得作废。
    let copy = first.clone();
    assert!(first.is_logged_in() && second.is_logged_in() && copy.is_logged_in());

    let new = "another good password";
    first.post("/user/profile", json!({"action": "password", "current_password": PASSWORD, "new_password": new})).ok();
    for browser in [&first, &second, &copy] {
        browser.page("/user").redirects_to("/auth/login");
    }
    assert!(!s.can_log_in("a@example.com", PASSWORD));
    assert!(s.can_log_in("a@example.com", new));
}

/// account-web / 网页登录 / 登出、封禁后会话失效（需求正文，没有单独的场景）
#[test]
fn logout_and_ban_end_sessions() {
    let s = installed();
    let (uid, browser) = s.normal_user("a@example.com", None);
    let copy = browser.clone();
    assert!(copy.is_logged_in());
    browser.post("/auth/logout", json!({})).ok();
    assert!(!browser.is_logged_in());
    assert!(!copy.is_logged_in(), "登出后旧的会话号还能用");

    let browser = s.log_in("a@example.com");
    s.site().set_permission(uid, Permission::Banned).unwrap();
    // 解封以后再看：会话是真的没了，不只是封禁期间进不去。
    s.site().set_permission(uid, Permission::Normal).unwrap();
    assert!(!browser.is_logged_in(), "封禁没有作废会话");
}

/// account-web / 网页登录 / 改邮箱、删号后会话失效（需求正文，没有单独的场景）
#[test]
fn changing_email_and_deleting_end_sessions() {
    let s = installed();
    let (_, first) = s.normal_user("a@example.com", None);
    let second = s.log_in("a@example.com");
    first.post("/user/profile", json!({"action": "email", "email": "b@example.com", "password": PASSWORD})).ok();
    assert!(!first.is_logged_in() && !second.is_logged_in(), "改邮箱没有作废会话");

    let first = s.log_in("b@example.com");
    let second = s.log_in("b@example.com");
    first.post("/user/profile", json!({"action": "delete", "password": PASSWORD})).ok();
    assert!(!first.is_logged_in() && !second.is_logged_in(), "删号没有作废会话");
}

/// account-web / 网页登录 / `keep`（需求正文，没有单独的场景）
/// 期限照 design D2：没勾的 2 小时没用过期，勾了的 400 天。
#[test]
fn keep_survives_closing_the_browser() {
    let s = installed();
    s.create("a@example.com", None, Permission::Normal);
    let log_in = |keep: bool| {
        let browser = s.browser();
        let login = json!({"identification": "a@example.com", "password": PASSWORD, "keep": keep});
        browser.post("/auth/login", login).ok();
        browser
    };

    let closed = log_in(false);
    closed.reopen();
    assert!(!closed.is_logged_in(), "没勾记住我，关掉浏览器会话还在");
    let kept = log_in(true);
    kept.reopen();
    assert!(kept.is_logged_in(), "勾了记住我，关掉浏览器会话没了");

    let (used, idle, untouched) = (log_in(false), log_in(false), log_in(true));
    s.clock.advance(HOUR + HOUR / 2);
    assert!(used.is_logged_in());
    s.clock.advance(HOUR);
    assert!(used.is_logged_in(), "一直在用的会话过期了");
    assert!(!idle.is_logged_in(), "2 小时没用的会话还在");

    s.clock.advance(399 * DAY);
    assert!(kept.is_logged_in(), "不到 400 天就过期了");
    s.clock.advance(DAY);
    assert!(!untouched.is_logged_in(), "过了 400 天还在");
}

// ---------------------------------------------------------------- 验证码

/// account-web / 验证码 / 图片不缓存（需求正文，没有单独的场景）
/// 大小和字数照 design D5。
#[test]
fn captcha_is_an_uncached_image() {
    let s = installed();
    let browser = s.browser();
    let reply = browser.get("/auth/captcha").expect(200);
    assert_eq!(reply.header("content-type"), Some("image/png"));
    let cache = reply.header("cache-control").expect("没有 Cache-Control");
    assert!(cache.contains("no-store"), "{cache}");
    let image = Image::decode(&reply.body);
    assert_eq!((image.width, image.height), (100, 34));
    let answer = s.site().captcha_answer(&browser.session().expect("没有会话")).expect("没有答案");
    assert_eq!(answer.chars().count(), 4, "{answer}");
}

/// account-web / 验证码 / 答案只能用一次
#[test]
fn captcha_answer_works_once() {
    let s = installed();
    s.set_option("register_with_player_name", "false");
    let browser = s.browser();
    let captcha = s.captcha(&browser);
    browser.post("/auth/register", with_nickname("a@example.com", &captcha)).ok();
    // 注册成功就登录了，先登出才能再注册。
    browser.post("/auth/logout", json!({})).ok();
    browser.post("/auth/register", with_nickname("b@example.com", &captcha)).invalid("captcha");
    assert!(!s.can_log_in("b@example.com", PASSWORD), "不该建账号");
}

/// account-web / 验证码 / 答案只能用一次
/// 上一条中间换过会话，这条在同一个会话里用两次：第一次验证码对、角色名被占，没注册成也算用过。
#[test]
fn captcha_answer_works_once_in_one_session() {
    let s = installed();
    s.set_option("register_with_player_name", "true");
    s.create("a@example.com", Some("Steve"), Permission::Normal);
    let browser = s.browser();
    let captcha = s.captcha(&browser);
    let session = browser.session();
    browser.post("/auth/register", with_player("b@example.com", "Steve", &captcha)).refused();
    assert_eq!(browser.session(), session, "没登录不该换会话，这条测不到要测的");
    browser.post("/auth/register", with_player("c@example.com", "Alex", &captcha)).invalid("captcha");
    assert!(!s.can_log_in("c@example.com", PASSWORD), "不该建账号");
}

/// account-web / 验证码 / 不对的答案、不分大小写（需求正文，没有单独的场景）
#[test]
fn captcha_ignores_case() {
    let s = installed();
    s.set_option("register_with_player_name", "false");
    let browser = s.browser();
    let captcha = s.captcha(&browser);
    browser.post("/auth/register", with_nickname("a@example.com", &format!("{captcha}x"))).invalid("captcha");
    assert!(!s.can_log_in("a@example.com", PASSWORD), "不该建账号");

    // 全是数字的答案分不出大小写，换一张有字母的。
    let captcha = (0..100)
        .map(|_| s.captcha(&browser))
        .find(|c| c.chars().any(|c| c.is_ascii_alphabetic()))
        .expect("一百张验证码里都没有字母");
    let swapped: String = captcha
        .chars()
        .map(|c| if c.is_ascii_uppercase() { c.to_ascii_lowercase() } else { c.to_ascii_uppercase() })
        .collect();
    assert_ne!(swapped, captcha);
    browser.post("/auth/register", with_nickname("a@example.com", &swapped)).ok();
}

/// account-web / 验证码 / reCAPTCHA 核对不通过
#[test]
fn recaptcha_refused() {
    let recaptcha = FakeRecaptcha::start(false);
    let s = WebServer::start(|c| c.recaptcha_url = recaptcha.url());
    s.install();
    s.set_option("register_with_player_name", "false");
    s.set_option("recaptcha_secretkey", FAKE_SECRET);
    s.browser().post("/auth/register", with_nickname("a@example.com", "browser-answer")).invalid("captcha");
    assert!(!s.can_log_in("a@example.com", PASSWORD), "不该建账号");

    // 真的去核对了，字段照 app/Rules/Captcha.php。
    let requests = recaptcha.requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    let fields: Vec<_> = requests[0].split('&').collect();
    assert!(fields.contains(&format!("secret={FAKE_SECRET}").as_str()), "{fields:?}");
    assert!(fields.contains(&"response=browser-answer"), "{fields:?}");
}

/// account-web / 验证码 / reCAPTCHA 核对通过、连不上（需求正文，没有单独的场景）
#[test]
fn recaptcha_accepted_or_unreachable() {
    let recaptcha = FakeRecaptcha::start(true);
    for (url, accepted) in [(recaptcha.url(), true), (FakeRecaptcha::unreachable_url(), false)] {
        let s = WebServer::start(|c| c.recaptcha_url = url);
        s.install();
        s.set_option("register_with_player_name", "false");
        s.set_option("recaptcha_secretkey", FAKE_SECRET);
        let reply = s.browser().post("/auth/register", with_nickname("a@example.com", "browser-answer"));
        if accepted {
            reply.ok();
        } else {
            reply.invalid("captcha");
        }
        assert_eq!(s.can_log_in("a@example.com", PASSWORD), accepted);
    }
    assert_eq!(recaptcha.requests().len(), 1);
}

// ---------------------------------------------------------------- 网页注册

/// account-web / 网页注册 / 用角色名注册
#[test]
fn register_with_player_name() {
    let s = installed();
    s.set_option("register_with_player_name", "true");
    let browser = s.browser();
    let captcha = s.captcha(&browser);
    browser.post("/auth/register", with_player("a@example.com", "Alex", &captcha)).ok();
    assert!(browser.is_logged_in(), "注册后没有登录");
    assert!(s.find("Alex").is_some(), "没有建角色");
    // 角色是这个账号的。
    assert_eq!(s.login("a@example.com").selected.expect("账号没有角色").1, "Alex");
}

/// account-web / 网页注册 / 照站点设置要求昵称或角色名（需求正文，没有单独的场景）
#[test]
fn register_requires_what_the_site_asks_for() {
    let s = installed();
    for (option, field) in [("true", "player_name"), ("false", "nickname")] {
        s.set_option("register_with_player_name", option);
        let browser = s.browser();
        let captcha = s.captcha(&browser);
        let body = json!({"email": "a@example.com", "password": PASSWORD, "captcha": captcha});
        browser.post("/auth/register", body).invalid(field);
    }
    assert!(!s.can_log_in("a@example.com", PASSWORD), "不该建账号");

    let browser = s.browser();
    register(&s, &browser, "a@example.com").ok();
    assert!(browser.is_logged_in(), "注册后没有登录");
}

/// account-web / 网页注册 / 每个地址的上限
#[test]
fn registrations_per_address() {
    let s = WebServer::start(|c| c.trust_proxy = true);
    s.install();
    s.set_option("register_with_player_name", "false");
    s.set_option("regs_per_ip", "1");
    let from = |ip: &str| s.browser().from_address(ip);
    register(&s, &from("192.0.2.1"), "a@example.com").ok();
    register(&s, &from("192.0.2.1"), "b@example.com").refused();
    assert!(!s.can_log_in("b@example.com", PASSWORD), "不该建账号");
    // 别的地址不受影响。
    register(&s, &from("192.0.2.2"), "c@example.com").ok();
}

/// account-web / 网页注册 / 关掉注册（需求正文，没有单独的场景）
/// 用什么状态码拒绝规格没写，只断言页面打不开、接口没成功、没建账号。
#[test]
fn registration_closed() {
    let s = installed();
    s.set_option("register_with_player_name", "false");
    s.browser().page("/auth/register").expect(200);
    s.set_option("allow_registration", "false");
    let browser = s.browser();
    assert_ne!(browser.page("/auth/register").status, 200, "注册页还能打开");
    let reply = register(&s, &browser, "a@example.com");
    assert!(!reply.succeeded(), "{}", reply.text());
    assert!(!s.can_log_in("a@example.com", PASSWORD), "不该建账号");
}

// ---------------------------------------------------------------- 安装向导

fn setup_form(setup_code: &str) -> Value {
    json!({
        "email": "root@example.com",
        "nickname": "root",
        "password": PASSWORD,
        "password_confirmation": PASSWORD,
        "site_name": "Test Site",
        "setup_code": setup_code,
    })
}

/// account-web / 安装向导 / 安装
#[test]
fn setup() {
    let s = TestServer::new();
    for path in ["/", "/auth/login", "/auth/register", "/user", "/admin"] {
        s.browser().page(path).redirects_to("/setup");
    }
    // 游戏接口不转（design D9）。
    s.get_api("").expect(200);

    let code = s.server().setup_code().expect("没装过却没有安装码");
    let installer = s.browser();
    installer.page("/setup").expect(200);
    installer.post("/setup/finish", setup_form(&code)).ok();

    assert_eq!(s.server().setup_code(), None);
    assert_eq!(s.site().option("site_name"), "Test Site");
    let admin = s.log_in("root@example.com");
    admin.page("/admin").expect(200);
    for browser in [&admin, &installer, &s.browser()] {
        let reply = browser.page("/setup").expect(403);
        assert!(reply.text().contains("已安装过"), "{}", reply.text());
    }

    // 拿着用过的安装码再装一次也不行。
    let mut again = setup_form(&code);
    again["email"] = json!("second@example.com");
    let reply = s.browser().post("/setup/finish", again);
    assert!(!reply.succeeded(), "{}", reply.text());
    assert!(!s.can_log_in("second@example.com", PASSWORD), "装过以后又建了账号");
}

/// account-web / 安装向导 / 安装码不对
/// 网页这时都转到 `/setup`，有没有账号用游戏接口看。
#[test]
fn setup_with_wrong_code() {
    let s = TestServer::new();
    let code = s.server().setup_code().expect("没装过却没有安装码");
    let browser = s.browser();
    let mut missing = setup_form("");
    missing.as_object_mut().unwrap().remove("setup_code");
    for form in [setup_form(&format!("{code}x")), setup_form(""), missing] {
        let reply = browser.post("/setup/finish", form);
        assert!(!reply.succeeded(), "{}", reply.text());
    }
    s.try_login("root@example.com", PASSWORD).expect(403);
    browser.page("/").redirects_to("/setup");
}

/// account-web / 安装向导 / 两次密码不一样（字段照 `SetupController::finish`，没有单独的场景）
#[test]
fn setup_checks_password_confirmation() {
    let s = TestServer::new();
    let mut form = setup_form(&s.server().setup_code().expect("没装过却没有安装码"));
    form["password_confirmation"] = json!(WRONG);
    s.browser().post("/setup/finish", form).invalid("password");
    s.try_login("root@example.com", PASSWORD).expect(403);
}

/// account-web / 安装向导 / 有超级管理员就算装过（design D12）
/// 这个文件里别的测试都靠它跳过向导。
#[test]
fn super_admin_means_installed() {
    let s = TestServer::new();
    s.create("a@example.com", None, Permission::Admin);
    assert!(s.server().setup_code().is_some(), "普通管理员不算");
    s.browser().page("/").redirects_to("/setup");
    s.install();
    assert_eq!(s.server().setup_code(), None);
    s.browser().page("/auth/login").expect(200);
    s.browser().page("/setup").expect(403);
}

// ---------------------------------------------------------------- 语言

/// 登录页是不是英文；既不像英文也不像简体中文就算错。文字是 `auth.login.title`。
#[track_caller]
fn login_page_is_english(browser: &Browser, path: &str) -> bool {
    let html = browser.page(path).expect(200).text();
    let (english, chinese) = (html.contains("Log In"), html.contains("登录"));
    assert_ne!(english, chinese, "语言混在一起，或者两种都不是：{html}");
    english
}

/// account-web / 语言 / 换语言
#[test]
fn switch_language() {
    let s = installed();
    let browser = s.browser();
    assert!(!login_page_is_english(&browser, "/auth/login"), "默认应该是简体中文");
    assert!(login_page_is_english(&browser, "/auth/login?lang=en"));
    let html = browser.page("/auth/register").expect(200).text();
    assert!(html.contains("Register") && !html.contains("注册"), "注册页不是英文：{html}");
}

/// account-web / 语言 / `lang` 参数、cookie、`Accept-Language` 的顺序（需求正文，没有单独的场景）
#[test]
fn language_order() {
    let s = installed();
    let browser = s.browser().with_header("Accept-Language", "en");
    assert!(login_page_is_english(&browser, "/auth/login"), "没看 Accept-Language");
    assert!(!login_page_is_english(&browser, "/auth/login?lang=zh_CN"), "lang 参数应该最先");
    assert!(!login_page_is_english(&browser, "/auth/login"), "cookie 应该在 Accept-Language 前面");
    assert!(login_page_is_english(&browser, "/auth/login?lang=en"), "lang 参数应该在 cookie 前面");
}
