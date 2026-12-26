//! 谁能进来。照 `PlayerList.canPlayerLogin`、`DedicatedPlayerList`。不碰网络。

use std::net::IpAddr;
use std::path::Path;

use protocol::{Component, GameProfile};

use crate::lists::{BanDetails, IpBanList, ServerOpList, ServerOpListEntry, UserBanList, UserWhiteList};

/// 四个名单和它们的开关。管理命令改的就是它，改完当场存盘。
pub struct PlayerList {
    pub ops: ServerOpList,
    pub whitelist: UserWhiteList,
    pub bans: UserBanList,
    pub ip_bans: IpBanList,
    pub using_whitelist: bool,
}

impl PlayerList {
    /// 读 `dir` 下的四个文件，没有的写一份空的。
    pub fn load(dir: &Path, using_whitelist: bool) -> PlayerList {
        PlayerList {
            ops: ServerOpList::load(&dir.join("ops.json")),
            whitelist: UserWhiteList::load(&dir.join("whitelist.json")),
            bans: UserBanList::load(&dir.join("banned-players.json")),
            ip_bans: IpBanList::load(&dir.join("banned-ips.json")),
            using_whitelist,
        }
    }

    /// 不让进的原因。满员由 `protocol` 查（它知道在线几个人），放在最后，次序和原版一样。
    pub fn can_player_login(&mut self, ip: Option<IpAddr>, profile: &GameProfile) -> Option<Component> {
        if let Some(e) = self.bans.get(profile) {
            return Some(banned("multiplayer.disconnect.banned.reason", "multiplayer.disconnect.banned.expiration", &e.ban));
        }
        if !self.is_white_listed(profile) {
            return Some(Component::translatable("multiplayer.disconnect.not_whitelisted"));
        }
        // 双栈套接字上的 IPv4 会写成 ::ffff:a.b.c.d，名单里写的是 a.b.c.d
        let e = self.ip_bans.get(&ip?.to_canonical().to_string())?;
        Some(banned("multiplayer.disconnect.banned_ip.reason", "multiplayer.disconnect.banned_ip.expiration", &e.ban))
    }

    /// 照 `DedicatedPlayerList.isWhiteListed`：管理员不用在名单里。
    pub fn is_white_listed(&mut self, profile: &GameProfile) -> bool {
        !self.using_whitelist || self.is_op(profile) || self.whitelist.contains(profile)
    }

    pub fn is_op(&mut self, profile: &GameProfile) -> bool {
        self.ops.contains(profile)
    }

    /// 照 `ServerOpList.canBypassPlayerLimit`。
    pub fn can_bypass_player_limit(&mut self, profile: &GameProfile) -> bool {
        self.ops.get(profile).is_some_and(|e| e.bypasses_player_limit)
    }

    /// 权限等级，不是管理员的是 0。
    pub fn permission_level(&mut self, profile: &GameProfile) -> u8 {
        self.ops.get(profile).map_or(0, |e| e.level)
    }

    /// 照 `PlayerList.op`：原来能绕过人数上限的还能。
    pub fn op(&mut self, profile: &GameProfile, level: u8) {
        let bypasses_player_limit = self.can_bypass_player_limit(profile);
        self.ops.add(ServerOpListEntry { user: profile.clone(), level, bypasses_player_limit });
    }

    pub fn deop(&mut self, profile: &GameProfile) {
        self.ops.remove(profile);
    }

    /// 四个都存；有存不了的返回假。
    pub fn save(&mut self) -> bool {
        self.ops.save() & self.whitelist.save() & self.bans.save() & self.ip_bans.save()
    }

    /// 取走四个名单积着的日志。
    pub fn take_warnings(&mut self) -> Vec<String> {
        let mut all = self.ops.take_warnings();
        all.extend(self.whitelist.take_warnings());
        all.extend(self.bans.take_warnings());
        all.extend(self.ip_bans.take_warnings());
        all
    }
}

fn banned(reason: &'static str, expiration: &'static str, ban: &BanDetails) -> Component {
    let reason = Component::translatable_with(reason, [ban.reason_message()]);
    match ban.expires {
        Some(date) => reason.append(Component::translatable_with(expiration, [date.format_for_player()])),
        None => reason,
    }
}
