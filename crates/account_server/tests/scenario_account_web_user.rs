//! 能力 `account-web` 的场景测试，第二部分：签到、个人资料、角色管理、衣柜、皮肤库、举报、没验证邮箱的限制，
//! 还有 design D6 的积分和材质的联动。
//! 路径和字段照 blessing-skin-server 的 `routes/web.php` 和控制器。每条起一个真的服务器，时间用手动时钟拨。

mod common;
#[path = "common/web.rs"]
mod web;

use account_server::Permission;
use common::*;
use serde_json::{Value, json};
use web::*;

const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
/// 不是任何人的密码，长度合格。
const WRONG: &str = "wrong password";
/// 没有哪个材质用的编号。
const NO_TEXTURE: u64 = 999_999;
/// 一个材质都没有。
const NONE: [u64; 0] = [];

// 积分测试用的单价，互不相同，算错一项就对不上。
const PUBLIC: i64 = 2;
const PRIVATE: i64 = 5;
const CLOSET: i64 = 7;
const TEXTURE_AWARD: i64 = 4;
const LIKE_AWARD: i64 = 3;

// ---------------------------------------------------------------- 辅助

fn set(s: &TestServer, options: &[(&str, i64)]) {
    for (name, value) in options {
        s.set_option(name, &value.to_string());
    }
}

/// 装好的服务器，存储和收藏都不要积分，不测积分的用它。
fn free() -> TestServer {
    let s = installed();
    set(&s, &[("score_per_storage", 0), ("private_score_per_storage", 0), ("score_per_closet_item", 0)]);
    s
}

/// 装好的服务器，用上面那组单价；被收藏的奖励没开，要测的自己开。
fn priced() -> TestServer {
    let s = installed();
    set(
        &s,
        &[
            ("score_per_storage", PUBLIC),
            ("private_score_per_storage", PRIVATE),
            ("score_per_closet_item", CLOSET),
            ("score_award_per_texture", TEXTURE_AWARD),
            ("score_award_per_like", 0),
        ],
    );
    s
}

/// 64x64 的皮肤，`seed` 不同图就不同。
fn skin(seed: u8) -> Vec<u8> {
    Image::pattern(64, 64, seed).png()
}

/// 64x32 的披风。
fn cape(seed: u8) -> Vec<u8> {
    Image::pattern(64, 32, seed).png()
}

/// 压不动的皮肤，文件有好几 KB，这样才看得出单价乘没乘大小。
fn big_skin(seed: u32) -> Vec<u8> {
    let mut state = seed.wrapping_mul(2).wrapping_add(1);
    let pixels = (0..64 * 64 * 4)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        })
        .collect();
    Image { width: 64, height: 64, pixels }.png()
}

/// 发 `POST /texture`，`file` 给 `None` 就不带文件，`fields` 是其余的字段。
#[track_caller]
fn upload_form(browser: &Browser, fields: &[(&str, &str)], file: Option<&[u8]>) -> WebReply {
    const BOUNDARY: &str = "rmc-test-boundary-91d2ab";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend(
            format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
        );
    }
    if let Some(file) = file {
        body.extend(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.png\"\r\n\
                 Content-Type: image/png\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend(file);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{BOUNDARY}--\r\n").as_bytes());
    let content_type = format!("multipart/form-data; boundary={BOUNDARY}");
    let token = browser.token();
    browser.send("POST", "/texture", &[("Content-Type", &content_type), ("X-CSRF-TOKEN", &token)], Some(&body))
}

#[track_caller]
fn try_upload(browser: &Browser, name: &str, kind: &str, public: bool, file: &[u8]) -> WebReply {
    let public = if public { "1" } else { "0" };
    upload_form(browser, &[("name", name), ("type", kind), ("public", public)], Some(file))
}

/// 上传，断言成功，返回材质编号。
#[track_caller]
fn upload(browser: &Browser, name: &str, kind: &str, public: bool, file: &[u8]) -> u64 {
    number(&try_upload(browser, name, kind, public, file).ok()["data"]["tid"])
}

#[track_caller]
fn number(value: &Value) -> u64 {
    value.as_u64().unwrap_or_else(|| panic!("应该是非负整数：{value}"))
}

#[track_caller]
fn rows(value: &Value) -> Vec<Value> {
    value.as_array().unwrap_or_else(|| panic!("应该是数组：{value}")).clone()
}

#[track_caller]
fn score(browser: &Browser) -> i64 {
    let body = browser.get("/user/score-info").expect(200).json();
    body["user"]["score"].as_i64().unwrap_or_else(|| panic!("没有 user.score：{body}"))
}

/// 材质的资料。
#[track_caller]
fn texture(browser: &Browser, tid: u64) -> Value {
    browser.get(&format!("/texture/{tid}")).expect(200).json()
}

#[track_caller]
fn likes(browser: &Browser, tid: u64) -> i64 {
    let body = texture(browser, tid);
    body["likes"].as_i64().unwrap_or_else(|| panic!("没有 likes：{body}"))
}

#[track_caller]
fn size(browser: &Browser, tid: u64) -> i64 {
    let body = texture(browser, tid);
    body["size"].as_i64().unwrap_or_else(|| panic!("没有 size：{body}"))
}

/// 材质文件现在的状态码。
#[track_caller]
fn file_status(s: &TestServer, hash: &str) -> u16 {
    s.get_page(&format!("textures/{hash}")).status
}

/// 自己的叫 `name` 的角色。
#[track_caller]
fn player(browser: &Browser, name: &str) -> Value {
    let list = rows(&browser.get("/user/player/list").expect(200).json());
    list.iter().find(|p| p["name"] == name).unwrap_or_else(|| panic!("没有角色 {name}：{list:?}")).clone()
}

#[track_caller]
fn pid(browser: &Browser, name: &str) -> u64 {
    number(&player(browser, name)["pid"])
}

/// 角色身上的 (皮肤, 披风)，0 是没有。
#[track_caller]
fn wearing(browser: &Browser, name: &str) -> (u64, u64) {
    let player = player(browser, name);
    (number(&player["tid_skin"]), number(&player["tid_cape"]))
}

/// 给自己的角色设材质，`body` 是 `{"skin": 编号, "cape": 编号}`，可以只有一样。
#[track_caller]
fn wear(browser: &Browser, name: &str, body: Value) -> WebReply {
    browser.put(&format!("/user/player/{}/textures", pid(browser, name)), body)
}

#[track_caller]
fn collect(browser: &Browser, tid: u64) -> WebReply {
    browser.post("/user/closet", json!({"tid": tid, "name": "collected"}))
}

#[track_caller]
fn uncollect(browser: &Browser, tid: u64) -> WebReply {
    browser.delete(&format!("/user/closet/{tid}"), json!({}))
}

/// 衣柜里全部材质的编号，从小到大。
#[track_caller]
fn closet_ids(browser: &Browser) -> Vec<u64> {
    let mut ids: Vec<_> = rows(&browser.get("/user/closet/ids").expect(200).json()).iter().map(number).collect();
    ids.sort_unstable();
    ids
}

/// 列衣柜，`query` 是问号后面的，返回各行。
#[track_caller]
fn closet(browser: &Browser, query: &str) -> Vec<Value> {
    rows(&browser.get(&format!("/user/closet/list?{query}")).expect(200).json()["data"])
}

/// 列皮肤库，返回材质编号，顺序照响应。
#[track_caller]
fn library(browser: &Browser, query: &str) -> Vec<u64> {
    let body = browser.get(&format!("/skinlib/list?{query}")).expect(200).json();
    tids(&rows(&body["data"]))
}

#[track_caller]
fn tids(rows: &[Value]) -> Vec<u64> {
    rows.iter().map(|row| number(&row["tid"])).collect()
}

