//! 模组消息：登记、协商后的通道、处理器。照 NeoForge `network/registration`、`network/handling`、`network/event`。

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use world::id::Identifier;

use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
use crate::codec::{StreamCodec, of};
use crate::component::Component;
use crate::connection::{ConnectionHandle, SendError};
use crate::info::{AnyPacket, ConnectionProtocol, PacketFlow};
use crate::negotiation::NegotiableNetworkComponent;
use crate::packets::{ChannelReport, ModdedNetwork};
use crate::queue::{Item, Queue};
use crate::task::RegisterConfigurationTasksEvent;
use crate::uuid::GameProfile;

/// 不认识的模组消息最长多少字节，照 `ClientboundCustomPayloadPacket`、`ServerboundCustomPayloadPacket.MAX_PAYLOAD_SIZE`。
const MAX_UNKNOWN_CLIENTBOUND: usize = 1_048_576;
const MAX_UNKNOWN_SERVERBOUND: usize = 32767;

/// 一种模组消息。`ID` 对应 NeoForge `CustomPacketPayload.Type` 的 `id`，写成 `命名空间:路径`。
pub trait CustomPacketPayload: Any + Send + Sync {
    const ID: &'static str;
}

/// NeoForge SplitPacketPayload。状态字节和本片的数据在线上合成一个字节数组。
pub struct SplitPacketPayload {
    pub state: u8,
    pub data: net::Bytes,
}

impl CustomPacketPayload for SplitPacketPayload {
    const ID: &'static str = "neoforge:split";
}

/// 一条连接内尚未收齐的分片。注册表跨连接复用，不能把缓冲放在处理器里。
#[derive(Default)]
pub struct SplitBuffer {
    pub data: Vec<u8>,
    pub count: usize,
}

/// 任意一种模组消息。
#[derive(Clone)]
pub struct AnyPayload {
    id: &'static str,
    value: AnyPacket,
    pub(crate) encoded: Option<net::Bytes>,
}

impl AnyPayload {
    pub fn new<T: CustomPacketPayload>(value: T) -> AnyPayload {
        AnyPayload { id: T::ID, value: Arc::new(value), encoded: None }
    }

    /// 用 [`PayloadRegistrar::play_raw`] 登记的，内容的类型登记的人自己知道。
    pub fn raw(id: &'static str, value: AnyPacket) -> AnyPayload {
        AnyPayload { id, value, encoded: None }
    }

    pub fn id(&self) -> &'static str {
        self.id
    }
}

/// 一次发的一条或几条。
#[derive(Clone)]
pub struct Payloads(pub Vec<AnyPayload>);

impl<T: CustomPacketPayload> From<T> for Payloads {
    fn from(v: T) -> Payloads {
        Payloads(vec![AnyPayload::new(v)])
    }
}

impl From<Vec<AnyPayload>> for Payloads {
    fn from(v: Vec<AnyPayload>) -> Payloads {
        Payloads(v)
    }
}

/// 处理器在哪里执行，照 `HandlerThread`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandlerThread {
    /// 游戏线程调 `process` 时，能拿到调用方给的对象。
    Main,
    /// 收到时马上，在 `tick` 里。
    Network,
}

/// 擦掉类型的处理器。
pub type HandlerFn = Arc<dyn Fn(&AnyPacket, &mut PayloadContext) + Send + Sync>;

#[derive(Clone)]
pub(crate) struct Handler {
    pub thread: HandlerThread,
    pub run: HandlerFn,
}

type Encode = Box<dyn Fn(&mut FriendlyByteBuf, &dyn Any) -> Result<(), CodecError> + Send + Sync>;
type Decode = Box<dyn Fn(&mut ByteReader) -> Result<AnyPacket, CodecError> + Send + Sync>;

/// 照 `PayloadRegistration`。
pub(crate) struct Registration {
    pub id: &'static str,
    mod_id: String,
    version: String,
    optional: bool,
    /// 没有就是两个方向都行。
    flow: Option<PacketFlow>,
    encode: Encode,
    decode: Decode,
    pub server_handler: Option<Handler>,
    pub client_handler: Option<Handler>,
}

