//! 框架自己的包，和三个阶段的包表。照 `protocol/login`、`configuration`、`common`、`game` 和 NeoForge 的 `network/payload`。
//! 游戏阶段的其他包由调用方在 [`Protocols::new`] 里加。

use std::collections::BTreeMap;
use std::sync::Arc;

use net::Bytes;
use world::id::Identifier;

use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
use crate::codec::byte_buf_codecs::*;
use crate::codec::{StreamCodec, of, unit};
use crate::component::Component;
use crate::game::types::bytes;
use crate::info::{
    ConnectionProtocol, PacketChannel, PacketFlow, PacketSpec, ProtocolError, ProtocolInfoBuilder, UnboundProtocol,
};
use crate::negotiation::{ModDifference, ModInfo, NegotiationFailure};
pub use crate::payload::CustomPayload;
use crate::payload::NetworkRegistry;
use crate::registry::{KnownPack, RegistrySnapshot};
use crate::status::{PingRequest, PongResponse, StatusRequest, status_response};
use crate::uuid::{GameProfile, Uuid};

/// 协商时一边最多报多少种消息、多少个模组。
const MAX_CHANNELS: usize = 8192;
const MAX_MODS: usize = 4096;
/// 照 `ServerboundSelectKnownPacks.MAX_PACKS`。
const MAX_KNOWN_PACKS: usize = 64;
/// 照 `ClientboundHelloPacket` 的 `readUtf(20)`。
const MAX_SERVER_ID: usize = 20;
const MAX_CHALLENGE: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    pub name: String,
    /// 客户端自己的 UUID。服务端按名字另算，不信这个。
    pub id: Uuid,
}

/// 服务端要验证账号，照 `ClientboundHelloPacket`。原版另有服务器的公钥，这里由传输层的会话密钥代替（见 `auth`）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientboundHello {
    pub server_id: String,
    pub challenge: Vec<u8>,
    /// 假的时候不用去账号服务器登记，直接回 [`ServerboundKey`]。
    pub should_authenticate: bool,
}

/// 登记好了，照 `ServerboundKeyPacket`。原版另有加密过的 AES 密钥。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerboundKey {
    /// 原样发回 [`ClientboundHello::challenge`]。
    pub challenge: Vec<u8>,
}

/// 要客户端装一个资源包，照 `ClientboundResourcePackPushPacket`。只在配置阶段有。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourcePackPush {
    pub id: Uuid,
    pub url: String,
    /// SHA-1，十六进制；空的是没给。
    pub hash: String,
    /// 不装就不让进。
    pub required: bool,
    /// 服务器写给玩家看的。
    pub prompt: Option<Component>,
}

/// 客户端对资源包的回答，照 `ServerboundResourcePackPacket`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourcePackResponse {
    pub id: Uuid,
    pub action: ResourcePackAction,
}

/// 编号就是次序，照 `ServerboundResourcePackPacket.Action`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResourcePackAction {
    SuccessfullyLoaded,
    Declined,
    FailedDownload,
    Accepted,
    Downloaded,
    InvalidUrl,
    FailedReload,
    Discarded,
}

impl ResourcePackAction {
    const ALL: [Self; 8] = [
        Self::SuccessfullyLoaded,
        Self::Declined,
        Self::FailedDownload,
        Self::Accepted,
        Self::Downloaded,
        Self::InvalidUrl,
        Self::FailedReload,
        Self::Discarded,
    ];

    /// 后面不会再有别的回答了。
    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Accepted | Self::Downloaded)
    }
}

/// 照 `ClientboundResourcePackPushPacket.MAX_HASH_LENGTH`。
const MAX_PACK_HASH: usize = 40;

fn resource_pack_push() -> impl StreamCodec<Value = ResourcePackPush> {
    let prompt = Arc::new(optional(COMPONENT));
    let read = prompt.clone();
    of(
        move |o, v: &ResourcePackPush| {
            UUID.encode(o, &v.id)?;
            o.write_utf(&v.url)?;
            o.write_utf_max(&v.hash, MAX_PACK_HASH)?;
            o.write_bool(v.required);
            prompt.encode(o, &v.prompt)
        },
        move |i| {
            Ok(ResourcePackPush {
                id: UUID.decode(i)?,
                url: i.read_utf()?,
                hash: i.read_utf_max(MAX_PACK_HASH)?,
                required: i.read_bool()?,
                prompt: read.decode(i)?,
            })
        },
    )
}