fn sorted(mut ids: Vec<u64>) -> Vec<u64> {
    ids.sort_unstable();
    ids
}

#[track_caller]
fn switch_privacy(browser: &Browser, tid: u64) -> WebReply {
    browser.put(&format!("/texture/{tid}/privacy"), json!({}))
}

#[track_caller]
fn delete_texture(browser: &Browser, tid: u64) -> WebReply {
    browser.delete(&format!("/texture/{tid}"), json!({}))
}

/// 断言 `row` 里有这些字段，而且不是 null。
#[track_caller]
fn assert_fields(row: &Value, fields: &[&str]) {
    for field in fields {
        assert!(row.get(field).is_some_and(|v| !v.is_null()), "没有 {field}：{row}");
    }
}

/// 断言分页的几个数（design D4）。
#[track_caller]
fn assert_page(body: &Value, current: u64, per_page: u64, total: u64, from: u64, to: u64) {
    let last = total.div_ceil(per_page);
    for (field, value) in [
        ("current_page", current),
        ("per_page", per_page),
        ("total", total),
        ("last_page", last),
        ("from", from),
        ("to", to),
    ] {
        assert_eq!(body[field], value, "{field} 不对：{body}");
    }
    assert_eq!(rows(&body["data"]).len() as u64, to + 1 - from, "{body}");
}

// ---------------------------------------------------------------- 签到

/// 勾"记住我"登录。没勾的 2 小时没用就过期，要把时钟拨很远的用这个。
#[track_caller]
fn log_in_kept(s: &impl WebHost, email: &str) -> Browser {
    let browser = s.browser();
    browser.post("/auth/login", json!({"identification": email, "password": PASSWORD, "keep": true})).ok();
    browser
}

#[track_caller]
fn sign(browser: &Browser) -> WebReply {
    browser.post("/user/sign", json!({}))
}

/// 断言签不了：`code` 是 1，积分不变。
#[track_caller]
fn assert_cannot_sign(browser: &Browser) {
    let before = score(browser);
    let body = sign(browser).refused();
    assert_eq!(body["code"], 1, "{body}");
    assert_eq!(score(browser), before, "没签成积分却变了");
}

/// account-web / 签到 / 签到间隔
#[test]
fn sign_interval() {
    let s = installed();
    s.set_option("sign_score", "10,20");
    s.create("a@example.com", None, Permission::Normal);
    let browser = log_in_kept(&s, "a@example.com");

    let before = score(&browser);
    let body = sign(&browser).ok();
    let after = score(&browser);
    assert!((10..=20).contains(&(after - before)), "加了 {}", after - before);
    assert_eq!(body["data"]["score"], after, "{body}");
    assert_cannot_sign(&browser);

    s.clock.advance(DAY - 1);
    assert_cannot_sign(&browser);
    s.clock.advance(1);
    s.set_option("sign_score", "7,7");
    sign(&browser).ok();
    assert_eq!(score(&browser), after + 7);
}

/// account-web / 签到 / 间隔照 `sign_gap_time`（需求正文，没有单独的场景）
#[test]
fn sign_interval_follows_option() {
    let s = installed();
    s.set_option("sign_gap_time", "2");
    s.create("a@example.com", None, Permission::Normal);
    let browser = log_in_kept(&s, "a@example.com");
    sign(&browser).ok();
    s.clock.advance(2 * HOUR - 1);
    assert_cannot_sign(&browser);
    s.clock.advance(1);
    sign(&browser).ok();
}

/// account-web / 签到 / 零点后可签
/// 时区是东八区，时钟起点是当地 8 点。按 UTC 算零点的话，23:59 和两分钟后是同一天，第二次会失败。
#[test]
fn sign_after_local_midnight() {
    let s = WebServer::start(|c| c.utc_offset_minutes = Some(8 * 60));
    s.install();
    s.set_option("sign_after_zero", "true");
    s.create("a@example.com", None, Permission::Normal);
    let browser = log_in_kept(&s, "a@example.com");
    s.clock.advance(16 * HOUR - MINUTE);
    sign(&browser).ok();
    assert_cannot_sign(&browser);
    s.clock.advance(2 * MINUTE);
    sign(&browser).ok();

    // 当地 0:01 签过，这一天里不能再签；UTC 的零点（当地 8 点）不算。
    s.clock.advance(23 * HOUR + 58 * MINUTE);
    assert_cannot_sign(&browser);
    s.clock.advance(MINUTE);
    sign(&browser).ok();
}

// ---------------------------------------------------------------- 个人资料

#[track_caller]
fn edit_profile(browser: &Browser, body: Value) -> WebReply {
    browser.post("/user/profile", body)
}

/// account-web / 个人资料 / 改昵称（需求正文，没有单独的场景）
/// 改没改成看皮肤库里上传者的昵称。
#[test]
fn change_nickname() {
    let s = free();
    let (_, browser) = s.normal_user("a@example.com", None);
    upload(&browser, "mine", "steve", true, &skin(1));
    edit_profile(&browser, json!({"action": "nickname", "new_nickname": "renamed"})).ok();
    let body = browser.get("/skinlib/list").expect(200).json();
    assert_eq!(body["data"][0]["nickname"], "renamed", "{body}");
    edit_profile(&browser, json!({"action": "nickname"})).invalid("new_nickname");
}

/// account-web / 个人资料 / 改密码、改邮箱要核对当前密码（需求正文，没有单独的场景）
#[test]
fn sensitive_changes_need_current_password() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", None);
    let new = "another good password";
    edit_profile(&browser, json!({"action": "password", "current_password": WRONG, "new_password": new})).refused();
    edit_profile(&browser, json!({"action": "email", "email": "b@example.com", "password": WRONG})).refused();
    // 不带密码也不行。
    edit_profile(&browser, json!({"action": "password", "new_password": new})).invalid("current_password");
    edit_profile(&browser, json!({"action": "email", "email": "b@example.com"})).invalid("password");
    assert!(browser.is_logged_in(), "没改成却登出了");
    assert!(s.can_log_in("a@example.com", PASSWORD), "密码或邮箱变了");

    edit_profile(&browser, json!({"action": "email", "email": "b@example.com", "password": PASSWORD})).ok();
    assert!(s.can_log_in("b@example.com", PASSWORD));
    assert!(!s.can_log_in("a@example.com", PASSWORD), "旧邮箱还能登录");

    let browser = s.log_in("b@example.com");
    edit_profile(&browser, json!({"action": "password", "current_password": PASSWORD, "new_password": new})).ok();
    assert!(s.can_log_in("b@example.com", new));
}

/// account-web / 个人资料 / 不能改成别人的邮箱（字段照 `UserController::handleProfile`，没有单独的场景）
#[test]
fn cannot_take_another_email() {
    let s = installed();
    s.create("b@example.com", None, Permission::Normal);
    let (_, browser) = s.normal_user("a@example.com", None);
    edit_profile(&browser, json!({"action": "email", "email": "b@example.com", "password": PASSWORD})).refused();
    assert!(s.can_log_in("a@example.com", PASSWORD));
}

/// account-web / 个人资料 / 改邮箱后变成没验证（需求正文，没有单独的场景）
/// 验证的状态用管理员的 `PUT /admin/users/{uid}/verification` 拨，它是管理后台那一组的接口。
#[test]
fn changing_email_clears_verification() {
    let s = installed();
    s.set_option("require_verification", "true");
    let (uid, browser) = s.normal_user("a@example.com", None);
    browser.get("/user/player/list").expect(403);
    s.super_admin().put(&format!("/admin/users/{uid}/verification"), json!({})).ok();
    browser.get("/user/player/list").expect(200);

    edit_profile(&browser, json!({"action": "email", "email": "b@example.com", "password": PASSWORD})).ok();
    s.log_in("b@example.com").get("/user/player/list").expect(403);
}

