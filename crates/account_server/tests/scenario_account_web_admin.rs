//! 能力 `account-web` 的场景测试，管理后台那部分：站内通知、管理用户和角色、搜索用户、站点设置、改界面文字、接口日志。
//! 每条起一个真的服务器，像浏览器那样请求它。时间都用手动时钟拨，不真的等。

mod common;
#[path = "common/web.rs"]
mod web;

use account_server::Permission;
use common::*;
use serde_json::{Value, json};
use web::*;

/// 管理员给别人改的新密码，原版限 8 到 16 位。
const NEW_PASSWORD: &str = "changed-pass-1";

// ---------------------------------------------------------------- 辅助

/// 查询串里的值：字母和数字以外的字节全部写成 `%XX`。
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// 分页响应里这一页的行。
#[track_caller]
fn rows(page: &Value) -> Vec<Value> {
    page["data"].as_array().unwrap_or_else(|| panic!("分页里没有 data：{page}")).clone()
}

/// 一页一页取完整个列表。`path` 不带查询串。
#[track_caller]
fn all_rows(browser: &Browser, path: &str) -> Vec<Value> {
    let mut all = Vec::new();
    for number in 1..=100 {
        let page = browser.get(&format!("{path}?page={number}")).expect(200).json();
        all.extend(rows(&page));
        let last = page["last_page"].as_u64().unwrap_or_else(|| panic!("分页里没有 last_page：{page}"));
        if number >= last {
            return all;
        }
    }
    panic!("{path} 有一百多页");
}

/// 列表里 `field` 等于 `value` 的那一行，没有就是 `None`。
#[track_caller]
fn find_row(browser: &Browser, path: &str, field: &str, value: u64) -> Option<Value> {
    all_rows(browser, path).into_iter().find(|row| row[field] == value)
}

#[track_caller]
fn user_row(admin: &Browser, uid: u64) -> Value {
    find_row(admin, "/admin/users/list", "uid", uid).unwrap_or_else(|| panic!("用户列表里没有 {uid}"))
}

#[track_caller]
fn player_row(admin: &Browser, pid: u64) -> Value {
    find_row(admin, "/admin/players/list", "pid", pid).unwrap_or_else(|| panic!("角色列表里没有 {pid}"))
}

/// 断言行里有这些字段。值是 `null` 也算有。
#[track_caller]
fn assert_fields(row: &Value, fields: &[&str]) {
    let object = row.as_object().unwrap_or_else(|| panic!("行不是对象：{row}"));
    for field in fields {
        assert!(object.contains_key(*field), "行里没有 {field}：{row}");
    }
}

/// 在用户列表里搜，返回整个分页。
#[track_caller]
fn search(admin: &Browser, q: &str) -> Value {
    admin.get(&format!("/admin/users/list?q={}", encode(q))).expect(200).json()
}

/// 分页里各行的邮箱，照原来的次序。
#[track_caller]
fn emails(page: &Value) -> Vec<String> {
    rows(page).iter().map(|row| string(&row["email"])).collect()
}

/// 用户现在的积分。
#[track_caller]
fn score(browser: &Browser) -> i64 {
    let body = browser.get("/user/score-info").expect(200).json();
    body["user"]["score"].as_i64().unwrap_or_else(|| panic!("没有 user.score：{body}"))
}

/// 没读的通知，(编号, 标题)。编号是数还是字符串规格没写，都换成能放进路径的文字。
#[track_caller]
fn unread(browser: &Browser) -> Vec<(String, String)> {
    let body = browser.get("/user/notifications").expect(200).json();
    let list = body.as_array().unwrap_or_else(|| panic!("通知应该是数组：{body}"));
    list.iter()
        .map(|n| {
            assert!(n["id"].is_string() || n["id"].is_number(), "通知没有编号：{n}");
            let id = n["id"].as_str().map_or_else(|| n["id"].to_string(), str::to_owned);
            (id, string(&n["title"]))
        })
        .collect()
}

/// 没读的通知的标题，排过序。
#[track_caller]
fn unread_titles(browser: &Browser) -> Vec<String> {
    let mut titles: Vec<_> = unread(browser).into_iter().map(|(_, title)| title).collect();
    titles.sort();
    titles
}

/// 站点设置现在的值。
fn option(s: &TestServer, name: &str) -> String {
    s.site().option(name).to_string()
}

