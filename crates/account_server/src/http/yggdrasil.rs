//! Yggdrasil 接口。路径、字段、状态码照《Yggdrasil 服务端技术规范》，
//! 规范没写的照 `yggdrasil-api` 插件的 `routes.php` 和各控制器。

use std::collections::HashMap;

use axum::Router;
use axum::body::to_bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, Multipart, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use super::{App, Caller, error_json, json_response, no_content, ygg_error};
use crate::Site;
use crate::model::TextureKind;
use crate::options::{authority_host, host_of};
use crate::site::{Login, Refusal, Upload, YggError, brief};

/// JSON 请求体的上限。
const JSON_LIMIT: usize = 64 * 1024;
/// 上传请求整个的上限；单个文件的上限是站点设置 `max_upload_file_size`，它最大 64 MiB。
const UPLOAD_LIMIT: usize = 65 * 1024 * 1024;

pub fn routes() -> Router<App> {
    let at = |path: &str| format!("/api/yggdrasil/{path}");
    Router::new()
        .route("/api/yggdrasil", get(meta))
        .route("/api/yggdrasil/", get(meta))
        .route(&at("authserver/authenticate"), post(authenticate))
        .route(&at("authserver/refresh"), post(refresh))
        .route(&at("authserver/validate"), post(validate))
        .route(&at("authserver/invalidate"), post(invalidate))
        .route(&at("authserver/signout"), post(signout))
        .route(&at("sessionserver/session/minecraft/join"), post(join))
        .route(&at("sessionserver/session/minecraft/hasJoined"), get(has_joined))
        .route(&at("sessionserver/session/minecraft/profile/{uuid}"), get(profile))
        .route(&at("api/profiles/minecraft"), post(profiles))
        .route(&at("api/users/profiles/minecraft/{name}"), get(profile_by_name))
        .route(
            &at("api/user/profile/{uuid}/{kind}"),
            put(upload).delete(clear).layer(DefaultBodyLimit::max(UPLOAD_LIMIT)),
        )
        .route(&at("minecraftservices/publickeys"), get(public_keys))
        .route(&at("minecraftservices/player/certificates"), post(certificates))
}

/// 处理函数里能用 `?` 提前回的响应。
type Answer = Result<Response, Response>;

fn ok(body: &Value) -> Response {
    json_response(StatusCode::OK, body)
}

/// 读 JSON 请求体。`strict` 时 `Content-Type` 不是 JSON 的回 415（`authserver` 下的接口）。
async fn body(request: Request, strict: bool) -> Result<Value, Response> {
    let kind = request.headers().get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let kind = kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    if strict && kind != "application/json" && !kind.ends_with("+json") {
        return Err(error_json(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Unsupported Media Type",
            "The server is refusing to service the request because the entity of the request is in a format not supported by the requested resource for the requested method",
        ));
    }
    let bytes = to_bytes(request.into_body(), JSON_LIMIT)
        .await
        .map_err(|_| error_json(StatusCode::PAYLOAD_TOO_LARGE, "Payload Too Large", "The request body is too large"))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| error_json(StatusCode::BAD_REQUEST, "IllegalArgumentException", "The request body is not valid JSON"))
}

/// 去掉横线、换成小写。
fn plain_uuid(text: &str) -> String {
    text.replace('-', "").to_lowercase()
}

fn text(body: &Value, name: &str) -> Option<String> {
    body[name].as_str().map(str::to_owned)
}

fn credentials(body: &Value, locale: &str) -> Result<(String, String), Response> {
    match (text(body, "username"), text(body, "password")) {
        (Some(name), Some(password)) => Ok((name, password)),
        _ => Err(ygg_error(&YggError::illegal(Refusal::new("yggdrasil.exceptions.auth.empty")), locale)),
    }
}

/// `accessToken` 没有或不是字符串，和写错的一样当无效。
fn tokens(body: &Value) -> (String, Option<String>) {
    (text(body, "accessToken").unwrap_or_default(), text(body, "clientToken"))
}