/// account-web / 个人资料 / 删除账号
#[test]
fn delete_account() {
    let s = installed();
    let (_, browser) = s.normal_user("a@example.com", Some("Steve"));
    let other_session = s.log_in("a@example.com");
    let token = s.login("a@example.com").access;

    edit_profile(&browser, json!({"action": "delete", "password": WRONG})).refused();
    edit_profile(&browser, json!({"action": "delete"})).invalid("password");
    assert!(browser.is_logged_in());
    s.assert_valid(&token);
    assert!(s.find("Steve").is_some());

    edit_profile(&browser, json!({"action": "delete", "password": PASSWORD})).ok();
    assert!(!browser.is_logged_in() && !other_session.is_logged_in(), "会话还在");
    assert!(!s.can_log_in("a@example.com", PASSWORD), "账号还在");
    s.assert_invalid(&token);
    assert!(s.find("Steve").is_none(), "角色还在");

    // 邮箱和角色名都能重新注册。
    s.create("a@example.com", Some("Steve"), Permission::Normal);
    assert!(s.can_log_in("Steve", PASSWORD));
}

/// account-web / 个人资料 / 管理员不能删自己
#[test]
fn admins_cannot_delete_themselves() {
    let s = installed();
    let (_, admin) = s.admin_user("admin@example.com");
    for (browser, email) in [(admin, "admin@example.com"), (s.super_admin(), SUPER_EMAIL)] {
        edit_profile(&browser, json!({"action": "delete", "password": PASSWORD})).refused();
        assert!(s.can_log_in(email, PASSWORD), "{email} 没了");
    }
}

/// account-web / 个人资料 / 设头像（需求正文，没有单独的场景）
#[test]
fn set_avatar() {
    let s = free();
    let (_, owner) = s.normal_user("owner@example.com", None);
    let (_, browser) = s.normal_user("a@example.com", None);
    let public = upload(&owner, "public", "steve", true, &skin(1));
    let private = upload(&owner, "private", "steve", false, &skin(2));
    let own_private = upload(&browser, "own", "alex", false, &skin(3));
    let own_cape = upload(&browser, "cape", "cape", true, &cape(4));

    let set_avatar = |tid: u64| browser.post("/user/profile/avatar", json!({"tid": tid}));
    set_avatar(public).ok();
    set_avatar(own_private).ok();
    set_avatar(0).ok();
    set_avatar(own_cape).refused();
    set_avatar(private).refused();
    set_avatar(NO_TEXTURE).refused();
}

// ---------------------------------------------------------------- 角色管理

/// account-web / 角色管理 / 列出、添加、改名、删除（需求正文，没有单独的场景）
/// 添加扣积分，删除照 `return_score` 退。
#[test]
fn add_rename_and_delete_player() {
    for returned in [true, false] {
        let s = installed();
        s.set_option("score_per_player", "30");
        s.set_option("return_score", if returned { "true" } else { "false" });
        let (uid, browser) = s.normal_user("a@example.com", None);
        assert_eq!(browser.get("/user/player/list").expect(200).json(), json!([]));
        let before = score(&browser);

        let body = browser.post("/user/player", json!({"name": "Steve"})).ok();
        assert_eq!(body["data"]["name"], "Steve", "{body}");
        assert_eq!(score(&browser), before - 30);
        let row = player(&browser, "Steve");
        assert_fields(&row, &["pid", "uid", "name", "tid_skin", "tid_cape", "last_modified"]);
        assert_eq!(row["pid"], body["data"]["pid"]);
        assert_eq!(row["uid"], uid);
        assert_eq!(wearing(&browser, "Steve"), (0, 0));

        let id = pid(&browser, "Steve");
        browser.put(&format!("/user/player/{id}/name"), json!({"name": "Alex"})).ok();
        assert_eq!(pid(&browser, "Alex"), id);
        assert!(s.find("Steve").is_none() && s.find("Alex").is_some(), "游戏里的名字没跟着改");
        assert_eq!(score(&browser), before - 30, "改名不要积分");

        browser.delete(&format!("/user/player/{id}"), json!({})).ok();
        assert!(s.find("Alex").is_none());
        assert_eq!(browser.get("/user/player/list").expect(200).json(), json!([]));
        assert_eq!(score(&browser), if returned { before } else { before - 30 }, "return_score 是 {returned}");
    }
}

/// account-web / 角色管理 / 名字不行、积分不够（字段照 `PlayerController`，没有单独的场景）
#[test]
fn player_name_and_score_are_checked() {
    let s = installed();
    s.create("b@example.com", Some("Taken"), Permission::Normal);
    let (_, browser) = s.normal_user("a@example.com", Some("Steve"));
    let id = pid(&browser, "Steve");
    let before = score(&browser);
    for body in [json!({}), json!({"name": "a b c"}), json!({"name": "Taken"})] {
        browser.post("/user/player", body.clone()).invalid("name");
        browser.put(&format!("/user/player/{id}/name"), body).invalid("name");
    }
    s.set_option("score_per_player", &(before + 1).to_string());
    browser.post("/user/player", json!({"name": "TooPoor"})).refused();
    assert!(s.find("TooPoor").is_none());
    assert_eq!(rows(&browser.get("/user/player/list").expect(200).json()).len(), 1);
    assert_eq!(pid(&browser, "Steve"), id);
    assert_eq!(score(&browser), before);
}

/// account-web / 角色管理 / 动别人的角色
#[test]
fn other_peoples_players_are_403() {
    let s = free();
    let (_, owner) = s.normal_user("owner@example.com", Some("Steve"));
    let own = upload(&owner, "own", "steve", true, &skin(1));
    wear(&owner, "Steve", json!({"skin": own})).ok();
    let id = pid(&owner, "Steve");

    let (_, browser) = s.normal_user("a@example.com", None);
    let tid = upload(&browser, "mine", "steve", true, &skin(2));
    browser.put(&format!("/user/player/{id}/name"), json!({"name": "Stolen"})).expect(403);
    browser.put(&format!("/user/player/{id}/textures"), json!({"skin": tid})).expect(403);
    browser.delete(&format!("/user/player/{id}/textures"), json!({"type": ["skin"]})).expect(403);
    browser.delete(&format!("/user/player/{id}"), json!({})).expect(403);

    assert_eq!(pid(&owner, "Steve"), id);
    assert_eq!(wearing(&owner, "Steve"), (own, 0));
    assert!(s.find("Stolen").is_none());
}

/// account-web / 角色管理 / 设材质后游戏里看得到
#[test]
fn textures_show_up_in_game() {
    let s = free();
    let (_, browser) = s.normal_user("a@example.com", Some("Steve"));
    let skin_tid = upload(&browser, "skin", "alex", true, &skin(1));
    let cape_tid = upload(&browser, "cape", "cape", true, &cape(2));
    let hash = |tid| string(&texture(&browser, tid)["hash"]);
    let (skin_hash, cape_hash) = (hash(skin_tid), hash(cape_tid));
    let uuid = s.uuid("Steve");

    wear(&browser, "Steve", json!({"skin": skin_tid})).ok();
    assert_eq!(wearing(&browser, "Steve"), (skin_tid, 0));
    let textures = s.textures(&uuid);
    assert!(string(&textures["SKIN"]["url"]).ends_with(&format!("/textures/{skin_hash}")), "{textures}");
    assert_eq!(textures["SKIN"]["metadata"]["model"], "slim", "{textures}");
    assert!(textures.get("CAPE").is_none(), "{textures}");

    // 只设披风，皮肤不动。
    wear(&browser, "Steve", json!({"cape": cape_tid})).ok();
    assert_eq!(wearing(&browser, "Steve"), (skin_tid, cape_tid));
    let textures = s.textures(&uuid);
    assert!(string(&textures["CAPE"]["url"]).ends_with(&format!("/textures/{cape_hash}")), "{textures}");

    // 只清皮肤，披风还在。
    let id = pid(&browser, "Steve");
    browser.delete(&format!("/user/player/{id}/textures"), json!({"type": ["skin"]})).ok();
    assert_eq!(wearing(&browser, "Steve"), (0, cape_tid));
    let textures = s.textures(&uuid);
    assert!(textures.get("SKIN").is_none() && textures.get("CAPE").is_some(), "{textures}");
    browser.delete(&format!("/user/player/{id}/textures"), json!({"type": ["cape"]})).ok();
    assert_eq!(wearing(&browser, "Steve"), (0, 0));
}

