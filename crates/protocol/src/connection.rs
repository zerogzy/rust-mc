//! 一条连接：两个方向各一张包表，加上通道、栅栏、排队和断开。照 `net/minecraft/network/Connection.java`
//! 和 `ProtocolSwapHandler`；多条通道之间怎么保证先后见 design.md D3。

use std::any::{Any, type_name};
use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use net::{Channel, CloseReason, MAX_UNRELIABLE, Message, TransportKind};
use world::id::Identifier;

use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
use crate::component::Component;
use crate::info::{AnyPacket, BundlePacket, ConnectionProtocol, PacketChannel, PacketFlow, ProtocolInfo, Received};
use crate::packets::{CustomPayload, Disconnect};
use crate::payload::{AnyPayload, CustomPacketPayload, NetworkPayloadSetup, NetworkRegistry, Payloads};
use crate::uuid::GameProfile;

const RELIABLE: usize = PacketChannel::RELIABLE;
const CONTROL: usize = PacketChannel::Control as usize;
/// 框架自己的消息：包号的位置是 0，后面一个字节说明是什么。
const VOID: [u8; 2] = [0, 0];
const MARKER: [u8; 2] = [0, 1];
/// `net::Connection::close` 的原因最长多少字节。
const MAX_CLOSE_REASON: usize = 512;

#[derive(Clone)]
pub struct ConnectionOptions {
    /// 内存通道也编码再解码，用来查"单人没事、联机才坏"的问题。
    pub force_encode: bool,
    /// 单条消息的上限，和传输层的 `net::Limits::max_message` 一致。
    pub max_message: usize,
    /// 传输层收不下时，这里最多替它排多少字节。超过就断开。
    pub max_queued: usize,
    /// 等栅栏时最多存多少字节。超过就断开。
    pub max_held: usize,
    /// 模组消息的登记。不用模组消息时留默认的空表。
    pub payloads: Arc<NetworkRegistry>,
}

impl Default for ConnectionOptions {
    fn default() -> Self {
        ConnectionOptions {
            force_encode: false,
            max_message: 8 << 20,
            max_queued: 64 << 20,
            max_held: 32 << 20,
            payloads: Arc::default(),
        }
    }
}

/// 发不出去。连接不受影响。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendError {
    /// 已经断开。
    Closed,
    /// 正在切换阶段，这个方向暂时没有包表。
    NoProtocol,
    /// 当前阶段的包表里没有这种包，或者成包不合规。
    BadPacket(String),
    /// 对端没有这种模组消息的通道。
    NoChannel(String),
}

impl fmt::Display for SendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SendError::Closed => f.write_str("连接已经断开"),
            SendError::NoProtocol => f.write_str("正在切换阶段，还不能发包"),
            SendError::BadPacket(s) => f.write_str(s),
            SendError::NoChannel(s) => write!(f, "对端没有模组消息 {s} 的通道"),
        }
    }
}

impl std::error::Error for SendError {}

/// 编码发生在传输层的后台线程上，出错时把原因放在这里，下次 `tick` 时断开。
#[derive(Default)]
struct Fault(Mutex<Option<Component>>);

impl Fault {
    fn set(&self, reason: Component) {
        lock(&self.0).get_or_insert(reason);
    }

    fn take(&self) -> Option<Component> {
        lock(&self.0).take()
    }
}

/// 包号前面写什么（design.md D4）。
#[derive(Clone, Copy)]
enum Header {
    /// 0 号通道：阶段。
    Control,
    /// 1～6 号通道：没有。
    Plain,
    /// 不可靠通道：第几次进游戏阶段。
    Unreliable(u8),
}

/// 交给传输层的一条消息。内存通道原样递过去，网络上在后台编码。
enum Frame {
    Marker,
    Packet { info: Arc<ProtocolInfo>, index: usize, packet: AnyPacket, header: Header, max: usize, fault: Arc<Fault> },
}

