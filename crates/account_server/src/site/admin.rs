//! 管理后台：用户、角色、衣柜、通知、界面文字、设置、接口日志。
//! 照 blessing-skin 的 `*ManagementController`、`NotificationsController`、`TranslationsController`、
//! `OptionsController`、`AdminController` 和插件的 `ygg_log`。

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;

use serde_json::{Value, json};

use super::library::{paginate, undress};
use super::profile::{ban, remove_player, remove_user};
use super::search::{Cell, Query, Searchable, Wrong};
use super::textures::in_closet;
use super::users::check_email;
use super::{Refusal, Site, players};
use crate::db::{Data, Row};
use crate::lang;
use crate::model::*;
use crate::options::LOCALIZED;
use crate::secret;

/// 接口日志留多久、最多多少条（design.md D10）。
const LOG_LIFE: i64 = 90 * 24 * 3600;
const LOG_MAX: usize = 100_000;

/// 通知发给谁。
pub enum Receiver {
    All,
    Normal,
    Id(u64),
    Email(String),
}

/// 一行加上它的时间文字，给搜索用。
struct Found<'a, T> {
    row: &'a T,
    site: &'a Site,
    data: &'a Data,
}

impl Searchable for Found<'_, User> {
    const TEXTS: &'static [&'static str] = &["email", "nickname"];

    fn more_texts(&self) -> Vec<String> {
        self.data.players.find(&PlayerKey::Owner(self.row.id)).map(|p| p.name.clone()).collect()
    }

    fn cell(&self, field: &str) -> Option<Cell> {
        let u = self.row;
        Some(match field {
            "uid" => Cell::Int(u.id as i64),
            "email" => Cell::Text(u.email.clone()),
            "nickname" => Cell::Text(u.nickname.clone()),
            "avatar" => Cell::Int(u.avatar as i64),
            "score" => Cell::Int(u.score),
            "permission" => Cell::Int(u.permission as i64),
            "ip" => Cell::Text(u.ip.clone()),
            "last_sign_at" => Cell::Date(self.site.time_text(u.last_sign_at)),
            "register_at" => Cell::Date(self.site.time_text(u.register_at)),
            "verified" => Cell::Bool(u.verified),
            "is_dark_mode" => Cell::Bool(u.is_dark_mode),
            _ => return None,
        })
    }
}

impl Searchable for Found<'_, Player> {
    const TEXTS: &'static [&'static str] = &["name"];

    fn cell(&self, field: &str) -> Option<Cell> {
        let p = self.row;
        Some(match field {
            "pid" => Cell::Int(p.id as i64),
            "uid" => Cell::Int(p.uid as i64),
            "name" => Cell::Text(p.name.clone()),
            "tid_skin" | "skin" => Cell::Int(p.tid_skin as i64),
            "tid_cape" | "cape" => Cell::Int(p.tid_cape as i64),
            "last_modified" => Cell::Date(self.site.time_text(p.last_modified)),
            _ => return None,
        })
    }
}

impl Searchable for Found<'_, Report> {
    const TEXTS: &'static [&'static str] = &["reason"];

    fn cell(&self, field: &str) -> Option<Cell> {
        let r = self.row;
        Some(match field {
            "id" => Cell::Int(r.id as i64),
            "tid" => Cell::Int(r.tid as i64),
            "uploader" => Cell::Int(r.uploader as i64),
            "reporter" => Cell::Int(r.reporter as i64),
            "reason" => Cell::Text(r.reason.clone()),
            "status" => Cell::Int(r.status as i64),
            "report_at" => Cell::Date(self.site.time_text(r.report_at)),
            _ => return None,
        })
    }
}

fn no_user() -> Refusal {
    Refusal::new("admin.users.operations.non-existent")
}

fn not_found() -> Refusal {
    Refusal::new("errors.http.msg-404").status(404)
}

/// 只能动权限比自己低的用户和自己。权限现查：请求进来以后可能刚变过。
fn target(d: &Data, admin: u64, uid: u64) -> Result<User, Refusal> {
    let user = d.users.get(uid).ok_or_else(not_found)?;
    let admin = d.users.get(admin).ok_or_else(no_user)?;
    if admin.is_admin() && (admin.id == uid || user.permission < admin.permission) {
        return Ok(user.clone());
    }
    Err(Refusal::new("admin.users.operations.no-permission").status(403))
}

