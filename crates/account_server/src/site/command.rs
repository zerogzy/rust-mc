//! 管理命令：命令行和专用服务器的控制台用同一套。能跑命令的人本来就能直接改数据目录，所以不分权限高低。

use std::collections::BTreeSet;
use std::fmt::Write as _;

use super::mail::one_line;
use super::profile::{ban, remove_user};
use super::tokens::find_user;
use super::{NewUser, Refusal, Site};
use crate::db::Data;
use crate::model::{Permission, PlayerKey, User};
use crate::options::{self, DEFAULTS};
use crate::{lang, secret};

/// `list` 最多列多少个。
const LIST_MAX: usize = 200;

const PERMISSIONS: [(&str, Permission); 4] = [
    ("banned", Permission::Banned),
    ("normal", Permission::Normal),
    ("admin", Permission::Admin),
    ("super-admin", Permission::SuperAdmin),
];

/// 命令没做成。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    /// 写法不对，里面是用法。
    Usage(String),
    /// 做不成的原因。
    Refused(String),
}

/// 命令和参数的写法。
const USAGE: [(&str, &str, &str); 11] = [
    ("install", "<邮箱> <昵称> [站名]", "安装，建超级管理员"),
    ("register", "<邮箱> <角色名>", "建一个账号和角色"),
    ("password", "<用户>", "改密码"),
    ("permission", "<用户> <banned|normal|admin|super-admin>", "改权限"),
    ("ban", "<用户>", "封号"),
    ("unban", "<用户>", "解封"),
    ("verify", "<用户>", "把邮箱标成已验证"),
    ("delete", "<用户>", "删用户，连同角色和衣柜"),
    ("list", "[搜索语句]", "列用户：编号、邮箱、昵称、权限、角色名"),
    ("option", "[名字 [值]]", "看、改站点设置"),
    ("test-mail", "<邮箱>", "发一封测试信"),
];

/// 全部命令的用法，每行一条。`dir` 写在命令名后面，单独跑时是 `<目录> `。
pub fn command_usage(dir: &str) -> String {
    USAGE.iter().fold(String::new(), |mut out, (name, args, what)| {
        let _ = writeln!(out, "  {name} {dir}{args}  {what}");
        out
    })
}

