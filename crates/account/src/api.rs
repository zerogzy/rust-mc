//! 各个接口。请求和响应的字段照规范。

use std::fmt;
use std::io::Read;
use std::net::IpAddr;
use std::time::Duration;

use protocol::{GameProfile, Property, Uuid};
use serde_json::{Value, json};
use url::Url;

use crate::secret::Secret;
use crate::textures::PublicKey;

/// 一个响应最多读这么多。
const MAX_BODY: u64 = 1 << 20;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// 从发请求到收完。
const TIMEOUT: Duration = Duration::from_secs(15);
const LOCATION: &str = "X-Authlib-Injector-API-Location";
/// 规范只保证一次能查两个名字。
const NAMES_PER_REQUEST: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// 地址写错了。
    Address(String),
    /// 连不上、超时、回的内容坏了，或者账号服务器自己出错。
    Unavailable(String),
    /// 那里有人在听，但不是账号服务器。
    NotAccountServer(String),
    /// 账号服务器说不行。`message` 是给人看的说明。
    Rejected { status: u16, error: String, message: String },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Address(e) => write!(f, "账号服务器的地址不对：{e}"),
            Error::Unavailable(e) => write!(f, "账号服务器不可用：{e}"),
            Error::NotAccountServer(e) => write!(f, "这个地址不是账号服务器：{e}"),
            Error::Rejected { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

/// 账号服务器的介绍，照规范「API 元数据获取」。
#[derive(Clone, Debug, Default)]
pub struct Meta {
    pub server_name: Option<String>,
    pub homepage: Option<String>,
    pub register: Option<String>,
    /// 能不能用角色名代替邮箱登录。
    pub non_email_login: bool,
    /// 材质域名的白名单，规则见 [`crate::is_allowed_domain`]。
    pub skin_domains: Vec<String>,
    /// 没有或者看不懂时，材质的签名都算无效。
    pub public_key: Option<PublicKey>,
}

/// 角色：UUID 和名字。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileName {
    pub id: Uuid,
    pub name: String,
}

/// 登录或刷新得到的。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub access_token: Secret,
    pub client_token: Secret,
    /// 令牌绑定的角色。空着时用 [`Api::refresh`] 选一个。
    pub selected: Option<ProfileName>,
    /// 账号的全部角色；刷新时账号服务器不一定给。
    pub available: Vec<ProfileName>,
}

/// 一个接口根地址。
#[derive(Clone, Debug)]
pub struct Api {
    /// 总以 `/` 结尾。
    root: Url,
    agent: ureq::Agent,
}

fn unavailable(e: impl fmt::Display) -> Error {
    Error::Unavailable(e.to_string())
}

fn agent(redirects: u32) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
        .redirects(redirects)
        .user_agent("rust-mc")
        .build()
}

fn read(r: ureq::Response) -> Result<Vec<u8>, Error> {
    let mut v = Vec::new();
    r.into_reader().take(MAX_BODY + 1).read_to_end(&mut v).map_err(unavailable)?;
    if v.len() as u64 > MAX_BODY { Err(unavailable("回的内容太长")) } else { Ok(v) }
}

fn parse_address(address: &str) -> Result<Url, Error> {
    let address = address.trim();
    let full = if address.contains("://") { address.to_owned() } else { format!("https://{address}") };
    let mut url = Url::parse(&full).map_err(|e| Error::Address(e.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(Error::Address("要写 http:// 或 https:// 的网址".into()));
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(with_slash(url))
}

/// 相对路径是接在最后一个 `/` 后面的，没有它最后一段会被换掉。
fn with_slash(mut url: Url) -> Url {
    if !url.path().ends_with('/') {
        url.set_path(&format!("{}/", url.path()));
    }
    url
}

pub(crate) fn unsigned(id: Uuid) -> String {
    format!("{:032x}", id.0)
}

/// 规范里是不带 `-` 的，带的也认，照 `UndashedUuid.fromStringLenient`。
pub fn parse_uuid(s: &str) -> Option<Uuid> {
    if s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return u128::from_str_radix(s, 16).ok().map(Uuid);
    }
    s.parse().ok()
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)?.as_str().map(str::to_owned)
}

