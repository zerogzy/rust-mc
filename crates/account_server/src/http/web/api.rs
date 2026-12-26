//! 别的程序用的接口：`/oauth/token` 和 `/api` 下的。路径照 blessing-skin 的 `routes/api.php`，
//! 处理函数就是网页接口的那一份，只是进来时认 `Authorization: Bearer`，不认会话。

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::{any, post};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};

use super::{App, Caller, Visit, admin, changes, cookie, form, json_response, locale, read_input, user, within};
use crate::site::Refusal;

/// 照着做的是 blessing-skin 的哪一版。别的程序靠 `/api` 里的这一项认出是皮肤站。
const BLESSING_SKIN: &str = "6.0.2";

pub fn routes(app: &App) -> Router<App> {
    let limited = || middleware::from_fn_with_state(app.clone(), limit);
    let open = Router::new().route("/api", any(root)).route("/oauth/token", post(token)).route_layer(limited());
    // 后加的先跑：先数次数，再认令牌
    let guarded = user::api().merge(admin::api()).route_layer(middleware::from_fn_with_state(app.clone(), layer)).route_layer(limited());
    open.merge(guarded)
}

/// 这个请求要的权限范围，有其中一个就行。表里没有的给空的，谁都过不去。
fn needs(changes: bool, path: &str) -> &'static [&'static str] {
    let within = |root: &str| within(path, root);
    // 通知的读写范围只能发，不能读，照原版
    if within("/api/user/notifications") {
        &["Notification.Read"]
    } else if within("/api/admin/notifications") {
        &["Notification.ReadWrite"]
    } else if within("/api/user") {
        &["User.Read"]
    } else {
        let areas: [(&str, &[&str; 2]); 6] = [
            ("/api/players", &["Player.ReadWrite", "Player.Read"]),
            ("/api/closet", &["Closet.ReadWrite", "Closet.Read"]),
            ("/api/admin/users", &["UsersManagement.ReadWrite", "UsersManagement.Read"]),
            ("/api/admin/players", &["PlayersManagement.ReadWrite", "PlayersManagement.Read"]),
            ("/api/admin/closet", &["ClosetManagement.ReadWrite", "ClosetManagement.Read"]),
            ("/api/admin/reports", &["ReportsManagement.ReadWrite", "ReportsManagement.Read"]),
        ];
        match areas.into_iter().find(|(root, _)| within(root)) {
            Some((_, both)) => &both[..if changes { 1 } else { 2 }],
            None => &[],
        }
    }
}

/// 每个地址每分钟的次数。
async fn limit(State(app): State<App>, caller: Caller, request: Request, next: Next) -> Response {
    match app.site.count_request(caller.ip) {
        Ok(()) => next.run(request).await,
        Err(wait) => {
            let mut response = json_response(StatusCode::TOO_MANY_REQUESTS, &json!({ "code": 429, "message": "Too Many Attempts." }));
            response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(wait));
            response
        }
    }
}

/// `Authorization` 里 `kind` 后面的部分。
fn credentials<'a>(headers: &'a HeaderMap, kind: &str) -> Option<&'a str> {
    let (given, rest) = headers.get(header::AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
    given.eq_ignore_ascii_case(kind).then(|| rest.trim())
}

