//! 服务端：接连接、登录、配置、保活。照 `ServerConnectionListener`、`ServerLoginPacketListenerImpl`、
//! `ServerConfigurationPacketListenerImpl`（含 NeoForge 的补丁）和 `ServerCommonPacketListenerImpl`。

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

use net::Bytes;
use world::id::Identifier;

use crate::auth::{SessionVerifier, Unavailable, in_background, server_hash};
use crate::component::Component;
use crate::connection::{Connection, ConnectionHandle, ConnectionOptions, SendError, generic};
use crate::info::{ConnectionProtocol, PacketFlow, Received};
use crate::negotiation::{ModDifference, ModInfo, NegotiableNetworkComponent, NegotiationFailure, negotiate};
use crate::packets::*;
use crate::payload::NetworkPayloadSetup;
use crate::queue::{Event, Item, Queue, as_payload};
use crate::registry::{KnownPack, RegistryAccess};
use crate::status::{PingRequest, PongResponse, ServerStatus, StatusRequest, StatusResponse};
use crate::task::{ConfigurationTask, RegisterConfigurationTasksEvent};
use crate::uuid::{GameProfile, Uuid};

/// 每条连接一次 `tick` 最多处理几个包，免得一个人占住整个服务器。
pub(crate) const MAX_PACKETS_PER_TICK: usize = 4096;
/// 积了这么多还没被 `process` 取走时先不收，让传输层把对端堵住。
pub(crate) const MAX_PENDING: usize = 65536;

/// 各种时限，默认照原版。
#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    /// 连上以后多久要登录完，照 `ServerLoginPacketListenerImpl.MAX_TICKS_BEFORE_LOGIN`。
    pub login: Duration,
    /// 多久发一次保活，照 `ServerCommonPacketListenerImpl.LATENCY_CHECK_INTERVAL`。
    pub keep_alive: Duration,
    /// 多久什么都没收到算断线，照 `Connection` 的 `ReadTimeoutHandler`。
    pub read: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts { login: Duration::from_secs(30), keep_alive: Duration::from_secs(15), read: Duration::from_secs(30) }
    }
}

pub struct ServerOptions {
    /// 同时在游戏里的人数上限。
    pub max_players: usize,
    /// 单人玩家的档案：这个名字从内存通道进来时用它，不另算 UUID。
    pub singleplayer_profile: Option<GameProfile>,
    /// 向谁验证账号；空的是离线模式。内存通道进来的不验证。
    pub verifier: Option<Arc<dyn SessionVerifier>>,
    /// 验证时把客户端的 IP 一起给账号服务器比，照 `prevent-proxy-connections`。
    pub prevent_proxy_connections: bool,
    /// 收不收别的服务器转来的，照 `MinecraftServer.acceptsTransfers`。
    pub accepts_transfers: bool,
    /// 装了哪些模组，协商失败时用来说明差在哪。
    pub mods: Vec<ModInfo>,
    pub timeouts: Timeouts,
    /// `payloads` 由 [`Protocols`] 决定，这里填的不用。
    pub connection: ConnectionOptions,
}

impl Default for ServerOptions {
    fn default() -> Self {
        ServerOptions {
            max_players: 20,
            singleplayer_profile: None,
            verifier: None,
            prevent_proxy_connections: false,
            accepts_transfers: false,
            mods: Vec::new(),
            timeouts: Timeouts::default(),
            connection: ConnectionOptions::default(),
        }
    }
}

/// 一个同步类配置文件。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigFile {
    pub file_name: String,
    pub contents: Bytes,
}

/// 配置阶段发给客户端的内容。
#[derive(Clone, Debug, Default)]
pub struct ServerData {
    pub brand: String,
    /// 开启的功能。
    pub enabled_features: Vec<Identifier>,
    /// 模组自定的功能开关，两端要一样。
    pub modded_features: Vec<Identifier>,
    /// 服务端启用的数据包。
    pub known_packs: Vec<KnownPack>,
    pub registries: Arc<RegistryAccess>,
    pub configs: Vec<ConfigFile>,
    /// 要客户端装的资源包，照 `MinecraftServer.getServerResourcePack`。
    pub resource_pack: Option<ResourcePackPush>,
}

/// 由调用方决定的事。都在 `tick` 里调。
pub trait ServerHooks {
    /// 每条连接进入配置阶段时要一次。
    fn server_data(&mut self, profile: &GameProfile) -> Arc<ServerData>;

    /// 封禁、白名单。返回原因就拒绝。登录时和进游戏前各问一次。
    fn can_player_login(&mut self, ip: Option<IpAddr>, profile: &GameProfile) -> Option<Component> {
        let _ = (ip, profile);
        None
    }

    /// 有人不登录只问状态，照 `MinecraftServer.getStatus`。返回空就不回答，直接断开。
    fn status(&mut self) -> Option<ServerStatus> {
        None
    }