fn resource_pack_response() -> impl StreamCodec<Value = ResourcePackResponse> {
    of(
        |o, v: &ResourcePackResponse| {
            UUID.encode(o, &v.id)?;
            o.write_var_int(v.action as i32);
            Ok(())
        },
        |i| {
            let id = UUID.decode(i)?;
            let n = i.read_var_int()?;
            let action = usize::try_from(n).ok().and_then(|n| ResourcePackAction::ALL.get(n)).copied();
            Ok(ResourcePackResponse { id, action: action.ok_or_else(|| CodecError(format!("没有第 {n} 种资源包的回答")))? })
        },
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginAcknowledged;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginFinished {
    pub profile: GameProfile,
}

/// 带原因断开。三个阶段发往客户端的包表里都有。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disconnect {
    pub reason: Component,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinishConfiguration;

/// 要客户端回到配置阶段。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartConfiguration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigurationAcknowledged;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeepAlive(pub i64);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ping(pub i32);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pong(pub i32);

/// 对端是什么程序，照 `BrandPayload`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brand(pub String);

/// 照 `ClientInformation`。枚举都写成编号，次序照原版。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientInformation {
    /// 最长 16 个字符。
    pub language: String,
    pub view_distance: u8,
    /// `ChatVisiblity`：0 全部，1 只有系统消息，2 隐藏。
    pub chat_visibility: u8,
    pub chat_colors: bool,
    pub model_customisation: u8,
    /// `HumanoidArm`：0 左手，1 右手。
    pub main_hand: u8,
    pub text_filtering_enabled: bool,
    pub allows_listing: bool,
    /// `ParticleStatus`：0 全部，1 减少，2 最少。
    pub particle_status: u8,
}

impl Default for ClientInformation {
    /// 照 `ClientInformation.createDefault`。
    fn default() -> Self {
        ClientInformation {
            language: "en_us".into(),
            view_distance: 2,
            chat_visibility: 0,
            chat_colors: true,
            model_customisation: 0,
            main_hand: 1,
            text_filtering_enabled: false,
            allows_listing: false,
            particle_status: 0,
        }
    }
}

/// 已知数据包：服务端问、客户端答，两个方向同一个类型。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectKnownPacks(pub Vec<KnownPack>);

/// 一个数据驱动的注册表。内容为空的条目来自双方都有的数据包。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryData {
    pub registry: Identifier,
    pub entries: Vec<(Identifier, Option<Bytes>)>,
}

pub type TagMap = Arc<BTreeMap<Identifier, Vec<u32>>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateTags(pub Vec<(Identifier, TagMap)>);

impl UpdateTags {
    /// 编码后大约多少字节。
    pub(crate) fn size(&self) -> usize {
        64 + self.0.iter().flat_map(|(_, tags)| tags.values()).map(|ids| 32 + ids.len() * 2).sum::<usize>()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateEnabledFeatures(pub Vec<Identifier>);

/// 照 NeoForge `ModdedNetworkQueryPayload` 的空询问。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModdedNetworkQuery;

/// 客户端报的一种模组消息。名字不登记成 `Identifier`（design.md D5）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelReport {
    pub id: String,
    pub mod_id: String,
    pub version: String,
    pub flow: Option<PacketFlow>,
    pub optional: bool,
}

/// 客户端的回答：两个阶段的消息，和模组清单。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModdedNetworkReply {
    pub configuration: Vec<ChannelReport>,
    pub play: Vec<ChannelReport>,
    pub mods: Vec<ModInfo>,
}

/// 协商的结果：每个阶段能用的消息和版本，照 `ModdedNetworkPayload`。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModdedNetwork {
    pub configuration: Vec<(String, String)>,
    pub play: Vec<(String, String)>,
}