/// 用网页上传一张公开的皮肤，返回材质编号。字段照 `SkinlibController::handleUpload`。
#[track_caller]
fn publish_skin(browser: &Browser) -> u64 {
    const BOUNDARY: &str = "rmc-test-boundary-admin";
    let mut body = Vec::new();
    for (name, value) in [("name", "test skin"), ("type", "steve"), ("public", "1")] {
        body.extend(
            format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    }
    body.extend(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"skin.png\"\r\n\
             Content-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend(Image::pattern(64, 64, 1).png());
    body.extend(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    let token = browser.token();
    let content_type = format!("multipart/form-data; boundary={BOUNDARY}");
    let headers = [("X-CSRF-TOKEN", token.as_str()), ("Content-Type", content_type.as_str())];
    let reply = browser.send("POST", "/texture", &headers, Some(&body)).ok();
    reply["data"]["tid"].as_u64().unwrap_or_else(|| panic!("上传后没有 data.tid：{reply}"))
}

// ---------------------------------------------------------------- 站内通知

/// account-web / 站内通知 / 发和读
#[test]
fn notification_is_sent_and_read() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let (_, reader) = s.normal_user("a@example.com", None);
    let (_, other) = s.normal_user("b@example.com", None);
    let content = "**要紧的事**\n\n<script>alert(1)</script>\n\n前面 <img src=x onerror=alert(2)> 后面";
    let message = json!({"receiver": "all", "title": "维护通知", "content": content});
    admin.post("/admin/notifications/send", message).ok();

    let list = unread(&reader);
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!(list[0].1, "维护通知");
    let body = reader.post(&format!("/user/notifications/{}", list[0].0), json!({})).expect(200).json();
    assert_eq!(body["title"], "维护通知", "{body}");
    assert_fields(&body, &["time"]);
    let html = string(&body["content"]);
    assert!(html.contains("<strong>要紧的事</strong>"), "Markdown 没有转成 HTML：{html}");
    assert!(!html.to_lowercase().contains("<script"), "正文里有脚本：{html}");
    // 转义成文字的没关系，真的标签里不能有事件。
    let runs = html.split('<').skip(1).any(|tag| tag.split('>').next().unwrap().to_lowercase().contains("onerror"));
    assert!(!runs, "正文里的标签会跑脚本：{html}");

    assert!(unread(&reader).is_empty(), "读过的还在");
    // 读过只算自己的；"全部"里也有管理员。
    assert_eq!(unread_titles(&other), ["维护通知"]);
    assert_eq!(unread_titles(&admin), ["维护通知"]);
}

/// account-web / 站内通知 / 发给普通用户、指定编号、指定邮箱（需求正文，没有单独的场景）
#[test]
fn notification_receivers() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let (uid, a) = s.normal_user("a@example.com", None);
    let (_, b) = s.normal_user("b@example.com", None);
    for message in [
        json!({"receiver": "normal", "title": "1 normal", "content": "x"}),
        json!({"receiver": "uid", "uid": uid, "title": "2 uid", "content": "x"}),
        json!({"receiver": "email", "email": "b@example.com", "title": "3 email", "content": "x"}),
    ] {
        admin.post("/admin/notifications/send", message).ok();
    }
    assert_eq!(unread_titles(&a), ["1 normal", "2 uid"]);
    assert_eq!(unread_titles(&b), ["1 normal", "3 email"]);
    assert!(unread(&admin).is_empty(), "管理员不是普通用户");
    assert!(unread(&s.super_admin()).is_empty(), "超级管理员不是普通用户");
}

/// account-web / 站内通知 / 字段检查照 `NotificationsController::send`，只有管理员能发（没有单独的场景）
#[test]
fn notification_fields_are_checked() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let (_, a) = s.normal_user("a@example.com", None);
    for (message, field) in [
        (json!({"title": "x", "content": "x"}), "receiver"),
        (json!({"receiver": "nobody", "title": "x", "content": "x"}), "receiver"),
        (json!({"receiver": "uid", "title": "x", "content": "x"}), "uid"),
        (json!({"receiver": "uid", "uid": 999_999, "title": "x", "content": "x"}), "uid"),
        (json!({"receiver": "email", "email": "nobody@example.com", "title": "x", "content": "x"}), "email"),
        (json!({"receiver": "all", "content": "x"}), "title"),
        (json!({"receiver": "all", "title": "长".repeat(21), "content": "x"}), "title"),
    ] {
        admin.post("/admin/notifications/send", message).invalid(field);
    }
    a.post("/admin/notifications/send", json!({"receiver": "all", "title": "x", "content": "x"})).expect(403);
    assert!(unread(&a).is_empty(), "没过检查的也发出去了");

    // 20 个字正好可以。
    let title = "长".repeat(20);
    admin.post("/admin/notifications/send", json!({"receiver": "all", "title": title, "content": "x"})).ok();
    assert_eq!(unread_titles(&a), [title]);
}

/// account-web / 站内通知 / 别人的通知读不到（没有单独的场景）
/// 回什么状态码规格没写，只断言看不到内容、对方的还没读。
#[test]
fn notification_of_someone_else() {
    let s = installed();
    let admin = s.super_admin();
    let (uid, a) = s.normal_user("a@example.com", None);
    let (_, b) = s.normal_user("b@example.com", None);
    let message = json!({"receiver": "uid", "uid": uid, "title": "private title", "content": "private words"});
    admin.post("/admin/notifications/send", message).ok();
    let id = unread(&a)[0].0.clone();
    let text = b.post(&format!("/user/notifications/{id}"), json!({})).text();
    assert!(!text.contains("private title") && !text.contains("private words"), "{text}");
    assert_eq!(unread_titles(&a), ["private title"]);
}

// ---------------------------------------------------------------- 管理用户和角色

/// account-web / 管理用户和角色 / 普通用户进后台
#[test]
fn normal_user_cannot_use_admin() {
    let s = installed();
    let admin = s.super_admin();
    let (uid, a) = s.normal_user("a@example.com", None);
    a.get("/admin/users/list").expect(403);
    a.get("/admin/players/list").expect(403);
    a.put(&format!("/admin/users/{uid}/score"), json!({"score": 99_999})).expect(403);
    a.put(&format!("/admin/users/{uid}/permission"), json!({"permission": 1})).expect(403);
    let row = user_row(&admin, uid);
    assert_eq!((&row["score"], &row["permission"]), (&json!(1000), &json!(0)), "{row}");
    s.browser().get("/admin/users/list").expect(401);
}