fn profile_name(v: &Value) -> Option<ProfileName> {
    Some(ProfileName { id: parse_uuid(v.get("id")?.as_str()?)?, name: text(v, "name")? })
}

fn game_profile(v: &Value) -> Option<GameProfile> {
    let ProfileName { id, name } = profile_name(v)?;
    let list = v.get("properties").and_then(Value::as_array).map_or(&[][..], |a| a);
    let property = |p: &Value| {
        Some(Property { name: text(p, "name")?, value: text(p, "value")?, signature: text(p, "signature") })
    };
    Some(GameProfile { id, name, properties: list.iter().map(property).collect::<Option<_>>()? })
}

fn bad_json() -> Error {
    unavailable("回的内容不对")
}

impl Api {
    /// 直接用这个接口根地址，不联网。
    pub fn at_root(address: &str) -> Result<Api, Error> {
        Ok(Api { root: parse_address(address)?, agent: agent(0) })
    }

    /// 从用户写的地址（接口根或者账号站的随便哪一页）找到接口，读它的介绍。
    pub fn discover(address: &str) -> Result<(Api, Meta), Error> {
        let agent = agent(5);
        let get = |url: &Url| match agent.request_url("GET", url).call() {
            Ok(r) => Ok(r),
            Err(ureq::Error::Status(code, _)) if code >= 500 => Err(unavailable(format!("HTTP {code}"))),
            // 首页可以是 404，只要头里写了接口在哪
            Err(ureq::Error::Status(_, r)) => Ok(r),
            Err(ureq::Error::Transport(e)) => Err(unavailable(e)),
        };
        let mut url = parse_address(address)?;
        let mut answer = get(&url)?;
        if let Some(location) = answer.header(LOCATION) {
            let here = Url::parse(answer.get_url()).map_err(unavailable)?;
            let there = here.join(location).map_err(|e| Error::NotAccountServer(e.to_string()))?;
            let there = with_slash(there);
            if !matches!(there.scheme(), "http" | "https") {
                return Err(Error::NotAccountServer("接口地址不是网址".into()));
            }
            if there != with_slash(here) {
                answer = get(&there)?;
            }
            url = there;
        }
        if answer.status() != 200 {
            return Err(Error::NotAccountServer(format!("HTTP {}", answer.status())));
        }
        let not = || Error::NotAccountServer("回的不是账号服务器的介绍".into());
        let body: Value = serde_json::from_slice(&read(answer)?).map_err(|_| not())?;
        let meta = body.get("meta").filter(|m| m.is_object()).ok_or_else(not)?;
        let link = |k| meta.get("links").and_then(|l| text(l, k));
        let domains = body.get("skinDomains").and_then(Value::as_array).map_or(&[][..], |a| a);
        let meta = Meta {
            server_name: text(meta, "serverName"),
            homepage: link("homepage"),
            register: link("register"),
            non_email_login: meta.get("feature.non_email_login").and_then(Value::as_bool).unwrap_or(false),
            skin_domains: domains.iter().filter_map(|d| d.as_str().map(str::to_owned)).collect(),
            public_key: text(&body, "signaturePublickey").and_then(|k| PublicKey::from_pem(&k)),
        };
        Ok((Api { root: url, agent: self::agent(0) }, meta))
    }

    pub fn root(&self) -> &str {
        self.root.as_str()
    }

    /// 令牌和密码会不会明文过网：不是 HTTPS，也不是本机。
    pub fn is_insecure(&self) -> bool {
        let local = match self.root.host() {
            Some(url::Host::Ipv4(a)) => a.is_loopback(),
            Some(url::Host::Ipv6(a)) => a.is_loopback(),
            Some(url::Host::Domain(d)) => d == "localhost",
            None => false,
        };
        self.root.scheme() != "https" && !local
    }

