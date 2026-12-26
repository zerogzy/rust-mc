//! 角色：名字的规则、添加、改名。照 blessing-skin 的 `PlayerController`、`Rules\PlayerName`。

use super::{Refusal, Site};
use crate::db::Data;
use crate::model::{Player, PlayerKey, TokenKey, fold};
use crate::{options, secret};

/// 名字合不合站点的规则、有没有人用。`except` 是正在改名的那个角色。
pub(crate) fn check_name(d: &Data, name: &str, except: u64) -> Result<(), Refusal> {
    let field = |key| Refusal::new(key).arg("attribute", "name").status(422);
    let (min, max) = (d.opt_int("player_name_length_min"), d.opt_int("player_name_length_max"));
    if !follows_rule(d, name) {
        let key = match d.opt("player_name_rule") {
            "official" => "user.player.player-name-rule.official",
            "cjk" => "user.player.player-name-rule.cjk",
            "utf8" => "user.player.player-name-rule.utf8",
            _ => "user.player.player-name-rule.custom",
        };
        return Err(field(key));
    }
    let length = name.chars().count() as i64;
    if length < min {
        return Err(field("validation.min.string").arg("min", min));
    }
    if length > max {
        return Err(field("validation.max.string").arg("max", max));
    }
    match d.players.one(&PlayerKey::Name(fold(name))) {
        Some(player) if player.id != except => Err(field("validation.unique")),
        _ => Ok(()),
    }
}

fn follows_rule(d: &Data, name: &str) -> bool {
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    // 不管什么规则，控制字符都不行：名字要进日志、网址和游戏的包
    if name.is_empty() || name.chars().any(char::is_control) {
        return false;
    }
    match d.opt("player_name_rule") {
        "official" => name.chars().all(word),
        "cjk" => name.chars().all(|c| word(c) || c == '§' || ('\u{4e00}'..='\u{9fff}').contains(&c)),
        "utf8" => !name.contains(char::is_whitespace),
        _ => match d.opt("custom_player_name_regexp") {
            "" => true,
            text => options::php_regex(text).is_some_and(|r| r.is_match(name)),
        },
    }
}

/// 照站点设置的算法给一个没人用的 UUID。
fn new_uuid(d: &Data, name: &str, except: u64) -> String {
    let free = |uuid: &String| d.players.find(&PlayerKey::Uuid(uuid.clone())).all(|p| p.id == except);
    if d.opt("ygg_uuid_algorithm") == "v3" {
        let uuid = secret::uuid_offline(name);
        if free(&uuid) {
            return uuid;
        }
    }
    secret::uuid_v4()
}

/// 建角色，名字已经查过。
pub(crate) fn create(d: &mut Data, uid: u64, name: &str, now: i64) -> u64 {
    let uuid = new_uuid(d, name, 0);
    d.players.insert(Player { uid, name: name.into(), uuid, last_modified: now, ..Player::default() })
}

/// 改名，名字已经查过。绑着它的令牌要刷新一次才能再用。
pub(crate) fn rename(d: &mut Data, pid: u64, name: &str, now: i64) {
    let uuid = (d.opt("ygg_uuid_algorithm") == "v3").then(|| new_uuid(d, name, pid));
    d.players.update(pid, |p| {
        p.name = name.into();
        p.last_modified = now;
        if let Some(uuid) = uuid {
            p.uuid = uuid;
        }
    });
    let bound: Vec<u64> = d.tokens.find(&TokenKey::Player(pid)).map(|t| t.id).collect();
    for id in bound {
        d.tokens.update(id, |t| t.stale = true);
    }
}

/// 吊销绑着这个角色的令牌。
pub(crate) fn revoke_bound(d: &mut Data, pid: u64) {
    let bound: Vec<u64> = d.tokens.find(&TokenKey::Player(pid)).map(|t| t.id).collect();
    for id in bound {
        d.tokens.remove(id);
    }
}

impl Site {
    /// 给用户加一个角色，扣积分，返回角色编号。
    pub fn add_player(&self, uid: u64, name: &str) -> Result<u64, Refusal> {
        let now = self.clock.now();
        self.db.write(|d| {
            check_name(d, name, 0)?;
            let cost = d.opt_int("score_per_player");
            let user = d.users.get(uid).ok_or_else(|| Refusal::new("admin.users.operations.non-existent"))?;
            if user.score < cost {
                return Err(Refusal::new("user.player.add.lack-score").code(7));
            }
            d.users.update(uid, |u| u.score -= cost);
            Ok(create(d, uid, name, now))
        })
    }

    pub fn rename_player(&self, pid: u64, name: &str) -> Result<(), Refusal> {
        let now = self.clock.now();
        let done = self.db.write(|d| {
            if d.players.get(pid).is_none() {
                return Err(Refusal::new("yggdrasil.exceptions.player.not-existed"));
            }
            check_name(d, name, pid)?;
            rename(d, pid, name, now);
            Ok(())
        });
        // 证书签的是 UUID，改名可能换了 UUID
        self.drop_certificate(pid);
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::NewUser;
    use crate::site::testing::site;

    #[test]
    fn name_rules() {
        let site = site();
        let ok = |name: &str| site.db.read(|d| check_name(d, name, 0)).is_ok();
        assert!(ok("Steve_1"));
        for bad in ["ab", "abcdefghijklmnopq", "史蒂夫", "a b c", "a-b", ""] {
            assert!(!ok(bad), "{bad}");
        }
        site.set_option("player_name_rule", "cjk").unwrap();
        assert!(ok("史蒂夫") && !ok("ス蒂夫"));
        site.set_option("player_name_rule", "utf8").unwrap();
        assert!(ok("ス蒂夫-") && !ok("a b c") && !ok("a\u{7}bc"));
        site.set_option("player_name_rule", "custom").unwrap();
        assert!(ok("a b c"));
        site.set_option("custom_player_name_regexp", "/^x[a-z]+$/i").unwrap();
        assert!(ok("Xabc") && !ok("abc"));
    }

    #[test]
    fn adding_costs_score() {
        let site = site();
        let user = NewUser { email: "a@x.com", password: "password1", nickname: "n", player: None, ip: None };
        let uid = site.register(user).unwrap();
        for i in 0..10 {
            site.add_player(uid, &format!("P_{i}")).unwrap();
        }
        assert_eq!(site.add_player(uid, "P_10").unwrap_err().key, "user.player.add.lack-score");
        site.db.read(|d| assert_eq!((d.players.len(), d.users.get(uid).unwrap().score), (10, 0)));
    }

    #[test]
    fn taken_offline_uuid_gets_a_random_one() {
        let site = site();
        let user = NewUser { email: "a@x.com", password: "password1", nickname: "n", player: Some("Steve"), ip: None };
        let uid = site.register(user).unwrap();
        // 先随机、改名不换 UUID，再切回离线算法建同名的
        site.set_option("ygg_uuid_algorithm", "v4").unwrap();
        site.rename_player(1, "Other").unwrap();
        site.set_option("ygg_uuid_algorithm", "v3").unwrap();
        let pid = site.add_player(uid, "Steve").unwrap();
        site.db.read(|d| {
            assert_eq!(d.players.get(1).unwrap().uuid, secret::uuid_offline("Steve"));
            assert_eq!(&d.players.get(pid).unwrap().uuid[12..13], "4");
        });
    }
}
