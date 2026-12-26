//! Yggdrasil 的登录和令牌。照《Yggdrasil 服务端技术规范》「用户部分」和插件的 `AuthController`；
//! 和插件不一样的地方见 design.md D4、D5、D10。

use std::collections::HashMap;
use std::sync::PoisonError;

use super::{Refusal, Site};
use crate::db::Data;
use crate::model::{Player, PlayerKey, Token, TokenKey, User, UserKey, fold};
use crate::secret;

/// Yggdrasil 接口的错误。
#[derive(Clone, Debug)]
pub struct YggError {
    pub status: u16,
    pub error: &'static str,
    pub message: Message,
}

/// 规范写死了原文的，或者要翻译的。
#[derive(Clone, Debug)]
pub enum Message {
    Fixed(&'static str),
    Refused(Refusal),
}

impl YggError {
    fn fixed(status: u16, error: &'static str, message: &'static str) -> YggError {
        YggError { status, error, message: Message::Fixed(message) }
    }

    pub fn invalid_token() -> YggError {
        YggError::fixed(403, "ForbiddenOperationException", "Invalid token.")
    }

    pub fn invalid_credentials() -> YggError {
        YggError::fixed(403, "ForbiddenOperationException", "Invalid credentials. Invalid username or password.")
    }

    pub fn has_profile() -> YggError {
        YggError::fixed(400, "IllegalArgumentException", "Access token already has a profile assigned.")
    }

    pub fn forbidden(why: Refusal) -> YggError {
        YggError { status: 403, error: "ForbiddenOperationException", message: Message::Refused(why) }
    }

    pub fn illegal(why: Refusal) -> YggError {
        YggError { status: 400, error: "IllegalArgumentException", message: Message::Refused(why) }
    }

    pub fn not_found(why: Refusal) -> YggError {
        YggError { status: 404, error: "NotFoundException", message: Message::Refused(why) }
    }

    pub fn unauthorized() -> YggError {
        let why = Refusal::new("yggdrasil.exceptions.token.bearer");
        YggError { status: 401, error: "UnauthorizedException", message: Message::Refused(why) }
    }

    pub fn banned() -> YggError {
        YggError::forbidden(Refusal::new("yggdrasil.exceptions.user.banned"))
    }

    pub fn message(&self, locale: &str) -> String {
        match &self.message {
            Message::Fixed(text) => (*text).into(),
            Message::Refused(why) => why.message(locale),
        }
    }
}

/// 写盘失败这类内部错误。业务上的拒绝要在调用的地方换成对应的 [`YggError`]。
impl From<Refusal> for YggError {
    fn from(why: Refusal) -> YggError {
        if why.status >= 500 {
            YggError { status: why.status, error: "Internal Server Error", message: Message::Refused(why) }
        } else {
            YggError::forbidden(why)
        }
    }
}

/// 登录、刷新成功后给出去的。
#[derive(Debug)]
pub struct Login {
    pub access_token: String,
    pub client_token: String,
    pub available: Vec<Player>,
    pub selected: Option<Player>,
    pub user: User,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TokenState {
    Valid,
    /// 只能拿来刷新。
    Stale,
}

/// 连续输错密码的记录。键是用户编号，没有这个用户的用名字。
#[derive(Default)]
pub struct Fails(HashMap<String, Fail>);

struct Fail {
    count: i64,
    last: i64,
}

/// 隔这么久没再输错就从头数。
const FAIL_WINDOW: i64 = 300;
const FAILS_MAX: usize = 10_000;

impl Fails {
    fn locked(&self, key: &str, now: i64, limit: i64, lock: i64) -> bool {
        self.0.get(key).is_some_and(|f| f.count >= limit && now - f.last < lock)
    }