impl net::Packet for Frame {
    fn encode(&self, out: &mut Vec<u8>) {
        let Frame::Packet { info, index, packet, header, max, fault } = self else {
            out.extend_from_slice(&MARKER);
            return;
        };
        let start = out.len();
        let mut buf = FriendlyByteBuf::with(std::mem::take(out), info.registries().cloned());
        match header {
            Header::Control => buf.write_byte(info.id() as u8),
            Header::Plain => {}
            Header::Unreliable(epoch) => buf.write_byte(*epoch),
        }
        buf.write_var_int(*index as i32 + 1);
        let done = info.encode_body(*index, &**packet, &mut buf).and_then(|()| match buf.len() - start {
            n if n > *max => {
                let ty = info.packet_type(*index).expect("发送时查过");
                Err(CodecError(format!("Failed to encode packet '{ty}': {n} 字节，超过上限 {max} 字节")))
            }
            _ => Ok(()),
        });
        *out = buf.into_vec();
        if let Err(e) = done {
            out.truncate(start);
            match header {
                Header::Control => out.push(info.id() as u8),
                Header::Plain => {}
                Header::Unreliable(epoch) => out.push(*epoch),
            }
            out.extend_from_slice(&VOID);
            if !info.spec(*index).is_some_and(|s| s.skippable) {
                fault.set(generic(e.0));
            }
        }
    }

    fn size_hint(&self) -> usize {
        match self {
            Frame::Marker => MARKER.len(),
            Frame::Packet { info, index, packet, .. } => info.size_hint(*index, &**packet),
        }
    }

    fn precompressed(&self) -> bool {
        matches!(self, Frame::Packet { info, index, .. } if info.spec(*index).is_some_and(|s| s.precompressed))
    }
}

/// `disconnect.genericReason`，参数是具体原因。
pub(crate) fn generic(reason: impl Into<String>) -> Component {
    Component::translatable_with("disconnect.genericReason", [reason.into()])
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Outbound {
    info: Option<Arc<ProtocolInfo>>,
    epoch: u8,
    queues: [VecDeque<(Message, usize)>; RELIABLE],
    queued: usize,
    /// 本端断开的原因；有了就不能再发。
    closed: Option<Component>,
}

struct Shared {
    id: u64,
    net: Box<dyn net::Connection>,
    memory: bool,
    options: ConnectionOptions,
    out: Mutex<Outbound>,
    fault: Arc<Fault>,
    profile: OnceLock<GameProfile>,
    setup: Mutex<Option<Arc<NetworkPayloadSetup>>>,
    /// 处理器说完成了的配置任务，等 `tick` 来取。
    finished: Mutex<Vec<Identifier>>,
    split: Mutex<crate::SplitBuffer>,
    latency: AtomicU32,
}

/// 连接的发送这一半，可以复制、可以在任何线程上用。
#[derive(Clone)]
pub struct ConnectionHandle(Arc<Shared>);

impl PartialEq for ConnectionHandle {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

impl Eq for ConnectionHandle {}

impl fmt::Debug for ConnectionHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ConnectionHandle({})", self.0.id)
    }
}

impl ConnectionHandle {
    /// 程序里唯一的编号。
    pub fn id(&self) -> u64 {
        self.0.id
    }

    /// 传输层的地址、统计。
    pub fn transport(&self) -> &dyn net::Connection {
        &*self.0.net
    }

    /// 照 `Connection.isMemoryConnection`。
    pub fn is_memory_connection(&self) -> bool {
        self.0.memory
    }

    /// 登录完成之后才有。
    pub fn profile(&self) -> Option<&GameProfile> {
        self.0.profile.get()
    }

    /// 保活量出来的延迟（毫秒），照 `ServerCommonPacketListenerImpl.latency`。只有服务端有。
    pub fn latency(&self) -> u32 {
        self.0.latency.load(Ordering::Relaxed)
    }

    /// 发一个包。不阻塞；传输层收不下时在这里排队。
    pub fn send<T: Any + Send + Sync>(&self, packet: T) -> Result<(), SendError> {
        self.send_any(Arc::new(packet)).map_err(|e| match e {
            SendError::BadPacket(s) => SendError::BadPacket(format!("{s}（{}）", type_name::<T>())),
            e => e,
        })
    }