/// 协商失败，后面跟着断开，照 `ModdedNetworkSetupFailedPayload`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModdedNetworkSetupFailed(pub NegotiationFailure);

/// 马上要发哪些注册表的编号对照。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenRegistrySyncStart(pub Vec<Identifier>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenRegistry {
    pub registry: Identifier,
    pub snapshot: Arc<RegistrySnapshot>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenRegistrySyncCompleted;

/// 一个同步类配置文件，照 `ConfigFilePayload`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigFilePacket {
    pub file_name: String,
    pub contents: Bytes,
}

/// 服务端模组自定的功能开关，照 `FeatureFlagDataPayload`。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureFlagData(pub Vec<Identifier>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureFlagAcknowledge;

fn known_packs() -> impl StreamCodec<Value = SelectKnownPacks> {
    let pack = of(
        |o, p: &KnownPack| {
            o.write_utf(&p.namespace)?;
            o.write_utf(&p.id)?;
            o.write_utf(&p.version)
        },
        |i| Ok(KnownPack { namespace: i.read_utf()?, id: i.read_utf()?, version: i.read_utf()? }),
    );
    list_max(pack, MAX_KNOWN_PACKS).map(SelectKnownPacks, |p| p.0.clone())
}

fn client_information() -> impl StreamCodec<Value = ClientInformation> {
    of(
        |o, v: &ClientInformation| {
            o.write_utf_max(&v.language, 16)?;
            o.write_byte(v.view_distance);
            o.write_var_int(v.chat_visibility as i32);
            o.write_bool(v.chat_colors);
            o.write_byte(v.model_customisation);
            o.write_var_int(v.main_hand as i32);
            o.write_bool(v.text_filtering_enabled);
            o.write_bool(v.allows_listing);
            o.write_var_int(v.particle_status as i32);
            Ok(())
        },
        |i| {
            let choice = |i: &mut ByteReader, n: i32| match i.read_var_int()? {
                v if (0..n).contains(&v) => Ok(v as u8),
                v => Err(CodecError(format!("没有第 {v} 个选项"))),
            };
            Ok(ClientInformation {
                language: i.read_utf_max(16)?,
                view_distance: i.read_byte()?,
                chat_visibility: choice(i, 3)?,
                chat_colors: i.read_bool()?,
                model_customisation: i.read_byte()?,
                main_hand: choice(i, 2)?,
                text_filtering_enabled: i.read_bool()?,
                allows_listing: i.read_bool()?,
                particle_status: choice(i, 3)?,
            })
        },
    )
}

fn registry_data() -> impl StreamCodec<Value = RegistryData> {
    of(
        |o, v: &RegistryData| {
            o.write_identifier(v.registry)?;
            o.write_count(v.entries.len())?;
            for (id, data) in &v.entries {
                o.write_identifier(*id)?;
                o.write_bool(data.is_some());
                if let Some(d) = data {
                    o.write_byte_array(d)?;
                }
            }
            Ok(())
        },
        |i| {
            let registry = i.read_identifier()?;
            let entries = read_list(i, |i| {
                let id = i.read_identifier()?;
                let data = if i.read_bool()? { Some(Bytes::copy_from_slice(i.read_byte_array()?)) } else { None };
                Ok((id, data))
            })?;
            Ok(RegistryData { registry, entries })
        },
    )
}

pub(crate) fn update_tags() -> impl StreamCodec<Value = UpdateTags> {
    of(
        |o, v: &UpdateTags| {
            o.write_count(v.0.len())?;
            for (registry, tags) in &v.0 {
                o.write_identifier(*registry)?;
                o.write_count(tags.len())?;
                for (tag, ids) in &**tags {
                    o.write_identifier(*tag)?;
                    o.write_count(ids.len())?;
                    ids.iter().for_each(|&id| o.write_var_int(id as i32));
                }
            }
            Ok(())
        },
        |i| {
            let registries = read_list(i, |i| {
                let registry = i.read_identifier()?;
                let tags = read_list(i, |i| {
                    let tag = i.read_identifier()?;
                    Ok((tag, read_list(i, |i| Ok(i.read_var_int()? as u32))?))
                })?;
                Ok((registry, Arc::new(tags.into_iter().collect())))
            })?;
            Ok(UpdateTags(registries))
        },
    )
}