    /// 发一次请求。204 返回空。
    fn call(&self, method: &str, path: &str, query: &[(&str, &str)], body: Option<Value>) -> Result<Option<Value>, Error> {
        let mut url = self.root.join(path).map_err(|e| Error::Address(e.to_string()))?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let request = self.agent.request_url(method, &url);
        let answer = match body {
            Some(b) => {
                request.set("Content-Type", "application/json; charset=utf-8").send_bytes(b.to_string().as_bytes())
            }
            None => request.call(),
        };
        match answer {
            Ok(r) if r.status() == 204 => Ok(None),
            Ok(r) if r.status() == 200 => {
                let body = read(r)?;
                if body.is_empty() {
                    return Ok(None);
                }
                serde_json::from_slice(&body).map(Some).map_err(|_| bad_json())
            }
            Ok(r) => Err(unavailable(format!("HTTP {}", r.status()))),
            Err(ureq::Error::Status(status, r)) if (400..500).contains(&status) => {
                let v: Value = serde_json::from_slice(&read(r)?).unwrap_or_default();
                // 不是账号服务器自己的错误格式：地址写错了，或者前面的代理拦了
                let error = text(&v, "error").ok_or_else(|| unavailable(format!("HTTP {status}")))?;
                let message = text(&v, "errorMessage").unwrap_or_else(|| error.clone());
                Err(Error::Rejected { status, error, message })
            }
            Err(ureq::Error::Status(status, _)) => Err(unavailable(format!("HTTP {status}"))),
            // 网址里没有密码和令牌，它们都在请求体里
            Err(ureq::Error::Transport(e)) => Err(unavailable(e)),
        }
    }

    fn session(v: Option<Value>) -> Result<Session, Error> {
        let v = v.ok_or_else(bad_json)?;
        let list = v.get("availableProfiles").and_then(Value::as_array).map_or(&[][..], |a| a);
        let selected = v.get("selectedProfile").filter(|p| !p.is_null());
        let session = || {
            Some(Session {
                access_token: Secret::new(text(&v, "accessToken")?),
                client_token: Secret::new(text(&v, "clientToken")?),
                selected: match selected {
                    Some(p) => Some(profile_name(p)?),
                    None => None,
                },
                available: list.iter().map(profile_name).collect::<Option<_>>()?,
            })
        };
        session().ok_or_else(bad_json)
    }

    /// 用邮箱（`non_email_login` 时也可以是角色名）和密码登录。`client_token` 随便给，之后刷新要用同一个。
    pub fn authenticate(&self, username: &str, password: &Secret, client_token: Option<&Secret>) -> Result<Session, Error> {
        let mut body = json!({
            "agent": { "name": "Minecraft", "version": 1 },
            "username": username,
            "password": password.expose(),
            "requestUser": false,
        });
        if let Some(c) = client_token {
            body["clientToken"] = c.expose().into();
        }
        Api::session(self.call("POST", "authserver/authenticate", &[], Some(body))?)
    }

    /// 换一个新令牌，旧的作废。`select` 只在令牌还没绑定角色时能给。
    pub fn refresh(&self, access: &Secret, client: &Secret, select: Option<&ProfileName>) -> Result<Session, Error> {
        let mut body = tokens(access, client);
        body["requestUser"] = false.into();
        if let Some(p) = select {
            body["selectedProfile"] = json!({ "id": unsigned(p.id), "name": p.name });
        }
        Api::session(self.call("POST", "authserver/refresh", &[], Some(body))?)
    }

    /// 令牌还能不能用。
    pub fn validate(&self, access: &Secret, client: &Secret) -> Result<bool, Error> {
        match self.call("POST", "authserver/validate", &[], Some(tokens(access, client))) {
            Ok(_) => Ok(true),
            Err(Error::Rejected { .. }) => Ok(false),
            Err(e) => Err(e),
        }
    }

    pub fn invalidate(&self, access: &Secret, client: &Secret) -> Result<(), Error> {
        self.call("POST", "authserver/invalidate", &[], Some(tokens(access, client))).map(|_| ())
    }

