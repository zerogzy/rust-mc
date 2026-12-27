//! 客户端：登录、配置、进游戏。照 `ClientHandshakePacketListenerImpl`、`ClientConfigurationPacketListenerImpl`
//! （含 NeoForge 的补丁和 `ClientPayloadHandler`）、`ClientCommonPacketListenerImpl`。

use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use net::Bytes;
use world::id::Identifier;

use crate::auth::{SessionJoiner, in_background, server_hash};
use crate::component::Component;
use crate::connection::{Connection, ConnectionHandle, ConnectionOptions, SendError, generic};
use crate::info::{BundlePacket, ConnectionProtocol, PacketFlow, Received};
use crate::negotiation::{ModInfo, NegotiationFailure};
use crate::packets::*;
use crate::payload::{NetworkPayloadSetup, Payloads};
use crate::queue::{Event, Item, Queue, as_payload};
use crate::registry::{
    KnownPack, Registry, RegistryAccess, RegistryEntry, RegistrySnapshot, SYNCHRONIZED_REGISTRIES, SnapshotError,
    apply_snapshots, synchronized_index,
};
use crate::server::{MAX_PACKETS_PER_TICK, MAX_PENDING, Timeouts};
use crate::uuid::{GameProfile, Uuid};

pub struct ClientOptions {
    pub name: String,
    /// 玩家自己的 UUID：登录了账号的是账号选的角色的，没登录的由名字算。服务端不用它，下载资源包时发给网站。
    pub id: Uuid,
    /// 服务端要验证账号时用它去登记；空的是没有登录账号。`name` 要是这个账号选的角色的名字。
    pub joiner: Option<Arc<dyn SessionJoiner>>,
    pub information: ClientInformation,
    pub brand: String,
    pub mods: Vec<ModInfo>,
    /// 本机有的数据包。
    pub known_packs: Vec<KnownPack>,
    /// 本机的内置注册表。网络连接会换成服务端的编号。
    pub registries: Arc<RegistryAccess>,
    /// 本机模组自定的功能开关。
    pub modded_features: Vec<Identifier>,
    /// 只用到 `read`。
    pub timeouts: Timeouts,
    /// `payloads` 由 [`Protocols`] 决定，这里填的不用。
    pub connection: ConnectionOptions,
}

impl ClientOptions {
    pub fn new(name: &str) -> ClientOptions {
        ClientOptions {
            name: name.to_owned(),
            id: Uuid::offline_player(name),
            joiner: None,
            information: ClientInformation::default(),
            brand: "rust-mc".into(),
            mods: Vec::new(),
            known_packs: Vec::new(),
            registries: crate::content::registries(),
            modded_features: Vec::new(),
            timeouts: Timeouts::default(),
            connection: ConnectionOptions::default(),
        }
    }
}

/// 由调用方决定的事。都在 `tick` 里调。
pub trait ClientHooks {
    /// 从本机的数据包里取一个条目的内容。取不到时断开。
    fn known_entry(&mut self, registry: Identifier, entry: Identifier) -> Option<Bytes> {
        let _ = (registry, entry);
        None
    }

    /// 收到服务端的一个同步类配置文件，照 `ConfigSync.receiveSyncedConfig`。
    fn receive_synced_config(&mut self, file_name: &str, contents: &Bytes) {
        let _ = (file_name, contents);
    }

    /// 服务端要装一个资源包。用 `connection` 回 [`ResourcePackResponse`]，现在回、以后回都行；
    /// 回了 [`ResourcePackAction::is_terminal`] 的，服务端才往下走。默认不要。
    fn resource_pack(&mut self, connection: &ConnectionHandle, push: &ResourcePackPush) {
        // 发不出去的是已经断开了
        let _ = connection.send(ResourcePackResponse { id: push.id, action: ResourcePackAction::Declined });
    }
}

/// 什么都用默认的。
impl ClientHooks for () {}

/// 按发生的次序从 [`ClientConnection::process`] 交出来。
#[derive(Clone, Debug)]
pub enum ClientEvent {
    /// 进了游戏阶段。
    Joined { registries: Arc<RegistryAccess>, enabled_features: Vec<Identifier> },
    /// 回到配置阶段，之后会再 `Joined`。
    Reconfiguring,
    Packet(Received),
    /// 一次送到的几个包。
    Bundle(Vec<Received>),
    /// 只有一次。因为模组对不上断开的，带着每种消息的原因。
    Disconnected { reason: Component, failure: Option<NegotiationFailure> },
}