/// account-web / 角色管理 / 设的材质必须在自己衣柜里（需求正文，没有单独的场景）
#[test]
fn only_collected_textures_can_be_worn() {
    let s = free();
    let (_, owner) = s.normal_user("owner@example.com", None);
    let tid = upload(&owner, "public", "steve", true, &skin(1));
    let (_, browser) = s.normal_user("a@example.com", Some("Steve"));
    wear(&browser, "Steve", json!({"skin": tid})).refused();
    wear(&browser, "Steve", json!({"skin": NO_TEXTURE})).refused();
    assert_eq!(wearing(&browser, "Steve"), (0, 0));
    collect(&browser, tid).ok();
    wear(&browser, "Steve", json!({"skin": tid})).ok();
    assert_eq!(wearing(&browser, "Steve"), (tid, 0));
}

// ---------------------------------------------------------------- 衣柜

/// account-web / 衣柜 / 收藏再移除
/// 也是 design D6"从衣柜移除"那一条：退收藏积分，只清本人的角色，`likes` 减一，上传者扣回奖励。
#[test]
fn collect_and_remove() {
    for returned in [true, false] {
        let s = priced();
        set(&s, &[("score_award_per_like", LIKE_AWARD)]);
        s.set_option("return_score", if returned { "true" } else { "false" });
        let (_, owner) = s.normal_user("owner@example.com", Some("Owner"));
        let (_, fan) = s.normal_user("fan@example.com", Some("Fan"));
        let tid = upload(&owner, "liked", "steve", true, &skin(1));
        wear(&owner, "Owner", json!({"skin": tid})).ok();
        let (owner_before, fan_before, likes_before) = (score(&owner), score(&fan), likes(&fan, tid));

        collect(&fan, tid).ok();
        assert_eq!(closet_ids(&fan), [tid]);
        assert_eq!(likes(&fan, tid), likes_before + 1);
        assert_eq!(score(&fan), fan_before - CLOSET);
        assert_eq!(score(&owner), owner_before + LIKE_AWARD, "上传者没拿到被收藏的奖励");
        wear(&fan, "Fan", json!({"skin": tid})).ok();
        assert_eq!(wearing(&fan, "Fan"), (tid, 0));

        uncollect(&fan, tid).ok();
        assert_eq!(closet_ids(&fan), NONE);
        assert_eq!(likes(&fan, tid), likes_before);
        assert_eq!(wearing(&fan, "Fan"), (0, 0), "角色的皮肤没清掉");
        let refund = if returned { 0 } else { CLOSET };
        assert_eq!(score(&fan), fan_before - refund, "return_score 是 {returned}");
        assert_eq!(score(&owner), owner_before, "没扣回被收藏的奖励");
        assert_eq!(wearing(&owner, "Owner"), (tid, 0), "清到别人的角色了");
        assert_eq!(closet_ids(&owner), [tid]);

        // 已经不在衣柜里了，再移除一次不行，什么都不变。
        uncollect(&fan, tid).refused();
        assert_eq!(likes(&fan, tid), likes_before);
        assert_eq!((score(&fan), score(&owner)), (fan_before - refund, owner_before));
    }
}

/// account-web / 衣柜 / 收藏再移除
/// 移除披风只清披风，身上的皮肤不动。
#[test]
fn removing_a_cape_keeps_the_skin() {
    let s = free();
    let (_, browser) = s.normal_user("a@example.com", Some("Steve"));
    let skin_tid = upload(&browser, "skin", "steve", true, &skin(1));
    let cape_tid = upload(&browser, "cape", "cape", true, &cape(2));
    wear(&browser, "Steve", json!({"skin": skin_tid, "cape": cape_tid})).ok();
    assert_eq!(wearing(&browser, "Steve"), (skin_tid, cape_tid));
    uncollect(&browser, cape_tid).ok();
    assert_eq!(wearing(&browser, "Steve"), (skin_tid, 0));
}

/// account-web / 衣柜 / 别人的私有材质
#[test]
fn cannot_collect_private_texture() {
    let s = free();
    let (_, owner) = s.normal_user("owner@example.com", None);
    let tid = upload(&owner, "private", "steve", false, &skin(1));
    let (_, browser) = s.normal_user("a@example.com", None);
    let before = score(&browser);
    collect(&browser, tid).refused();
    assert_eq!(closet_ids(&browser), NONE);
    assert_eq!(score(&browser), before);
    assert_eq!(likes(&owner, tid), 1);
}

/// account-web / 衣柜 / 收藏不成（需求正文，没有单独的场景）
/// 重复收藏、没有的材质、积分不够，都什么也不变。
#[test]
fn failed_collecting_changes_nothing() {
    let s = priced();
    let (_, owner) = s.normal_user("owner@example.com", None);
    let first = upload(&owner, "first", "steve", true, &skin(1));
    let second = upload(&owner, "second", "steve", true, &skin(2));
    let (_, browser) = s.normal_user("a@example.com", None);
    collect(&browser, first).ok();
    let before = score(&browser);

    collect(&browser, first).refused();
    collect(&browser, NO_TEXTURE).refused();
    s.set_option("score_per_closet_item", &(before + 1).to_string());
    collect(&browser, second).refused();
    browser.post("/user/closet", json!({"name": "no tid"})).invalid("tid");
    browser.post("/user/closet", json!({"tid": second})).invalid("name");

    assert_eq!(score(&browser), before);
    assert_eq!(closet_ids(&browser), [first]);
    assert_eq!((likes(&browser, first), likes(&browser, second)), (2, 1));
}

/// account-web / 衣柜 / 分页列出、按名字搜、改名（需求正文，没有单独的场景）
/// 列表的顺序规格没写，不断言。
#[test]
fn list_search_and_rename_closet() {
    let s = free();
    let (uid, browser) = s.normal_user("a@example.com", None);
    let skins: Vec<u64> = (0..7)
        .map(|n| upload(&browser, &format!("item{n}"), if n % 2 == 0 { "steve" } else { "alex" }, true, &skin(n)))
        .collect();
    let cape_tid = upload(&browser, "cloak", "cape", true, &cape(100));

    // 默认一页 6 个，默认列皮肤。
    let first = browser.get("/user/closet/list").expect(200).json();
    assert_page(&first, 1, 6, 7, 1, 6);
    let second = browser.get("/user/closet/list?category=skin&page=2").expect(200).json();
    assert_page(&second, 2, 6, 7, 7, 7);
    let mut all = tids(&rows(&first["data"]));
    all.extend(tids(&rows(&second["data"])));
    assert_eq!(sorted(all), skins, "两页合起来应该正好是全部皮肤");
    let page = browser.get("/user/closet/list?perPage=3&page=2").expect(200).json();
    assert_page(&page, 2, 3, 7, 4, 6);

    let capes = closet(&browser, "category=cape");
    assert_eq!(tids(&capes), [cape_tid]);
    let row = &capes[0];
    assert_fields(row, &["tid", "name", "type", "hash", "size", "uploader", "public", "upload_at", "likes"]);
    assert_eq!(row["type"], "cape");
    assert_eq!(row["pivot"], json!({"user_uid": uid, "texture_tid": cape_tid, "item_name": "cloak"}));

    // 改的是衣柜里的名字，搜的也是它；材质自己的名字不变。
    browser.put(&format!("/user/closet/{}", skins[3]), json!({"name": "Winter Coat"})).ok();
    let found = closet(&browser, "q=Coat");
    assert_eq!(tids(&found), [skins[3]]);
    assert_eq!(found[0]["pivot"]["item_name"], "Winter Coat");
    assert_eq!(found[0]["name"], "item3");
    assert!(closet(&browser, "q=item3").is_empty(), "还能按旧名字搜到");
    assert_eq!(closet(&browser, "q=item&perPage=20").len(), 6);

    browser.put(&format!("/user/closet/{}", skins[3]), json!({})).invalid("name");
    browser.put(&format!("/user/closet/{NO_TEXTURE}"), json!({"name": "x"})).refused();
}