    /// 同上，包已经放进 `Arc`：发给很多人时不用复制。
    pub fn send_any(&self, packet: AnyPacket) -> Result<(), SendError> {
        let s = &*self.0;
        let mut out = lock(&s.out);
        if out.closed.is_some() || s.net.closed().is_some() {
            return Err(SendError::Closed);
        }
        let info = out.info.clone().ok_or(SendError::NoProtocol)?;
        let p = info.prepare(&*packet).map_err(SendError::BadPacket)?;
        if p.spec.fence && info.id() == ConnectionProtocol::Play {
            for ch in CONTROL + 1..RELIABLE {
                s.push(&mut out, ch, Message::packet(Frame::Marker));
            }
        }
        let frame = |header, max| Frame::Packet {
            info: info.clone(),
            index: p.index,
            packet: packet.clone(),
            header,
            max,
            fault: s.fault.clone(),
        };
        let max = s.options.max_message;
        if p.spec.channel == PacketChannel::Unreliable {
            let f = frame(Header::Unreliable(out.epoch), max);
            if s.memory && !s.options.force_encode {
                // 排不下就丢，本来就是可丢的
                let _ = s.net.try_send(Channel::Unreliable, Message::packet(f));
                return Ok(());
            }
            let bytes = Message::packet(f).into_bytes();
            if bytes.len() <= MAX_UNRELIABLE {
                let _ = s.net.try_send(Channel::Unreliable, Message::Bytes(bytes));
                return Ok(());
            }
            s.push(&mut out, PacketChannel::Entity as usize, Message::packet(frame(Header::Plain, max)));
        } else {
            let ch = p.spec.channel as usize;
            let header = if ch == CONTROL { Header::Control } else { Header::Plain };
            s.push(&mut out, ch, Message::packet(frame(header, max)));
        }
        if p.spec.terminal {
            out.info = None;
        }
        Ok(())
    }

    /// 发一条或几条模组消息；几条时一次送到（发往客户端才有成包，发往服务端是逐条发）。
    ///
    /// 对端没有其中一条的通道时返回错误，什么也不发；见 [`ConnectionHandle::send_payloads_filtered`]。
    pub fn send_payload(&self, payloads: impl Into<Payloads>) -> Result<(), SendError> {
        let payloads = payloads.into().0;
        if let Some(p) = payloads.iter().find(|p| !self.has_channel_named(p.id())) {
            // 断开以后协商结果还在，这里只会是真的没有通道，或者还没协商
            return Err(SendError::NoChannel(p.id().to_owned()));
        }
        self.send_all(payloads)
    }

    /// 同上，对端没有通道的那几条跳过。全都没有时返回错误。
    pub fn send_payloads_filtered(&self, payloads: impl Into<Payloads>) -> Result<(), SendError> {
        let mut payloads = payloads.into().0;
        let first = payloads.first().map(|p| p.id());
        payloads.retain(|p| self.has_channel_named(p.id()));
        match first {
            Some(id) if payloads.is_empty() => Err(SendError::NoChannel(id.to_owned())),
            _ => self.send_all(payloads),
        }
    }

    /// 分片以前按当前协议写完整的模组消息，包含包号和通道名。
    pub fn encode_payload(&self, p: &mut AnyPayload) -> Result<net::Bytes, CodecError> {
        let info = lock(&self.0.out).info.clone().ok_or_else(|| CodecError::new("还没有出站协议"))?;
        let r = self.0.options.payloads.get(info.id(), p.id()).filter(|r| r.matches_flow(info.flow())).ok_or_else(|| CodecError::new("没有这个模组通道"))?;
        let bytes = net::Bytes::from(info.encode(&CustomPayload::new(r.clone(), p.clone()))?);
        let mut input = ByteReader::new(&bytes);
        input.read_var_int()?;
        p.encoded = Some(bytes.slice(bytes.len() - input.remaining()..));
        Ok(bytes)
    }

