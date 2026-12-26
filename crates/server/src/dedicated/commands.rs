//! 专用服务器接命令引擎（openspec 变更 commands-admin，design.md D6）：控制台和玩家发的命令都从这里走。

use glam::{DVec3, IVec3};
use protocol::game::commands::ClientboundTransfer;
use protocol::game::entity::ClientboundEntityEvent;
use protocol::{AnyPacket, Component, GameProfile, Uuid, is_valid_player_name};
use sim::commands::share::SharedTree;
use sim::commands::{Ban, Commands, Host, Me, NameAndId, Outcome, ServerHost, TitleCmd};
use sim::hooks::command::{Feedback, PermissionLevel, Text};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::Mobs;
use sim::place::Edits;
use sim::player::{GameMode, Player};
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::BlockId;

use super::accounts::Accounts;
use super::{Online, State};
use crate::chat;
use crate::lists::{BanDetails, IpBanListEntry, StoredUserEntry, UserBanListEntry, UserWhiteListEntry};
use crate::properties::DedicatedServerProperties;
use crate::words;

/// 没有世界也用得了的命令。别的在替身世界上会"成功"而什么都没发生，所以不执行。
const WITHOUT_WORLD: [&str; 17] = [
    "ban", "ban-ip", "banlist", "deop", "help", "kick", "list", "op", "pardon", "pardon-ip", "save-all", "save-off", "save-on",
    "setidletimeout", "stop", "transfer", "whitelist",
];
const NO_WORLD: &str = "服务器还没有接上世界，这条命令现在用不了";
/// `entity_event` 里 0 级的编号，后面依次是 1～4 级（`PlayerList.sendPlayerPermissionLevel`）。
const PERMISSION_EVENT: u8 = 24;

/// 玩家发 `stop` 后隔这么久才停：断开时还在排队的话会被丢掉，要让他先收到反馈。
const STOP_NOTICE: Duration = Duration::from_millis(250);

/// 命令引擎，和引擎一定要有的一个空世界。
pub(super) struct Engine {
    commands: Commands,
    level: Level,
    player: Player,
    mobs: Mobs,
}

impl Engine {
    pub fn new(properties: &DedicatedServerProperties) -> Engine {
        let level = Level::new(0);
        let mut commands = Commands::new(None, &level.hooks);
        commands.set_dedicated(true);
        commands.set_function_level(permission(properties.function_permission_level));
        Engine { commands, level, player: Player::new(DVec3::ZERO, GameMode::Survival), mobs: Mobs::new(0) }
    }

    /// 0～4 级各能用哪些命令，要发给客户端的。运行中不会变。
    pub fn command_trees(&self) -> [AnyPacket; 5] {
        std::array::from_fn(|level| {
            let mut tree = SharedTree::default();
            self.commands.share(permission(level as u8), &|name| WITHOUT_WORLD.contains(&name), &mut tree);
            Arc::new(chat::commands(tree)) as AnyPacket
        })
    }
}

fn permission(level: u8) -> PermissionLevel {
    use PermissionLevel::*;
    [All, Moderators, Gamemasters, Admins, Owners][level.min(4) as usize]
}

/// 出错的那句和出错的位置写成一行，别的一条一行。
fn console_lines(out: &Outcome) -> Vec<String> {
    let texts: Vec<_> = out.feedback.iter().map(|(Feedback::Success(t) | Feedback::Failure(t))| words::show(t)).collect();
    match out.error.as_ref().is_some_and(|e| e.at.is_some()) {
        true => vec![texts.join("：")],
        false => texts,
    }
}

fn profile(who: &NameAndId) -> GameProfile {
    GameProfile { id: Uuid(who.id), name: who.name.clone(), properties: Vec::new() }
}

