//! 网页的会话、验证码和登录。照 blessing-skin 的 `AuthController`，会话怎么存见 account-web 的 design.md D2、D5。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::PoisonError;
use std::time::Duration;

use super::tokens::find_user;
use super::{Refusal, Site};
use crate::db::Data;
use crate::model::{Permission, SessionKey, User, WebSession};
use crate::secret;

/// 没勾"记住我"的会话多久没用算过期（blessing-skin 的 `SESSION_LIFETIME`，120 分钟）。
const IDLE: i64 = 2 * 3600;
/// 勾了"记住我"的，400 天：浏览器最多也只留这么久。
pub const KEEP: i64 = 400 * 24 * 3600;
/// 隔这么久才更新一次"上次用是什么时候"，不让每个请求都写盘。
const TOUCH: i64 = 300;
/// 没登录的会话最多记多少个。
const GUESTS_MAX: usize = 10_000;
/// 同一个地址登录错几次以后要验证码，和这个计数留多久。
const FAILS_BEFORE_CAPTCHA: u32 = 3;
const FAILS_KEEP: i64 = 3600;

/// 还没登录的访客，只在内存里。键是会话号的哈希。
#[derive(Default)]
pub struct Guests(HashMap<String, Guest>);

#[derive(Default)]
struct Guest {
    captcha: Option<String>,
    /// 登录以后回到哪。
    last_path: Option<String>,
    seen_at: i64,
}

/// 每个地址最近登录错了几次。
#[derive(Default)]
pub struct WebFails(HashMap<IpAddr, (u32, i64)>);

impl WebFails {
    fn count(&self, ip: IpAddr, now: i64) -> u32 {
        self.0.get(&ip).filter(|(_, at)| now - at < FAILS_KEEP).map_or(0, |(n, _)| *n)
    }

    fn add(&mut self, ip: IpAddr, now: i64) -> u32 {
        if self.0.len() >= GUESTS_MAX {
            self.0.retain(|_, (_, at)| now - *at < FAILS_KEEP);
            if self.0.len() >= GUESTS_MAX
                && let Some(oldest) = self.0.iter().min_by_key(|(_, (_, at))| *at).map(|(ip, _)| *ip)
            {
                self.0.remove(&oldest);
            }
        }
        let n = self.count(ip, now) + 1;
        self.0.insert(ip, (n, now));
        n
    }
}

/// 登录请求。
pub struct WebLogin<'a> {
    pub identification: &'a str,
    pub password: &'a str,
    pub keep: bool,
    pub captcha: Option<&'a str>,
    pub ip: IpAddr,
    /// 请求带来的会话号。
    pub session: &'a str,
}

/// 登录、注册以后的新会话。
pub struct Entered {
    pub session: String,
    pub keep: bool,
    pub last_path: Option<String>,
}

fn hash(session: &str) -> String {
    secret::sha256_hex(session.as_bytes())
}

fn expired(s: &WebSession, now: i64) -> bool {
    now - s.seen_at >= if s.keep { KEEP } else { IDLE }
}

/// 防跨站令牌，由会话号算出来，不用另外存。
pub fn csrf(session: &str) -> String {
    secret::sha256_hex(format!("csrf:{session}").as_bytes())
}

/// 退出一个用户的全部网页会话。
pub(crate) fn drop_sessions(d: &mut Data, uid: u64) {
    let ids: Vec<u64> = d.sessions.find(&SessionKey::Owner(uid)).map(|s| s.id).collect();
    for id in ids {
        d.sessions.remove(id);
    }
}

fn field(key: &'static str, attribute: &'static str) -> Refusal {
    Refusal::new(key).arg("attribute", attribute).status(422)
}

