//! 权威一侧对外的样子：管连接和在线的玩家，一刻里收上行包、比出这一刻变了什么、发下行包
//! （openspec 变更 embedded-server D1）。单人和专用服务器用同一个，差别只在监听和 [`ServerHooks`]。

use crate::chat::{self, Request};
use crate::lan::Lan;
use crate::sync::Seen;
use crate::sync::chunk::Chunks;
use game::Game;
use game::access::EditWorld;
use net::{ClientConfig, Listener, ServerConfig};
use protocol::game::chat::ClientboundPlayerInfoRemove;
use protocol::game::chunk::ServerboundChunkBatchReceived;
use protocol::{
    AnyPacket, ClientConnection, ClientEvent, ClientOptions, Component, ConnectionHandle, GameProfile, HANDSHAKE_VERSION, ProtocolError, Protocols, ServerConnectionListener, ServerData,
    ServerEvent, ServerHooks, ServerOptions, Uuid,
};
use sim::hooks::command::{Feedback, Text};
use std::sync::Arc;
use world::chunks::ChunkStore;
use world::wire::View;

/// 内存连接上来回几次还没进游戏就算失败。现在三次就够，留出以后配置阶段多几轮的余地。
const MAX_ROUNDS: usize = 64;

/// 在游戏里的一个玩家。
pub struct ServerPlayer {
    pub connection: ConnectionHandle,
    pub profile: GameProfile,
    /// 从 [`Server::lan`] 进来的。他还没有自己的身份，`Game` 执行的命令都算房主的，所以不替他执行。
    pub guest: bool,
    /// 已经发给他的是什么。
    pub seen: Seen,
    /// 他的玩家列表里有谁。
    listed: Vec<Uuid>,
}

impl ServerPlayer {
    /// 他是 `Game` 里的几号；来客还没有身体。
    fn body(&self, game: &Game) -> Option<u32> {
        (!self.guest).then_some(game.id)
    }
}

pub struct Server {
    listener: ServerConnectionListener,
    /// 单人世界对局域网开放时来客从这里进来（openspec 变更 open-to-lan）。
    pub lan: Option<Lan>,
    /// 按进来的先后。
    pub players: Vec<ServerPlayer>,
    /// 收到还没办的聊天、命令和补全，按收到的先后。
    inbox: Vec<(ConnectionHandle, Request)>,
    /// 编好的区块，所有玩家共用。
    pub chunks: Chunks,
}

/// 单人：都放行。
pub struct EmbeddedHooks;

impl ServerHooks for EmbeddedHooks {
    fn server_data(&mut self, _: &GameProfile) -> Arc<ServerData> {
        Arc::new(ServerData { brand: "rust-mc".into(), ..Default::default() })
    }
}

impl Server {
    /// `listener` 由调用方给：专用服务器给开了端口的，单人给内存的（[`Server::embedded`]）。
    pub fn new(listener: Listener, options: ServerOptions) -> Result<Server, ProtocolError> {
        let protocols = Protocols::game(Arc::default())?;
        Ok(Server { listener: ServerConnectionListener::new(listener, protocols, options), lan: None, players: Vec::new(), inbox: Vec::new(), chunks: Chunks::default() })
    }

    /// 单人：只收内存连接的服务端，加上已经连好、进了游戏阶段的本地玩家。不起线程，不开端口。
    pub fn embedded(profile: GameProfile) -> Result<(Server, ClientConnection), String> {
        let name = profile.name.clone();
        let options = ServerOptions { max_players: 1, singleplayer_profile: Some(profile), ..Default::default() };
        let mut server = Server::new(Listener::memory(ServerConfig::new(HANDSHAKE_VERSION)), options).map_err(|e| e.to_string())?;
        let connection = server.listener.listener().connect_local(ClientConfig::new(HANDSHAKE_VERSION)).map_err(|e| e.to_string())?;
        let protocols = Protocols::game(Arc::default()).map_err(|e| e.to_string())?;
        let mut client = ClientConnection::new(connection, protocols, ClientOptions::new(&name));
        // 客户端先进游戏，服务端下一轮才收到它的确认，所以记着
        let mut joined: Result<bool, String> = Ok(false);
        for _ in 0..MAX_ROUNDS {
            server.poll(&mut (), &mut EmbeddedHooks);
            client.tick(&mut ());
            client.process(&mut joined, |joined, e| match e {
                ClientEvent::Joined { .. } => *joined = Ok(true),
                ClientEvent::Disconnected { reason, .. } => *joined = Err(format!("内嵌的服务端断开了本地玩家：{reason}")),
                _ => {}
            });
            if joined.clone()? && !server.players.is_empty() {
                return Ok((server, client));
            }
        }
        Err("本地玩家连不进内嵌的服务端".into())
    }

