//! 用户自己改自己的东西：签到、资料、角色、举报、通知。
//! 照 blessing-skin 的 `UserController`、`PlayerController`、`ReportController`、`NotificationsController`。

use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use super::library::{paginate, remove_texture};
use super::textures::in_closet;
use super::users::{check_email, check_password, revoke_tokens};
use super::web::drop_sessions;
use super::{Refusal, Site};
use crate::db::Data;
use crate::model::*;
use crate::secret;

/// 管理员对举报的处理。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Review {
    Delete,
    Ban,
    Reject,
}

fn no_user() -> Refusal {
    Refusal::new("admin.users.operations.non-existent")
}

/// 删号：角色、衣柜、令牌、会话、通知都删，上传过的材质留着。
pub(crate) fn remove_user(d: &mut Data, uid: u64) {
    revoke_tokens(d, uid);
    drop_sessions(d, uid);
    super::oauth::forget_user(d, uid);
    let players: Vec<u64> = d.players.find(&PlayerKey::Owner(uid)).map(|p| p.id).collect();
    for pid in players {
        d.players.remove(pid);
    }
    let items: Vec<(u64, u64)> = d.closet.find(&ClosetKey::Owner(uid)).map(|i| (i.id, i.tid)).collect();
    for (item, tid) in items {
        d.closet.remove(item);
        d.textures.update(tid, |t| t.likes -= 1);
    }
    let notices: Vec<u64> = d.notices.find(&uid).map(|n| n.id).collect();
    for id in notices {
        d.notices.remove(id);
    }
    d.users.remove(uid);
}

/// 举报第一次处理时把暂扣的积分还给举报人。
fn return_score(d: &mut Data, report: &Report) {
    let score = d.opt_int("reporter_score_modification");
    if report.status == ReportStatus::Pending && score < 0 {
        d.users.update(report.reporter, |u| u.score -= score);
    }
}

impl Site {
    /// 站点时区的时间，`年-月-日 时:分:秒`。
    pub fn time_text(&self, at: i64) -> String {
        let t = self.local(at);
        let (y, m, d) = t.to_calendar_date();
        format!("{y:04}-{:02}-{d:02} {:02}:{:02}:{:02}", m as u8, t.hour(), t.minute(), t.second())
    }

    pub(crate) fn local(&self, at: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(at).unwrap_or(OffsetDateTime::UNIX_EPOCH).to_offset(self.offset)
    }

    /// 还要等几秒才能签到，0 是现在就能。
    fn sign_wait(&self, d: &Data, user: &User, now: i64) -> i64 {
        let next = if d.opt_bool("sign_after_zero") {
            let last = self.local(user.last_sign_at);
            let midnight = last.replace_time(time::Time::MIDNIGHT) + Duration::days(1);
            midnight.unix_timestamp()
        } else {
            user.last_sign_at + d.opt_int("sign_gap_time") * 3600
        };
        (next - now).max(0)
    }

