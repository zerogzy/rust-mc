//! 专用服务器接命令引擎（openspec 变更 commands-admin，design.md D6）：控制台和玩家发的命令都从这里走。

use protocol::game::commands::ClientboundTransfer;
use protocol::game::entity::ClientboundEntityEvent;
use protocol::{GameProfile, Uuid, is_valid_player_name};
use sim::commands::{Ban, NameAndId, Outcome, ServerHost};
use sim::gamerules::Rule;
use sim::hooks::command::{Feedback, PermissionLevel, Text};
use std::time::{Duration, Instant};

use super::accounts::Accounts;
use super::{DedicatedServer, Online, State, query};
use crate::chat;
use crate::lists::{BanDetails, IpBanListEntry, StoredUserEntry, UserBanListEntry, UserWhiteListEntry};
use crate::properties::DedicatedServerProperties;
use crate::words::{self, Words};

/// `entity_event` 里 0 级的编号，后面依次是 1～4 级（`PlayerList.sendPlayerPermissionLevel`）。
const PERMISSION_EVENT: u8 = 24;

/// 玩家发 `stop` 后隔这么久才停：断开时还在排队的话会被丢掉，要让他先收到反馈。
const STOP_NOTICE: Duration = Duration::from_millis(250);

pub(super) fn permission(level: u8) -> PermissionLevel {
    use PermissionLevel::*;
    [All, Moderators, Gamemasters, Admins, Owners][level.min(4) as usize]
}

/// 出错的那句和出错的位置写成一行，别的一条一行。
fn console_lines(words: &Words, out: &Outcome) -> Vec<String> {
    let texts: Vec<_> = out.feedback.iter().map(|(Feedback::Success(t) | Feedback::Failure(t))| words::show(words, t)).collect();
    match out.error.as_ref().is_some_and(|e| e.at.is_some()) {
        true => vec![texts.join("：")],
        false => texts,
    }
}

fn profile(who: &NameAndId) -> GameProfile {
    GameProfile { id: Uuid(who.id), name: who.name.clone(), properties: Vec::new() }
}

impl DedicatedServer {
    /// 执行控制台的一行，返回要显示的行。
    pub fn execute_console(&mut self, line: &str) -> Vec<String> {
        let line = line.trim();
        let line = line.strip_prefix('/').unwrap_or(line);
        if line.is_empty() {
            return Vec::new();
        }
        // 不是游戏命令，不进命令树，玩家发不了
        if let Some(args) = line.strip_prefix("account").filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            return self.state.account_command(args);
        }
        self.progress.command(line);
        let out = self.level.game.execute_console(line, &mut self.level.edit, &mut self.state);
        self.after_commands();
        self.server.chat(&mut self.level.game);
        self.halt_if_asked();
        console_lines(&self.state.words, &out)
    }

    /// 执行远程控制台的一行，返回要回给它的字：几条反馈直接接在一起，中间不加东西（`RconConsoleSource`）。
    fn execute_rcon(&mut self, line: &str) -> String {
        let line = line.strip_prefix('/').unwrap_or(line);
        self.progress.command(line);
        let out = self.level.game.execute_rcon(line, &mut self.level.edit, &mut self.state);
        self.after_commands();
        self.server.chat(&mut self.level.game);
        out.feedback.iter().map(|(Feedback::Success(t) | Feedback::Failure(t))| words::show(&self.state.words, t)).collect()
    }

    /// 远程控制台和查询协议，每刻收发一次。
    pub(super) fn remote(&mut self) {
        // 执行命令要借整个服务器，先拿出来
        if let Some(mut rcon) = self.rcon.take() {
            rcon.poll(|line| self.execute_rcon(line));
            self.rcon = Some(rcon);
        }
        if let Some(query) = &self.query {
            let p = &self.state.properties;
            query.poll(|| query::Info {
                motd: p.motd.clone(),
                world: p.level_name.clone(),
                players: self.state.online.iter().map(|p| p.profile.name.clone()).collect(),
                max_players: p.max_players,
                port: self.quic_addr().map_or(p.server_port, |a| a.port()),
            });
        }
    }

    /// 办玩家发来的聊天、命令和补全。
    pub(super) fn requests(&mut self) {
        let was_stopping = self.state.stop_at.is_some();
        self.guard_spawn();
        self.server.requests_on(&mut self.level.game, &mut self.level.edit, Some(&mut self.state));
        if !was_stopping {
            self.state.stop_at = self.state.stop_at.map(|at| at + STOP_NOTICE);
        }
        self.after_commands();
    }

    /// 出生点附近谁不能动（`isUnderSpawnProtection`）：一个管理员也没有时不保护。
    fn guard_spawn(&mut self) {
        let radius = self.state.properties.spawn_protection;
        let game = &mut self.level.game;
        let area = game.world_spawn.map(|at| (at, radius)).filter(|_| radius > 0 && !self.state.player_list.ops.is_empty());
        for p in &self.state.online {
            let guard = area.filter(|_| !self.state.player_list.ops.contains(&p.profile));
            game.as_player(p.id, |g| g.hands_on.guard = guard);
        }
    }

    /// 冲刺完了：说在日志里，也告诉在线的管理员（`finishTickSprint` 以服务器的名义 `sendSuccess(…, true)`）。
    pub(super) fn report_sprint(&mut self) {
        let lv = &mut self.level.game.lv;
        let Some((per_second, per_tick)) = lv.tick.report.take() else { return };
        let message = Text::with("commands.tick.sprint.report", vec![Text::Literal(per_second.to_string()), Text::Literal(per_tick)]);
        self.state.log(message.clone());
        if !self.state.console_informs_admins() || !lv.game_rules.on(Rule::SEND_COMMAND_FEEDBACK) {
            return;
        }
        let line = chat::component(&Text::with("chat.type.admin", vec![Text::literal("Server"), message]));
        for p in &self.state.online {
            if self.state.player_list.is_op(&p.profile) {
                let _ = p.connection.send(chat::system(line.clone()));
            }
        }
    }

    /// 命令执行时世界和名单各借着一半，对方那一半的事留到这里：改了管理员的换权限，要存盘的存。
    fn after_commands(&mut self) {
        for p in &self.state.online {
            let level = permission(self.state.player_list.permission_level(&p.profile));
            self.level.game.as_player(p.id, |g| g.op = Some(level));
        }
        if std::mem::take(&mut self.state.save_world) {
            self.level.save();
        }
    }
}

