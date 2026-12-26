//! 权威一侧对外的样子：管连接和在线的玩家，一刻里收上行包、比出这一刻变了什么、发下行包
//! （openspec 变更 embedded-server D1）。单人和专用服务器用同一个，差别只在监听和 [`ServerHooks`]。

use crate::sync::Seen;
use crate::sync::chunk::Chunks;
use game::Game;
use net::{ClientConfig, Listener, ServerConfig};
use protocol::game::chunk::ServerboundChunkBatchReceived;
use protocol::{
    ClientConnection, ClientEvent, ClientOptions, ConnectionHandle, GameProfile, HANDSHAKE_VERSION, ProtocolError, Protocols, ServerConnectionListener, ServerData, ServerEvent, ServerHooks,
    ServerOptions,
};
use std::sync::Arc;
use world::chunks::ChunkStore;
use world::wire::View;

/// 内存连接上来回几次还没进游戏就算失败。现在三次就够，留出以后配置阶段多几轮的余地。
const MAX_ROUNDS: usize = 64;

/// 在游戏里的一个玩家。
pub struct ServerPlayer {
    pub connection: ConnectionHandle,
    pub profile: GameProfile,
    /// 已经发给他的是什么。
    pub seen: Seen,
}

pub struct Server {
    listener: ServerConnectionListener,
    /// 按进来的先后。
    pub players: Vec<ServerPlayer>,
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
        Ok(Server { listener: ServerConnectionListener::new(listener, protocols, options), players: Vec::new(), chunks: Chunks::default() })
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
        for e in &events {
            match e {
                ServerEvent::PlayerJoined { connection, profile, .. } => {
                    self.players.push(ServerPlayer { connection: connection.clone(), profile: profile.clone(), seen: Seen::default() });
                }
                ServerEvent::PlayerLeft { connection, .. } => self.players.retain(|p| p.connection != *connection),
                // 别的上行包还没有接上（动作现在直接调 `Game::act`）
                ServerEvent::Packet { connection, packet } => {
                    if let Some(r) = packet.get::<ServerboundChunkBatchReceived>()
                        && let Some(p) = self.players.iter_mut().find(|p| p.connection == *connection)
                    {
                        p.seen.chunk.sender.acknowledged(r.desired_chunks_per_tick);
                    }
                }
            }
        }
        events
    }

    /// 一刻走完：每个玩家看到的往前走一刻，和真的不一样的发出去。
    pub fn send(&mut self, game: &Game) {
        for p in &mut self.players {
            p.seen.tick();
            p.seen.send(game, &p.connection, true);
        }
    }

    /// 不在一刻里的改动（面板上改时间，等地形时时间照走）：只比，不往前走。
    pub fn send_changes(&mut self, game: &Game) {
        for p in &mut self.players {
            p.seen.send(game, &p.connection, false);
        }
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
