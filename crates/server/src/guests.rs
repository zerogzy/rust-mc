//! 局域网来客进房主的世界（openspec 变更 lan-guests）：进出 `Game`、能不能用命令、`kick`。
//! 照 26.3 `IntegratedServer`、`PlayerList.{placeNewPlayer,remove}`。连接在 `lan.rs`。
//!
//! 进出要读写存档，存档在客户端的 `App` 手里，所以收包时只记下来，等 [`Server::admit`] 办。

use game::access::EditWorld;
use game::{Client, Game};
use protocol::{ClientInformation, Component, ConnectionHandle, ServerEvent};
use sim::commands::{Ban, Me, NameAndId, ServerHost};
use sim::hooks::command::{PermissionLevel, Text};
use sim::player::GameMode;
use world::wire::View;

use crate::dedicated::level::view_of;
use crate::lan::MAX_PLAYERS;
use crate::level_server::{EmbeddedHooks, Server, ServerPlayer};
use crate::sync::own::permission_event;
use crate::world::save::Save;
use crate::world::session;
use crate::{chat, play};

enum Coming {
    /// 登录完了，还没进 `Game`，也还不在 [`Server::players`] 里。
    Join(Box<ServerPlayer>, ClientInformation),
    Leave(ConnectionHandle),
}

struct Guest {
    connection: ConnectionHandle,
    id: u32,
    name: String,
    uuid: u128,
    /// 上次照着定权限和模式的：有没有命令权限、强不强制模式、世界的默认模式。
    rules: Option<(bool, bool, GameMode)>,
}

#[derive(Default)]
pub struct Guests {
    coming: Vec<Coming>,
    here: Vec<Guest>,
}

impl Server {
    /// 有来客在世界里。
    pub fn has_guests(&self) -> bool {
        !self.guests.here.is_empty()
    }

    /// 单人的 [`Server::receive`]：来客的移动当场收，进出记下来。
    pub fn receive_embedded(&mut self, game: &mut Game) {
        for event in self.receive(game, &mut EmbeddedHooks) {
            match event {
                ServerEvent::PlayerJoined { connection, information, .. } => {
                    // 同一次收包里又走了的已经不在了
                    if let Some(i) = self.players.iter().position(|p| p.connection == connection && !connection.is_memory_connection()) {
                        let p = self.players.remove(i);
                        self.guests.coming.push(Coming::Join(Box::new(p), information));
                    }
                }
                ServerEvent::PlayerLeft { connection, .. } => self.guests.coming.push(Coming::Leave(connection)),
                ServerEvent::InformationChanged { connection, information } => {
                    // 登录完了还没进世界的，进来时用新的
                    let coming = self.guests.coming.iter_mut().find_map(|c| match c {
                        Coming::Join(p, i) if p.connection == connection => Some(i),
                        _ => None,
                    });
                    match coming {
                        Some(i) => *i = information,
                        // 单人的服务端在自己的线程上时，房主看多远由 `Level::set_view` 说
                        None if connection.is_memory_connection() => {
                            let view_distance = game.client.view_distance as u8;
                            self.update_options(game, &connection, ClientInformation { view_distance, ..information });
                        }
                        None => self.update_options(game, &connection, information),
                    }
                }
                ServerEvent::Packet { connection, packet } => _ = self.walked(game, &connection, &packet),
            }
        }
        self.authorize(game);
    }

    /// 单人的 [`Server::requests`]：对局域网开放着时 `kick` 踢得到人。
    pub fn requests_embedded(&mut self, game: &mut Game, w: &mut impl EditWorld) {
        if game.lan.port().is_none() {
            return self.requests(game, w);
        }
        let guests = self.guests.here.iter().map(|g| (g.uuid, g.connection.clone())).collect();
        let mut host = Embedded { owner: (game.cmd.me.id(), game.allow_commands), guests, guests_op: game.lan.guest_commands };
        self.requests_on(game, w, Some(&mut host));
    }

    /// 办记下来的进出。`view` = 来客最多看多远。
    pub fn admit(&mut self, game: &mut Game, mut save: Option<&mut Save>, w: &mut impl EditWorld, view: i32) {
        for coming in std::mem::take(&mut self.guests.coming) {
            match coming {
                Coming::Join(p, information) => self.place(*p, information, game, save.as_deref(), view),
                Coming::Leave(connection) => {
                    // 没进成世界的不在里面
                    let Some(i) = self.guests.here.iter().position(|g| g.connection == connection) else { continue };
                    let gone = self.guests.here.remove(i);
                    // 刚登录就断开的，进和出是同一次办的，收包时他还不在里面
                    self.players.retain(|p| p.connection != connection);
                    session::leave(save.as_deref_mut(), game, gone.id, w);
                    self.send_to_all(chat::system(Component::translatable_with("multiplayer.player.left", [gone.name])));
                }
            }
        }
        // 有别人在时谁脚下的地形没到谁自己等着，不拖住大家
        game.waits = self.has_guests();
    }

    /// 来客各在哪、看多远。`most` = 最多看多远。
    pub fn guest_views(&self, game: &Game, most: i32) -> Vec<(u32, View)> {
        self.guests.here.iter().filter_map(|g| Some((g.id, view_of(game, g.id, most)?))).collect()
    }