    /// 账号没验证过，`detail` 是给服主看的原因。对方已经要断开了，这里只用来记日志。
    fn verification_failed(&mut self, name: &str, detail: &str) {
        let _ = (name, detail);
    }

    fn can_bypass_player_limit(&mut self, profile: &GameProfile) -> bool {
        let _ = profile;
        false
    }

    /// 出生点准备好了没有，每次 `tick` 问一遍，照 `PrepareSpawnTask`。
    fn prepare_spawn(&mut self, connection: &ConnectionHandle) -> Result<bool, String> {
        let _ = connection;
        Ok(true)
    }
}

/// 玩家为什么离开世界。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LeaveReason {
    Disconnected(Component),
    /// 回到配置阶段，之后会再进来。
    Reconfiguring,
}

/// 按发生的次序从 [`ServerConnectionListener::process`] 交出来。
#[derive(Clone, Debug)]
pub enum ServerEvent {
    /// `registries` 是配置阶段给他的那些。
    PlayerJoined { connection: ConnectionHandle, profile: GameProfile, information: ClientInformation, registries: Arc<RegistryAccess> },
    PlayerLeft { connection: ConnectionHandle, reason: LeaveReason },
    /// 在游戏里改了设置，`information` 是新的。
    InformationChanged { connection: ConnectionHandle, information: ClientInformation },
    /// 游戏阶段的一个包。
    Packet { connection: ConnectionHandle, packet: Received },
}

/// 配置任务。框架自己的几个要用到连接的内部状态，所以不走 [`ConfigurationTask`]。
enum Task {
    SyncRegistries,
    SynchronizeRegistries,
    SyncConfig,
    CheckFeatureFlags,
    ServerResourcePack,
    Custom(Box<dyn ConfigurationTask>),
    PrepareSpawn,
    JoinWorld,
}

impl Task {
    fn name(&self) -> String {
        match self {
            Task::SyncRegistries => "neoforge:sync_registries".into(),
            Task::SynchronizeRegistries => "minecraft:synchronize_registries".into(),
            Task::SyncConfig => "neoforge:sync_config".into(),
            Task::CheckFeatureFlags => "neoforge:check_feature_flags".into(),
            Task::ServerResourcePack => "minecraft:server_resource_pack".into(),
            Task::Custom(t) => t.task_type().to_string(),
            Task::PrepareSpawn => "minecraft:prepare_spawn".into(),
            Task::JoinWorld => "minecraft:join_world".into(),
        }
    }
}

struct Configuration {
    data: Arc<ServerData>,
    /// 协商完了没有。
    negotiated: bool,
    tasks: VecDeque<Task>,
    current: Option<Task>,
    /// 问了已知数据包，还没答。
    selecting_packs: bool,
}

enum Phase {
    Hello,
    /// 问过状态了：只等量往返时间的那个包，照 `ServerStatusPacketListenerImpl`。
    Status,
    /// 要对方去账号服务器登记，等他说登记好了。
    Key { name: String, challenge: Vec<u8> },
    /// 在问账号服务器。
    Authenticating { name: String, answer: Receiver<Result<Option<GameProfile>, Unavailable>> },
    WaitingForDupeDisconnect,
    /// 发了 `login_finished`，等确认。
    ProtocolSwitching,
    Configuration(Box<Configuration>),
    Play,
    /// 发了 `start_configuration`，等确认。
    WaitingForConfiguration,
}

struct KeepAliveState {
    last: Instant,
    pending: Option<i64>,
    /// 到点时出站正在切换阶段：从那时起算。
    switching: Option<Instant>,
}

impl KeepAliveState {
    fn new() -> KeepAliveState {
        KeepAliveState { last: Instant::now(), pending: None, switching: None }
    }
}

struct Client {
    connection: Connection,
    phase: Phase,
    accepted: Instant,
    keep_alive: KeepAliveState,
    information: ClientInformation,
}

/// 各条连接共用的部分。
struct Shared {
    protocols: Protocols,
    options: ServerOptions,
    queue: Queue,
    /// 在游戏里的玩家。
    players: HashMap<Uuid, ConnectionHandle>,
    started: Instant,
}

/// 一个服务端的全部连接。
pub struct ServerConnectionListener {
    listener: net::Listener,
    clients: Vec<Client>,
    shared: Shared,
}

type Step = Result<(), Component>;

/// 照 `ServerLoginPacketListenerImpl.serverId`，恒为空。
const SERVER_ID: &str = "";

fn unexpected(what: &str) -> Component {
    generic(format!("Unexpected {what}"))
}

impl From<SendError> for Component {
    fn from(e: SendError) -> Component {
        generic(e.to_string())
    }
}

impl ServerConnectionListener {
    pub fn new(listener: net::Listener, protocols: Protocols, mut options: ServerOptions) -> ServerConnectionListener {
        options.connection.payloads = protocols.payloads().clone();
        ServerConnectionListener {
            listener,
            clients: Vec::new(),
            shared: Shared {
                protocols,
                options,
                queue: Queue::default(),
                players: HashMap::new(),
                started: Instant::now(),
            },
        }
    }