impl Registration {
    /// 照 `PayloadRegistration.matchesFlow`。
    pub fn matches_flow(&self, flow: PacketFlow) -> bool {
        self.flow.is_none_or(|f| f == flow)
    }
}

/// 注册不了。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistrationError(pub String);

impl fmt::Display for RegistrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RegistrationError {}

type Table = HashMap<&'static str, Arc<Registration>>;
type TaskListener = Box<dyn Fn(&mut RegisterConfigurationTasksEvent) + Send + Sync>;

/// 登记好的全部模组消息，照 `NetworkRegistry`。建好以后不能改。
#[derive(Default)]
pub struct NetworkRegistry {
    configuration: Table,
    play: Table,
    task_listeners: Vec<TaskListener>,
}

#[derive(Default)]
struct Collector {
    /// 配置、游戏两个阶段。
    tables: [HashMap<&'static str, Registration>; 2],
    task_listeners: Vec<TaskListener>,
    error: Option<RegistrationError>,
}

const PROTOCOLS: [ConnectionProtocol; 2] = [ConnectionProtocol::Configuration, ConnectionProtocol::Play];

impl NetworkRegistry {
    /// 只有服务端的程序用。
    pub fn setup(
        register: impl FnOnce(&mut RegisterPayloadHandlersEvent),
    ) -> Result<Arc<NetworkRegistry>, RegistrationError> {
        Self::collect(register)?.freeze()
    }

    /// 有客户端的程序用：客户端的处理器单独登记，发往客户端的消息漏了处理器就报错，照 `ClientNetworkRegistry.setup`。
    pub fn setup_client(
        register: impl FnOnce(&mut RegisterPayloadHandlersEvent),
        register_client: impl FnOnce(&mut RegisterClientPayloadHandlersEvent),
    ) -> Result<Arc<NetworkRegistry>, RegistrationError> {
        let mut event = RegisterClientPayloadHandlersEvent { collector: Self::collect(register)? };
        register_client(&mut event);
        let collector = event.collector;
        let mut missing: Vec<_> = collector
            .tables
            .iter()
            .flat_map(HashMap::values)
            .filter(|r| r.matches_flow(PacketFlow::Clientbound) && r.client_handler.is_none())
            .map(|r| r.id)
            .collect();
        missing.sort_unstable();
        missing.dedup();
        if collector.error.is_none() && !missing.is_empty() {
            return Err(RegistrationError(format!(
                "Some clientbound payloads are missing client-side handlers: {}",
                missing.join(", ")
            )));
        }
        collector.freeze()
    }

    fn collect(register: impl FnOnce(&mut RegisterPayloadHandlersEvent)) -> Result<Collector, RegistrationError> {
        let mut event = RegisterPayloadHandlersEvent { collector: Rc::default() };
        register(&mut event);
        // 登记器留在外面也没用了：`Rc` 里的东西已经拿走
        Ok(event.collector.take())
    }

    fn table(&self, protocol: ConnectionProtocol) -> Option<&Table> {
        match protocol {
            ConnectionProtocol::Login => None,
            ConnectionProtocol::Configuration => Some(&self.configuration),
            ConnectionProtocol::Play => Some(&self.play),
        }
    }

    pub(crate) fn get(&self, protocol: ConnectionProtocol, id: &str) -> Option<&Arc<Registration>> {
        self.table(protocol)?.get(id)
    }

    pub(crate) fn task_listeners(&self) -> &[TaskListener] {
        &self.task_listeners
    }

    /// 协商时报给对端的，按名字排。
    pub(crate) fn report(&self, protocol: ConnectionProtocol) -> Vec<ChannelReport> {
        let mut v: Vec<_> = self
            .table(protocol)
            .into_iter()
            .flat_map(HashMap::values)
            .map(|r| ChannelReport {
                id: r.id.to_owned(),
                mod_id: r.mod_id.clone(),
                version: r.version.clone(),
                flow: r.flow,
                optional: r.optional,
            })
            .collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }
}

impl From<&ChannelReport> for NegotiableNetworkComponent {
    fn from(c: &ChannelReport) -> Self {
        NegotiableNetworkComponent {
            id: c.id.clone(),
            version: c.version.clone(),
            flow: c.flow,
            optional: c.optional,
        }
    }
}

impl Collector {
    fn fail(&mut self, message: String) {
        self.error.get_or_insert(RegistrationError(message));
    }