    /// 收连接上的事：新连接、登录、配置、包。`players` 已经照着改好；事件原样交回去，调用方还要用
    /// （专用服务器在玩家进出时发列表、转发聊天）。
    pub fn receive(&mut self, game: &mut Game, hooks: &mut dyn ServerHooks) -> Vec<ServerEvent> {
        self.poll(game, hooks)
    }

    /// `host` 是模组消息的处理器拿到的对象。
    fn poll<H: std::any::Any>(&mut self, host: &mut H, hooks: &mut dyn ServerHooks) -> Vec<ServerEvent> {
        self.listener.tick(hooks);
        let mut events = Vec::new();
        self.listener.process(host, |_, e| events.push(e));
        let own = events.len();
        if let Some(lan) = &self.lan {
            lan.poll(host, &mut events);
        }
        for (i, e) in events.iter().enumerate() {
            match e {
                ServerEvent::PlayerJoined { connection, profile, .. } => {
                    self.players.push(ServerPlayer { connection: connection.clone(), profile: profile.clone(), guest: i >= own, seen: Seen::default(), listed: Vec::new() });
                }
                ServerEvent::PlayerLeft { connection, .. } => self.players.retain(|p| p.connection != *connection),
                // 别的上行包还没有接上（动作现在直接调 `Game::act`）
                ServerEvent::Packet { connection, packet } => {
                    if let Some(r) = packet.get::<ServerboundChunkBatchReceived>() {
                        if let Some(p) = self.players.iter_mut().find(|p| p.connection == *connection) {
                            p.seen.chunk.sender.acknowledged(r.desired_chunks_per_tick);
                        }
                        continue;
                    }
                    match Request::read(packet) {
                        Some(Ok(request)) => self.inbox.push((connection.clone(), request)),
                        Some(Err(reason)) => connection.disconnect(reason),
                        None => {}
                    }
                }
            }
        }
        events
    }

    /// 办收到的聊天、命令和补全，在 [`Self::receive`] 之后调。不只在一刻开头：两刻之间收到的也当场办，
    /// 照 `MinecraftServer.waitUntilNextTick`。
    pub fn requests(&mut self, game: &mut Game, w: &mut impl EditWorld) {
        for (from, request) in std::mem::take(&mut self.inbox) {
            // 后面的包里他可能已经走了
            let Some(p) = self.players.iter_mut().find(|p| p.connection == from) else { continue };
            match request {
                // 照 `ServerGamePacketListenerImpl.handleClientCommand`、`handlePlayerAbilities`
                Request::Respawn => {
                    p.body(game).and_then(|id| game.as_player(id, |g| if !g.player.alive() { g.respawn() }));
                }
                Request::Fly(on) => {
                    let Some(id) = p.body(game) else { continue };
                    p.seen.own.told_flying(on);
                    // 不许飞的：下一次比出来不一样，发回去叫他落下来
                    game.as_player(id, |g| g.player.flying = on && g.player.may_fly());
                }
                Request::Chat(message) => {
                    let said = Component::translatable_with("chat.type.text", [p.profile.name.clone(), message]);
                    self.send_to_all(chat::system(said));
                }
                Request::Command(_) if p.guest => {
                    let _ = from.send(chat::system(chat::feedback(&Feedback::Failure(Text::translatable("command.unknown.command", &[])))));
                }
                Request::Suggestions { id, command } if p.guest => {
                    let _ = from.send(chat::suggestions(id, &command, Vec::new()));
                }
                Request::Command(line) => {
                    // 之前函数说的话不能排到这条命令后面
                    self.chat(game);
                    let feedback = game.run_line(&line, w);
                    self.chat(game);
                    for f in &feedback {
                        let _ = from.send(chat::system(chat::feedback(f)));
                    }
                }
                Request::Suggestions { id, command } => {
                    let list = game.completions(command.strip_prefix('/').unwrap_or(&command));
                    let _ = from.send(chat::suggestions(id, &command, list));
                }
            }
        }
    }

