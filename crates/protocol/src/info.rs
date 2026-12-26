//! 阶段、方向和包表，照 `net/minecraft/network/protocol`（`ProtocolInfo`、`ProtocolInfoBuilder`、`IdDispatchCodec`）。

use std::any::{Any, TypeId};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
use crate::codec::StreamCodec;
use crate::registry::RegistryAccess;

/// 一个成包最多几个子包，照 `BundlerInfo.BUNDLE_SIZE_LIMIT`。
pub const BUNDLE_SIZE_LIMIT: usize = 4096;

/// 连接的阶段。原版另有握手和状态查询：握手由传输层做，状态查询不做。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectionProtocol {
    Login,
    Configuration,
    Play,
}

impl ConnectionProtocol {
    pub fn id(self) -> &'static str {
        match self {
            ConnectionProtocol::Login => "login",
            ConnectionProtocol::Configuration => "configuration",
            ConnectionProtocol::Play => "play",
        }
    }
}

/// 包往哪边走。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PacketFlow {
    Serverbound,
    Clientbound,
}

impl PacketFlow {
    pub fn id(self) -> &'static str {
        match self {
            PacketFlow::Serverbound => "serverbound",
            PacketFlow::Clientbound => "clientbound",
        }
    }

    pub fn opposite(self) -> PacketFlow {
        match self {
            PacketFlow::Serverbound => PacketFlow::Clientbound,
            PacketFlow::Clientbound => PacketFlow::Serverbound,
        }
    }
}

/// 一种包的名字，显示成 `clientbound/minecraft:keep_alive`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PacketType {
    pub flow: PacketFlow,
    /// `命名空间:路径`。
    pub id: &'static str,
}

impl fmt::Display for PacketType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.flow.id(), self.id)
    }
}

/// 包走哪条通道（design.md D3）。登录和配置阶段只能用 `Control`。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PacketChannel {
    /// 阶段切换、保活、断开、进世界、换维度。
    Control = 0,
    /// 区块、光照、方块改动。
    Chunk = 1,
    /// 实体；超过不可靠通道单条上限的移动包也走这里。
    Entity = 2,
    /// 玩家动作、背包、容器。
    PlayerAction = 3,
    /// 聊天、命令、玩家列表。
    Chat = 4,
    /// 声音、粒子、时间、天气。
    World = 5,
    /// 模组消息。
    Payload = 6,
    /// 移动、朝向：可丢、可乱序。
    Unreliable = 7,
}

impl PacketChannel {
    /// 用到几条可靠通道。
    pub(crate) const RELIABLE: usize = 7;
}

/// 一种包怎么发。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PacketSpec {
    pub channel: PacketChannel,
    /// 发完这个方向就离开当前阶段，照 `Packet.isTerminal`。终结包都是栅栏包。
    pub terminal: bool,
    /// 前后的消息都不越过它，不管走哪条通道（design.md D3）。只能走 `Control`。
    pub fence: bool,
    /// 编码失败时只丢这一个包，照 `Packet.isSkippable`。
    pub skippable: bool,
    /// 值得压缩。现在传输层按大小自己决定，这里只是记下来。
    pub compress: bool,
    /// 内容自己已经压过，传输层不再压。同一份数据发给很多人时，由那种包压一次。
    pub precompressed: bool,
}

impl PacketSpec {
    pub const fn on(channel: PacketChannel) -> PacketSpec {
        PacketSpec { channel, terminal: false, fence: false, skippable: false, compress: false, precompressed: false }
    }

    pub const fn terminal(mut self) -> PacketSpec {
        self.terminal = true;
        self.fence = true;
        self
    }

    pub const fn fence(mut self) -> PacketSpec {
        self.fence = true;
        self
    }

    pub const fn skippable(mut self) -> PacketSpec {
        self.skippable = true;
        self
    }

    pub const fn compress(mut self) -> PacketSpec {
        self.compress = true;
        self
    }

    pub const fn precompressed(mut self) -> PacketSpec {
        self.precompressed = true;
        self
    }
}

/// 任意一种包。用 `Arc` 是为了同一个包发给很多人不用复制，内存通道递的也是它。
pub type AnyPacket = Arc<dyn Any + Send + Sync>;

/// 几个包一次送到，照 `BundlePacket`。子包必须都登记在同一条通道，不能有栅栏包和另一个成包。
#[derive(Default)]
pub struct BundlePacket(pub Vec<AnyPacket>);

impl BundlePacket {
    pub fn new() -> BundlePacket {
        BundlePacket::default()
    }

