//! 首页、用户中心、皮肤库、管理后台的页面。内容照 blessing-skin 的 `resources/views`，
//! 列表由 `static/app.js` 取接口再画，这里给出位置和要用的数据。

use std::fmt::Write;

use axum::Router;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::routing::{MethodRouter, get};
use serde_json::{Value, json};

use super::page::{self, Area, COLORS, Html, Page, esc, markdown, rich};
use super::{Answer, App, Visit, redirect};
use crate::Site;
use crate::http::API_ROOT;
use crate::site::Refusal;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/", show("/", |s, v| Ok(page::home(s, v))))
        .route("/user", full("/user", dashboard))
        .route("/user/closet", full("/user/closet", closet))
        .route("/user/player", full("/user/player", players))
        .route("/user/reports", show("/user/reports", reports))
        .route("/user/profile", full("/user/profile", profile))
        .route("/user/ygg", full("/user/ygg", ygg))
        .route("/user/ygg-log", full("/user/ygg-log", |s, v| Ok(ygg_log(s, v, Area::User, "/user/ygg-log/list"))))
        .route("/user/oauth/manage", full("/user/oauth/manage", |s, v| Ok(simple(s, v, "oauth", "general.oauth-manage", Area::User))))
        .route("/skinlib", full("/skinlib", |s, v| Ok(simple(s, v, "skinlib", "general.skinlib", Area::None))))
        .route("/skinlib/show/{id}", full("/skinlib/show", texture))
        .route("/skinlib/upload", full("/skinlib/upload", upload))
        .route("/admin", full("/admin", admin))
        .route("/admin/users", full("/admin/users", |s, v| Ok(simple(s, v, "admin-users", "general.user-manage", Area::Admin))))
        .route("/admin/players", full("/admin/players", |s, v| Ok(simple(s, v, "admin-players", "general.player-manage", Area::Admin))))
        .route("/admin/reports", full("/admin/reports", |s, v| Ok(simple(s, v, "admin-reports", "general.report-manage", Area::Admin))))
        .route("/admin/i18n", full("/admin/i18n", i18n))
        .route("/admin/customize", full("/admin/customize", |s, v| Ok(options(s, v, "/admin/customize", "general.customize", CUSTOMIZE))))
        .route("/admin/score", full("/admin/score", |s, v| Ok(options(s, v, "/admin/score", "general.score-options", SCORE))))
        .route("/admin/options", full("/admin/options", |s, v| Ok(options(s, v, "/admin/options", "general.options", GENERAL))))
        .route("/admin/resource", full("/admin/resource", resource))
        .route("/admin/ygg", full("/admin/ygg", ygg_config))
        .route("/admin/ygg-log", full("/admin/ygg-log", |s, v| Ok(ygg_log(s, v, Area::Admin, "/admin/ygg-log/list"))))
        .route("/admin/status", full("/admin/status", status))
        .route("/.well-known/change-password", show("", |_, _| Ok(redirect("/user/profile"))))
}

/// 不认会话的：样式、脚本。
pub fn statics() -> Router<App> {
    Router::new().route("/static/{name}", get(async |Path(name): Path<String>, headers: HeaderMap| page::static_file(&name, &headers)))
}

type Draw<T> = fn(&Site, &Visit) -> Result<T, Refusal>;

fn show(_: &'static str, draw: Draw<Response>) -> MethodRouter<App> {
    get(move |State(app): State<App>, visit: Visit| async move {
        let answer: Answer = app.run(move |s| draw(s, &visit).unwrap_or_else(|why| visit.refused(s, &why, None))).await;
        answer
    })
}

fn full(path: &'static str, draw: Draw<Page>) -> MethodRouter<App> {
    get(move |State(app): State<App>, visit: Visit| async move {
        let answer: Answer = app
            .run(move |s| match draw(s, &visit) {
                Ok(page) => page::full(s, &visit, path, page),
                Err(why) => visit.refused(s, &why, None),
            })
            .await;
        answer
    })
}