    fn place(&mut self, mut p: ServerPlayer, information: ClientInformation, game: &mut Game, save: Option<&Save>, view: i32) {
        let (name, uuid) = (p.profile.name.clone(), p.profile.id.0);
        let id = match session::join(save, game, Me::new(&name, uuid)) {
            Ok(id) => id,
            Err(why) => return p.connection.disconnect(Component::literal(why)),
        };
        let client = Client { language: information.language, view_distance: information.view_distance.into(), left_handed: information.main_hand == 0, ..Default::default() };
        game.as_player(id, |g| (g.op, g.client, g.walks) = (Some(PermissionLevel::All), client, Some(Default::default())));
        self.guests.here.push(Guest { connection: p.connection.clone(), id, name: name.clone(), uuid, rules: None });
        self.authorize(game);
        let mode = game.body_of(id).map_or(GameMode::Survival, |b| b.mode);
        let _ = p.connection.send(play::login(id, mode, game.lv.flat, false, MAX_PLAYERS as i32, view, game.sim_radius, false));
        let _ = p.connection.send(permission_event(id, guest_level(game.lan.guest_commands)));
        p.id = Some(id);
        self.players.push(p);
        self.send_to_all(chat::system(Component::translatable_with("multiplayer.player.joined", [name])));
    }

    /// 世界选项里来客的几项变了就照着改（`IntegratedServer.{setGuestCommandAccess,setForceGameMode}`）。
    fn authorize(&mut self, game: &mut Game) {
        let rules = (game.lan.guest_commands, game.lan.force_mode, game.lv.default_mode);
        let level = guest_level(rules.0);
        for guest in self.guests.here.iter_mut().filter(|g| g.rules != Some(rules)) {
            // 刚进来的由 `place` 在 `login` 之后说
            if guest.rules.replace(rules).is_some_and(|old| old.0 != rules.0) {
                let _ = guest.connection.send(permission_event(guest.id, level));
            }
            game.as_player(guest.id, |g| {
                g.op = Some(level);
                g.update_game_mode_based_on_permission();
            });
        }
    }
}

/// 来客是几级：世界选项「来客的命令权限」开着是 2 级。
fn guest_level(commands: bool) -> PermissionLevel {
    if commands { PermissionLevel::Gamemasters } else { PermissionLevel::All }
}

/// 单人的世界对局域网开放着：没有名单，只有踢人用得上。名单、存盘那些命令只在专用服务器有。
struct Embedded {
    /// 房主的 UUID，他有没有命令权限。
    owner: (u128, bool),
    guests: Vec<(u128, ConnectionHandle)>,
    guests_op: bool,
}

impl Embedded {
    fn guest(&self, id: u128) -> Option<&ConnectionHandle> {
        self.guests.iter().find(|g| g.0 == id).map(|g| &g.1)
    }
}

impl ServerHost for Embedded {
    fn find_profile(&mut self, _: &str) -> Option<NameAndId> {
        None
    }
    fn address(&self, id: u128) -> Option<String> {
        Some(self.guest(id)?.transport().info().ip?.to_string())
    }
    fn disconnect(&mut self, id: u128, reason: Text) {
        if let Some(c) = self.guest(id) {
            c.disconnect(chat::component(&reason));
        }
    }
    fn transfer(&mut self, _: u128, _: &str, _: i32) {}
    fn tell(&mut self, id: u128, message: Text) {
        if let Some(c) = self.guest(id) {
            let _ = c.send(chat::system(chat::component(&message)));
        }
    }
    fn log(&mut self, _: Text) {}

    fn bans(&mut self) -> Vec<Ban> {
        Vec::new()
    }
    fn is_banned(&mut self, _: &NameAndId) -> bool {
        false
    }
    fn ban(&mut self, _: &NameAndId, _: &str, _: Option<&str>) {}
    fn pardon(&mut self, _: &NameAndId) {}

    fn ip_bans(&mut self) -> Vec<Ban> {
        Vec::new()
    }
    fn is_ip_banned(&mut self, _: &str) -> bool {
        false
    }
    fn ban_ip(&mut self, _: &str, _: &str, _: Option<&str>) {}
    fn pardon_ip(&mut self, _: &str) {}

    fn is_op(&mut self, who: &NameAndId) -> bool {
        if who.id == self.owner.0 { self.owner.1 } else { self.guests_op && self.guest(who.id).is_some() }
    }
    fn op(&mut self, _: &NameAndId) {}
    fn deop(&mut self, _: &NameAndId) {}

    fn using_white_list(&self) -> bool {
        false
    }
    fn set_using_white_list(&mut self, _: bool) {}
    fn enforce_white_list(&self) -> bool {
        false
    }
    fn white_list(&self) -> Vec<String> {
        Vec::new()
    }
    fn is_white_listed(&mut self, _: &NameAndId) -> bool {
        true
    }
    fn white_list_add(&mut self, _: &NameAndId) {}
    fn white_list_remove(&mut self, _: &NameAndId) {}
    fn reload_white_list(&mut self) {}

    fn save_everything(&mut self, _: bool) -> bool {
        true
    }
    fn set_auto_save(&mut self, _: bool) -> bool {
        false
    }
    fn set_idle_timeout(&mut self, _: i32) {}
    fn halt(&mut self) {}

    fn player_limit(&self) -> i32 {
        MAX_PLAYERS as i32
    }
    fn console_informs_admins(&self) -> bool {
        false
    }
    fn is_owner(&self, id: u128) -> bool {
        id == self.owner.0
    }
}