    fn add(&mut self, key: &str, now: i64, limit: i64, lock: i64) {
        // 随便编名字来试也不能把内存占满：满了先清过期的，还满就丢掉最早的
        if self.0.len() >= FAILS_MAX && !self.0.contains_key(key) {
            self.0.retain(|_, f| now - f.last < FAIL_WINDOW.max(lock));
            if self.0.len() >= FAILS_MAX
                && let Some(oldest) = self.0.iter().min_by_key(|(_, f)| f.last).map(|(k, _)| k.clone())
            {
                self.0.remove(&oldest);
            }
        }
        let fail = self.0.entry(key.into()).or_insert(Fail { count: 0, last: now });
        // 锁过一轮的也从头数
        if now - fail.last >= FAIL_WINDOW || fail.count >= limit && now - fail.last >= lock {
            fail.count = 0;
        }
        fail.count += 1;
        fail.last = now;
    }
}

/// 按邮箱或角色名找用户；用角色名时连角色一起给。
pub(crate) fn find_user<'a>(d: &'a Data, name: &str) -> Option<(&'a User, Option<&'a Player>)> {
    if name.contains('@') {
        return d.users.one(&UserKey::Email(fold(name))).map(|u| (u, None));
    }
    let player = d.players.one(&PlayerKey::Name(fold(name)))?;
    Some((d.users.get(player.uid)?, Some(player)))
}

impl Site {
    /// 查用户名和密码，带限速。返回用户和登录用的角色编号（没用角色名登录是 0）。
    pub(crate) fn check_credentials(&self, name: &str, password: &str) -> Result<(User, u64), YggError> {
        let (found, limit, lock) = self.db.read(|d| {
            let found = find_user(d, name).map(|(u, p)| (u.clone(), p.map_or(0, |p| p.id)));
            (found, d.opt_int("ygg_login_fails"), d.opt_int("ygg_login_lock"))
        });
        let key = found.as_ref().map_or_else(|| format!("?{}", fold(name)), |(u, _)| u.id.to_string());
        let now = self.clock.now();
        let fails = || self.fails.lock().unwrap_or_else(PoisonError::into_inner);
        if fails().locked(&key, now, limit, lock) {
            return Err(YggError::invalid_credentials());
        }
        if !secret::verify_password(password, found.as_ref().map(|(u, _)| u.password.as_str())) {
            fails().add(&key, now, limit, lock);
            return Err(YggError::invalid_credentials());
        }
        fails().0.remove(&key);
        found.ok_or_else(YggError::invalid_credentials)
    }

    pub fn authenticate(&self, name: &str, password: &str, client_token: Option<&str>) -> Result<Login, YggError> {
        let (user, by_player) = self.check_credentials(name, password)?;
        if user.is_banned() {
            return Err(YggError::banned());
        }
        let client_token = client_token.map_or_else(secret::uuid_v4, str::to_owned);
        let now = self.clock.now();
        self.db.write(|d| {
            // 算密码的时候没拿着锁，这期间用户可能被删了、改了密码
            let user = d.users.get(user.id).filter(|u| u.password == user.password).cloned();
            let Some(user) = user else { return Ok(Err(YggError::invalid_credentials())) };
            let available = players_of(d, user.id);
            let selected = match available.as_slice() {
                [only] => Some(only.clone()),
                all => all.iter().find(|p| p.id == by_player).cloned(),
            };
            let access_token = issue(d, &user, &client_token, selected.as_ref(), now);
            Ok(Ok(Login { access_token, client_token, available, selected, user }))
        })?
    }

    /// `select` 是要选的角色的 UUID。
    pub fn refresh(&self, access: &str, client: Option<&str>, select: Option<&str>) -> Result<Login, YggError> {
        let now = self.clock.now();
        self.db.write(|d| Ok(refresh(d, access, client, select, now)))?
    }

    /// 令牌能不能用。
    pub fn validate(&self, access: &str, client: Option<&str>) -> Result<(), YggError> {
        self.db.read(|d| valid_token(d, access, self.clock.now()).and_then(|t| check_client(t, client)))
    }

    pub fn invalidate(&self, access: &str) -> Result<(), YggError> {
        self.db.write(|d| {
            if let Some(id) = d.tokens.one(&TokenKey::Hash(secret::sha256_hex(access.as_bytes()))).map(|t| t.id) {
                d.tokens.remove(id);
            }
            Ok(())
        })?;
        Ok(())
    }

