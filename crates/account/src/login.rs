//! 客户端的登录：状态、存盘、后台的请求（account-client 的 design.md D1）。
//!
//! 界面每帧调 [`Login::poll`]，其余函数马上返回，网络都在别的线程上。丢掉一件没做完的事，它的结果就没有人收。

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use protocol::{GameProfile, Property};
use serde_json::{Value, json};

use crate::api::{Api, Error, Meta, ProfileName, Session};
use crate::secret::Secret;
use crate::server::Joiner;
use crate::textures::{PublicKey, Textures};

/// 找到的账号服务器。
pub type Server = Arc<(Api, Meta)>;

/// 停在没登录的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Failed(Error),
    /// 账号一个角色也没有，要先去账号站建。
    NoProfiles,
    /// 存着的令牌不能用了。
    Expired,
    /// 登录成了，但是文件写不了，下次还要再登录。
    NotSaved(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Failed(e) => e.fmt(f),
            Problem::NoProfiles => f.write_str("这个账号还没有角色，先去账号站建一个"),
            Problem::Expired => f.write_str("登录过期了，请重新登录"),
            Problem::NotSaved(e) => write!(f, "登录信息存不了盘，下次要重新登录：{e}"),
        }
    }
}

/// 现在到哪一步。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    SignedOut,
    /// 在等账号服务器。
    Busy,
    /// 账号有几个角色，等着 [`Login::choose`]。
    Choosing(Vec<ProfileName>),
    SignedIn,
}

/// 登录好的账号。
#[derive(Clone, Debug)]
pub struct Account {
    root: String,
    pub server_name: String,
    pub username: String,
    access: Secret,
    client: Secret,
    /// 选中的角色。刚启动、还没连上账号服务器时，属性是上次存的。
    pub profile: GameProfile,
}

impl Account {
    /// 账号服务器的接口根地址。
    pub fn root(&self) -> &str {
        &self.root
    }
}

enum Phase {
    Idle,
    /// 登录，或者选了角色在换令牌。
    Busy(Receiver<Result<(Server, Session, GameProfile), Problem>>),
    Choosing { server: Server, session: Session },
}

/// 启动时的检查：新的令牌（没换就是空的）和带属性的档案。
struct Checked {
    server: Server,
    session: Option<Session>,
    profile: Option<GameProfile>,
}

pub struct Login {
    path: PathBuf,
    /// 上次填的地址和登录名，登录页拿来预先填上。
    pub address: String,
    pub username: String,
    account: Option<Account>,
    server: Option<Server>,
    phase: Phase,
    check: Option<Receiver<Result<Checked, Error>>>,
    pub problem: Option<Problem>,
}

/// 在后台做。结果当面交：收的一头丢掉了就交给 `unwanted`，不会留在通道里没人管。
fn spawn<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static, unwanted: impl FnOnce(T) + Send + 'static) -> Receiver<T> {
    let (tx, rx) = sync_channel(0);
    let _ = std::thread::Builder::new().name("account".into()).spawn(move || {
        if let Err(e) = tx.send(f()) {
            unwanted(e.0);
        }
    });
    rx
}

/// 登录好的角色的档案。查不到时用 `known` 里的属性，是上次存的。
fn full_profile(api: &Api, p: &ProfileName, known: Vec<Property>) -> GameProfile {
    let bare = |properties| GameProfile { id: p.id, name: p.name.clone(), properties };
    match api.profile(p.id) {
        Ok(Some(f)) if f.id == p.id => f,
        Ok(_) => bare(Vec::new()),
        Err(_) => bare(known),
    }
}

fn revoke(api: &Api, access: &Secret, client: &Secret) {
    if let Err(e) = api.invalidate(access, client) {
        eprintln!("账号服务器上的令牌没能吊销：{e}");
    }
}

