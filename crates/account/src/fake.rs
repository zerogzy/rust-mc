//! 测试用的账号服务器：规范里的接口都有，数据在内存里，回环地址、随机端口，丢掉就关。
//!
//! 只为测试写：一条连接一个线程，只认自己的客户端会发的那种 HTTP。

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use getrandom::SysRng;
use protocol::{Property, Uuid};
use rsa::PrivateKey;
use rsa::pkcs8::{EncodePublicKey, LineEnding};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::api::{ProfileName, unsigned};
use crate::textures::SkinModel;

const ROOT: &str = "/api/yggdrasil/";

/// 一个角色。
#[derive(Clone, Debug)]
pub struct FakeProfile {
    pub id: Uuid,
    pub name: String,
    pub model: SkinModel,
    /// PNG 的内容，由这个服务器提供下载。
    pub skin: Option<Vec<u8>>,
    pub cape: Option<Vec<u8>>,
}

impl FakeProfile {
    pub fn new(id: Uuid, name: &str) -> FakeProfile {
        FakeProfile { id, name: name.into(), model: SkinModel::Wide, skin: None, cape: None }
    }

    pub fn name(&self) -> ProfileName {
        ProfileName { id: self.id, name: self.name.clone() }
    }
}

struct User {
    email: String,
    password: String,
    profiles: Vec<Uuid>,
}

#[derive(Clone)]
struct Token {
    client: String,
    user: usize,
    profile: Option<Uuid>,
}

#[derive(Default)]
struct Data {
    users: Vec<User>,
    profiles: Vec<FakeProfile>,
    tokens: HashMap<String, Token>,
    /// 暂时失效的访问令牌：只能拿去刷新或者吊销。
    stale: HashSet<String>,
    /// 收到的请求的路径，按次序。
    requests: Vec<String>,
    /// serverId → （角色，登记时的 IP）。
    joined: HashMap<String, (Uuid, String)>,
    /// 材质的 SHA-1 → 内容。
    textures: HashMap<String, Vec<u8>>,
    /// 查过的登记，按次序。
    asked: Vec<String>,
    join_ip: Option<String>,
    answer: Answer,
}

/// 怎么回接口的请求。
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Answer {
    #[default]
    Normal,
    /// 收了请求不回，直到换成别的或者服务器关掉。
    Hang,
    /// 不管问什么都原样回这些字节，然后断开。
    Raw(Vec<u8>),
}

struct Shared {
    data: Mutex<Data>,
    stop: AtomicBool,
    next: AtomicU64,
    addr: SocketAddr,
}

pub struct FakeServer {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// 整个进程用一个，生成一次要零点几秒。
fn key() -> &'static PrivateKey {
    static KEY: OnceLock<PrivateKey> = OnceLock::new();
    KEY.get_or_init(|| PrivateKey::new(&mut SysRng, 2048).expect("生成 RSA 密钥"))
}

impl FakeServer {
    pub fn start() -> FakeServer {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("绑回环地址");
        let addr = listener.local_addr().expect("刚绑好");
        let shared =
            Arc::new(Shared { data: Mutex::default(), stop: AtomicBool::new(false), next: AtomicU64::new(1), addr });
        let s = shared.clone();
        let thread = std::thread::spawn(move || {
            let mut open: Vec<JoinHandle<()>> = Vec::new();
            for c in listener.incoming() {
                if s.stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(c) = c else { continue };
                let s = s.clone();
                open.retain(|t| !t.is_finished());
                open.push(std::thread::spawn(move || s.serve(c)));
            }
            open.into_iter().for_each(|t| drop(t.join()));
        });
        FakeServer { shared, thread: Some(thread) }
    }

    /// 接口根地址。
    pub fn root(&self) -> String {
        format!("http://{}{ROOT}", self.shared.addr)
    }

    /// 账号站的首页：不是接口，响应头里写着接口在哪。
    pub fn homepage(&self) -> String {
        format!("http://{}/", self.shared.addr)
    }

    /// 加一个账号和它的角色。
    pub fn add_user(&self, email: &str, password: &str, profiles: Vec<FakeProfile>) {
        let mut d = self.shared.data.lock().unwrap();
        d.users.push(User {
            email: email.into(),
            password: password.into(),
            profiles: profiles.iter().map(|p| p.id).collect(),
        });
        for p in &profiles {
            for t in [&p.skin, &p.cape].into_iter().flatten() {
                d.textures.insert(hash(t), t.clone());
            }
        }
        d.profiles.extend(profiles);
    }