/// account-web / 管理用户和角色 / 用户列表和角色列表的行（没有单独的场景）
#[test]
fn list_rows() {
    let s = installed();
    let admin = s.super_admin();
    let uid = s.create("a@example.com", None, Permission::Normal);
    let pid = s.add_player(uid, "Steve");

    let row = user_row(&admin, uid);
    let fields = [
        "uid",
        "email",
        "nickname",
        "score",
        "avatar",
        "ip",
        "permission",
        "verified",
        "register_at",
        "last_sign_at",
    ];
    assert_fields(&row, &fields);
    assert_eq!(row["email"], "a@example.com");
    assert_eq!(row["nickname"], "tester");
    assert_eq!(row["permission"], 0);

    let text = admin.get("/admin/users/list").expect(200).text();
    assert!(!text.contains("password") && !text.contains("argon2"), "列表里有密码：{text}");

    let row = player_row(&admin, pid);
    assert_fields(&row, &["pid", "uid", "name", "tid_skin", "tid_cape", "last_modified"]);
    assert_eq!((&row["uid"], &row["name"]), (&json!(uid), &json!("Steve")));
}

/// account-web / 管理用户和角色 / 用户列表分页，格式照 design D4，每页 10 个照原版（没有单独的场景）
#[test]
fn user_list_is_paged() {
    let s = installed();
    for i in 0..11 {
        s.create(&format!("user{i}@example.com"), None, Permission::Normal);
    }
    let admin = s.super_admin();
    let first = admin.get("/admin/users/list").expect(200).json();
    let second = admin.get("/admin/users/list?page=2").expect(200).json();
    for (page, number, from, to) in [(&first, 1, 1, 10), (&second, 2, 11, 12)] {
        assert_eq!(page["current_page"], number, "{page}");
        assert_eq!(page["from"], from, "{page}");
        assert_eq!(page["to"], to, "{page}");
        assert_eq!(page["last_page"], 2, "{page}");
        assert_eq!(page["per_page"], 10, "{page}");
        assert_eq!(page["total"], 12, "{page}");
        assert_eq!(rows(page).len(), to - from + 1, "{page}");
    }
    let mut all = [emails(&first), emails(&second)].concat();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 12, "两页有重复的");
}

/// account-web / 管理用户和角色 / 越级
#[test]
fn admin_cannot_touch_other_admins() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let equal = s.create("other@example.com", None, Permission::Admin);
    let higher = s.create("root@example.com", None, Permission::SuperAdmin);
    for (uid, email) in [(equal, "other@example.com"), (higher, "root@example.com")] {
        let before = user_row(&admin, uid);
        let user = format!("/admin/users/{uid}");
        admin.put(&format!("{user}/password"), json!({"password": NEW_PASSWORD})).expect(403);
        admin.put(&format!("{user}/email"), json!({"email": "new@example.com"})).expect(403);
        admin.put(&format!("{user}/nickname"), json!({"nickname": "changed"})).expect(403);
        admin.put(&format!("{user}/score"), json!({"score": 1})).expect(403);
        admin.put(&format!("{user}/verification"), json!({})).expect(403);
        admin.put(&format!("{user}/permission"), json!({"permission": 0})).expect(403);
        admin.put(&format!("{user}/permission"), json!({"permission": -1})).expect(403);
        admin.delete(&user, json!({})).expect(403);
        assert_eq!(user_row(&admin, uid), before);
        assert!(s.can_log_in(email, PASSWORD), "密码变了");
    }
}

/// account-web / 管理用户和角色 / 越级
/// 只有超级管理员能任命管理员；没有人能改自己的权限。
#[test]
fn only_super_admin_appoints_admins() {
    let s = TestServer::new();
    let boss_uid = s.install();
    let boss = s.super_admin();
    let (admin_uid, admin) = s.admin_user("admin@example.com");
    let (uid, a) = s.normal_user("a@example.com", None);
    let permission = |uid: u64| format!("/admin/users/{uid}/permission");

    admin.put(&permission(uid), json!({"permission": 1})).expect(403);
    assert_eq!(user_row(&boss, uid)["permission"], 0);
    a.get("/admin/users/list").expect(403);

    for value in [-1, 0, 1] {
        admin.put(&permission(admin_uid), json!({"permission": value})).expect(403);
        boss.put(&permission(boss_uid), json!({"permission": value})).expect(403);
    }
    assert_eq!(user_row(&boss, admin_uid)["permission"], 1);
    assert_eq!(user_row(&boss, boss_uid)["permission"], 2);

    // 能给的只有封禁、普通、管理员三种。
    boss.put(&permission(uid), json!({"permission": 2})).invalid("permission");
    boss.put(&permission(uid), json!({"permission": 1})).ok();
    assert_eq!(user_row(&boss, uid)["permission"], 1);
    s.log_in("a@example.com").get("/admin/users/list").expect(200);
    boss.put(&permission(uid), json!({"permission": 0})).ok();
    s.log_in("a@example.com").get("/admin/users/list").expect(403);
}

/// account-web / 管理用户和角色 / 越级
/// 别的管理员的角色也不能动。
#[test]
fn admin_cannot_touch_players_of_other_admins() {
    let s = installed();
    let (admin_uid, admin) = s.admin_user("admin@example.com");
    let other = s.create("other@example.com", None, Permission::Admin);
    let pid = s.add_player(other, "Steve");
    let before = player_row(&admin, pid);
    let player = format!("/admin/players/{pid}");
    admin.put(&format!("{player}/name"), json!({"player_name": "Stolen"})).expect(403);
    admin.put(&format!("{player}/owner"), json!({"uid": admin_uid})).expect(403);
    admin.put(&format!("{player}/textures"), json!({"tid": 0, "type": "skin"})).expect(403);
    admin.delete(&player, json!({})).expect(403);
    assert_eq!(player_row(&admin, pid), before);
}