async fn meta(State(app): State<App>, caller: Caller) -> Answer {
    app.run(move |site| {
        let url = caller.site_url(site);
        let mut links = json!({ "homepage": format!("{url}/") });
        if site.option("allow_registration") == "true" {
            links["register"] = json!(format!("{url}/auth/register"));
        }
        let extra = site.option("ygg_skin_domain");
        let own = [host_of(&url), caller.base.split_once("://").map(|(_, a)| authority_host(a))];
        let mut domains: Vec<&str> = Vec::new();
        for domain in extra.split(',').map(str::trim).filter(|d| !d.is_empty()).chain(own.into_iter().flatten()) {
            if !domains.contains(&domain) {
                domains.push(domain);
            }
        }
        ok(&json!({
            "meta": {
                "serverName": site.option("site_name"),
                "implementationName": "rust-mc account server",
                "implementationVersion": env!("CARGO_PKG_VERSION"),
                "links": links,
                "feature.non_email_login": true,
                "feature.enable_profile_key": site.option("ygg_enable_profile_key") == "true",
            },
            "skinDomains": domains,
            "signaturePublickey": site.key.public_pem(),
        }))
    })
    .await
}

/// 登录和刷新的响应。
fn login_json(login: &Login, with_user: bool) -> Response {
    let mut out = json!({
        "accessToken": login.access_token,
        "clientToken": login.client_token,
        "availableProfiles": login.available.iter().map(brief).collect::<Vec<_>>(),
    });
    if let Some(player) = &login.selected {
        out["selectedProfile"] = brief(player);
    }
    if with_user {
        let language = login.user.locale.iter().map(|l| json!({ "name": "preferredLanguage", "value": l }));
        out["user"] = json!({ "id": login.user.uuid, "properties": language.collect::<Vec<_>>() });
    }
    ok(&out)
}

async fn authenticate(State(app): State<App>, caller: Caller, request: Request) -> Answer {
    let body = body(request, true).await?;
    let (name, password) = credentials(&body, caller.locale)?;
    let with_user = body["requestUser"] == true;
    let client = text(&body, "clientToken");
    let login = app
        .run(move |s| {
            let login = s.authenticate(&name, &password, client.as_deref())?;
            s.log_ygg("authenticate", login.user.id, login.selected.as_ref().map_or(0, |p| p.id), caller.ip);
            Ok(login)
        })
        .await?;
    let login = login.map_err(|e| ygg_error(&e, caller.locale))?;
    Ok(login_json(&login, with_user))
}

async fn refresh(State(app): State<App>, caller: Caller, request: Request) -> Answer {
    let body = body(request, true).await?;
    let (access, client) = tokens(&body);
    let with_user = body["requestUser"] == true;
    let select = match &body["selectedProfile"] {
        Value::Null => None,
        profile => Some(plain_uuid(profile["id"].as_str().unwrap_or_default())),
    };
    let login = app
        .run(move |s| {
            let login = s.refresh(&access, client.as_deref(), select.as_deref())?;
            s.log_ygg("refresh", login.user.id, login.selected.as_ref().map_or(0, |p| p.id), caller.ip);
            Ok(login)
        })
        .await?;
    let login = login.map_err(|e| ygg_error(&e, caller.locale))?;
    Ok(login_json(&login, with_user))
}

async fn validate(State(app): State<App>, caller: Caller, request: Request) -> Answer {
    let (access, client) = tokens(&body(request, true).await?);
    with_token(app, caller, "validate", access, move |s, access| s.validate(access, client.as_deref())).await
}

/// 用一个令牌做一件事，做成了记日志。主人要先查：做完令牌可能就没了。
async fn with_token(
    app: App,
    caller: Caller,
    action: &'static str,
    access: String,
    work: impl FnOnce(&Site, &str) -> Result<(), YggError> + Send + 'static,
) -> Answer {
    let done = app.run(move |s| {
        let owner = s.token_owner(&access);
        work(s, &access)?;
        if let Some((uid, player)) = owner {
            s.log_ygg(action, uid, player, caller.ip);
        }
        Ok(())
    });
    done.await?.map_err(|e| ygg_error(&e, caller.locale))?;
    Ok(no_content())
}