    pub fn listener(&self) -> &net::Listener {
        &self.listener
    }

    /// 在游戏里的玩家，不分先后。
    pub fn players(&self) -> impl Iterator<Item = &ConnectionHandle> {
        self.shared.players.values()
    }

    /// 全部连接，含还没进游戏的。
    pub fn connection_count(&self) -> usize {
        self.clients.len()
    }

    /// 接新连接、收包、推进登录和配置、保活。每刻调一次，不等网络。
    pub fn tick(&mut self, hooks: &mut dyn ServerHooks) {
        while let Some(c) = self.listener.try_accept() {
            let mut connection = Connection::new(c, self.shared.options.connection.clone());
            let login = |flow| self.shared.protocols.get(ConnectionProtocol::Login, flow).bind(None);
            connection.setup_inbound_protocol(login(PacketFlow::Serverbound));
            connection.handle().setup_outbound_protocol(login(PacketFlow::Clientbound));
            self.clients.push(Client {
                connection,
                phase: Phase::Hello,
                accepted: Instant::now(),
                keep_alive: KeepAliveState::new(),
                information: ClientInformation::default(),
            });
        }
        let shared = &mut self.shared;
        self.clients.retain_mut(|c| {
            if let Err(reason) = c.tick(shared, hooks) {
                c.connection.fail(reason);
            }
            c.connection.flush();
            let Some(reason) = c.connection.closed().cloned() else { return true };
            if let Phase::Play = c.phase {
                c.leave(shared, LeaveReason::Disconnected(reason));
            }
            false
        });
    }

    /// 在游戏线程上执行模组消息的处理器和 `enqueue_work` 交来的活，并把事件按次序交给 `event`。
    ///
    /// `host` 是处理器用 `ctx.host::<H>()` 拿到的对象。
    pub fn process<H: Any>(&self, host: &mut H, mut event: impl FnMut(&mut H, ServerEvent)) {
        self.shared.queue.process(host, |host, e| {
            if let (Event::Server(e), Some(host)) = (e, host.downcast_mut()) {
                event(host, e);
            }
        });
    }

    /// 让游戏中的玩家回到配置阶段，照 `ServerGamePacketListenerImpl.switchToConfig`。不在游戏里的返回错误。
    pub fn switch_to_config(&mut self, connection: &ConnectionHandle) -> Result<(), SendError> {
        let c = self.clients.iter_mut().find(|c| c.connection.handle() == connection).ok_or(SendError::Closed)?;
        let Phase::Play = c.phase else { return Err(SendError::NoProtocol) };
        let handle = c.connection.handle();
        handle.send(StartConfiguration)?;
        handle.setup_outbound_protocol(
            self.shared.protocols.get(ConnectionProtocol::Configuration, PacketFlow::Clientbound).bind(None),
        );
        c.leave(&mut self.shared, LeaveReason::Reconfiguring);
        c.phase = Phase::WaitingForConfiguration;
        Ok(())
    }

    /// 带原因断开全部连接。
    pub fn stop(&mut self, reason: Component) {
        for mut c in self.clients.drain(..) {
            c.connection.disconnect(reason.clone());
            if let Phase::Play = c.phase {
                c.leave(&mut self.shared, LeaveReason::Disconnected(reason.clone()));
            }
        }
    }
}

impl Client {
    fn tick(&mut self, shared: &mut Shared, hooks: &mut dyn ServerHooks) -> Step {
        for _ in 0..MAX_PACKETS_PER_TICK {
            if shared.queue.len() >= MAX_PENDING {
                break;
            }
            let Some(r) = self.connection.receive() else { break };
            self.handle(r, shared, hooks)?;
        }
        if self.connection.closed().is_some() {
            return Ok(());
        }
        match &mut self.phase {
            Phase::Hello
            | Phase::Status
            | Phase::Key { .. }
            | Phase::Authenticating { .. }
            | Phase::WaitingForDupeDisconnect
            | Phase::ProtocolSwitching => {
                self.poll_authentication(shared, hooks)?;
                if let Phase::WaitingForDupeDisconnect = self.phase {
                    self.finish_login(shared)?;
                }
                if self.accepted.elapsed() >= shared.options.timeouts.login {
                    return Err(Component::translatable("multiplayer.disconnect.slow_login"));
                }
                Ok(())
            }
            Phase::Configuration(_) => {
                self.tick_tasks(hooks)?;
                self.keep_alive(shared)
            }
            Phase::Play | Phase::WaitingForConfiguration => self.keep_alive(shared),
        }
    }