/// 这一次配置收到的东西。
#[derive(Default)]
struct Collected {
    /// 说好要发、还没到的编号对照。
    expected: Vec<Identifier>,
    snapshots: Vec<(Identifier, Arc<RegistrySnapshot>)>,
    /// 换上服务端编号的内置注册表。
    built_in: Option<RegistryAccess>,
    dynamic: Vec<Registry>,
    tags: Vec<(Identifier, TagMap)>,
    enabled_features: Vec<Identifier>,
}

pub struct ClientConnection {
    connection: Connection,
    protocols: Protocols,
    options: ClientOptions,
    queue: Queue,
    collected: Collected,
    /// 上一次配置的结果。
    registries: Arc<RegistryAccess>,
    failure: Option<NegotiationFailure>,
    reported: bool,
    /// 正在账号服务器登记：（结果，登记好了要回的）。
    joining: Option<(Receiver<Result<(), Component>>, ServerboundKey)>,
}

type Step = Result<(), Component>;

impl ClientConnection {
    /// 开始登录。
    pub fn new(connection: Box<dyn net::Connection>, protocols: Protocols, mut options: ClientOptions) -> ClientConnection {
        options.connection.payloads = protocols.payloads().clone();
        let mut connection = Connection::new(connection, options.connection.clone());
        let login = |flow| protocols.get(ConnectionProtocol::Login, flow).bind(None);
        connection.setup_inbound_protocol(login(PacketFlow::Clientbound));
        connection.handle().setup_outbound_protocol(login(PacketFlow::Serverbound));
        let hello = Hello { name: options.name.clone(), id: Uuid::offline_player(&options.name) };
        // 发不出去只会是连接已经断了，`tick` 会报出来
        let _ = connection.handle().send(hello);
        ClientConnection {
            connection,
            protocols,
            registries: options.registries.clone(),
            options,
            queue: Queue::default(),
            collected: Collected::default(),
            failure: None,
            reported: false,
            joining: None,
        }
    }

    pub fn handle(&self) -> &ConnectionHandle {
        self.connection.handle()
    }

    /// 现在在哪个阶段；正在切换时没有。
    pub fn protocol(&self) -> Option<ConnectionProtocol> {
        self.connection.inbound_protocol()
    }

    /// 服务端给的档案，登录完成之后才有。
    pub fn profile(&self) -> Option<&GameProfile> {
        self.handle().profile()
    }

    /// 断开的原因。
    pub fn closed(&self) -> Option<&Component> {
        self.connection.closed()
    }

    pub fn send<T: Any + Send + Sync>(&self, packet: T) -> Result<(), SendError> {
        self.handle().send(packet)
    }

    /// 发一个已经包好的，见 [`ConnectionHandle::send_any`]。
    pub fn send_any(&self, packet: crate::AnyPacket) -> Result<(), SendError> {
        self.handle().send_any(packet)
    }

    /// 上次告诉服务器的设置。
    pub fn information(&self) -> &ClientInformation {
        &self.options.information
    }

    /// 设置改了，和上次说的不一样才发；进了游戏以后才能调（`ClientPacketListener.broadcastClientInformation`）。
    pub fn broadcast_client_information(&mut self, information: ClientInformation) -> Result<(), SendError> {
        if self.options.information != information {
            self.send(information.clone())?;
            self.options.information = information;
        }
        Ok(())
    }

    /// 照 NeoForge `ClientPacketDistributor.sendToServer`。
    pub fn send_payload(&self, payloads: impl Into<Payloads>) -> Result<(), SendError> {
        self.handle().send_payload(payloads)
    }

    pub fn disconnect(&mut self, reason: Component) {
        self.connection.disconnect(reason);
        self.report_closed();
    }