async fn invalidate(State(app): State<App>, caller: Caller, request: Request) -> Answer {
    let (access, _) = tokens(&body(request, true).await?);
    with_token(app, caller, "invalidate", access, |s, access| s.invalidate(access)).await
}

async fn signout(State(app): State<App>, caller: Caller, request: Request) -> Answer {
    let (name, password) = credentials(&body(request, true).await?, caller.locale)?;
    let done = app.run(move |s| {
        let uid = s.signout(&name, &password)?;
        s.log_ygg("signout", uid, 0, caller.ip);
        Ok(())
    });
    done.await?.map_err(|e| ygg_error(&e, caller.locale))?;
    Ok(no_content())
}

async fn join(State(app): State<App>, caller: Caller, request: Request) -> Answer {
    let body = body(request, false).await?;
    let (access, _) = tokens(&body);
    let uuid = plain_uuid(body["selectedProfile"].as_str().unwrap_or_default());
    let server = text(&body, "serverId").unwrap_or_default();
    let ip = caller.ip;
    with_token(app, caller, "join", access, move |s, access| s.join(access, &uuid, &server, ip)).await
}

type Params = Query<HashMap<String, String>>;

async fn has_joined(State(app): State<App>, caller: Caller, Query(query): Params) -> Answer {
    let get = |name: &str| query.get(name).cloned().unwrap_or_default();
    let (name, server) = (get("username"), get("serverId"));
    let ip = match get("ip").as_str() {
        "" => None,
        // 写错的地址和谁都对不上
        text => match text.parse() {
            Ok(ip) => Some(ip),
            Err(_) => return Ok(no_content()),
        },
    };
    let found = app
        .run(move |s| s.has_joined(&name, &server, ip).map(|p| s.profile_json(&p, &caller.site_url(s), true)))
        .await?;
    Ok(found.map_or_else(no_content, |p| ok(&p)))
}

async fn profile(State(app): State<App>, caller: Caller, Path(uuid): Path<String>, Query(query): Params) -> Answer {
    let signed = query.get("unsigned").is_some_and(|v| v == "false");
    let found = app
        .run(move |s| s.profile(&plain_uuid(&uuid)).map(|p| s.profile_json(&p, &caller.site_url(s), signed)))
        .await?;
    Ok(found.map_or_else(no_content, |p| ok(&p)))
}

async fn profiles(State(app): State<App>, caller: Caller, request: Request) -> Answer {
    let body = body(request, false).await?;
    let names: Option<Vec<String>> =
        body.as_array().and_then(|names| names.iter().map(|n| n.as_str().map(str::to_owned)).collect());
    let Some(names) = names else {
        return Err(error_json(StatusCode::BAD_REQUEST, "IllegalArgumentException", "The request body must be an array of names"));
    };
    let found = app.run(move |s| s.players_by_name(&names)).await?.map_err(|e| ygg_error(&e, caller.locale))?;
    Ok(ok(&found.iter().map(brief).collect()))
}

async fn profile_by_name(State(app): State<App>, Path(name): Path<String>) -> Answer {
    let found = app.run(move |s| s.player_by_name(&name)).await?;
    Ok(found.map_or_else(no_content, |p| ok(&brief(&p))))
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim().to_owned())
}

fn token_of(headers: &HeaderMap, locale: &str) -> Result<String, Response> {
    bearer(headers).ok_or_else(|| ygg_error(&YggError::unauthorized(), locale))
}

/// 路径最后一段：`skin` 还是 `cape`。
fn is_cape(kind: &str) -> Result<bool, Response> {
    match kind {
        "skin" => Ok(false),
        "cape" => Ok(true),
        _ => Err(error_json(StatusCode::BAD_REQUEST, "IllegalArgumentException", "Unknown texture type")),
    }
}