    fn handle(&mut self, r: Received, shared: &mut Shared, hooks: &mut dyn ServerHooks) -> Step {
        // 配置和游戏阶段共有的
        if let Some(k) = r.get::<KeepAlive>() {
            return self.on_keep_alive(k.0);
        }
        if r.is::<Pong>() {
            return Ok(());
        }
        if let Some(i) = r.get::<ClientInformation>() {
            // 配置阶段收到的随 `PlayerJoined` 交出去
            if self.information != *i && matches!(self.phase, Phase::Play) {
                let event = ServerEvent::InformationChanged { connection: self.connection.handle().clone(), information: i.clone() };
                shared.queue.push(Item::Event(Event::Server(event)));
            }
            self.information = i.clone();
            return Ok(());
        }
        let handle = self.connection.handle().clone();
        if let (Some(p), Some(protocol)) = (as_payload(&r), self.connection.inbound_protocol()) {
            return shared.queue.dispatch(&handle, PacketFlow::Serverbound, protocol, p);
        }
        match &mut self.phase {
            Phase::Hello if r.is::<StatusRequest>() => {
                let status = hooks.status().ok_or_else(|| Component::translatable("disconnect.ignoring_status_request"))?;
                handle.send(StatusResponse(status))?;
                self.phase = Phase::Status;
                Ok(())
            }
            Phase::Hello | Phase::Status if r.is::<PingRequest>() => {
                let PingRequest(time) = *r.get().expect("刚查过");
                handle.send(PongResponse(time))?;
                Err(Component::translatable("multiplayer.status.request_handled"))
            }
            Phase::Status if r.is::<StatusRequest>() => Err(Component::translatable("multiplayer.status.request_handled")),
            Phase::Status => Err(unexpected("status packet")),
            Phase::Hello => {
                let hello = r.get::<Hello>().ok_or_else(|| unexpected("login packet"))?;
                self.on_hello(hello, shared, hooks)
            }
            Phase::Key { .. } => {
                let key = r.get::<ServerboundKey>().ok_or_else(|| unexpected("login packet"))?;
                self.on_key(key, shared)
            }
            Phase::Authenticating { .. } => Err(unexpected("key packet")),
            Phase::WaitingForDupeDisconnect => Err(unexpected("hello packet")),
            Phase::ProtocolSwitching => {
                if !r.is::<LoginAcknowledged>() {
                    return Err(unexpected("hello packet"));
                }
                handle.setup_outbound_protocol(
                    shared.protocols.get(ConnectionProtocol::Configuration, PacketFlow::Clientbound).bind(None),
                );
                self.keep_alive = KeepAliveState::new();
                self.start_configuration(shared, hooks)
            }
            Phase::Configuration(_) => self.on_configuration(r, shared, hooks),
            Phase::Play if r.is::<ConfigurationAcknowledged>() => {
                Err(generic("Client acknowledged config, but none was requested"))
            }
            Phase::Play => {
                let event = ServerEvent::Packet { connection: handle, packet: r };
                shared.queue.push(Item::Event(Event::Server(event)));
                Ok(())
            }
            // 切换之前就在路上的游戏包：玩家已经移出世界，但调用方可能还要知道
            Phase::WaitingForConfiguration if !r.is::<ConfigurationAcknowledged>() => {
                let event = ServerEvent::Packet { connection: handle, packet: r };
                shared.queue.push(Item::Event(Event::Server(event)));
                Ok(())
            }
            // 保活接着用原来的：等确认时可能发过一个，回应还在路上
            Phase::WaitingForConfiguration => self.start_configuration(shared, hooks),
        }
    }

    // ---- 登录 ----