fn read_list<T>(
    i: &mut ByteReader,
    mut one: impl FnMut(&mut ByteReader) -> Result<T, CodecError>,
) -> Result<Vec<T>, CodecError> {
    let n = i.read_count()?;
    let mut v = Vec::with_capacity(n.min(crate::buf::MAX_INITIAL_COLLECTION_SIZE));
    for _ in 0..n {
        v.push(one(i)?);
    }
    Ok(v)
}

fn frozen_registry() -> impl StreamCodec<Value = FrozenRegistry> {
    of(
        |o, v: &FrozenRegistry| {
            o.write_identifier(v.registry)?;
            o.write_count(v.snapshot.ids.len())?;
            for (id, name) in &v.snapshot.ids {
                o.write_var_int(*id as i32);
                o.write_identifier(*name)?;
            }
            o.write_count(v.snapshot.aliases.len())?;
            v.snapshot.aliases.iter().try_for_each(|(from, to)| {
                o.write_identifier(*from)?;
                o.write_identifier(*to)
            })
        },
        |i| {
            let registry = i.read_identifier()?;
            let ids = read_list(i, |i| Ok((i.read_var_int()? as u32, i.read_identifier()?)))?;
            let aliases = read_list(i, |i| Ok((i.read_identifier()?, i.read_identifier()?)))?;
            Ok(FrozenRegistry { registry, snapshot: Arc::new(RegistrySnapshot { ids, aliases }) })
        },
    )
}

fn mod_info() -> impl StreamCodec<Value = ModInfo> {
    of(
        |o, m: &ModInfo| {
            o.write_utf(&m.id)?;
            o.write_utf(&m.name)?;
            o.write_utf(&m.version)
        },
        |i| Ok(ModInfo { id: i.read_utf()?, name: i.read_utf()?, version: i.read_utf()? }),
    )
}

fn modded_network_reply() -> impl StreamCodec<Value = ModdedNetworkReply> {
    let channel = || {
        of(
            |o: &mut FriendlyByteBuf, c: &ChannelReport| {
                o.write_utf(&c.id)?;
                o.write_utf(&c.mod_id)?;
                o.write_utf(&c.version)?;
                o.write_byte(match c.flow {
                    None => 0,
                    Some(PacketFlow::Serverbound) => 1,
                    Some(PacketFlow::Clientbound) => 2,
                });
                o.write_bool(c.optional);
                Ok(())
            },
            |i: &mut ByteReader| {
                Ok(ChannelReport {
                    id: i.read_utf()?,
                    mod_id: i.read_utf()?,
                    version: i.read_utf()?,
                    flow: match i.read_byte()? {
                        0 => None,
                        1 => Some(PacketFlow::Serverbound),
                        2 => Some(PacketFlow::Clientbound),
                        n => return Err(CodecError(format!("没有第 {n} 个方向"))),
                    },
                    optional: i.read_bool()?,
                })
            },
        )
    };
    let channels = Arc::new(list_max(channel(), MAX_CHANNELS));
    let mods = Arc::new(list_max(mod_info(), MAX_MODS));
    let (channels2, mods2) = (channels.clone(), mods.clone());
    of(
        move |o, v: &ModdedNetworkReply| {
            channels.encode(o, &v.configuration)?;
            channels.encode(o, &v.play)?;
            mods.encode(o, &v.mods)
        },
        move |i| {
            Ok(ModdedNetworkReply {
                configuration: channels2.decode(i)?,
                play: channels2.decode(i)?,
                mods: mods2.decode(i)?,
            })
        },
    )
}

fn modded_network() -> impl StreamCodec<Value = ModdedNetwork> {
    fn write(o: &mut FriendlyByteBuf, v: &[(String, String)]) -> Result<(), CodecError> {
        o.write_count(v.len())?;
        v.iter().try_for_each(|(id, version)| {
            o.write_utf(id)?;
            o.write_utf(version)
        })
    }
    let read = |i: &mut ByteReader| read_list(i, |i| Ok((i.read_utf()?, i.read_utf()?)));
    of(
        |o, v: &ModdedNetwork| {
            write(o, &v.configuration)?;
            write(o, &v.play)
        },
        move |i| Ok(ModdedNetwork { configuration: read(i)?, play: read(i)? }),
    )
}

