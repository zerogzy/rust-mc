//! HTTP 接口。处理函数只管读请求、拼响应，业务在 [`Site`] 里，放到阻塞线程上跑。

mod files;
mod images;
mod web;
mod yggdrasil;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

use crate::server::Peer;
use crate::site::YggError;
use crate::{Site, lang};

pub const API_ROOT: &str = "/api/yggdrasil/";

#[derive(Clone)]
pub struct App {
    pub site: Arc<Site>,
    pub trust_proxy: bool,
    pub https: bool,
    pub addr: SocketAddr,
}

impl App {
    /// 在阻塞线程上跑业务。里面 panic 了回 500，不影响别的请求。
    pub async fn run<R: Send + 'static>(&self, work: impl FnOnce(&Site) -> R + Send + 'static) -> Result<R, Response> {
        let site = self.site.clone();
        tokio::task::spawn_blocking(move || work(&site))
            .await
            .map_err(|_| error_json(StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error", "服务器内部错误"))
    }
}

/// 请求是谁、从哪个地址发来的。
#[derive(Clone)]
pub struct Caller {
    pub ip: IpAddr,
    /// 请求用的地址，`http://主机:端口`，末尾没有斜杠。
    pub base: String,
    pub locale: &'static str,
}

impl Caller {
    /// 给别人用的站点地址：站点设置里填了用填的，没填用这次请求的。
    pub fn site_url(&self, site: &Site) -> String {
        let set = site.option("site_url");
        let url = if set.is_empty() { self.base.clone() } else { set };
        match url.strip_prefix("http://") {
            Some(rest) if site.option("force_ssl") == "true" => format!("https://{rest}"),
            _ => url,
        }
    }
}

impl FromRequestParts<App> for Caller {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Caller, Self::Rejection> {
        let get = |name: &str| parts.headers.get(name).and_then(|v| v.to_str().ok());
        let forwarded = |name: &str| if app.trust_proxy { get(name) } else { None };
        let peer = parts.extensions.get::<Peer>().map_or(IpAddr::from([0, 0, 0, 0]), |p| p.0);
        // 代理把对方的地址加在最后面，前面的是对方自己写的，不能信
        let ip = forwarded("x-forwarded-for")
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(peer)
            .to_canonical();
        let https = app.https || forwarded("x-forwarded-proto").is_some_and(|p| p.eq_ignore_ascii_case("https"));
        let host = forwarded("x-forwarded-host")
            .or_else(|| get("host"))
            .filter(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_alphanumeric() || b".-_:[]".contains(&b)))
            .map_or_else(|| app.addr.to_string(), str::to_owned);
        let base = format!("{}://{host}", if https { "https" } else { "http" });
        Ok(Caller { ip, base, locale: preferred(get("accept-language").unwrap_or_default()) })
    }
}

/// `Accept-Language` 里第一个支持的语言，没有就用默认的。不看权重：浏览器本来就按喜好排好了。
fn preferred(accept: &str) -> &'static str {
    accept
        .split(',')
        .filter_map(|part| locale(part.split(';').next()?.trim()))
        .next()
        .unwrap_or(lang::LOCALES[0])
}

/// 语言名换成支持的那一个，照 blessing-skin 的 `config/locales.php` 里的别名。
pub fn locale(name: &str) -> Option<&'static str> {
    let name = name.replace('-', "_").to_lowercase();
    let exact = lang::LOCALES.iter().find(|l| l.to_lowercase() == name);
    exact.copied().or_else(|| match name.split('_').next()? {
        "zh" if name.contains("hant") || name.contains("hk") || name.contains("mo") => Some("zh_TW"),
        "zh" => Some("zh_CN"),
        "en" => Some("en"),
        "es" => Some("es_ES"),
        "ru" => Some("ru_RU"),
        _ => None,
    })
}

pub fn router(app: App) -> Router {
    Router::new()
        .merge(yggdrasil::routes())
        .merge(files::routes())
        .merge(images::routes())
        .merge(web::statics())
        .merge(web::routes(&app))
        .fallback(files::fallback)
        .method_not_allowed_fallback(wrong_method)
        .layer(middleware::from_fn_with_state(app.clone(), common_headers))
        .with_state(app)
}

async fn common_headers(State(app): State<App>, request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if app.site.option("ygg_enable_ali") == "true" {
        headers.insert("x-authlib-injector-api-location", HeaderValue::from_static(API_ROOT));
    }
    response
}

/// 是不是接口根下面的路径：那里的错误都要用规范的 JSON。
fn is_api(path: &str) -> bool {
    path.starts_with(API_ROOT) || path == API_ROOT.trim_end_matches('/')
}

async fn wrong_method(request: Request) -> Response {
    let status = StatusCode::METHOD_NOT_ALLOWED;
    if is_api(request.uri().path()) {
        error_json(status, "Method Not Allowed", "The method specified in the request is not allowed for the resource identified by the request URI")
    } else {
        status.into_response()
    }
}

/// 规范的错误格式。
fn error_json(status: StatusCode, error: &str, message: &str) -> Response {
    json_response(status, &json!({ "error": error, "errorMessage": message }))
}

fn json_response(status: StatusCode, body: &Value) -> Response {
    (status, [(header::CONTENT_TYPE, "application/json; charset=utf-8")], body.to_string()).into_response()
}

fn no_content() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

fn ygg_error(e: &YggError, locale: &str) -> Response {
    let status = StatusCode::from_u16(e.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    error_json(status, e.error, &e.message(locale))
}

/// 按内容的哈希做 `ETag` 的文件；对方手里有就回 304。
fn cached(headers: &HeaderMap, tag: &str, max_age: &str, kind: &'static str, body: Vec<u8>) -> Response {
    let tag = format!("\"{tag}\"");
    let known = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim().trim_start_matches("W/") == tag));
    let cache = format!("public, max-age={max_age}");
    let head = [(header::ETAG, tag), (header::CACHE_CONTROL, cache)];
    if known {
        return (StatusCode::NOT_MODIFIED, head).into_response();
    }
    (head, [(header::CONTENT_TYPE, kind)], Body::from(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages() {
        assert_eq!(preferred("fr-FR, en-GB;q=0.8, zh-CN;q=0.5"), "en");
        assert_eq!(preferred("zh-Hant-TW"), "zh_TW");
        assert_eq!(preferred("zh"), "zh_CN");
        assert_eq!(preferred(""), "zh_CN");
        assert_eq!(locale("zh_HANS_CN"), Some("zh_CN"));
        assert_eq!(locale("xx"), None);
    }
}