// ---------------------------------------------------------------- 皮肤库

/// account-web / 皮肤库 / 上传（需求正文，没有单独的场景）
/// 存储按大小乘单价，加收藏的积分，公开的减上传奖励；上传后在自己衣柜里，收藏数是 1。
#[test]
fn upload_costs_score_and_goes_to_closet() {
    let s = priced();
    let (uid, browser) = s.normal_user("a@example.com", None);
    let before = score(&browser);
    let tid = upload(&browser, "public one", "steve", true, &big_skin(1));
    let row = texture(&browser, tid);
    assert_fields(&row, &["tid", "name", "type", "hash", "size", "uploader", "public", "upload_at", "likes"]);
    assert_eq!(row["name"], "public one");
    assert_eq!(row["type"], "steve");
    assert_eq!(row["uploader"], uid);
    assert_eq!(row["public"], true);
    assert_eq!(row["likes"], 1);
    let kb = size(&browser, tid);
    assert!(kb > 1, "图太小，看不出单价乘没乘大小");
    let file = s.get_page(&format!("textures/{}", string(&row["hash"]))).expect(200);
    assert_eq!(kb, file.body.len().div_ceil(1024) as i64, "size 是占多少 KB");
    assert_eq!(score(&browser), before - (kb * PUBLIC + CLOSET - TEXTURE_AWARD));
    assert_eq!(closet_ids(&browser), [tid]);
    assert_eq!(closet(&browser, "")[0]["pivot"]["item_name"], "public one");

    // 私有的按另一个单价。私有的给不给奖励规格没写，把奖励关了再测。
    set(&s, &[("score_award_per_texture", 0)]);
    let before = score(&browser);
    let tid = upload(&browser, "private one", "alex", false, &big_skin(2));
    assert_eq!(texture(&browser, tid)["public"], false);
    assert_eq!(score(&browser), before - (size(&browser, tid) * PRIVATE + CLOSET));
}

/// account-web / 皮肤库 / 上传不成（字段照 `SkinlibController::handleUpload`，没有单独的场景）
#[test]
fn bad_uploads_are_refused() {
    let s = priced();
    let (_, browser) = s.normal_user("a@example.com", None);
    let before = score(&browser);
    let file = big_skin(1);
    let (name, kind, public) = (("name", "x"), ("type", "steve"), ("public", "1"));
    upload_form(&browser, &[kind, public], Some(&file)).invalid("name");
    upload_form(&browser, &[name, public], Some(&file)).invalid("type");
    upload_form(&browser, &[name, ("type", "elytra"), public], Some(&file)).invalid("type");
    upload_form(&browser, &[name, kind], Some(&file)).invalid("public");
    upload_form(&browser, &[name, kind, public], None).invalid("file");

    // 内容不对的，用 422 还是非 0 的 code 规格没写，只断言没成功、不是服务器出错。
    let odd = Image::pattern(63, 64, 1).png();
    let short = Image::pattern(64, 32, 1).png();
    let square = skin(1);
    for (kind, bytes) in
        [("steve", &b"not a png"[..]), ("steve", &odd[..]), ("alex", &short[..]), ("cape", &square[..])]
    {
        let reply = try_upload(&browser, "x", kind, true, bytes);
        assert!(!reply.succeeded() && reply.status < 500, "{kind}：{} {}", reply.status, reply.text());
    }

    // 积分不够。
    s.set_option("score_per_storage", &(before + 1).to_string());
    try_upload(&browser, "x", "steve", true, &file).refused();

    assert_eq!(score(&browser), before);
    assert_eq!(closet_ids(&browser), NONE);
    assert_eq!(library(&browser, "filter=skin"), NONE);

    // 没登录的不能传。
    try_upload(&s.browser(), "x", "steve", true, &file).expect(401);
}

/// account-web / 皮肤库 / 筛选（需求正文，没有单独的场景）
#[test]
fn filter_library() {
    let s = free();
    let (a_uid, a) = s.normal_user("a@example.com", None);
    let (b_uid, b) = s.normal_user("b@example.com", None);
    let steve = upload(&a, "red coat", "steve", true, &skin(1));
    let alex = upload(&a, "blue coat", "alex", true, &skin(2));
    let cape_tid = upload(&b, "red cape", "cape", true, &cape(3));
    let other = upload(&b, "green hat", "steve", true, &skin(4));

    let visitor = s.browser();
    let find = |query: &str| sorted(library(&visitor, query));
    assert_eq!(find(""), [steve, alex, other], "默认应该是全部皮肤");
    assert_eq!(find("filter=skin"), [steve, alex, other]);
    assert_eq!(find("filter=steve"), [steve, other]);
    assert_eq!(find("filter=alex"), [alex]);
    assert_eq!(find("filter=cape"), [cape_tid]);
    assert_eq!(find("filter=skin&keyword=coat"), [steve, alex]);
    assert_eq!(find("filter=cape&keyword=coat"), NONE);
    assert_eq!(find(&format!("filter=skin&uploader={a_uid}")), [steve, alex]);
    assert_eq!(find(&format!("filter=skin&uploader={b_uid}")), [other]);
    assert_eq!(find(&format!("filter=steve&uploader={a_uid}&keyword=coat")), [steve]);

    let body = visitor.get("/skinlib/list?filter=cape").expect(200).json();
    let row = &body["data"][0];
    assert_fields(row, &["tid", "name", "type", "hash", "size", "uploader", "public", "upload_at", "likes"]);
    assert_eq!(row["name"], "red cape");
    assert_eq!(row["uploader"], b_uid);
    assert_eq!(row["nickname"], "tester");
}

/// account-web / 皮肤库 / 排序和分页（需求正文，没有单独的场景）
#[test]
fn sort_and_page_library() {
    let s = free();
    let (_, owner) = s.normal_user("owner@example.com", None);
    let (_, first_fan) = s.normal_user("fan1@example.com", None);
    let (_, second_fan) = s.normal_user("fan2@example.com", None);
    let mut uploaded = Vec::new();
    for n in 0..21 {
        uploaded.push(upload(&owner, &format!("skin{n}"), "steve", true, &skin(n)));
        s.clock.advance(MINUTE);
    }
    let newest_first: Vec<u64> = uploaded.iter().rev().copied().collect();
    let visitor = s.browser();

    let first = visitor.get("/skinlib/list").expect(200).json();
    assert_page(&first, 1, 20, 21, 1, 20);
    assert_eq!(tids(&rows(&first["data"])), newest_first[..20], "默认应该是新的在前");
    let second = visitor.get("/skinlib/list?sort=time&page=2").expect(200).json();
    assert_page(&second, 2, 20, 21, 21, 21);
    assert_eq!(tids(&rows(&second["data"])), newest_first[20..]);

    // 收藏数：第 5 个最多，第 9 个其次，都不是最新的。
    collect(&first_fan, uploaded[5]).ok();
    collect(&second_fan, uploaded[5]).ok();
    collect(&first_fan, uploaded[9]).ok();
    assert_eq!(library(&visitor, "sort=likes")[..2], [uploaded[5], uploaded[9]]);
}

