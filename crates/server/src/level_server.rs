//! 权威一侧对外的样子：管连接和在线的玩家，一刻里收上行包、比出这一刻变了什么、发下行包
//! （openspec 变更 embedded-server D1）。单人和专用服务器用同一个，差别只在监听和 [`ServerHooks`]。

use crate::action::{self, Creative, Page, Upstream};
use crate::chat::{self, Request};
use crate::effects;
use crate::hands::Heard;
use crate::lan::Lan;
use crate::limits::{Limits, Load};
use crate::payloads::{self, Got, Inbound, Inlet};
use crate::play::{self, Acks};
use crate::sync::block_entity::BlockEntities;
use crate::sync::{Scene, Seen, Task, Viewer, attachment, dialog, enchantment, walk};
use crate::sync::chunk::Chunks;
use crate::sync::flight::Flight;
use crate::sync::interest::MOB_EVERY;
use game::access::EditWorld;
use game::drops::Rng;
use game::interact::Event;
use game::show::Show;
use game::{Action, Game, Out, Round, Ticked};
use glam::IVec3;
use net::{ClientConfig, Listener, ServerConfig};
use protocol::game::chat::{ClientboundPlayerInfoRemove, ClientboundSystemChat};
use protocol::game::chunk::{ServerboundChunkBatchReceived, ServerboundLevelChunkWanted, ServerboundLevelFar, ServerboundLevelGeneratorReady, ServerboundLevelSketchWanted};
use protocol::{
    AnyPacket, ClientConnection, ClientEvent, ClientInformation, ClientOptions, Component, ConnectionHandle, GameProfile, HANDSHAKE_VERSION, NetworkRegistry, ProtocolError, Protocols, Received,
    ServerConnectionListener, ServerData, ServerEvent, ServerHooks, ServerOptions, Uuid,
};
use sim::collide::Blocks;
use sim::commands::team::Visibility;
use sim::commands::{NameAndId, ServerHost};
use sim::hooks::command::{ChatFormatting, Feedback, Text};
use sim::hooks::{But, Hooks, PayloadTarget, PayloadValue};
use sim::uses::Menu;
use std::sync::Arc;
use std::time::Duration;
use world::BlockId;
use world::chunks::ChunkStore;
use world::wire::View;

/// 内存连接上来回几次还没进游戏就算失败。现在三次就够，留出以后配置阶段多几轮的余地。
const MAX_ROUNDS: usize = 64;

/// 在游戏里的一个玩家。
pub struct ServerPlayer {
    pub connection: ConnectionHandle,
    pub profile: GameProfile,
    /// 他在 `Game` 里的编号，`Game::join` 以后由调用方填。None = 不在 `Game` 里（只有测试里有）：
    /// 那时 `Game` 执行的命令都算房主的，所以不替他执行。
    pub id: Option<u32>,
    /// 已经发给他的是什么。
    pub seen: Seen,
    /// 等着确认的挖和放。
    acks: Acks,
    /// 替他打开的、不是容器的界面。
    page: Option<Page>,
    /// 他说的，下一次攻击时画面上的生物在第几刻；0 = 没说。
    aimed: f64,
    /// 他的玩家列表里有谁。
    listed: Vec<Uuid>,
    /// 说得多快、发包多快。
    load: Load,
    /// 他的脚步声和裂纹，告诉别人用。
    heard: Heard,
}

impl ServerPlayer {
    fn kick(&mut self, reason: &'static str) {
        self.load.kicked = true;
        self.connection.disconnect(Component::translatable(reason));
    }

    /// 轮到他时跑 `f`；不在 `Game` 里的就按房主跑。
    fn turn<R>(&self, game: &mut Game, f: impl FnOnce(&mut Game) -> R) -> Option<R> {
        match self.id {
            Some(id) => game.as_player(id, f),
            None => Some(f(game)),
        }
    }
}

/// 要替玩家办的一件事。聊天、命令和动作排在一个队里：先点了再打字的，不能反过来办。
enum Incoming {
    Say(Request),
    Act(Upstream),
    Recipes(u32),
    Creative(Creative),
    Payload(Got),
}