/// 内容全由脚本画的页面。
fn simple(s: &Site, v: &Visit, name: &'static str, title: &str, area: Area) -> Page {
    Page { name, title: s.tr(v.locale, title, &[]), area, body: r#"<div id="app"></div>"#.into(), extra: Value::Null }
}

fn card(title: &str, body: &str) -> String {
    format!(r#"<section class="card"><h2>{}</h2>{body}</section>"#, esc(title))
}

// ---------------------------------------------------------------- 用户中心

/// 要验证邮箱而还没验证时的提示，配了发信的带重发按钮。
fn verification(s: &Site, v: &Visit) -> String {
    if s.option("require_verification") != "true" || v.user().verified {
        return String::new();
    }
    let tr = |key: &str| s.tr(v.locale, key, &[]);
    let resend = if s.can_mail() {
        let mut form = Html::form("/user/email-verification", "", v);
        form.submit(s, "front-end.user.verification.resend");
        form.out
    } else {
        String::new()
    };
    format!(
        r#"<section class="card warn" id="verification"><h2>{}</h2><p>{}</p>{resend}</section>"#,
        esc(&tr("front-end.user.verification.title")),
        esc(&tr("front-end.user.verification.message"))
    )
}

fn dashboard(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let tr = |key: &str, args: &[(&'static str, String)]| s.tr(v.locale, key, args);
    let (from, to) = s.sign_score();
    let back = if s.option("return_score") == "true" { "user.score-intro.will-return-score" } else { "user.score-intro.no-return-score" };
    let about = tr(
        "user.score-intro.introduction",
        &[
            ("return-score", tr(back, &[])),
            ("initial_score", s.option("user_initial_score")),
            ("score-from", from.to_string()),
            ("score-to", to.to_string()),
        ],
    );
    let mut rates = String::new();
    for (key, option) in [("storage", "score_per_storage"), ("player", "score_per_player"), ("closet", "score_per_closet_item")] {
        let line = tr(&format!("user.score-intro.rates.{key}"), &[("score", s.option(option))]);
        let _ = write!(rates, "<li>{}</li>", esc(&line));
    }
    let about = about.lines().fold(String::new(), |out, line| out + &esc(line.trim()) + "<br>");
    let intro = format!(
        r#"<details class="fold"><summary>{}</summary><p>{about}</p><ul>{rates}</ul></details>"#,
        esc(&tr("user.score-intro.title", &[]))
    );
    let used = card(&tr("front-end.user.used.title", &[]), &format!(r#"<div id="app"></div>{intro}"#));
    let news = card(&tr("user.announcement", &[]), &markdown(&s.localized("announcement", v.locale)));
    let body = format!(r#"{}<p>{}</p><div class="two">{used}{news}</div>"#, verification(s, v), esc(&v.user().nickname));
    Ok(Page { name: "dashboard", title: tr("general.dashboard", &[]), area: Area::User, body, extra: Value::Null })
}

fn closet(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let body = format!(r#"{}<div class="two wide-left"><div id="app"></div><div id="preview" class="card"></div></div>"#, verification(s, v));
    Ok(Page { body, ..simple(s, v, "closet", "general.my-closet", Area::User) })
}

fn players(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let tr = |key: &str, args: &[(&'static str, String)]| s.tr(v.locale, key, args);
    let notice = card(&tr("general.notice", &[]), &format!("<p>{}</p>", esc(&tr("user.player.login-notice", &[]))));
    let body = format!(
        r#"<div class="two wide-left"><div><div id="app"></div>{notice}</div><div id="preview" class="card"></div></div>"#
    );
    let rule = tr(&format!("user.player.player-name-rule.{}", s.option("player_name_rule")), &[]);
    let length = [("min", s.option("player_name_length_min")), ("max", s.option("player_name_length_max"))];
    let cost = tr("user.score-intro.rates.player", &[("score", s.option("score_per_player"))]);
    let extra = json!({ "rule": rule, "length": tr("user.player.player-name-length", &length), "cost": cost });
    Ok(Page { body, extra, ..simple(s, v, "players", "general.player-manage", Area::User) })
}

/// 我的举报由服务器直接出，照原版；要 JSON 的给 JSON。
fn reports(s: &Site, v: &Visit) -> Result<Response, Refusal> {
    let page = s.own_reports(v.user().id, v.page());
    if v.wants_json {
        return Ok(super::json_response(axum::http::StatusCode::OK, &page));
    }
    let tr = |key: &str| esc(&s.tr(v.locale, key, &[]));
    let mut body = format!(
        r#"<div class="scroll"><table><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>"#,
        tr("front-end.report.tid"),
        tr("front-end.report.reason"),
        tr("front-end.report.status-title"),
        tr("front-end.report.time")
    );
    for row in page["data"].as_array().into_iter().flatten() {
        let _ = write!(
            body,
            r#"<tr><td><a href="/skinlib/show/{tid}">{tid}</a></td><td>{}</td><td>{}</td><td>{}</td></tr>"#,
            esc(row["reason"].as_str().unwrap_or_default()),
            tr(&format!("front-end.report.status.{}", row["status"])),
            esc(row["report_at"].as_str().unwrap_or_default()),
            tid = row["tid"],
        );
    }
    let _ = write!(body, r#"</tbody></table></div><nav class="pages">"#);
    let (now, last) = (page["current_page"].as_u64().unwrap_or(1), page["last_page"].as_u64().unwrap_or(1));
    if now > 1 {
        let _ = write!(body, r#"<a class="button" href="?page={}">{}</a>"#, now - 1, tr("front-end.vendor.datatable.prev"));
    }
    let _ = write!(body, "<span>{now} / {last}</span>");
    if now < last {
        let _ = write!(body, r#"<a class="button" href="?page={}">{}</a>"#, now + 1, tr("front-end.vendor.datatable.next"));
    }
    body.push_str("</nav>");
    Ok(page::full(s, v, "/user/reports", Page { body, ..simple(s, v, "reports", "general.my-reports", Area::User) }))
}

fn profile(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let tr = |key: &str| s.tr(v.locale, key, &[]);
    let user = v.user();
    // 几个表单都提交到同一个接口，用 `action` 分
    let form = |action: &str, next: &str| {
        let mut form = Html::form("/user/profile", next, v);
        let _ = write!(form.out, r#"<input type="hidden" name="action" value="{action}">"#);
        form
    };
    let mut body = String::from(r#"<div class="two">"#);

    let avatar = format!(
        r#"<p><img src="/avatar/user/{}?size=100" width="100" height="100" alt=""></p><p>{}</p><button type="button" id="reset-avatar">{}</button>"#,
        user.id,
        esc(&tr("site.avatar-notice")),
        esc(&tr("user.profile.avatar.reset"))
    );
    body += &card(&tr("user.profile.avatar.title"), &avatar);

    let mut nickname = form("nickname", "/user/profile");
    let _ = write!(
        nickname.out,
        r#"<label class="field"><span>{}</span><input name="new_nickname" value="{}" maxlength="255" required></label>"#,
        esc(&tr("general.user.nickname")),
        esc(&user.nickname)
    );
    nickname.submit(s, "general.submit");
    body += &card(&tr("user.profile.nickname.title"), &nickname.out);

    let mut password = form("password", "/auth/login");
    password.input(s, "current_password", "user.profile.password.old", "password", "current-password", true);
    password.input(s, "new_password", "user.profile.password.new", "password", "new-password", true);
    password.input(s, "confirm", "user.profile.password.confirm", "password", "new-password", true);
    password.submit(s, "user.profile.password.button");
    body += &card(&tr("user.profile.password.title"), &password.out);

    let mut email = form("email", "/auth/login");
    let _ = write!(
        email.out,
        r#"<label class="field"><span>{}</span><input name="email" type="email" value="{}" autocomplete="email" required></label>"#,
        esc(&tr("user.profile.email.new")),
        esc(&user.email)
    );
    email.input(s, "password", "user.profile.email.password", "password", "current-password", true);
    email.submit(s, "user.profile.email.button");
    body += &card(&tr("user.profile.email.title"), &email.out);

    let delete = if user.is_admin() {
        format!("<p>{}</p>", esc(&tr("user.profile.delete.admin")))
    } else {
        let site = [("site", s.localized("site_name", v.locale))];
        let mut form = form("delete", "/");
        let notice = tr("user.profile.delete.modal-notice").lines().fold(String::new(), |out, line| out + &esc(line.trim()) + "<br>");
        let _ = write!(form.out, "<p>{notice}</p>");
        form.input(s, "password", "user.profile.delete.password", "password", "current-password", true);
        form.submit(s, "user.profile.delete.button");
        format!(
            r#"<p>{}</p><details class="fold danger"><summary>{}</summary>{}</details>"#,
            esc(&s.tr(v.locale, "user.profile.delete.notice", &site)),
            esc(&tr("user.profile.delete.modal-title")),
            form.out
        )
    };
    body += &card(&tr("user.profile.delete.title"), &delete);
    body += "</div>";
    Ok(Page { body, ..simple(s, v, "profile", "general.profile", Area::User) })
}

/// 游戏和启动器要填的接口根地址。
fn api_root(s: &Site, v: &Visit) -> String {
    v.caller.site_url(s) + API_ROOT
}

/// 快速配置启动器：复制地址，或者把按钮拖到启动器里。
fn ygg(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let tr = |key: &str| esc(&s.tr(v.locale, key, &[]));
    let root = esc(&api_root(s, v));
    let body = format!(
        r#"<section class="card"><p>{} <code>{root}</code></p><p>{}</p><p><button type="button" class="primary" id="ygg-dnd" draggable="true" data-url="{root}">{}</button></p></section>"#,
        tr("yggdrasil.dnd.url"),
        tr("yggdrasil.dnd.tip"),
        tr("yggdrasil.dnd.button")
    );
    Ok(Page { body, ..simple(s, v, "ygg", "yggdrasil.dnd.title", Area::User) })
}

fn ygg_log(s: &Site, v: &Visit, area: Area, list: &str) -> Page {
    let tr = |key: &str| s.tr(v.locale, key, &[]);
    let actions = ["authenticate", "refresh", "validate", "invalidate", "signout", "join"];
    let actions: serde_json::Map<String, Value> =
        actions.iter().map(|a| ((*a).to_owned(), tr(&format!("yggdrasil.log.actions.{a}")).into())).collect();
    let extra = json!({
        "list": list, "all": area == Area::Admin, "actions": actions,
        "action": tr("yggdrasil.log.header.action"), "time": tr("yggdrasil.log.header.time"), "none": tr("yggdrasil.log.no-records"),
    });
    Page { extra, ..simple(s, v, "ygg-log", "yggdrasil.log.title", area) }
}

// ---------------------------------------------------------------- 皮肤库

fn texture(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let t = s.shown_texture(v.user.as_ref(), v.id()?)?;
    let owner = s.user(t.uploader);
    let me = v.user.as_ref();
    let mut extra = s.texture_json(&t);
    extra["mine"] = json!(me.is_some_and(|u| u.id == t.uploader || u.is_admin()));
    extra["in_closet"] = json!(me.is_some_and(|u| s.closet_ids(u.id).contains(&t.id)));
    extra["nickname"] = json!(owner.as_ref().map_or_else(|| s.tr(v.locale, "general.unexistent-user", &[]), |u| u.nickname.clone()));
    extra["uploader_exists"] = json!(owner.is_some());
    extra["staff"] = json!(owner.is_some_and(|u| u.is_admin()));
    extra["download"] = json!(s.option("allow_downloading_texture") == "true");
    extra["report"] = json!(s.option("reporter_score_modification").parse::<i64>().unwrap_or(0));
    let body = r#"<div class="two wide-left"><div id="preview" class="card"></div><div id="app"></div></div>"#.into();
    Ok(Page { name: "texture", title: t.name.clone(), area: Area::None, body, extra })
}

fn upload(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let tr = |key: &str, args: &[(&'static str, String)]| s.tr(v.locale, key, args);
    let rule = match s.option("texture_name_regexp") {
        regexp if regexp.is_empty() => tr("skinlib.upload.name-rule", &[]),
        regexp => tr("skinlib.upload.name-rule-regexp", &[("regexp", regexp)]),
    };
    let private = tr("skinlib.upload.private-score-notice", &[("score", s.option("private_score_per_storage"))]);
    let policy = s.localized("content_policy", v.locale);
    let policy = if policy.is_empty() { policy } else { format!(r#"<section class="card">{}</section>"#, markdown(&policy)) };
    let number = |name: &str| s.option(name).parse::<i64>().unwrap_or(0);
    let extra = json!({
        "rule": rule, "private_notice": private, "public": number("score_per_storage"), "private": number("private_score_per_storage"),
        "closet": number("score_per_closet_item"), "award": number("score_award_per_texture"),
    });
    let body = format!(r#"<div class="two"><div><div id="app"></div>{policy}</div><div id="preview" class="card"></div></div>"#);
    Ok(Page { body, extra, ..simple(s, v, "upload", "skinlib.upload.title", Area::None) })
}

// ---------------------------------------------------------------- 管理后台

fn admin(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let tr = |key: &str| esc(&s.tr(v.locale, key, &[]));
    let sum = s.totals();
    let mut body = String::from(r#"<div class="tiles">"#);
    for (key, label) in [("users", "total-users"), ("players", "total-players"), ("textures", "total-textures")] {
        let _ = write!(body, "<div><b>{}</b><span>{}</span></div>", sum[key], tr(&format!("admin.index.{label}")));
    }
    let kb = sum["storage"].as_i64().unwrap_or(0);
    let size = if kb >= 1024 { format!("{:.1} MB", kb as f64 / 1024.0) } else { format!("{kb} KB") };
    let _ = write!(body, "<div><b>{size}</b><span>{}</span></div></div>", tr("admin.index.disk-usage"));
    body += &card(&s.tr(v.locale, "admin.index.overview", &[]), r#"<div id="chart"></div>"#);

    let mut form = Html::form("/admin/notifications/send", "", v);
    let _ = write!(form.out, r#"<label class="field"><span>{}</span><select name="receiver">"#, tr("admin.notifications.receiver.title"));
    for to in ["all", "normal", "uid", "email"] {
        let _ = write!(form.out, r#"<option value="{to}">{}</option>"#, tr(&format!("admin.notifications.receiver.{to}")));
    }
    form.out.push_str("</select></label>");
    let _ = write!(
        form.out,
        r#"<label class="field" data-for="uid" hidden><span>UID</span><input name="uid" type="number" min="1"></label><label class="field" data-for="email" hidden><span>{}</span><input name="email" type="email"></label><label class="field"><span>{}</span><input name="title" maxlength="20" required></label><label class="field"><span>{}</span><textarea name="content" rows="5"></textarea></label>"#,
        tr("general.user.email"),
        tr("admin.notifications.title"),
        tr("admin.notifications.content")
    );
    form.submit(s, "general.submit");
    body += &card(&s.tr(v.locale, "admin.notifications.send.title", &[]), &form.out);
    Ok(Page { body, ..simple(s, v, "admin", "general.dashboard", Area::Admin) })
}

fn i18n(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let mut form = Html::form("/admin/i18n", "/admin/i18n", v);
    form.input(s, "group", "admin.i18n.group", "text", "off", true);
    form.input(s, "key", "admin.i18n.key", "text", "off", true);
    form.input(s, "text", "admin.i18n.text", "text", "off", true);
    form.submit(s, "general.submit");
    let body = format!(r#"<div id="app"></div>{}"#, card(&s.tr(v.locale, "admin.i18n.add", &[]), &form.out));
    Ok(Page { body, ..simple(s, v, "i18n", "general.i18n", Area::Admin) })
}

fn status(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let tr = |key: &str| esc(&s.tr(v.locale, key, &[]));
    let rows = [
        (tr("admin.status.bs.version"), env!("CARGO_PKG_VERSION").to_owned()),
        (tr("admin.status.server.os"), format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)),
        (tr("site.api-root"), esc(&api_root(s, v))),
    ];
    let rows = rows.iter().fold(String::new(), |out, (name, value)| out + &format!("<tr><th>{name}</th><td>{value}</td></tr>"));
    let body = card(&s.tr(v.locale, "admin.status.info", &[]), &format!("<table>{rows}</table>"));
    Ok(Page { body, ..simple(s, v, "status", "general.status", Area::Admin) })
}

/// 设置项怎么填。
enum Fill {
    Text,
    Number,
    /// 带正负号的数。
    Signed,
    Check,
    Area,
    /// 选项的值，和说明文字的键；键是空的直接显示值。
    Select(&'static [(&'static str, &'static str)]),
    Color(&'static str),
}

/// 一个表单：界面文字的前缀，和里面的设置项。
type Form = (&'static str, &'static [(&'static str, Fill)]);

const CUSTOMIZE: &[Form] = &[
    ("options.homepage", &[
        ("home_pic_url", Fill::Text),
        ("favicon_url", Fill::Text),
        ("transparent_navbar", Fill::Check),
        ("hide_intro", Fill::Check),
        ("fixed_bg", Fill::Check),
        ("copyright_text", Fill::Area),
    ]),
    ("admin.customize.change-color", &[("navbar_color", Fill::Color("")), ("sidebar_color", Fill::Color("dark-"))]),
    ("options.customJsCss", &[("custom_css", Fill::Area), ("custom_js", Fill::Area)]),
];

const SCORE: &[Form] = &[
    ("options.rate", &[
        ("score_per_storage", Fill::Number),
        ("private_score_per_storage", Fill::Number),
        ("score_per_closet_item", Fill::Number),
        ("return_score", Fill::Check),
        ("score_per_player", Fill::Number),
        ("user_initial_score", Fill::Number),
    ]),
    ("options.report", &[("reporter_score_modification", Fill::Signed), ("reporter_reward_score", Fill::Number)]),
    ("options.sign", &[("sign_score", Fill::Text), ("sign_gap_time", Fill::Number), ("sign_after_zero", Fill::Check)]),
    ("options.sharing", &[
        ("score_award_per_texture", Fill::Number),
        ("take_back_scores_after_deletion", Fill::Check),
        ("score_award_per_like", Fill::Number),
    ]),
];

const GENERAL: &[Form] = &[
    ("options.general", &[
        ("site_name", Fill::Text),
        ("site_description", Fill::Text),
        ("site_url", Fill::Text),
        ("allow_registration", Fill::Check),
        ("register_with_player_name", Fill::Check),
        ("require_verification", Fill::Check),
        ("regs_per_ip", Fill::Number),
        ("max_upload_file_size", Fill::Number),
        ("max_texture_width", Fill::Number),
        ("player_name_rule", Fill::Select(&[
            ("game", "options.general.player_name_rule.game"),
            ("official", "options.general.player_name_rule.official"),
            ("cjk", "options.general.player_name_rule.cjk"),
            ("utf8", "options.general.player_name_rule.utf8"),
            ("custom", "options.general.player_name_rule.custom"),
        ])),
        ("custom_player_name_regexp", Fill::Text),
        ("player_name_length_min", Fill::Number),
        ("player_name_length_max", Fill::Number),
        ("auto_del_invalid_texture", Fill::Check),
        ("allow_downloading_texture", Fill::Check),
        ("status_code_for_private", Fill::Select(&[("403", ""), ("404", "")])),
        ("texture_name_regexp", Fill::Text),
        ("content_policy", Fill::Area),
    ]),
    ("options.announ", &[("announcement", Fill::Area)]),
    ("options.meta", &[("meta_keywords", Fill::Text), ("meta_description", Fill::Text), ("meta_extras", Fill::Area)]),
    ("options.recaptcha", &[
        ("recaptcha_sitekey", Fill::Text),
        ("recaptcha_secretkey", Fill::Text),
        ("recaptcha_invisible", Fill::Check),
    ]),
];

const RESOURCE: &[Form] = &[
    ("options.resources", &[
        ("force_ssl", Fill::Check),
        ("auto_detect_asset_url", Fill::Check),
        ("cache_expire_time", Fill::Number),
        ("cdn_address", Fill::Text),
    ]),
    ("options.cache", &[("enable_avatar_cache", Fill::Check), ("enable_preview_cache", Fill::Check)]),
];

const YGG: &[Form] = &[("yggdrasil.config.common", &[
    ("ygg_uuid_algorithm", Fill::Select(&[
        ("v3", "yggdrasil.config.common.ygg_uuid_algorithm.v3"),
        ("v4", "yggdrasil.config.common.ygg_uuid_algorithm.v4"),
    ])),
    ("ygg_token_expire_1", Fill::Number),
    ("ygg_token_expire_2", Fill::Number),
    ("ygg_tokens_limit", Fill::Number),
    ("ygg_login_fails", Fill::Number),
    ("ygg_login_lock", Fill::Number),
    ("ygg_skin_domain", Fill::Text),
    ("ygg_search_profile_max", Fill::Number),
    ("ygg_enable_ali", Fill::Check),
    ("ygg_enable_profile_key", Fill::Check),
])];

fn options(s: &Site, v: &Visit, action: &str, title: &str, forms: &[Form]) -> Page {
    // 有的键底下还分 `title`、`hint`，有的键本身就是标题；没有这个键时 `tr` 返回键本身
    let find = |keys: &[String]| {
        keys.iter().find_map(|key| {
            let text = s.tr(v.locale, key, &[]);
            (text != *key).then_some(text)
        })
    };
    let mut body = String::from(r#"<div class="two">"#);
    for (prefix, fields) in forms {
        let mut form = Html::form(action, "", v);
        for (name, fill) in *fields {
            // 界面文字先找 blessing-skin 的，没有的用自己补的
            let part = |part: &str| find(&[format!("{prefix}.{name}.{part}"), format!("site.options.{name}.{part}")]);
            let label = part("title")
                .or_else(|| find(&[format!("{prefix}.{name}"), format!("site.options.{name}")]))
                .unwrap_or_else(|| (*name).to_owned());
            let value = esc(&s.localized(name, v.locale));
            let _ = match fill {
                Fill::Check => {
                    let checked = if value == "true" { " checked" } else { "" };
                    let text = part("label").unwrap_or(label);
                    // 没勾的框不会提交，前面垫一个 false；重名的留后一个
                    write!(
                        form.out,
                        r#"<input type="hidden" name="{name}" value="false"><label class="check"><input type="checkbox" name="{name}" value="true"{checked}><span>{}</span></label>"#,
                        esc(&text)
                    )
                }
                _ => {
                    let input = match fill {
                        Fill::Number => format!(r#"<input name="{name}" type="number" min="0" value="{value}">"#),
                        Fill::Signed => format!(r#"<input name="{name}" type="number" value="{value}">"#),
                        Fill::Area => format!("<textarea name=\"{name}\" rows=\"6\">\n{value}</textarea>"),
                        Fill::Select(all) => {
                            let choices = all.iter().fold(String::new(), |out, (choice, key)| {
                                let text = if key.is_empty() { (*choice).to_owned() } else { esc(&s.tr(v.locale, key, &[])) };
                                let now = if *choice == value { " selected" } else { "" };
                                out + &format!(r#"<option value="{choice}"{now}>{text}</option>"#)
                            });
                            format!(r#"<select name="{name}">{choices}</select>"#)
                        }
                        Fill::Color(shade) => {
                            // 侧栏分深浅两套，照 AdminLTE 的 `sidebar-dark-<色名>`
                            let shades: &[&str] = if shade.is_empty() { &[""] } else { &["dark-", "light-"] };
                            let mut choices = String::new();
                            for (shade, (color, _)) in shades.iter().flat_map(|shade| COLORS.iter().map(move |c| (shade, c))) {
                                let now = if value == format!("{shade}{color}") { " selected" } else { "" };
                                let _ = write!(choices, r#"<option{now}>{shade}{color}</option>"#);
                            }
                            format!(r#"<select name="{name}">{choices}</select>"#)
                        }
                        _ => format!(r#"<input name="{name}" value="{value}">"#),
                    };
                    write!(form.out, r#"<label class="field"><span>{}</span>{input}</label>"#, esc(&label))
                }
            };
            // 原版这几条说的是 PHP 和它的目录，用不上
            if !matches!(*name, "max_upload_file_size" | "favicon_url" | "cdn_address") {
                for text in ["addon", "hint", "description"].iter().filter_map(|p| part(p)) {
                    let _ = write!(form.out, r#"<p class="hint">{}</p>"#, rich(&text));
                }
            }
        }
        form.submit(s, "general.submit");
        let title = find(&[format!("{prefix}.title")]).unwrap_or_else(|| "reCAPTCHA".into());
        body += &card(&title, &form.out);
    }
    body += "</div>";
    Page { body, ..simple(s, v, "options", title, Area::Admin) }
}

fn resource(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let mut page = options(s, v, "/admin/resource", "general.res-options", RESOURCE);
    let _ = write!(
        page.body,
        r#"<p class="hint">{}</p><button type="button" id="clear-cache">{}</button>"#,
        esc(&s.tr(v.locale, "options.res-warning", &[])),
        esc(&s.tr(v.locale, "options.cache.clear", &[]))
    );
    Ok(page)
}

fn ygg_config(s: &Site, v: &Visit) -> Result<Page, Refusal> {
    let mut page = options(s, v, "/admin/ygg", "yggdrasil.config.title", YGG);
    let _ = write!(
        page.body,
        r#"<section class="card"><p>{} <code>{}</code></p><p>{}</p></section>"#,
        esc(&s.tr(v.locale, "yggdrasil.config.url.label", &[])),
        esc(&api_root(s, v)),
        esc(&s.tr(v.locale, "yggdrasil.config.url.notice", &[]))
    );
    Ok(page)
}