    pub fn rename(&self, id: Uuid, name: &str) {
        let mut d = self.shared.data.lock().unwrap();
        d.profiles.iter_mut().find(|p| p.id == id).expect("有这个角色").name = name.into();
    }

    /// 之后 `join` 记下的客户端 IP 换成这个，装作从别处来。空的照实记。
    pub fn set_join_ip(&self, ip: Option<&str>) {
        self.shared.data.lock().unwrap().join_ip = ip.map(str::to_owned);
    }

    pub fn set_answer(&self, answer: Answer) {
        self.shared.data.lock().unwrap().answer = answer;
    }

    /// 登记过的 serverId，不分次序。
    pub fn joined(&self) -> Vec<String> {
        self.shared.data.lock().unwrap().joined.keys().cloned().collect()
    }

    /// 被查过的 serverId，按次序。
    pub fn asked(&self) -> Vec<String> {
        self.shared.data.lock().unwrap().asked.clone()
    }

    /// 收到过的请求的路径（不带查询串），按次序。一收到就记，这时还没有处理。
    pub fn requests(&self) -> Vec<String> {
        self.shared.data.lock().unwrap().requests.clone()
    }

    /// 没吊销的令牌有几个，暂时失效的也算。
    pub fn token_count(&self) -> usize {
        self.shared.data.lock().unwrap().tokens.len()
    }

    /// 现有的令牌都变成规范里的「暂时失效」：不能验证、不能登记，还能刷新。
    pub fn expire_tokens(&self) {
        let d = &mut *self.shared.data.lock().unwrap();
        d.stale.extend(d.tokens.keys().cloned());
    }

    /// 签名公钥，PEM。
    pub fn public_key() -> String {
        key().to_public_key().to_public_key_pem(LineEnding::LF).expect("RSA 公钥能写成 PEM")
    }

    /// 签一个属性。
    pub fn sign(name: &str, value: &str) -> Property {
        let s = key().pkcs1v15_sign::<Sha1>(value.as_bytes()).expect("2048 位够签 SHA-1");
        Property { name: name.into(), value: value.into(), signature: Some(STANDARD.encode(s)) }
    }
}

impl Drop for FakeServer {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // 让 accept 醒过来
        let _ = TcpStream::connect(self.shared.addr);
        let r = self.thread.take().expect("只丢一次").join();
        if !std::thread::panicking() {
            r.expect("账号服务器的线程崩了");
        }
    }
}

fn hash(data: &[u8]) -> String {
    Sha1::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// 业务错误：状态码、`error`、`errorMessage`。
type Reply = Result<Option<Value>, (u16, &'static str, &'static str)>;

const BAD_TOKEN: (u16, &str, &str) = (403, "ForbiddenOperationException", "Invalid token.");
const BAD_PASSWORD: (u16, &str, &str) =
    (403, "ForbiddenOperationException", "Invalid credentials. Invalid username or password.");

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_request(r: &mut impl BufRead) -> Option<Request> {
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let mut words = line.split(' ');
    let (method, target) = (words.next()?.to_owned(), words.next()?.to_owned());
    let mut length = 0;
    loop {
        let mut h = String::new();
        r.read_line(&mut h).ok()?;
        let h = h.trim();
        if h.is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':')
            && k.eq_ignore_ascii_case("content-length")
        {
            length = v.trim().parse().ok()?;
        }
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).ok()?;
    let url = url::Url::parse(&format!("http://x{target}")).ok()?;
    let query = url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    Some(Request { method, path: url.path().to_owned(), query, body })
}