pub struct Server {
    listener: ServerConnectionListener,
    /// 单人世界对局域网开放时来客从这里进来（openspec 变更 open-to-lan）。
    pub lan: Option<Lan>,
    /// 按进来的先后。
    pub players: Vec<ServerPlayer>,
    /// 收到还没办的，按收到的先后。
    inbox: Vec<(ConnectionHandle, Incoming)>,
    /// 声音的音高这类只管好听的随机数，不动世界的。
    rng: Rng,
    /// 编好的区块，所有玩家共用。
    pub chunks: Chunks,
    /// 单人的服务端：房主和它在一个进程里，模组消息不编码。
    embedded: bool,
    /// 房主的客户端有自己的 `Game`，不和服务端共用一个（[`Server::embedded_apart`]）。
    apart: bool,
    /// 发给房主的模组消息，等他取走。
    pub to_local: Vec<(usize, PayloadValue)>,
    pub block_entities: BlockEntities,
    /// 局域网来客（openspec 变更 lan-guests）。
    pub(crate) guests: crate::guests::Guests,
    /// 实体的跟踪范围打几折（百分比），见 `sync::interest`。None = 不限范围、每刻都发（单人；局域网来客照 100）。
    pub broadcast: Option<i32>,
    /// 刷屏、发包的上限（openspec 变更 server-limits），只有专用服务器设。
    pub limits: Limits,
    /// 掉落物和飞着的，客户端会算成什么样。
    flight: Flight,
    /// 走世界时说给所有人的话（函数里的 `say`、死亡消息），等专用服务器取去记日志。单人没有日志，不攒。
    pub said: Vec<Text>,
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
        Server::with_mods(listener, options, &Hooks::default())
    }

    /// 同 [`Self::new`]，`mods` 里登记的消息在网络上走得了：客户端要装着一样的才进得来。
    pub fn with_mods(listener: Listener, options: ServerOptions, mods: &Hooks) -> Result<Server, ProtocolError> {
        // 物品组件的名字要先登记，读客户端发来的东西时只认登记过的
        crate::stack::init();
        let protocols = Protocols::game(payloads::registry(mods).map_err(ProtocolError)?)?;
        let listener = ServerConnectionListener::new(listener, protocols, options);
        Ok(Server {
            listener,
            lan: None,
            players: Vec::new(),
            inbox: Vec::new(),
            rng: Rng::new(0x2545_F491_4F6C_DD1D),
            chunks: Chunks::default(),
            block_entities: BlockEntities::default(),
            embedded: false,
            apart: false,
            to_local: Vec::new(),
            guests: Default::default(),
            broadcast: None,
            limits: Limits::default(),
            flight: Flight::default(),
            said: Vec::new(),
        })
    }

    /// 单人：只收内存连接的服务端，加上已经连好、进了游戏阶段的本地玩家。不起线程，不开端口。
    pub fn embedded(profile: GameProfile) -> Result<(Server, ClientConnection), String> {
        Server::connect_local(profile, &Hooks::default(), Arc::default())
    }

    /// 同 [`Self::embedded`]，但房主的客户端有自己的 `Game`，服务端在另一条线程上（openspec 变更 server-thread）：枪、
    /// 界面这些动作和结果也走连接。`client` = 客户端的登记表（[`payloads::client_registry`]）。
    pub fn embedded_apart(profile: GameProfile, mods: &Hooks, client: Arc<NetworkRegistry>) -> Result<(Server, ClientConnection), String> {
        let (mut server, connection) = Server::connect_local(profile, mods, client)?;
        server.apart = true;
        Ok((server, connection))
    }

    fn connect_local(profile: GameProfile, mods: &Hooks, client: Arc<NetworkRegistry>) -> Result<(Server, ClientConnection), String> {
        let name = profile.name.clone();
        let options = ServerOptions { max_players: 1, singleplayer_profile: Some(profile), ..Default::default() };
        let mut server = Server::with_mods(Listener::memory(ServerConfig::new(HANDSHAKE_VERSION)), options, mods).map_err(|e| e.to_string())?;
        server.embedded = true;
        let connection = server.listener.listener().connect_local(ClientConfig::new(HANDSHAKE_VERSION)).map_err(|e| e.to_string())?;
        let protocols = Protocols::game(client).map_err(|e| e.to_string())?;
        let mut client = ClientConnection::new(connection, protocols, ClientOptions::new(&name));
        // 客户端先进游戏，服务端下一轮才收到它的确认，所以记着
        let mut joined: Result<bool, String> = Ok(false);
        for _ in 0..MAX_ROUNDS {
            server.poll(&mut EmbeddedHooks);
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
    pub fn receive(&mut self, _: &mut Game, hooks: &mut dyn ServerHooks) -> Vec<ServerEvent> {
        self.poll(hooks)
    }

    fn poll(&mut self, hooks: &mut dyn ServerHooks) -> Vec<ServerEvent> {
        self.listener.tick(hooks);
        let mut inlet = Inlet::default();
        self.listener.process(&mut inlet, |inlet, e| inlet.0.push(Inbound::Event(e)));
        if let Some(lan) = &self.lan {
            lan.poll(&mut inlet);
        }
        let mut events = Vec::new();
        for got in inlet.0 {
            // 模组消息和别的包排在一条队里，按到的先后办
            let e = match got {
                Inbound::Event(e) => e,
                Inbound::Payload(from, got) => {
                    if let Some(p) = self.players.iter_mut().find(|p| p.connection == from) {
                        p.load.packet();
                    }
                    self.inbox.push((from, Incoming::Payload(got)));
                    continue;
                }
            };
            events.push(e);
            match events.last().expect("刚放进去") {
                ServerEvent::PlayerJoined { connection, profile, registries, .. } => {
                    let seen = Seen { dialog: dialog::Seen::new(registries), enchantment: enchantment::Seen::new(registries), ..Default::default() };
                    self.players.push(ServerPlayer { connection: connection.clone(), profile: profile.clone(), id: None, seen, acks: Acks::default(), page: None, aimed: 0.0, listed: Vec::new(), load: Load::default(), heard: Heard::default() });
                }
                ServerEvent::PlayerLeft { connection, .. } => self.players.retain(|p| p.connection != *connection),
                // 这时他可能还没有编号，由拿到事件的一方在他进来以后办（[`Self::update_options`]）
                ServerEvent::InformationChanged { .. } => {}
                ServerEvent::Packet { connection, packet } => {
                    if let Some(p) = self.players.iter_mut().find(|p| p.connection == *connection) {
                        p.load.packet();
                    }
                    if let Some(r) = packet.get::<ServerboundChunkBatchReceived>() {
                        if let Some(p) = self.players.iter_mut().find(|p| p.connection == *connection) {
                            p.seen.chunk.sender.acknowledged(r.desired_chunks_per_tick);
                        }
                        continue;
                    }
                    if let Some(r) = packet.get::<ServerboundLevelGeneratorReady>() {
                        if let Some(p) = self.players.iter_mut().find(|p| p.connection == *connection) {
                            p.seen.chunk.answered(r.built);
                        }
                        continue;
                    }
                    if let Some(f) = packet.get::<ServerboundLevelFar>() {
                        if let Some(p) = self.players.iter_mut().find(|p| p.connection == *connection) {
                            p.seen.chunk.look_far(f.distance);
                        }
                        continue;
                    }
                    if let Some(w) = packet.get::<ServerboundLevelSketchWanted>() {
                        if let Some(p) = self.players.iter_mut().find(|p| p.connection == *connection) {
                            p.seen.chunk.ask_sketch(&w.pieces);
                        }
                        continue;
                    }
                    if let Some(w) = packet.get::<ServerboundLevelChunkWanted>() {
                        if let Some(p) = self.players.iter_mut().find(|p| p.connection == *connection) {
                            p.seen.chunk.wanted((w.pos[0], w.pos[1]));
                        }
                        continue;
                    }
                    if let Some(r) = packet.get::<protocol::game::inventory::ServerboundRecipeRevision>() {
                        self.inbox.push((connection.clone(), Incoming::Recipes(r.revision)));
                        continue;
                    }
                    if let Some(i) = Creative::of(packet).map(Incoming::Creative).or_else(|| action::read(packet).map(Incoming::Act)) {
                        self.inbox.push((connection.clone(), i));
                        continue;
                    }
                    match play::read(packet).or_else(|| Request::read(packet).map(|r| r.map(|r| vec![r]))) {
                        Some(Ok(list)) => self.inbox.extend(list.into_iter().map(|r| (connection.clone(), Incoming::Say(r)))),
                        Some(Err(reason)) => connection.disconnect(reason),
                        None => {}
                    }
                }
            }
        }
        events
    }

    /// 他在游戏里改了设置（`ServerPlayer.updateOptions`）。给他的区块每刻照 `Client::view_distance` 算，下次发的时候就跟着变。
    pub(crate) fn update_options(&self, game: &mut Game, connection: &ConnectionHandle, information: ClientInformation) {
        let Some(id) = self.players.iter().find(|p| p.connection == *connection).and_then(|p| p.id) else { return };
        let left = information.main_hand == 0;
        game.as_player(id, |g| (g.client.language, g.client.view_distance, g.client.left_handed) = (information.language, information.view_distance.into(), left));
    }

    /// 办收到的聊天、命令、补全和动作，在 [`Self::receive`] 之后调。不只在一刻开头：两刻之间收到的也当场办，
    /// 照 `MinecraftServer.waitUntilNextTick`。
    pub fn requests(&mut self, game: &mut Game, w: &mut impl EditWorld) {
        self.requests_on(game, w, None);
    }

    /// 同 [`Self::requests`]，`host` 是专用服务器的名单和连接。
    pub fn requests_on(&mut self, game: &mut Game, w: &mut impl EditWorld, mut host: Option<&mut dyn ServerHost>) {
        if !self.inbox.is_empty() {
            // 用传输层量的：保活 15 秒才量一次，还要慢慢平均。WebSocket 头一次 ping 回来之前当 0
            // 生物的位置隔几刻发一次的，他的画面还要晚一个间隔少一刻
            let late = self.range(false).map_or(Duration::ZERO, |_| Duration::from_millis(50) * (MOB_EVERY - 1));
            let rtt = |p: &ServerPlayer| p.connection.transport().stats().rtt.unwrap_or_default() + late;
            game.past.set_rtt(self.players.iter().filter(|p| !p.connection.is_memory_connection()).filter_map(|p| Some((p.id?, rtt(p)))));
        }
        for (from, incoming) in std::mem::take(&mut self.inbox) {
            // 后面的包里他可能已经走了
            let Some(p) = self.players.iter_mut().find(|p| p.connection == from).filter(|p| !p.load.kicked) else { continue };
            let request = match incoming {
                Incoming::Say(request) => request,
                Incoming::Creative(c) | Incoming::Payload(Got::Creative(c)) => {
                    if let Some(who) = p.id {
                        let done = game.as_player(who, |g| action::creative(c, || p.load.drop_item(), g, w, &mut p.page, &mut p.seen.inventory));
                        // 照原版解不开包时断开，他后面的也不办了
                        if let Some(Err(e)) = done {
                            p.load.kicked = true;
                            p.connection.disconnect(Component::translatable_with("disconnect.genericReason", [e.0]));
                        }
                    }
                    continue;
                }
                Incoming::Recipes(revision) => {
                    p.seen.recipes.confirm(revision);
                    continue;
                }
                Incoming::Act(up) => {
                    if matches!(up.action, Action::PlaceRecipe { .. } | Action::ContainerButtonClick { .. } | Action::ContainerClick { .. })
                        && !p.seen.recipes.current(game.cmd.engine.world_rules())
                    {
                        p.seen.inventory.resend();
                        continue;
                    }
                    if let Some(who) = p.id {
                        game.as_player(who, |g| match up.action {
                            Action::Ui(a) => action::ui(a, g, w, &mut p.page, &mut p.seen.inventory),
                            _ => action::handle(up, g, w, &mut p.seen.inventory),
                        });
                    }
                    continue;
                }
                Incoming::Payload(got) => {
                    if matches!(got, Got::Ui(game::menu::UiAct::Choose(_) | game::menu::UiAct::Fuel { .. }))
                        && !p.seen.recipes.current(game.cmd.engine.world_rules())
                    {
                        p.seen.inventory.resend();
                        continue;
                    }
                    if let Some(who) = p.id {
                        game.as_player(who, |g| match got {
                            Got::Mod(kind, value) => g.payload(kind, &value, &p.profile.name, w),
                            Got::Ui(a) => action::ui(a, g, w, &mut p.page, &mut p.seen.inventory),
                            // 上面办了
                            Got::Creative(_) => {}
                        });
                    }
                    continue;
                }
            };
            match (request, p.id) {
                (Request::Aimed(tick), _) => p.aimed = tick,
                (Request::Action { action, sequence }, id) => {
                    // 只管紧跟着的那一个动作
                    let seen = std::mem::take(&mut p.aimed);
                    if let Some(id) = id {
                        game.as_player(id, |g| {
                            if let Some(action) = play::accept(g, action, seen, &*w) {
                                g.act(action, w);
                            }
                            if let Some(at) = g.hands_on.refused.take() {
                                let at = format!("{}, {}, {}", at.x, at.y, at.z);
                                let content = Component::translatable_with("build.spawn_protection", [at]).with_color(ChatFormatting::Red.rgb());
                                let _ = from.send(ClientboundSystemChat { content, overlay: true });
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
                        game.as_player(id, |g| {
                            play::look(&mut g.player, y_rot, x_rot);
                            let turn = [g.player.y_rot, g.player.x_rot];
                            if let Some(walk) = &mut g.walks {
                                walk.looked(turn);
                            }
                        });
                    }
                }
                (Request::Ack(n), _) => p.acks.up_to(n),
                // 照 `ServerGamePacketListenerImpl.handleClientCommand`、`handlePlayerAbilities`
                (Request::Respawn, Some(who)) => {
                    game.as_player(who, |g| if !g.player.alive() { g.respawn() });
                }
                (Request::Fly(on), Some(who)) => {
                    p.seen.own.told_flying(on);
                    // 不许飞的：下一次比出来不一样，发回去叫他落下来
                    game.as_player(who, |g| g.player.flying = on && g.player.may_fly());
                }
                (Request::GetUp, Some(who)) => _ = game.as_player(who, |g| g.wake(w)),
                (Request::Respawn | Request::Fly(_) | Request::GetUp, None) => {}
                (Request::Chat(message), _) => {
                    let said = Component::translatable_with("chat.type.text", [p.profile.name.clone(), message]);
                    if let Some(h) = &mut host {
                        h.log(chat::text(&said));
                    }
                    let ok = p.load.chat(self.limits);
                    self.send_to_all(chat::system(said));
                    self.spammed(ok, &from, &mut host);
                }
                (Request::Command(_), None) => {
                    let _ = from.send(chat::system(chat::feedback(&Feedback::Failure(Text::translatable("command.unknown.command", &[])))));
                }
                (Request::Suggestions { id, command }, None) => {
                    let _ = from.send(chat::suggestions(id, &command, Vec::new()));
                }
                (Request::Command(line), Some(who)) => {
                    let ok = p.load.command(self.limits);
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
                    self.spammed(ok, &from, &mut host);
                }
                (Request::Suggestions { id, command }, Some(who)) => {
                    let list = game.as_player(who, |g| g.completions(command.strip_prefix('/').unwrap_or(&command)));
                    let _ = from.send(chat::suggestions(id, &command, list.unwrap_or_default()));
                }
            }
        }
    }

    /// `ok` 是假的就踢了他，管理员不踢（`detectRateSpam`）。
    fn spammed(&mut self, ok: bool, who: &ConnectionHandle, host: &mut Option<&mut dyn ServerHost>) {
        let Some(p) = self.players.iter_mut().find(|p| !ok && p.connection == *who) else { return };
        let me = NameAndId { id: p.profile.id.0, name: p.profile.name.clone() };
        if !host.as_mut().is_some_and(|h| h.is_op(&me)) {
            p.kick("disconnect.spam");
        }
    }

    /// 权威一侧给各人攒着的话和标题发出去，在 [`Self::send`]、[`Self::send_changes`] 之前调。不在 `Game` 里的
    /// 听到的和房主一样。
    pub fn chat(&mut self, game: &mut Game) {
        let said = std::mem::take(&mut game.cmd.log);
        if !self.embedded {
            self.said.extend(said);
        }
        let mut lines = Vec::new();
        let mut titles = Vec::new();
        let mut hints = Vec::new();
        for p in self.players.iter().filter(|p| p.id.is_some()) {
            p.turn(game, |g| {
                lines.append(&mut g.cmd.chat);
                titles.append(&mut g.cmd.titles);
                // 和客户端共用一个 `Game` 的由它自己取（`Controller::take_out`）；开、关界面走容器的包
                if self.apart || !p.connection.is_memory_connection() {
                    hints.extend(std::mem::take(&mut g.out).iter().filter_map(chat::hint));
                    hints.extend(g.hands_on.note.take());
                }
                let toasts = g.cmd.engine.take_toasts();
                if !toasts.is_empty() {
                    let _ = p.connection.send(crate::sync::advancement::write(toasts, &g.lv));
                }
            });
            for h in hints.drain(..) {
                let _ = p.connection.send(ClientboundSystemChat { content: chat::component(&h), overlay: true });
            }
            let packets = lines.drain(..).map(|t| Arc::new(chat::system(chat::component(&t))) as AnyPacket).chain(titles.drain(..).map(|t| chat::title(&t)));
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

    /// 声音、粒子和别的一次性表现发给够近的人，在 [`Self::send`] 之前调。`t` = 刚走完的一刻，两刻之间（开枪）没有。
    pub fn effects(&mut self, game: &mut Game, t: Option<&mut Ticked>, w: &impl Blocks) {
        let mut shows = std::mem::take(&mut game.shows);
        if let Some(t) = t {
            self.hands(game, game.id, &t.events, w);
            for (id, t) in &t.others.people {
                self.hands(game, *id, &t.events, w);
            }
            shows.append(&mut t.shows);
        }
        self.show(game, shows, &|p| w.block(p.x, p.y, p.z));
    }

    /// 同 [`Self::effects`]，几个人一起走完的一刻。只取走表现，别的留着给后面的人看。
    pub fn effects_of(&mut self, game: &mut Game, round: &mut Round, w: &impl Blocks) {
        let mut shows = Vec::new();
        for (id, t) in &mut round.people {
            self.hands(game, *id, &t.events, w);
        }
        shows.append(&mut round.shows);
        self.show(game, shows, &|p| w.block(p.x, p.y, p.z));
    }

    /// 编号是 `id` 的人这一刻动手的声音、碎屑、裂纹和脚步，发给够近的人（openspec 变更 net-block-effects）。
    fn hands(&mut self, game: &mut Game, id: u32, events: &[Event], w: &impl Blocks) {
        let Some(p) = self.players.iter_mut().find(|p| p.id == Some(id)) else { return };
        // 和客户端共用一个 `Game` 的自己放了
        let told = self.apart || !p.connection.is_memory_connection();
        for e in events {
            if let Event::Say(key, args) = e
                && let Some(text) = chat::hint(&Out::Say(key, args.clone())).filter(|_| told)
            {
                let _ = p.connection.send(ClientboundSystemChat { content: chat::component(&text), overlay: true });
            }
        }
        let Some(out) = game.as_player(id, |g| p.heard.tick(g, events, w, &mut self.rng, told)) else { return };
        for (out, all) in out {
            for p in self.players.iter().filter(|p| all || p.id != Some(id)) {
                if p.turn(game, |g| g.player.pos).is_some_and(|ear| out.reaches(ear)) {
                    let _ = p.connection.send_any(out.packet.clone());
                }
            }
        }
    }

    fn show(&mut self, game: &mut Game, shows: Vec<Show>, at: &dyn Fn(IVec3) -> BlockId) {
        // 不在 `Game` 里的听到的和房主一样
        let ears: Vec<_> = self.players.iter().map(|p| p.turn(game, |g| g.player.pos)).collect();
        for s in shows {
            let Some(out) = effects::write(s, &mut self.rng, at) else { continue };
            for (p, _) in self.players.iter().zip(&ears).filter(|(_, ear)| ear.is_some_and(|e| out.reaches(e))) {
                // 发不出去的已经断了，下一刻会收到他离开的事件
                let _ = p.connection.send_any(out.packet.clone());
            }
        }
    }

    pub(crate) fn send_to_all<T: std::any::Any + Send + Sync>(&self, packet: T) {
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

    /// 一刻走完、[`Self::send`] 之前：照客户端的算法算一遍掉落物和飞着的东西该在哪，算对了的不用发
    /// （openspec 变更 net-entity-pace）。`ran` = 这一刻世界动了没有。没调过的话动了就发。
    pub fn foresee(&mut self, game: &mut Game, ran: bool, w: &impl Blocks) {
        if self.players.iter().all(|p| p.connection.is_memory_connection()) {
            self.flight = Flight::default();
            return;
        }
        game.lv.name_objects();
        self.flight.foresee(game, ran, w);
    }

    /// 一刻走完：每个玩家看到的往前走一刻，和真的不一样的发出去。
    pub fn send(&mut self, game: &mut Game) {
        for p in &mut self.players {
            if !p.load.tick(self.limits) {
                p.kick("disconnect.exceeded_packet_rate");
            }
        }
        self.compare(game, true, false);
    }

    /// 跟踪范围打几折：房主自己（`local`）不限，局域网来客照原版的 100%。
    fn range(&self, local: bool) -> Option<i32> {
        self.broadcast.or((self.embedded && !local).then_some(100))
    }

    /// 补跑的一刻走完（刻速超过 20、冲刺）：只告诉同进程的，网络上的客户端没有多走这一刻。
    pub fn send_extra(&mut self, game: &mut Game) {
        self.compare(game, true, true);
    }

    fn compare(&mut self, game: &mut Game, ticked: bool, extra: bool) {
        self.player_list();
        game.lv.name_objects();
        // 单人的攻击不经过网络，不用记
        if ticked && self.players.iter().any(|p| !p.connection.is_memory_connection()) {
            game.past.record(&game.mobs);
        }
        let (mine, others, apart) = (self.range(true), self.range(false), self.apart);
        let signals = ticked.then(|| crate::sync::waypoint::Signals::new(game));
        let range = |p: &ServerPlayer| if p.connection.is_memory_connection() { mine } else { others };
        let his_turn = |p: &ServerPlayer| !extra || p.connection.is_memory_connection();
        for p in self.players.iter_mut().filter(|p| his_turn(p)) {
            let mut seen = std::mem::take(&mut p.seen);
            p.turn(game, |g| seen.send_first(g, &p.connection, ticked));
            p.seen = seen;
        }
        self.send_entities(game, ticked, range, his_turn);
        for p in self.players.iter_mut().filter(|p| his_turn(p)) {
            let mut seen = std::mem::take(&mut p.seen);
            p.turn(game, |g| {
                seen.send_last(g, &p.connection, range(p), &self.flight, signals.as_ref());
                let table = g.cmd.engine.world_rules();
                if seen.recipes.changed(table) {
                    // 先发新结果格，再在同一条可靠通道发配方表。收到最后一片就可以确认这份界面。
                    g.menu.set_recipes(table, &g.inv);
                    g.ui_out.retain(|o| !matches!(o, game::menu::UiOut::Ghost(_)));
                    seen.inventory.resend();
                }
                if p.id.is_some() {
                    seen.inventory.send(g, &p.connection, ticked);
                }
                seen.recipes.send(table, &p.connection);
                if p.id.is_some() {
                    if ticked {
                        seen.map.send(g, &p.connection);
                    }
                    // 共用一个 `Game` 的界面自己从里面取
                    if apart || !p.connection.is_memory_connection() {
                        if !g.ui_out.is_empty() {
                            payloads::send_out(&p.connection, std::mem::take(&mut g.ui_out), seen.recipes.revision(), g.menu.id);
                        }
                    }
                }
            });
            p.seen = seen;
        }
        self.send_own(game, ticked);
        // 补跑的一刻只发给同进程的，等下一个整的一刻一起发
        if !extra {
            attachment::send(game, &mut self.players, self.embedded && !self.apart, ticked);
        }
        self.send_payloads(game);
    }

    /// 实体发给各人：每人只看世界、只改自己那一份，人多时分给几条线程，各人收到的和先后与一条线程时一样。
    fn send_entities(&mut self, game: &Game, ticked: bool, range: impl Fn(&ServerPlayer) -> Option<i32>, his_turn: impl Fn(&ServerPlayer) -> bool) {
        let (scene, flight) = (Scene::new(game), &self.flight);
        let mut tasks = Vec::with_capacity(self.players.len());
        for p in self.players.iter_mut().filter(|p| his_turn(p)) {
            // 不在 `Game` 里的按房主算（[`ServerPlayer::turn`]）
            let viewer = match p.id {
                Some(id) => game.body_of(id).map(|player| Viewer { id, player }),
                None => Some(Viewer { id: game.id, player: &game.player }),
            };
            let Some(viewer) = viewer else {
                if ticked {
                    p.seen.tick_entities();
                }
                continue;
            };
            let broadcast = range(p);
            let mods = p.seen.ask_mods(&scene, viewer, broadcast, flight);
            tasks.push(Task { seen: &mut p.seen, to: &p.connection, viewer, broadcast, mods });
        }
        match &game.lv.threads {
            Some(t) if tasks.len() >= t.crowd => t.pools.tick_each(&mut tasks, |t| t.run(&scene, flight, ticked)),
            _ => tasks.iter_mut().for_each(|t| t.run(&scene, flight, ticked)),
        }
    }

    /// 模组攒着的消息发出去。对端没有这一种（可选的）就不发给他。
    fn send_payloads(&mut self, game: &Game) {
        let hooks = &game.lv.hooks;
        // 换人之前就写上了名字，剩下的是现在这个人的
        hooks.address_replies(&game.cmd.me.name);
        for (kind, to, value) in hooks.take_payloads_to_client() {
            for p in &self.players {
                let local = self.embedded && p.id == Some(sim::mob::PLAYER);
                let named = |name: &String| p.profile.name == *name || local && game.cmd.me.name == *name;
                let his = match &to {
                    PayloadTarget::All => true,
                    PayloadTarget::Player(name) => named(name),
                    PayloadTarget::Sender | PayloadTarget::Around { but: Some(But::Sender), .. } => unreachable!("上面都写上了名字"),
                    PayloadTarget::Around { but: Some(But::Player(name)), .. } if named(name) => false,
                    PayloadTarget::Around { at, radius: Some(r), .. } => {
                        p.id.and_then(|id| game.body_of(id)).is_some_and(|b| b.pos.distance_squared(*at) < r * r)
                    }
                    // 房主手里的比他看得到的多，多收不要紧
                    PayloadTarget::Around { at, radius: None, .. } => local || p.seen.chunk.sender.sent(((at.x.floor() as i32) >> 4, (at.z.floor() as i32) >> 4)),
                };
                if his && local {
                    self.to_local.push((kind, value.clone()));
                } else if his {
                    payloads::send(&p.connection, hooks, kind, value.clone());
                }
            }
        }
    }

    /// 各人自己的状态；谁刚死了，死亡消息说给所有人（`ServerPlayer.die`）。
    fn send_own(&mut self, game: &Game, ticked: bool) {
        let mut said = Vec::new();
        for p in &mut self.players {
            if let Some(id) = p.id
                && let Some(message) = p.seen.own.send(game, id, &p.connection, ticked)
            {
                said.push((id, message));
            }
        }
        for (dead, message) in said {
            self.say_death(game, dead, message);
        }
    }

    /// 死亡消息说给谁看他的队伍的 `deathMessageVisibility`。只有说给所有人的进日志：另外几种原版走
    /// `broadcastSystemToTeam`、`broadcastSystemToAllExceptTeam`，那两个不记。
    fn say_death(&mut self, game: &Game, dead: u32, message: Component) {
        let team_of = |id| game.cmd.engine.scoreboard.team_of(game.name_of(id));
        let team = team_of(dead);
        let shown = team.map_or(Visibility::Always, |(_, t)| t.death_message_visibility);
        if shown == Visibility::Always {
            if !self.embedded {
                self.said.push(chat::text(&message));
            }
            self.send_to_all(chat::system(message));
            return;
        }
        let packet: AnyPacket = Arc::new(chat::system(message));
        for p in &self.players {
            let Some(id) = p.id else { continue };
            let mate = team_of(id).map(|t| t.0) == team.map(|t| t.0);
            let hears = match shown {
                Visibility::Always => true,
                Visibility::Never => false,
                Visibility::HideForOtherTeams => mate && id != dead,
                Visibility::HideForOwnTeam => !mate,
            };
            if hears {
                let _ = p.connection.send_any(packet.clone());
            }
        }
    }

    /// 收他报的走到哪了、转到哪了。返回动了没有，None = 不是这种包。数不对的断开。
    pub fn walked(&mut self, game: &mut Game, from: &ConnectionHandle, packet: &Received) -> Option<bool> {
        let p = self.players.iter_mut().find(|p| p.connection == *from)?;
        match game.as_player(p.id?, |g| walk::packet(packet, g))? {
            Err(reason) => {
                from.disconnect(reason);
                Some(false)
            }
            Ok(moved) => moved,
        }
    }

    /// 一刻走完：被挪走了的人告诉他在哪。
    pub fn send_positions(&mut self, game: &mut Game) {
        for p in &mut self.players {
            let Some(id) = p.id else { continue };
            let over = game.as_player(id, |g| {
                walk::send(g, &p.connection);
                g.walks.as_ref().is_some_and(|w| w.floated_too_long())
            });
            if over == Some(true) && !p.load.kicked {
                p.kick("multiplayer.disconnect.flying");
            }
        }
    }

    /// 不在一刻里的改动（面板上改时间，等地形时时间照走）：只比，不往前走。
    pub fn send_changes(&mut self, game: &mut Game) {
        self.compare(game, false, false);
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

    /// 紧跟在 [`Self::send_chunks`] 后面：各人手里那些列的方块实体，刚到的给全部，别的给变了的
    /// （openspec 变更 block-entity-sync）。每次都把世界里的全比一遍，一刻一次就够。
    pub fn send_block_entities(&mut self, lv: &sim::level::Level, store: &ChunkStore) {
        self.block_entities.send(lv, store, &mut self.players);
    }

    /// 紧跟在 [`Self::send_block_entities`] 后面，走同一条通道：告示牌上原来的字先到（`ServerPlayer.openTextEdit`）。
    /// `opened` = 这一刻谁打开了什么（[`action::opened`]），`at` = 那一格是什么方块。走远了、方块换了的页面顺便关掉。
    pub fn open_pages(&mut self, game: &Game, opened: Vec<(u32, Menu)>, at: impl Fn(IVec3) -> BlockId) {
        for p in &mut self.players {
            let who = p.page.and(p.id).and_then(|id| game.people().find(|q| q.id == id));
            p.page = p.page.filter(|q| who.as_ref().is_some_and(|b| q.valid(b.player, &at)));
        }
        for (id, menu) in opened {
            // 别人正在写的告示牌打不开（`SignBlock.otherPlayerIsEditingSign`）
            let taken = |p: &ServerPlayer| p.id != Some(id) && p.page.is_some_and(|q| matches!((q.menu, menu), (Menu::Sign(a, _), Menu::Sign(b, _)) if a == b));
            if self.players.iter().any(taken) {
                continue;
            }
            let Some(p) = self.players.iter_mut().find(|p| p.id == Some(id)) else { continue };
            let (page, packet) = Page::open(menu, &at).unzip();
            p.page = page;
            if let Some(packet) = packet {
                // 发不出去的已经断了
                let _ = p.connection.send_any(packet);
            }
        }
    }

    pub fn listener(&self)-> &ServerConnectionListener {
        &self.listener
    }

    pub fn listener_mut(&mut self) -> &mut ServerConnectionListener {
        &mut self.listener
    }
}