/// account-web / 管理用户和角色 / 封禁
#[test]
fn ban_ends_sessions_and_tokens() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let (uid, browser) = s.normal_user("a@example.com", Some("Steve"));
    let token = s.login("a@example.com");
    assert!(browser.is_logged_in());
    s.assert_valid(&token.access);

    admin.put(&format!("/admin/users/{uid}/permission"), json!({"permission": -1})).ok();
    assert_eq!(user_row(&admin, uid)["permission"], -1);
    assert!(!browser.is_logged_in(), "封禁后网页会话还能用");
    s.validate(&token.access).expect_error(403, FORBIDDEN);
    s.refresh(&token.access).expect_error(403, FORBIDDEN);

    // 解封以后，封禁前的网页会话也不会活过来（design D2）。
    admin.put(&format!("/admin/users/{uid}/permission"), json!({"permission": 0})).ok();
    assert!(!browser.is_logged_in(), "解封后旧会话又能用了");
    assert!(s.log_in("a@example.com").is_logged_in());
}

/// account-web / 管理用户和角色 / 改普通用户的资料（需求正文，没有单独的场景）
#[test]
fn admin_edits_a_user() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let (uid, browser) = s.normal_user("a@example.com", None);
    let user = format!("/admin/users/{uid}");

    admin.put(&format!("{user}/nickname"), json!({"nickname": "新昵称"})).ok();
    admin.put(&format!("{user}/score"), json!({"score": 1234})).ok();
    let row = user_row(&admin, uid);
    assert_eq!((&row["nickname"], &row["score"]), (&json!("新昵称"), &json!(1234)), "{row}");
    assert_eq!(score(&browser), 1234);

    // 每次请求反过来一次。
    let before = row["verified"].clone();
    admin.put(&format!("{user}/verification"), json!({})).ok();
    assert_ne!(user_row(&admin, uid)["verified"], before);
    admin.put(&format!("{user}/verification"), json!({})).ok();
    assert_eq!(user_row(&admin, uid)["verified"], before);

    // 改密码、改邮箱后，用户原来的会话作废（需求「网页登录」）。
    assert!(browser.is_logged_in());
    admin.put(&format!("{user}/password"), json!({"password": NEW_PASSWORD})).ok();
    assert!(!browser.is_logged_in(), "改密码没有作废会话");
    assert!(!s.can_log_in("a@example.com", PASSWORD), "旧密码还能用");
    let browser = s.browser();
    browser.try_log_in("a@example.com", NEW_PASSWORD).ok();
    admin.put(&format!("{user}/email"), json!({"email": "new@example.com"})).ok();
    assert_eq!(user_row(&admin, uid)["email"], "new@example.com");
    assert!(!browser.is_logged_in(), "改邮箱没有作废会话");
    assert!(s.can_log_in("new@example.com", NEW_PASSWORD));
}

/// account-web / 管理用户和角色 / 字段检查照 `UsersManagementController`（没有单独的场景）
#[test]
fn user_fields_are_checked() {
    let s = installed();
    let admin = s.super_admin();
    let uid = s.create("a@example.com", None, Permission::Normal);
    s.create("b@example.com", None, Permission::Normal);
    let before = user_row(&admin, uid);
    for (what, body) in [
        ("email", json!({"email": "b@example.com"})),
        ("email", json!({"email": "not an email"})),
        ("email", json!({})),
        ("nickname", json!({})),
        ("password", json!({"password": "short"})),
        ("password", json!({})),
        ("score", json!({"score": "many"})),
        ("score", json!({})),
        ("permission", json!({"permission": 7})),
        ("permission", json!({})),
    ] {
        admin.put(&format!("/admin/users/{uid}/{what}"), body).invalid(what);
    }
    assert_eq!(user_row(&admin, uid), before);
    assert!(s.can_log_in("a@example.com", PASSWORD));
}

/// account-web / 管理用户和角色 / 删除用户（需求正文，没有单独的场景）
#[test]
fn admin_deletes_a_user() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let (uid, browser) = s.normal_user("a@example.com", Some("Steve"));
    let token = s.login("a@example.com");
    admin.delete(&format!("/admin/users/{uid}"), json!({})).ok();
    assert_eq!(find_row(&admin, "/admin/users/list", "uid", uid), None);
    assert!(!browser.is_logged_in(), "删号没有作废会话");
    assert!(!s.can_log_in("a@example.com", PASSWORD), "删掉的账号还能登录");
    assert_ne!(s.validate(&token.access).status, 204, "删掉的账号令牌还能用");
}

/// account-web / 管理用户和角色 / 改角色名、换主人、删角色（需求正文，没有单独的场景）
#[test]
fn admin_manages_players() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let a = s.create("a@example.com", None, Permission::Normal);
    let b = s.create("b@example.com", None, Permission::Normal);
    let pid = s.add_player(a, "Steve");
    s.add_player(b, "Alex");
    let player = format!("/admin/players/{pid}");

    admin.put(&format!("{player}/name"), json!({"player_name": "Alex"})).invalid("player_name");
    assert_eq!(player_row(&admin, pid)["name"], "Steve");
    admin.put(&format!("{player}/name"), json!({"player_name": "Herobrine"})).ok();
    assert_eq!(player_row(&admin, pid)["name"], "Herobrine");
    assert!(s.find("Herobrine").is_some() && s.find("Steve").is_none(), "游戏接口里没有改名");

    admin.put(&format!("{player}/owner"), json!({"uid": 999_999})).refused();
    assert_eq!(player_row(&admin, pid)["uid"], a);
    admin.put(&format!("{player}/owner"), json!({"uid": b})).ok();
    assert_eq!(player_row(&admin, pid)["uid"], b);

    admin.delete(&player, json!({})).ok();
    assert_eq!(find_row(&admin, "/admin/players/list", "pid", pid), None);
    assert!(s.find("Herobrine").is_none(), "删掉的角色还查得到");
}