    /// 收包、推进登录和配置、回应保活。每刻调一次，不等网络。
    pub fn tick(&mut self, hooks: &mut dyn ClientHooks) {
        for _ in 0..MAX_PACKETS_PER_TICK {
            if self.queue.len() >= MAX_PENDING {
                break;
            }
            let Some(r) = self.connection.receive() else { break };
            if let Err(reason) = self.handle_packet(r, hooks) {
                self.connection.fail(reason);
            }
        }
        if self.connection.closed().is_none()
            && let Err(reason) = self.poll_joining()
        {
            self.connection.fail(reason);
        }
        let timeouts = &self.options.timeouts;
        if !self.handle().is_memory_connection() && self.connection.last_received().elapsed() >= timeouts.read {
            self.connection.disconnect(Component::translatable("disconnect.timeout"));
        }
        self.connection.flush();
        self.report_closed();
    }

    /// 在游戏线程上执行模组消息的处理器和 `enqueue_work` 交来的活，并把事件按次序交给 `event`。
    pub fn process<H: Any>(&self, host: &mut H, mut event: impl FnMut(&mut H, ClientEvent)) {
        self.queue.process(host, |host, e| {
            if let (Event::Client(e), Some(host)) = (e, host.downcast_mut()) {
                event(host, e);
            }
        });
    }

    /// 同 [`ClientConnection::process`]，`event` 返回真就停，后面的事件和模组消息留到下次。
    pub fn process_until<H: Any>(&self, host: &mut H, mut event: impl FnMut(&mut H, ClientEvent) -> bool) {
        self.queue.process_until(host, |host, e| match (e, host.downcast_mut()) {
            (Event::Client(e), Some(host)) => event(host, e),
            _ => false,
        });
    }

    fn event(&self, e: ClientEvent) {
        self.queue.push(Item::Event(Event::Client(e)));
    }

    fn report_closed(&mut self) {
        if let (Some(reason), false) = (self.connection.closed().cloned(), self.reported) {
            self.reported = true;
            let failure = self.failure.take();
            self.event(ClientEvent::Disconnected { reason, failure });
        }
    }

    fn setup(&mut self, protocol: ConnectionProtocol, flow: PacketFlow, registries: Option<Arc<RegistryAccess>>) {
        let info = self.protocols.get(protocol, flow).bind(registries);
        match flow {
            PacketFlow::Clientbound => self.connection.setup_inbound_protocol(info),
            PacketFlow::Serverbound => self.handle().setup_outbound_protocol(info),
        }
    }

    fn handle_packet(&mut self, r: Received, hooks: &mut dyn ClientHooks) -> Step {
        let handle = self.handle().clone();
        // 各阶段共有的
        if let Some(k) = r.get::<KeepAlive>() {
            // 自己这个方向正在切换阶段时发不了，下一个保活再说
            let _ = handle.send(k.clone());
            return Ok(());
        }
        if let Some(p) = r.get::<Ping>() {
            let _ = handle.send(Pong(p.0));
            return Ok(());
        }
        if let Some(c) = r.get::<ConfigFilePacket>() {
            hooks.receive_synced_config(&c.file_name, &c.contents);
            return Ok(());
        }
        if let (Some(p), Some(protocol)) = (as_payload(&r), self.protocol()) {
            return self.queue.dispatch(&handle, PacketFlow::Clientbound, protocol, p);
        }
        if let Some(hello) = r.get::<ClientboundHello>() {
            return self.on_hello(hello);
        }
        // 终结包收到后入站已经没有包表了，按类型认
        if let Some(l) = r.get::<LoginFinished>() {
            handle.set_profile(l.profile.clone());
            self.enter_configuration()?;
            handle.send(LoginAcknowledged)?;
            self.setup(ConnectionProtocol::Configuration, PacketFlow::Serverbound, None);
            handle.send(Brand(self.options.brand.clone()))?;
            handle.send(self.options.information.clone())?;
            return Ok(());
        }
        if r.is::<StartConfiguration>() {
            self.event(ClientEvent::Reconfiguring);
            self.enter_configuration()?;
            handle.send(ConfigurationAcknowledged)?;
            self.setup(ConnectionProtocol::Configuration, PacketFlow::Serverbound, None);
            return Ok(());
        }
        if r.is::<FinishConfiguration>() {
            return self.join();
        }
        if self.protocol() == Some(ConnectionProtocol::Configuration) {
            return self.on_configuration(r, hooks);
        }
        if r.is::<BundlePacket>() {
            return self.on_bundle(r);
        }
        self.event(ClientEvent::Packet(r));
        Ok(())
    }

