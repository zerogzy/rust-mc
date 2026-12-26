//! 皮肤库的接口：列表、上传、改、删、举报。照 blessing-skin 的 `SkinlibController`、`ReportController`。

use axum::Router;
use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Request, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use serde_json::{Value, json};

use super::{Answer, App, Done, Visit, act, fetch, invalid};
use crate::Site;
use crate::model::TextureKind;
use crate::site::{Failure, NewTexture, Refusal, Search};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/skinlib/list", get(fetch(list)))
        .route("/skinlib/info/{id}", get(fetch(info)))
        .route("/skinlib/report", post(act(report)))
        // 大小照站点设置在读的时候查
        .route("/texture", post(upload).layer(DefaultBodyLimit::disable()))
        .route("/texture/{id}", get(fetch(info)).delete(act(delete)))
        .route("/texture/{id}/type", put(act(set_type)))
        .route("/texture/{id}/name", put(act(rename)))
        .route("/texture/{id}/privacy", put(act(privacy)))
}

type Outcome = Result<Done, Failure>;

fn kind(text: &str) -> Option<TextureKind> {
    match text {
        "steve" => Some(TextureKind::Steve),
        "alex" => Some(TextureKind::Alex),
        "cape" => Some(TextureKind::Cape),
        _ => None,
    }
}

fn need_kind(v: &Visit) -> Result<TextureKind, Refusal> {
    kind(&v.need("type")?).ok_or_else(|| invalid("validation.in", "type"))
}

fn list(s: &Site, v: &Visit) -> Result<Value, Refusal> {
    let search = Search {
        // 认不得的当任意皮肤
        kind: v.text("filter").and_then(|f| kind(&f)),
        keyword: v.text("keyword").unwrap_or_default(),
        uploader: v.text("uploader").and_then(|u| u.parse().ok()).filter(|u| *u != 0),
        by_likes: v.text("sort").as_deref() == Some("likes"),
        page: v.page(),
    };
    Ok(s.library(v.user.as_ref(), &search))
}

fn info(s: &Site, v: &Visit) -> Result<Value, Refusal> {
    let texture = s.view_texture(v.user.as_ref(), v.id()?)?;
    Ok(s.texture_json(&texture))
}

fn report(s: &Site, v: &Visit) -> Outcome {
    s.report(v.user(), v.need_id("tid")?, &v.need_len("reason", 1, 2000)?)?;
    Ok(Done::new("skinlib.report.success"))
}

fn delete(s: &Site, v: &Visit) -> Outcome {
    s.delete_texture(v.user(), v.id()?)?;
    Ok(Done::new("skinlib.delete.success"))
}

fn set_type(s: &Site, v: &Visit) -> Outcome {
    let id = v.id()?;
    s.set_texture_kind(v.user(), id, need_kind(v)?)?;
    Ok(Done::new("skinlib.model.success").arg("model", v.need("type")?))
}

fn rename(s: &Site, v: &Visit) -> Outcome {
    let id = v.id()?;
    let name = v.need_len("name", 1, 255)?;
    s.rename_texture(v.user(), id, &name)?;
    Ok(Done::new("skinlib.rename.success").arg("name", name))
}

fn privacy(s: &Site, v: &Visit) -> Outcome {
    let public = s.toggle_texture_privacy(v.user(), v.id()?)?;
    let word = if public { "general.public" } else { "general.private" };
    Ok(Done::new("skinlib.privacy.success").arg("privacy", s.tr(v.locale, word, &[])))
}

async fn upload(State(app): State<App>, mut visit: Visit, request: Request) -> Answer {
    let limit = app.site.option("max_upload_file_size").parse::<usize>().unwrap_or(1024) * 1024;
    let bad = || StatusCode::BAD_REQUEST.into_response();
    let mut file = None;
    let mut too_big = false;
    let mut form = Multipart::from_request(request, &app).await.map_err(|_| bad())?;
    while let Some(mut field) = form.next_field().await.map_err(|_| bad())? {
        let name = field.name().unwrap_or_default().to_owned();
        let max = if name == "file" { limit } else { 4096 };
        let mut bytes = Vec::new();
        while let Some(chunk) = field.chunk().await.map_err(|_| bad())? {
            if bytes.len() + chunk.len() > max {
                too_big = true;
                break;
            }
            bytes.extend_from_slice(&chunk);
        }
        if too_big {
            break;
        }
        if name == "file" {
            file = Some(bytes);
        } else if matches!(name.as_str(), "name" | "type" | "public") {
            // 只留用得着的：请求体不限总长，什么都留会撑大内存
            visit.input.insert(name, String::from_utf8_lossy(&bytes).into_owned().into());
        }
    }
    let work = move |s: &Site| {
        let result = (|| {
            if too_big {
                return Err(invalid("validation.max.file", "file").arg("max", limit / 1024).into());
            }
            let name = visit.need_len("name", 1, 255)?;
            let file = file.as_deref().ok_or_else(|| invalid("validation.required", "file"))?;
            let kind = need_kind(&visit)?;
            visit.need("public")?;
            let new = NewTexture { name: &name, file, kind, public: visit.flag("public") };
            let tid = s.upload_texture(visit.user().id, &new)?;
            Ok::<_, Failure>(Done::new("skinlib.upload.success").arg("name", name).data(json!({ "tid": tid })))
        })();
        match result {
            Ok(done) => visit.done(s, done),
            Err(e) => visit.refused(s, &e.why, e.tid.map(|tid| json!({ "tid": tid }))),
        }
    };
    app.run(work).await
}