    fn add(&mut self, protocol: ConnectionProtocol, r: Registration) {
        let id = r.id;
        match Identifier::parse(id) {
            Ok(i) if i.as_str() != id => return self.fail(format!("{id} 没有写命名空间")),
            Ok(i) if i.namespace() == world::id::MINECRAFT => {
                return self.fail(format!("Cannot register payload {id} using the domain \"minecraft\"."));
            }
            Ok(_) => {}
            Err(e) => return self.fail(e.0),
        }
        if r.version.is_empty() {
            return self.fail(format!("Cannot register payload {id} with an empty version"));
        }
        let table = &mut self.tables[(protocol == ConnectionProtocol::Play) as usize];
        if table.insert(id, r).is_some() {
            self.fail(format!("{id} is already registered for protocol {}", protocol.id()));
        }
    }

    fn freeze(self) -> Result<Arc<NetworkRegistry>, RegistrationError> {
        if let Some(e) = self.error {
            return Err(e);
        }
        let [configuration, play] = self.tables.map(|t| t.into_iter().map(|(k, v)| (k, Arc::new(v))).collect());
        Ok(Arc::new(NetworkRegistry { configuration, play, task_listeners: self.task_listeners }))
    }
}

/// 照 `RegisterPayloadHandlersEvent`。
pub struct RegisterPayloadHandlersEvent {
    collector: Rc<RefCell<Collector>>,
}

impl RegisterPayloadHandlersEvent {
    /// NeoForge 从当前加载的模组得到 `mod_id`，这里要写明；它用来在协商失败时说出是哪个模组。
    pub fn registrar(&mut self, mod_id: &str, version: &str) -> PayloadRegistrar {
        PayloadRegistrar {
            collector: self.collector.clone(),
            mod_id: mod_id.to_owned(),
            version: version.trim().to_owned(),
            optional: false,
            thread: HandlerThread::Main,
        }
    }