impl Login {
    /// 读存着的登录。有的话马上当成已登录，同时在后台检查令牌。
    pub fn load(path: PathBuf) -> Login {
        let saved = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).unwrap_or_default();
        let text = |k: &str| saved.get(k).and_then(Value::as_str).map(str::to_owned);
        // 皮肤的属性和核对它要的东西也存着：账号服务器关着时照样看得见自己的皮肤
        let server = || {
            let domains = saved.get("skinDomains")?.as_array()?;
            let meta = Meta {
                server_name: text("serverName"),
                skin_domains: domains.iter().map(|d| d.as_str().map(str::to_owned)).collect::<Option<_>>()?,
                public_key: text("skinKey").and_then(|k| PublicKey::from_base64(&k)),
                ..Meta::default()
            };
            Some(Arc::new((Api::at_root(&text("server")?).ok()?, meta)))
        };
        let account = || {
            let p = saved.get("profile")?;
            let of = |k: &str| p.get(k).and_then(Value::as_str).map(str::to_owned);
            let textures = of("textures").map(|value| Property { name: "textures".into(), value, signature: of("signature") });
            Some(Account {
                root: text("server")?,
                server_name: text("serverName")?,
                username: text("username")?,
                access: Secret::new(text("accessToken")?),
                client: Secret::new(text("clientToken")?),
                profile: GameProfile {
                    // 启动器写的可能不带连字符
                    id: crate::api::parse_uuid(p.get("id")?.as_str()?)?,
                    name: p.get("name")?.as_str().filter(|n| protocol::is_valid_player_name(n))?.to_owned(),
                    properties: textures.into_iter().collect(),
                },
            })
        };
        let (account, server) = account().zip(server()).unzip();
        let mut login = Login {
            path,
            address: text("address").unwrap_or_default(),
            username: text("username").unwrap_or_default(),
            account,
            server,
            phase: Phase::Idle,
            check: None,
            problem: None,
        };
        login.start_check();
        login
    }

    fn start_check(&mut self) {
        let Some(a) = self.account.clone() else { return };
        let check = move || {
            let server = Arc::new(Api::discover(&a.root)?);
            let api = &server.0;
            let session = match api.validate(&a.access, &a.client)? {
                true => None,
                false => Some(api.refresh(&a.access, &a.client, None)?),
            };
            let name = match &session {
                Some(s) => s.selected.clone(),
                None => Some(ProfileName { id: a.profile.id, name: a.profile.name.clone() }),
            };
            Ok(Checked { profile: name.map(|n| full_profile(api, &n, if n.id == a.profile.id { a.profile.properties } else { Vec::new() })), session, server })
        };
        self.check = Some(spawn(check, |r| {
            if let Ok(Checked { server, session: Some(s), .. }) = r {
                revoke(&server.0, &s.access_token, &s.client_token);
            }
        }));
    }

    pub fn status(&self) -> Status {
        match &self.phase {
            Phase::Busy(_) => Status::Busy,
            Phase::Choosing { session, .. } => Status::Choosing(session.available.clone()),
            Phase::Idle if self.account.is_some() => Status::SignedIn,
            Phase::Idle => Status::SignedOut,
        }
    }

    pub fn account(&self) -> Option<&Account> {
        self.account.as_ref()
    }

    /// 账号服务器的接口和介绍；没登录时没有。启动以后还没连上时是上次存的，没有主页。
    pub fn server(&self) -> Option<&Server> {
        self.server.as_ref()
    }

    /// 进服务器时用它去登记。
    pub fn joiner(&self) -> Option<Joiner> {
        let a = self.account.as_ref()?;
        let api = self.server.as_ref()?.0.clone();
        Some(Joiner { api, access_token: a.access.clone(), profile: a.profile.id })
    }

    /// 用邮箱和密码登录。原来登录着的账号，成了以后才换掉。
    pub fn sign_in(&mut self, address: &str, username: &str, password: Secret) {
        self.cancel();
        self.problem = None;
        (self.address, self.username) = (address.trim().to_owned(), username.trim().to_owned());
        let (address, username) = (self.address.clone(), self.username.clone());
        let work = move || {
            let server = Arc::new(Api::discover(&address).map_err(Problem::Failed)?);
            let session = server.0.authenticate(&username, &password, None).map_err(Problem::Failed)?;
            if session.selected.is_none() && session.available.is_empty() {
                revoke(&server.0, &session.access_token, &session.client_token);
                return Err(Problem::NoProfiles);
            }
            let profile = session.selected.as_ref().map(|p| full_profile(&server.0, p, Vec::new())).unwrap_or_default();
            Ok((server, session, profile))
        };
        self.phase = Phase::Busy(spawn(work, Login::drop_session));
    }

    /// 选第几个角色（[`Status::Choosing`] 里的次序）。
    pub fn choose(&mut self, i: usize) {
        let Phase::Choosing { server, session } = &self.phase else { return };
        let Some(p) = session.available.get(i).cloned() else { return };
        let (server, session) = (server.clone(), session.clone());
        let work = move || {
            let new = server.0.refresh(&session.access_token, &session.client_token, Some(&p)).map_err(Problem::Failed)?;
            let profile = full_profile(&server.0, new.selected.as_ref().unwrap_or(&p), Vec::new());
            Ok((server, Session { selected: Some(p), ..new }, profile))
        };
        self.phase = Phase::Busy(spawn(work, Login::drop_session));
    }

    /// 没人要的登录：令牌吊销掉。
    fn drop_session(r: Result<(Server, Session, GameProfile), Problem>) {
        if let Ok((server, s, _)) = r {
            revoke(&server.0, &s.access_token, &s.client_token);
        }
    }

    /// 不登录了。已经登录着的账号不动。
    pub fn cancel(&mut self) {
        if let Phase::Choosing { server, session } = std::mem::replace(&mut self.phase, Phase::Idle) {
            spawn(move || revoke(&server.0, &session.access_token, &session.client_token), |()| ());
        }
    }

    /// 退出登录。本地马上清掉，吊销令牌在后台做，不成也不管。
    pub fn sign_out(&mut self) {
        self.cancel();
        (self.check, self.problem) = (None, None);
        (self.address, self.username) = Default::default();
        if let (Some(a), Some(at)) = (self.account.take(), self.server.take()) {
            spawn(move || revoke(&at.0, &a.access, &a.client), |()| ());
        }
        if let Err(e) = std::fs::remove_file(&self.path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            self.problem = Some(Problem::NotSaved(e.to_string()));
        }
    }

    /// 收后台的结果，返回状态变了没有。
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Phase::Busy(rx) = &self.phase {
            let r = match rx.try_recv() {
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Err(Problem::Failed(Error::Unavailable("登录的线程没有给结果".into()))))
                }
                Ok(r) => Some(r),
            };
            if let Some(r) = r {
                changed = true;
                self.phase = Phase::Idle;
                match r {
                    Ok((server, session, _)) if session.selected.is_none() => {
                        self.phase = Phase::Choosing { server, session };
                    }
                    Ok((server, session, profile)) => self.signed_in(server, session, profile),
                    Err(p) => self.problem = Some(p),
                }
            }
        }
        if let Some(r) = self.check.as_ref().and_then(|c| c.try_recv().ok()) {
            changed = true;
            self.check = None;
            self.checked(r);
        }
        changed
    }

    fn signed_in(&mut self, server: Server, s: Session, profile: GameProfile) {
        if let (Some(old), Some(at)) = (self.account.take(), self.server.take()) {
            spawn(move || revoke(&at.0, &old.access, &old.client), |()| ());
        }
        self.check = None;
        self.account = Some(Account {
            root: server.0.root().to_owned(),
            server_name: server.1.server_name.clone().unwrap_or_default(),
            username: self.username.clone(),
            access: s.access_token,
            client: s.client_token,
            profile,
        });
        self.server = Some(server);
        self.save();
    }

    fn checked(&mut self, r: Result<Checked, Error>) {
        let Some(a) = &mut self.account else { return };
        match r {
            Ok(Checked { server, session, profile: Some(profile) }) => {
                if let Some(s) = session {
                    (a.access, a.client) = (s.access_token, s.client_token);
                }
                a.server_name = server.1.server_name.clone().unwrap_or_default();
                a.profile = profile;
                self.server = Some(server);
                self.save();
            }
            // 刷新以后没有角色了：在账号站删掉了
            Ok(Checked { profile: None, .. }) | Err(Error::Rejected { .. }) => {
                (self.account, self.server) = (None, None);
                self.problem = Some(Problem::Expired);
                self.save();
            }
            // 连不上：照旧当已登录，令牌留着
            Err(e) => eprintln!("启动时没能检查账号：{e}"),
        }
    }

    /// 写临时文件再改名，写到一半断电也不会留下半个文件。
    fn save(&mut self) {
        let mut v = json!({ "address": self.address, "username": self.username });
        if let (Some(a), Some(s)) = (&self.account, &self.server) {
            v["skinDomains"] = s.1.skin_domains.as_slice().into();
            v["skinKey"] = s.1.public_key.as_ref().map(PublicKey::to_base64).into();
            v["server"] = a.root.as_str().into();
            v["serverName"] = a.server_name.as_str().into();
            v["username"] = a.username.as_str().into();
            v["accessToken"] = a.access.expose().into();
            v["clientToken"] = a.client.expose().into();
            v["profile"] = json!({ "id": a.profile.id.to_string(), "name": a.profile.name });
            if let Some(t) = Textures::packed(&a.profile) {
                v["profile"]["textures"] = t.value.as_str().into();
                v["profile"]["signature"] = t.signature.clone().into();
            }
        }
        let new = self.path.with_extension("json.tmp");
        let write = || -> std::io::Result<()> {
            if let Some(d) = self.path.parent() {
                std::fs::create_dir_all(d)?;
            }
            std::fs::write(&new, format!("{v:#}"))?;
            std::fs::rename(&new, &self.path)
        };
        if let Err(e) = write() {
            self.problem = Some(Problem::NotSaved(e.to_string()));
        }
    }
}
