//! 游戏协议的框架：阶段、包表、登录、配置、模组消息。照原版 26.3 的 `net.minecraft.network` 和 NeoForge 的
//! `neoforge.network`，线上格式是自己的（openspec 变更 net-protocol，design.md）。
//!
//! - 服务端：[`ServerConnectionListener`]，每刻调 `tick` 和 `process`。
//! - 客户端：[`ClientConnection`]，同样两个函数。
//! - 游戏阶段的包由调用方登记进 [`Protocols`]，模组消息登记进 [`NetworkRegistry`]。
//!
//! 传输（内存、QUIC、WebSocket）由 `net` 管，这里不区分，只有内存通道不编码。

mod auth;
pub mod buf;
mod client;
pub mod codec;
mod component;
mod connection;
pub mod content;
mod distributor;
pub mod game;
mod info;
mod negotiation;
pub mod packets;
mod payload;
mod queue;
mod registry;
mod server;
pub mod status;
mod task;
mod uuid;

/// 内容照哪个版本的原版，服务器列表里显示它。
pub const GAME_VERSION: &str = "26.3";
/// 协议的版本，包或者编码改得两边对不上时加一。
pub const PROTOCOL_VERSION: i32 = 25;
/// 传输层握手时比的版本（`net::ServerConfig::game_version`）：两端要一样才连得上。
pub const HANDSHAKE_VERSION: &str = "26.3/25";
/// 客户端是别的服务器用 `transfer` 转过来的，照 `ClientIntent.TRANSFER`：握手时自带的数据（`net::ClientConfig::payload`）写它，
/// 平常是空的。
pub const TRANSFER_INTENT: &[u8] = b"transfer";

pub use auth::{SessionJoiner, SessionVerifier, Unavailable};
pub use buf::{ByteReader, CodecError, FriendlyByteBuf};
pub use client::{ClientConnection, ClientEvent, ClientHooks, ClientOptions};
pub use codec::StreamCodec;
pub use component::{Component, MAX_DEPTH, Style};
pub use connection::{Connection, ConnectionHandle, ConnectionOptions, SendError};
pub use distributor::{PacketDistributor, PlayerRef, PlayerSource, Skipped};
pub use info::{
    AnyPacket, BUNDLE_SIZE_LIMIT, BundlePacket, ConnectionProtocol, PacketChannel, PacketFlow, PacketSpec, PacketType,
    ProtocolError, ProtocolInfo, ProtocolInfoBuilder, Received, UnboundProtocol,
};
pub use negotiation::{ModDifference, ModInfo, NegotiableNetworkComponent, NegotiationFailure, negotiate};
pub use packets::{ClientInformation, Protocols, ResourcePackAction, ResourcePackPush, ResourcePackResponse};
pub use payload::{
    AnyPayload, CustomPacketPayload, HandlerFn, HandlerThread, NetworkRegistry, PayloadContext, PayloadRegistrar, Payloads,
    RegisterClientPayloadHandlersEvent, RegisterPayloadHandlersEvent, RegistrationError,
};
pub use registry::{
    KnownPack, Registry, RegistryAccess, RegistryAccessBuilder, RegistryEntry, RegistrySnapshot,
    SYNCHRONIZED_REGISTRIES,
};
pub use server::{is_valid_player_name, 
    ConfigFile, LeaveReason, ServerConnectionListener, ServerData, ServerEvent, ServerHooks, ServerOptions, Timeouts,
};
pub use status::ServerStatus;
pub use task::{ConfigurationTask, RegisterConfigurationTasksEvent};
pub use uuid::{GameProfile, Property, Uuid};