    /// 只在收一片时持锁。拼好后放开锁再交给模组。
    pub fn split_buffer(&self) -> std::sync::MutexGuard<'_, crate::SplitBuffer> {
        lock(&self.0.split)
    }

    fn send_all(&self, payloads: Vec<AnyPayload>) -> Result<(), SendError> {
        let info = lock(&self.0.out).info.clone().ok_or(SendError::NoProtocol)?;
        let mut packets = Vec::with_capacity(payloads.len());
        for p in payloads {
            let registration = self
                .0
                .options
                .payloads
                .get(info.id(), p.id())
                .filter(|r| r.matches_flow(info.flow()))
                .ok_or_else(|| SendError::NoChannel(p.id().to_owned()))?;
            packets.push(Arc::new(CustomPayload::new(registration.clone(), p)) as AnyPacket);
        }
        if packets.len() > 1 && info.has_bundle() {
            return self.send_any(Arc::new(BundlePacket(packets)));
        }
        packets.into_iter().try_for_each(|p| self.send_any(p))
    }

    /// 协商的结果里有没有这种消息，照 `ICommonPacketListener.hasChannel`。看的是出站当前的阶段。
    pub fn has_channel<T: CustomPacketPayload>(&self) -> bool {
        self.has_channel_named(T::ID)
    }

    pub fn has_channel_named(&self, id: &str) -> bool {
        let protocol = lock(&self.0.out).info.as_ref().map(|i| i.id());
        protocol.is_some_and(|p| self.has_channel_in(p, id))
    }

    pub(crate) fn has_channel_in(&self, protocol: ConnectionProtocol, id: &str) -> bool {
        lock(&self.0.setup).as_ref().is_some_and(|s| s.has(protocol, id))
    }

    /// 带原因断开。先让对端收到原因，再关掉传输。
    pub fn disconnect(&self, reason: Component) {
        let s = &*self.0;
        let mut out = lock(&s.out);
        if out.closed.is_some() {
            return;
        }
        // 除了控制通道，还在排队的都不要了
        out.queues[CONTROL + 1..].iter_mut().for_each(VecDeque::clear);
        if let Some(info) = out.info.take_if(|i| i.flow() == PacketFlow::Clientbound) {
            let packet: AnyPacket = Arc::new(Disconnect { reason: reason.clone() });
            if let Ok(p) = info.prepare(&*packet) {
                let max = s.options.max_message;
                let fault = s.fault.clone();
                let frame = Frame::Packet { info, index: p.index, packet, header: Header::Control, max, fault };
                s.push(&mut out, CONTROL, Message::packet(frame));
            }
        }
        let mut text = close_text(&reason);
        text.truncate(text.floor_char_boundary(MAX_CLOSE_REASON));
        out.closed = Some(reason);
        s.net.close(&text);
    }

    /// 本端给出的断开原因。
    pub(crate) fn locally_closed(&self) -> Option<Component> {
        lock(&self.0.out).closed.clone()
    }

    /// 传输层还没收下、排在这里的字节数，加上传输层自己排着的。发区块的一方据此停下。
    pub fn queued_bytes(&self) -> usize {
        lock(&self.0.out).queued + self.0.net.stats().queued_bytes
    }

    /// 出站现在是哪个阶段；正在切换时没有。
    pub fn outbound_protocol(&self) -> Option<ConnectionProtocol> {
        lock(&self.0.out).info.as_ref().map(|i| i.id())
    }

    /// 照 `Connection.setupOutboundProtocol`。
    pub fn setup_outbound_protocol(&self, info: Arc<ProtocolInfo>) {
        let mut out = lock(&self.0.out);
        if info.id() == ConnectionProtocol::Play {
            out.epoch = out.epoch.wrapping_add(1);
        }
        out.info = Some(info);
    }

    pub(crate) fn set_profile(&self, profile: GameProfile) {
        let _ = self.0.profile.set(profile);
    }

    pub(crate) fn set_setup(&self, setup: Arc<NetworkPayloadSetup>) {
        *lock(&self.0.setup) = Some(setup);
    }

    pub(crate) fn set_latency(&self, ms: u32) {
        self.0.latency.store(ms, Ordering::Relaxed);
    }

    pub(crate) fn payloads(&self) -> &Arc<NetworkRegistry> {
        &self.0.options.payloads
    }

    pub(crate) fn finish_task(&self, task: Identifier) {
        lock(&self.0.finished).push(task);
    }

    pub(crate) fn take_finished(&self) -> Vec<Identifier> {
        std::mem::take(&mut lock(&self.0.finished))
    }

    /// 把排着的交给传输层，能交多少交多少。
    fn flush(&self) {
        let s = &*self.0;
        let mut out = lock(&s.out);
        let Outbound { queues, queued, .. } = &mut *out;
        for (ch, q) in queues.iter_mut().enumerate() {
            while let Some((m, size)) = q.pop_front() {
                match s.net.try_send(Channel::Reliable(ch as u8), m) {
                    Err(net::SendError::Full(m)) => {
                        q.push_front((m, size));
                        break;
                    }
                    // 关了的话接收那边会知道
                    _ => *queued -= size,
                }
            }
        }
    }
}

