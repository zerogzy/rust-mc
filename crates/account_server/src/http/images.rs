//! 头像图和预览图。地址照 blessing-skin 的 `routes/static.php`，不认会话。

use std::collections::HashMap;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use super::{App, cached};
use crate::secret;
use crate::site::AvatarOf;

pub fn routes() -> Router<App> {
    Router::new()
        .route("/avatar/player/{name}", get(|a, p, q, h| avatar(a, p, q, h, Kind::Player)))
        .route("/avatar/user/{uid}", get(|a, p, q, h| avatar(a, p, q, h, Kind::User)))
        .route("/avatar/hash/{hash}", get(|a, p, q, h| avatar(a, p, q, h, Kind::Hash)))
        .route("/avatar/{tid}", get(|a, p, q, h| avatar(a, p, q, h, Kind::Texture)))
        .route("/preview/{tid}", get(preview))
        .route("/preview/hash/{hash}", get(preview_by_hash))
}

enum Kind {
    Player,
    User,
    Hash,
    Texture,
}

/// 角色和用户的头像会换，只让浏览器留一会儿。
const SHORT: &str = "60";

async fn avatar(
    State(app): State<App>,
    Path(who): Path<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
    kind: Kind,
) -> Response {
    let size = query.get("size").and_then(|s| s.parse().ok()).unwrap_or(100);
    let cube = query.contains_key("3d");
    let drawn = app.run(move |s| {
        // 写得不对的编号当没有这个人
        let id = who.parse().unwrap_or(0);
        let (of, max_age) = match kind {
            Kind::Player => (AvatarOf::Player(&who), SHORT.into()),
            Kind::User => (AvatarOf::User(id), SHORT.into()),
            Kind::Hash => (AvatarOf::Hash(&who), s.option("cache_expire_time")),
            Kind::Texture => (AvatarOf::Texture(id), s.option("cache_expire_time")),
        };
        s.avatar(&of, size, cube).map(|png| (png, max_age))
    });
    match drawn.await {
        Ok(Ok((png, max_age))) => image(&headers, png, &max_age),
        Ok(Err(_)) => StatusCode::UNPROCESSABLE_ENTITY.into_response(),
        Err(response) => response,
    }
}

fn image(headers: &HeaderMap, png: Vec<u8>, max_age: &str) -> Response {
    cached(headers, &secret::sha256_hex(&png)[..32], max_age, "image/png", png)
}

async fn preview(State(app): State<App>, Path(tid): Path<String>, headers: HeaderMap) -> Response {
    let Ok(tid) = tid.parse() else { return StatusCode::NOT_FOUND.into_response() };
    // 改类型以后同一个编号的图会变
    match app.run(move |s| s.preview(Ok(tid))).await {
        Ok(Some(png)) => image(&headers, png, SHORT),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(response) => response,
    }
}

async fn preview_by_hash(State(app): State<App>, Path(hash): Path<String>, headers: HeaderMap) -> Response {
    match app.run(move |s| s.preview(Err(&hash))).await {
        Ok(Some(png)) => image(&headers, png, SHORT),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(response) => response,
    }
}