impl State {
    /// 控制台的一行，返回要显示的。
    pub(super) fn console_command(&mut self, line: &str) -> Vec<String> {
        let line = line.trim();
        let line = line.strip_prefix('/').unwrap_or(line);
        if line.is_empty() {
            return Vec::new();
        }
        // 不是游戏命令，不进命令树，玩家发不了
        if let Some(args) = line.strip_prefix("account").filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            return self.account_command(args);
        }
        let run = |c: &mut Commands, host: &mut dyn Host| c.execute_console(host, line);
        match self.run_command(line, PermissionLevel::Owners, Me::default(), run) {
            Some((out, said)) => said.into_iter().chain(console_lines(&out)).collect(),
            None => vec![NO_WORLD.into()],
        }
    }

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

    /// 第 `i` 个在线玩家发的一条，不带斜杠。
    pub(super) fn player_command(&mut self, i: usize, line: &str) {
        let (connection, who) = (self.online[i].connection.clone(), self.online[i].profile.clone());
        let level = permission(self.player_list.permission_level(&who));
        let was_stopping = self.stop_at.is_some();
        let run = |c: &mut Commands, host: &mut dyn Host| c.execute(host, line, level);
        let reply = match self.run_command(line, level, Me::new(&who.name, who.id.0), run) {
            Some((out, said)) => {
                said.into_iter().map(Component::literal).chain(out.feedback.iter().map(chat::feedback)).collect()
            }
            None => vec![Component::literal(NO_WORLD)],
        };
        if !was_stopping {
            self.stop_at = self.stop_at.map(|at| at + STOP_NOTICE);
        }
        for content in reply {
            let _ = connection.send(chat::system(content));
        }
    }

    /// 第 `i` 个在线玩家问命令写到这里能接什么。和发给他的树一样，不列要有世界才能用的命令；它们后面的照答。
    pub(super) fn player_suggestions(&mut self, i: usize, id: i32, command: &str) {
        let p = &self.online[i];
        let level = permission(self.player_list.permission_level(&p.profile));
        let Some(engine) = &mut self.engine else { return };
        engine.commands.me = Me::new(&p.profile.name, p.profile.id.0);
        let input = command.strip_prefix('/').unwrap_or(command);
        let mut list = engine.commands.suggest(input, level);
        if !input.contains(' ') {
            list.retain(|name| WITHOUT_WORLD.contains(&name.as_str()));
        }
        let _ = p.connection.send(chat::suggestions(id, command, list));
    }

    /// 执行一行，返回结果和引擎直接说的话；要有世界才能用的不执行，返回空。
    fn run_command(&mut self, line: &str, level: PermissionLevel, me: Me, run: impl FnOnce(&mut Commands, &mut dyn Host) -> Outcome) -> Option<(Outcome, Vec<String>)> {
        // 执行时引擎要借整个 `State`，先拿出来。命令里不会再执行命令
        let mut engine = self.engine.take()?;
        let name = line.split(' ').next().unwrap_or_default();
        let result = if engine.commands.has_command(name, level) && !WITHOUT_WORLD.contains(&name) {
            None
        } else {
            engine.commands.me = me;
            let mut host = Seen { state: self, level: &mut engine.level, player: &mut engine.player, mobs: &mut engine.mobs, said: Vec::new() };
            let out = run(&mut engine.commands, &mut host);
            Some((out, host.said))
        };
        self.engine = Some(engine);
        result
    }

    /// 告诉这个人他是几级、能用哪些命令（`PlayerList.sendPlayerPermissionLevel`）；不在线就不用。
    pub(super) fn send_permission_level(&mut self, id: Uuid) {
        let Some(p) = self.online.iter().find(|p| p.profile.id == id) else { return };
        let level = self.player_list.permission_level(&p.profile).min(4);
        let _ = p.connection.send(ClientboundEntityEvent { entity_id: p.entity_id, event_id: PERMISSION_EVENT + level });
        let _ = p.connection.send_any(self.command_trees[level as usize].clone());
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
        self.info(words::show(&message));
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

    /// 还没有世界，要存的只有名单和名字缓存。
    fn save_everything(&mut self, _flush: bool) -> bool {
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

    fn console_informs_admins(&self) -> bool {
        self.properties.broadcast_console_to_ops
    }
}

fn ban(name: String, details: &BanDetails) -> Ban {
    Ban { name, source: details.source.clone(), reason: details.reason.clone() }
}

/// 命令看到的服务器。世界那一半是替身：什么都没加载。
struct Seen<'a> {
    state: &'a mut State,
    level: &'a mut Level,
    player: &'a mut Player,
    mobs: &'a mut Mobs,
    said: Vec<String>,
}

struct Unloaded;

impl View for Unloaded {
    fn block(&self, _: IVec3) -> BlockId {
        world::AIR
    }
    fn loaded(&self, _: i32, _: i32) -> bool {
        false
    }
}

impl Host for Seen<'_> {
    fn level(&self) -> &Level {
        self.level
    }
    fn level_mut(&mut self) -> &mut Level {
        self.level
    }
    fn view(&self) -> &dyn View {
        &Unloaded
    }
    fn player(&self) -> &Player {
        self.player
    }
    fn player_mut(&mut self) -> &mut Player {
        self.player
    }
    fn mobs(&self) -> &Mobs {
        self.mobs
    }
    fn with_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs, &dyn View)) {
        f(self.mobs, &Unloaded);
    }
    fn edit(&mut self, _: &mut dyn FnMut(&mut Edits)) {}
    fn clock(&self) -> i64 {
        self.level.clock
    }
    fn set_clock(&mut self, t: i64) {
        self.level.clock = t;
    }
    fn slot(&self, _: usize) -> Slot {
        None
    }
    fn set_slot(&mut self, _: usize, _: Slot) {}
    fn selected(&self) -> usize {
        0
    }
    fn give(&mut self, s: Stack) -> u8 {
        s.count
    }
    fn message(&mut self, text: String, _: Option<u32>) {
        self.said.push(text);
    }
    fn title(&mut self, _: TitleCmd) {}
    fn translate(&self, key: &str, args: &[String]) -> String {
        words::translate(key, args)
    }
    fn item_name(&self, _: BlockId) -> String {
        String::new()
    }
    fn spawn_point(&self) -> DVec3 {
        DVec3::ZERO
    }
    fn players(&self) -> Vec<(u128, String)> {
        self.state.online.iter().map(|p| (p.profile.id.0, p.profile.name.clone())).collect()
    }
    fn send_to(&mut self, id: u128, text: String, _: Option<u32>) -> bool {
        let here = self.state.online_by_id(id).is_some();
        self.state.tell(id, Text::Literal(text));
        here
    }
    fn player_limit(&self) -> i32 {
        self.state.properties.max_players
    }
    fn server(&mut self) -> Option<&mut dyn ServerHost> {
        Some(self.state)
    }
}