    fn on_hello(&mut self, hello: &Hello, shared: &mut Shared, hooks: &mut dyn ServerHooks) -> Step {
        let handle = self.connection.handle();
        // 照 `ServerHandshakePacketListenerImpl.handleIntention`，在看名字之前
        if !shared.options.accepts_transfers && handle.transport().info().payload[..] == *crate::TRANSFER_INTENT {
            return Err(Component::translatable("multiplayer.disconnect.transfers_disabled"));
        }
        if !is_valid_player_name(&hello.name) {
            return Err(generic("Invalid characters in username"));
        }
        let single = shared.options.singleplayer_profile.as_ref();
        let memory = handle.is_memory_connection();
        let profile = match single.filter(|p| memory && p.name.eq_ignore_ascii_case(&hello.name)) {
            Some(p) => p.clone(),
            None if shared.options.verifier.is_some() && !memory => {
                let mut challenge = vec![0; 4];
                ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut challenge)
                    .map_err(|_| generic("取不到随机数"))?;
                let (server_id, should_authenticate) = (SERVER_ID.to_owned(), true);
                handle.send(ClientboundHello { server_id, challenge: challenge.clone(), should_authenticate })?;
                self.phase = Phase::Key { name: hello.name.clone(), challenge };
                return Ok(());
            }
            None => GameProfile::offline(&hello.name),
        };
        self.accept_profile(profile, shared, hooks)
    }

    /// 照 `handleKey`：对方说登记好了，去账号服务器查。
    fn on_key(&mut self, key: &ServerboundKey, shared: &Shared) -> Step {
        let Phase::Key { name, challenge } = &mut self.phase else { unreachable!("调用前查过") };
        if key.challenge != *challenge {
            return Err(generic("Protocol error"));
        }
        let info = self.connection.handle().transport().info();
        // 没有会话密钥就认不出中间人，宁可不让进
        let session = info.session.ok_or_else(|| generic("这条连接没有会话密钥，不能验证账号"))?;
        let hash = server_hash(SERVER_ID, &session, challenge);
        let ip = info.ip.filter(|_| shared.options.prevent_proxy_connections);
        let verifier = shared.options.verifier.clone().expect("有它才会发挑战");
        let name = std::mem::take(name);
        let asked = name.clone();
        let answer = in_background("User Authenticator", move || verifier.has_joined(&asked, &hash, ip));
        self.phase = Phase::Authenticating { name, answer };
        Ok(())
    }

    fn poll_authentication(&mut self, shared: &mut Shared, hooks: &mut dyn ServerHooks) -> Step {
        let Phase::Authenticating { name, answer } = &self.phase else { return Ok(()) };
        let answer = match answer.try_recv() {
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => Err(Unavailable("验证的线程没有给结果".into())),
            Ok(r) => r,
        };
        let (reason, detail) = match answer {
            Ok(Some(p)) if is_valid_player_name(&p.name) => return self.accept_profile(p, shared, hooks),
            Ok(Some(p)) => {
                (generic("Invalid characters in username"), format!("账号服务器给的名字不能用：{:?}", p.name))
            }
            Ok(None) => (
                Component::translatable("multiplayer.disconnect.unverified_username"),
                "没有在账号服务器登记".to_owned(),
            ),
            Err(Unavailable(why)) => (Component::translatable("multiplayer.disconnect.authservers_down"), why),
        };
        hooks.verification_failed(name, &detail);
        Err(reason)
    }

    /// 知道是谁了。照 `verifyLoginAndFinishConnectionSetup`。
    fn accept_profile(&mut self, profile: GameProfile, shared: &mut Shared, hooks: &mut dyn ServerHooks) -> Step {
        self.connection.handle().set_profile(profile.clone());
        self.check_login(&profile, shared, hooks)?;
        // 照 `PlayerList.disconnectAllPlayersWithProfile`：先踢旧的，等它离开
        if let Some(old) = shared.players.get(&profile.id) {
            old.disconnect(Component::translatable("multiplayer.disconnect.duplicate_login"));
        }
        self.phase = Phase::WaitingForDupeDisconnect;
        self.finish_login(shared)
    }

    /// 照 `PlayerList.canPlayerLogin`。
    fn check_login(&self, profile: &GameProfile, shared: &Shared, hooks: &mut dyn ServerHooks) -> Step {
        let ip = self.connection.handle().transport().info().ip;
        if let Some(reason) = hooks.can_player_login(ip, profile) {
            return Err(reason);
        }
        if shared.players.len() >= shared.options.max_players && !hooks.can_bypass_player_limit(profile) {
            return Err(Component::translatable("multiplayer.disconnect.server_full"));
        }
        Ok(())
    }

    /// 同名的旧玩家已经离开的话，告诉客户端登录成了。
    fn finish_login(&mut self, shared: &Shared) -> Step {
        let handle = self.connection.handle();
        let profile = handle.profile().expect("hello 时设的").clone();
        if shared.players.contains_key(&profile.id) {
            return Ok(());
        }
        handle.send(LoginFinished { profile })?;
        self.phase = Phase::ProtocolSwitching;
        Ok(())
    }

    // ---- 配置 ----

    /// 入站切到配置阶段，先协商模组消息。照 NeoForge 补丁后的 `startConfiguration`。
    fn start_configuration(&mut self, shared: &Shared, hooks: &mut dyn ServerHooks) -> Step {
        let info = shared.protocols.get(ConnectionProtocol::Configuration, PacketFlow::Serverbound).bind(None);
        self.connection.setup_inbound_protocol(info);
        let handle = self.connection.handle();
        let data = hooks.server_data(handle.profile().expect("登录时设的"));
        handle.take_finished();
        handle.send(ModdedNetworkQuery)?;
        self.phase = Phase::Configuration(Box::new(Configuration {
            data,
            negotiated: false,
            tasks: VecDeque::new(),
            current: None,
            selecting_packs: false,
        }));
        Ok(())
    }

    fn on_configuration(&mut self, r: Received, shared: &mut Shared, hooks: &mut dyn ServerHooks) -> Step {
        let Phase::Configuration(config) = &mut self.phase else { unreachable!("调用前查过") };
        let handle = self.connection.handle();
        if r.is::<Brand>() {
            return Ok(());
        }
        if let Some(reply) = r.get::<ModdedNetworkReply>() {
            if config.negotiated {
                return Err(unexpected("channel negotiation"));
            }
            config.negotiated = true;
            negotiate_payloads(reply, handle, shared)?;
            handle.send(Brand(config.data.brand.clone()))?;
            handle.send(UpdateEnabledFeatures(config.data.enabled_features.clone()))?;
            config.tasks = tasks(handle, config.data.resource_pack.is_some())?;
            return Ok(());
        }
        if let Some(packs) = r.get::<SelectKnownPacks>() {
            if !std::mem::take(&mut config.selecting_packs) {
                return Err(generic("Unexpected response from client: received pack selection, but no negotiation ongoing"));
            }
            send_registries(handle, &config.data, packs.0 == config.data.known_packs)?;
            return self.finish_task(&Task::SynchronizeRegistries.name());
        }
        if r.is::<FrozenRegistrySyncCompleted>() {
            return self.finish_task(&Task::SyncRegistries.name());
        }
        if r.is::<FeatureFlagAcknowledge>() {
            return self.finish_task(&Task::CheckFeatureFlags.name());
        }
        if let Some(answer) = r.get::<ResourcePackResponse>() {
            // 照 `ServerCommonPacketListenerImpl.handleResourcePackResponse`：没下下来、没装上的照样让进
            if answer.action == ResourcePackAction::Declined && config.data.resource_pack.as_ref().is_some_and(|p| p.required) {
                return Err(Component::translatable("multiplayer.requiredTexturePrompt.disconnect"));
            }
            return if answer.action.is_terminal() { self.finish_task(&Task::ServerResourcePack.name()) } else { Ok(()) };
        }
        if r.is::<FinishConfiguration>() {
            self.finish_task(&Task::JoinWorld.name())?;
            return self.join(shared, hooks);
        }
        Err(unexpected(r.packet_type.id))
    }

    /// 照 `ServerConfigurationPacketListenerImpl.finishCurrentTask`。
    fn finish_task(&mut self, name: &str) -> Step {
        let Phase::Configuration(config) = &mut self.phase else { return Ok(()) };
        let current = config.current.as_ref().map(Task::name);
        if current.as_deref() != Some(name) {
            let current = current.unwrap_or_else(|| "null".into());
            return Err(generic(format!("Unexpected request for task finish, current task: {current}, requested: {name}")));
        }
        config.current = None;
        Ok(())
    }

    fn tick_tasks(&mut self, hooks: &mut dyn ServerHooks) -> Step {
        for task in self.connection.handle().take_finished() {
            self.finish_task(task.as_str())?;
        }
        loop {
            let Phase::Configuration(config) = &mut self.phase else { return Ok(()) };
            let Some(task) = &mut config.current else {
                let Some(mut task) = config.tasks.pop_front() else { return Ok(()) };
                let done = start_task(&mut task, &config.data, &mut self.connection)?;
                config.selecting_packs = matches!(task, Task::SynchronizeRegistries);
                config.current = (!done).then_some(task);
                continue;
            };
            let handle = self.connection.handle();
            let done = match task {
                Task::Custom(t) => guarded(|| t.tick(handle))?,
                Task::PrepareSpawn => hooks.prepare_spawn(handle).map_err(configuration_error)?,
                _ => false,
            };
            if !done {
                return Ok(());
            }
            config.current = None;
        }
    }

    /// 客户端配置完了：再查一次能不能进，然后进游戏。照 `handleConfigurationFinished`。
    fn join(&mut self, shared: &mut Shared, hooks: &mut dyn ServerHooks) -> Step {
        let Phase::Configuration(config) = &self.phase else { unreachable!("调用前查过") };
        let registries = config.data.registries.clone();
        let bind = |flow| shared.protocols.get(ConnectionProtocol::Play, flow).bind(Some(registries.clone()));
        let handle = self.connection.handle().clone();
        handle.setup_outbound_protocol(bind(PacketFlow::Clientbound));
        let profile = handle.profile().expect("登录时设的").clone();
        if shared.players.contains_key(&profile.id) {
            return Err(Component::translatable("multiplayer.disconnect.duplicate_login"));
        }
        self.check_login(&profile, shared, hooks)?;
        self.connection.setup_inbound_protocol(bind(PacketFlow::Serverbound));
        self.phase = Phase::Play;
        self.keep_alive = KeepAliveState::new();
        shared.players.insert(profile.id, handle.clone());
        let information = self.information.clone();
        let event = ServerEvent::PlayerJoined { connection: handle, profile, information, registries };
        shared.queue.push(Item::Event(Event::Server(event)));
        Ok(())
    }

    fn leave(&self, shared: &mut Shared, reason: LeaveReason) {
        let handle = self.connection.handle().clone();
        shared.players.remove(&handle.profile().expect("进过游戏的都登录过").id);
        shared.queue.push(Item::Event(Event::Server(ServerEvent::PlayerLeft { connection: handle, reason })));
    }

    // ---- 保活 ----

    /// 照 `ServerCommonPacketListenerImpl.keepConnectionAlive`。
    fn keep_alive(&mut self, shared: &Shared) -> Step {
        let handle = self.connection.handle();
        if handle.is_memory_connection() {
            return Ok(());
        }
        let timeouts = &shared.options.timeouts;
        let timeout = || Err(Component::translatable("disconnect.timeout"));
        if self.connection.last_received().elapsed() >= timeouts.read {
            return timeout();
        }
        if self.keep_alive.last.elapsed() < timeouts.keep_alive {
            return Ok(());
        }
        if self.keep_alive.pending.is_some() {
            return timeout();
        }
        // 正在切换阶段时不能发，再过一个周期还没切完才算超时（`checkIfClosed`）
        if handle.outbound_protocol().is_none() {
            let since = self.keep_alive.switching.get_or_insert_with(Instant::now);
            return if since.elapsed() >= timeouts.keep_alive { timeout() } else { Ok(()) };
        }
        let id = shared.started.elapsed().as_millis() as i64;
        handle.send(KeepAlive(id))?;
        self.keep_alive = KeepAliveState { pending: Some(id), ..KeepAliveState::new() };
        Ok(())
    }

    fn on_keep_alive(&mut self, id: i64) -> Step {
        if self.keep_alive.pending != Some(id) {
            return Err(Component::translatable("disconnect.timeout"));
        }
        self.keep_alive.pending = None;
        let handle = self.connection.handle();
        let time = self.keep_alive.last.elapsed().as_millis() as u32;
        handle.set_latency((handle.latency() * 3 + time) / 4);
        Ok(())
    }
}

