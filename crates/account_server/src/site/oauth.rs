//! OAuth2：应用、授权、令牌。照 blessing-skin 用的 Laravel Passport 11 和 league/oauth2-server 8，
//! 见 openspec 变更 account-oauth 的 design.md。

use std::collections::HashMap;
use std::fmt::Write;
use std::net::IpAddr;
use std::sync::{Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{Refusal, Site};
use crate::db::Data;
use crate::model::{OauthClient, OauthToken, OauthTokenKey, User};
use crate::options::host_of;
use crate::secret;

/// 权限范围和它的说明，照 `AuthServiceProvider`。
pub const SCOPES: [(&str, &str); 15] = [
    ("User.Read", "auth.oauth.scope.user.read"),
    ("Notification.Read", "auth.oauth.scope.notification.read"),
    ("Notification.ReadWrite", "auth.oauth.scope.notification.readwrite"),
    ("Player.Read", "auth.oauth.scope.player.read"),
    ("Player.ReadWrite", "auth.oauth.scope.player.readwrite"),
    ("Closet.Read", "auth.oauth.scope.closet.read"),
    ("Closet.ReadWrite", "auth.oauth.scope.closet.readwrite"),
    ("UsersManagement.Read", "auth.oauth.scope.users-management.read"),
    ("UsersManagement.ReadWrite", "auth.oauth.scope.users-management.readwrite"),
    ("PlayersManagement.Read", "auth.oauth.scope.players-management.read"),
    ("PlayersManagement.ReadWrite", "auth.oauth.scope.players-management.readwrite"),
    ("ClosetManagement.Read", "auth.oauth.scope.closet-management.read"),
    ("ClosetManagement.ReadWrite", "auth.oauth.scope.closet-management.readwrite"),
    ("ReportsManagement.Read", "auth.oauth.scope.reports-management.read"),
    ("ReportsManagement.ReadWrite", "auth.oauth.scope.reports-management.readwrite"),
];

/// 授权码多久过期。
const CODE_LIFE: i64 = 600;
/// 令牌多久过期，Passport 的默认值。
const TOKEN_LIFE: i64 = 365 * 24 * 3600;
/// 同一个用户对同一个应用最多几对令牌。
const TOKENS_MAX: usize = 20;
/// 内存里的授权码、来访地址最多记多少个。
const MEMORY_MAX: usize = 10_000;
/// 一个地址每分钟能请求几次，照 `throttle:60,1`。
pub const RATE: u32 = 60;

/// 换令牌出的错，格式照 league 的 `OAuthServerException`。
#[derive(Debug)]
pub struct OauthError {
    pub error: &'static str,
    pub status: u16,
    pub description: &'static str,
    pub hint: Option<String>,
}

impl OauthError {
    fn new(error: &'static str, status: u16, description: &'static str) -> OauthError {
        OauthError { error, status, description, hint: None }
    }

    fn hint(mut self, hint: impl Into<String>) -> OauthError {
        self.hint = Some(hint.into());
        self
    }

    fn request(hint: impl Into<String>) -> OauthError {
        OauthError::new(
            "invalid_request",
            400,
            "The request is missing a required parameter, includes an invalid parameter value, includes a parameter more than once, or is otherwise malformed.",
        )
        .hint(hint)
    }

    fn missing(name: &str) -> OauthError {
        OauthError::request(format!("Check the `{name}` parameter"))
    }

    fn client() -> OauthError {
        OauthError::new("invalid_client", 401, "Client authentication failed")
    }

    fn scope(name: &str) -> OauthError {
        OauthError::new("invalid_scope", 400, "The requested scope is invalid, unknown, or malformed").hint(format!("Check the `{name}` scope"))
    }

    fn refresh(hint: &str) -> OauthError {
        OauthError::new("invalid_request", 401, "The refresh token is invalid.").hint(hint)
    }

    fn denied() -> OauthError {
        OauthError::new("access_denied", 401, "The resource owner or authorization server denied the request.")
    }

    pub fn json(&self) -> Value {
        let mut out = json!({ "error": self.error, "error_description": self.description, "message": self.description });
        if let Some(hint) = &self.hint {
            out["hint"] = json!(hint);
        }
        out
    }
}

impl From<Refusal> for OauthError {
    /// 只会是写盘失败，原因已经打到标准错误。
    fn from(_: Refusal) -> OauthError {
        OauthError::new(
            "server_error",
            500,
            "The authorization server encountered an unexpected condition which prevented it from fulfilling the request.",
        )
    }
}

/// 发出去的授权码，键是它的哈希。
#[derive(Default)]
pub struct Codes(HashMap<String, Code>);

struct Code {
    at: i64,
    client: u64,
    uid: u64,
    scopes: Vec<String>,
    /// 请求授权时写了的回调地址，换令牌时要一样。
    redirect: Option<String>,
    challenge: Option<Challenge>,
}

/// PKCE（RFC 7636）。
#[derive(Clone, PartialEq, Debug)]
pub struct Challenge {
    s256: bool,
    text: String,
}

impl Challenge {
    fn fits(&self, verifier: &str) -> bool {
        let made = if self.s256 { URL_SAFE_NO_PAD.encode(Sha256::digest(verifier)) } else { verifier.to_owned() };
        made == self.text
    }
}

fn is_pkce(text: &str) -> bool {
    (43..=128).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
}

/// 每个地址这一分钟从什么时候开始、来了几次。
#[derive(Default)]
pub struct Rates(HashMap<IpAddr, (i64, u32)>);

/// 查过的授权请求。
pub struct Asked {
    pub client: OauthClient,
    pub scopes: Vec<&'static str>,
    /// 转回去的地址。
    back: String,
    redirect: Option<String>,
    state: Option<String>,
    challenge: Option<Challenge>,
}

impl Asked {
    fn to(&self, params: &[(&str, &str)]) -> String {
        back_to(&self.back, params, self.state.as_deref())
    }

    /// 用户不同意时转到哪。
    pub fn denied(&self) -> String {
        self.failed(&OauthError::denied())
    }

    fn failed(&self, e: &OauthError) -> String {
        let hint = e.hint.as_deref().map(|h| ("hint", h));
        let mut params = vec![("error", e.error), ("error_description", e.description)];
        params.extend(hint);
        self.to(&params)
    }
}

/// 授权请求不行：转不回去的显示出错页，别的转回去说。
pub enum AskError {
    Page(Refusal),
    Back(String),
}

/// 发出去的一对令牌，原文只在这里出现一次。
pub struct Issued {
    pub access: String,
    pub refresh: String,
}

impl Issued {
    pub fn json(&self) -> Value {
        json!({ "token_type": "Bearer", "expires_in": TOKEN_LIFE, "access_token": self.access, "refresh_token": self.refresh })
    }
}

/// 网址参数里的一段。
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn back_to(uri: &str, params: &[(&str, &str)], state: Option<&str>) -> String {
    let mut out = uri.to_owned();
    for (name, value) in params.iter().copied().chain(state.map(|s| ("state", s))) {
        out.push(if out.contains('?') { '&' } else { '?' });
        let _ = write!(out, "{name}={}", encode(value));
    }
    out
}

/// 能不能登记这个回调地址。
fn good_redirect(uri: &str) -> bool {
    let Some((scheme, rest)) = uri.split_once(':') else { return false };
    let named = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    let bad = ["javascript", "data", "vbscript", "file", "blob", "about", "view-source"];
    named
        && uri.len() <= 2000
        && uri.bytes().all(|b| b.is_ascii_graphic() && !b"#\\\"<>".contains(&b))
        && !bad.iter().any(|b| scheme.eq_ignore_ascii_case(b))
        && match scheme.to_ascii_lowercase().as_str() {
            "http" | "https" => host_of(uri).is_some(),
            _ => !rest.is_empty(),
        }
}

/// 本机回环地址去掉端口；不是回环地址的是 `None`。
fn loopback(uri: &str) -> Option<(&str, &str)> {
    let rest = uri.strip_prefix("http://")?;
    let (authority, tail) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
    let host = ["127.0.0.1", "[::1]"].into_iter().find(|h| authority.starts_with(h))?;
    let port = &authority[host.len()..];
    let plain = port.is_empty() || port.strip_prefix(':').is_some_and(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    plain.then_some((host, tail))
}

/// 给的回调地址是不是登记的那个。
fn same_redirect(known: &str, given: &str) -> bool {
    known == given || loopback(known).is_some_and(|k| loopback(given) == Some(k))
}

/// 空格隔开的权限范围，按 [`SCOPES`] 的顺序，不重复。有不认识的返回它。
fn scopes_of(text: &str) -> Result<Vec<&'static str>, String> {
    let mut wanted = Vec::new();
    for name in text.split_whitespace() {
        // 原版把它拼错了，照原版写的应用只会用错的
        let name = if name == "Closet.ReadWrtie" { "Closet.ReadWrite" } else { name };
        if !SCOPES.iter().any(|(n, _)| *n == name) {
            return Err(name.into());
        }
        wanted.push(name);
    }
    Ok(SCOPES.iter().map(|(n, _)| *n).filter(|n| wanted.contains(n)).collect())
}

fn field<'a>(input: &'a Map<String, Value>, name: &str) -> Option<std::borrow::Cow<'a, str>> {
    match input.get(name)? {
        Value::String(s) if !s.is_empty() => Some(s.as_str().into()),
        Value::Number(n) => Some(n.to_string().into()),
        _ => None,
    }
}