    pub fn with(mut self, packet: impl Any + Send + Sync) -> BundlePacket {
        self.0.push(Arc::new(packet));
        self
    }
}

/// 收到的一个包。
#[derive(Clone)]
pub struct Received {
    pub packet_type: PacketType,
    pub packet: AnyPacket,
}

impl Received {
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.packet.downcast_ref()
    }

    pub fn is<T: Any>(&self) -> bool {
        self.packet.is::<T>()
    }
}

impl fmt::Debug for Received {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Received({})", self.packet_type)
    }
}

/// 包表建不起来。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolError(pub String);

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProtocolError {}

type Encode = Box<dyn Fn(&mut FriendlyByteBuf, &dyn Any) -> Result<(), CodecError> + Send + Sync>;
type Decode = Box<dyn Fn(&mut ByteReader) -> Result<AnyPacket, CodecError> + Send + Sync>;

struct Entry {
    ty: PacketType,
    rust: TypeId,
    spec: PacketSpec,
    encode: Encode,
    decode: Decode,
    size: Box<dyn Fn(&dyn Any) -> usize + Send + Sync>,
}

/// 照 `ProtocolInfoBuilder`。包号按加入的顺序从 0 分配。
pub struct ProtocolInfoBuilder {
    protocol: ConnectionProtocol,
    flow: PacketFlow,
    entries: Vec<Entry>,
    bundle: Option<usize>,
}

impl ProtocolInfoBuilder {
    pub fn new(protocol: ConnectionProtocol, flow: PacketFlow) -> ProtocolInfoBuilder {
        ProtocolInfoBuilder { protocol, flow, entries: Vec::new(), bundle: None }
    }

    pub fn flow(&self) -> PacketFlow {
        self.flow
    }

    /// 加一种包。`C::Value` 是包的类型，发送时按类型找到它。
    pub fn add_packet<C>(self, id: &'static str, codec: C, spec: PacketSpec) -> ProtocolInfoBuilder
    where
        C: StreamCodec<Value: Send + Sync + 'static>,
    {
        self.add_packet_sized(id, codec, spec, |_| 64)
    }

    /// 同上，另给出编码后大约多少字节。大包要给，背压靠它算。
    pub fn add_packet_sized<C>(
        mut self,
        id: &'static str,
        codec: C,
        spec: PacketSpec,
        size: impl Fn(&C::Value) -> usize + Send + Sync + 'static,
    ) -> ProtocolInfoBuilder
    where
        C: StreamCodec<Value: Send + Sync + 'static>,
    {
        let codec = Arc::new(codec);
        let decoder = codec.clone();
        self.entries.push(Entry {
            ty: PacketType { flow: self.flow, id },
            rust: TypeId::of::<C::Value>(),
            spec,
            encode: Box::new(move |out, p| codec.encode(out, p.downcast_ref().expect("按类型找到的编码"))),
            decode: Box::new(move |input| Ok(Arc::new(decoder.decode(input)?))),
            size: Box::new(move |p| p.downcast_ref().map_or(64, &size)),
        });
        self
    }

    /// 让这张表能发 [`BundlePacket`]，照 `withBundlePacket`。
    pub fn with_bundle_packet(mut self, id: &'static str) -> ProtocolInfoBuilder {
        self.bundle = Some(self.entries.len());
        self.entries.push(Entry {
            ty: PacketType { flow: self.flow, id },
            rust: TypeId::of::<BundlePacket>(),
            // 通道由子包决定
            spec: PacketSpec::on(PacketChannel::Control),
            encode: Box::new(|_, _| Err(CodecError::new("成包由包表编码"))),
            decode: Box::new(|_| Err(CodecError::new("成包由包表解码"))),
            size: Box::new(|_| 64),
        });
        self
    }

    pub fn build(self) -> Result<UnboundProtocol, ProtocolError> {
        let mut ids = HashSet::new();
        let mut by_type = HashMap::new();
        for (i, e) in self.entries.iter().enumerate() {
            let ty = e.ty;
            if !ids.insert(ty.id) {
                return Err(ProtocolError(format!("Duplicate registration for type {ty}")));
            }
            if let Some(other) = by_type.insert(e.rust, i) {
                return Err(ProtocolError(format!("{ty} 和 {} 用了同一个 Rust 类型", self.entries[other].ty)));
            }
            if !ty.id.contains(':') || world::id::Identifier::parse(ty.id).is_err() {
                return Err(ProtocolError(format!("{ty} 的名字不是 `命名空间:路径`")));
            }
            let control = e.spec.channel == PacketChannel::Control;
            if e.spec.fence && !control {
                return Err(ProtocolError(format!("{ty} 是栅栏包，只能走控制通道")));
            }
            if self.protocol != ConnectionProtocol::Play && !control {
                return Err(ProtocolError(format!("{ty}：{} 阶段只能走控制通道", self.protocol.id())));
            }
        }
        Ok(UnboundProtocol(Arc::new(Table {
            protocol: self.protocol,
            flow: self.flow,
            entries: self.entries,
            by_type,
            bundle: self.bundle,
        })))
    }
}

struct Table {
    protocol: ConnectionProtocol,
    flow: PacketFlow,
    entries: Vec<Entry>,
    by_type: HashMap<TypeId, usize>,
    bundle: Option<usize>,
}

/// 还没带上注册表的包表，照 `UnboundProtocol`。
#[derive(Clone)]
pub struct UnboundProtocol(Arc<Table>);

impl UnboundProtocol {
    /// 照 `UnboundProtocol.bind`：游戏阶段的编码要用注册表的编号。
    pub fn bind(&self, registries: Option<Arc<RegistryAccess>>) -> Arc<ProtocolInfo> {
        Arc::new(ProtocolInfo { table: self.0.clone(), registries })
    }
}

/// 一个阶段一个方向的包表，照 `ProtocolInfo`。
pub struct ProtocolInfo {
    table: Arc<Table>,
    registries: Option<Arc<RegistryAccess>>,
}

/// 查好的一个包：第几种、怎么发。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Prepared {
    pub index: usize,
    pub spec: PacketSpec,
}