impl Site {
    fn guests<R>(&self, look: impl FnOnce(&mut Guests) -> R) -> R {
        look(&mut self.guests.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn web_fails<R>(&self, look: impl FnOnce(&mut WebFails) -> R) -> R {
        look(&mut self.web_fails.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// 会话号对应的登录用户；没登录、过期了是 `None`。
    pub fn session_user(&self, session: &str) -> Option<User> {
        let now = self.clock.now();
        let hash = hash(session);
        let (user, id, old) = self.db.read(|d| {
            let s = d.sessions.one(&SessionKey::Hash(hash)).filter(|s| !expired(s, now))?;
            Some((d.users.get(s.uid)?.clone(), s.id, now - s.seen_at >= TOUCH))
        })?;
        if old {
            // 写不进去也不影响这次访问
            let _ = self.db.write(|d| Ok(d.sessions.update(id, |s| s.seen_at = now)));
        }
        Some(user)
    }

    /// 是不是还认得的访客会话。
    pub fn is_guest(&self, session: &str) -> bool {
        let now = self.clock.now();
        self.guests(|g| match g.0.get_mut(&hash(session)) {
            Some(guest) if now - guest.seen_at < IDLE => {
                guest.seen_at = now;
                true
            }
            _ => false,
        })
    }

    /// 给没登录的访客发一个新会话号。
    pub fn new_guest(&self) -> String {
        let session = secret::new_token();
        let now = self.clock.now();
        self.guests(|g| {
            if g.0.len() >= GUESTS_MAX {
                g.0.retain(|_, guest| now - guest.seen_at < IDLE);
                if g.0.len() >= GUESTS_MAX
                    && let Some(oldest) = g.0.iter().min_by_key(|(_, guest)| guest.seen_at).map(|(k, _)| k.clone())
                {
                    g.0.remove(&oldest);
                }
            }
            g.0.insert(hash(&session), Guest { seen_at: now, ..Guest::default() });
        });
        session
    }

    /// 记住没登录时想去哪一页。
    pub fn remember_path(&self, session: &str, path: String) {
        self.guests(|g| {
            if let Some(guest) = g.0.get_mut(&hash(session)) {
                guest.last_path = Some(path);
            }
        });
    }

    /// 换一个验证码，返回答案，拿去画图。会话不认得时是 `None`。
    pub(crate) fn new_captcha(&self, session: &str) -> Option<String> {
        // 去掉长得像的：0 O、1 I L
        const LETTERS: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
        // 取余有一点偏，对验证码没有影响
        let answer: String = secret::random::<4>().iter().map(|b| LETTERS[*b as usize % LETTERS.len()] as char).collect();
        self.guests(|g| {
            g.0.get_mut(&hash(session))?.captcha = Some(answer.clone());
            Some(answer)
        })
    }

    /// 这个会话现在的验证码答案。给测试用，不接到网络接口上。
    pub fn captcha_answer(&self, session: &str) -> Option<String> {
        self.guests(|g| g.0.get(&hash(session))?.captcha.clone())
    }

    /// 核对验证码。图片验证码核对一次就作废，不管对不对。
    pub(super) fn check_captcha(&self, session: &str, given: Option<&str>) -> Result<(), Refusal> {
        let secret_key = self.option("recaptcha_secretkey");
        let answer = self.guests(|g| g.0.get_mut(&hash(session)).and_then(|guest| guest.captcha.take()));
        let given = given.map(str::trim).filter(|g| !g.is_empty()).ok_or_else(|| field("validation.required", "captcha"))?;
        if !secret_key.is_empty() {
            return if self.recaptcha(&secret_key, given) { Ok(()) } else { Err(field("validation.recaptcha", "captcha")) };
        }
        match answer {
            Some(answer) if answer.eq_ignore_ascii_case(given) => Ok(()),
            _ => Err(field("validation.captcha", "captcha")),
        }
    }

    /// 向 reCAPTCHA 核对。连不上、回的看不懂都算没通过。
    fn recaptcha(&self, secret_key: &str, response: &str) -> bool {
        let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(10)).redirects(0).build();
        let answer = agent.post(&self.recaptcha_url).send_form(&[("secret", secret_key), ("response", response)]);
        let text = match answer.map(|r| r.into_string()) {
            Ok(Ok(text)) => text,
            Ok(Err(e)) => {
                eprintln!("reCAPTCHA 的回应读不出来：{e}");
                return false;
            }
            // 错误里带着网址，不带私钥
            Err(e) => {
                eprintln!("连不上 reCAPTCHA：{e}");
                return false;
            }
        };
        serde_json::from_str::<serde_json::Value>(&text).is_ok_and(|v| v["success"] == true)
    }

    /// 登录页要不要带验证码。
    pub fn needs_captcha(&self, ip: IpAddr) -> bool {
        let now = self.clock.now();
        self.web_fails(|f| f.count(ip, now)) > FAILS_BEFORE_CAPTCHA
    }

    /// 网页登录。密码不对时一起给出这个地址错了几次。
    pub fn web_login(&self, login: &WebLogin) -> Result<Entered, (Refusal, Option<u32>)> {
        let plain = |why: Refusal| (why, None);
        if self.needs_captcha(login.ip) {
            self.check_captcha(login.session, login.captcha).map_err(plain)?;
        }
        let user = self.db.read(|d| find_user(d, login.identification).map(|(u, _)| u.clone()));
        let good = secret::verify_password(login.password, user.as_ref().map(|u| u.password.as_str()));
        let now = self.clock.now();
        // 没有这个用户也算一次，不然能不受限制地试哪些名字注册过
        let wrong = || self.web_fails(|f| f.add(login.ip, now));
        let Some(user) = user else {
            wrong();
            return Err(plain(Refusal::new("auth.validation.user").code(2)));
        };
        if !good {
            return Err((Refusal::new("auth.validation.password"), Some(wrong())));
        }
        self.web_fails(|f| f.0.remove(&login.ip));
        self.enter(&user, login.keep, login.session).map_err(plain)
    }

    /// 网页注册，成功后直接登录。
    pub fn web_register(&self, new: super::NewUser, captcha: Option<&str>, session: &str) -> Result<Entered, Refusal> {
        self.check_captcha(session, captcha)?;
        let uid = self.register(new).map_err(|mut why| {
            let Some((_, field)) = why.args.iter_mut().find(|(n, v)| *n == "attribute" && v == "name") else { return why };
            // 角色名被占用在注册页上不算字段错误，照 AuthController::handleRegister
            if why.key == "validation.unique" {
                return Refusal::new("user.player.add.repeated");
            }
            *field = "player_name".into();
            why
        })?;
        let user = self.db.read(|d| d.users.get(uid).cloned());
        let user = user.ok_or_else(|| Refusal::new("admin.users.operations.non-existent"))?;
        self.enter(&user, false, session)
    }

    /// 给用户开一个新会话，原来的会话作废。
    fn enter(&self, user: &User, keep: bool, old: &str) -> Result<Entered, Refusal> {
        let session = secret::new_token();
        let now = self.clock.now();
        self.db.write(|d| {
            // 核对密码时没拿着锁，这期间可能删了号、改了密码
            if d.users.get(user.id).is_none_or(|u| u.password != user.password) {
                return Err(Refusal::new("auth.validation.password"));
            }
            let stale: Vec<u64> = d.sessions.iter().filter(|s| expired(s, now)).map(|s| s.id).collect();
            for id in stale {
                d.sessions.remove(id);
            }
            if let Some(id) = d.sessions.one(&SessionKey::Hash(hash(old))).map(|s| s.id) {
                d.sessions.remove(id);
            }
            d.sessions.insert(WebSession { id: 0, hash: hash(&session), uid: user.id, keep, seen_at: now });
            Ok(())
        })?;
        let last_path = self.guests(|g| g.0.remove(&hash(old))).and_then(|guest| guest.last_path);
        Ok(Entered { session, keep, last_path })
    }

    pub fn web_logout(&self, session: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            if let Some(id) = d.sessions.one(&SessionKey::Hash(hash(session))).map(|s| s.id) {
                d.sessions.remove(id);
            }
            Ok(())
        })
    }

    /// 有没有超级管理员，有就是装过了。
    pub fn is_installed(&self) -> bool {
        self.db.read(|d| d.users.iter().any(|u| u.permission == Permission::SuperAdmin))
    }

    /// 安装：建超级管理员、起站名。只能做一次。
    pub fn install(&self, admin: super::NewUser, site_name: &str, code: &str) -> Result<u64, Refusal> {
        if self.is_installed() {
            return Err(Refusal::new("setup.locked.title").status(403));
        }
        if code.trim() != self.setup_code {
            return Err(field("validation.in", "setup_code"));
        }
        if site_name.trim().is_empty() {
            return Err(field("validation.required", "site_name"));
        }
        super::users::check_password(admin.password)?;
        let password = secret::hash_password(admin.password);
        let now = self.clock.now();
        self.db.write(|d| {
            // 两个人同时提交时只算先到的
            if d.users.iter().any(|u| u.permission == Permission::SuperAdmin) {
                return Err(Refusal::new("setup.locked.title").status(403));
            }
            super::users::check_email(d, admin.email, 0)?;
            d.set_opt("site_name", site_name)?;
            Ok(d.users.insert(User {
                uuid: secret::uuid_v4(),
                email: admin.email.into(),
                nickname: admin.nickname.into(),
                password,
                score: d.opt_int("user_initial_score"),
                permission: Permission::SuperAdmin,
                ip: admin.ip.map(|ip| ip.to_canonical().to_string()).unwrap_or_default(),
                verified: true,
                register_at: now,
                last_sign_at: now - 24 * 3600,
                ..User::default()
            }))
        })
    }

    /// 没装过时的安装码，装过是 `None`。每次启动换一个。
    pub fn setup_code(&self) -> Option<String> {
        (!self.is_installed()).then(|| self.setup_code.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::NewUser;
    use crate::site::testing::site;

    const IP: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

    fn login<'a>(password: &'a str, keep: bool, session: &'a str) -> WebLogin<'a> {
        WebLogin { identification: "a@x.com", password, keep, captcha: None, ip: IP, session }
    }

    #[test]
    fn sessions_expire() {
        let site = site();
        site.register(NewUser { email: "a@x.com", password: "password1", nickname: "n", player: None, ip: None }).unwrap();
        for (keep, life) in [(false, IDLE), (true, KEEP)] {
            let entered = site.web_login(&login("password1", keep, "")).unwrap_or_else(|(e, _)| panic!("{e}"));
            site.clock.advance(life - 1);
            assert!(site.session_user(&entered.session).is_some());
            // 刚用过，从头算
            site.clock.advance(life - 1);
            assert!(site.session_user(&entered.session).is_some());
            site.clock.advance(life);
            assert!(site.session_user(&entered.session).is_none());
        }
        // 过期的在下次登录时清掉
        assert!(site.web_login(&login("password1", false, "")).is_ok());
        assert_eq!(site.db.read(|d| d.sessions.len()), 1);
    }

    #[test]
    fn captcha_is_gone_after_a_wrong_answer() {
        let site = site();
        let guest = site.new_guest();
        let answer = site.new_captcha(&guest).unwrap();
        assert!(site.check_captcha(&guest, Some("????")).is_err());
        assert!(site.check_captcha(&guest, Some(&answer)).is_err());
        let answer = site.new_captcha(&guest).unwrap().to_lowercase();
        assert!(site.check_captcha(&guest, Some(&answer)).is_ok());
        assert!(site.new_captcha("不认得的").is_none());
    }

    #[test]
    fn guests_do_not_grow_forever() {
        let site = site();
        let first = site.new_guest();
        site.clock.advance(1);
        for _ in 0..GUESTS_MAX {
            site.new_guest();
        }
        assert_eq!(site.guests(|g| g.0.len()), GUESTS_MAX);
        assert!(!site.is_guest(&first));
    }
}