fn hash(token: &str) -> String {
    secret::sha256_hex(token.as_bytes())
}

/// 发一对新令牌，顺手清掉过期的和太多的。
fn issue(d: &mut Data, client: u64, uid: u64, scopes: Vec<String>, now: i64) -> Issued {
    let mine: Vec<(u64, u64, i64)> = d.oauth_tokens.find(&OauthTokenKey::Owner(uid)).map(|t| (t.id, t.client, t.expires_at)).collect();
    let (live, mut gone): (Vec<_>, Vec<_>) = mine.into_iter().partition(|(.., expires)| *expires > now);
    let same: Vec<_> = live.into_iter().filter(|(_, c, _)| *c == client).collect();
    // 编号小的先发
    gone.extend(&same[..(same.len() + 1).saturating_sub(TOKENS_MAX)]);
    for (id, ..) in gone {
        d.oauth_tokens.remove(id);
    }
    let new = Issued { access: secret::new_token(), refresh: secret::new_token() };
    d.oauth_tokens.insert(OauthToken {
        id: 0,
        client,
        uid,
        scopes,
        hash: hash(&new.access),
        refresh_hash: hash(&new.refresh),
        created_at: now,
        expires_at: now + TOKEN_LIFE,
    });
    new
}

fn drop_tokens(d: &mut Data, key: &OauthTokenKey) {
    let ids: Vec<u64> = d.oauth_tokens.find(key).map(|t| t.id).collect();
    for id in ids {
        d.oauth_tokens.remove(id);
    }
}