/// 只能动权限比自己低的用户的角色和自己的角色。
fn target_player(d: &Data, admin: u64, pid: u64) -> Result<Player, Refusal> {
    let player = d.players.get(pid).ok_or_else(not_found)?;
    match target(d, admin, player.uid) {
        Err(e) if e.status == 403 => Err(Refusal::new("admin.players.no-permission").status(403)),
        _ => Ok(player.clone()),
    }
}

impl Site {
    /// 照搜索语句列出来，一页 `per_page` 个。语句写错的给空列表和一句话。
    fn search<'a, T: Row + 'a>(
        &'a self,
        data: &'a Data,
        rows: impl Iterator<Item = &'a T>,
        q: &str,
        page: usize,
        per_page: usize,
        show: impl Fn(&T) -> Value,
    ) -> Value
    where
        Found<'a, T>: Searchable,
    {
        let rows: Vec<Found<T>> = rows.map(|row| Found { row, site: self, data }).collect();
        match Query::parse(q).and_then(|query| query.run(rows.iter())) {
            Ok(found) => paginate(&found, page, per_page, |f| show(f.row)),
            Err(_) => {
                let mut empty = paginate::<()>(&[], 1, per_page, |()| Value::Null);
                empty["wrong_query"] = json!(true);
                empty
            }
        }
    }

    pub fn user_json(&self, u: &User) -> Value {
        json!({
            "uid": u.id, "email": u.email, "nickname": u.nickname, "locale": u.locale, "score": u.score, "avatar": u.avatar,
            "ip": u.ip, "permission": u.permission, "verified": u.verified, "is_dark_mode": u.is_dark_mode,
            "register_at": self.time_text(u.register_at), "last_sign_at": self.time_text(u.last_sign_at),
        })
    }

    /// 照搜索语句找出来的用户，不分页。
    pub(super) fn search_users<'a>(&'a self, d: &'a Data, q: &str) -> Result<Vec<&'a User>, Wrong> {
        let rows: Vec<Found<User>> = d.users.iter().map(|row| Found { row, site: self, data: d }).collect();
        Ok(Query::parse(q)?.run(rows.iter())?.into_iter().map(|f| f.row).collect())
    }

    pub fn list_users(&self, q: &str, page: usize) -> Value {
        self.db.read(|d| self.search(d, d.users.iter(), q, page, 10, |u| self.user_json(u)))
    }

    pub fn list_players(&self, q: &str, page: usize) -> Value {
        self.db.read(|d| self.search(d, d.players.iter(), q, page, 10, |p| self.player_json(p)))
    }

    /// 举报，带上材质、上传者、举报人。
    pub fn list_reports(&self, q: &str, page: usize) -> Value {
        self.db.read(|d| {
            let user = |uid| d.users.get(uid).map(|u| self.user_json(u));
            self.search(d, d.reports.iter(), q, page, 9, |r| {
                let mut row = self.report_json(r);
                row["texture"] = json!(d.textures.get(r.tid).map(|t| self.texture_json(t)));
                row["texture_uploader"] = json!(user(r.uploader));
                row["informer"] = json!(user(r.reporter));
                row
            })
        })
    }

    // ---- 用户 ----