    /// 每条连接配置时都会问一遍要不要加任务，照 `RegisterConfigurationTasksEvent` 的监听器。
    pub fn on_register_configuration_tasks(
        &mut self,
        listener: impl Fn(&mut RegisterConfigurationTasksEvent) + Send + Sync + 'static,
    ) {
        self.collector.borrow_mut().task_listeners.push(Box::new(listener));
    }
}

/// 照 `PayloadRegistrar`：默认必需、在游戏线程处理。改设置的三个函数返回副本，不影响原来的。
#[derive(Clone)]
pub struct PayloadRegistrar {
    collector: Rc<RefCell<Collector>>,
    mod_id: String,
    version: String,
    optional: bool,
    thread: HandlerThread,
}

macro_rules! registrations {
    ($($server:ident $client:ident $both:ident = $protocols:expr;)*) => {$(
        /// 客户端发给服务端。
        pub fn $server<C>(&self, codec: C, handler: impl Fn(&C::Value, &mut PayloadContext) + Send + Sync + 'static) -> &Self
        where
            C: StreamCodec<Value: CustomPacketPayload>,
        {
            self.register(codec, &$protocols, Some(PacketFlow::Serverbound), Some(self.handler(handler)))
        }

        /// 服务端发给客户端。处理器在 `RegisterClientPayloadHandlersEvent` 里登记。
        pub fn $client<C>(&self, codec: C) -> &Self
        where
            C: StreamCodec<Value: CustomPacketPayload>,
        {
            self.register(codec, &$protocols, Some(PacketFlow::Clientbound), None)
        }

        /// 两个方向都能发。这里给的是服务端的处理器，客户端的在 `RegisterClientPayloadHandlersEvent` 里登记。
        pub fn $both<C>(&self, codec: C, handler: impl Fn(&C::Value, &mut PayloadContext) + Send + Sync + 'static) -> &Self
        where
            C: StreamCodec<Value: CustomPacketPayload>,
        {
            self.register(codec, &$protocols, None, Some(self.handler(handler)))
        }
    )*};
}

impl PayloadRegistrar {
    pub fn versioned(&self, version: &str) -> PayloadRegistrar {
        PayloadRegistrar { version: version.trim().to_owned(), ..self.clone() }
    }

    /// 对端没有也能连。
    pub fn optional(&self) -> PayloadRegistrar {
        PayloadRegistrar { optional: true, ..self.clone() }
    }

    pub fn executes_on(&self, thread: HandlerThread) -> PayloadRegistrar {
        PayloadRegistrar { thread, ..self.clone() }
    }

    registrations! {
        play_to_server play_to_client play_bidirectional = [ConnectionProtocol::Play];
        configuration_to_server configuration_to_client configuration_bidirectional = [ConnectionProtocol::Configuration];
        common_to_server common_to_client common_bidirectional = PROTOCOLS;
    }

    /// 名字运行时才知道的消息（引擎替模组登记，openspec 变更 mod-payloads），只在游戏阶段。没有 `flow` 就是两个方向都行。
    /// `server_handler` 在游戏线程上调；客户端的用 [`RegisterClientPayloadHandlersEvent::register_raw`]。
    pub fn play_raw(
        &self,
        id: &'static str,
        flow: Option<PacketFlow>,
        encode: impl Fn(&dyn Any) -> Result<Vec<u8>, CodecError> + Send + Sync + 'static,
        decode: impl Fn(&[u8]) -> Result<AnyPacket, CodecError> + Send + Sync + 'static,
        server_handler: Option<HandlerFn>,
    ) -> &Self {
        let r = Registration {
            id,
            mod_id: self.mod_id.clone(),
            version: self.version.clone(),
            optional: self.optional,
            flow,
            encode: Box::new(move |o, v| {
                o.write_bytes(&encode(v)?);
                Ok(())
            }),
            decode: Box::new(move |i| decode(i.read_bytes(i.remaining())?)),
            server_handler: server_handler.map(|run| Handler { thread: HandlerThread::Main, run }),
            client_handler: None,
        };
        self.collector.borrow_mut().add(ConnectionProtocol::Play, r);
        self
    }

    fn handler<T: CustomPacketPayload>(
        &self,
        f: impl Fn(&T, &mut PayloadContext) + Send + Sync + 'static,
    ) -> Handler {
        erase(self.thread, f)
    }

    fn register<C>(
        &self,
        codec: C,
        protocols: &[ConnectionProtocol],
        flow: Option<PacketFlow>,
        server_handler: Option<Handler>,
    ) -> &Self
    where
        C: StreamCodec<Value: CustomPacketPayload>,
    {
        let codec = Arc::new(codec);
        for &p in protocols {
            let (encoder, decoder) = (codec.clone(), codec.clone());
            let r = Registration {
                id: C::Value::ID,
                mod_id: self.mod_id.clone(),
                version: self.version.clone(),
                optional: self.optional,
                flow,
                encode: Box::new(move |o, v| match v.downcast_ref() {
                    Some(v) => encoder.encode(o, v),
                    None => Err(CodecError::new("类型和登记的不一样")),
                }),
                decode: Box::new(move |i| Ok(Arc::new(decoder.decode(i)?))),
                server_handler: server_handler.clone(),
                client_handler: None,
            };
            self.collector.borrow_mut().add(p, r);
        }
        self
    }
}

fn erase<T: Any>(thread: HandlerThread, f: impl Fn(&T, &mut PayloadContext) + Send + Sync + 'static) -> Handler {
    let run: HandlerFn = Arc::new(move |v, ctx| match v.downcast_ref::<T>() {
        Some(v) => f(v, ctx),
        // 两种类型用了同一个名字，只有内存通道会到这里
        None => ctx.disconnect(crate::connection::generic("模组消息的类型和登记的不一样")),
    });
    Handler { thread, run }
}

/// 照 `RegisterClientPayloadHandlersEvent`。
pub struct RegisterClientPayloadHandlersEvent {
    collector: Collector,
}

impl RegisterClientPayloadHandlersEvent {
    /// 在游戏线程处理。消息在两个阶段都登记过的，两边都用这个处理器。
    pub fn register<T: CustomPacketPayload>(
        &mut self,
        handler: impl Fn(&T, &mut PayloadContext) + Send + Sync + 'static,
    ) -> &mut Self {
        self.register_on(HandlerThread::Main, handler)
    }

    pub fn register_on<T: CustomPacketPayload>(
        &mut self,
        thread: HandlerThread,
        handler: impl Fn(&T, &mut PayloadContext) + Send + Sync + 'static,
    ) -> &mut Self {
        self.attach(T::ID, erase(thread, handler))
    }

    /// 给 [`PayloadRegistrar::play_raw`] 登记的配客户端的处理器，在游戏线程上调。
    pub fn register_raw(&mut self, id: &str, handler: HandlerFn) -> &mut Self {
        self.attach(id, Handler { thread: HandlerThread::Main, run: handler })
    }

    fn attach(&mut self, id: &str, handler: Handler) -> &mut Self {
        let mut found = false;
        let mut error = None;
        for table in &mut self.collector.tables {
            let Some(r) = table.get_mut(id) else { continue };
            found = true;
            if !r.matches_flow(PacketFlow::Clientbound) {
                error = Some(format!("Cannot register client handler for serverbound payload {id}"));
            } else if r.client_handler.replace(handler.clone()).is_some() {
                error = Some(format!("{id} 登记了两个客户端处理器"));
            }
        }
        if !found {
            error = Some(format!("Cannot register client handler for unknown payload type {id}"));
        }
        if let Some(e) = error {
            self.collector.fail(e);
        }
        self
    }
}

/// 协商的结果，照 `NetworkPayloadSetup`。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct NetworkPayloadSetup {
    configuration: HashMap<String, String>,
    play: HashMap<String, String>,
}

impl NetworkPayloadSetup {
    pub fn new(n: &ModdedNetwork) -> NetworkPayloadSetup {
        NetworkPayloadSetup {
            configuration: n.configuration.iter().cloned().collect(),
            play: n.play.iter().cloned().collect(),
        }
    }

    pub fn has(&self, protocol: ConnectionProtocol, id: &str) -> bool {
        match protocol {
            ConnectionProtocol::Login => false,
            ConnectionProtocol::Configuration => self.configuration.contains_key(id),
            ConnectionProtocol::Play => self.play.contains_key(id),
        }
    }
}

/// 装着一条模组消息的包，照 `ClientboundCustomPayloadPacket`、`ServerboundCustomPayloadPacket`。
pub struct CustomPayload {
    /// 分片前已经写好的通道名和消息体，不含包号。
    encoded: Option<net::Bytes>,
    /// 没有就是不认识的（`DiscardedPayload`）。
    pub(crate) registration: Option<Arc<Registration>>,
    pub(crate) id: String,
    pub(crate) value: Option<AnyPacket>,
}

impl CustomPayload {
    pub(crate) fn new(registration: Arc<Registration>, payload: AnyPayload) -> CustomPayload {
        CustomPayload { registration: Some(registration), id: payload.id.to_owned(), value: Some(payload.value), encoded: payload.encoded }
    }

    pub(crate) fn size_hint(&self) -> usize {
        if let Some(bytes) = &self.encoded {
            return 8 + bytes.len();
        }
        self.id.len() + 64 + self.value.as_ref().and_then(|v| v.downcast_ref::<SplitPacketPayload>()).map_or(0, |p| p.data.len())
    }

    /// 名字加内容。登记里没有的只记下名字，内容不要。
    pub(crate) fn codec(
        registry: Arc<NetworkRegistry>,
        protocol: ConnectionProtocol,
        flow: PacketFlow,
    ) -> impl StreamCodec<Value = CustomPayload> {
        of(
            |o, p: &CustomPayload| {
                if let Some(bytes) = &p.encoded {
                    o.write_bytes(bytes);
                    return Ok(());
                }
                let (Some(r), Some(v)) = (&p.registration, &p.value) else {
                    return Err(CodecError(format!("{} 没有内容", p.id)));
                };
                o.write_utf(&p.id)?;
                (r.encode)(o, &**v).map_err(|e| CodecError(format!("Failed encoding custom payload {}: {e}", p.id)))
            },
            move |i| {
                let id = i.read_utf()?;
                if let Some(r) = registry.get(protocol, &id).filter(|r| r.matches_flow(flow)) {
                    let v = (r.decode)(i).map_err(|e| CodecError(format!("Failed decoding custom payload {id}: {e}")))?;
                    return Ok(CustomPayload { registration: Some(r.clone()), id, value: Some(v), encoded: None });
                }
                let max = match flow {
                    PacketFlow::Clientbound => MAX_UNKNOWN_CLIENTBOUND,
                    PacketFlow::Serverbound => MAX_UNKNOWN_SERVERBOUND,
                };
                if i.remaining() > max {
                    return Err(CodecError(format!("Payload may not be larger than {max} bytes")));
                }
                i.read_bytes(i.remaining())?;
                Ok(CustomPayload { registration: None, id, value: None, encoded: None })
            },
        )
    }
}

/// 处理器拿到的东西，照 `IPayloadContext`。
pub struct PayloadContext<'a> {
    pub(crate) connection: ConnectionHandle,
    pub(crate) flow: PacketFlow,
    pub(crate) protocol: ConnectionProtocol,
    /// 只有在游戏线程上执行时才有。
    pub(crate) host: Option<&'a mut dyn Any>,
    pub(crate) queue: Queue,
}

impl PayloadContext<'_> {
    pub fn connection(&self) -> &ConnectionHandle {
        &self.connection
    }