enum Command<'a> {
    Install { email: &'a str, nickname: &'a str, site: Option<&'a str> },
    Register { email: &'a str, player: &'a str },
    Password(&'a str),
    /// 用户和权限的名字。
    Permission(&'a str, &'a str),
    Unban(&'a str),
    Verify(&'a str),
    Delete(&'a str),
    List(&'a str),
    Options,
    Option(&'a str),
    SetOption(&'a str, &'a str),
    TestMail(&'a str),
}

fn parse<'a>(args: &[&'a str]) -> Result<Command<'a>, CommandError> {
    Ok(match *args {
        ["install", email, nickname] => Command::Install { email, nickname, site: None },
        ["install", email, nickname, site] => Command::Install { email, nickname, site: Some(site) },
        ["register", email, player] => Command::Register { email, player },
        ["password", user] => Command::Password(user),
        ["permission", user, name] => Command::Permission(user, name),
        ["ban", user] => Command::Permission(user, "banned"),
        ["unban", user] => Command::Unban(user),
        ["verify", user] => Command::Verify(user),
        ["delete", user] => Command::Delete(user),
        ["list"] => Command::List(""),
        ["list", query] => Command::List(query),
        ["option"] => Command::Options,
        ["option", name] => Command::Option(name),
        ["option", name, value] => Command::SetOption(name, value),
        ["test-mail", email] => Command::TestMail(email),
        _ => {
            let own = args.first().and_then(|name| USAGE.iter().find(|(n, ..)| n == name));
            return Err(CommandError::Usage(match own {
                Some((name, args, _)) => format!("用法：{name} {args}"),
                None => format!("用法：\n{}", command_usage("")),
            }));
        }
    })
}

/// 写法对不对；对的话，这条命令要不要密码。
pub fn needs_password(args: &[&str]) -> Result<bool, CommandError> {
    Ok(matches!(parse(args)?, Command::Install { .. } | Command::Register { .. } | Command::Password(_)))
}

/// 做一条管理命令。`args` 第一个是命令名。要密码的命令没给密码时现生成一个，写在返回的文字里。
///
/// 可能要一秒上下（算密码哈希）或更久（发信），别在不能停的线程里调。
pub fn command(site: &Site, args: &[&str], password: Option<&str>) -> Result<String, CommandError> {
    let command = parse(args)?;
    site.run(command, password).map_err(|why| CommandError::Refused(site.say(&why, lang::LOCALES[0])))
}

fn no_user() -> Refusal {
    Refusal::new("admin.users.operations.non-existent")
}

/// 编号、邮箱或角色名。全是数字的先当编号。
fn find<'a>(d: &'a Data, name: &str) -> Result<&'a User, Refusal> {
    let by_id = name.parse().ok().and_then(|id| d.users.get(id));
    by_id.or_else(|| find_user(d, name).map(|(user, _)| user)).ok_or_else(no_user)
}

/// 最后一个超级管理员不能没了，不然站就没人管了。
fn keep_one(d: &Data, user: &User) -> Result<(), Refusal> {
    let others = d.users.iter().any(|u| u.id != user.id && u.permission == Permission::SuperAdmin);
    if user.permission == Permission::SuperAdmin && !others {
        return Err(Refusal::text("这是最后一个超级管理员，不能删、不能封、不能降级"));
    }
    Ok(())
}

fn permission_name(permission: Permission) -> &'static str {
    PERMISSIONS.iter().find(|(_, p)| *p == permission).expect("四种都在").0
}

/// 随机密码，16 个字符，没有长得像的字。
fn random_password() -> String {
    const LETTERS: &[u8; 32] = b"23456789abcdefghijkmnpqrstuvwxyz";
    secret::random::<16>().iter().map(|b| LETTERS[usize::from(b % 32)] as char).collect()
}

impl Site {
    fn run(&self, command: Command, password: Option<&str>) -> Result<String, Refusal> {
        let made = password.is_none().then(random_password);
        let password = password.or(made.as_deref()).expect("没给就生成了");
        // 自己生成的要告诉人
        let with_password = |text: String| match &made {
            Some(made) => format!("{text}\n密码：{made}"),
            None => text,
        };
        match command {
            Command::Install { email, nickname, site } => {
                let code = self.setup_code().ok_or_else(|| Refusal::new("setup.locked.title"))?;
                let old = self.option("site_name");
                let admin = NewUser { email, password, nickname, player: None, ip: None };
                self.install(admin, site.unwrap_or(&old), &code).map(|uid| with_password(uid.to_string()))
            }
            Command::Register { email, player } => {
                let new = NewUser { email, password, nickname: player, player: Some(player), ip: None };
                self.register(new).map(|uid| with_password(uid.to_string()))
            }
            Command::Password(name) => {
                let uid = self.db.read(|d| find(d, name).map(|u| u.id))?;
                self.change_password(uid, password)?;
                Ok(with_password("密码改好了，原来的登录都已失效".into()))
            }
            Command::Permission(name, permission) => self.db.write(|d| {
                let Some((_, permission)) = PERMISSIONS.into_iter().find(|(n, _)| *n == permission) else {
                    return Err(Refusal::text("权限只能是 banned、normal、admin 或 super-admin"));
                };
                let user = find(d, name)?.clone();
                if permission != Permission::SuperAdmin {
                    keep_one(d, &user)?;
                }
                if permission == Permission::Banned {
                    ban(d, user.id);
                } else {
                    d.users.update(user.id, |u| u.permission = permission);
                }
                Ok(format!("{} 的权限现在是 {}", one_line(&user.email), permission_name(permission)))
            }),
            Command::Unban(name) => self.db.write(|d| {
                let user = find(d, name)?.clone();
                if !user.is_banned() {
                    return Err(Refusal::text("这个用户没有被封"));
                }
                d.users.update(user.id, |u| u.permission = Permission::Normal);
                Ok(format!("{} 解封了", one_line(&user.email)))
            }),
            Command::Verify(name) => self.db.write(|d| {
                let user = find(d, name)?.clone();
                d.users.update(user.id, |u| u.verified = true);
                Ok(format!("{} 的邮箱标成已验证了", one_line(&user.email)))
            }),
            Command::Delete(name) => self.db.write(|d| {
                let user = find(d, name)?.clone();
                keep_one(d, &user)?;
                remove_user(d, user.id);
                Ok(format!("删掉了 {}（编号 {}）", one_line(&user.email), user.id))
            }),
            Command::List(query) => self.db.read(|d| self.list(d, query)),
            Command::Options => Ok(self.db.read(list_options)),
            Command::Option(name) => {
                if !options::known(name) {
                    return Err(Refusal::text(format!("没有这个站点设置：{}", one_line(name))));
                }
                Ok(self.option(name))
            }
            Command::SetOption(name, value) => {
                self.set_option(name, value)?;
                Ok(format!("{name}={}", one_line(&self.option(name))))
            }
            Command::TestMail(email) => {
                self.test_mail(email).map_err(Refusal::text)?;
                let warning = if self.option("site_url").is_empty() {
                    "。还没设站点地址（site_url），找回密码、验证邮箱的信发不了"
                } else {
                    ""
                };
                Ok(format!("发出去了{warning}"))
            }
        }
    }

    fn list(&self, d: &Data, query: &str) -> Result<String, Refusal> {
        let found = self.search_users(d, query).map_err(|_| Refusal::new("site.wrong-query"))?;
        if found.is_empty() {
            return Ok("没有找到用户".into());
        }
        let line = |user: &&User| {
            let players: Vec<String> = d.players.find(&PlayerKey::Owner(user.id)).map(|p| one_line(&p.name)).collect();
            let (email, nickname) = (one_line(&user.email), one_line(&user.nickname));
            format!("{}\t{email}\t{nickname}\t{}\t{}", user.id, permission_name(user.permission), players.join(","))
        };
        let mut lines: Vec<String> = found.iter().take(LIST_MAX).map(line).collect();
        if found.len() > LIST_MAX {
            lines.push(format!("……还有 {} 个没列出来，加搜索语句缩小范围", found.len() - LIST_MAX));
        }
        Ok(lines.join("\n"))
    }
}

/// 全部站点设置，一行一个。私钥不露出来，点名要时才给。
fn list_options(d: &Data) -> String {
    let set = d.options.iter().map(|row| row.name.as_str());
    let names: BTreeSet<&str> = DEFAULTS.iter().map(|(name, _)| *name).chain(set).filter(|n| options::known(n)).collect();
    let line = |name: &&str| match d.opt(name) {
        value if *name == "recaptcha_secretkey" && !value.is_empty() => format!("{name}=……"),
        value => format!("{name}={}", one_line(value)),
    };
    names.iter().map(line).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::testing::site;

    fn refused(site: &Site, args: &[&str]) -> String {
        match command(site, args, None) {
            Err(CommandError::Refused(why)) => why,
            other => panic!("{args:?}：{other:?}"),
        }
    }

    #[test]
    fn users_by_id_email_or_player() {
        let site = site();
        let register = |email: &str, player: &str| {
            let text = command(&site, &["register", email, player], Some("password1")).unwrap();
            text.parse::<u64>().unwrap()
        };
        let a = register("a@x.com", "Alex");
        // 角色名正好是第一个用户的编号
        let b = register("b@x.com", &format!("{a}00"));
        let id = |name: &str| site.db.read(|d| find(d, name).map(|u| u.id)).ok();
        assert_eq!([id("A@X.com"), id("alex"), id(&a.to_string())], [Some(a); 3]);
        assert_eq!(id(&format!("{a}00")), Some(b));
        assert_eq!([id("nobody"), id("99999"), id("")], [None; 3]);
    }

    #[test]
    fn last_super_admin_stays() {
        let site = site();
        command(&site, &["install", "a@x.com", "站长"], Some("password1")).unwrap();
        for args in [&["delete", "a@x.com"][..], &["ban", "a@x.com"], &["permission", "a@x.com", "admin"]] {
            assert!(refused(&site, args).contains("最后一个"), "{args:?}");
        }
        command(&site, &["register", "b@x.com", "Bob"], Some("password1")).unwrap();
        command(&site, &["permission", "Bob", "super-admin"], None).unwrap();
        command(&site, &["delete", "a@x.com"], None).unwrap();
        assert!(refused(&site, &["delete", "Bob"]).contains("最后一个"));
    }

    #[test]
    fn usage() {
        for (name, ..) in USAGE {
            // 每条都认得自己的名字，给一堆参数都说自己的用法
            let error = needs_password(&[name, "1", "2", "3", "4", "5"]).unwrap_err();
            assert!(matches!(&error, CommandError::Usage(text) if text.starts_with(&format!("用法：{name} "))), "{error:?}");
        }
        for args in [&[][..], &["nosuch"], &["permission", "a"], &["ban"]] {
            assert!(matches!(needs_password(args), Err(CommandError::Usage(_))), "{args:?}");
        }
        assert_eq!(needs_password(&["register", "a", "b"]), Ok(true));
        assert_eq!(needs_password(&["list"]), Ok(false));
    }

    #[test]
    fn control_characters_stay_on_one_line() {
        let site = site();
        let uid: u64 = command(&site, &["register", "a@x.com", "Alex"], Some("password1")).unwrap().parse().unwrap();
        site.db.write(|d| Ok(d.users.update(uid, |u| u.nickname = "a\n\t\u{1b}[2Jb".into()))).unwrap();
        assert_eq!(command(&site, &["list"], None).unwrap(), format!("{uid}\ta@x.com\ta   [2Jb\tnormal\tAlex"));
    }
}