/// account-web / 管理用户和角色 / 给角色设材质、清掉（需求正文，没有单独的场景）
#[test]
fn admin_sets_player_textures() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let (_, a) = s.normal_user("a@example.com", None);
    let b = s.create("b@example.com", None, Permission::Normal);
    let pid = s.add_player(b, "Steve");
    let tid = publish_skin(&a);
    let uuid = s.uuid("Steve");
    let path = format!("/admin/players/{pid}/textures");

    admin.put(&path, json!({"tid": tid, "type": "skin"})).ok();
    assert_eq!(player_row(&admin, pid)["tid_skin"], tid);
    assert!(s.textures(&uuid)["SKIN"]["url"].is_string(), "游戏接口里没有皮肤");

    admin.put(&path, json!({"tid": 999_999, "type": "skin"})).refused();
    admin.put(&path, json!({"tid": tid, "type": "hat"})).invalid("type");
    admin.put(&path, json!({"type": "skin"})).invalid("tid");
    assert_eq!(player_row(&admin, pid)["tid_skin"], tid);

    // 编号 0 是清掉。
    admin.put(&path, json!({"tid": 0, "type": "skin"})).ok();
    assert!(s.textures(&uuid)["SKIN"].is_null(), "皮肤没有清掉");
}

/// account-web / 管理用户和角色 / 往用户的衣柜里加、移除，照 `ClosetManagementController`（没有单独的场景）
#[test]
fn admin_manages_a_closet() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    let (_, a) = s.normal_user("a@example.com", None);
    let (uid, b) = s.normal_user("b@example.com", None);
    let tid = publish_skin(&a);
    let closet = format!("/admin/closet/{uid}");
    let ids = || b.get("/user/closet/ids").expect(200).json();

    admin.post(&closet, json!({"tid": 999_999})).refused();
    assert_eq!(ids(), json!([]));
    admin.post(&closet, json!({"tid": tid})).ok();
    assert_eq!(ids(), json!([tid]));
    admin.post(&closet, json!({"tid": tid})).refused();
    admin.delete(&closet, json!({"tid": tid})).ok();
    assert_eq!(ids(), json!([]));
    admin.delete(&closet, json!({"tid": tid})).refused();
}

// ---------------------------------------------------------------- 搜索用户

/// 超级管理员（1000 分）、管理员 admin（800）、普通用户 low（500）、mid（600）、high（900，有角色 Zombie，昵称 Notch）。
/// 返回服务器和超级管理员的浏览器。
fn people() -> (TestServer, Browser) {
    let s = TestServer::new();
    s.set_option("user_initial_score", "1000");
    s.set_option("score_per_player", "0");
    s.install();
    let boss = s.super_admin();
    for (email, player, permission, score) in [
        ("admin@example.com", None, Permission::Admin, 800),
        ("low@example.com", None, Permission::Normal, 500),
        ("mid@example.com", None, Permission::Normal, 600),
        ("high@example.com", Some("Zombie"), Permission::Normal, 900),
    ] {
        let uid = s.create(email, player, permission);
        boss.put(&format!("/admin/users/{uid}/score"), json!({"score": score})).ok();
        if player.is_some() {
            boss.put(&format!("/admin/users/{uid}/nickname"), json!({"nickname": "Notch"})).ok();
        }
    }
    (s, boss)
}

/// account-web / 搜索用户 / 按条件搜
#[test]
fn search_by_conditions() {
    let (_s, boss) = people();
    let page = search(&boss, "score>500 and not permission:1 sort:-score");
    // 正好 500 分的不算大于 500。
    assert_eq!(emails(&page), [SUPER_EMAIL, "high@example.com", "mid@example.com"]);
    assert_eq!(page["total"], 3, "{page}");
}

/// account-web / 搜索用户 / `or`、括号、小于、正着排、没写字段的词（需求正文和 design D11，没有单独的场景）
#[test]
fn search_syntax() {
    let (_s, boss) = people();
    let found = |q: &str| emails(&search(&boss, q));
    assert_eq!(found("email:mid@example.com"), ["mid@example.com"]);
    assert_eq!(found("score<900 sort:score"), ["low@example.com", "mid@example.com", "admin@example.com"]);
    assert_eq!(
        found("permission:1 or permission:2 sort:score"),
        ["admin@example.com", SUPER_EMAIL],
        "or 不对"
    );
    // 括号改变结果：不看括号、先算 and 的话，1000 分的超级管理员也会进来。
    assert_eq!(
        found("permission:0 and (score<600 or score>800) sort:score"),
        ["low@example.com", "high@example.com"],
        "括号不对"
    );
    assert_eq!(found("not (permission:0 or permission:1)"), [SUPER_EMAIL]);

    // 没写字段的词在邮箱、昵称、角色名里找。
    assert_eq!(found("mid"), ["mid@example.com"]);
    assert_eq!(found("Notch"), ["high@example.com"]);
    assert_eq!(found("Zombie"), ["high@example.com"]);
    assert!(found("nobodyhasthis").is_empty());
}

/// account-web / 搜索用户 / 写错的不报 5xx（需求正文，没有单独的场景）
#[test]
fn bad_searches_do_not_break_the_server() {
    let (_s, boss) = people();
    let deep = "(".repeat(2000);
    let nots = "not ".repeat(2000);
    for q in [
        "(",
        ")",
        "()",
        "and",
        "or",
        "not",
        ":",
        ">",
        "score>",
        "score:",
        ":5",
        "score>abc",
        "score>99999999999999999999999999",
        "score>500 and",
        "(score>500",
        "score>500)",
        "a:b:c",
        "sort:",
        "sort:-",
        "sort:nosuchfield",
        "nosuchfield:1",
        "\"",
        "'",
        "%",
        "\\",
        "\0",
        "积分>五百",
        &deep,
        &nots,
    ] {
        let status = boss.get(&format!("/admin/users/list?q={}", encode(q))).status;
        assert!(status < 500, "搜 {:?} 回 {status}", q.chars().take(40).collect::<String>());
    }
    // 不是 UTF-8 的字节。
    assert!(boss.get("/admin/users/list?q=%FF%FE").status < 500);

    // 明摆着没写完的回空列表（design D11）。
    for q in ["score>500 and", "(score>500"] {
        assert!(emails(&search(&boss, q)).is_empty(), "{q} 应该什么都搜不到");
    }
    // 后面的搜索照常。
    assert_eq!(emails(&search(&boss, "score<600")), ["low@example.com"]);
}