impl ProtocolInfo {
    pub fn id(&self) -> ConnectionProtocol {
        self.table.protocol
    }

    pub fn flow(&self) -> PacketFlow {
        self.table.flow
    }

    /// 全部包：包号、名字、怎么发。照 `ProtocolInfo.Details.listPackets`。
    pub fn list_packets(&self) -> impl Iterator<Item = (usize, PacketType, PacketSpec)> + '_ {
        self.table.entries.iter().enumerate().map(|(i, e)| (i, e.ty, e.spec))
    }

    /// 编成 `VarInt(包号) + 内容`。
    pub fn encode(&self, packet: &(dyn Any + Send + Sync)) -> Result<Vec<u8>, CodecError> {
        let p = self.prepare(packet).map_err(CodecError)?;
        let mut out = FriendlyByteBuf::with(Vec::new(), self.registries.clone());
        out.write_var_int(p.index as i32);
        self.encode_body(p.index, packet, &mut out)?;
        Ok(out.into_vec())
    }

    /// `encode` 的反过来。整段都要用完。
    pub fn decode(&self, data: &[u8]) -> Result<Received, CodecError> {
        let mut input = ByteReader::new(data);
        let index = input.read_var_int()?;
        let index = usize::try_from(index).map_err(|_| unknown_id(index as i64))?;
        self.decode_body(index, input.read_bytes(input.remaining())?)
    }

    pub(crate) fn registries(&self) -> Option<&Arc<RegistryAccess>> {
        self.registries.as_ref()
    }

    pub(crate) fn packet_type(&self, index: usize) -> Option<PacketType> {
        self.table.entries.get(index).map(|e| e.ty)
    }

    pub(crate) fn spec(&self, index: usize) -> Option<PacketSpec> {
        self.table.entries.get(index).map(|e| e.spec)
    }

    pub(crate) fn has_bundle(&self) -> bool {
        self.table.bundle.is_some()
    }

    /// 找到这个包，成包顺便查合不合规。
    pub(crate) fn prepare(&self, packet: &(dyn Any + Send + Sync)) -> Result<Prepared, String> {
        let index = self.index_of(packet)?;
        let mut spec = self.table.entries[index].spec;
        if self.table.bundle == Some(index) {
            let subs = &packet.downcast_ref::<BundlePacket>().expect("按类型找到的").0;
            if subs.is_empty() || subs.len() > BUNDLE_SIZE_LIMIT {
                return Err(format!("成包里有 {} 个包，要 1 到 {BUNDLE_SIZE_LIMIT} 个", subs.len()));
            }
            let mut channel = None;
            for s in subs {
                let i = self.index_of(&**s)?;
                let e = &self.table.entries[i];
                if e.spec.fence || self.table.bundle == Some(i) {
                    return Err(format!("成包里不能有 {}", e.ty));
                }
                if *channel.get_or_insert(e.spec.channel) != e.spec.channel {
                    return Err(format!("成包里的包不在同一条通道：{}", e.ty));
                }
            }
            spec = PacketSpec::on(channel.expect("至少一个子包"));
        }
        Ok(Prepared { index, spec })
    }

    fn index_of(&self, packet: &(dyn Any + Send + Sync)) -> Result<usize, String> {
        let t = &self.table;
        let id = (packet as &dyn Any).type_id();
        t.by_type.get(&id).copied().ok_or_else(|| format!("{} 阶段的 {} 包表里没有这种包", t.protocol.id(), t.flow.id()))
    }

    pub(crate) fn size_hint(&self, index: usize, packet: &(dyn Any + Send + Sync)) -> usize {
        match packet.downcast_ref::<BundlePacket>() {
            Some(b) => {
                b.0.iter().map(|s| self.index_of(&**s).map_or(64, |i| (self.table.entries[i].size)(&**s))).sum()
            }
            None => (self.table.entries[index].size)(packet),
        }
    }

    /// 只写内容，不写包号。错误里带包名。
    pub(crate) fn encode_body(
        &self,
        index: usize,
        packet: &(dyn Any + Send + Sync),
        out: &mut FriendlyByteBuf,
    ) -> Result<(), CodecError> {
        let e = &self.table.entries[index];
        if self.table.bundle != Some(index) {
            return (e.encode)(out, packet).map_err(|err| CodecError(format!("Failed to encode packet '{}': {err}", e.ty)));
        }
        let subs = &packet.downcast_ref::<BundlePacket>().expect("按类型找到的").0;
        out.write_count(subs.len())?;
        for s in subs {
            let i = self.index_of(&**s).map_err(CodecError)?;
            out.write_var_int(i as i32);
            let mut body = FriendlyByteBuf::with(Vec::new(), self.registries.clone());
            self.encode_body(i, &**s, &mut body)?;
            out.write_byte_array(body.as_slice())?;
        }
        Ok(())
    }

    pub(crate) fn decode_body(&self, index: usize, body: &[u8]) -> Result<Received, CodecError> {
        let e = self.table.entries.get(index).ok_or_else(|| unknown_id(index as i64))?;
        let fail = |err: CodecError| CodecError(format!("Failed to decode packet '{}': {err}", e.ty));
        // 服务端读客户端发来的东西时不登记新名字
        let mut input = ByteReader::with(body, self.registries.as_ref(), self.table.flow == PacketFlow::Clientbound);
        let packet: AnyPacket = if self.table.bundle == Some(index) {
            let n = input.read_count_max(BUNDLE_SIZE_LIMIT).map_err(fail)?;
            let mut subs = Vec::with_capacity(n);
            for _ in 0..n {
                let i = input.read_var_int().map_err(fail)? as usize;
                let sub = input.read_byte_array().map_err(fail)?;
                if self.spec(i).is_some_and(|s| s.fence) || self.table.bundle == Some(i) {
                    return Err(fail(CodecError::new("成包里有不该有的包")));
                }
                subs.push(self.decode_body(i, sub)?.packet);
            }
            Arc::new(BundlePacket(subs))
        } else {
            (e.decode)(&mut input).map_err(fail)?
        };
        if input.remaining() > 0 {
            return Err(fail(CodecError(format!("多出 {} 字节", input.remaining()))));
        }
        Ok(Received { packet_type: e.ty, packet })
    }

    /// 内存通道递来的对象：确认类型和自己的包表一致。
    pub(crate) fn accept(&self, index: usize, packet: AnyPacket) -> Result<Received, CodecError> {
        match self.table.entries.get(index) {
            Some(e) if e.rust == (*packet).type_id() => Ok(Received { packet_type: e.ty, packet }),
            _ => Err(CodecError(format!("两端的包表不一样：包号 {index}"))),
        }
    }

    /// 把成包拆成各个子包；不是成包就只有它自己。
    pub(crate) fn unbundle(&self, r: Received) -> Vec<Received> {
        match r.packet.downcast_ref::<BundlePacket>() {
            None => vec![r],
            Some(b) => {
                let one = |p: &AnyPacket| {
                    let ty = self.table.entries[self.index_of(&**p).expect("发送或解码时查过")].ty;
                    Received { packet_type: ty, packet: p.clone() }
                };
                b.0.iter().map(one).collect()
            }
        }
    }
}

fn unknown_id(id: i64) -> CodecError {
    CodecError(format!("Received unknown packet id {id}"))
}