    /// 照 `ClientHandshakePacketListenerImpl.handleHello`：去账号服务器登记，好了再回。
    fn on_hello(&mut self, hello: &ClientboundHello) -> Step {
        if self.joining.is_some() {
            return Err(unexpected_hello());
        }
        let key = ServerboundKey { challenge: hello.challenge.clone() };
        if !hello.should_authenticate {
            return Ok(self.handle().send(key)?);
        }
        let failed = |why| Component::translatable_with("disconnect.loginFailedInfo", [Component::translatable(why)]);
        let joiner = self.options.joiner.clone().ok_or_else(|| failed("disconnect.loginFailedInfo.invalidSession"))?;
        let session = self.handle().transport().info().session.ok_or_else(unexpected_hello)?;
        let hash = server_hash(&hello.server_id, &session, &hello.challenge);
        self.joining = Some((in_background("Session Joiner", move || joiner.join(&hash)), key));
        Ok(())
    }

    fn poll_joining(&mut self) -> Step {
        let Some((answer, _)) = &self.joining else { return Ok(()) };
        match answer.try_recv() {
            Err(TryRecvError::Empty) => return Ok(()),
            Err(TryRecvError::Disconnected) => return Err(generic("登记的线程没有给结果")),
            Ok(r) => r?,
        }
        let (_, key) = self.joining.take().expect("刚看过");
        Ok(self.handle().send(key)?)
    }

    /// 模组消息的成包逐条处理，其他的成包整个交给调用方。
    fn on_bundle(&mut self, r: Received) -> Step {
        let packets = self.connection.unbundle(r);
        if packets.first().is_some_and(|p| as_payload(p).is_none()) {
            self.event(ClientEvent::Bundle(packets));
            return Ok(());
        }
        let handle = self.handle().clone();
        packets.iter().filter_map(as_payload).try_for_each(|p| {
            self.queue.dispatch(&handle, PacketFlow::Clientbound, ConnectionProtocol::Play, p)
        })
    }

    fn enter_configuration(&mut self) -> Step {
        self.setup(ConnectionProtocol::Configuration, PacketFlow::Clientbound, None);
        self.collected = Collected::default();
        Ok(())
    }

    fn on_configuration(&mut self, r: Received, hooks: &mut dyn ClientHooks) -> Step {
        let handle = self.handle().clone();
        let registry = self.protocols.payloads();
        if r.is::<ModdedNetworkQuery>() {
            handle.send(ModdedNetworkReply {
                configuration: registry.report(ConnectionProtocol::Configuration),
                play: registry.report(ConnectionProtocol::Play),
                mods: self.options.mods.clone(),
            })?;
        } else if let Some(n) = r.get::<ModdedNetwork>() {
            handle.set_setup(Arc::new(NetworkPayloadSetup::new(n)));
        } else if let Some(f) = r.get::<ModdedNetworkSetupFailed>() {
            self.failure = Some(f.0.clone());
        } else if let Some(f) = r.get::<UpdateEnabledFeatures>() {
            self.collected.enabled_features = f.0.clone();
        } else if let Some(s) = r.get::<FrozenRegistrySyncStart>() {
            self.collected.expected = s.0.clone();
        } else if let Some(f) = r.get::<FrozenRegistry>() {
            self.collected.expected.retain(|k| *k != f.registry);
            self.collected.snapshots.push((f.registry, f.snapshot.clone()));
        } else if r.is::<FrozenRegistrySyncCompleted>() {
            self.apply_built_in()?;
            handle.send(FrozenRegistrySyncCompleted)?;
        } else if let Some(p) = r.get::<SelectKnownPacks>() {
            // 照 `KnownPacksManager.trySelectingPacks`：两边都有的，按服务端的次序
            let mine = &self.options.known_packs;
            handle.send(SelectKnownPacks(p.0.iter().filter(|p| mine.contains(p)).cloned().collect()))?;
        } else if let Some(d) = r.get::<RegistryData>() {
            self.collected.dynamic.push(dynamic_registry(d, hooks)?);
        } else if let Some(t) = r.get::<UpdateTags>() {
            self.collected.tags = t.0.clone();
        } else if let Some(f) = r.get::<FeatureFlagData>() {
            let sorted = |v: &[Identifier]| v.iter().copied().collect::<std::collections::BTreeSet<_>>();
            if sorted(&f.0) != sorted(&self.options.modded_features) {
                return Err(Component::translatable("neoforge.network.feature_flags.entry_mismatch"));
            }
            handle.send(FeatureFlagAcknowledge)?;
        } else if let Some(p) = r.get::<ResourcePackPush>() {
            hooks.resource_pack(&handle, p);
        } else if !r.is::<Brand>() {
            return Err(generic(format!("Unexpected {}", r.packet_type.id)));
        }
        Ok(())
    }

