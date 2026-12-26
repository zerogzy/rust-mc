//! 材质文件和 CustomSkinAPI。照 blessing-skin 的 `routes/static.php`、`TextureController`。

use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use super::{App, Caller, cached, error_json, is_api, json_response};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/textures/{hash}", get(texture))
        .route("/csl/textures/{hash}", get(texture))
        .route("/raw/{tid}", get(raw))
}

async fn texture(State(app): State<App>, Path(hash): Path<String>, headers: HeaderMap) -> Response {
    texture_response(&app, hash, &headers).await
}

pub async fn texture_response(app: &App, hash: String, headers: &HeaderMap) -> Response {
    let name = hash.clone();
    match app.run(move |s| (s.texture_file(&name), s.option("cache_expire_time"))).await {
        Ok((Ok(Some(file)), max_age)) => cached(headers, &hash, &max_age, "image/png", file),
        Ok((Ok(None), _)) => StatusCode::NOT_FOUND.into_response(),
        Ok((Err(e), _)) => {
            eprintln!("读不了材质 {hash}：{e}");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
        Err(response) => response,
    }
}

async fn raw(State(app): State<App>, Path(tid): Path<String>, headers: HeaderMap) -> Response {
    let Ok(tid) = tid.parse() else { return StatusCode::NOT_FOUND.into_response() };
    match app.run(move |s| s.raw_texture(tid)).await {
        Ok(Ok(Some(hash))) => texture_response(&app, hash, &headers).await,
        Ok(Ok(None)) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(_)) => StatusCode::FORBIDDEN.into_response(),
        Err(response) => response,
    }
}

/// 没有路由对上的。`/<角色名>.json` 也走这里：路由器不认"参数后面跟着字"的写法。
pub async fn fallback(State(app): State<App>, caller: Caller, request: Request) -> Response {
    let path = request.uri().path();
    if is_api(path) {
        return error_json(StatusCode::NOT_FOUND, "Not Found", "The server has not found anything matching the request URI");
    }
    let name = path.strip_prefix("/csl/").unwrap_or_else(|| path.trim_start_matches('/'));
    match name.strip_suffix(".json").filter(|n| !n.contains('/')).and_then(percent_decode) {
        Some(player) if request.method().is_safe() => player_json(&app, player, caller.locale).await,
        _ if request.method().is_safe() && accepts_html(request.headers()) => {
            super::web::not_found(&app, caller, request.headers()).await
        }
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

/// 浏览器打开网页时才说要 HTML；取图片和游戏来取的不说。
fn accepts_html(headers: &HeaderMap) -> bool {
    headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains("text/html"))
}

async fn player_json(app: &App, player: String, locale: &'static str) -> Response {
    match app.run(move |s| (s.custom_skin_json(&player), s.option("cache_expire_time"))).await {
        Ok((Ok(Some(json)), max_age)) => {
            let mut response = json_response(StatusCode::OK, &json);
            if let Ok(value) = format!("public, max-age={max_age}").parse() {
                response.headers_mut().insert(header::CACHE_CONTROL, value);
            }
            response
        }
        Ok((Ok(None), _)) => StatusCode::NOT_FOUND.into_response(),
        Ok((Err(why), _)) => {
            (StatusCode::from_u16(why.status).unwrap_or(StatusCode::FORBIDDEN), why.message(locale)).into_response()
        }
        Err(response) => response,
    }
}

/// `%XX` 解码，解出来不是 UTF-8 的不要。
pub fn percent_decode(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        out.push(if b == b'%' {
            let digit = |b: Option<u8>| (b? as char).to_digit(16);
            (digit(bytes.next())? * 16 + digit(bytes.next())?) as u8
        } else {
            b
        });
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoding() {
        assert_eq!(percent_decode("%E5%8F%B2a%2F").as_deref(), Some("史a/"));
        assert_eq!(percent_decode("%E5"), None);
        assert_eq!(percent_decode("%5"), None);
    }
}