/// 玩家名能不能用：1 到 16 个字（和原版一样按 UTF-16 算），都看得见。
///
/// 有意和原版不同（用户 2026-12-29 定）：`StringUtil.isValidPlayerName` 只许 ASCII，这里中文等别的文字也行。
/// 原版许的都许，包括 `@`、引号、`/`：名字不能直接拿去拼路径。`§` 原版也不许。
/// 账号服务器的「游戏能用的名字」是同一条规则（`account_server` 的 `site/players.rs`），要一起改。
pub fn is_valid_player_name(name: &str) -> bool {
    use unicode_general_category::{GeneralCategory as G, get_general_category as kind};
    // 算可打印、其实看不见的：空白的字母、变体选择符
    let blank = |c: char| matches!(c, '\u{34f}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}' | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{ffa0}' | '\u{e0100}'..='\u{e01ef}');
    let hidden = |c: char| matches!(kind(c), G::Control | G::Format | G::Surrogate | G::PrivateUse | G::Unassigned | G::SpaceSeparator | G::LineSeparator | G::ParagraphSeparator);
    // 附加符号要有前一个字才画得出来
    let first = |c: char| !matches!(kind(c), G::NonspacingMark | G::SpacingMark | G::EnclosingMark);
    (1..=16).contains(&name.encode_utf16().count()) && name.starts_with(first) && !name.chars().any(|c| c == '§' || blank(c) || hidden(c))
}

fn configuration_error(reason: String) -> Component {
    Component::translatable_with("multiplayer.disconnect.configuration_error", [reason])
}

/// 执行模组的任务代码：返回错误和 panic 都只断开这一条连接。
fn guarded<T>(f: impl FnOnce() -> Result<T, String>) -> Result<T, Component> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err("配置任务出错".into())).map_err(configuration_error)
}

