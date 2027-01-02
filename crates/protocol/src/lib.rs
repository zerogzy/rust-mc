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
/// 协议的大版本。两边的包或者编码对不上时要改版本：小改动加 [`PROTOCOL_MINOR`]，大改动加这个，小版本归零。
///
/// - 小改动（53.0 → 53.1）：为新的方块、界面、实体、物品功能加包或者模组消息；给少数几个游戏阶段的包加字段；
///   多同步一个物品数据组件。
/// - 大改动（53.x → 54.0）：握手、登录、配置阶段；编码、分帧、压缩；大家都用的区块、实体、注册表同步的编码；
///   改掉或去掉许多已有的包；维度的标识。
///
/// 两端的大小版本都一样才连得上。号在合回 main 时取下一个没用过的；改的时候连 [`HANDSHAKE_VERSION`] 一起改。
pub const PROTOCOL_MAJOR: i32 = 53;
/// 协议的小版本，什么时候加见 [`PROTOCOL_MAJOR`]。
pub const PROTOCOL_MINOR: i32 = 10;
/// 传输层握手时比的版本（`net::ServerConfig::game_version`）：两端要一样才连得上。写成「原版版本/大版本.小版本」。
pub const HANDSHAKE_VERSION: &str = "26.3/53.10";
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
    RegisterClientPayloadHandlersEvent, RegisterPayloadHandlersEvent, RegistrationError, SplitBuffer, SplitPacketPayload,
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