impl State {
    /// 管自己带着的账号服务器。返回当场能说的；做完的回答在后面的刻里写进日志。
    fn account_command(&mut self, args: &str) -> Vec<String> {
        let Some(accounts) = &self.accounts else {
            return vec!["没有带账号服务器：在 server.properties 里写 online-mode=true 和 rmc-account-server=embedded，再重启".into()];
        };
        match super::accounts::split(args) {
            Err(why) => vec![why],
            Ok(args) if args.is_empty() => Accounts::usage(),
            Ok(args) => {
                accounts.command(args);
                Vec::new()
            }
        }
    }

    /// 告诉这个人他是几级（`PlayerList.sendPlayerPermissionLevel`）；不在线就不用。能用的命令由 `sync::commands` 发。
    pub(super) fn send_permission_level(&mut self, id: Uuid) {
        let Some(p) = self.online.iter().find(|p| p.profile.id == id) else { return };
        let level = self.player_list.permission_level(&p.profile).min(4);
        let _ = p.connection.send(ClientboundEntityEvent { entity_id: p.id as i32, event_id: PERMISSION_EVENT + level });
    }

    pub(super) fn permission_of(&mut self, who: &GameProfile) -> PermissionLevel {
        permission(self.player_list.permission_level(who))
    }

    fn online_by_id(&self, id: u128) -> Option<&Online> {
        self.online.iter().find(|p| p.profile.id.0 == id)
    }

    /// 改 `server.properties` 里的一项。
    fn store_property(&mut self, key: &str, value: &str) {
        if let Err(e) = DedicatedServerProperties::store_value(&self.dir.join("server.properties"), key, value) {
            self.warn(format!("{key}={value} 没能写进 server.properties：{e}"));
        }
    }
}

impl ServerHost for State {
    /// 照 `CachedUserNameToIdResolver.get`：缓存 → 账号服务器；没有账号服务器时是离线的 UUID。
    /// 离线时名字先变成小写，原版就是这样：没进来过的 `Alice` 得到的是 `alice` 的 UUID。
    fn find_profile(&mut self, name: &str) -> Option<NameAndId> {
        let found = self.names.get(name).or_else(|| {
            let found = match &self.account_server {
                None => GameProfile::offline(&name.to_lowercase()),
                Some(_) if !is_valid_player_name(name) => return None,
                Some(server) => match server.get().and_then(|s| s.0.profiles_by_name(&[name])) {
                    Ok(list) => list.into_iter().next().map(|p| GameProfile { id: p.id, name: p.name, properties: Vec::new() })?,
                    Err(e) => {
                        self.warn(format!("向账号服务器查 {name} 失败：{e}"));
                        return None;
                    }
                },
            };
            self.names.add(&found);
            Some(found)
        })?;
        Some(NameAndId { id: found.id.0, name: found.name })
    }

    /// 双栈套接字上的 IPv4 写成 a.b.c.d，和登录时查名单的写法一样。
    fn address(&self, id: u128) -> Option<String> {
        let ip = self.online_by_id(id)?.connection.transport().info().ip;
        Some(ip.map_or_else(|| "<unknown>".into(), |ip| ip.to_canonical().to_string()))
    }