impl Shared {
    fn push(&self, out: &mut Outbound, ch: usize, message: Message) {
        let mut m = match message {
            Message::Packet(p) if self.memory && self.options.force_encode => Message::Packet(p).into_bytes().into(),
            m => m,
        };
        if out.queues[ch].is_empty() {
            m = match self.net.try_send(Channel::Reliable(ch as u8), m) {
                Err(net::SendError::Full(m)) => m,
                _ => return,
            };
        }
        let size = match &m {
            Message::Bytes(b) => b.len(),
            Message::Packet(p) => p.size_hint(),
        };
        out.queued += size;
        out.queues[ch].push_back((m, size));
        if out.queued > self.options.max_queued {
            self.fault.set(Component::translatable("disconnect.overflow"));
        }
    }
}

/// 一条连接。收包的这一半只能由一个线程用；发送用 [`Connection::handle`]，可以到处复制。
pub struct Connection {
    handle: ConnectionHandle,
    inbound: Option<Arc<ProtocolInfo>>,
    epoch: u8,
    held: [VecDeque<Message>; RELIABLE],
    held_bytes: usize,
    /// 这条通道已经读到栅栏标记，后面的要等栅栏包交出去。
    marked: [bool; RELIABLE],
    /// 对端可能已经在发游戏阶段的包了。
    expect_play: bool,
    closed: Option<Component>,
    last_received: Instant,
}

impl Drop for Connection {
    /// 句柄可能还留在别处，所以这里主动关。
    fn drop(&mut self) {
        *self.handle.split_buffer() = Default::default();
        self.handle.0.net.close("");
    }
}

impl Connection {
    pub fn new(net: Box<dyn net::Connection>, options: ConnectionOptions) -> Connection {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let memory = net.info().transport == TransportKind::Memory;
        let shared = Shared {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            net,
            memory,
            options,
            out: Mutex::new(Outbound {
                info: None,
                epoch: 0,
                queues: Default::default(),
                queued: 0,
                closed: None,
            }),
            fault: Arc::default(),
            profile: OnceLock::new(),
            setup: Mutex::default(),
            finished: Mutex::default(),
            split: Mutex::default(),
            latency: AtomicU32::new(0),
        };
        Connection {
            handle: ConnectionHandle(Arc::new(shared)),
            inbound: None,
            epoch: 0,
            held: Default::default(),
            held_bytes: 0,
            marked: [false; RELIABLE],
            expect_play: false,
            closed: None,
            last_received: Instant::now(),
        }
    }

    pub fn handle(&self) -> &ConnectionHandle {
        &self.handle
    }

    /// 照 `Connection.setupInboundProtocol`。
    pub fn setup_inbound_protocol(&mut self, info: Arc<ProtocolInfo>) {
        self.expect_play = false;
        if info.id() == ConnectionProtocol::Play {
            self.epoch = self.epoch.wrapping_add(1);
        }
        self.inbound = Some(info);
    }

    /// 入站现在是哪个阶段；刚收到终结包、还没切换时没有。
    pub fn inbound_protocol(&self) -> Option<ConnectionProtocol> {
        self.inbound.as_ref().map(|i| i.id())
    }

    /// 从现在起对端可能先在别的通道上发游戏阶段的包，存着等切换，不算违规。
    pub fn expect_play(&mut self) {
        self.expect_play = true;
    }

    /// 断开的原因。断开之后 `receive` 只返回空。
    pub fn closed(&self) -> Option<&Component> {
        self.closed.as_ref()
    }

    pub fn disconnect(&mut self, reason: Component) {
        self.handle.disconnect(reason.clone());
        self.close_with(reason);
    }

    /// 处理包时出了错。错误只是"发不出去，已经断了"时，真正的原因还没读到，读完剩下的再报。
    pub(crate) fn fail(&mut self, reason: Component) {
        if reason != Component::from(SendError::Closed) {
            return self.disconnect(reason);
        }
        while self.closed.is_none() {
            if let Some(reason) = self.handle.locally_closed() {
                return self.close_with(reason);
            }
            match self.handle.0.net.try_recv() {
                Ok(Some((ch, m))) => {
                    if let Err(e) = self.arrive(ch, m) {
                        self.disconnect(generic(e.0));
                    }
                }
                Ok(None) => self.disconnect(reason.clone()),
                Err(e) => {
                    let reason = self.pending_disconnect().unwrap_or_else(|| close_reason(e));
                    self.close_with(reason);
                }
            }
        }
    }

