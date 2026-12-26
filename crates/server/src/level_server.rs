//! 权威一侧对外的样子：管连接和在线的玩家，一刻里收上行包、比出这一刻变了什么、发下行包
//! （openspec 变更 embedded-server D1）。单人和专用服务器用同一个，差别只在监听和 [`ServerHooks`]。

use crate::chat::{self, Request};
use crate::lan::Lan;
use crate::play::{self, Acks};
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
use sim::commands::ServerHost;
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
    /// 他在 `Game` 里的编号，`Game::join` 以后由调用方填。None = 不在 `Game` 里（局域网来客现在就是）：
    /// 那时 `Game` 执行的命令都算房主的，所以不替他执行。
    pub id: Option<u32>,
    /// 已经发给他的是什么。
    pub seen: Seen,
    /// 等着确认的挖和放。
    acks: Acks,
    /// 他的玩家列表里有谁。
    listed: Vec<Uuid>,
}

impl ServerPlayer {
    /// 轮到他时跑 `f`；不在 `Game` 里的就按房主跑。
    fn turn<R>(&self, game: &mut Game, f: impl FnOnce(&mut Game) -> R) -> Option<R> {
        match self.id {
            Some(id) => game.as_player(id, f),
            None => Some(f(game)),
        }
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
            if joined.clone()?
                && let Some(me) = server.players.first_mut()
            {
                me.id = Some(sim::mob::PLAYER);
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
        if let Some(lan) = &self.lan {
            lan.poll(host, &mut events);
        }
        for e in &events {
            match e {
                ServerEvent::PlayerJoined { connection, profile, .. } => {
                    self.players.push(ServerPlayer { connection: connection.clone(), profile: profile.clone(), id: None, seen: Seen::default(), acks: Acks::default(), listed: Vec::new() });
                }
                ServerEvent::PlayerLeft { connection, .. } => self.players.retain(|p| p.connection != *connection),
                ServerEvent::Packet { connection, packet } => {
                    if let Some(r) = packet.get::<ServerboundChunkBatchReceived>() {
                        if let Some(p) = self.players.iter_mut().find(|p| p.connection == *connection) {
                            p.seen.chunk.sender.acknowledged(r.desired_chunks_per_tick);
                        }
                        continue;
                    }
                    match play::read(packet).or_else(|| Request::read(packet).map(|r| r.map(|r| vec![r]))) {
                        Some(Ok(list)) => self.inbox.extend(list.into_iter().map(|r| (connection.clone(), r))),
                        Some(Err(reason)) => connection.disconnect(reason),
                        None => {}
                    }
                }
            }
        }
        events
    }

    /// 办收到的聊天、命令、补全和动作，在 [`Self::receive`] 之后调。不只在一刻开头：两刻之间收到的也当场办，
    /// 照 `MinecraftServer.waitUntilNextTick`。
    pub fn requests(&mut self, game: &mut Game, w: &mut impl EditWorld) {
        self.requests_on(game, w, None);
    }

    /// 同 [`Self::requests`]，`host` 是专用服务器的名单和连接。
    pub fn requests_on(&mut self, game: &mut Game, w: &mut impl EditWorld, mut host: Option<&mut dyn ServerHost>) {
        for (from, request) in std::mem::take(&mut self.inbox) {
            // 后面的包里他可能已经走了
            let Some(p) = self.players.iter_mut().find(|p| p.connection == from) else { continue };
            match (request, p.id) {
                (Request::Action { action, sequence }, id) => {
                    if let Some(id) = id {
                        game.as_player(id, |g| {
                            if let Some(action) = play::accept(g, action) {
                                g.act(action, w);
                            }
                        });
                    }
                    // 没做的也确认，客户端才会换回去
                    if let Some(n) = sequence {
                        p.acks.up_to(n);
                    }
                }
                (Request::Look { y_rot, x_rot }, id) => {
                    if let Some(id) = id {
                        game.as_player(id, |g| play::look(&mut g.player, y_rot, x_rot));
                    }
                }
                (Request::Ack(n), _) => p.acks.up_to(n),
                (Request::Chat(message), _) => {
                    let said = Component::translatable_with("chat.type.text", [p.profile.name.clone(), message]);
                    if let Some(h) = &mut host {
                        h.log(Text::literal(&said.to_string()));
                    }
                    self.send_to_all(chat::system(said));
                }
                (Request::Command(_), None) => {
                    let _ = from.send(chat::system(chat::feedback(&Feedback::Failure(Text::translatable("command.unknown.command", &[])))));
                }
                (Request::Suggestions { id, command }, None) => {
                    let _ = from.send(chat::suggestions(id, &command, Vec::new()));
                }
                (Request::Command(line), Some(who)) => {
                    // 之前函数说的话不能排到这条命令后面
                    self.chat(game);
                    let server: Option<&mut dyn ServerHost> = match &mut host {
                        Some(h) => Some(&mut **h),
                        None => None,
                    };
                    let feedback = game.as_player(who, |g| g.run_line_on(&line, w, server)).unwrap_or_default();
                    self.chat(game);
                    for f in &feedback {
                        let _ = from.send(chat::system(chat::feedback(f)));
                    }
                }
                (Request::Suggestions { id, command }, Some(who)) => {
                    let list = game.as_player(who, |g| g.completions(command.strip_prefix('/').unwrap_or(&command)));
                    let _ = from.send(chat::suggestions(id, &command, list.unwrap_or_default()));
                }
            }
        }
    }

    /// 权威一侧给各人攒着的话和标题发出去，在 [`Self::send`]、[`Self::send_changes`] 之前调。不在 `Game` 里的
    /// 听到的和房主一样。
    pub fn chat(&mut self, game: &mut Game) {
        let mut lines = Vec::new();
        let mut titles = Vec::new();
        for p in self.players.iter().filter(|p| p.id.is_some()) {
            p.turn(game, |g| (lines.append(&mut g.cmd.chat), titles.append(&mut g.cmd.titles)));
            let packets = lines.drain(..).map(|(text, color)| Arc::new(chat::system(chat::line(text, color))) as AnyPacket).chain(titles.drain(..).map(chat::title));
            for packet in packets {
                // 发不出去的已经断了，下一刻会收到他离开的事件；下同
                let _ = p.connection.send_any(packet.clone());
                if p.id == Some(sim::mob::PLAYER) {
                    for guest in self.players.iter().filter(|g| g.id.is_none()) {
                        let _ = guest.connection.send_any(packet.clone());
                    }
                }
            }
        }
    }

    fn send_to_all<T: std::any::Any + Send + Sync>(&self, packet: T) {
        let packet: AnyPacket = Arc::new(packet);
        for p in &self.players {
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
    pub fn send(&mut self, game: &mut Game) {
        self.compare(game, true);
    }

    fn compare(&mut self, game: &mut Game, ticked: bool) {
        self.player_list();
        for p in &mut self.players {
            let mut seen = std::mem::take(&mut p.seen);
            if ticked {
                seen.tick();
            }
            p.turn(game, |g| seen.send(g, &p.connection, ticked));
            p.seen = seen;
        }
    }

    /// 不在一刻里的改动（面板上改时间，等地形时时间照走）：只比，不往前走。
    pub fn send_changes(&mut self, game: &mut Game) {
        self.compare(game, false);
    }

    /// 一刻走完、[`Self::send`] 之后：把区块和这一刻的方块改动发给玩家（openspec 变更 chunk-sync D1）。取走 `store.out`，
    /// 所以不能和单人的 `Streamer` 用同一份。`at` = 这个玩家在哪一列、看多远，None 是不发给他。
    pub fn send_chunks(&mut self, store: &mut ChunkStore, at: impl Fn(&ServerPlayer) -> Option<View>) {
        let views: Vec<_> = self.players.iter().map(at).collect();
        self.chunks.send(store, &mut self.players, &views);
        // 走同一条通道，所以他先收到改动、后收到确认
        for p in &mut self.players {
            p.acks.send(&p.connection);
        }
    }

    pub fn listener(&self)-> &ServerConnectionListener {
        &self.listener
    }

    pub fn listener_mut(&mut self) -> &mut ServerConnectionListener {
        &mut self.listener
    }
}