/// 照 NeoForge `NetworkRegistry.initializeNeoForgeConnection`。
fn negotiate_payloads(reply: &ModdedNetworkReply, handle: &ConnectionHandle, shared: &Shared) -> Step {
    let registry = shared.protocols.payloads();
    let mut agreed = ModdedNetwork::default();
    let mut channels = Vec::new();
    for (protocol, client, out) in [
        (ConnectionProtocol::Configuration, &reply.configuration, &mut agreed.configuration),
        (ConnectionProtocol::Play, &reply.play, &mut agreed.play),
    ] {
        let server = registry.report(protocol);
        let components = |v: &[ChannelReport]| v.iter().map(NegotiableNetworkComponent::from).collect::<Vec<_>>();
        match negotiate(&components(&server), &components(client)) {
            Ok(v) => *out = v,
            Err(failures) => channels.extend(failures.into_iter().map(|(id, reason)| {
                let report = server.iter().chain(client).find(|c| c.id == id).expect("失败的都来自这两份");
                let mods = shared.options.mods.iter().chain(&reply.mods);
                let name = mods.clone().find(|m| m.id == report.mod_id).map_or(&report.mod_id, |m| &m.name);
                let args = [Component::literal(name.as_str()), reason];
                (id, Component::translatable_with("neoforge.network.negotiation.failure.mod", args))
            })),
        }
    }
    if channels.is_empty() {
        handle.set_setup(Arc::new(NetworkPayloadSetup::new(&agreed)));
        handle.send(agreed)?;
        return Ok(());
    }
    channels.sort_by(|a, b| a.0.cmp(&b.0));
    channels.dedup_by(|a, b| a.0 == b.0);
    let ids: Vec<_> = channels.iter().map(|(id, _)| id.as_str()).collect();
    let reason = Component::translatable_with("multiplayer.disconnect.incompatible", [ids.join(", ")]);
    let mods = ModDifference::between(&shared.options.mods, &reply.mods);
    handle.send(ModdedNetworkSetupFailed(NegotiationFailure { channels, mods }))?;
    Err(reason)
}