    pub fn set_user_email(&self, admin: u64, uid: u64, email: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            target(d, admin, uid)?;
            check_email(d, email, uid)?;
            d.users.update(uid, |u| u.email = email.into());
            super::web::drop_sessions(d, uid);
            Ok(())
        })
    }

    pub fn toggle_verified(&self, admin: u64, uid: u64) -> Result<(), Refusal> {
        self.db.write(|d| {
            target(d, admin, uid)?;
            d.users.update(uid, |u| u.verified = !u.verified);
            Ok(())
        })
    }

    pub fn set_user_nickname(&self, admin: u64, uid: u64, nickname: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            target(d, admin, uid)?;
            d.users.update(uid, |u| u.nickname = nickname.into());
            Ok(())
        })
    }

    pub fn set_user_password(&self, admin: u64, uid: u64, password: &str) -> Result<(), Refusal> {
        self.db.read(|d| target(d, admin, uid))?;
        self.change_password(uid, password)
    }

    pub fn set_user_score(&self, admin: u64, uid: u64, score: i64) -> Result<(), Refusal> {
        self.db.write(|d| {
            target(d, admin, uid)?;
            d.users.update(uid, |u| u.score = score);
            Ok(())
        })
    }

    /// 封禁、解封、任命管理员。谁都不能改自己的，超级管理员不能任命。
    pub fn set_user_permission(&self, admin: u64, uid: u64, permission: Permission) -> Result<(), Refusal> {
        self.db.write(|d| {
            target(d, admin, uid)?;
            let top = d.users.get(admin).is_some_and(|a| a.permission == Permission::SuperAdmin);
            if admin == uid || permission >= Permission::SuperAdmin || (permission == Permission::Admin && !top) {
                return Err(Refusal::new("admin.users.operations.no-permission").status(403));
            }
            if permission == Permission::Banned {
                ban(d, uid);
            } else {
                d.users.update(uid, |u| u.permission = permission);
            }
            Ok(())
        })
    }

    /// 删用户。管理员不能删自己，和个人资料页一样；原版这里能删，删掉唯一的超级管理员站就没人管了。
    pub fn delete_user(&self, admin: u64, uid: u64) -> Result<(), Refusal> {
        self.db.write(|d| {
            target(d, admin, uid)?;
            if admin == uid {
                return Err(Refusal::new("user.profile.delete.admin").status(403));
            }
            remove_user(d, uid);
            Ok(())
        })
    }

    // ---- 角色 ----

    pub fn admin_rename_player(&self, admin: u64, pid: u64, name: &str) -> Result<(), Refusal> {
        self.db.read(|d| target_player(d, admin, pid))?;
        self.rename_player(pid, name).map_err(|mut why| {
            why.args.iter_mut().filter(|(n, _)| *n == "attribute").for_each(|(_, v)| *v = "player_name".into());
            why
        })
    }

    /// 把角色转给别人，返回角色名和新主人的昵称。
    pub fn set_player_owner(&self, admin: u64, pid: u64, uid: u64) -> Result<(String, String), Refusal> {
        let names = self.db.write(|d| {
            let player = target_player(d, admin, pid)?;
            let nickname = d.users.get(uid).ok_or_else(no_user)?.nickname.clone();
            d.players.update(pid, |p| p.uid = uid);
            // 原来的主人手里绑着它的令牌不能再拿它进服
            players::revoke_bound(d, pid);
            Ok((player.name, nickname))
        })?;
        self.drop_certificate(pid);
        Ok(names)
    }

    /// 设材质，不用在衣柜里；0 是清掉。
    pub fn set_player_texture(&self, admin: u64, pid: u64, cape: bool, tid: u64) -> Result<String, Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            let player = target_player(d, admin, pid)?;
            if tid != 0 && d.textures.get(tid).is_none() {
                return Err(Refusal::new("admin.players.textures.non-existent").arg("tid", tid));
            }
            d.players.update(pid, |p| {
                *(if cape { &mut p.tid_cape } else { &mut p.tid_skin }) = tid;
                p.last_modified = now;
            });
            Ok(player.name)
        })
    }

    pub fn admin_delete_player(&self, admin: u64, pid: u64) -> Result<(), Refusal> {
        self.db.write(|d| {
            target_player(d, admin, pid)?;
            remove_player(d, pid);
            Ok(())
        })?;
        self.drop_certificate(pid);
        Ok(())
    }

    // ---- 衣柜 ----

    /// 往用户的衣柜里放或拿走一个材质，不动积分。返回用户和材质的 JSON。
    pub fn admin_closet(&self, admin: u64, uid: u64, tid: u64, add: bool) -> Result<Value, Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            let user = target(d, admin, uid)?;
            let texture = d.textures.get(tid).cloned();
            if add {
                let texture = texture.ok_or_else(|| Refusal::new("user.closet.add.not-found"))?;
                if in_closet(d, uid, tid) {
                    return Err(Refusal::new("user.closet.add.repeated"));
                }
                d.closet.insert(ClosetItem { id: 0, uid, tid, name: texture.name });
                d.textures.update(tid, |t| t.likes += 1);
            } else {
                let item = d.closet.one(&ClosetKey::Item(uid, tid)).map(|i| i.id);
                d.closet.remove(item.ok_or_else(|| Refusal::new("user.closet.remove.non-existent"))?);
                d.textures.update(tid, |t| t.likes -= 1);
                undress(d, tid, now, |owner| owner == uid);
            }
            let texture = d.textures.get(tid).map(|t| self.texture_json(t));
            Ok(json!({ "user": self.user_json(&user), "texture": texture }))
        })
    }

    // ---- 通知 ----

    pub fn notify(&self, to: &Receiver, title: &str, content: &str) -> Result<(), Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            let missing = |name: &'static str| Refusal::new("validation.exists").arg("attribute", name).status(422);
            let to: Vec<u64> = match to {
                Receiver::All => d.users.iter().map(|u| u.id).collect(),
                Receiver::Normal => d.users.iter().filter(|u| u.permission == Permission::Normal).map(|u| u.id).collect(),
                Receiver::Id(uid) => vec![d.users.get(*uid).ok_or_else(|| missing("uid"))?.id],
                Receiver::Email(email) => {
                    vec![d.users.one(&UserKey::Email(fold(email))).ok_or_else(|| missing("email"))?.id]
                }
            };
            for uid in to {
                d.notices.insert(Notice {
                    id: 0,
                    uid,
                    title: title.into(),
                    content: content.into(),
                    created_at: now,
                    read_at: None,
                });
            }
            Ok(())
        })
    }

    // ---- 界面文字 ----

    pub fn list_lines(&self, locale: &str, page: usize) -> Value {
        self.db.read(|d| {
            let rows: Vec<&LangLine> = d.lines.iter().collect();
            paginate(&rows, page, 10, |l| {
                let text = l.text.get(locale);
                json!({ "id": l.id, "group": l.group, "key": l.key, "text": text })
            })
        })
    }

    /// 改一条界面文字；同一条已经改过的换成新的。
    pub fn add_line(&self, locale: &str, group: &str, key: &str, text: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            match d.lines.one(&format!("{group}.{key}")).map(|l| l.id) {
                Some(id) => {
                    d.lines.update(id, |l| {
                        l.text.insert(locale.into(), text.into());
                    });
                }
                None => {
                    let text = BTreeMap::from([(locale.to_owned(), text.to_owned())]);
                    d.lines.insert(LangLine { id: 0, group: group.into(), key: key.into(), text });
                }
            }
            Ok(())
        })
    }

    pub fn update_line(&self, id: u64, locale: &str, text: &str) -> Result<(), Refusal> {
        self.db.write(|d| {
            let changed = d.lines.update(id, |l| {
                l.text.insert(locale.into(), text.into());
            });
            if changed { Ok(()) } else { Err(not_found()) }
        })
    }

    pub fn delete_line(&self, id: u64) -> Result<(), Refusal> {
        self.db.write(|d| if d.lines.remove(id) { Ok(()) } else { Err(not_found()) })
    }

    /// 一组界面文字，管理员改过的盖在上面。键不带组名。给页面里的脚本用。
    pub fn lines_of(&self, locale: &str, group: &str) -> BTreeMap<String, String> {
        let mut out = lang::group(locale, group);
        self.db.read(|d| {
            for line in d.lines.iter().filter(|l| l.group == group) {
                if let Some(text) = line.text.get(locale) {
                    out.insert(line.key.clone(), text.clone());
                }
            }
        });
        out
    }

    // ---- 设置 ----

    /// 一次改几项设置，有一项不行就都不改。按语言分的改 `locale` 那一份。
    pub fn set_options(&self, locale: &str, values: &[(String, String)]) -> Result<(), Refusal> {
        self.db.write(|d| {
            for (name, value) in values {
                if LOCALIZED.contains(&name.as_str()) {
                    d.set_opt(&format!("{name}_{locale}"), value)?;
                } else {
                    d.set_opt(name, value)?;
                }
            }
            Ok(())
        })
    }

    // ---- 概览 ----

    pub fn totals(&self) -> Value {
        self.db.read(|d| {
            json!({
                "users": d.users.len(), "players": d.players.len(), "textures": d.textures.len(),
                "storage": d.textures.iter().map(|t| t.size).sum::<i64>(),
            })
        })
    }

    /// 最近 31 天每天的注册数和上传数，含今天。
    pub fn chart(&self, locale: &str) -> Value {
        let today = self.local(self.clock.now()).date();
        let days: Vec<_> = (0..31).rev().map(|n| today - time::Duration::days(n)).collect();
        let count = |times: &mut dyn Iterator<Item = i64>| {
            let mut found: HashMap<time::Date, u64> = HashMap::new();
            for at in times {
                *found.entry(self.local(at).date()).or_default() += 1;
            }
            days.iter().map(|d| found.get(d).copied().unwrap_or(0)).collect::<Vec<_>>()
        };
        let (users, textures) =
            self.db.read(|d| (count(&mut d.users.iter().map(|u| u.register_at)), count(&mut d.textures.iter().map(|t| t.upload_at))));
        let name = |d: &time::Date| format!("{:04}-{:02}-{:02}", d.year(), d.month() as u8, d.day());
        json!({
            "labels": [self.tr(locale, "admin.index.user-registration", &[]), self.tr(locale, "admin.index.texture-uploads", &[])],
            "xAxis": days.iter().map(name).collect::<Vec<_>>(),
            "data": [users, textures],
        })
    }

    // ---- 接口日志 ----

    /// 记一笔接口动作，顺便清掉太旧的。记不上不影响动作本身。
    pub fn log_ygg(&self, action: &str, uid: u64, player: u64, ip: IpAddr) {
        let now = self.clock.now();
        let _ = self.db.write(|d| {
            let ip = ip.to_canonical().to_string();
            d.ygg_log.insert(YggLog { id: 0, action: action.into(), uid, player, ip, time: now });
            let extra = d.ygg_log.len().saturating_sub(LOG_MAX);
            let old: Vec<u64> =
                d.ygg_log.iter().enumerate().take_while(|(i, l)| *i < extra || now - l.time >= LOG_LIFE).map(|(_, l)| l.id).collect();
            for id in old {
                d.ygg_log.remove(id);
            }
            Ok(())
        });
    }

    /// 令牌的主人和绑着的角色，不管过没过期。
    pub fn token_owner(&self, access: &str) -> Option<(u64, u64)> {
        let key = TokenKey::Hash(secret::sha256_hex(access.as_bytes()));
        self.db.read(|d| d.tokens.one(&key).map(|t| (t.uid, t.player)))
    }

    /// 接口日志，新的在前。`uid` 是 `None` 时看全部。
    pub fn ygg_logs(&self, uid: Option<u64>, page: usize) -> Value {
        let now = self.clock.now();
        self.db.read(|d| {
            let mut rows: Vec<&YggLog> = match uid {
                Some(uid) => d.ygg_log.find(&uid).collect(),
                None => d.ygg_log.iter().collect(),
            };
            // 没有新动作时旧的不会被清，这里不显示
            rows.retain(|l| now - l.time < LOG_LIFE);
            rows.reverse();
            paginate(&rows, page, 10, |l| {
                json!({
                    "id": l.id, "action": l.action, "uid": l.uid, "email": d.users.get(l.uid).map(|u| &u.email),
                    "pid": l.player, "player_name": d.players.get(l.player).map(|p| &p.name),
                    "ip": l.ip, "time": self.time_text(l.time),
                })
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::testing::site;

    #[test]
    fn log_is_bounded() {
        let site = site();
        let ip = IpAddr::from([127, 0, 0, 1]);
        site.db
            .write(|d| {
                for _ in 0..LOG_MAX {
                    let time = site.clock.now();
                    d.ygg_log.insert(YggLog { id: 0, action: "join".into(), uid: 1, player: 0, ip: String::new(), time });
                }
                Ok(())
            })
            .unwrap();
        site.log_ygg("refresh", 1, 0, ip);
        site.db.read(|d| {
            assert_eq!(d.ygg_log.len(), LOG_MAX);
            assert_eq!(d.ygg_log.iter().next_back().unwrap().action, "refresh");
        });
    }

    #[test]
    fn options_change_together_or_not_at_all() {
        let site = site();
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert!(site.set_options("en", &[pair("site_name", "X"), pair("regs_per_ip", "no")]).is_err());
        assert_eq!(site.db.read(|d| d.opt_localized("site_name", "en").to_owned()), "rust-mc");
        site.set_options("en", &[pair("site_name", "X")]).unwrap();
        assert_eq!(site.db.read(|d| d.opt_localized("site_name", "en").to_owned()), "X");
        assert_eq!(site.option("site_name"), "rust-mc");
    }
}