impl Shared {
    fn serve(&self, mut c: TcpStream) {
        let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
        let Ok(copy) = c.try_clone() else { return };
        let Some(q) = read_request(&mut BufReader::new(copy)) else { return };
        self.data.lock().unwrap().requests.push(q.path.clone());
        let ip = c.peer_addr().map(|a| a.ip().to_string()).unwrap_or_default();
        loop {
            let answer = self.data.lock().unwrap().answer.clone();
            match answer {
                Answer::Normal => break,
                Answer::Raw(bytes) => {
                    let _ = c.write_all(&bytes);
                    return;
                }
                Answer::Hang if self.stop.load(Ordering::SeqCst) => return,
                Answer::Hang => std::thread::sleep(Duration::from_millis(5)),
            }
        }
        let mut headers = String::new();
        let (status, kind, body) = if let Some(path) = q.path.strip_prefix(ROOT) {
            match self.api(&q, path, &ip) {
                Ok(Some(v)) => (200, "application/json; charset=utf-8", v.to_string().into_bytes()),
                Ok(None) => (204, "", Vec::new()),
                Err((status, error, message)) => {
                    let v = json!({ "error": error, "errorMessage": message });
                    (status, "application/json; charset=utf-8", v.to_string().into_bytes())
                }
            }
        } else if let Some(t) = q.path.strip_prefix("/textures/") {
            match self.data.lock().unwrap().textures.get(t) {
                Some(t) => (200, "image/png", t.clone()),
                None => (404, "text/plain", Vec::new()),
            }
        } else {
            headers = format!("X-Authlib-Injector-API-Location: {ROOT}\r\n");
            (200, "text/html", b"<html></html>".to_vec())
        };
        if !kind.is_empty() {
            headers += &format!("Content-Type: {kind}\r\nContent-Length: {}\r\n", body.len());
        }
        let _ = write!(c, "HTTP/1.1 {status} X\r\n{headers}Connection: close\r\n\r\n");
        let _ = c.write_all(&body);
    }

    fn fresh(&self, what: &str) -> String {
        format!("fake-{what}-{}", self.next.fetch_add(1, Ordering::Relaxed))
    }

    fn api(&self, q: &Request, path: &str, ip: &str) -> Reply {
        let body: Value = serde_json::from_slice(&q.body).unwrap_or_default();
        let field = |k: &str| body.get(k).and_then(Value::as_str);
        let d = &mut *self.data.lock().unwrap();
        // 令牌对不对；给了 clientToken 就一起查
        let check = |d: &Data| -> Result<Token, _> {
            let t = field("accessToken").and_then(|a| d.tokens.get(a)).ok_or(BAD_TOKEN)?;
            if field("clientToken").is_some_and(|c| c != t.client) { Err(BAD_TOKEN) } else { Ok(t.clone()) }
        };
        // 除了刷新，暂时失效的也不行
        let check_live = |d: &Data| match field("accessToken") {
            Some(a) if d.stale.contains(a) => Err(BAD_TOKEN),
            _ => check(d),
        };
        match (q.method.as_str(), path) {
            ("GET", "") => Ok(Some(json!({
                "meta": {
                    "serverName": "测试账号服务器",
                    "implementationName": "rmc-fake",
                    "implementationVersion": "1",
                    "links": { "homepage": "http://localhost/", "register": "http://localhost/register" },
                    "feature.non_email_login": true,
                },
                "skinDomains": ["127.0.0.1"],
                "signaturePublickey": FakeServer::public_key(),
            }))),
            ("POST", "authserver/authenticate") => {
                let name = field("username").unwrap_or_default();
                let by_name = d.profiles.iter().find(|p| p.name == name).map(|p| p.id);
                let user = d.users.iter().position(|u| u.email == name || by_name.is_some_and(|p| u.profiles.contains(&p)));
                let user = user.filter(|u| Some(d.users[*u].password.as_str()) == field("password")).ok_or(BAD_PASSWORD)?;
                let mine = &d.users[user].profiles;
                let profile = by_name.or_else(|| mine.first().copied().filter(|_| mine.len() == 1));
                let client = field("clientToken").map_or_else(|| self.fresh("client"), str::to_owned);
                Ok(Some(self.issue(d, Token { client, user, profile })))
            }
            ("POST", "authserver/refresh") => {
                let mut t = check(d)?;
                if let Some(id) = body.get("selectedProfile").and_then(|p| p.get("id")?.as_str()) {
                    if t.profile.is_some() {
                        let message = "Access token already has a profile assigned.";
                        return Err((400, "IllegalArgumentException", message));
                    }
                    let found = d.users[t.user].profiles.iter().find(|p| unsigned(**p) == id);
                    t.profile = Some(*found.ok_or((403, "ForbiddenOperationException", "Not your profile."))?);
                }
                d.tokens.remove(field("accessToken").expect("上面查过"));
                Ok(Some(self.issue(d, t)))
            }
            ("POST", "authserver/validate") => check_live(d).map(|_| None),
            ("POST", "authserver/invalidate") => {
                d.tokens.remove(field("accessToken").unwrap_or_default());
                Ok(None)
            }
            ("POST", "authserver/signout") => {
                let same = |u: &User| Some(u.email.as_str()) == field("username") && Some(u.password.as_str()) == field("password");
                let user = d.users.iter().position(same).ok_or(BAD_PASSWORD)?;
                d.tokens.retain(|_, t| t.user != user);
                Ok(None)
            }
            ("POST", "sessionserver/session/minecraft/join") => {
                let t = check_live(d)?;
                let id = t.profile.filter(|p| Some(unsigned(*p).as_str()) == field("selectedProfile")).ok_or(BAD_TOKEN)?;
                let ip = d.join_ip.clone().unwrap_or_else(|| ip.to_owned());
                d.joined.insert(field("serverId").unwrap_or_default().to_owned(), (id, ip));
                Ok(None)
            }
            ("GET", "sessionserver/session/minecraft/hasJoined") => {
                let get = |k: &str| q.query.get(k).cloned();
                let server = get("serverId").unwrap_or_default();
                d.asked.push(server.clone());
                let Some((id, ip)) = d.joined.get(&server) else { return Ok(None) };
                let p = d.profiles.iter().find(|p| p.id == *id).expect("登记时查过");
                let good = Some(&p.name) == get("username").as_ref() && get("ip").is_none_or(|i| i == *ip);
                Ok(good.then(|| self.full(p, true)))
            }
            ("POST", "api/profiles/minecraft") => {
                let names: Vec<_> = body.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                let found = d.profiles.iter().filter(|p| names.contains(&p.name.as_str())).map(short);
                Ok(Some(found.collect::<Vec<_>>().into()))
            }
            ("GET", _) if path.starts_with("sessionserver/session/minecraft/profile/") => {
                let id = path.rsplit('/').next().unwrap_or_default();
                let signed = q.query.get("unsigned").is_some_and(|u| u == "false");
                Ok(d.profiles.iter().find(|p| unsigned(p.id) == id).map(|p| self.full(p, signed)))
            }
            _ => Err((404, "Not Found", "没有这个接口")),
        }
    }