    /// 编号对照都到了：换成服务端的编号。照 NeoForge `ClientPayloadHandler` 处理 `FrozenRegistrySyncCompletedPayload`。
    fn apply_built_in(&mut self) -> Step {
        let join = |v: &[String]| v.join(", ");
        if !self.collected.expected.is_empty() {
            let names: Vec<_> = self.collected.expected.iter().map(|k| k.to_string()).collect();
            return Err(Component::translatable_with("neoforge.network.registries.sync.missing", [join(&names)]));
        }
        let snapshots = std::mem::take(&mut self.collected.snapshots);
        let applied = apply_snapshots(&self.options.registries, snapshots).map_err(|e| match e {
            SnapshotError::UnknownKeys(keys) => {
                Component::translatable_with("neoforge.network.registries.sync.server-with-unknown-keys", [join(&keys)])
            }
            SnapshotError::Failed(e) => Component::translatable_with("neoforge.network.registries.sync.failed", [e]),
        })?;
        self.collected.built_in = Some(applied);
        Ok(())
    }

    /// 配置结束：组装注册表，进游戏。照 `handleConfigurationFinished`。
    fn join(&mut self) -> Step {
        let c = std::mem::take(&mut self.collected);
        let mut all = c.built_in.unwrap_or_else(|| (*self.options.registries).clone()).registries;
        let dynamic: BTreeMap<_, _> = c.dynamic.into_iter().map(|r| (r.key(), r)).collect();
        if dynamic.is_empty() {
            // 没有重发就沿用上一次的
            all.extend(self.registries.iter().filter(|r| r.is_dynamic()).map(|r| (r.key(), r.clone())));
        }
        all.extend(dynamic);
        for (key, tags) in c.tags {
            let r = all.get_mut(&key).ok_or_else(|| generic(format!("有注册表 {key} 的标签，没有这个注册表")))?;
            r.set_tags(tags).map_err(generic)?;
        }
        let registries = Arc::new(RegistryAccess { registries: all });
        self.registries = registries.clone();
        self.setup(ConnectionProtocol::Play, PacketFlow::Clientbound, Some(registries.clone()));
        self.handle().send(FinishConfiguration)?;
        self.setup(ConnectionProtocol::Play, PacketFlow::Serverbound, Some(registries.clone()));
        self.event(ClientEvent::Joined { registries, enabled_features: c.enabled_features });
        Ok(())
    }
}

fn unexpected_hello() -> Component {
    generic("Unexpected hello packet")
}

/// 收到的一个数据驱动注册表；没有内容的条目从本机取。
fn dynamic_registry(d: &RegistryData, hooks: &mut dyn ClientHooks) -> Result<Registry, Component> {
    if d.entries.is_empty() && synchronized_index(d.registry).is_some_and(|i| !SYNCHRONIZED_REGISTRIES[i].1) {
        return Err(generic(format!("Registry must be non-empty: {}", d.registry)));
    }
    let entries = d.entries.iter().map(|(id, data)| {
        let data = data.clone().or_else(|| hooks.known_entry(d.registry, *id));
        let data = data.ok_or_else(|| generic(format!("本机的数据包里没有 {} / {id}", d.registry)))?;
        Ok(RegistryEntry { id: *id, data, known_pack: None })
    });
    Registry::dynamic(d.registry, entries.collect::<Result<_, Component>>()?).map_err(generic)
}
