//! 专用服务器给命令引擎的一面（openspec 变更 commands-admin，design.md D1）：名单、连接、存盘、停服。
//! 命令的判断、次序、反馈都在 `cmd/admin.rs`，这里只有读写。引擎里没有服务器，所以是一个接口，由 `server` 实现。

use super::exec::Ctx;
use super::source::Source;
use crate::gamerules::Rule;
use crate::hooks::command::Text;

/// 一个玩家的编号和名字（`NameAndId`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameAndId {
    pub id: u128,
    pub name: String,
}

/// 封禁名单里的一条（`BanListEntry`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ban {
    /// 玩家的名字或者 IP（`getDisplayName`）。
    pub name: String,
    pub source: String,
    pub reason: Option<String>,
}

/// `MinecraftServer` 和 `PlayerList` 里管理命令要的那部分。改名单的当场存盘。
pub trait ServerHost {
    /// 按名字找，不分大小写，不在线也找得到（`UserNameToIdResolver.get`）。
    fn find_profile(&mut self, name: &str) -> Option<NameAndId>;
    /// 在线玩家的地址（`ServerPlayer.getIpAddress`）。
    fn address(&self, id: u128) -> Option<String>;
    fn disconnect(&mut self, id: u128, reason: Text);
    /// 让玩家换到别的服务器。
    fn transfer(&mut self, id: u128, host: &str, port: i32);
    /// 给一个玩家一条系统消息。
    fn tell(&mut self, id: u128, message: Text);
    /// 记进服务器的日志。
    fn log(&mut self, message: Text);

    fn bans(&mut self) -> Vec<Ban>;
    fn is_banned(&mut self, who: &NameAndId) -> bool;
    fn ban(&mut self, who: &NameAndId, source: &str, reason: Option<&str>);
    fn pardon(&mut self, who: &NameAndId);

    fn ip_bans(&mut self) -> Vec<Ban>;
    fn is_ip_banned(&mut self, ip: &str) -> bool;
    fn ban_ip(&mut self, ip: &str, source: &str, reason: Option<&str>);
    fn pardon_ip(&mut self, ip: &str);

    fn is_op(&mut self, who: &NameAndId) -> bool;
    fn op(&mut self, who: &NameAndId);
    fn deop(&mut self, who: &NameAndId);

    fn using_white_list(&self) -> bool;
    fn set_using_white_list(&mut self, on: bool);
    /// 不在名单里的在线玩家也要踢（`isEnforceWhitelist`）。
    fn enforce_white_list(&self) -> bool;
    fn white_list(&self) -> Vec<String>;
    /// 在不在名单里，不看是不是管理员。
    fn is_white_listed(&mut self, who: &NameAndId) -> bool;
    fn white_list_add(&mut self, who: &NameAndId);
    fn white_list_remove(&mut self, who: &NameAndId);
    fn reload_white_list(&mut self);

    /// 存不了时返回假。
    fn save_everything(&mut self, flush: bool) -> bool;
    /// 本来就是这样时返回假。
    fn set_auto_save(&mut self, on: bool) -> bool;
    /// 0 是不踢。
    fn set_idle_timeout(&mut self, minutes: i32);
    /// 停服务器，执行完命令再停。
    fn halt(&mut self);

    /// 最多几个人（`PlayerList.getMaxPlayers`）；内嵌服务器是 8。
    fn player_limit(&self) -> i32 {
        8
    }
    /// 控制台执行的命令要不要告诉管理员（`shouldInformAdmins`）。
    fn console_informs_admins(&self) -> bool;
    /// 远程控制台执行的命令要不要告诉管理员，不告诉的也不记日志（`shouldRconBroadcast`）。
    fn rcon_informs_admins(&self) -> bool {
        true
    }
    /// 别人连不连得进来；单人没有对局域网开放时是假（`isPublished`）。
    fn is_published(&self) -> bool {
        true
    }
    /// 开着这个世界的人，踢不掉（`isSingleplayerOwner`）。专用服务器没有。
    fn is_owner(&self, _id: u128) -> bool {
        false
    }
}

impl Ctx<'_> {
    /// `sendSuccess(…, true)`：执行者收到以外，还告诉其他在线的管理员（`broadcastToAdmins`）。
    pub fn success_admins(&mut self, s: &Source, key: &'static str, args: Vec<Text>) {
        let message = Text::TranslatableWith { key: key.into(), args };
        self.tell_success(s, message.clone());
        if s.silent || s.traced {
            return;
        }
        let from = s.name(self.cmds, self.host);
        let me = self.sender().filter(|_| !s.console);
        let rules = &self.host.level().game_rules;
        let (feedback, log) = (rules.on(Rule::SEND_COMMAND_FEEDBACK), rules.on(Rule::LOG_ADMIN_COMMANDS));
        let players = if feedback { self.host.players() } else { Vec::new() };
        let Some(server) = self.host.server() else { return };
        let informs = match (s.console, s.rcon) {
            (_, true) => server.rcon_informs_admins(),
            (true, false) => server.console_informs_admins(),
            (false, false) => true,
        };
        if !informs {
            return;
        }
        let line = Text::TranslatableWith { key: "chat.type.admin".into(), args: vec![from, message] };
        for (id, name) in players {
            if Some(id) != me && server.is_op(&NameAndId { id, name }) {
                server.tell(id, line.clone());
            }
        }
        // 控制台自己已经看到了
        if (!s.console || s.rcon) && log {
            server.log(line);
        }
    }
}