    pub(crate) fn last_received(&self) -> Instant {
        self.last_received
    }

    fn close_with(&mut self, reason: Component) {
        self.closed.get_or_insert(reason);
        self.held.iter_mut().for_each(VecDeque::clear);
    }

    /// 发送积压的，查有没有编码出错。每刻至少调一次。
    pub fn flush(&mut self) {
        if self.closed.is_some() {
            return;
        }
        if let Some(reason) = self.handle.0.fault.take() {
            return self.disconnect(reason);
        }
        self.handle.flush();
    }

    /// 下一个包；现在没有就返回空，这时看 [`Connection::closed`] 有没有断开。
    pub fn receive(&mut self) -> Option<Received> {
        self.flush();
        loop {
            if self.closed.is_some() {
                return None;
            }
            // 别的线程通过句柄断开的
            if let Some(reason) = self.handle.locally_closed() {
                self.close_with(reason);
                return None;
            }
            match self.next_held() {
                Ok(Some(r)) => {
                    let Some(d) = r.get::<Disconnect>() else { return Some(r) };
                    let reason = d.reason.clone();
                    self.close_with(reason);
                    self.handle.0.net.close("");
                    return None;
                }
                Ok(None) => {}
                Err(e) => {
                    self.disconnect(generic(e.0));
                    return None;
                }
            }
            match self.handle.0.net.try_recv() {
                Ok(Some((ch, m))) => {
                    self.last_received = Instant::now();
                    match self.arrive(ch, m) {
                        Ok(None) => {}
                        Ok(r) => return r,
                        Err(e) => self.disconnect(generic(e.0)),
                    }
                }
                Ok(None) => return None,
                Err(reason) => {
                    let reason = self.pending_disconnect().unwrap_or_else(|| close_reason(reason));
                    self.close_with(reason);
                }
            }
        }
    }

    /// 刚到的一条消息。可靠的按通道存下，由 `next_held` 决定什么时候交出去；不可靠的当场返回。
    fn arrive(&mut self, ch: Channel, m: Message) -> Result<Option<Received>, CodecError> {
        let playing = self.playing();
        let Channel::Reliable(n) = ch else {
            // 不在游戏阶段，或者是上一次进游戏时发的：丢掉
            return match (&self.inbound, parse(&m, Lane::Unreliable)?) {
                (Some(info), Parsed::Packet { index, epoch, body }) if playing && epoch == self.epoch => {
                    body.decode(info, index).map(Some)
                }
                _ => Ok(None),
            };
        };
        let index = n as usize;
        if index >= RELIABLE {
            return Err(CodecError(format!("收到 {index} 号通道的消息，这条通道没有用途")));
        }
        if index != CONTROL && !playing && !self.expect_play {
            return Err(CodecError(format!("不在游戏阶段却收到 {index} 号通道的消息")));
        }
        self.held_bytes += size(&m);
        if self.held_bytes > self.handle.0.options.max_held {
            return Err(CodecError::new("等待阶段切换时收到的消息太多"));
        }
        self.held[index].push_back(m);
        Ok(None)
    }

    /// 成包拆成各个子包。
    pub(crate) fn unbundle(&self, r: Received) -> Vec<Received> {
        match &self.inbound {
            Some(info) => info.unbundle(r),
            None => vec![r],
        }
    }

    fn playing(&self) -> bool {
        self.inbound_protocol() == Some(ConnectionProtocol::Play)
    }