fn setup_failed() -> impl StreamCodec<Value = ModdedNetworkSetupFailed> {
    let mods = Arc::new(list(mod_info()));
    let mods2 = mods.clone();
    of(
        move |o, v: &ModdedNetworkSetupFailed| {
            let NegotiationFailure { channels, mods: diff } = &v.0;
            o.write_count(channels.len())?;
            for (id, reason) in channels {
                o.write_utf(id)?;
                reason.encode(o)?;
            }
            mods.encode(o, &diff.missing_on_client)?;
            mods.encode(o, &diff.missing_on_server)?;
            o.write_count(diff.different_version.len())?;
            diff.different_version.iter().try_for_each(|(server, client)| {
                [&server.id, &server.name, &server.version, client].iter().try_for_each(|s| o.write_utf(s))
            })
        },
        move |i| {
            let channels = read_list(i, |i| Ok((i.read_utf()?, Component::decode(i)?)))?;
            let missing_on_client = mods2.decode(i)?;
            let missing_on_server = mods2.decode(i)?;
            let different_version = read_list(i, |i| {
                let server = ModInfo { id: i.read_utf()?, name: i.read_utf()?, version: i.read_utf()? };
                Ok((server, i.read_utf()?))
            })?;
            let mods = ModDifference { missing_on_client, missing_on_server, different_version };
            Ok(ModdedNetworkSetupFailed(NegotiationFailure { channels, mods }))
        },
    )
}

fn config_file() -> impl StreamCodec<Value = ConfigFilePacket> {
    of(
        |o, v: &ConfigFilePacket| {
            o.write_utf(&v.file_name)?;
            o.write_byte_array(&v.contents)
        },
        |i| Ok(ConfigFilePacket { file_name: i.read_utf()?, contents: Bytes::copy_from_slice(i.read_byte_array()?) }),
    )
}

const CONTROL: PacketSpec = PacketSpec::on(PacketChannel::Control);

/// 两端用的全部包表。游戏阶段的那两张还没带注册表，进游戏时才绑上。
#[derive(Clone)]
pub struct Protocols {
    pub(crate) login: [UnboundProtocol; 2],
    pub(crate) configuration: [UnboundProtocol; 2],
    pub(crate) play: [UnboundProtocol; 2],
    pub(crate) payloads: Arc<NetworkRegistry>,
}

