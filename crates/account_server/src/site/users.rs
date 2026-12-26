//! 用户：注册、改密码、权限。规则照 blessing-skin 的 `AuthController`、`UsersManagementController`。

use std::net::IpAddr;

use super::{Refusal, Site};
use crate::db::Data;
use crate::model::{Permission, TokenKey, User, UserKey, fold};
use crate::secret;

pub struct NewUser<'a> {
    pub email: &'a str,
    pub password: &'a str,
    pub nickname: &'a str,
    /// 顺便建的角色，不扣积分。
    pub player: Option<&'a str>,
    /// 从哪里注册的；`None` 是命令行建的，不查每个 IP 的上限。
    pub ip: Option<IpAddr>,
}

/// 密码的长度照 `AuthController::handleRegister`：8 到 32 个字符。
pub(crate) fn check_password(password: &str) -> Result<(), Refusal> {
    let field = |key| Refusal::new(key).arg("attribute", "password").status(422);
    match password.chars().count() {
        0..8 => Err(field("validation.min.string").arg("min", 8)),
        8..=32 => Ok(()),
        _ => Err(field("validation.max.string").arg("max", 32)),
    }
}

/// 看着像邮箱：一个 `@`，前面不空，后面是域名。真不真要发信才知道。
pub(crate) fn is_email(text: &str) -> bool {
    let Some((name, domain)) = text.rsplit_once('@') else { return false };
    let good = |s: &str| !s.is_empty() && !s.chars().any(|c| c.is_whitespace() || c.is_control() || "@<>(),;:\\\"[]".contains(c));
    text.len() <= 100 && good(name) && good(domain) && !domain.starts_with('.') && !domain.ends_with('.') && !domain.contains("..")
}

pub(crate) fn check_email(d: &Data, email: &str, except: u64) -> Result<(), Refusal> {
    let field = |key| Refusal::new(key).arg("attribute", "email").status(422);
    if !is_email(email) {
        return Err(field("validation.email"));
    }
    match d.users.one(&UserKey::Email(fold(email))) {
        Some(user) if user.id != except => Err(field("validation.unique")),
        _ => Ok(()),
    }
}

/// 吊销一个用户的全部令牌。
pub(crate) fn revoke_tokens(d: &mut Data, uid: u64) {
    let ids: Vec<u64> = d.tokens.find(&TokenKey::Owner(uid)).map(|t| t.id).collect();
    for id in ids {
        d.tokens.remove(id);
    }
}

impl Site {
    /// 注册，返回用户编号。关没关注册由网页那一层查，命令行不受它限制。
    pub fn register(&self, new: NewUser) -> Result<u64, Refusal> {
        check_password(new.password)?;
        let ip = new.ip.map(|ip| ip.to_canonical().to_string()).unwrap_or_default();
        let check = |d: &Data| {
            check_email(d, new.email, 0)?;
            if let Some(name) = new.player {
                super::players::check_name(d, name, 0)?;
            }
            let regs = d.opt_int("regs_per_ip");
            if new.ip.is_some() && d.users.find(&UserKey::Ip(ip.clone())).count() as i64 >= regs {
                return Err(Refusal::new("auth.register.max").arg("regs", regs));
            }
            Ok(())
        };
        // 先查一遍再算哈希（慢，不占着写锁算），写的时候再查一遍
        self.db.read(check)?;
        let password = secret::hash_password(new.password);
        let now = self.clock.now();
        self.db.write(|d| {
            check(d)?;
            let uid = d.users.insert(User {
                uuid: secret::uuid_v4(),
                email: new.email.into(),
                nickname: new.nickname.into(),
                password,
                score: d.opt_int("user_initial_score"),
                ip: ip.clone(),
                register_at: now,
                last_sign_at: now - 24 * 3600,
                ..User::default()
            });
            if let Some(name) = new.player {
                super::players::create(d, uid, name, now);
            }
            Ok(uid)
        })
    }

    pub fn change_password(&self, uid: u64, password: &str) -> Result<(), Refusal> {
        check_password(password)?;
        let hash = secret::hash_password(password);
        self.db.write(|d| {
            if !d.users.update(uid, |u| u.password = hash) {
                return Err(Refusal::new("admin.users.operations.non-existent"));
            }
            revoke_tokens(d, uid);
            super::web::drop_sessions(d, uid);
            Ok(())
        })
    }

    /// 给还没有邮箱的账号补上。
    pub fn fill_email(&self, uid: u64, email: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            check_email(d, email, uid)?;
            if d.users.get(uid).is_none_or(|u| !u.email.is_empty()) {
                return Err(Refusal::new("general.illegal-parameters"));
            }
            d.users.update(uid, |u| u.email = email.into());
            Ok(())
        })
    }

    pub fn set_locale(&self, uid: u64, locale: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            if d.users.get(uid).is_some_and(|u| u.locale.as_deref() != Some(locale)) {
                d.users.update(uid, |u| u.locale = Some(locale.into()));
            }
            Ok(())
        })
    }

    /// 封禁时一起退出网页和游戏。
    pub fn set_permission(&self, uid: u64, permission: Permission) -> Result<(), Refusal> {
        self.db.write(|d| {
            if !d.users.update(uid, |u| u.permission = permission) {
                return Err(Refusal::new("admin.users.operations.non-existent"));
            }
            if permission == Permission::Banned {
                revoke_tokens(d, uid);
                super::web::drop_sessions(d, uid);
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::testing::site;

    fn new<'a>(email: &'a str, player: Option<&'a str>) -> NewUser<'a> {
        NewUser { email, password: "password1", nickname: "n", player, ip: None }
    }

    #[test]
    fn emails() {
        for good in ["a@example.com", "a.b+c@x.co", "用户@example.com", "a@localhost"] {
            assert!(is_email(good), "{good}");
        }
        for bad in ["", "a", "@x.com", "a@", "a@@x.com", "a b@x.com", "a@x..com", "a@.com", "a@x.com\r\nBcc: b@x.com", "<a@x.com>"] {
            assert!(!is_email(bad), "{bad}");
        }
    }

    #[test]
    fn unique_without_case_and_nothing_half_made() {
        let site = site();
        site.register(new("a@x.com", Some("Steve"))).unwrap();
        assert_eq!(site.register(new("A@X.com", None)).unwrap_err().key, "validation.unique");
        assert_eq!(site.register(new("b@x.com", Some("steve"))).unwrap_err().key, "validation.unique");
        site.db.read(|d| {
            assert_eq!(d.users.len(), 1);
            assert_eq!(d.players.len(), 1);
        });
    }

    #[test]
    fn limit_per_ip() {
        let site = site();
        for i in 0..3 {
            site.register(NewUser { ip: Some([10, 0, 0, 1].into()), ..new(&format!("{i}@x.com"), None) }).unwrap();
        }
        let more = site.register(NewUser { ip: Some([10, 0, 0, 1].into()), ..new("d@x.com", None) });
        assert_eq!(more.unwrap_err().key, "auth.register.max");
        site.register(NewUser { ip: Some([10, 0, 0, 2].into()), ..new("d@x.com", None) }).unwrap();
    }
}