    /// 权威一侧攒着的话和标题发给所有人，在 [`Self::send`]、[`Self::send_changes`] 之前调。
    pub fn chat(&mut self, game: &mut Game) {
        for (text, color) in game.cmd.chat.drain(..) {
            self.send_to_all(chat::system(chat::line(text, color)));
        }
        for t in game.cmd.titles.drain(..) {
            self.send_any(chat::title(t));
        }
    }

    fn send_to_all<T: std::any::Any + Send + Sync>(&self, packet: T) {
        self.send_any(Arc::new(packet));
    }

    fn send_any(&self, packet: AnyPacket) {
        for p in &self.players {
            // 发不出去的已经断了，下一刻会收到他离开的事件
            let _ = p.connection.send_any(packet.clone());
        }
    }

    /// 玩家进出了：补上各人的玩家列表里差的。
    fn player_list(&mut self) {
        let online: Vec<Uuid> = self.players.iter().map(|p| p.profile.id).collect();
        for i in 0..self.players.len() {
            if self.players[i].listed == online {
                continue;
            }
            let listed = std::mem::replace(&mut self.players[i].listed, online.clone());
            let gone: Vec<Uuid> = listed.iter().copied().filter(|id| !online.contains(id)).collect();
            let new: Vec<_> = self.players.iter().filter(|p| !listed.contains(&p.profile.id)).map(|p| chat::player_info(&p.profile, p.connection.latency())).collect();
            let to = &self.players[i].connection;
            if !gone.is_empty() {
                let _ = to.send(ClientboundPlayerInfoRemove { profile_ids: gone });
            }
            if !new.is_empty() {
                let _ = to.send(chat::joined(new));
            }
        }
    }

    /// 一刻走完：每个玩家看到的往前走一刻，和真的不一样的发出去。
    pub fn send(&mut self, game: &Game) {
        self.player_list();
        for p in &mut self.players {
            p.seen.tick();
            p.seen.send(game, &p.connection, true);
        }
        self.send_own(game, true);
    }

    /// 各人自己的状态；谁刚死了，死亡消息说给所有人（`ServerPlayer.die`）。
    fn send_own(&mut self, game: &Game, ticked: bool) {
        let mut said = Vec::new();
        for p in &mut self.players {
            if let Some(id) = p.body(game) {
                said.extend(p.seen.own.send(game, id, &p.connection, ticked));
            }
        }
        for message in said {
            self.send_to_all(chat::system(message));
        }
    }

    /// 不在一刻里的改动（面板上改时间，等地形时时间照走）：只比，不往前走。
    pub fn send_changes(&mut self, game: &Game) {
        self.player_list();
        for p in &mut self.players {
            p.seen.send(game, &p.connection, false);
        }
        self.send_own(game, false);
    }

    /// 一刻走完、[`Self::send`] 之后：把区块和这一刻的方块改动发给玩家（openspec 变更 chunk-sync D1）。取走 `store.out`，
    /// 所以不能和单人的 `Streamer` 用同一份。`at` = 这个玩家在哪一列、看多远，None 是不发给他。
    pub fn send_chunks(&mut self, store: &mut ChunkStore, at: impl Fn(&ServerPlayer) -> Option<View>) {
        let views: Vec<_> = self.players.iter().map(at).collect();
        self.chunks.send(store, &mut self.players, &views);
    }

    pub fn listener(&self)-> &ServerConnectionListener {
        &self.listener
    }

    pub fn listener_mut(&mut self) -> &mut ServerConnectionListener {
        &mut self.listener
    }
}