impl Protocols {
    /// `clientbound`、`serverbound` 往游戏阶段的两张包表里加包。两端要加得一样，次序也一样。
    pub fn new(
        payloads: Arc<NetworkRegistry>,
        clientbound: impl FnOnce(ProtocolInfoBuilder) -> ProtocolInfoBuilder,
        serverbound: impl FnOnce(ProtocolInfoBuilder) -> ProtocolInfoBuilder,
    ) -> Result<Protocols, ProtocolError> {
        use ConnectionProtocol::{Configuration, Login, Play};
        use PacketFlow::{Clientbound, Serverbound};
        let new = ProtocolInfoBuilder::new;
        let disconnect = || COMPONENT.map(|reason| Disconnect { reason }, |d: &Disconnect| d.reason.clone());
        let keep_alive = || LONG.map(KeepAlive, |k: &KeepAlive| k.0);
        let ping = || INT.map(Ping, |p: &Ping| p.0);
        let pong = || INT.map(Pong, |p: &Pong| p.0);
        let brand = || STRING_UTF8.map(Brand, |b: &Brand| b.0.clone());
        let finish = || unit(FinishConfiguration);
        let payload = |b: ProtocolInfoBuilder, protocol, spec| {
            let codec = CustomPayload::codec(payloads.clone(), protocol, b.flow());
            b.add_packet_sized("minecraft:custom_payload", codec, spec, CustomPayload::size_hint)
        };
        let hello = of(
            |o, h: &Hello| {
                PLAYER_NAME.encode(o, &h.name)?;
                UUID.encode(o, &h.id)
            },
            |i| Ok(Hello { name: PLAYER_NAME.decode(i)?, id: UUID.decode(i)? }),
        );
        let login_finished = GAME_PROFILE.map(|profile| LoginFinished { profile }, |l| l.profile.clone());

        let challenge = || bytes(MAX_CHALLENGE).map(|b| b.to_vec(), |v: &Vec<u8>| v.clone().into());
        let key = challenge().map(|challenge| ServerboundKey { challenge }, |k| k.challenge.clone());
        let encoded = challenge();
        let decoded = challenge();
        let client_hello = of(
            move |o, h: &ClientboundHello| {
                o.write_utf_max(&h.server_id, MAX_SERVER_ID)?;
                encoded.encode(o, &h.challenge)?;
                o.write_bool(h.should_authenticate);
                Ok(())
            },
            move |i| {
                Ok(ClientboundHello {
                    server_id: i.read_utf_max(MAX_SERVER_ID)?,
                    challenge: decoded.decode(i)?,
                    should_authenticate: i.read_bool()?,
                })
            },
        );

        let login = [
            new(Login, Serverbound)
                .add_packet("minecraft:hello", hello, CONTROL)
                .add_packet("minecraft:key", key, CONTROL)
                .add_packet("minecraft:login_acknowledged", unit(LoginAcknowledged), CONTROL.terminal())
                .add_packet("minecraft:status_request", unit(StatusRequest), CONTROL)
                .add_packet("minecraft:ping_request", LONG.map(PingRequest, |p: &PingRequest| p.0), CONTROL)
                .build()?,
            new(Login, Clientbound)
                .add_packet("minecraft:hello", client_hello, CONTROL)
                .add_packet("minecraft:login_disconnect", disconnect(), CONTROL)
                .add_packet("minecraft:login_finished", login_finished, CONTROL.terminal())
                .add_packet("minecraft:status_response", status_response(), CONTROL)
                .add_packet("minecraft:pong_response", LONG.map(PongResponse, |p: &PongResponse| p.0), CONTROL)
                .build()?,
        ];

        let mut config_in = new(Configuration, Serverbound);
        config_in = config_in.add_packet("minecraft:client_information", client_information(), CONTROL);
        config_in = payload(config_in, Configuration, CONTROL)
            .add_packet("minecraft:finish_configuration", finish(), CONTROL.terminal())
            .add_packet("minecraft:keep_alive", keep_alive(), CONTROL)
            .add_packet("minecraft:pong", pong(), CONTROL)
            .add_packet("minecraft:select_known_packs", known_packs(), CONTROL)
            .add_packet("minecraft:brand", brand(), CONTROL)
            .add_packet("neoforge:register", modded_network_reply(), CONTROL)
            .add_packet("neoforge:frozen_registry_sync_completed", unit(FrozenRegistrySyncCompleted), CONTROL)
            .add_packet("neoforge:feature_flag_acknowledge", unit(FeatureFlagAcknowledge), CONTROL)
            .add_packet("minecraft:resource_pack", resource_pack_response(), CONTROL);
        let bulk = CONTROL.compress();
        let config_out = payload(new(Configuration, Clientbound), Configuration, CONTROL)
            .add_packet("minecraft:disconnect", disconnect(), CONTROL)
            .add_packet("minecraft:finish_configuration", finish(), CONTROL.terminal())
            .add_packet("minecraft:keep_alive", keep_alive(), CONTROL)
            .add_packet("minecraft:ping", ping(), CONTROL)
            .add_packet_sized("minecraft:registry_data", registry_data(), bulk, |r| {
                r.entries.iter().map(|(id, d)| id.as_str().len() + 4 + d.as_ref().map_or(0, |d| d.len())).sum()
            })
            .add_packet("minecraft:update_enabled_features", list(IDENTIFIER).map(UpdateEnabledFeatures, |f| f.0.clone()), CONTROL)
            .add_packet_sized("minecraft:update_tags", update_tags(), bulk, UpdateTags::size)
            .add_packet("minecraft:select_known_packs", known_packs(), CONTROL)
            .add_packet("minecraft:brand", brand(), CONTROL)
            .add_packet("neoforge:register", unit(ModdedNetworkQuery), CONTROL)
            .add_packet("neoforge:network", modded_network(), CONTROL)
            .add_packet("neoforge:modded_network_setup_failed", setup_failed(), CONTROL)
            .add_packet("neoforge:frozen_registry_sync_start", list(IDENTIFIER).map(FrozenRegistrySyncStart, |f| f.0.clone()), CONTROL)
            .add_packet_sized("neoforge:frozen_registry", frozen_registry(), bulk, |r| r.snapshot.ids.len() * 32)
            .add_packet("neoforge:frozen_registry_sync_completed", unit(FrozenRegistrySyncCompleted), CONTROL)
            .add_packet_sized("neoforge:config_file", config_file(), bulk, |c| c.contents.len())
            .add_packet("neoforge:feature_flags", list(IDENTIFIER).map(FeatureFlagData, |f| f.0.clone()), CONTROL)
            .add_packet("minecraft:resource_pack_push", resource_pack_push(), CONTROL);

        let modded = PacketSpec::on(PacketChannel::Payload);
        // 客户端发的和它的动作走一条通道：先换快捷栏再发消息的，到了也是这个次序（原版只有一条连接，本来就是）
        let play_in = payload(new(Play, Serverbound), Play, PacketSpec::on(PacketChannel::PlayerAction))
            .add_packet("minecraft:configuration_acknowledged", unit(ConfigurationAcknowledged), CONTROL.terminal())
            .add_packet("minecraft:client_information", client_information(), CONTROL)
            .add_packet("minecraft:keep_alive", keep_alive(), CONTROL)
            .add_packet("minecraft:pong", pong(), CONTROL);
        let play_out = payload(new(Play, Clientbound).with_bundle_packet("minecraft:bundle"), Play, modded)
            .add_packet("minecraft:disconnect", disconnect(), CONTROL)
            .add_packet("minecraft:keep_alive", keep_alive(), CONTROL)
            .add_packet("minecraft:ping", ping(), CONTROL)
            .add_packet("minecraft:start_configuration", unit(StartConfiguration), CONTROL.terminal())
            .add_packet_sized("neoforge:config_file", config_file(), bulk, |c| c.contents.len());

        Ok(Protocols {
            login,
            configuration: [config_in.build()?, config_out.build()?],
            play: [serverbound(play_in).build()?, clientbound(play_out).build()?],
            payloads,
        })
    }

