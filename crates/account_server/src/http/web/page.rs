//! 拼页面。放进页面的文字一律经过 [`esc`]，放进脚本块的 JSON 经过 [`json_block`]。
//! 原样放进去的只有 [`markdown`] 转出来的，和管理员写的 `custom_css`、`custom_js`、`meta_extras`。

use std::fmt::Write;
use std::sync::LazyLock;

use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use super::Visit;
use crate::lang::LOCALES;
use crate::{Site, secret};

/// 转义，放在标签之间和引号括着的属性里都安全。
pub fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// 界面文字里自带的几种不带属性的标签留着，别的照样转义。
pub fn rich(text: &str) -> String {
    let mut out = esc(text);
    for tag in ["b", "code", "br", "p"] {
        out = out.replace(&format!("&lt;{tag}&gt;"), &format!("<{tag}>")).replace(&format!("&lt;/{tag}&gt;"), &format!("</{tag}>"));
    }
    out
}

/// 给脚本读的一块 JSON。`<` 写成转义，里面的文字关不掉 `<script>`。
fn json_block(id: &str, value: &Value) -> String {
    let text = value.to_string().replace('<', "\\u003c").replace('>', "\\u003e").replace('&', "\\u0026");
    format!(r#"<script type="application/json" id="{id}">{text}</script>"#)
}

/// Markdown 转成 HTML。里面夹的 HTML 当普通文字，链接只留 http、https、mailto 和站内的。
pub fn markdown(text: &str) -> String {
    use pulldown_cmark::{Event, Options, Parser, Tag, html};
    fn safe(url: &str) -> bool {
        match url.split_once(':') {
            // 冒号在路径里的不是协议
            Some((scheme, _)) if !scheme.contains(['/', '?', '#']) => {
                ["http", "https", "mailto"].iter().any(|s| scheme.eq_ignore_ascii_case(s))
            }
            _ => true,
        }
    }
    let events = Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH).map(|event| match event {
        Event::Html(t) | Event::InlineHtml(t) => Event::Text(t),
        Event::Start(Tag::Link { link_type, dest_url, title, id }) if !safe(&dest_url) => {
            Event::Start(Tag::Link { link_type, dest_url: "".into(), title, id })
        }
        Event::Start(Tag::Image { link_type, dest_url, title, id }) if !safe(&dest_url) => {
            Event::Start(Tag::Image { link_type, dest_url: "".into(), title, id })
        }
        other => other,
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

// ---------------------------------------------------------------- 静态文件

struct Static {
    name: &'static str,
    kind: &'static str,
    body: &'static [u8],
    hash: LazyLock<String>,
}

macro_rules! statics {
    ($($name:literal: $kind:literal,)*) => {
        [$(Static {
            name: $name,
            kind: $kind,
            body: include_bytes!(concat!("../../../static/", $name)),
            hash: LazyLock::new(|| secret::sha256_hex(include_bytes!(concat!("../../../static/", $name)))[..16].to_owned()),
        }),*]
    };
}

static STATICS: [Static; 4] = statics! {
    "app.css": "text/css; charset=utf-8",
    "app.js": "text/javascript; charset=utf-8",
    "skin3d.js": "text/javascript; charset=utf-8",
    "icon.svg": "image/svg+xml",
};

/// 静态文件。网址带内容的哈希，能一直缓存。
pub fn static_file(name: &str, headers: &HeaderMap) -> Response {
    match STATICS.iter().find(|f| f.name == name) {
        Some(f) => crate::http::cached(headers, &f.hash, "31536000, immutable", f.kind, f.body.to_vec()),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// 静态文件的网址，已经转义。
fn asset(site: &Site, name: &str) -> String {
    let file = STATICS.iter().find(|f| f.name == name).expect("只引用有的文件");
    let mut base = site.option("cdn_address");
    if base.is_empty() && site.option("auto_detect_asset_url") != "true" {
        base = site.option("site_url");
    }
    esc(&format!("{base}/static/{name}?v={}", *file.hash))
}

// ---------------------------------------------------------------- 表单

/// 正在拼的一段 HTML，和它用的语言。
pub struct Html {
    pub out: String,
    locale: &'static str,
}

impl Html {
    /// 提交到 `action` 的表单。没有 JS 时直接提交，有 JS 时由 `app.js` 接过去，做成了去 `next`，空的留在原页。
    pub fn form(action: &str, next: &str, visit: &Visit) -> Html {
        let mut html = Html { out: String::new(), locale: visit.locale };
        html.open(action, next, visit);
        html
    }

    /// 只有 `body` 的表单，不管有没有 JS 都由浏览器提交。`body` 是拼好的 HTML。
    pub fn plain(action: &str, body: &str, visit: &Visit) -> Html {
        let token = visit.csrf();
        let out = format!(
            r#"<form method="post" action="{}"><input type="hidden" name="_token" value="{token}">{body}</form>"#,
            esc(action)
        );
        Html { out, locale: visit.locale }
    }

    pub fn open(&mut self, action: &str, next: &str, visit: &Visit) {
        let _ = write!(
            self.out,
            r#"<form method="post" action="{}" data-ajax data-next="{}"><input type="hidden" name="_token" value="{}">"#,
            esc(action),
            esc(next),
            visit.csrf()
        );
    }

    pub fn input(&mut self, site: &Site, name: &str, label: &str, kind: &str, auto: &str, required: bool) {
        let label = esc(&site.tr(self.locale, label, &[]));
        let required = if required { " required" } else { "" };
        let _ = write!(
            self.out,
            r#"<label class="field"><span>{label}</span><input name="{name}" type="{kind}" autocomplete="{auto}"{required}></label>"#
        );
    }

    pub fn checkbox(&mut self, site: &Site, name: &str, label: &str) {
        let label = esc(&site.tr(self.locale, label, &[]));
        let _ = write!(self.out, r#"<label class="check"><input name="{name}" type="checkbox" value="1"><span>{label}</span></label>"#);
    }

    /// 图片验证码，或者填了 reCAPTCHA 时放它的框。
    pub fn captcha(&mut self, site: &Site) {
        let key = site.option("recaptcha_sitekey");
        if !key.is_empty() {
            let size = if site.option("recaptcha_invisible") == "true" { "invisible" } else { "normal" };
            let _ = write!(
                self.out,
                r#"<div class="g-recaptcha" data-sitekey="{}" data-size="{size}" data-callback="recaptchaDone"></div><script src="https://www.recaptcha.net/recaptcha/api.js" async defer></script>"#,
                esc(&key)
            );
            return;
        }
        let label = esc(&site.tr(self.locale, "front-end.auth.captcha", &[]));
        let change = esc(&site.tr(self.locale, "front-end.auth.change-captcha", &[]));
        let _ = write!(
            self.out,
            r#"<label class="field captcha"><span>{label}</span><input name="captcha" autocomplete="off" required><img src="/auth/captcha" width="100" height="34" alt="{label}" title="{change}" data-captcha></label>"#
        );
    }

    pub fn submit(&mut self, site: &Site, label: &str) {
        let label = esc(&site.tr(self.locale, label, &[]));
        let _ = write!(self.out, r#"<p class="message" role="alert" hidden></p><button class="primary">{label}</button></form>"#);
    }
}

// ---------------------------------------------------------------- 整页

/// 页面在哪一块，决定旁边的菜单。
#[derive(Clone, Copy, PartialEq)]
pub enum Area {
    User,
    Admin,
    None,
}

/// 一页有导航栏的页面。`body` 是拼好的 HTML。
pub struct Page {
    /// 脚本按它决定画什么。
    pub name: &'static str,
    /// 没转义的标题。
    pub title: String,
    pub area: Area,
    pub body: String,
    /// 给脚本的数据。
    pub extra: Value,
}

const USER_MENU: [(&str, &str); 8] = [
    ("/user", "general.dashboard"),
    ("/user/closet", "general.my-closet"),
    ("/user/player", "general.player-manage"),
    ("/user/reports", "general.my-reports"),
    ("/user/profile", "general.profile"),
    ("/user/ygg", "yggdrasil.dnd.title"),
    ("/user/ygg-log", "yggdrasil.log.title"),
    ("/user/oauth/manage", "general.oauth-manage"),
];

const ADMIN_MENU: [(&str, &str); 12] = [
    ("/admin", "general.dashboard"),
    ("/admin/users", "general.user-manage"),
    ("/admin/players", "general.player-manage"),
    ("/admin/reports", "general.report-manage"),
    ("/admin/customize", "general.customize"),
    ("/admin/i18n", "general.i18n"),
    ("/admin/score", "general.score-options"),
    ("/admin/options", "general.options"),
    ("/admin/resource", "general.res-options"),
    ("/admin/ygg", "yggdrasil.config.title"),
    ("/admin/ygg-log", "yggdrasil.log.title"),
    ("/admin/status", "general.status"),
];

const LANGUAGES: [(&str, &str); 5] =
    [("zh_CN", "简体中文"), ("zh_TW", "繁體中文"), ("en", "English"), ("es_ES", "Español"), ("ru_RU", "Русский")];
const _: () = assert!(LANGUAGES.len() == LOCALES.len());

/// 能选的配色，名字照 blessing-skin 的 `OptionsController::customize`（AdminLTE 的色名）。
pub const COLORS: [(&str, &str); 21] = [
    ("primary", "#007bff"), ("secondary", "#6c757d"), ("success", "#28a745"), ("info", "#17a2b8"), ("warning", "#ffc107"),
    ("danger", "#dc3545"), ("indigo", "#6610f2"), ("navy", "#001f3f"), ("purple", "#6f42c1"), ("fuchsia", "#f012be"),
    ("pink", "#e83e8c"), ("maroon", "#d81b60"), ("orange", "#fd7e14"), ("lime", "#01ff70"), ("teal", "#20c997"),
    ("olive", "#3d9970"), ("cyan", "#17a2b8"), ("dark", "#343a40"), ("gray", "#6c757d"), ("light", "#f8f9fa"), ("white", "#ffffff"),
];

fn color(name: &str) -> &'static str {
    COLORS.iter().find(|(n, _)| *n == name).map_or("#17a2b8", |(_, c)| c)
}

/// 浅底色上用深色的字。
fn is_light(name: &str) -> bool {
    matches!(name, "warning" | "lime" | "light" | "white")
}

fn respond(status: StatusCode, html: String) -> Response {
    (status, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response()
}

/// 页脚文字，`{year}`、`{site_name}`、`{site_url}` 换成实际的。
fn copyright(site: &Site, visit: &Visit, name: &str) -> String {
    let text = site.localized("copyright_text", visit.locale);
    let year = site.year().to_string();
    esc(&text.replace("{year}", &year).replace("{site_name}", name).replace("{site_url}", &visit.caller.site_url(site)))
}

/// 放进 CSS 的 `url("…")`，外面还要放进属性。
fn css_url(url: &str) -> String {
    let safe = url.replace('\\', "%5C").replace('"', "%22").replace(['\n', '\r'], "");
    esc(&format!(r#"url("{safe}")"#))
}

/// 从 `<!DOCTYPE>` 到 `</html>`。`title`、`body` 是拼好的 HTML。
fn shell(site: &Site, visit: &Visit, page: &str, title: &str, body: &str, extra: &Value) -> String {
    let name = esc(&site.localized("site_name", visit.locale));
    let dark = if visit.user.as_ref().is_some_and(|u| u.is_dark_mode) { " class=\"dark\"" } else { "" };
    let mut description = site.option("meta_description");
    if description.is_empty() {
        description = site.localized("site_description", visit.locale);
    }
    let icon = match site.option("favicon_url") {
        url if url.is_empty() => asset(site, "icon.svg"),
        url => esc(&url),
    };
    let navbar = site.option("navbar_color");
    let sidebar = site.option("sidebar_color");
    let sidebar = sidebar.trim_start_matches("dark-").trim_start_matches("light-");
    let mut lines = site.lines_of(visit.locale, "front-end");
    lines.extend(site.lines_of(visit.locale, "site").into_iter().map(|(k, v)| (format!("site.{k}"), v)));
    let user = visit.user.as_ref().map(|u| json!({ "uid": u.id, "admin": u.is_admin() }));
    let data = json_block("data", &json!({ "page": page, "lines": lines, "user": user, "extra": extra }));
    let (css, js) = (site.option("custom_css"), site.option("custom_js"));
    let css = if css.is_empty() { css } else { format!("<style>{css}</style>") };
    let js = if js.is_empty() { js } else { format!("<script>{js}</script>") };
    format!(
        r#"<!DOCTYPE html><html lang="{}"{dark}><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="csrf-token" content="{}"><meta name="keywords" content="{}"><meta name="description" content="{}"><title>{title} - {name}</title><link rel="icon" href="{icon}"><link rel="stylesheet" href="{}"><style>:root{{--bar:{};--bar-text:{};--accent:{};--accent-text:{}}}</style>{}{css}</head><body data-page="{page}">{body}{data}<script src="{}"></script><script src="{}"></script>{js}</body></html>"#,
        visit.locale.replace('_', "-"),
        visit.csrf(),
        esc(&site.option("meta_keywords")),
        esc(&description),
        asset(site, "app.css"),
        color(&navbar),
        if is_light(&navbar) { "#1f2d3d" } else { "#fff" },
        color(sidebar),
        if is_light(sidebar) { "#1f2d3d" } else { "#fff" },
        site.option("meta_extras"),
        asset(site, "skin3d.js"),
        asset(site, "app.js"),
    )
}

/// 选语言的菜单。
fn languages(visit: &Visit) -> String {
    let mut out = String::from(r#"<details class="menu"><summary aria-label="Language">&#127760;</summary><div>"#);
    // 别的参数留着：授权页换了语言还是同一次授权
    let kept: String = visit.query.split('&').filter(|p| !p.is_empty() && !p.starts_with("lang=")).map(|p| format!("{p}&")).collect();
    let kept = esc(&kept);
    for (locale, name) in LANGUAGES {
        let now = if locale == visit.locale { r#" aria-current="true""# } else { "" };
        let _ = write!(out, r#"<a href="?{kept}lang={locale}"{now}>{name}</a>"#);
    }
    out + "</div></details>"
}

/// 顶上的导航栏。
fn navbar(site: &Site, visit: &Visit, class: &str) -> String {
    let tr = |key: &str| esc(&site.tr(visit.locale, key, &[]));
    let mut out = format!(
        r#"<header class="bar {class}"><a class="brand" href="/">{}</a><nav><a href="/skinlib">{}</a>{}"#,
        esc(&site.localized("site_name", visit.locale)),
        tr("general.skinlib"),
        languages(visit)
    );
    match &visit.user {
        Some(u) => {
            let _ = write!(
                out,
                r#"<button type="button" class="plain" data-dark title="{dark}" aria-label="{dark}">&#9680;</button><details class="menu" id="notices"><summary aria-label="{notices}">&#128276;<b hidden></b></summary><div><p>{none}</p></div></details><details class="menu"><summary><img src="/avatar/user/{}?size=48" width="24" height="24" alt=""><span class="who">{}</span></summary><div><a href="/user">{}</a><a href="/user/profile">{}</a>"#,
                u.id,
                esc(&u.nickname),
                tr("general.user-center"),
                tr("general.profile"),
                dark = tr("site.dark-mode"),
                notices = tr("site.notifications"),
                none = tr("user.no-unread"),
            );
            if u.is_admin() {
                let _ = write!(out, r#"<a href="/admin">{}</a>"#, tr("general.admin-panel"));
            }
            let mut logout = Html::form("/auth/logout", "/", visit);
            let _ = write!(logout.out, r#"<button class="plain">{}</button></form></div></details>"#, tr("general.logout"));
            out.push_str(&logout.out);
        }
        None => {
            let _ = write!(out, r#"<a href="/auth/login">{}</a>"#, tr("general.login"));
        }
    }
    out + "</nav></header>"
}

fn sidebar(site: &Site, visit: &Visit, area: Area, path: &str) -> String {
    let menu: &[(&str, &str)] = match area {
        Area::User => &USER_MENU,
        Area::Admin => &ADMIN_MENU,
        Area::None => return String::new(),
    };
    let dark = if site.option("sidebar_color").starts_with("light-") { "" } else { " night" };
    let mut out = format!(r#"<nav class="side{dark}">"#);
    for (to, label) in menu {
        let now = if *to == path { r#" aria-current="page""# } else { "" };
        let _ = write!(out, r#"<a href="{to}"{now}>{}</a>"#, esc(&site.tr(visit.locale, label, &[])));
    }
    out + "</nav>"
}

/// 有导航栏的整页。
pub fn full(site: &Site, visit: &Visit, path: &str, page: Page) -> Response {
    let title = esc(&page.title);
    let name = site.localized("site_name", visit.locale);
    let side = sidebar(site, visit, page.area, path);
    let class = if side.is_empty() { "page" } else { "page with-side" };
    let body = format!(
        r#"{}<div class="{class}">{side}<main><h1>{title}</h1>{}</main></div><footer>{}</footer>"#,
        navbar(site, visit, ""),
        page.body,
        copyright(site, visit, &name)
    );
    respond(StatusCode::OK, shell(site, visit, page.name, &title, &body, &page.extra))
}

/// 首页。
pub fn home(site: &Site, visit: &Visit) -> Response {
    let tr = |key: &str| esc(&site.tr(visit.locale, key, &[]));
    let name = site.localized("site_name", visit.locale);
    let on = |option: &str| site.option(option) == "true";
    let picture = site.option("home_pic_url");
    let mut style = String::new();
    if !picture.is_empty() {
        let _ = write!(style, r#" style="background-image:{}""#, css_url(&picture));
    }
    let (to, label) = match &visit.user {
        Some(_) => ("/user", "general.user-center"),
        None => ("/auth/register", "general.register"),
    };
    let mut body = format!(
        r#"{}<section class="hero{}"{style}><h1>{}</h1><p>{}</p><a class="button primary" href="{to}">{}</a></section>"#,
        navbar(site, visit, if on("transparent_navbar") { "clear" } else { "" }),
        if on("fixed_bg") { " fixed" } else { "" },
        esc(&name),
        esc(&site.localized("site_description", visit.locale)),
        tr(label)
    );
    if !on("hide_intro") {
        let _ = write!(body, r#"<section class="intro"><h2>{}</h2><div class="grid">"#, tr("index.features.title"));
        for item in ["first", "second", "third"] {
            let line = |part: &str| tr(&format!("index.features.{item}.{part}"));
            let _ = write!(body, "<div><h3>{}</h3><p>{}</p></div>", line("name"), line("desc"));
        }
        let about = esc(&site.tr(visit.locale, "index.introduction", &[("sitename", name.clone())]));
        let _ = write!(body, r#"</div><p>{about}</p><a class="button primary" href="{to}">{}</a></section>"#, tr("index.start"));
    }
    let _ = write!(body, "<footer>{}</footer>", copyright(site, visit, &name));
    respond(StatusCode::OK, shell(site, visit, "home", &tr("general.index"), &body, &Value::Null))
}

/// 只有一个小框的页面：登录、注册、安装。
pub fn small(site: &Site, visit: &Visit, title: &str, message: &str, form: Html, links: &[(&str, &str)]) -> Response {
    let name = site.localized("site_name", visit.locale);
    small_saying(site, visit, title, &site.tr(visit.locale, message, &[("sitename", name)]), form, links)
}

/// 和 [`small`] 一样，`message` 是已经翻译好的一句话，没转义。
pub fn small_saying(site: &Site, visit: &Visit, title: &str, message: &str, form: Html, links: &[(&str, &str)]) -> Response {
    let name = site.localized("site_name", visit.locale);
    let title = esc(&site.tr(visit.locale, title, &[]));
    let message = esc(message);
    let mut body = format!(
        r#"<main class="small"><h1><a href="/">{}</a></h1><section class="card"><h2>{title}</h2><p>{message}</p>{}"#,
        esc(&name),
        form.out
    );
    for (to, label) in links {
        let _ = write!(body, r#"<p><a href="{to}">{}</a></p>"#, esc(&site.tr(visit.locale, label, &[])));
    }
    let _ = write!(body, "</section>{}</main>", languages(visit));
    respond(StatusCode::OK, shell(site, visit, "small", &title, &body, &Value::Null))
}

pub fn error(site: &Site, visit: &Visit, status: StatusCode, message: &str) -> Response {
    let title = esc(&site.tr(visit.locale, "errors.general.title", &[]));
    let back = esc(&site.tr(visit.locale, "general.back", &[]));
    let body = format!(
        r#"<main class="small"><section class="card"><h2>{title}</h2><p>{}</p><p><a class="button" href="/">{back}</a></p></section></main>"#,
        esc(message)
    );
    respond(status, shell(site, visit, "small", &title, &body, &Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_never_runs() {
        assert_eq!(markdown("**a**"), "<p><strong>a</strong></p>\n");
        for bad in ["<script>x</script>", "a <img src=x onerror=y>", "[a](javascript:x)", "![a](data:x)", "[a](JavaScript&colon;x)"] {
            let html = markdown(bad).to_lowercase();
            assert!(!html.contains("<script") && !html.contains("<img src=x"), "{html}");
            assert!(!html.contains("\"javascript") && !html.contains("\"data"), "{html}");
        }
        assert!(markdown("[a](/user?x=a:b)").contains("href=\"/user?x=a:b\""));
    }

    #[test]
    fn escaping() {
        assert_eq!(esc(r#"<a b="c">&'"#), "&lt;a b=&quot;c&quot;&gt;&amp;&#39;");
        assert_eq!(rich("<code>a</code><b onclick=x>"), "<code>a</code>&lt;b onclick=x&gt;");
        assert_eq!(css_url("a\"); x: url(\\"), "url(&quot;a%22); x: url(%5C&quot;)");
        let block = json_block("a", &json!("</script><!--&"));
        assert_eq!(block, r#"<script type="application/json" id="a">"\u003c/script\u003e\u003c!--\u0026"</script>"#);
        assert_eq!(serde_json::from_str::<Value>(r#""\u003c/script\u003e""#).unwrap(), json!("</script>"));
    }
}
