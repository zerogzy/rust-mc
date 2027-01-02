//! 模组消息的登记（openspec 变更 mod-payloads），照 NeoForge `RegisterPayloadHandlersEvent`、`PayloadRegistrar`：
//!
//! ```ignore
//! use modapi::payload::{RegisterPayloads, byte_buf_codecs::VAR_INT};
//! let r = r.payloads("1");                                  // 版本，两端要一样
//! let ping = r.play_to_server("ping", VAR_INT, |n, who, ctx| { … });
//! let extra = r.optional().play_to_client("extra", VAR_INT, |n| { … });
//! ping.send_to_server(7);                                   // 客户端
//! extra.send_to_all_players(7);                             // 服务端
//! ```
//!
//! 单进程里不编码；联机时用 `custom_payload` 包送。处理器在游戏线程上调。

use protocol::{ByteReader, FriendlyByteBuf};
use sim::hooks::{Actor, Ctx, Payload, PayloadFlow, PayloadType, PayloadValue, Registrar};
use std::any::Any;
use std::sync::Arc;
use world::Identifier;

pub use protocol::codec::{StreamCodec, byte_buf_codecs, of, unit};
pub use protocol::{CodecError, ByteReader as Reader, FriendlyByteBuf as Writer};

/// 能在消息里送的内容。
pub trait Content: Any + Clone + Send + Sync {}
impl<T: Any + Clone + Send + Sync> Content for T {}

pub trait RegisterPayloads<'e> {
    /// 照 `RegisterPayloadHandlersEvent.registrar`。`version` 不能是空的。
    fn payloads<'r>(&'r mut self, version: &str) -> PayloadRegistrar<'r, 'e>;
}

impl<'e> RegisterPayloads<'e> for Registrar<'e> {
    fn payloads<'r>(&'r mut self, version: &str) -> PayloadRegistrar<'r, 'e> {
        PayloadRegistrar { r: self, version: version.trim().to_owned(), optional: false, at_once: false, split: false, supersedes: None }
    }
}

/// 照 `PayloadRegistrar`：默认是必需的。
pub struct PayloadRegistrar<'r, 'e> {
    r: &'r mut Registrar<'e>,
    version: String,
    optional: bool,
    at_once: bool,
    split: bool,
    supersedes: Option<fn(&PayloadValue, &PayloadValue) -> bool>,
}

/// 处理器什么时候调（照 NeoForge `HandlerThread`）。引擎里都在游戏线程上，差别只是等不等。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandlerThread {
    /// 下一个世界刻（默认）。
    Main,
    /// 收到就调。
    Network,
}

type OnServer<T> = Box<dyn Fn(T, &Actor, &mut Ctx) + Send + Sync>;
type OnClient<T> = Box<dyn Fn(T) + Send + Sync>;

impl<'r, 'e> PayloadRegistrar<'r, 'e> {
    /// 后面登记的大型客户端消息按 NeoForge 的 GenericPacketSplitter 分片。
    pub fn split(mut self) -> Self {
        self.split = true;
        self
    }

    /// 可分片的完整快照积压时，判断相邻的两条中是否只发后一条。
    pub fn supersedes(mut self, f: fn(&PayloadValue, &PayloadValue) -> bool) -> Self {
        self.supersedes = Some(f);
        self
    }

    /// 后面登记的换一个版本。
    pub fn versioned(self, version: &str) -> Self {
        Self { version: version.trim().to_owned(), ..self }
    }

    /// 后面登记的，对端没有也能连。
    pub fn optional(self) -> Self {
        Self { optional: true, ..self }
    }

    /// 照 `PayloadRegistrar.executesOn`：后面登记的什么时候处理。单人时 `Network` 的在发出的那一帧里就处理完、送回来。
    pub fn executes_on(self, thread: HandlerThread) -> Self {
        Self { at_once: thread == HandlerThread::Network, ..self }
    }

    /// 客户端发给服务端：`handler(内容, 发消息的玩家, 上下文)`。
    pub fn play_to_server<C>(&mut self, path: &str, codec: C, handler: impl for<'a, 'b> Fn(C::Value, &Actor<'a>, &mut Ctx<'b>) + Send + Sync + 'static) -> Payload<C::Value>
    where
        C: StreamCodec<Value: Content>,
    {
        self.add(path, codec, PayloadFlow::ToServer, Some(Box::new(handler)), None)
    }

    /// 服务端发给客户端：`handler(内容)`，在客户端调。
    pub fn play_to_client<C>(&mut self, path: &str, codec: C, handler: impl Fn(C::Value) + Send + Sync + 'static) -> Payload<C::Value>
    where
        C: StreamCodec<Value: Content>,
    {
        self.add(path, codec, PayloadFlow::ToClient, None, Some(Box::new(handler)))
    }

    /// 两个方向都能发，各给一个处理器。
    pub fn play_bidirectional<C>(
        &mut self,
        path: &str,
        codec: C,
        on_server: impl for<'a, 'b> Fn(C::Value, &Actor<'a>, &mut Ctx<'b>) + Send + Sync + 'static,
        on_client: impl Fn(C::Value) + Send + Sync + 'static,
    ) -> Payload<C::Value>
    where
        C: StreamCodec<Value: Content>,
    {
        self.add(path, codec, PayloadFlow::Both, Some(Box::new(on_server)), Some(Box::new(on_client)))
    }

    fn add<C>(&mut self, path: &str, codec: C, flow: PayloadFlow, on_server: Option<OnServer<C::Value>>, on_client: Option<OnClient<C::Value>>) -> Payload<C::Value>
    where
        C: StreamCodec<Value: Content>,
    {
        let codec = Arc::new(codec);
        let back = codec.clone();
        let t = PayloadType {
            name: Identifier::AIR,
            version: self.version.clone(),
            optional: self.optional,
            flow,
            at_once: self.at_once,
            split: self.split && flow == PayloadFlow::ToClient,
            supersedes: self.supersedes,
            encode: Arc::new(move |v| {
                let v = v.downcast_ref::<C::Value>().ok_or("内容的类型和登记的不一样")?;
                let mut out = FriendlyByteBuf::new();
                codec.encode(&mut out, v).map_err(|e| e.0)?;
                Ok(out.into_vec())
            }),
            decode: Arc::new(move |data| {
                let mut input = ByteReader::new(data);
                let v = back.decode(&mut input).map_err(|e| e.0)?;
                match input.remaining() {
                    0 => Ok(Arc::new(v) as PayloadValue),
                    n => Err(format!("多出 {n} 字节")),
                }
            }),
            on_server: on_server.map(|h| Box::new(move |v: &PayloadValue, who: &Actor, ctx: &mut Ctx| if let Some(v) = v.downcast_ref::<C::Value>() { h(v.clone(), who, ctx) }) as _),
            on_client: on_client.map(|h| Box::new(move |v: &PayloadValue| if let Some(v) = v.downcast_ref::<C::Value>() { h(v.clone()) }) as _),
        };
        self.r.payload_type(path, t)
    }
}