    /// 吊销这个账号的全部令牌。
    pub fn signout(&self, username: &str, password: &Secret) -> Result<(), Error> {
        let body = json!({ "username": username, "password": password.expose() });
        self.call("POST", "authserver/signout", &[], Some(body)).map(|_| ())
    }

    /// 客户端进服务器之前登记，照 `joinServer`。
    pub fn join(&self, access: &Secret, profile: Uuid, server_id: &str) -> Result<(), Error> {
        let body = json!({
            "accessToken": access.expose(),
            "selectedProfile": unsigned(profile),
            "serverId": server_id,
        });
        self.call("POST", "sessionserver/session/minecraft/join", &[], Some(body)).map(|_| ())
    }

    /// 服务器查这个人登记过没有，照 `hasJoinedServer`：账号服务器说不行也算没有。
    pub fn has_joined(&self, name: &str, server_id: &str, ip: Option<IpAddr>) -> Result<Option<GameProfile>, Error> {
        let ip = ip.map(|i| i.to_string());
        let mut query = vec![("username", name), ("serverId", server_id)];
        query.extend(ip.as_deref().map(|i| ("ip", i)));
        match self.call("GET", "sessionserver/session/minecraft/hasJoined", &query, None) {
            Ok(None) | Err(Error::Rejected { .. }) => Ok(None),
            Ok(Some(v)) => game_profile(&v).map(Some).ok_or_else(bad_json),
            Err(e) => Err(e),
        }
    }

    /// 查一个角色，带签名的属性。没有这个角色返回空。
    pub fn profile(&self, id: Uuid) -> Result<Option<GameProfile>, Error> {
        let path = format!("sessionserver/session/minecraft/profile/{}", unsigned(id));
        match self.call("GET", &path, &[("unsigned", "false")], None)? {
            None => Ok(None),
            Some(v) => game_profile(&v).map(Some).ok_or_else(bad_json),
        }
    }

    /// 按名字查 UUID。不存在的不在结果里，次序不定。
    pub fn profiles_by_name(&self, names: &[&str]) -> Result<Vec<ProfileName>, Error> {
        let mut found = Vec::new();
        for part in names.chunks(NAMES_PER_REQUEST) {
            let v = self.call("POST", "api/profiles/minecraft", &[], Some(json!(part)))?.ok_or_else(bad_json)?;
            for p in v.as_array().ok_or_else(bad_json)? {
                found.push(profile_name(p).ok_or_else(bad_json)?);
            }
        }
        Ok(found)
    }
}

fn tokens(access: &Secret, client: &Secret) -> Value {
    json!({ "accessToken": access.expose(), "clientToken": client.expose() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let root = |s: &str| Api::at_root(s).map(|a| a.root().to_owned());
        assert_eq!(root("skin.example.com").unwrap(), "https://skin.example.com/");
        assert_eq!(root(" http://127.0.0.1:80/api/yggdrasil ").unwrap(), "http://127.0.0.1/api/yggdrasil/");
        assert_eq!(root("https://a.b/x/?q=1#f").unwrap(), "https://a.b/x/");
        for bad in ["", "ftp://a.b", "https://"] {
            assert!(matches!(root(bad), Err(Error::Address(_))), "{bad}");
        }
        let insecure = |s: &str| Api::at_root(s).unwrap().is_insecure();
        assert!(insecure("http://a.b") && insecure("http://192.168.1.2"));
        assert!(!insecure("https://a.b") && !insecure("http://127.0.0.1:9") && !insecure("http://[::1]"));
    }

    #[test]
    fn uuids() {
        let id = Uuid(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
        assert_eq!(parse_uuid(&unsigned(id)), Some(id));
        assert_eq!(parse_uuid(&id.to_string()), Some(id));
        assert_eq!(unsigned(Uuid(1)).len(), 32);
        assert_eq!(parse_uuid("+123456789abcdef0123456789abcdef"), None);
    }
}