    /// 存着的消息里下一个可以交出去的。
    fn next_held(&mut self) -> Result<Option<Received>, CodecError> {
        let mut ch = 0;
        while ch < RELIABLE {
            let Some(info) = self.inbound.clone() else { return Ok(None) };
            let playing = info.id() == ConnectionProtocol::Play;
            let Some(m) = self.held[ch].front().filter(|_| ch == CONTROL || playing && !self.marked[ch]) else {
                ch += 1;
                continue;
            };
            let lane = if ch == CONTROL { Lane::Control(info.id()) } else { Lane::Plain };
            let (index, spec) = match parse(m, lane)? {
                Parsed::Void => {
                    self.pop(ch);
                    continue;
                }
                Parsed::Marker if ch == CONTROL => return Err(CodecError::new("控制通道上不该有栅栏标记")),
                Parsed::Marker => {
                    self.pop(ch);
                    self.marked[ch] = true;
                    // 控制通道上的栅栏包可能就在等它
                    ch = CONTROL;
                    continue;
                }
                Parsed::Packet { index, .. } => (index, info.spec(index)),
            };
            let fence = playing && spec.is_some_and(|s| s.fence);
            if fence && self.marked[CONTROL + 1..].contains(&false) {
                ch += 1;
                continue;
            }
            let m = self.pop(ch).expect("上面看过");
            let Parsed::Packet { body, .. } = parse(&m, lane)? else { unreachable!("上面看过") };
            let r = body.decode(&info, index)?;
            if fence {
                self.marked = [false; RELIABLE];
            }
            if spec.is_some_and(|s| s.terminal) {
                self.inbound = None;
            }
            return Ok(Some(r));
        }
        Ok(None)
    }

    fn pop(&mut self, ch: usize) -> Option<Message> {
        let m = self.held[ch].pop_front()?;
        self.held_bytes -= size(&m);
        Some(m)
    }

    /// 传输层已经关了：对端给的原因可能还排在一个等不到的栅栏后面。
    fn pending_disconnect(&self) -> Option<Component> {
        let info = self.inbound.as_ref()?;
        self.held[CONTROL].iter().find_map(|m| match parse(m, Lane::Control(info.id())) {
            Ok(Parsed::Packet { index, body, .. }) => {
                body.decode(info, index).ok()?.get::<Disconnect>().map(|d| d.reason.clone())
            }
            _ => None,
        })
    }
}

/// 存着的一条消息算多少字节。每条另加一点，免得大量极小的消息占的内存远超过上限。
fn size(m: &Message) -> usize {
    const OVERHEAD: usize = 64;
    OVERHEAD
        + match m {
            Message::Bytes(b) => b.len(),
            Message::Packet(p) => p.size_hint(),
        }
}

/// 这条消息的包号前面有什么。
#[derive(Clone, Copy)]
enum Lane {
    Control(ConnectionProtocol),
    Plain,
    Unreliable,
}

enum Parsed<'a> {
    Void,
    Marker,
    Packet { index: usize, epoch: u8, body: Body<'a> },
}

enum Body<'a> {
    Bytes(&'a [u8]),
    Object(&'a AnyPacket),
}

impl Body<'_> {
    fn decode(self, info: &ProtocolInfo, index: usize) -> Result<Received, CodecError> {
        match self {
            Body::Bytes(b) => info.decode_body(index, b),
            Body::Object(p) => info.accept(index, p.clone()),
        }
    }
}

fn parse(m: &Message, lane: Lane) -> Result<Parsed<'_>, CodecError> {
    let wrong_phase = |p: ConnectionProtocol| CodecError(format!("收到不属于 {} 阶段的包", p.id()));
    match m {
        Message::Packet(p) => match (&**p as &dyn Any).downcast_ref::<Frame>() {
            Some(Frame::Marker) => Ok(Parsed::Marker),
            Some(Frame::Packet { info, index, packet, header, .. }) => {
                let expected = if let Lane::Control(p) = lane { p } else { ConnectionProtocol::Play };
                if info.id() != expected {
                    return Err(wrong_phase(expected));
                }
                let epoch = if let Header::Unreliable(e) = header { *e } else { 0 };
                Ok(Parsed::Packet { index: *index, epoch, body: Body::Object(packet) })
            }
            None => Err(CodecError::new("收到不认识的对象")),
        },
        Message::Bytes(b) => {
            let mut r = ByteReader::new(b);
            let mut epoch = 0;
            match lane {
                Lane::Control(p) if r.read_byte()? != p as u8 => return Err(wrong_phase(p)),
                Lane::Control(_) | Lane::Plain => {}
                Lane::Unreliable => epoch = r.read_byte()?,
            }
            match r.read_var_int()? {
                0 => match r.read_byte()? {
                    0 => Ok(Parsed::Void),
                    1 => Ok(Parsed::Marker),
                    n => Err(CodecError(format!("不认识的框架消息 {n}"))),
                },
                n if n < 0 => Err(CodecError(format!("Received unknown packet id {}", n as i64 - 1))),
                n => {
                    let body = Body::Bytes(r.read_bytes(r.remaining())?);
                    Ok(Parsed::Packet { index: n as usize - 1, epoch, body })
                }
            }
        }
    }
}