    /// 发一个令牌，返回登录和刷新共用的响应。
    fn issue(&self, d: &mut Data, t: Token) -> Value {
        let access = self.fresh("access");
        let find = |id: &Uuid| short(d.profiles.iter().find(|p| p.id == *id).expect("角色都登记过"));
        let mut v = json!({
            "accessToken": access,
            "clientToken": t.client,
            "availableProfiles": d.users[t.user].profiles.iter().map(find).collect::<Vec<_>>(),
        });
        if let Some(p) = &t.profile {
            v["selectedProfile"] = find(p);
        }
        d.tokens.insert(access, t);
        v
    }

    /// 带 `textures` 属性的档案。
    fn full(&self, p: &FakeProfile, signed: bool) -> Value {
        let url = |t: &Vec<u8>| format!("http://{}/textures/{}", self.addr, hash(t));
        let mut textures = json!({});
        if let Some(s) = &p.skin {
            textures["SKIN"] = json!({ "url": url(s) });
            if p.model == SkinModel::Slim {
                textures["SKIN"]["metadata"] = json!({ "model": "slim" });
            }
        }
        if let Some(c) = &p.cape {
            textures["CAPE"] = json!({ "url": url(c) });
        }
        let value = json!({ "timestamp": 0, "profileId": unsigned(p.id), "profileName": p.name, "textures": textures });
        let property = FakeServer::sign("textures", &STANDARD.encode(value.to_string()));
        let mut v = short(p);
        v["properties"] = json!([{ "name": "textures", "value": property.value }]);
        if signed {
            v["properties"][0]["signature"] = property.signature.into();
        }
        v
    }
}

fn short(p: &FakeProfile) -> Value {
    json!({ "id": unsigned(p.id), "name": p.name })
}