fn drop_client(d: &mut Data, id: u64) {
    drop_tokens(d, &OauthTokenKey::Client(id));
    d.oauth_clients.remove(id);
}

/// 删号时：他授权过的、他建的应用都删。
pub(crate) fn forget_user(d: &mut Data, uid: u64) {
    drop_tokens(d, &OauthTokenKey::Owner(uid));
    let apps: Vec<u64> = d.oauth_clients.find(&uid).map(|c| c.id).collect();
    for id in apps {
        drop_client(d, id);
    }
}

fn not_found() -> Refusal {
    Refusal::new("errors.http.msg-404").status(404)
}

fn own_client(d: &Data, uid: u64, id: u64) -> Result<&OauthClient, Refusal> {
    d.oauth_clients.get(id).filter(|c| c.uid == uid).ok_or_else(not_found)
}

fn check_redirects(text: &str) -> Result<(), Refusal> {
    let good = text.split(',').all(good_redirect);
    if good { Ok(()) } else { Err(Refusal::new("validation.url").arg("attribute", "redirect").status(422)) }
}

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Site {
    // ---- 应用 ----

    /// 字段照 Passport 的 `Client`。`secret` 只给应用的主人看。
    fn client_json(&self, c: &OauthClient, secret: bool) -> Value {
        let mut out = json!({
            "id": c.id, "user_id": c.uid, "name": c.name, "provider": null, "redirect": c.redirect,
            "personal_access_client": false, "password_client": false, "revoked": false,
            "created_at": self.time_text(c.created_at), "updated_at": self.time_text(c.updated_at),
        });
        if secret {
            out["secret"] = json!(c.secret);
        }
        out
    }

    pub fn oauth_clients(&self, uid: u64) -> Value {
        self.db.read(|d| d.oauth_clients.find(&uid).map(|c| self.client_json(c, true)).collect())
    }

    /// 是不是自己的应用，不是的回 404。
    pub fn own_client(&self, uid: u64, id: u64) -> Result<(), Refusal> {
        self.db.read(|d| own_client(d, uid, id).map(|_| ()))
    }

    pub fn create_client(&self, uid: u64, name: &str, redirect: &str, confidential: bool) -> Result<Value, Refusal> {
        check_redirects(redirect)?;
        let now = self.clock.now();
        self.db.write(|d| {
            let id = d.oauth_clients.insert(OauthClient {
                id: 0,
                uid,
                name: name.into(),
                redirect: redirect.into(),
                secret: confidential.then(|| secret::hex(&secret::random::<20>())),
                created_at: now,
                updated_at: now,
            });
            Ok(self.client_json(d.oauth_clients.get(id).ok_or_else(not_found)?, true))
        })
    }

    pub fn update_client(&self, uid: u64, id: u64, name: &str, redirect: &str) -> Result<Value, Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            own_client(d, uid, id)?;
            check_redirects(redirect)?;
            d.oauth_clients.update(id, |c| {
                c.name = name.into();
                c.redirect = redirect.into();
                c.updated_at = now;
            });
            Ok(self.client_json(own_client(d, uid, id)?, true))
        })
    }

    pub fn delete_client(&self, uid: u64, id: u64) -> Result<(), Refusal> {
        self.db.write(|d| {
            own_client(d, uid, id)?;
            drop_client(d, id);
            Ok(())
        })
    }

    // ---- 授权 ----

    /// 查授权页的参数。同意以后再查一遍：参数是从表单里带回来的。
    pub fn check_ask(&self, input: &Map<String, Value>) -> Result<Asked, AskError> {
        let bad = || AskError::Page(Refusal::new("site.oauth-bad-client").status(401));
        let get = |name: &str| field(input, name).map(|v| v.into_owned());
        let id: u64 = get("client_id").and_then(|id| id.parse().ok()).ok_or_else(bad)?;
        let client = self.db.read(|d| d.oauth_clients.get(id).cloned()).ok_or_else(bad)?;
        let redirect = get("redirect_uri");
        let known: Vec<&str> = client.redirect.split(',').collect();
        let back = match (&redirect, known.as_slice()) {
            (Some(given), _) if known.iter().any(|k| same_redirect(k, given)) => given.clone(),
            (None, [only]) => (*only).to_owned(),
            _ => return Err(bad()),
        };
        let mut asked = Asked { client, scopes: Vec::new(), back, redirect, state: get("state"), challenge: None };
        let fail = |asked: &Asked, e: OauthError| Err(AskError::Back(asked.failed(&e)));
        if get("response_type").as_deref() != Some("code") {
            let e = OauthError::new("unsupported_response_type", 400, "The response type is not supported by the authorization server.");
            return fail(&asked, e.hint("Check the `response_type` parameter"));
        }
        match scopes_of(&get("scope").unwrap_or_default()) {
            Ok(scopes) if scopes.is_empty() => asked.scopes = vec!["User.Read"],
            Ok(scopes) => asked.scopes = scopes,
            Err(name) => return fail(&asked, OauthError::scope(&name)),
        }
        match get("code_challenge") {
            Some(text) => {
                let s256 = match get("code_challenge_method").as_deref() {
                    Some("S256") => true,
                    Some("plain") | None => false,
                    _ => return fail(&asked, OauthError::request("Code challenge method must be one of `S256`, `plain`")),
                };
                if !is_pkce(&text) {
                    return fail(&asked, OauthError::request("Code challenge must follow the specifications of RFC-7636."));
                }
                asked.challenge = Some(Challenge { s256, text });
            }
            None if asked.client.secret.is_none() => {
                return fail(&asked, OauthError::request("Code challenge must be provided for public clients"));
            }
            None => {}
        }
        Ok(asked)
    }

    /// 授权过同样的权限，不用再问。公开的应用谁都能冒充，每次都问。
    pub fn granted_before(&self, uid: u64, asked: &Asked) -> bool {
        let now = self.clock.now();
        asked.client.secret.is_some()
            && self.db.read(|d| {
                let mut mine = d.oauth_tokens.find(&OauthTokenKey::Owner(uid));
                mine.any(|t| t.client == asked.client.id && t.expires_at > now && t.scopes == asked.scopes)
            })
    }

    /// 用户同意了：发授权码，返回转到哪。
    pub fn grant(&self, uid: u64, asked: &Asked) -> String {
        let code = secret::new_token();
        let now = self.clock.now();
        let mut codes = lock(&self.codes);
        if codes.0.len() >= MEMORY_MAX {
            codes.0.retain(|_, c| now - c.at < CODE_LIFE);
            if codes.0.len() >= MEMORY_MAX
                && let Some(oldest) = codes.0.iter().min_by_key(|(_, c)| c.at).map(|(k, _)| k.clone())
            {
                codes.0.remove(&oldest);
            }
        }
        codes.0.insert(
            hash(&code),
            Code {
                at: now,
                client: asked.client.id,
                uid,
                scopes: asked.scopes.iter().map(|s| (*s).to_owned()).collect(),
                redirect: asked.redirect.clone(),
                challenge: asked.challenge.clone(),
            },
        );
        asked.to(&[("code", &code)])
    }

    // ---- 令牌 ----

    /// `/oauth/token`。`basic` 是请求头里的应用编号和密钥。
    pub fn oauth_token(&self, input: &Map<String, Value>, basic: Option<(String, String)>) -> Result<Issued, OauthError> {
        let grant = field(input, "grant_type");
        let is_code = match grant.as_deref() {
            Some("authorization_code") => true,
            Some("refresh_token") => false,
            _ => {
                let e = OauthError::new("unsupported_grant_type", 400, "The authorization grant type is not supported by the authorization server.");
                return Err(e.hint("Check that all required parameters have been provided"));
            }
        };
        let get = |name: &str| field(input, name).map(|v| v.into_owned());
        let (id, given) = match basic {
            Some((id, secret)) => (Some(id), Some(secret)),
            None => (get("client_id"), get("client_secret")),
        };
        let id = id.ok_or_else(|| OauthError::missing("client_id"))?;
        let client = id.parse().ok().and_then(|id: u64| self.db.read(|d| d.oauth_clients.get(id).cloned()));
        let client = client.ok_or_else(OauthError::client)?;
        // 比哈希，花的时间和猜对几个字无关
        if client.secret.as_ref().is_some_and(|s| given.is_none_or(|g| hash(&g) != hash(s))) {
            return Err(OauthError::client());
        }
        let now = self.clock.now();
        if is_code { self.use_code(client.id, &get, now) } else { self.refresh_oauth(client.id, &get, now) }
    }

    fn use_code(&self, client: u64, get: &dyn Fn(&str) -> Option<String>, now: i64) -> Result<Issued, OauthError> {
        let code = get("code").ok_or_else(|| OauthError::missing("code"))?;
        let code = lock(&self.codes).0.remove(&hash(&code));
        let code = code.ok_or_else(|| OauthError::request("Authorization code has been revoked"))?;
        if now - code.at >= CODE_LIFE {
            return Err(OauthError::request("Authorization code has expired"));
        }
        if code.client != client {
            return Err(OauthError::request("Authorization code was not issued to this client"));
        }
        match (&code.redirect, get("redirect_uri")) {
            (Some(_), None) => return Err(OauthError::missing("redirect_uri")),
            (Some(asked), Some(given)) if *asked != given => return Err(OauthError::request("Invalid redirect URI")),
            _ => {}
        }
        match (&code.challenge, get("code_verifier")) {
            (Some(_), None) => return Err(OauthError::missing("code_verifier")),
            (Some(_), Some(v)) if !is_pkce(&v) => {
                return Err(OauthError::request("Code Verifier must follow the specifications of RFC-7636."));
            }
            (Some(challenge), Some(v)) if !challenge.fits(&v) => {
                let e = OauthError::new(
                    "invalid_grant",
                    400,
                    "The provided authorization grant (e.g., authorization code, resource owner credentials) or refresh token is invalid, expired, revoked, does not match the redirection URI used in the authorization request, or was issued to another client.",
                );
                return Err(e.hint("Failed to verify `code_verifier`."));
            }
            (None, Some(_)) => return Err(OauthError::request("code_verifier received when no code_challenge is present")),
            _ => {}
        }
        self.db.write(|d| {
            // 这期间可能删了号、删了应用
            if d.users.get(code.uid).is_none() || d.oauth_clients.get(client).is_none() {
                return Ok(Err(OauthError::request("Authorization code has been revoked")));
            }
            Ok(Ok(issue(d, client, code.uid, code.scopes, now)))
        })?
    }

    fn refresh_oauth(&self, client: u64, get: &dyn Fn(&str) -> Option<String>, now: i64) -> Result<Issued, OauthError> {
        let given = get("refresh_token").ok_or_else(|| OauthError::missing("refresh_token"))?;
        let wanted = scopes_of(&get("scope").unwrap_or_default()).map_err(|name| OauthError::scope(&name))?;
        self.db.write(|d| {
            let old = d.oauth_tokens.one(&OauthTokenKey::Refresh(hash(&given))).cloned();
            let old = match old {
                None => return Ok(Err(OauthError::refresh("Token has been revoked"))),
                Some(old) if old.client != client => return Ok(Err(OauthError::refresh("Token is not linked to client"))),
                Some(old) if old.expires_at <= now => return Ok(Err(OauthError::refresh("Token has expired"))),
                Some(old) => old,
            };
            if let Some(more) = wanted.iter().find(|w| !old.scopes.iter().any(|s| s == *w)) {
                return Ok(Err(OauthError::scope(more)));
            }
            let scopes = if wanted.is_empty() { old.scopes } else { wanted.iter().map(|s| (*s).to_owned()).collect() };
            d.oauth_tokens.remove(old.id);
            Ok(Ok(issue(d, client, old.uid, scopes, now)))
        })?
    }

    /// 访问令牌是谁的、有哪些权限。
    pub fn oauth_user(&self, token: &str) -> Option<(User, Vec<String>)> {
        let now = self.clock.now();
        self.db.read(|d| {
            let t = d.oauth_tokens.one(&OauthTokenKey::Access(hash(token))).filter(|t| t.expires_at > now)?;
            Some((d.users.get(t.uid)?.clone(), t.scopes.clone()))
        })
    }

    /// 用户授权过的，新的在前。
    pub fn oauth_tokens(&self, uid: u64) -> Value {
        let now = self.clock.now();
        self.db.read(|d| {
            let mut mine: Vec<_> = d.oauth_tokens.find(&OauthTokenKey::Owner(uid)).filter(|t| t.expires_at > now).collect();
            mine.reverse();
            let json = |t: &&OauthToken| {
                json!({
                    "id": t.id, "user_id": t.uid, "client_id": t.client, "name": null, "scopes": t.scopes, "revoked": false,
                    "created_at": self.time_text(t.created_at), "updated_at": self.time_text(t.created_at),
                    "expires_at": self.time_text(t.expires_at),
                    "client": d.oauth_clients.get(t.client).map(|c| self.client_json(c, false)),
                })
            };
            mine.iter().map(json).collect()
        })
    }

    pub fn revoke_oauth(&self, uid: u64, id: u64) -> Result<(), Refusal> {
        self.db.write(|d| {
            d.oauth_tokens.get(id).filter(|t| t.uid == uid).ok_or_else(not_found)?;
            d.oauth_tokens.remove(id);
            Ok(())
        })
    }

    // ---- 次数限制 ----

    /// 记一次请求。这一分钟里超过 [`RATE`] 次时返回还要等几秒。
    pub fn count_request(&self, ip: IpAddr) -> Result<(), i64> {
        let now = self.clock.now();
        let mut rates = lock(&self.rates);
        if rates.0.len() >= MEMORY_MAX && !rates.0.contains_key(&ip) {
            rates.0.retain(|_, (from, _)| now - *from < 60);
            if rates.0.len() >= MEMORY_MAX
                && let Some(oldest) = rates.0.iter().min_by_key(|(_, (from, _))| *from).map(|(ip, _)| *ip)
            {
                rates.0.remove(&oldest);
            }
        }
        let (from, n) = rates.0.entry(ip).or_insert((now, 0));
        if now - *from >= 60 {
            (*from, *n) = (now, 0);
        }
        *n = n.saturating_add(1);
        if *n > RATE { Err(*from + 60 - now) } else { Ok(()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::testing::{TestSite, site};

    #[test]
    fn redirects_that_can_be_registered() {
        for good in ["https://a.example/cb", "http://localhost:3000", "http://[::1]:80/x?y=1", "com.example.app:/cb", "myapp://cb"] {
            assert!(good_redirect(good), "{good}");
        }
        for bad in [
            "", "a", "/cb", "javascript:alert(1)", "JavaScript:x", "data:text/html,x", "file:///c:/x", "http://", "https:///x",
            "https://a/#b", "https://a /b", "https://a/\nb", "https://u@a/", "https://a/你", "1a:b", "x:",
        ] {
            assert!(!good_redirect(bad), "{bad}");
        }
    }

    #[test]
    fn redirects_match_whole() {
        assert!(same_redirect("https://a/cb", "https://a/cb"));
        assert!(!same_redirect("https://a/cb", "https://a/cb/") && !same_redirect("https://a/cb", "https://a:1/cb"));
        assert!(same_redirect("http://127.0.0.1/cb", "http://127.0.0.1:5000/cb") && same_redirect("http://[::1]:1/", "http://[::1]:2/"));
        for bad in ["http://127.0.0.1:5000/x", "http://127.0.0.1.evil/cb", "http://127.0.0.1:1@evil/cb", "https://127.0.0.1/cb", "http://[::1]/cb"] {
            assert!(!same_redirect("http://127.0.0.1/cb", bad), "{bad}");
        }
    }

    #[test]
    fn scopes() {
        assert_eq!(scopes_of("Player.Read  User.Read Player.Read").unwrap(), ["User.Read", "Player.Read"]);
        assert_eq!(scopes_of("Closet.ReadWrtie").unwrap(), ["Closet.ReadWrite"]);
        assert_eq!(scopes_of("User.Read *").unwrap_err(), "*");
        assert!(scopes_of("").unwrap().is_empty());
    }

    #[test]
    fn pkce() {
        // RFC 7636 附录 B
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let s256 = Challenge { s256: true, text: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".into() };
        assert!(s256.fits(verifier) && !s256.fits(&s256.text));
        assert!(Challenge { s256: false, text: verifier.into() }.fits(verifier));
        assert!(is_pkce(verifier) && !is_pkce(&verifier[1..]) && !is_pkce(&"a".repeat(129)) && !is_pkce(&"你".repeat(20)));
    }

    #[test]
    fn answers_go_back_encoded() {
        assert_eq!(back_to("https://a/cb", &[("code", "1")], Some("a&b=c 你")), "https://a/cb?code=1&state=a%26b%3Dc%20%E4%BD%A0");
        assert_eq!(back_to("https://a/cb?x=1", &[("code", "1")], None), "https://a/cb?x=1&code=1");
    }

    fn input(pairs: &[(&str, &str)]) -> Map<String, Value> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect()
    }

    fn user(s: &TestSite) -> u64 {
        s.db.write(|d| Ok(d.users.insert(User { email: "a@x".into(), ..User::default() }))).unwrap()
    }

    /// 授权一次，返回换令牌要的字段。
    fn granted(s: &TestSite, uid: u64, client: &Value) -> Map<String, Value> {
        let id = client["id"].to_string();
        let asked = s.check_ask(&input(&[("response_type", "code"), ("client_id", &id)])).unwrap_or_else(|_| panic!("授权请求不行"));
        let to = s.grant(uid, &asked);
        let code = to.strip_prefix("https://a/cb?code=").unwrap();
        input(&[("grant_type", "authorization_code"), ("client_id", &id), ("client_secret", client["secret"].as_str().unwrap()), ("code", code)])
    }

    #[test]
    fn codes_expire() {
        let s = site();
        let uid = user(&s);
        let client = s.create_client(uid, "app", "https://a/cb", true).unwrap();
        let fresh = granted(&s, uid, &client);
        s.clock.advance(CODE_LIFE - 1);
        assert!(s.oauth_token(&fresh, None).is_ok());
        let old = granted(&s, uid, &client);
        s.clock.advance(CODE_LIFE);
        assert_eq!(s.oauth_token(&old, None).err().unwrap().error, "invalid_request");
    }

    #[test]
    fn old_tokens_make_room() {
        let s = site();
        let uid = user(&s);
        let client = s.create_client(uid, "app", "https://a/cb", true).unwrap();
        let first = s.oauth_token(&granted(&s, uid, &client), None).unwrap_or_else(|e| panic!("{e:?}"));
        for _ in 1..TOKENS_MAX {
            s.oauth_token(&granted(&s, uid, &client), None).unwrap_or_else(|e| panic!("{e:?}"));
        }
        assert!(s.oauth_user(&first.access).is_some());
        s.oauth_token(&granted(&s, uid, &client), None).unwrap_or_else(|e| panic!("{e:?}"));
        assert!(s.oauth_user(&first.access).is_none());
        assert_eq!(s.oauth_tokens(uid).as_array().unwrap().len(), TOKENS_MAX);
        s.db.write(|d| {
            super::super::profile::remove_user(d, uid);
            assert_eq!((d.oauth_tokens.len(), d.oauth_clients.len()), (0, 0));
            Ok(())
        })
        .unwrap();
    }
}
