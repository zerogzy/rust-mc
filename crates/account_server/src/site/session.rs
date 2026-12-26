//! 进服验证、查档案、玩家证书。照《Yggdrasil 服务端技术规范》「会话部分」「角色部分」。

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::PoisonError;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::tokens::{YggError, valid_token};
use super::{Refusal, Site};
use crate::db::Data;
use crate::model::{Player, PlayerKey, fold};
use crate::signing::Certificate;

/// `join` 记下的，按 `serverId`。
#[derive(Default)]
pub struct Joins(HashMap<String, Join>);

struct Join {
    player: u64,
    ip: IpAddr,
    at: i64,
}

/// `join` 记多久（规范建议的 30 秒）。
const JOIN_LIFE: i64 = 30;

/// 库里有用的只有角色；签名要用的地址由 HTTP 那一层给。
pub struct Profile {
    pub player: Player,
    skin: Option<(String, &'static str)>,
    cape: Option<String>,
}

impl Profile {
    fn of(d: &Data, player: &Player) -> Profile {
        let skin = d.textures.get(player.tid_skin).map(|t| (t.hash.clone(), t.kind.model()));
        let cape = d.textures.get(player.tid_cape).map(|t| t.hash.clone());
        Profile { player: player.clone(), skin, cape }
    }
}

/// 只有 `id` 和 `name` 的角色信息。
pub fn brief(player: &Player) -> Value {
    json!({ "id": player.uuid, "name": player.name })
}

impl Site {
    pub fn join(&self, access: &str, uuid: &str, server_id: &str, ip: IpAddr) -> Result<(), YggError> {
        let now = self.clock.now();
        let player = self.db.read(|d| {
            let token = valid_token(d, access, now)?;
            match d.players.get(token.player) {
                Some(p) if p.uuid == uuid => Ok(p.id),
                _ => Err(YggError::invalid_token()),
            }
        })?;
        let mut joins = self.joins.lock().unwrap_or_else(PoisonError::into_inner);
        joins.0.retain(|_, j| now - j.at < JOIN_LIFE);
        joins.0.insert(server_id.into(), Join { player, ip: ip.to_canonical(), at: now });
        Ok(())
    }

    /// 没进过、对不上返回 `None`。
    pub fn has_joined(&self, name: &str, server_id: &str, ip: Option<IpAddr>) -> Option<Profile> {
        let now = self.clock.now();
        let player = {
            let joins = self.joins.lock().unwrap_or_else(PoisonError::into_inner);
            let join = joins.0.get(server_id).filter(|j| now - j.at < JOIN_LIFE)?;
            if ip.is_some_and(|ip| ip.to_canonical() != join.ip) {
                return None;
            }
            join.player
        };
        self.db.read(|d| {
            let player = d.players.get(player).filter(|p| p.name == name)?;
            d.users.get(player.uid).filter(|u| !u.is_banned())?;
            Some(Profile::of(d, player))
        })
    }

    pub fn profile(&self, uuid: &str) -> Option<Profile> {
        self.db.read(|d| d.players.one(&PlayerKey::Uuid(uuid.into())).map(|p| Profile::of(d, p)))
    }

    /// 按名字找角色，不分大小写。
    pub fn player_by_name(&self, name: &str) -> Option<Player> {
        self.db.read(|d| d.players.one(&PlayerKey::Name(fold(name))).cloned())
    }

    /// 按名字批量找，去掉重复的和没有的。
    pub fn players_by_name(&self, names: &[String]) -> Result<Vec<Player>, YggError> {
        let mut folded: Vec<String> = names.iter().map(|n| fold(n)).collect();
        folded.sort();
        folded.dedup();
        self.db.read(|d| {
            let max = d.opt_int("ygg_search_profile_max");
            if folded.len() as i64 > max {
                return Err(YggError::forbidden(Refusal::new("yggdrasil.exceptions.player.query-max").arg("count", max)));
            }
            Ok(folded.into_iter().filter_map(|n| d.players.one(&PlayerKey::Name(n)).cloned()).collect())
        })
    }

    /// 完整的档案。`site_url` 是材质网址的开头，末尾没有斜杠。
    pub fn profile_json(&self, profile: &Profile, site_url: &str, signed: bool) -> Value {
        let mut textures = serde_json::Map::new();
        let url = |hash: &str| format!("{site_url}/textures/{hash}");
        if let Some((hash, model)) = &profile.skin {
            let mut skin = json!({ "url": url(hash) });
            // 照插件：普通手臂不写，原版也只认 `slim`
            if *model == "slim" {
                skin["metadata"] = json!({ "model": "slim" });
            }
            textures.insert("SKIN".into(), skin);
        }
        if let Some(hash) = &profile.cape {
            textures.insert("CAPE".into(), json!({ "url": url(hash) }));
        }
        let mut value = json!({
            "timestamp": self.clock.now_ms(),
            "profileId": profile.player.uuid,
            "profileName": profile.player.name,
            "textures": textures,
        });
        if signed {
            value["signatureRequired"] = json!(true);
        }
        let property = |name: &str, value: String| {
            let mut p = json!({ "name": name, "value": value });
            if signed {
                p["signature"] = json!(self.key.sign(value.as_bytes()));
            }
            p
        };
        json!({
            "id": profile.player.uuid,
            "name": profile.player.name,
            "properties": [
                property("textures", STANDARD.encode(value.to_string())),
                property("uploadableTextures", "skin,cape".into()),
            ],
        })
    }

    /// 令牌绑定的角色的证书。到了能换的时候才换新的。
    pub fn certificate(&self, access: &str) -> Result<Certificate, YggError> {
        let now = self.clock.now();
        let player = self.db.read(|d| {
            let token = valid_token(d, access, now).map_err(|_| YggError::unauthorized())?;
            d.players.get(token.player).cloned().ok_or_else(YggError::unauthorized)
        })?;
        let certificates = || self.certificates.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = certificates().get(&player.id).filter(|c| now < c.refreshed_after) {
            return Ok(kept.clone());
        }
        // 生成要几百毫秒，不占着锁；两个请求同时来的，后写的那份留下，两份都能用
        let fresh = Certificate::issue(&self.key, &player.uuid, now);
        let mut kept = certificates();
        kept.retain(|_, c| now < c.refreshed_after);
        kept.insert(player.id, fresh.clone());
        Ok(fresh)
    }

    pub(super) fn drop_certificate(&self, pid: u64) {
        self.certificates.lock().unwrap_or_else(PoisonError::into_inner).remove(&pid);
    }
}