/// account-web / 皮肤库 / 私有材质不外露
#[test]
fn private_textures_are_hidden() {
    let s = free();
    let (_, owner) = s.normal_user("owner@example.com", None);
    let public = upload(&owner, "public", "steve", true, &skin(1));
    let private = upload(&owner, "private", "steve", false, &skin(2));
    let (_, other) = s.normal_user("a@example.com", None);
    let (_, admin) = s.admin_user("admin@example.com");
    let visitor = s.browser();

    for browser in [&visitor, &other] {
        assert_eq!(library(browser, "filter=skin"), [public]);
        assert_eq!(library(browser, "filter=skin&keyword=private"), NONE);
        for code in [403, 404] {
            s.set_option("status_code_for_private", &code.to_string());
            browser.page(&format!("/skinlib/show/{private}")).expect(code);
            browser.get(&format!("/texture/{private}")).expect(code);
            browser.get(&format!("/skinlib/info/{private}")).expect(code);
        }
        browser.get(&format!("/texture/{public}")).expect(200);
    }
    // 上传者和管理员看得到。
    for browser in [&owner, &admin] {
        assert_eq!(sorted(library(browser, "filter=skin")), [public, private]);
        assert_eq!(texture(browser, private)["name"], "private");
        assert_eq!(browser.get(&format!("/skinlib/info/{private}")).expect(200).json()["tid"], private);
    }
}

/// account-web / 皮肤库 / 只有上传者和管理员能改（需求正文，没有单独的场景）
#[test]
fn only_uploader_and_admins_can_change_textures() {
    let s = free();
    let (_, owner) = s.normal_user("owner@example.com", None);
    let (_, other) = s.normal_user("a@example.com", None);
    let (_, admin) = s.admin_user("admin@example.com");
    let tid = upload(&owner, "original", "steve", true, &skin(1));
    let rename = |b: &Browser, name: &str| b.put(&format!("/texture/{tid}/name"), json!({"name": name}));
    let retype = |b: &Browser, kind: &str| b.put(&format!("/texture/{tid}/type"), json!({"type": kind}));

    for (browser, status) in [(&other, 403), (&s.browser(), 401)] {
        rename(browser, "stolen").expect(status);
        retype(browser, "alex").expect(status);
        switch_privacy(browser, tid).expect(status);
        delete_texture(browser, tid).expect(status);
    }
    let row = texture(&owner, tid);
    assert_eq!((&row["name"], &row["type"], &row["public"]), (&json!("original"), &json!("steve"), &json!(true)));

    for (browser, name, kind) in [(&owner, "by owner", "alex"), (&admin, "by admin", "steve")] {
        rename(browser, name).ok();
        retype(browser, kind).ok();
        let row = texture(&owner, tid);
        assert_eq!((&row["name"], &row["type"]), (&json!(name), &json!(kind)));
    }
    rename(&owner, "").invalid("name");
    retype(&owner, "elytra").invalid("type");

    switch_privacy(&admin, tid).ok();
    assert_eq!(texture(&owner, tid)["public"], false);
    delete_texture(&admin, tid).ok();
    owner.get(&format!("/texture/{tid}")).expect(404);
}

/// account-web / 皮肤库 / 改成私有
/// 也是 design D6"改成私有"那一条，自己的衣柜和角色不受影响；再改回公开，按差价退。
#[test]
fn making_a_texture_private() {
    let s = priced();
    let (_, owner) = s.normal_user("owner@example.com", Some("Owner"));
    let (_, fan) = s.normal_user("fan@example.com", Some("Fan"));
    let fan_before = score(&fan);
    let tid = upload(&owner, "shared", "steve", true, &big_skin(1));
    let kb = size(&owner, tid);
    assert!(kb > 1, "图太小，看不出单价乘没乘大小");
    collect(&fan, tid).ok();
    wear(&fan, "Fan", json!({"skin": tid})).ok();
    wear(&owner, "Owner", json!({"skin": tid})).ok();
    assert_eq!(likes(&owner, tid), 2);
    let owner_before = score(&owner);

    switch_privacy(&owner, tid).ok();
    assert_eq!(texture(&owner, tid)["public"], false);
    assert_eq!(closet_ids(&fan), NONE, "别人衣柜里还有");
    assert_eq!(wearing(&fan, "Fan"), (0, 0), "别人角色身上还有");
    assert_eq!(score(&fan), fan_before, "没退收藏的积分");
    assert_eq!(likes(&owner, tid), 1);
    assert_eq!(closet_ids(&owner), [tid]);
    assert_eq!(wearing(&owner, "Owner"), (tid, 0));
    // 补差价，还要收回公开材质的上传奖励。
    let private_score = owner_before - kb * (PRIVATE - PUBLIC) - TEXTURE_AWARD;
    assert_eq!(score(&owner), private_score);

    // 改回公开给不给奖励规格没写，关了再测。
    set(&s, &[("score_award_per_texture", 0)]);
    switch_privacy(&owner, tid).ok();
    assert_eq!(texture(&owner, tid)["public"], true);
    assert_eq!(score(&owner), private_score + kb * (PRIVATE - PUBLIC));
}

/// account-web / 皮肤库 / 改成私有
/// design D6"改公开状态"：积分不够补差价的不让改，什么都不变。
#[test]
fn changing_privacy_needs_enough_score() {
    let s = priced();
    let (_, owner) = s.normal_user("owner@example.com", None);
    let (_, fan) = s.normal_user("fan@example.com", None);
    let tid = upload(&owner, "shared", "steve", true, &skin(1));
    collect(&fan, tid).ok();
    let before = (score(&owner), score(&fan));
    s.set_option("private_score_per_storage", "1000000");
    switch_privacy(&owner, tid).refused();
    assert_eq!(texture(&owner, tid)["public"], true);
    assert_eq!((score(&owner), score(&fan)), before);
    assert_eq!(closet_ids(&fan), [tid]);
}

/// account-web / 皮肤库 / 改成公开
/// design D6"改公开状态"：已有一样的公开材质不让改。
#[test]
fn cannot_publish_a_duplicate() {
    let s = priced();
    let (_, a) = s.normal_user("a@example.com", None);
    let (_, b) = s.normal_user("b@example.com", None);
    let private = upload(&a, "private", "steve", false, &skin(1));
    let public = upload(&b, "public", "steve", true, &skin(1));
    assert_ne!(private, public);
    let before = score(&a);
    switch_privacy(&a, private).refused();
    assert_eq!(texture(&a, private)["public"], false);
    assert_eq!(score(&a), before);
}