/// 按次序排好全部任务（design.md D6）。
fn tasks(handle: &ConnectionHandle, resource_pack: bool) -> Result<VecDeque<Task>, Component> {
    let mut event = RegisterConfigurationTasksEvent { connection: handle.clone(), tasks: Vec::new() };
    for listener in handle.payloads().task_listeners() {
        guarded(|| {
            listener(&mut event);
            Ok(())
        })?;
    }
    let mut tasks = VecDeque::from([
        Task::SyncRegistries,
        Task::SynchronizeRegistries,
        Task::SyncConfig,
        Task::CheckFeatureFlags,
    ]);
    tasks.extend(resource_pack.then_some(Task::ServerResourcePack));
    tasks.extend(event.tasks.into_iter().map(Task::Custom));
    tasks.extend([Task::PrepareSpawn, Task::JoinWorld]);
    Ok(tasks)
}

/// 开始一个任务，返回真表示已经做完。
fn start_task(
    task: &mut Task,
    data: &ServerData,
    connection: &mut Connection,
) -> Result<bool, Component> {
    let handle = connection.handle().clone();
    let memory = handle.is_memory_connection();
    match task {
        Task::SyncRegistries => {
            if memory {
                return Ok(true);
            }
            let built_in = || data.registries.iter().filter_map(|r| Some((r.key(), r.snapshot()?.clone())));
            handle.send(FrozenRegistrySyncStart(built_in().map(|(key, _)| key).collect()))?;
            for (registry, snapshot) in built_in() {
                handle.send(FrozenRegistry { registry, snapshot })?;
            }
            handle.send(FrozenRegistrySyncCompleted)?;
        }
        Task::SynchronizeRegistries => handle.send(SelectKnownPacks(data.known_packs.clone()))?,
        Task::SyncConfig => {
            if !memory {
                for ConfigFile { file_name, contents } in data.configs.iter().cloned() {
                    handle.send(ConfigFilePacket { file_name, contents })?;
                }
            }
            return Ok(true);
        }
        Task::CheckFeatureFlags => {
            if memory {
                return Ok(true);
            }
            handle.send(FeatureFlagData(data.modded_features.clone()))?;
        }
        Task::ServerResourcePack => handle.send(data.resource_pack.clone().expect("有它才排这个任务"))?,
        Task::Custom(t) => guarded(|| t.start(&handle))?,
        Task::PrepareSpawn => {}
        Task::JoinWorld => {
            // 从这里起客户端可能抢先在别的通道上发游戏包
            connection.expect_play();
            handle.send(FinishConfiguration)?;
        }
    }
    Ok(false)
}

/// 数据驱动的注册表和标签。`same_packs` 时来自已知数据包的条目不发内容。
fn send_registries(handle: &ConnectionHandle, data: &ServerData, same_packs: bool) -> Step {
    for r in data.registries.dynamic_in_order() {
        let known = |p: &Option<KnownPack>| same_packs && p.as_ref().is_some_and(|p| data.known_packs.contains(p));
        let entries = r.entries().iter().map(|e| (e.id, (!known(&e.known_pack)).then(|| e.data.clone())));
        handle.send(RegistryData { registry: r.key(), entries: entries.collect() })?;
    }
    let tagged = data.registries.iter().filter(|r| !r.tags().is_empty());
    handle.send(UpdateTags(tagged.map(|r| (r.key(), r.tags_arc().clone())).collect()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_names() {
        for ok in ["a", "Notch", "jeb_", "0123456789abcdef", "~!", "@a", "\"q\"", "it's", "a\\b", "../x", "C:*?<>|", "石头", "石/头", "一二三四五六七八九十一二三四五六", "ひろ", "Zoë", "Ни-на", "สมชายที่"] {
            assert!(is_valid_player_name(ok), "{ok}");
        }
        for bad in [
            "", "a b", "0123456789abcdefg", "a\u{7f}", "a\n", "一二三四五六七八九十一二三四五六七", "石\u{3000}头", "石\u{200b}头", "石\u{202e}头",
            "石\u{fe0f}头", "\u{3164}", "\u{301}a", "\u{e000}", "§c石头",
            // 一个字占两个 UTF-16 单位的，九个就超过 16
            "𠀀𠀀𠀀𠀀𠀀𠀀𠀀𠀀𠀀",
        ] {
            assert!(!is_valid_player_name(bad), "{bad:?}");
        }
    }
}