/// account-web / 搜索用户 / 角色列表也能搜（design D11「管理后台的 `q`」，没有单独的场景）
#[test]
fn search_players() {
    let s = installed();
    let uid = s.create("a@example.com", None, Permission::Normal);
    s.add_player(uid, "Steve");
    s.add_player(uid, "Alex");
    let page = s.super_admin().get("/admin/players/list?q=name%3ASteve").expect(200).json();
    let names: Vec<_> = rows(&page).iter().map(|row| string(&row["name"])).collect();
    assert_eq!(names, ["Steve"]);
}

// ---------------------------------------------------------------- 站点设置

/// account-web / 站点设置 / 改了马上生效
/// 重启后还在。
#[test]
fn option_takes_effect_at_once() {
    let mut s = installed();
    let admin = s.super_admin();
    let (_, a) = s.normal_user("a@example.com", None);
    let others = option(&s, "user_initial_score");
    admin.post("/admin/score", json!({"score_per_player": "50"})).ok();
    let before = score(&a);
    a.post("/user/player", json!({"name": "Steve"})).ok();
    assert_eq!(score(&a), before - 50);
    assert_eq!(option(&s, "user_initial_score"), others, "没给出的设置也变了");

    s.restart();
    assert_eq!(option(&s, "score_per_player"), "50");
    let a = s.log_in("a@example.com");
    a.post("/user/player", json!({"name": "Alex"})).ok();
    assert_eq!(score(&a), before - 100);
}

/// account-web / 站点设置 / 各设置页能改全部站点设置（需求正文，没有单独的场景）
/// 哪一页有哪些设置照 `OptionsController`。按语言分的几样在 [`localized_options`]。
#[test]
fn every_page_saves_its_options() {
    let mut s = installed();
    let admin = s.super_admin();
    let pages = [
        (
            "/admin/score",
            json!({
                "score_per_storage": "2",
                "private_score_per_storage": "20",
                "score_per_closet_item": "3",
                "return_score": "false",
                "score_per_player": "70",
                "user_initial_score": "777",
                "reporter_score_modification": "-5",
                "reporter_reward_score": "12",
                "sign_score": "5,50",
                "sign_gap_time": "12",
                "sign_after_zero": "true",
                "score_award_per_texture": "4",
                "take_back_scores_after_deletion": "false",
                "score_award_per_like": "6",
            }),
        ),
        (
            "/admin/customize",
            json!({
                "home_pic_url": "https://cdn.example.com/bg.webp",
                "favicon_url": "https://cdn.example.com/icon.png",
                "transparent_navbar": "true",
                "custom_css": "body { color: red }",
                "custom_js": "console.log(1)",
                "navbar_color": "navy",
                "sidebar_color": "olive",
            }),
        ),
        (
            "/admin/options",
            json!({
                "register_with_player_name": "false",
                "require_verification": "true",
                "regs_per_ip": "8",
                "max_upload_file_size": "512",
                "player_name_rule": "custom",
                "custom_player_name_regexp": "^[a-z]+$",
                "player_name_length_min": "2",
                "player_name_length_max": "20",
                "auto_del_invalid_texture": "true",
                "allow_downloading_texture": "false",
                "status_code_for_private": "404",
                "texture_name_regexp": "^.{1,20}$",
                "meta_keywords": "skin,cape",
                "meta_description": "a test site",
                "meta_extras": "<meta name=\"x\" content=\"y\">",
                "recaptcha_sitekey": "rmc-test-site-key",
                "recaptcha_secretkey": "rmc-test-secret-key",
                "recaptcha_invisible": "true",
            }),
        ),
        (
            "/admin/resource",
            json!({
                "auto_detect_asset_url": "false",
                "cache_expire_time": "60",
                "cdn_address": "https://cdn.example.com",
                "enable_avatar_cache": "false",
                "enable_preview_cache": "false",
            }),
        ),
    ];
    for (path, body) in &pages {
        admin.post(path, body.clone()).ok();
    }
    // 这两样可能让后面的 http 请求换网址，放在最后改。
    admin.post("/admin/options", json!({"site_url": "https://skin.example.com"})).ok();
    admin.post("/admin/resource", json!({"force_ssl": "true"})).ok();

    let check = |s: &TestServer, when: &str| {
        for (path, body) in &pages {
            for (name, value) in body.as_object().unwrap() {
                assert_eq!(option(s, name), value.as_str().unwrap(), "{when}，{path} 的 {name}");
            }
        }
        assert_eq!(option(s, "site_url"), "https://skin.example.com", "{when}");
        assert_eq!(option(s, "force_ssl"), "true", "{when}");
    };
    check(&s, "改完");
    s.restart();
    check(&s, "重启后");
}