/// account-web / 皮肤库 / 删除材质的积分和联动（design D6"改成私有或删除"，没有单独的场景）
#[test]
fn deleting_a_texture_cleans_up_and_refunds() {
    for returned in [true, false] {
        let s = priced();
        s.set_option("return_score", if returned { "true" } else { "false" });
        let (_, owner) = s.normal_user("owner@example.com", Some("Owner"));
        let (_, fan) = s.normal_user("fan@example.com", Some("Fan"));
        let public = upload(&owner, "public", "steve", true, &big_skin(1));
        let private = upload(&owner, "private", "steve", false, &big_skin(2));
        let (public_kb, private_kb) = (size(&owner, public), size(&owner, private));
        let hash = string(&texture(&owner, public)["hash"]);
        assert_eq!(file_status(&s, &hash), 200);
        collect(&fan, public).ok();
        wear(&fan, "Fan", json!({"skin": public})).ok();
        wear(&owner, "Owner", json!({"skin": public})).ok();
        let (owner_before, fan_before) = (score(&owner), score(&fan));
        let refund = |points: i64| if returned { points } else { 0 };

        delete_texture(&owner, public).ok();
        owner.get(&format!("/texture/{public}")).expect(404);
        assert_eq!(library(&owner, "filter=skin"), [private]);
        assert_eq!(file_status(&s, &hash), 404, "文件还在");
        assert_eq!(closet_ids(&fan), NONE);
        assert_eq!(closet_ids(&owner), [private]);
        assert_eq!(wearing(&fan, "Fan"), (0, 0), "别人角色身上还有");
        assert_eq!(wearing(&owner, "Owner"), (0, 0), "上传者角色身上还有");
        assert_eq!(score(&fan), fan_before + refund(CLOSET), "return_score 是 {returned}");
        // 公开的收回上传奖励，不管 return_score。
        let owner_after = owner_before + refund(public_kb * PUBLIC) - TEXTURE_AWARD;
        assert_eq!(score(&owner), owner_after, "return_score 是 {returned}");

        // 私有的按私有的单价退，不收回奖励。
        delete_texture(&owner, private).ok();
        assert_eq!(score(&owner), owner_after + refund(private_kb * PRIVATE), "return_score 是 {returned}");
    }
}

/// account-web / 皮肤库 / 同图材质删一个
#[test]
fn shared_file_survives_until_last_texture() {
    let s = free();
    let (_, a) = s.normal_user("a@example.com", None);
    let (_, b) = s.normal_user("b@example.com", None);
    let private = upload(&a, "private", "steve", false, &skin(1));
    let public = upload(&b, "public", "steve", true, &skin(1));
    let hash = string(&texture(&a, private)["hash"]);
    assert_eq!(string(&texture(&b, public)["hash"]), hash, "两条应该是同一个文件，不然测不到要测的");

    delete_texture(&a, private).ok();
    assert_eq!(file_status(&s, &hash), 200, "另一条的文件没了");
    assert_eq!(texture(&b, public)["tid"], public);
    delete_texture(&b, public).ok();
    assert_eq!(file_status(&s, &hash), 404, "没人用的文件还在");
}

/// account-web / 皮肤库 / 重复上传
#[test]
fn repeated_upload() {
    let s = priced();
    let (_, a) = s.normal_user("a@example.com", None);
    let (_, b) = s.normal_user("b@example.com", None);
    let tid = upload(&a, "original", "steve", true, &skin(1));
    for browser in [&a, &b] {
        let before = score(browser);
        let body = try_upload(browser, "copy", "steve", true, &skin(1)).refused();
        assert_eq!(body["code"], 2, "{body}");
        assert_eq!(body["data"]["tid"], tid, "{body}");
        assert_eq!(score(browser), before);
    }
    assert_eq!(library(&a, "filter=skin"), [tid]);
}

/// account-web / 皮肤库 / 上传者已经删号（design D6 最后一条，没有单独的场景）
/// 移除收藏、改公开状态、删除，都跳过对上传者的加减，不出错。
#[test]
fn uploader_is_gone() {
    let s = priced();
    set(&s, &[("score_award_per_like", LIKE_AWARD)]);
    let (_, owner) = s.normal_user("owner@example.com", None);
    let (_, fan) = s.normal_user("fan@example.com", None);
    let (_, admin) = s.admin_user("admin@example.com");
    let fan_before = score(&fan);
    let removed = upload(&owner, "removed", "steve", true, &skin(1));
    let hidden = upload(&owner, "hidden", "steve", true, &skin(2));
    let deleted = upload(&owner, "deleted", "steve", true, &skin(3));
    for tid in [removed, hidden, deleted] {
        collect(&fan, tid).ok();
    }
    edit_profile(&owner, json!({"action": "delete", "password": PASSWORD})).ok();
    assert_eq!(closet_ids(&fan), [removed, hidden, deleted], "上传者删号不该动别人的衣柜");

    uncollect(&fan, removed).ok();
    assert_eq!(score(&fan), fan_before - 2 * CLOSET);
    switch_privacy(&admin, hidden).ok();
    assert_eq!(texture(&admin, hidden)["public"], false);
    delete_texture(&admin, deleted).ok();
    admin.get(&format!("/texture/{deleted}")).expect(404);
    assert_eq!(closet_ids(&fan), NONE);
    assert_eq!(score(&fan), fan_before);
}

// ---------------------------------------------------------------- 举报

// 举报的状态，数值照 `app/Models/Report.php`。
const PENDING: i64 = 0;
const RESOLVED: i64 = 1;
const REJECTED: i64 = 2;

#[track_caller]
fn report(browser: &Browser, tid: u64) -> WebReply {
    browser.post("/skinlib/report", json!({"tid": tid, "reason": "bad picture"}))
}

/// 管理员看到的全部举报。
#[track_caller]
fn reports(admin: &Browser) -> Vec<Value> {
    rows(&admin.get("/admin/reports/list").expect(200).json()["data"])
}

/// 唯一的那条举报。
#[track_caller]
fn only_report(admin: &Browser) -> Value {
    let list = reports(admin);
    assert_eq!(list.len(), 1, "应该正好一条举报：{list:?}");
    list[0].clone()
}

#[track_caller]
fn review(admin: &Browser, id: u64, action: &str) -> WebReply {
    admin.put(&format!("/admin/reports/{id}"), json!({"action": action}))
}

/// 一个上传者传了一张公开皮肤，被举报人举报了。
struct Reported {
    s: TestServer,
    owner: Browser,
    reporter: Browser,
    admin: Browser,
    tid: u64,
    /// 举报的编号。
    id: u64,
    /// 举报人举报之前的积分。
    before: i64,
}

impl Reported {
    /// `modification` 是提交时的加减，`reward` 是通过的奖励。
    #[track_caller]
    fn new(modification: i64, reward: i64) -> Reported {
        let s = free();
        set(&s, &[("reporter_score_modification", modification), ("reporter_reward_score", reward)]);
        let (_, owner) = s.normal_user("owner@example.com", Some("Owner"));
        let (_, reporter) = s.normal_user("reporter@example.com", None);
        let (_, admin) = s.admin_user("admin@example.com");
        let tid = upload(&owner, "bad", "steve", true, &skin(1));
        let before = score(&reporter);
        report(&reporter, tid).ok();
        assert_eq!(score(&reporter), before + modification, "提交时的加减不对");
        let row = only_report(&admin);
        assert_eq!(row["status"], PENDING, "{row}");
        let id = number(&row["id"]);
        Reported { s, owner, reporter, admin, tid, id, before }
    }

    #[track_caller]
    fn assert_status(&self, status: i64) {
        assert_eq!(only_report(&self.admin)["status"], status);
    }

    /// 举报人比举报前多了多少。
    #[track_caller]
    fn gained(&self) -> i64 {
        score(&self.reporter) - self.before
    }
}

/// account-web / 举报 / 同一材质每人一次（需求正文，没有单独的场景）
#[test]
fn one_report_per_texture_per_user() {
    let s = free();
    set(&s, &[("reporter_score_modification", -5)]);
    let (owner_uid, owner) = s.normal_user("owner@example.com", None);
    let (reporter_uid, reporter) = s.normal_user("a@example.com", None);
    let (_, another) = s.normal_user("b@example.com", None);
    let tid = upload(&owner, "bad", "steve", true, &skin(1));
    let before = score(&reporter);
    report(&reporter, tid).ok();
    report(&reporter, tid).refused();
    assert_eq!(score(&reporter), before - 5, "没举报成又扣了一次");

    let admin = s.super_admin();
    let row = only_report(&admin);
    assert_eq!(row["tid"], tid, "{row}");
    assert_eq!(row["uploader"], owner_uid, "{row}");
    assert_eq!(row["reporter"], reporter_uid, "{row}");
    assert_eq!(row["reason"], "bad picture", "{row}");
    // 别人照样能举报同一个。
    report(&another, tid).ok();
    assert_eq!(reports(&admin).len(), 2);

    reporter.post("/skinlib/report", json!({"tid": tid})).invalid("reason");
    report(&reporter, NO_TEXTURE).invalid("tid");
    report(&s.browser(), tid).expect(401);
    assert_eq!(reports(&admin).len(), 2);
}