    /// 带上 [`crate::game`] 里全部游戏阶段的包。两端都用它。
    pub fn game(payloads: Arc<NetworkRegistry>) -> Result<Protocols, ProtocolError> {
        Protocols::new(payloads, crate::game::clientbound, crate::game::serverbound)
    }

    /// 某个阶段某个方向的包表。
    pub fn get(&self, protocol: ConnectionProtocol, flow: PacketFlow) -> &UnboundProtocol {
        let tables = match protocol {
            ConnectionProtocol::Login => &self.login,
            ConnectionProtocol::Configuration => &self.configuration,
            ConnectionProtocol::Play => &self.play,
        };
        &tables[flow as usize]
    }

    pub(crate) fn payloads(&self) -> &Arc<NetworkRegistry> {
        &self.payloads
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::component::Component as Text;
    use std::any::Any;
    use std::fmt::Debug;

    fn id(s: &str) -> Identifier {
        Identifier::parse(s).unwrap()
    }

    /// 编码再解码一样；内容截在任何一个字节、多一个字节都报错；改坏任何一个字节都不会 panic。
    fn check<T: Any + Send + Sync + PartialEq + Debug>(protocol: ConnectionProtocol, flow: PacketFlow, packet: T) {
        let protocols = Protocols::new(Arc::default(), |b| b, |b| b).unwrap();
        let info = protocols.get(protocol, flow).bind(None);
        let bytes = info.encode(&packet).unwrap();
        assert_eq!(info.decode(&bytes).unwrap().get::<T>(), Some(&packet));
        for n in 0..bytes.len() {
            assert!(info.decode(&bytes[..n]).is_err(), "{packet:?} 截到 {n} 字节");
        }
        let mut longer = bytes.clone();
        longer.push(0);
        assert!(info.decode(&longer).is_err(), "{packet:?} 多一个字节");
        for i in 0..bytes.len() {
            for v in [0, 1, 0x7f, 0x80, 0xff] {
                let mut bad = bytes.clone();
                bad[i] = v;
                let _ = info.decode(&bad);
            }
        }
    }

    #[test]
    fn serverbound_packets() {
        use ConnectionProtocol::{Configuration, Login, Play};
        let flow = PacketFlow::Serverbound;
        check(Login, flow, Hello { name: "Alice".into(), id: Uuid(7) });
        check(Login, flow, LoginAcknowledged);
        check(Configuration, flow, ClientInformation::default());
        check(Configuration, flow, KeepAlive(-1));
        check(Configuration, flow, Pong(300));
        check(Configuration, flow, Brand("rmc".into()));
        let pack = KnownPack { namespace: "minecraft".into(), id: "core".into(), version: "26.3".into() };
        check(Configuration, flow, SelectKnownPacks(vec![pack]));
        let report = |flow| ChannelReport {
            id: "rmc_test:a".into(),
            mod_id: "rmc_test".into(),
            version: "1".into(),
            flow,
            optional: true,
        };
        let mods = vec![ModInfo { id: "a".into(), name: "甲".into(), version: "1".into() }];
        let play = vec![report(Some(PacketFlow::Clientbound)), report(Some(PacketFlow::Serverbound))];
        check(Configuration, flow, ModdedNetworkReply { configuration: vec![report(None)], play, mods });
        check(Play, flow, ConfigurationAcknowledged);
    }

    #[test]
    fn clientbound_packets() {
        use ConnectionProtocol::{Configuration, Login, Play};
        let flow = PacketFlow::Clientbound;
        let text = || Text::translatable_with("a.b", [Text::literal("甲"), Text::translatable("c")]);
        check(Login, flow, LoginFinished { profile: GameProfile::offline("Alice") });
        check(Login, flow, Disconnect { reason: text() });
        let entries = vec![(id("rmc_test:x"), Some(Bytes::from_static(b"{}"))), (id("rmc_test:y"), None)];
        check(Configuration, flow, RegistryData { registry: id("damage_type"), entries });
        let tags = BTreeMap::from([(id("rmc_test:t"), vec![0, 300]), (id("rmc_test:u"), vec![])]);
        check(Configuration, flow, UpdateTags(vec![(id("block"), Arc::new(tags))]));
        check(Configuration, flow, UpdateEnabledFeatures(vec![id("vanilla")]));
        let pair = |s: &str| vec![(s.to_owned(), "1".to_owned())];
        check(Configuration, flow, ModdedNetwork { configuration: pair("a:b"), play: pair("c:d") });
        let m = ModInfo { id: "a".into(), name: "甲".into(), version: "1".into() };
        let mods = ModDifference {
            missing_on_client: vec![m.clone()],
            missing_on_server: vec![m.clone()],
            different_version: vec![(m, "2".into())],
        };
        let failure = NegotiationFailure { channels: vec![("a:b".into(), text())], mods };
        check(Configuration, flow, ModdedNetworkSetupFailed(failure));
        check(Configuration, flow, FrozenRegistrySyncStart(vec![id("block"), id("item")]));
        let ids = [(0, id("stone")), (5, id("dirt"))].into_iter().collect();
        let snapshot = RegistrySnapshot { ids, aliases: vec![(id("rmc_test:old"), id("dirt"))] };
        check(Configuration, flow, FrozenRegistry { registry: id("block"), snapshot: Arc::new(snapshot) });
        check(Configuration, flow, ConfigFilePacket { file_name: "a.toml".into(), contents: Bytes::from_static(b"x=1") });
        check(Configuration, flow, FeatureFlagData(vec![id("rmc_test:flag")]));
        check(Play, flow, StartConfiguration);
        check(Play, flow, Ping(-5));
    }
}