/// 关闭文字里翻译键的开头，和各个参数的分隔。
const KEY_MARK: char = '\u{1}';

/// 关传输时带的文字。正在切换阶段时断开包发不出去，对端只看得到它，所以翻译键要认得出来。
fn close_text(reason: &Component) -> String {
    match reason {
        Component::Translatable { key, args } => {
            args.iter().fold(format!("{KEY_MARK}{key}"), |s, a| format!("{s}{KEY_MARK}{}", a.to_string().replace(KEY_MARK, "")))
        }
        other => other.to_string(),
    }
}

fn parse_close_text(s: String) -> Component {
    let Some(rest) = s.strip_prefix(KEY_MARK) else { return Component::Literal(s) };
    let mut parts = rest.split(KEY_MARK).map(str::to_owned);
    let key = parts.next().unwrap_or_default().into();
    Component::Translatable { key, args: parts.map(Component::Literal).collect() }
}

/// 传输层报的原因对到原版的说法。
fn close_reason(r: CloseReason) -> Component {
    match r {
        CloseReason::TimedOut => Component::translatable("disconnect.timeout"),
        CloseReason::Remote(s) | CloseReason::Local(s) if !s.is_empty() => parse_close_text(s),
        CloseReason::Protocol(s) => generic(s),
        _ => Component::translatable("disconnect.endOfStream"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::of;
    use crate::info::{PacketSpec, ProtocolInfoBuilder};
    use net::Packet as _;

    /// 切换阶段时断开包发不出去，只有关闭文字；翻译键和参数要留得住。
    #[test]
    fn close_text_keeps_the_key() {
        let whole = [
            Component::translatable("multiplayer.disconnect.server_shutdown"),
            Component::translatable_with("disconnect.genericReason", ["坏了", ""]),
            Component::literal("踢了你"),
        ];
        for c in whole {
            assert_eq!(close_reason(CloseReason::Remote(close_text(&c))), c);
        }
        let nested = Component::translatable_with("a", [Component::translatable("b")]);
        assert_eq!(parse_close_text(close_text(&nested)), Component::translatable_with("a", ["b"]));
    }

    struct Broken;

    fn frame(spec: PacketSpec, header: Header, fault: &Arc<Fault>) -> Frame {
        let codec = of(|_, _: &Broken| Err(CodecError::new("坏的")), |_| Ok(Broken));
        let info = ProtocolInfoBuilder::new(ConnectionProtocol::Play, PacketFlow::Clientbound)
            .add_packet("rmc_test:broken", codec, spec)
            .build()
            .unwrap()
            .bind(None);
        Frame::Packet { info, index: 0, packet: Arc::new(Broken), header, max: 100, fault: fault.clone() }
    }

    /// 编码失败时发出去的空消息，对端在哪种通道上都要认得，不能当成坏数据。
    #[test]
    fn failed_encode_is_a_void_message_in_every_lane() {
        let cases = [
            (PacketChannel::Control, Header::Control, Lane::Control(ConnectionProtocol::Play)),
            (PacketChannel::Chat, Header::Plain, Lane::Plain),
            (PacketChannel::Unreliable, Header::Unreliable(3), Lane::Unreliable),
        ];
        for (channel, header, lane) in cases {
            for skippable in [false, true] {
                let fault = Arc::default();
                let spec = PacketSpec::on(channel);
                let mut out = Vec::new();
                frame(if skippable { spec.skippable() } else { spec }, header, &fault).encode(&mut out);
                assert!(matches!(parse(&Message::Bytes(out.into()), lane), Ok(Parsed::Void)), "{channel:?}");
                assert_eq!(fault.take().is_none(), skippable, "{channel:?}");
            }
        }
    }

    #[test]
    fn truncated_headers_are_errors() {
        for lane in [Lane::Control(ConnectionProtocol::Play), Lane::Plain, Lane::Unreliable] {
            assert!(parse(&Message::Bytes(Vec::new().into()), lane).is_err());
        }
        assert!(parse(&Message::Bytes(vec![0, 9].into()), Lane::Plain).is_err());
    }
}