/// account-web / 举报 / 举报通过
#[test]
fn accepted_report_deletes_texture_and_rewards() {
    let r = Reported::new(-5, 10);
    wear(&r.owner, "Owner", json!({"skin": r.tid})).ok();
    review(&r.admin, r.id, "delete").ok();
    r.admin.get(&format!("/texture/{}", r.tid)).expect(404);
    assert_eq!(r.gained(), 10);
    r.assert_status(RESOLVED);
    // 和普通的删除一样清掉（design D6）。
    assert_eq!(closet_ids(&r.owner), NONE);
    assert_eq!(wearing(&r.owner, "Owner"), (0, 0));

    // 每条只结算一次。再处理时回什么规格没写，只看积分。
    for action in ["delete", "reject", "ban"] {
        review(&r.admin, r.id, action);
        assert_eq!(r.gained(), 10, "{action} 又结算了一次");
    }
}

/// account-web / 举报 / 拒绝（需求正文，没有单独的场景）
/// 提交时扣的不退，提交时加的收回；材质不动。
#[test]
fn rejected_report() {
    for (modification, gained) in [(-5, -5), (5, 0)] {
        let r = Reported::new(modification, 10);
        review(&r.admin, r.id, "reject").ok();
        assert_eq!(r.gained(), gained, "提交时加减 {modification}");
        r.assert_status(REJECTED);
        assert_eq!(texture(&r.owner, r.tid)["tid"], r.tid);
        for action in ["reject", "delete"] {
            review(&r.admin, r.id, action);
            assert_eq!(r.gained(), gained, "提交时加减 {modification}，{action} 又结算了一次");
        }
    }
}

/// account-web / 举报 / 封禁上传者（需求正文，没有单独的场景）
#[test]
fn accepted_report_bans_uploader() {
    let r = Reported::new(-5, 10);
    assert!(r.owner.is_logged_in());
    review(&r.admin, r.id, "ban").ok();
    assert_eq!(r.gained(), 10);
    r.assert_status(RESOLVED);
    assert!(!r.owner.is_logged_in(), "封禁没有作废会话");
    r.s.try_login("owner@example.com", PASSWORD).expect(403);
}

/// account-web / 举报 / 不能封禁同级
#[test]
fn cannot_ban_an_equal() {
    let s = free();
    set(&s, &[("reporter_reward_score", 10)]);
    let (_, target) = s.admin_user("target@example.com");
    let (_, admin) = s.admin_user("admin@example.com");
    let (_, reporter) = s.normal_user("a@example.com", None);
    let tid = upload(&target, "bad", "steve", true, &skin(1));
    report(&reporter, tid).ok();
    let before = score(&reporter);
    review(&admin, number(&only_report(&admin)["id"]), "ban").refused();
    assert!(target.is_logged_in(), "对方的会话没了");
    s.login("target@example.com");
    target.page("/admin").expect(200);
    assert_eq!(score(&reporter), before, "没处理成却给了奖励");
}

/// account-web / 举报 / 只有管理员能处理（需求正文，没有单独的场景）
#[test]
fn only_admins_review_reports() {
    let r = Reported::new(-5, 10);
    for browser in [&r.owner, &r.reporter] {
        browser.get("/admin/reports/list").expect(403);
        review(browser, r.id, "delete").expect(403);
    }
    review(&r.admin, r.id, "nonsense").invalid("action");
    r.assert_status(PENDING);
    assert_eq!(texture(&r.owner, r.tid)["tid"], r.tid);
    assert_eq!(r.gained(), -5);
}

/// account-web / 举报 / 举报通过
/// design D6"文件被最后一条材质记录用完才删"：举报删除也看引用，别人的同图材质不丢文件。
#[test]
fn accepted_report_keeps_shared_file() {
    let r = Reported::new(0, 0);
    // 先有公开的，别人传不了一样的；上传者先改成私有，别人再传，再举报别人那条。
    switch_privacy(&r.owner, r.tid).ok();
    let (_, copier) = r.s.normal_user("copier@example.com", None);
    let copy = upload(&copier, "copy", "steve", true, &skin(1));
    let hash = string(&texture(&copier, copy)["hash"]);
    assert_eq!(string(&texture(&r.owner, r.tid)["hash"]), hash, "两条应该是同一个文件，不然测不到要测的");
    report(&r.reporter, copy).ok();
    let list = reports(&r.admin);
    let row = list.iter().find(|row| row["tid"] == copy).unwrap_or_else(|| panic!("没有新的举报：{list:?}"));

    review(&r.admin, number(&row["id"]), "delete").ok();
    r.admin.get(&format!("/texture/{copy}")).expect(404);
    assert_eq!(file_status(&r.s, &hash), 200, "别人的同图材质丢了文件");
    assert_eq!(texture(&r.owner, r.tid)["tid"], r.tid);
}

// ---------------------------------------------------------------- 没验证邮箱的限制

/// account-web / 没验证邮箱的限制 / 没验证
#[test]
fn unverified_users_are_limited() {
    let s = free();
    let (_, browser) = s.normal_user("a@example.com", Some("Steve"));
    let (_, other) = s.normal_user("b@example.com", None);
    let own = upload(&browser, "own", "steve", true, &skin(1));
    let others = upload(&other, "others", "steve", true, &skin(2));
    let id = pid(&browser, "Steve");
    s.set_option("require_verification", "true");

    try_upload(&browser, "new", "steve", true, &skin(3)).expect(403);
    let html = browser.page("/user").expect(200).text();
    assert!(html.contains("验证你的邮箱"), "没有提示去验证：{html}");

    // 管理角色。
    browser.get("/user/player/list").expect(403);
    browser.post("/user/player", json!({"name": "Alex"})).expect(403);
    browser.put(&format!("/user/player/{id}/name"), json!({"name": "Alex"})).expect(403);
    browser.put(&format!("/user/player/{id}/textures"), json!({"skin": own})).expect(403);
    browser.delete(&format!("/user/player/{id}/textures"), json!({"type": ["skin"]})).expect(403);
    browser.delete(&format!("/user/player/{id}"), json!({})).expect(403);
    // 改材质。
    browser.put(&format!("/texture/{own}/name"), json!({"name": "renamed"})).expect(403);
    browser.put(&format!("/texture/{own}/type"), json!({"type": "alex"})).expect(403);
    switch_privacy(&browser, own).expect(403);
    delete_texture(&browser, own).expect(403);
    // 举报。
    report(&browser, others).expect(403);

    // 其他的照常。
    sign(&browser).ok();
    collect(&browser, others).ok();
    assert_eq!(closet_ids(&browser), [own, others]);
    assert_eq!(sorted(library(&browser, "filter=skin")), [own, others]);

    // 关掉以后恢复，上面那些一样都没做成。
    s.set_option("require_verification", "false");
    assert_eq!(pid(&browser, "Steve"), id);
    assert!(s.find("Alex").is_none());
    let row = texture(&browser, own);
    assert_eq!((&row["name"], &row["type"], &row["public"]), (&json!("own"), &json!("steve"), &json!(true)));
    assert!(reports(&s.super_admin()).is_empty(), "没验证的人举报成了");
    upload(&browser, "new", "steve", true, &skin(3));
}
