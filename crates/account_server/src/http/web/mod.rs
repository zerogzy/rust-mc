//! 网页和网页接口。路径照 blessing-skin 的 `routes/web.php`。
//!
//! 每个请求先过 [`layer`]：认会话、选语言、查防跨站令牌、读请求体、查登录和权限，
//! 结果放进 [`Visit`]，处理函数只管业务。

mod admin;
mod api;
mod auth;
mod captcha;
mod library;
mod oauth;
mod page;
mod pages;
mod user;

pub use pages::statics;

use std::convert::Infallible;
use std::pin::Pin;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{FromRequestParts, RawPathParams, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value, json};

use super::{App, Caller, json_response, locale};
use crate::Site;
use crate::model::User;
use crate::site::{Failure, KEEP, Refusal, csrf};

/// 表单和 JSON 请求体的上限；上传文件另算。自定义 CSS 这些会长一点。
const BODY_LIMIT: usize = 1024 * 1024;
const SESSION: &str = "rmc_session";

pub fn routes(app: &App) -> Router<App> {
    Router::new()
        .merge(auth::routes())
        .merge(user::routes())
        .merge(library::routes())
        .merge(admin::routes())
        .merge(oauth::routes())
        .merge(pages::routes())
        .route_layer(middleware::from_fn_with_state(app.clone(), layer))
        // 下面两组不认会话
        .merge(api::routes(app))
}

type Answer = Result<Response, Response>;
type Running = Pin<Box<dyn Future<Output = Answer> + Send>>;

/// 改东西的接口：做成了回 [`Done`]。
fn act(work: fn(&Site, &Visit) -> Result<Done, Failure>) -> impl Fn(State<App>, Visit) -> Running + Clone + Send + Sync + 'static {
    move |State(app), visit| {
        Box::pin(async move {
            app.run(move |s| match work(s, &visit) {
                Ok(done) => visit.done(s, done),
                Err(e) => visit.refused(s, &e.why, e.tid.map(|tid| json!({ "tid": tid }))),
            })
            .await
        })
    }
}

/// 取数据的接口：直接回 JSON，不包 `code`。
fn fetch(work: fn(&Site, &Visit) -> Result<Value, Refusal>) -> impl Fn(State<App>, Visit) -> Running + Clone + Send + Sync + 'static {
    move |State(app), visit| {
        Box::pin(async move {
            app.run(move |s| match work(s, &visit) {
                Ok(value) => json_response(StatusCode::OK, &value),
                Err(why) => visit.refused(s, &why, None),
            })
            .await
        })
    }
}

/// 一次访问。
#[derive(Clone)]
pub struct Visit {
    pub session: String,
    pub user: Option<User>,
    pub caller: Caller,
    pub locale: &'static str,
    /// 要 JSON 还是要页面。
    pub wants_json: bool,
    /// 网址里 `?` 后面的原文。
    pub query: String,
    /// 表单或 JSON 请求体，和查询参数合在一起，请求体优先。
    pub input: Map<String, Value>,
    /// 路径里 `{}` 的那几段。
    pub params: Vec<String>,
}

impl FromRequestParts<App> for Visit {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Visit, Infallible> {
        let mut visit = parts.extensions.get::<Visit>().cloned().expect("网页的路由都过 layer");
        if let Ok(params) = RawPathParams::from_request_parts(parts, app).await {
            visit.params = params.iter().map(|(_, value)| value.to_owned()).collect();
        }
        Ok(visit)
    }
}

fn required(name: &'static str) -> Refusal {
    invalid("validation.required", name)
}

/// 某个字段不对。
pub fn invalid(key: &'static str, name: &'static str) -> Refusal {
    Refusal::new(key).arg("attribute", name).status(422)
}

impl Visit {
    /// 登录着的用户。只在 [`layer`] 查过登录的路径里用。
    pub fn user(&self) -> &User {
        self.user.as_ref().expect("layer 查过登录")
    }