    fn disconnect(&mut self, id: u128, reason: Text) {
        if let Some(p) = self.online_by_id(id) {
            p.connection.disconnect(chat::component(&reason));
        }
    }

    fn transfer(&mut self, id: u128, host: &str, port: i32) {
        if let Some(p) = self.online_by_id(id) {
            let _ = p.connection.send(ClientboundTransfer { host: host.to_owned(), port });
        }
    }

    fn tell(&mut self, id: u128, message: Text) {
        if let Some(p) = self.online_by_id(id) {
            let _ = p.connection.send(chat::system(chat::component(&message)));
        }
    }

    fn log(&mut self, message: Text) {
        self.info(words::show(&self.words, &message));
    }

    fn bans(&mut self) -> Vec<Ban> {
        self.player_list.bans.entries().iter().map(|e| ban(e.user.name.clone(), &e.ban)).collect()
    }

    fn is_banned(&mut self, who: &NameAndId) -> bool {
        self.player_list.bans.contains(&profile(who))
    }

    fn ban(&mut self, who: &NameAndId, source: &str, reason: Option<&str>) {
        self.player_list.bans.add(UserBanListEntry { user: profile(who), ban: BanDetails::new(Some(source), None, reason) });
    }

    fn pardon(&mut self, who: &NameAndId) {
        self.player_list.bans.remove(&profile(who));
    }

    fn ip_bans(&mut self) -> Vec<Ban> {
        self.player_list.ip_bans.entries().iter().map(|e| ban(e.ip.clone(), &e.ban)).collect()
    }

    fn is_ip_banned(&mut self, ip: &str) -> bool {
        self.player_list.ip_bans.contains(&ip.to_owned())
    }

    fn ban_ip(&mut self, ip: &str, source: &str, reason: Option<&str>) {
        self.player_list.ip_bans.add(IpBanListEntry { ip: ip.to_owned(), ban: BanDetails::new(Some(source), None, reason) });
    }

    fn pardon_ip(&mut self, ip: &str) {
        self.player_list.ip_bans.remove(&ip.to_owned());
    }

    fn is_op(&mut self, who: &NameAndId) -> bool {
        self.player_list.is_op(&profile(who))
    }

    fn op(&mut self, who: &NameAndId) {
        self.player_list.op(&profile(who), self.properties.op_permission_level);
        self.send_permission_level(Uuid(who.id));
    }

    fn deop(&mut self, who: &NameAndId) {
        self.player_list.deop(&profile(who));
        self.send_permission_level(Uuid(who.id));
    }

    fn using_white_list(&self) -> bool {
        self.player_list.using_whitelist
    }

    fn set_using_white_list(&mut self, on: bool) {
        self.player_list.using_whitelist = on;
        self.properties.white_list = on;
        self.store_property("white-list", &on.to_string());
    }

    fn enforce_white_list(&self) -> bool {
        self.properties.enforce_whitelist
    }

    fn white_list(&self) -> Vec<String> {
        self.player_list.whitelist.entries().iter().map(|e| e.user().name.clone()).collect()
    }

    fn is_white_listed(&mut self, who: &NameAndId) -> bool {
        self.player_list.whitelist.contains(&profile(who))
    }

    fn white_list_add(&mut self, who: &NameAndId) {
        self.player_list.whitelist.add(UserWhiteListEntry { user: profile(who) });
    }

    fn white_list_remove(&mut self, who: &NameAndId) {
        self.player_list.whitelist.remove(&profile(who));
    }

    fn reload_white_list(&mut self) {
        self.player_list.whitelist.reload();
    }

    /// 名单和名字缓存当场写。世界正借着，命令执行完马上交给后台写；写不成的记进日志。
    fn save_everything(&mut self, _flush: bool) -> bool {
        self.save_world = true;
        self.player_list.save() & self.names.save()
    }

    fn set_auto_save(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.auto_save, on) != on
    }

    fn set_idle_timeout(&mut self, minutes: i32) {
        self.properties.player_idle_timeout = minutes;
        self.idle_timeout = Some(Duration::from_secs(minutes.max(0) as u64 * 60)).filter(|d| !d.is_zero());
        self.store_property("player-idle-timeout", &minutes.to_string());
    }

    fn halt(&mut self) {
        self.stop_at = Some(Instant::now());
    }

    fn player_limit(&self) -> i32 {
        self.properties.max_players
    }

    fn console_informs_admins(&self) -> bool {
        self.properties.broadcast_console_to_ops
    }

    fn rcon_informs_admins(&self) -> bool {
        self.properties.broadcast_rcon_to_ops
    }
}

fn ban(name: String, details: &BanDetails) -> Ban {
    Ban { name, source: details.source.clone(), reason: details.reason.clone() }
}
