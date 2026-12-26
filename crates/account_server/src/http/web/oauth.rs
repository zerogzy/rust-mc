//! OAuth2 里要网页登录的那些：应用管理、授权页、撤销授权。路径照 Laravel Passport 的 `routes/web.php`。

use std::fmt::Write;

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, put};
use serde_json::{Value, json};

use super::page::{self, Html, esc};
use super::{Answer, App, Running, Visit, fetch, redirect};
use crate::Site;
use crate::site::{AskError, Asked, Refusal, SCOPES};

pub fn routes() -> Router<App> {
    Router::new()
        .route("/oauth/authorize", get(answer(ask)).post(answer(decide)).delete(answer(|s, v| with_asked(s, v, |a| redirect(&a.denied())))))
        .route("/oauth/clients", get(fetch(|s, v| Ok(s.oauth_clients(v.user().id)))).post(fetch(create)))
        .route("/oauth/clients/{id}", put(fetch(update)).delete(answer(|s, v| gone(s, v, Site::delete_client))))
        .route("/oauth/tokens", get(fetch(|s, v| Ok(s.oauth_tokens(v.user().id)))))
        .route("/oauth/tokens/{id}", delete(answer(|s, v| gone(s, v, Site::revoke_oauth))))
        .route("/oauth/scopes", get(fetch(scopes)))
}

/// 自己拼响应的接口。
fn answer(work: fn(&Site, &Visit) -> Response) -> impl Fn(State<App>, Visit) -> Running + Clone + Send + Sync + 'static {
    move |State(app), visit| {
        Box::pin(async move {
            let answer: Answer = app.run(move |s| work(s, &visit)).await;
            answer
        })
    }
}

/// 删掉一个自己的东西，做成了回 204。
fn gone(s: &Site, v: &Visit, work: fn(&Site, u64, u64) -> Result<(), Refusal>) -> Response {
    match v.id().and_then(|id| work(s, v.user().id, id)) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(why) => v.refused(s, &why, None),
    }
}

// ---- 应用 ----

fn create(s: &Site, v: &Visit) -> Result<Value, Refusal> {
    let (name, to) = (v.need_len("name", 1, 191)?, v.need("redirect")?);
    let confidential = !v.input.contains_key("confidential") || v.flag("confidential");
    s.create_client(v.user().id, &name, &to, confidential)
}

fn update(s: &Site, v: &Visit) -> Result<Value, Refusal> {
    let id = v.id()?;
    // 先看是不是自己的，再查字段
    s.own_client(v.user().id, id)?;
    s.update_client(v.user().id, id, &v.need_len("name", 1, 191)?, &v.need("redirect")?)
}

fn scopes(s: &Site, v: &Visit) -> Result<Value, Refusal> {
    Ok(SCOPES.iter().map(|(id, key)| json!({ "id": id, "description": s.tr(v.locale, key, &[]) })).collect())
}

// ---- 授权页 ----

fn with_asked(s: &Site, v: &Visit, work: impl FnOnce(&Asked) -> Response) -> Response {
    match s.check_ask(&v.input) {
        Ok(asked) => work(&asked),
        Err(AskError::Back(to)) => redirect(&to),
        Err(AskError::Page(why)) => v.refused(s, &why, None),
    }
}

fn ask(s: &Site, v: &Visit) -> Response {
    let uid = v.user().id;
    with_asked(s, v, |asked| {
        let prompt = v.text("prompt").unwrap_or_default();
        if prompt != "consent" && s.granted_before(uid, asked) {
            return redirect(&s.grant(uid, asked));
        }
        if prompt == "none" { redirect(&asked.denied()) } else { ask_page(s, v, asked) }
    })
}

fn ask_page(s: &Site, v: &Visit, asked: &Asked) -> Response {
    let tr = |key: &str| esc(&s.tr(v.locale, key, &[]));
    let mut body = format!("<p><strong>{}</strong></p><ul>", tr("auth.oauth.authorization.permissions"));
    for (_, key) in SCOPES.iter().filter(|(name, _)| asked.scopes.contains(name)) {
        let _ = write!(body, "<li>{}</li>", tr(key));
    }
    body.push_str("</ul>");
    // 全部参数带回来，同意时从头再查一遍
    for name in ["response_type", "client_id", "redirect_uri", "scope", "state", "code_challenge", "code_challenge_method"] {
        if let Some(value) = v.text(name) {
            let _ = write!(body, r#"<input type="hidden" name="{name}" value="{}">"#, esc(&value));
        }
    }
    let _ = write!(
        body,
        r#"<div class="row"><button class="primary" name="decision" value="approve">{}</button><button name="decision" value="deny">{}</button></div>"#,
        tr("auth.oauth.authorization.button"),
        tr("general.cancel")
    );
    let intro = s.tr(v.locale, "auth.oauth.authorization.introduction", &[("name", asked.client.name.clone())]);
    let form = Html::plain("/oauth/authorize", &body, v);
    page::small_saying(s, v, "auth.oauth.authorization.title", &intro, form, &[])
}

fn decide(s: &Site, v: &Visit) -> Response {
    let deny = v.text("decision").as_deref() == Some("deny");
    with_asked(s, v, |asked| redirect(&if deny { asked.denied() } else { s.grant(v.user().id, asked) }))
}