    /// 签到，返回得了多少和现在的积分。还没到时间时 `code` 是 1、没有话说。
    pub fn sign(&self, uid: u64) -> Result<(i64, i64), Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            let user = d.users.get(uid).ok_or_else(no_user)?;
            if self.sign_wait(d, user, now) > 0 {
                return Err(Refusal::text(""));
            }
            let (min, max) = d.sign_score();
            let got = min + (u64::from_le_bytes(secret::random()) % (max - min + 1) as u64) as i64;
            let score = user.score + got;
            d.users.update(uid, |u| {
                u.score = score;
                u.last_sign_at = now;
            });
            Ok((got, score))
        })
    }

    /// 积分和用量，照 `UserController::scoreInfo`，多一项还要等几秒。
    pub fn score_info(&self, uid: u64) -> Value {
        let now = self.clock.now();
        self.db.read(|d| {
            let Some(user) = d.users.get(uid) else { return Value::Null };
            json!({
                "user": { "score": user.score, "lastSignAt": self.time_text(user.last_sign_at) },
                "rate": { "storage": d.opt_int("score_per_storage"), "players": d.opt_int("score_per_player") },
                "usage": {
                    "players": d.players.find(&PlayerKey::Owner(uid)).count(),
                    "storage": d.textures.find(&TextureKey::Uploader(uid)).map(|t| t.size).sum::<i64>(),
                },
                "signAfterZero": d.opt_bool("sign_after_zero"),
                "signGapTime": d.opt_int("sign_gap_time"),
                "signWait": self.sign_wait(d, user, now),
            })
        })
    }

    pub fn set_nickname(&self, uid: u64, nickname: &str) -> Result<(), Refusal> {
        self.db.write(|d| if d.users.update(uid, |u| u.nickname = nickname.into()) { Ok(()) } else { Err(no_user()) })
    }

    /// 核对当前密码，不对时用 `key` 说。在写锁外面算，慢。
    fn confirm(&self, uid: u64, password: &str, key: &'static str) -> Result<User, Refusal> {
        let user = self.db.read(|d| d.users.get(uid).cloned()).ok_or_else(no_user)?;
        if secret::verify_password(password, Some(&user.password)) { Ok(user) } else { Err(Refusal::new(key)) }
    }

    pub fn change_own_password(&self, uid: u64, current: &str, new: &str) -> Result<(), Refusal> {
        check_password(new).map_err(|mut why| {
            why.args.iter_mut().filter(|(n, _)| *n == "attribute").for_each(|(_, v)| *v = "new_password".into());
            why
        })?;
        self.confirm(uid, current, "user.profile.password.wrong-password")?;
        self.change_password(uid, new)
    }

    pub fn change_own_email(&self, uid: u64, email: &str, password: &str) -> Result<(), Refusal> {
        let taken = |why: Refusal| if why.key == "validation.unique" { Refusal::new("user.profile.email.existed") } else { why };
        // 原来的邮箱也算占用着，照原版
        self.db.read(|d| check_email(d, email, 0)).map_err(taken)?;
        self.confirm(uid, password, "user.profile.email.wrong-password")?;
        self.db.write(|d| {
            check_email(d, email, 0).map_err(taken)?;
            d.users.update(uid, |u| {
                u.email = email.into();
                u.verified = false;
            });
            drop_sessions(d, uid);
            Ok(())
        })
    }

    pub fn delete_own_account(&self, uid: u64, password: &str) -> Result<(), Refusal> {
        if self.db.read(|d| d.users.get(uid).is_some_and(User::is_admin)) {
            return Err(Refusal::new("user.profile.delete.admin"));
        }
        self.confirm(uid, password, "user.profile.delete.wrong-password")?;
        self.db.write(|d| {
            // 算密码的时候可能刚被升成管理员
            if d.users.get(uid).is_some_and(User::is_admin) {
                return Err(Refusal::new("user.profile.delete.admin"));
            }
            remove_user(d, uid);
            Ok(())
        })
    }

    /// 设头像，0 是换回默认的。
    pub fn set_avatar(&self, user: &User, tid: u64) -> Result<(), Refusal> {
        self.db.write(|d| {
            if tid != 0 {
                let texture = d.textures.get(tid).ok_or_else(|| Refusal::new("skinlib.non-existent"))?;
                if texture.kind.is_cape() {
                    return Err(Refusal::new("user.profile.avatar.wrong-type"));
                }
                if !texture.public && texture.uploader != user.id && !user.is_admin() {
                    return Err(Refusal::new("skinlib.show.private"));
                }
            }
            d.users.update(user.id, |u| u.avatar = tid);
            Ok(())
        })
    }

    pub fn toggle_dark_mode(&self, uid: u64) -> Result<(), Refusal> {
        self.db.write(|d| {
            d.users.update(uid, |u| u.is_dark_mode = !u.is_dark_mode);
            Ok(())
        })
    }

    // ---- 角色 ----

    pub fn player_json(&self, p: &Player) -> Value {
        json!({
            "pid": p.id, "uid": p.uid, "name": p.name, "tid_skin": p.tid_skin, "tid_cape": p.tid_cape,
            "last_modified": self.time_text(p.last_modified),
        })
    }

    pub fn players_json(&self, uid: u64) -> Value {
        self.db.read(|d| d.players.find(&PlayerKey::Owner(uid)).map(|p| self.player_json(p)).collect())
    }

    pub fn player(&self, pid: u64) -> Option<Player> {
        self.db.read(|d| d.players.get(pid).cloned())
    }

    /// 只能动自己的角色。
    pub fn own_player_of(&self, uid: u64, pid: u64) -> Result<Player, Refusal> {
        self.db.read(|d| own_player(d, uid, pid))
    }

    pub fn delete_player(&self, uid: u64, pid: u64) -> Result<String, Refusal> {
        let name = self.db.write(|d| {
            let name = own_player(d, uid, pid)?.name;
            if remove_player(d, pid) && d.opt_bool("return_score") {
                let refund = d.opt_int("score_per_player");
                d.users.update(uid, |u| u.score += refund);
            }
            Ok(name)
        })?;
        self.drop_certificate(pid);
        Ok(name)
    }

    /// 把衣柜里的材质设给角色，`None` 的不动。
    pub fn dress_player(&self, uid: u64, pid: u64, skin: Option<u64>, cape: Option<u64>) -> Result<Player, Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            own_player(d, uid, pid)?;
            for tid in [skin, cape].into_iter().flatten() {
                if d.textures.get(tid).is_none() {
                    return Err(Refusal::new("skinlib.non-existent"));
                }
                if !in_closet(d, uid, tid) {
                    return Err(Refusal::new("user.closet.remove.non-existent"));
                }
            }
            d.players.update(pid, |p| {
                p.tid_skin = skin.unwrap_or(p.tid_skin);
                p.tid_cape = cape.unwrap_or(p.tid_cape);
                p.last_modified = now;
            });
            d.players.get(pid).cloned().ok_or_else(no_user)
        })
    }

    pub fn undress_player(&self, uid: u64, pid: u64, skin: bool, cape: bool) -> Result<Player, Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            own_player(d, uid, pid)?;
            d.players.update(pid, |p| {
                if skin {
                    p.tid_skin = 0;
                }
                if cape {
                    p.tid_cape = 0;
                }
                p.last_modified = now;
            });
            d.players.get(pid).cloned().ok_or_else(no_user)
        })
    }

    // ---- 举报 ----

    pub fn report(&self, user: &User, tid: u64, reason: &str) -> Result<(), Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            let missing = || Refusal::new("validation.exists").arg("attribute", "tid").status(422);
            let uploader = d.textures.get(tid).ok_or_else(missing)?.uploader;
            if d.reports.find(&ReportKey::Reporter(user.id)).any(|r| r.tid == tid) {
                return Err(Refusal::new("skinlib.report.duplicate"));
            }
            let score = d.opt_int("reporter_score_modification");
            if score < 0 && d.users.get(user.id).is_none_or(|u| u.score < -score) {
                return Err(Refusal::new("skinlib.upload.lack-score"));
            }
            d.users.update(user.id, |u| u.score += score);
            d.reports.insert(Report {
                id: 0,
                tid,
                uploader,
                reporter: user.id,
                reason: reason.into(),
                status: ReportStatus::Pending,
                report_at: now,
            });
            Ok(())
        })
    }

    pub fn report_json(&self, r: &Report) -> Value {
        json!({
            "id": r.id, "tid": r.tid, "uploader": r.uploader, "reporter": r.reporter, "reason": r.reason,
            "status": r.status, "report_at": self.time_text(r.report_at),
        })
    }

    /// 用户自己提交的，新的在前。
    pub fn own_reports(&self, uid: u64, page: usize) -> Value {
        self.db.read(|d| {
            let mut found: Vec<&Report> = d.reports.find(&ReportKey::Reporter(uid)).collect();
            found.reverse();
            paginate(&found, page, 10, |r| self.report_json(r))
        })
    }

    /// 处理举报，返回处理完的状态。积分只在第一次处理时结算。
    pub fn review(&self, admin: &User, id: u64, action: Review) -> Result<(ReportStatus, &'static str), Refusal> {
        let now = self.clock.now();
        let mut hash = None;
        let done = self.db.write(|d| {
            let report = d.reports.get(id).cloned().ok_or_else(|| Refusal::new("errors.http.msg-404").status(404))?;
            let finish = |d: &mut Data, status| d.reports.update(id, |r| r.status = status);
            match action {
                Review::Reject => {
                    let score = d.opt_int("reporter_score_modification");
                    if score > 0 && report.status == ReportStatus::Pending {
                        d.users.update(report.reporter, |u| u.score -= score);
                    }
                    finish(d, ReportStatus::Rejected);
                    return Ok((ReportStatus::Rejected, "general.op-success"));
                }
                Review::Delete => match d.textures.get(report.tid).map(|t| t.hash.clone()) {
                    Some(h) => {
                        remove_texture(d, report.tid, now);
                        hash = Some(h);
                    }
                    None => {
                        return_score(d, &report);
                        finish(d, ReportStatus::Resolved);
                        return Ok((ReportStatus::Resolved, "general.texture-deleted"));
                    }
                },
                Review::Ban => {
                    let uploader = d.users.get(report.uploader).ok_or_else(no_user)?;
                    if admin.permission <= uploader.permission {
                        return Err(Refusal::new("admin.users.operations.no-permission"));
                    }
                    ban(d, report.uploader);
                }
            }
            return_score(d, &report);
            if report.status == ReportStatus::Pending {
                let reward = d.opt_int("reporter_reward_score");
                d.users.update(report.reporter, |u| u.score += reward);
            }
            finish(d, ReportStatus::Resolved);
            Ok((ReportStatus::Resolved, "general.op-success"))
        });
        if done.is_ok()
            && let Some(hash) = hash
        {
            self.sweep_file(&hash);
        }
        done
    }

    // ---- 通知 ----

    /// 没读的通知，新的在前。
    pub fn unread(&self, uid: u64) -> Value {
        self.db.read(|d| {
            let unread: Vec<&Notice> = d.notices.find(&uid).filter(|n| n.read_at.is_none()).collect();
            unread.iter().rev().map(|n| json!({ "id": n.id, "title": n.title })).collect()
        })
    }

    pub fn read_notice(&self, uid: u64, id: u64) -> Result<Notice, Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            let notice = d.notices.get(id).filter(|n| n.uid == uid).cloned();
            let notice = notice.ok_or_else(|| Refusal::new("errors.http.msg-404").status(404))?;
            if notice.read_at.is_none() {
                d.notices.update(id, |n| n.read_at = Some(now));
            }
            Ok(notice)
        })
    }
}

/// 查是不是自己的角色。要改的时候在写锁里查：角色可能刚被管理员转给别人。
fn own_player(d: &Data, uid: u64, pid: u64) -> Result<Player, Refusal> {
    let player = d.players.get(pid).ok_or_else(|| Refusal::new("general.unexistent-user").status(404))?;
    if player.uid == uid { Ok(player.clone()) } else { Err(Refusal::new("admin.players.no-permission").status(403)) }
}

/// 封禁，一起退出网页和游戏。
pub(crate) fn ban(d: &mut Data, uid: u64) {
    d.users.update(uid, |u| u.permission = Permission::Banned);
    revoke_tokens(d, uid);
    drop_sessions(d, uid);
}

/// 删角色，绑着它的令牌一起吊销。
pub(crate) fn remove_player(d: &mut Data, pid: u64) -> bool {
    super::players::revoke_bound(d, pid);
    d.players.remove(pid)
}