async fn upload(
    State(app): State<App>,
    caller: Caller,
    Path((uuid, kind)): Path<(String, String)>,
    request: Request,
) -> Answer {
    let locale = caller.locale;
    let access = token_of(request.headers(), locale)?;
    let cape = is_cape(&kind)?;
    // 先认人再收文件
    let max = {
        let access = access.clone();
        let checked = app.run(move |s| s.validate(&access, None).map(|()| s.option("max_upload_file_size"))).await?;
        checked.map_err(|_| ygg_error(&YggError::unauthorized(), locale))?.parse::<usize>().unwrap_or(1024) * 1024
    };
    let bad = |message: &str| error_json(StatusCode::BAD_REQUEST, "IllegalArgumentException", message);
    let mut form = Multipart::from_request(request, &app)
        .await
        .map_err(|_| bad("The request body must be multipart/form-data"))?;
    let (mut file, mut slim) = (None, false);
    while let Some(mut field) = form.next_field().await.map_err(|_| bad("Malformed multipart body"))? {
        let name = field.name().unwrap_or_default().to_owned();
        let file_name = field.file_name().map(str::to_owned);
        let limit = if name == "file" { max } else { 1024 };
        let mut bytes = Vec::new();
        while let Some(chunk) = field.chunk().await.map_err(|_| bad("Malformed multipart body"))? {
            if bytes.len() + chunk.len() > limit {
                return Err(bad("The uploaded file is too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        match name.as_str() {
            "file" => file = Some((bytes, file_name)),
            "model" => slim = bytes == b"slim",
            _ => {}
        }
    }
    let Some((bytes, file_name)) = file else { return Err(bad("The file field is required")) };
    let done = app.run(move |s| {
        let kind = match (cape, slim) {
            (true, _) => TextureKind::Cape,
            (false, true) => TextureKind::Alex,
            (false, false) => TextureKind::Steve,
        };
        let name = file_name.unwrap_or_default();
        let name: String = name.strip_suffix(".png").unwrap_or(&name).chars().filter(|c| !c.is_control()).take(50).collect();
        let name = if name.is_empty() { &kind_name(cape) } else { &*name };
        s.upload_for_player(&access, &plain_uuid(&uuid), &Upload { file: &bytes, kind, name })
    });
    done.await?.map_err(|e| ygg_error(&e, locale))?;
    Ok(no_content())
}

fn kind_name(cape: bool) -> &'static str {
    if cape { "cape" } else { "skin" }
}

async fn clear(
    State(app): State<App>,
    caller: Caller,
    Path((uuid, kind)): Path<(String, String)>,
    headers: HeaderMap,
) -> Answer {
    let access = token_of(&headers, caller.locale)?;
    let cape = is_cape(&kind)?;
    app.run(move |s| s.clear_for_player(&access, &plain_uuid(&uuid), cape))
        .await?
        .map_err(|e| ygg_error(&e, caller.locale))?;
    Ok(no_content())
}

async fn public_keys(State(app): State<App>) -> Response {
    let key = json!([{ "publicKey": app.site.key.public_base64() }]);
    ok(&json!({ "profilePropertyKeys": key, "playerCertificateKeys": key }))
}

async fn certificates(State(app): State<App>, caller: Caller, headers: HeaderMap) -> Answer {
    let access = token_of(&headers, caller.locale)?;
    let c = app.run(move |s| s.certificate(&access)).await?.map_err(|e| ygg_error(&e, caller.locale))?;
    let instant = |t: i64| OffsetDateTime::from_unix_timestamp(t).ok().and_then(|t| t.format(&Rfc3339).ok());
    Ok(ok(&json!({
        "keyPair": { "privateKey": c.private_pem, "publicKey": c.public_pem },
        "publicKeySignatureV2": c.signature_v2,
        "expiresAt": instant(c.expires_at),
        "refreshedAfter": instant(c.refreshed_after),
    }))
    .into_response())
}