    /// 消息往哪个方向来的。
    pub fn flow(&self) -> PacketFlow {
        self.flow
    }

    pub fn protocol(&self) -> ConnectionProtocol {
        self.protocol
    }

    /// 是哪个玩家的连接。
    pub fn profile(&self) -> &GameProfile {
        self.connection.profile().expect("登录完成之后才收模组消息")
    }

    /// 调用方在 `process` 里给的对象；类型不对或者不在游戏线程上时没有。
    pub fn host<H: Any>(&mut self) -> Option<&mut H> {
        self.host.as_deref_mut()?.downcast_mut()
    }

    pub fn reply(&self, payload: impl Into<Payloads>) -> Result<(), SendError> {
        self.connection.send_payload(payload)
    }

    pub fn disconnect(&self, reason: Component) {
        self.connection.disconnect(reason);
    }

    /// 到游戏线程上执行。已经在的话马上执行。
    pub fn enqueue_work(&mut self, work: impl FnOnce(&mut PayloadContext) + Send + 'static) {
        if self.host.is_some() {
            return work(self);
        }
        self.queue.push(Item::Work {
            connection: self.connection.clone(),
            flow: self.flow,
            protocol: self.protocol,
            work: Box::new(work),
        });
    }

    /// 完成当前的配置任务，下一次 `tick` 生效。不在配置阶段时返回错误。
    pub fn finish_current_task(&self, task: Identifier) -> Result<(), SendError> {
        if self.protocol != ConnectionProtocol::Configuration {
            return Err(SendError::NoProtocol);
        }
        self.connection.finish_task(task);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::unit;

    #[derive(Clone)]
    struct A;
    impl CustomPacketPayload for A {
        const ID: &'static str = "rmc_test:a";
    }

    #[test]
    fn needs_a_namespace() {
        #[derive(Clone)]
        struct Bare;
        impl CustomPacketPayload for Bare {
            const ID: &'static str = "bare";
        }
        let r = NetworkRegistry::setup(|e| {
            e.registrar("rmc_test", "1").play_to_client(unit(Bare));
        });
        assert!(r.err().unwrap().0.contains("bare"));
    }

    #[test]
    fn common_registers_both_phases() {
        let r = NetworkRegistry::setup(|e| {
            e.registrar("rmc_test", " 3 ").common_to_client(unit(A));
        })
        .unwrap();
        for p in PROTOCOLS {
            assert_eq!(r.get(p, A::ID).unwrap().version, "3");
        }
        assert!(r.get(ConnectionProtocol::Login, A::ID).is_none());
    }

    #[test]
    fn client_handler_needs_a_clientbound_payload() {
        let serverbound = |e: &mut RegisterPayloadHandlersEvent| {
            e.registrar("rmc_test", "1").play_to_server(unit(A), |_, _| {});
        };
        let client = |e: &mut RegisterClientPayloadHandlersEvent| {
            e.register::<A>(|_, _| {});
        };
        assert!(NetworkRegistry::setup_client(serverbound, client).is_err());
        assert!(NetworkRegistry::setup_client(|_| {}, client).is_err());
        assert!(NetworkRegistry::setup_client(serverbound, |_| {}).is_ok());
    }
}
