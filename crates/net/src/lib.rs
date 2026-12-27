//! 联机的传输层：连接、通道、消息。上层只看到 [`Connection`]，走内存、QUIC 还是 WebSocket 由地址决定。
//!
//! - 单人：[`Listener::memory`] 加 [`Listener::connect_local`]，同进程直接递消息，不起后台线程。
//! - 联机：[`Net`] 持有后台线程，[`Net::listen`] 开服务端，[`Net::connect`] 连服务端。
//!
//! 除了名字里带 `timeout`、`wait` 的，所有函数都不等网络，可以在游戏线程上调。
//!
//! 上层要守的两条：
//! - 每条用到的可靠通道都要一直读。QUIC 上不读的通道只堵自己；WebSocket 只有一条 TCP，会堵住整条连接。
//! - 不可靠通道的消息可能丢、可能乱序，一条最多 [`MAX_UNRELIABLE`] 字节。
//!
//! 换一种协议：实现 `wire.rs` 的 `Wire`，再在 `addr.rs`、`runtime.rs`、`listener.rs` 里各接一处。

mod addr;
mod cert;
mod config;
mod conn;
mod frame;
mod handshake;
mod limit;
mod link;
mod listener;
mod memory;
mod message;
pub mod netsim;
mod ping;
mod queue;
mod quic;
mod runtime;
mod secure;
mod wire;
mod ws;

pub use addr::{Address, AddressError, Scheme};
pub use bytes::Bytes;
pub use cert::{CertError, FilePins, Fingerprint, Identity, MemoryPins, PinStore, ServerAuth, fingerprint};
pub use config::{ClientConfig, Congestion, HandshakeCheck, IpRange, Limits, NetConfig, QuicBind, ServerConfig, WsBind};
pub use conn::{CloseReason, ConnInfo, ConnectError, Connection, RejectCode, SendError, Stats, TransportKind};
pub use frame::packed_len;
pub use listener::Listener;
pub use message::{Channel, Message, Packet};
pub use runtime::{Net, Pending, Target};

/// 可靠通道的条数，通道号是 `0..RELIABLE_CHANNELS`。
pub const RELIABLE_CHANNELS: u8 = 16;
/// 不可靠通道单条消息的上限（字节），三种实现一样。
pub const MAX_UNRELIABLE: usize = 1024;
/// 传输层的版本号，两端必须相同。线路格式变了就加一。
pub const TRANSPORT_VERSION: u16 = 3;
/// 握手时上层数据的上限（字节）。
pub const MAX_HANDSHAKE_PAYLOAD: usize = 64 * 1024;