/// account-web / 站点设置 / 数值和正则不合法（需求正文，没有单独的场景）
/// 同一个请求里别的设置就算合法也不改。
#[test]
fn invalid_options_change_nothing() {
    let s = installed();
    let admin = s.super_admin();
    for (path, name, bad, good) in [
        ("/admin/score", "score_per_player", "abc", "user_initial_score"),
        ("/admin/score", "sign_gap_time", "1x", "user_initial_score"),
        ("/admin/score", "sign_score", "abc", "user_initial_score"),
        ("/admin/options", "regs_per_ip", "many", "player_name_length_max"),
        ("/admin/options", "max_upload_file_size", "1.5MB", "player_name_length_max"),
        ("/admin/options", "custom_player_name_regexp", "[", "player_name_length_max"),
        ("/admin/options", "texture_name_regexp", "(", "player_name_length_max"),
        ("/admin/resource", "cache_expire_time", "forever", "cdn_address"),
    ] {
        let before = (option(&s, name), option(&s, good));
        let fine = if good == "cdn_address" { "https://cdn.example.com" } else { "30" };
        assert_ne!(before.1, fine, "本来就是这个值，测不出有没有改");
        let mut body = json!({});
        body[good] = json!(fine);
        body[name] = json!(bad);
        admin.post(path, body).invalid(name);
        assert_eq!((option(&s, name), option(&s, good)), before, "{name} 不合法却改了");
    }
}

/// account-web / 站点设置 / 普通用户改不了（没有单独的场景）
#[test]
fn normal_user_cannot_change_options() {
    let s = installed();
    let (_, a) = s.normal_user("a@example.com", None);
    let before = option(&s, "score_per_player");
    for path in ["/admin/options", "/admin/score", "/admin/customize", "/admin/resource"] {
        a.post(path, json!({"score_per_player": "0"})).expect(403);
    }
    assert_eq!(option(&s, "score_per_player"), before);
}

/// account-web / 站点设置 / 分语言的站名
#[test]
fn site_name_per_language() {
    let mut s = installed();
    s.set_option("site_name", "原来的站名");
    let page = |s: &TestServer, lang: &str| s.browser().page(&format!("/auth/login?lang={lang}")).expect(200).text();
    assert!(page(&s, "en").contains("原来的站名"), "没单独设过的语言应该用不带后缀的");

    s.super_admin().post("/admin/options?lang=en", json!({"site_name": "English Site"})).ok();
    for when in ["改完", "重启后"] {
        let (english, chinese) = (page(&s, "en"), page(&s, "zh_CN"));
        assert!(english.contains("English Site") && !english.contains("原来的站名"), "{when}：{english}");
        assert!(chinese.contains("原来的站名") && !chinese.contains("English Site"), "{when}：{chinese}");
        s.restart();
    }
}

/// account-web / 站点设置 / 分语言的站名
/// 简介、公告、上传须知、页脚文字也是：在英文界面改，不带后缀的那份不变，别的语言还用它（design D8）。
/// 页面上显示成什么样归页面那一组的测试。
#[test]
fn localized_options() {
    let s = installed();
    let admin = s.super_admin();
    for (path, name) in [
        ("/admin/options", "site_description"),
        ("/admin/options", "announcement"),
        ("/admin/options", "content_policy"),
        ("/admin/customize", "copyright_text"),
    ] {
        s.set_option(name, "原来的文字");
        let mut body = json!({});
        body[name] = json!("English text");
        admin.post(&format!("{path}?lang=en"), body).ok();
        assert_eq!(option(&s, name), "原来的文字", "{name} 改到公用的那份上了");
    }
}

// ---------------------------------------------------------------- 语言：改界面文字

/// 用给的语言登录一次，返回响应里的 `message`。
#[track_caller]
fn login_message(s: &TestServer, language: &str) -> String {
    let browser = s.browser().with_header("Accept-Language", language);
    string(&browser.try_log_in("a@example.com", PASSWORD).ok()["message"])
}

/// account-web / 语言 / 改界面文字
/// 只改当前语言那一份，重启后还在。
#[test]
fn edited_text_replaces_the_builtin_one() {
    let mut s = installed();
    s.create("a@example.com", None, Permission::Normal);
    let admin = s.super_admin();
    let (chinese, english) = (login_message(&s, "zh-CN"), login_message(&s, "en"));
    assert_ne!(chinese, english);

    let line = json!({"group": "auth", "key": "login.success", "text": "第一版文字"});
    admin.post("/admin/i18n?lang=zh_CN", line).ok();
    assert_eq!(login_message(&s, "zh-CN"), "第一版文字");
    assert_eq!(login_message(&s, "en"), english, "英文也变了");

    let list = all_rows(&admin, "/admin/i18n/list");
    assert_eq!(list.len(), 1, "{list:?}");
    assert_eq!((&list[0]["group"], &list[0]["key"]), (&json!("auth"), &json!("login.success")));
    assert!(list[0]["text"].to_string().contains("第一版文字"), "{}", list[0]);
    let path = format!("/admin/i18n/{}", list[0]["id"].as_u64().expect("没有编号"));

    admin.put(&path, json!({"text": "第二版文字"})).ok();
    assert_eq!(login_message(&s, "zh-CN"), "第二版文字");

    s.restart();
    assert_eq!(login_message(&s, "zh-CN"), "第二版文字", "重启后改动没了");

    let admin = s.super_admin();
    admin.delete(&path, json!({})).ok();
    assert_eq!(login_message(&s, "zh-CN"), chinese);
    assert!(all_rows(&admin, "/admin/i18n/list").is_empty());
}