async fn layer(State(app): State<App>, caller: Caller, mut request: Request, next: Next) -> Response {
    let headers = request.headers();
    let bearer = credentials(headers, "bearer").unwrap_or_default().to_owned();
    let chosen = cookie(headers, "locale");
    let path = request.uri().path().to_owned();
    let changes = changes(request.method());
    let query = request.uri().query().unwrap_or_default().to_owned();
    let (user, scopes) = match app.run(move |s| s.oauth_user(&bearer)).await {
        Ok(Some((user, scopes))) => (Some(user), scopes),
        Ok(None) => (None, Vec::new()),
        Err(response) => return response,
    };
    let asked = form(&query).get("lang").and_then(Value::as_str).and_then(locale);
    let saved = user.as_ref().and_then(|u| u.locale.as_deref()).and_then(locale);
    let language = asked.or(saved).or(chosen.as_deref().and_then(locale)).unwrap_or(caller.locale);
    let mut visit = Visit {
        session: String::new(),
        user,
        caller,
        locale: language,
        wants_json: true,
        query,
        input: Map::new(),
        params: Vec::new(),
    };
    let refusal = match &visit.user {
        None => Some(Refusal::new("auth.check.anonymous").status(401)),
        Some(user) if user.is_banned() => Some(Refusal::new("auth.check.banned").code(-1).status(403)),
        Some(user) if within(&path, "/api/admin") && !user.is_admin() => Some(Refusal::new("auth.check.admin").status(403)),
        // 状态码是 200，照原版的 `json()`
        Some(_) if !needs(changes, &path).iter().any(|n| scopes.iter().any(|s| s == n)) => {
            Some(Refusal::text("Invalid scope(s) provided.").code(403))
        }
        Some(_) => None,
    };
    if let Some(why) = refusal {
        let mut response = match app.run(move |s| visit.refused(s, &why, None)).await {
            Ok(response) | Err(response) => response,
        };
        if response.status() == StatusCode::UNAUTHORIZED {
            response.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        return response;
    }
    visit.input = match read_input(&mut request).await {
        Ok(input) => input,
        Err(response) => return response,
    };
    request.extensions_mut().insert(visit);
    let mut response = next.run(request).await;
    response.headers_mut().entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store, private"));
    response
}

async fn root(State(app): State<App>, caller: Caller) -> Response {
    let about = move |s: &crate::Site| {
        let name = s.localized("site_name", caller.locale);
        json!({ "blessing_skin": BLESSING_SKIN, "spec": 0, "copyright": "", "site_name": name })
    };
    match app.run(about).await {
        Ok(about) => json_response(StatusCode::OK, &about),
        Err(response) => response,
    }
}

/// 应用拿授权码或刷新令牌来换令牌。
async fn token(State(app): State<App>, mut request: Request) -> Response {
    let basic = credentials(request.headers(), "basic").and_then(|text| {
        let text = String::from_utf8(STANDARD.decode(text).ok()?).ok()?;
        let (id, secret) = text.split_once(':')?;
        Some((id.to_owned(), secret.to_owned()))
    });
    let by_header = basic.is_some();
    // 查询参数会进各种日志，密钥、授权码不从那里收
    *request.uri_mut() = "/oauth/token".parse().expect("固定的路径");
    let input = match read_input(&mut request).await {
        Ok(input) => input,
        Err(response) => return response,
    };
    let mut response = match app.run(move |s| s.oauth_token(&input, basic)).await {
        Ok(Ok(new)) => json_response(StatusCode::OK, &new.json()),
        Ok(Err(e)) => {
            let status = StatusCode::from_u16(e.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            let mut response = json_response(status, &e.json());
            if by_header && e.error == "invalid_client" {
                response.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static(r#"Basic realm="OAuth""#));
            }
            response
        }
        Err(response) => return response,
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::SCOPES;

    #[test]
    fn every_scope_opens_something() {
        let paths = [
            "/api/user", "/api/user/notifications", "/api/players", "/api/closet/3", "/api/admin/users/1/email", "/api/admin/players",
            "/api/admin/closet/1", "/api/admin/reports", "/api/admin/notifications",
        ];
        for (scope, _) in SCOPES {
            assert!(paths.iter().any(|p| needs(true, p).contains(&scope) || needs(false, p).contains(&scope)), "{scope}");
        }
        for path in paths {
            assert!(!needs(true, path).is_empty() && !needs(false, path).is_empty(), "{path}");
        }
    }

    #[test]
    fn reading_is_not_writing() {
        assert_eq!(needs(true, "/api/players/1"), ["Player.ReadWrite"]);
        assert_eq!(needs(false, "/api/players"), ["Player.ReadWrite", "Player.Read"]);
        assert_eq!(needs(false, "/api/user/notifications"), ["Notification.Read"]);
        for unknown in ["/api/admin", "/api/other", "/api/playersx", "/user"] {
            assert!(needs(false, unknown).is_empty(), "{unknown}");
        }
    }

    #[test]
    fn authorization() {
        let mut headers = HeaderMap::new();
        assert_eq!(credentials(&headers, "bearer"), None);
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("bearer  abc"));
        assert_eq!(credentials(&headers, "Bearer"), Some("abc"));
        assert_eq!(credentials(&headers, "Basic"), None);
    }
}