    /// 一个文字字段，没有、空的是 `None`。数字也当文字读：表单里分不出来。
    pub fn text(&self, name: &str) -> Option<String> {
        match self.input.get(name)? {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }

    pub fn need(&self, name: &'static str) -> Result<String, Refusal> {
        self.text(name).ok_or_else(|| required(name))
    }

    /// 限制字数的必填字段。
    pub fn need_len(&self, name: &'static str, min: usize, max: usize) -> Result<String, Refusal> {
        let text = self.need(name)?;
        match text.chars().count() {
            n if n < min => Err(invalid("validation.min.string", name).arg("min", min)),
            n if n > max => Err(invalid("validation.max.string", name).arg("max", max)),
            _ => Ok(text),
        }
    }

    /// 必填的编号。
    pub fn need_id(&self, name: &'static str) -> Result<u64, Refusal> {
        self.need(name)?.trim().parse().map_err(|_| invalid("validation.integer", name))
    }

    /// 路径里的编号，写得不对的当没有这个东西。
    pub fn id(&self) -> Result<u64, Refusal> {
        let id = self.params.first().and_then(|p| p.parse().ok());
        id.ok_or_else(|| Refusal::new("errors.http.msg-404").status(404))
    }

    /// 第几页，从 1 数。
    pub fn page(&self) -> usize {
        self.text("page").and_then(|p| p.parse().ok()).unwrap_or(1)
    }

    pub fn flag(&self, name: &str) -> bool {
        match self.input.get(name) {
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_i64() == Some(1),
            Some(Value::String(s)) => matches!(s.as_str(), "1" | "true" | "on"),
            _ => false,
        }
    }

    pub fn csrf(&self) -> String {
        csrf(&self.session)
    }

    fn secure(&self) -> bool {
        self.caller.base.starts_with("https://")
    }

    /// 会话 cookie。`keep` 是 `None` 时删掉。
    fn session_cookie(&self, session: &str, keep: Option<bool>) -> HeaderValue {
        let age = match keep {
            Some(false) => String::new(),
            Some(true) => format!("; Max-Age={KEEP}"),
            None => "; Max-Age=0".into(),
        };
        let secure = if self.secure() { "; Secure" } else { "" };
        let text = format!("{SESSION}={session}; Path=/; HttpOnly; SameSite=Lax{age}{secure}");
        HeaderValue::from_str(&text).expect("会话号是十六进制")
    }

    /// 业务做成了。
    pub fn done(&self, site: &Site, done: Done) -> Response {
        if !self.wants_json {
            return redirect(done.redirect.as_deref().unwrap_or("/user"));
        }
        let mut body = json!({ "code": 0, "message": site.tr(self.locale, done.key, &done.args) });
        if let Some(data) = done.data {
            body["data"] = data;
        }
        json_response(StatusCode::OK, &body)
    }

    /// 业务没做成。
    pub fn refused(&self, site: &Site, why: &Refusal, data: Option<Value>) -> Response {
        let message = site.say(why, self.locale);
        let status = StatusCode::from_u16(why.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        if !self.wants_json {
            return page::error(site, self, if status.is_success() { StatusCode::BAD_REQUEST } else { status }, &message);
        }
        if status == StatusCode::UNPROCESSABLE_ENTITY {
            let field = why.args.iter().find(|(n, _)| *n == "attribute").map_or("", |(_, v)| v.as_str());
            return json_response(status, &json!({ "message": message, "errors": { field: [message] } }));
        }
        let mut body = json!({ "code": why.code, "message": message });
        if let Some(data) = data {
            body["data"] = data;
        }
        json_response(status, &body)
    }

    /// [`Visit::done`] 或者 [`Visit::refused`]。
    pub fn answer(&self, site: &Site, result: Result<Done, Refusal>) -> Response {
        match result {
            Ok(done) => self.done(site, done),
            Err(why) => self.refused(site, &why, None),
        }
    }
}

/// 做成了要说的话、带的数据、不用 JS 时转到哪。
pub struct Done {
    key: &'static str,
    args: Vec<(&'static str, String)>,
    data: Option<Value>,
    redirect: Option<String>,
}

impl Done {
    pub fn new(key: &'static str) -> Done {
        Done { key, args: Vec::new(), data: None, redirect: None }
    }

    pub fn arg(mut self, name: &'static str, value: impl ToString) -> Done {
        self.args.push((name, value.to_string()));
        self
    }

    pub fn data(mut self, data: Value) -> Done {
        self.data = Some(data);
        self
    }

    pub fn redirect(mut self, to: impl Into<String>) -> Done {
        self.redirect = Some(to.into());
        self
    }
}

pub fn redirect(to: &str) -> Response {
    // 303：表单提交以后用 GET 打开
    let to = HeaderValue::from_str(to).unwrap_or(HeaderValue::from_static("/"));
    (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let all = headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok());
    all.flat_map(|v| v.split(';')).find_map(|c| c.trim().strip_prefix(name)?.strip_prefix('=').map(str::to_owned))
}

/// `a=1&b=2`，重名的留后一个，`名字[]` 的合成数组。
fn form(text: &str) -> Map<String, Value> {
    let mut out = Map::new();
    for pair in text.split('&').filter(|p| !p.is_empty()) {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let plain = |t: &str| super::files::percent_decode(&t.replace('+', " "));
        let (Some(name), Some(value)) = (plain(name), plain(value)) else { continue };
        match name.strip_suffix("[]") {
            Some(name) => match out.entry(name).or_insert_with(|| Value::Array(Vec::new())) {
                Value::Array(all) => all.push(value.into()),
                other => *other = value.into(),
            },
            None => {
                out.insert(name, value.into());
            }
        }
    }
    out
}

/// 查询参数和请求体里的字段。上传的文件不读，留给处理函数。
async fn read_input(request: &mut Request) -> Result<Map<String, Value>, Response> {
    let kind = request.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let mut input = form(request.uri().query().unwrap_or_default());
    if !changes(request.method()) || kind.starts_with("multipart/") {
        return Ok(input);
    }
    let body = std::mem::replace(request.body_mut(), Body::empty());
    let bytes = to_bytes(body, BODY_LIMIT).await.map_err(|_| StatusCode::PAYLOAD_TOO_LARGE.into_response())?;
    if kind.contains("json") {
        match serde_json::from_slice(&bytes) {
            Ok(Value::Object(map)) => input.extend(map),
            _ if bytes.is_empty() => {}
            _ => return Err(StatusCode::BAD_REQUEST.into_response()),
        }
    } else {
        input.extend(form(&String::from_utf8_lossy(&bytes)));
    }
    Ok(input)
}

/// 是不是要改东西的请求。
fn changes(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// 没有这个网址时给浏览器看的一页。不认会话，当成没登录的。
pub async fn not_found(app: &App, caller: Caller, headers: &HeaderMap) -> Response {
    let locale = cookie(headers, "locale").as_deref().and_then(locale).unwrap_or(caller.locale);
    let visit = Visit {
        session: String::new(),
        user: None,
        caller,
        locale,
        wants_json: false,
        query: String::new(),
        input: Map::new(),
        params: Vec::new(),
    };
    let why = Refusal::new("errors.http.msg-404").status(404);
    match app.run(move |s| visit.refused(s, &why, None)).await {
        Ok(response) | Err(response) => response,
    }
}

fn within(path: &str, root: &str) -> bool {
    path.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// 只给没登录的人看的。
fn guest_only(path: &str) -> bool {
    ["/auth/login", "/auth/register", "/auth/forgot", "/auth/reset"].iter().any(|p| within(path, p))
}

/// `changes`：是不是要改东西的请求。看材质谁都行，改要登录。
fn login_only(path: &str, changes: bool) -> bool {
    let always = ["/user", "/admin", "/oauth", "/auth/logout", "/auth/bind", "/skinlib/upload", "/skinlib/report"];
    always.iter().any(|p| within(path, p)) || changes && within(path, "/texture")
}

/// 开着 `require_verification` 时要先验证邮箱的。
fn verified_only(path: &str) -> bool {
    ["/user/player", "/user/oauth", "/oauth", "/skinlib/upload", "/skinlib/report", "/texture"].iter().any(|p| within(path, p))
}

async fn layer(State(app): State<App>, caller: Caller, mut request: Request, next: Next) -> Response {
    let headers = request.headers();
    let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok()).unwrap_or_default().to_owned();
    let wants_json = header("accept").contains("json") || header("x-requested-with") == "XMLHttpRequest";
    let given = cookie(headers, SESSION).unwrap_or_default();
    let chosen = cookie(headers, "locale");
    let token = header("x-csrf-token");
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or_default().to_owned();
    let changes = changes(request.method());
    let opened = app.run(move |s| match s.session_user(&given) {
        Some(user) => (given, Some(user), false, s.is_installed()),
        None if s.is_guest(&given) => (given, None, false, s.is_installed()),
        None => (s.new_guest(), None, true, s.is_installed()),
    });
    let must_verify = app.site.option("require_verification") == "true";
    let (session, user, fresh, installed) = match opened.await {
        Ok(opened) => opened,
        Err(response) => return response,
    };

    // 只认网址里的
    let asked = form(&query).get("lang").and_then(Value::as_str).and_then(locale);
    let input = match read_input(&mut request).await {
        Ok(input) => input,
        Err(response) => return response,
    };

    let saved = user.as_ref().and_then(|u| u.locale.as_deref()).and_then(locale);
    let language = asked.or(saved).or(chosen.as_deref().and_then(locale)).unwrap_or(caller.locale);
    let visit = Visit { session, user, caller, locale: language, wants_json, query, input, params: Vec::new() };
    let token = if token.is_empty() { visit.text("_token").unwrap_or_default() } else { token };
    let refuse = |why: Refusal| {
        let visit = visit.clone();
        app.run(move |s| visit.refused(s, &why, None))
    };

    let blocked = if changes && token != visit.csrf() {
        Some(refuse(Refusal::new("errors.http.csrf-token-mismatch").status(419)).await)
    } else if !installed && !within(&path, "/setup") {
        Some(Ok(redirect("/setup")))
    } else if installed && within(&path, "/setup") {
        Some(refuse(Refusal::new("setup.locked.title").status(403)).await)
    } else if guest_only(&path) && visit.user.is_some() {
        Some(Ok(redirect("/user")))
    } else if !login_only(&path, changes) {
        None
    } else {
        match &visit.user {
            None if wants_json => Some(refuse(Refusal::new("auth.check.anonymous").status(401)).await),
            None => {
                if *request.method() == Method::GET {
                    let to = if visit.query.is_empty() { path.clone() } else { format!("{path}?{}", visit.query) };
                    let session = visit.session.clone();
                    let _ = app.run(move |s| s.remember_path(&session, to)).await;
                }
                Some(Ok(redirect("/auth/login")))
            }
            Some(user) if user.is_banned() && path != "/auth/logout" => {
                Some(refuse(Refusal::new("auth.check.banned").code(-1).status(403)).await)
            }
            Some(user) if within(&path, "/admin") && !user.is_admin() => {
                Some(refuse(Refusal::new("auth.check.admin").status(403)).await)
            }
            // 没有邮箱的先补上
            Some(user) if user.email.is_empty() && !within(&path, "/auth") => Some(Ok(redirect("/auth/bind"))),
            Some(user) if must_verify && !user.verified && verified_only(&path) => {
                Some(refuse(Refusal::new("auth.check.verified").status(403)).await)
            }
            Some(_) => None,
        }
    };
    let mut response = match blocked {
        Some(Ok(response) | Err(response)) => response,
        None => {
            request.extensions_mut().insert(visit.clone());
            next.run(request).await
        }
    };

    let headers = response.headers_mut();
    let sets_session = headers
        .get_all(header::SET_COOKIE)
        .iter()
        .any(|v| v.as_bytes().starts_with(SESSION.as_bytes()));
    if fresh && !sets_session {
        headers.append(header::SET_COOKIE, visit.session_cookie(&visit.session, Some(false)));
    }
    if let Some(asked) = asked {
        // 照 DetectLanguagePrefer，记两小时；登录着的记在账号上
        let text = format!("locale={asked}; Path=/; SameSite=Lax; Max-Age=7200");
        headers.append(header::SET_COOKIE, HeaderValue::from_str(&text).expect("语言名都是 ASCII"));
        if let Some(user) = &visit.user {
            let uid = user.id;
            let _ = app.run(move |s| s.set_locale(uid, asked)).await;
        }
    }
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("SAMEORIGIN"));
    // 页面里有防跨站令牌和个人信息，不让中间的缓存留
    headers.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store, private"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms() {
        let got = form("a=1&b=%E4%BD%A0+x&t[]=skin&t%5B%5D=cape&a=2&&c");
        assert_eq!(Value::Object(got), json!({"a": "2", "b": "你 x", "t": ["skin", "cape"], "c": ""}));
    }

    #[test]
    fn cookies() {
        let mut headers = HeaderMap::new();
        headers.insert(header::COOKIE, HeaderValue::from_static("rmc_session_x=1; rmc_session=abc; locale=en"));
        assert_eq!(cookie(&headers, SESSION).as_deref(), Some("abc"));
        assert_eq!(cookie(&headers, "none"), None);
    }

    #[test]
    fn guarded_paths() {
        assert!(login_only("/user", false) && login_only("/user/closet", false) && login_only("/admin/users", false));
        assert!(!login_only("/username.json", false) && !login_only("/skinlib", false));
        assert!(login_only("/texture/3", true) && !login_only("/texture/3", false));
        assert!(guest_only("/auth/reset/3") && !guest_only("/auth/logout"));
    }
}