    /// 吊销这个用户的全部令牌，返回用户编号。
    pub fn signout(&self, name: &str, password: &str) -> Result<u64, YggError> {
        let (user, _) = self.check_credentials(name, password)?;
        self.db.write(|d| {
            super::users::revoke_tokens(d, user.id);
            Ok(())
        })?;
        Ok(user.id)
    }
}

pub(crate) fn players_of(d: &Data, uid: u64) -> Vec<Player> {
    d.players.find(&PlayerKey::Owner(uid)).cloned().collect()
}

/// 颁发一个令牌，返回原文。超了上限就吊销最旧的，顺便清掉过期的。
fn issue(d: &mut Data, user: &User, client: &str, player: Option<&Player>, now: i64) -> String {
    let limit = d.opt_int("ygg_tokens_limit") as usize;
    let dead = d.opt_int("ygg_token_expire_2");
    let (expired, mut live): (Vec<Token>, Vec<Token>) =
        d.tokens.find(&TokenKey::Owner(user.id)).cloned().partition(|t| now - t.issued_at >= dead);
    live.sort_by_key(|t| (t.issued_at, t.id));
    let extra = (live.len() + 1).saturating_sub(limit);
    for token in expired.iter().chain(&live[..extra]) {
        d.tokens.remove(token.id);
    }
    let access = secret::new_token();
    d.tokens.insert(Token {
        id: 0,
        hash: secret::sha256_hex(access.as_bytes()),
        client_token: client.into(),
        uid: user.id,
        player: player.map_or(0, |p| p.id),
        issued_at: now,
        stale: false,
    });
    access
}

/// 找到没过期的令牌和它现在的状态。
fn find_token<'a>(d: &'a Data, access: &str, now: i64) -> Option<(&'a Token, TokenState)> {
    let token = d.tokens.one(&TokenKey::Hash(secret::sha256_hex(access.as_bytes())))?;
    let age = now - token.issued_at;
    if age >= d.opt_int("ygg_token_expire_2") {
        return None;
    }
    let stale = token.stale || age >= d.opt_int("ygg_token_expire_1");
    Some((token, if stale { TokenState::Stale } else { TokenState::Valid }))
}

/// 能拿来做事的令牌：没过期、没暂时失效、主人没被封。
pub(crate) fn valid_token<'a>(d: &'a Data, access: &str, now: i64) -> Result<&'a Token, YggError> {
    match find_token(d, access, now) {
        Some((token, TokenState::Valid)) => match d.users.get(token.uid) {
            Some(user) if user.is_banned() => Err(YggError::banned()),
            Some(_) => Ok(token),
            None => Err(YggError::invalid_token()),
        },
        _ => Err(YggError::invalid_token()),
    }
}

fn check_client(token: &Token, client: Option<&str>) -> Result<(), YggError> {
    if client.is_some_and(|c| c != token.client_token) { Err(YggError::invalid_token()) } else { Ok(()) }
}

fn refresh(d: &mut Data, access: &str, client: Option<&str>, select: Option<&str>, now: i64) -> Result<Login, YggError> {
    let (token, _) = find_token(d, access, now).ok_or_else(YggError::invalid_token)?;
    check_client(token, client)?;
    let token = token.clone();
    let user = d.users.get(token.uid).cloned().ok_or_else(YggError::invalid_token)?;
    if user.is_banned() {
        return Err(YggError::banned());
    }
    let available = players_of(d, user.id);
    // 绑定的角色被删了的，当没绑
    let bound = available.iter().find(|p| p.id == token.player).cloned();
    let selected = match select {
        None => bound,
        Some(_) if bound.is_some() => return Err(YggError::has_profile()),
        Some(uuid) => match d.players.one(&PlayerKey::Uuid(uuid.into())) {
            None => return Err(YggError::illegal(Refusal::new("yggdrasil.exceptions.player.not-existed"))),
            Some(p) if p.uid != user.id => return Err(YggError::forbidden(Refusal::new("yggdrasil.exceptions.player.owner"))),
            Some(p) => Some(p.clone()),
        },
    };
    d.tokens.remove(token.id);
    let access_token = issue(d, &user, &token.client_token, selected.as_ref(), now);
    Ok(Login { access_token, client_token: token.client_token, available, selected, user })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fails_lock_and_start_over() {
        let mut fails = Fails::default();
        for _ in 0..5 {
            assert!(!fails.locked("a", 0, 5, 60));
            fails.add("a", 0, 5, 60);
        }
        assert!(fails.locked("a", 59, 5, 60));
        assert!(!fails.locked("a", 60, 5, 60));
        // 锁过以后再错一次不马上又锁
        fails.add("a", 60, 5, 60);
        assert!(!fails.locked("a", 60, 5, 60));
    }

    #[test]
    fn fails_do_not_grow_forever() {
        let mut fails = Fails::default();
        for i in 0..FAILS_MAX + 500 {
            fails.add(&format!("?{i}"), i as i64 / 100, 5, 60);
        }
        assert!(fails.0.len() <= FAILS_MAX);
        assert!(fails.0.contains_key(&format!("?{}", FAILS_MAX + 499)));
    }
}