/// account-web / 语言 / 改界面文字
/// 字段检查照 `TranslationsController`，普通用户改不了。
#[test]
fn text_edits_are_checked() {
    let s = installed();
    let admin = s.super_admin();
    let (_, a) = s.normal_user("a@example.com", None);
    let line = json!({"group": "auth", "key": "login.success", "text": "新文字"});
    for field in ["group", "key", "text"] {
        let mut missing = line.clone();
        missing.as_object_mut().unwrap().remove(field);
        admin.post("/admin/i18n", missing).invalid(field);
    }
    a.post("/admin/i18n", line.clone()).expect(403);
    a.get("/admin/i18n/list").expect(403);
    assert!(all_rows(&admin, "/admin/i18n/list").is_empty());

    admin.post("/admin/i18n", line).ok();
    let id = all_rows(&admin, "/admin/i18n/list")[0]["id"].as_u64().expect("没有编号");
    let path = format!("/admin/i18n/{id}");
    admin.put(&path, json!({})).invalid("text");
    a.put(&path, json!({"text": "别的"})).expect(403);
    a.delete(&path, json!({})).expect(403);
    assert_eq!(login_message(&s, "zh-CN"), "新文字");
}

/// account-web / 语言 / 改界面文字
/// 改的文字里的 HTML 在页面上转义（design 的 Risks）。登录页上有 `auth.login.title`。
#[test]
fn edited_text_is_escaped() {
    let s = installed();
    let line = json!({"group": "auth", "key": "login.title", "text": "<b>改过的标题</b>"});
    s.super_admin().post("/admin/i18n?lang=zh_CN", line).ok();
    let html = s.browser().page("/auth/login?lang=zh_CN").expect(200).text();
    assert!(html.contains("改过的标题"), "页面没用改过的文字：{html}");
    assert!(!html.contains("<b>改过的标题"), "没有转义：{html}");
}

// ---------------------------------------------------------------- 接口日志

const MY_LOG: &str = "/user/ygg-log/list";
const FULL_LOG: &str = "/admin/ygg-log/list";

/// account-web / 接口日志 / 看自己的
#[test]
fn users_see_only_their_own_log() {
    let s = installed();
    let (a_uid, a) = s.normal_user("a@example.com", Some("Steve"));
    let (b_uid, _) = s.normal_user("b@example.com", Some("Alex"));
    s.login("a@example.com");
    s.login("b@example.com");

    let mine = all_rows(&a, MY_LOG);
    assert_eq!(mine.len(), 1, "{mine:?}");
    assert_fields(&mine[0], &["action", "uid", "email", "pid", "player_name", "ip", "time"]);
    assert_eq!(mine[0]["action"], "authenticate");
    assert_eq!(mine[0]["uid"], a_uid);
    assert_eq!(mine[0]["email"], "a@example.com");
    assert_eq!(mine[0]["ip"], "127.0.0.1");

    // 管理员看全部；普通用户进不了那一页。
    let (_, admin) = s.admin_user("admin@example.com");
    let mut all: Vec<_> = all_rows(&admin, FULL_LOG).iter().map(|row| row["uid"].as_u64()).collect();
    all.sort();
    assert_eq!(all, [Some(a_uid), Some(b_uid)]);
    assert!(all_rows(&admin, MY_LOG).is_empty(), "管理员自己没有登录过游戏");
    a.get(FULL_LOG).expect(403);
    s.browser().get(MY_LOG).expect(401);
}

/// account-web / 接口日志 / 六种动作都记，没有密码和令牌（需求正文，没有单独的场景）
#[test]
fn log_covers_every_action_without_secrets() {
    let s = installed();
    let uid = s.create("a@example.com", None, Permission::Normal);
    let pid = s.add_player(uid, "Steve");
    let first = s.login("a@example.com");
    s.assert_valid(&first.access);
    let second = Session::from(&s.refresh(&first.access).expect(200).json());
    let join = json!({"accessToken": second.access, "selectedProfile": first.uuid(), "serverId": "rmc-test-server"});
    s.post("sessionserver/session/minecraft/join", join).expect_empty();
    s.post("authserver/invalidate", json!({"accessToken": second.access})).expect_empty();
    s.post("authserver/signout", json!({"username": "a@example.com", "password": PASSWORD})).expect_empty();

    let (a, admin) = (s.log_in("a@example.com"), s.super_admin());
    for (browser, path) in [(&a, MY_LOG), (&admin, FULL_LOG)] {
        let list = all_rows(browser, path);
        let mut actions: Vec<_> = list.iter().map(|row| string(&row["action"])).collect();
        actions.sort();
        assert_eq!(actions, ["authenticate", "invalidate", "join", "refresh", "signout", "validate"]);
        assert!(list.iter().all(|row| row["uid"] == uid && row["ip"] == "127.0.0.1"), "{list:?}");
        let join = list.iter().find(|row| row["action"] == "join").unwrap();
        assert_eq!((&join["pid"], &join["player_name"]), (&json!(pid), &json!("Steve")), "{join}");

        let text = json!(list).to_string();
        for secret in [PASSWORD, &first.access, &second.access, &first.client, &second.client] {
            assert!(!text.contains(secret), "日志里有密码或令牌 {secret}：{text}");
        }
    }
}

/// account-web / 接口日志 / 留 90 天（design D10，没有单独的场景）
#[test]
fn log_is_kept_for_ninety_days() {
    let s = installed();
    s.create("a@example.com", Some("Steve"), Permission::Normal);
    s.login("a@example.com");
    s.clock.advance(89 * DAY);
    s.login("a@example.com");
    let list = all_rows(&s.log_in("a@example.com"), MY_LOG);
    assert_eq!(list.len(), 2, "不到 90 天就没了：{list:?}");
    assert_ne!(list[0]["time"], list[1]["time"], "时间没跟着时钟走");

    s.clock.advance(2 * DAY);
    s.login("a@example.com");
    let list = all_rows(&s.log_in("a@example.com"), MY_LOG);
    assert_eq!(list.len(), 2, "91 天前的那条还在，或者多删了：{list:?}");
}
