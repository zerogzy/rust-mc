//! 聊天和玩家列表。
//!
//! 和原版不一样的地方（引擎不做聊天签名）：
//! - `ServerboundChat` 只有 `message` 和 `time_stamp`（毫秒）；原版另有盐、签名、`LastSeenMessages.Update`。
//! - `ClientboundPlayerInfoUpdate` 的 `INITIALIZE_CHAT` 动作位保留，聊天会话固定写"没有"，解到"有"是错误。
//!
//! `ADD_PLAYER` 照原版只写名字和属性，id 就是这一项的 `profile_id`。

use super::testing::{Sample, c2s, s2c};
use super::types::*;
use super::{AddGamePacket, GamePacket};
use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
use crate::codec::{StreamCodec, of};
use crate::component::Component;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};
use crate::uuid::{GameProfile, Property, Uuid};

const CHAT: PacketSpec = PacketSpec::on(PacketChannel::Chat);

/// 一个玩家列表包最多多少项。原版没有上限。
pub const MAX_PLAYER_INFO_ENTRIES: usize = 4096;
/// 聊天消息最长多少个字符，照 `ServerboundChatPacket`。
pub const MAX_CHAT_LENGTH: usize = 256;

game_packet! {
    /// 系统消息。`overlay` 为真显示在物品栏上方，不进聊天栏。
    "minecraft:system_chat" ClientboundSystemChat {
        content: Component = COMPONENT,
        overlay: bool = BOOL,
    }
}

wire_enum! {
    /// 照 `ClientboundPlayerInfoUpdatePacket.Action`，次序是原版的编号，也是一项里各段的次序。
    PlayerInfoAction / PlayerInfoActionCodec {
        AddPlayer,
        InitializeChat,
        UpdateGameMode,
        UpdateListed,
        UpdateLatency,
        UpdateDisplayName,
        UpdateListOrder,
        UpdateHat,
    }
}

/// 一组 [`PlayerInfoAction`]，照原版的 `EnumSet<Action>`。线上是一个字节的位集（`writeEnumSet`）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct PlayerInfoActions(u8);

impl PlayerInfoActions {
    /// 有定义的位。现在 8 个动作正好占满一个字节，再加动作要把位集加宽。
    const MASK: u8 = ((1u16 << PlayerInfoAction::ALL.len()) - 1) as u8;

    /// 照 `createPlayerInitializing`：新玩家进来时发的全部动作。
    pub const ALL: PlayerInfoActions = PlayerInfoActions(Self::MASK);

    pub fn of(actions: &[PlayerInfoAction]) -> PlayerInfoActions {
        PlayerInfoActions(actions.iter().fold(0, |m, a| m | 1 << *a as u8))
    }

    pub fn contains(self, action: PlayerInfoAction) -> bool {
        self.0 & 1 << action as u8 != 0
    }

    /// 按编号从小到大。
    pub fn iter(self) -> impl Iterator<Item = PlayerInfoAction> {
        PlayerInfoAction::ALL.iter().copied().filter(move |a| self.contains(*a))
    }

    fn from_bits(bits: u8) -> Result<PlayerInfoActions, CodecError> {
        match bits & !Self::MASK {
            0 => Ok(PlayerInfoActions(bits)),
            _ => Err(CodecError(format!("玩家列表动作 {bits:#x} 超出了 {:#x}", Self::MASK))),
        }
    }
}

impl std::fmt::Debug for PlayerInfoActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// 原版的 `RemoteChatSession.Data`（聊天签名用的公钥）。引擎不做，所以没有值。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RemoteChatSessionData {}

/// 照 `ClientboundPlayerInfoUpdatePacket.Entry`。包的 `actions` 里没有的动作，对应字段不上线，
/// 解出来是 [`PlayerInfoEntry::new`] 的默认值。
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerInfoEntry {
    pub profile_id: Uuid,
    /// `AddPlayer`。`id` 必须等于 `profile_id`。
    pub profile: Option<GameProfile>,
    /// `UpdateListed`：在不在 Tab 列表里显示。
    pub listed: bool,
    /// `UpdateLatency`，毫秒。
    pub latency: i32,
    /// `UpdateGameMode`。
    pub game_mode: GameType,
    /// `UpdateDisplayName`。
    pub display_name: Option<Component>,
    /// `UpdateHat`。
    pub show_hat: bool,
    /// `UpdateListOrder`。
    pub list_order: i32,
    /// `InitializeChat`。永远是 `None`。
    pub chat_session: Option<RemoteChatSessionData>,
}

impl PlayerInfoEntry {
    /// 照 `EntryBuilder` 的默认值。
    pub fn new(profile_id: Uuid) -> PlayerInfoEntry {
        PlayerInfoEntry {
            profile_id,
            profile: None,
            listed: false,
            latency: 0,
            game_mode: GameType::Survival,
            display_name: None,
            show_hat: false,
            list_order: 0,
            chat_session: None,
        }
    }

    fn encode(&self, o: &mut FriendlyByteBuf, actions: PlayerInfoActions) -> Result<(), CodecError> {
        o.write_uuid(self.profile_id);
        for action in actions.iter() {
            match action {
                PlayerInfoAction::AddPlayer => match &self.profile {
                    Some(p) if p.id == self.profile_id => {
                        PLAYER_NAME.encode(o, &p.name)?;
                        PROPERTIES.encode(o, &p.properties)?;
                    }
                    Some(_) => return Err(CodecError::new("玩家列表项的档案 id 和 profile_id 不一样")),
                    None => return Err(CodecError::new("ADD_PLAYER 的玩家列表项没有档案")),
                },
                PlayerInfoAction::InitializeChat => match &self.chat_session {
                    None => o.write_bool(false),
                    Some(never) => match *never {},
                },
                PlayerInfoAction::UpdateGameMode => GAME_TYPE.encode(o, &self.game_mode)?,
                PlayerInfoAction::UpdateListed => o.write_bool(self.listed),
                PlayerInfoAction::UpdateLatency => o.write_var_int(self.latency),
                PlayerInfoAction::UpdateDisplayName => optional(COMPONENT).encode(o, &self.display_name)?,
                PlayerInfoAction::UpdateListOrder => o.write_var_int(self.list_order),
                PlayerInfoAction::UpdateHat => o.write_bool(self.show_hat),
            }
        }
        Ok(())
    }

    fn decode(i: &mut ByteReader, actions: PlayerInfoActions) -> Result<PlayerInfoEntry, CodecError> {
        let mut e = PlayerInfoEntry::new(i.read_uuid()?);
        for action in actions.iter() {
            match action {
                PlayerInfoAction::AddPlayer => {
                    e.profile = Some(GameProfile {
                        id: e.profile_id,
                        name: PLAYER_NAME.decode(i)?,
                        properties: PROPERTIES.decode(i)?,
                    });
                }
                PlayerInfoAction::InitializeChat => {
                    if i.read_bool()? {
                        return Err(CodecError::new("玩家列表项带了聊天会话，这里不支持"));
                    }
                }
                PlayerInfoAction::UpdateGameMode => e.game_mode = GAME_TYPE.decode(i)?,
                PlayerInfoAction::UpdateListed => e.listed = i.read_bool()?,
                PlayerInfoAction::UpdateLatency => e.latency = i.read_var_int()?,
                PlayerInfoAction::UpdateDisplayName => e.display_name = optional(COMPONENT).decode(i)?,
                PlayerInfoAction::UpdateListOrder => e.list_order = i.read_var_int()?,
                PlayerInfoAction::UpdateHat => e.show_hat = i.read_bool()?,
            }
        }
        Ok(e)
    }
}

/// 玩家列表里加人或改某几项。照 `ClientboundPlayerInfoUpdatePacket`：先是动作的位集，
/// 每一项按位集里有的动作依次写对应的字段。
#[derive(Clone, Debug, PartialEq)]
pub struct ClientboundPlayerInfoUpdate {
    pub actions: PlayerInfoActions,
    pub entries: Vec<PlayerInfoEntry>,
}

impl ClientboundPlayerInfoUpdate {
    /// 新加进列表的项：有 `AddPlayer` 时是全部，否则没有。
    pub fn new_entries(&self) -> &[PlayerInfoEntry] {
        if self.actions.contains(PlayerInfoAction::AddPlayer) { &self.entries } else { &[] }
    }
}

impl GamePacket for ClientboundPlayerInfoUpdate {
    const ID: &'static str = "minecraft:player_info_update";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &ClientboundPlayerInfoUpdate| {
                if v.entries.len() > MAX_PLAYER_INFO_ENTRIES {
                    return Err(CodecError(format!("玩家列表 {} 项，最多 {MAX_PLAYER_INFO_ENTRIES}", v.entries.len())));
                }
                o.write_byte(v.actions.0);
                o.write_count(v.entries.len())?;
                v.entries.iter().try_for_each(|e| e.encode(o, v.actions))
            },
            |i| {
                let actions = PlayerInfoActions::from_bits(i.read_byte()?)?;
                // 一项至少有 16 字节的 UUID，个数不会比剩下的字节多。
                let n = i.read_count_max(MAX_PLAYER_INFO_ENTRIES)?;
                let mut entries = Vec::with_capacity(n);
                for _ in 0..n {
                    entries.push(PlayerInfoEntry::decode(i, actions)?);
                }
                Ok(ClientboundPlayerInfoUpdate { actions, entries })
            },
        )
    }

    fn size_hint(&self) -> usize {
        8 + self.entries.len() * 64
    }
}

game_packet! {
    /// 从玩家列表里去掉这些人。
    "minecraft:player_info_remove" ClientboundPlayerInfoRemove {
        profile_ids: Vec<Uuid> = list_max(UUID, MAX_PLAYER_INFO_ENTRIES),
    }
    size(p) { 8 + p.profile_ids.len() * 16 }
}

game_packet! {
    /// 玩家说了一句话。`time_stamp` 是客户端的时钟，毫秒（原版 `Instant.toEpochMilli`）。
    "minecraft:chat" ServerboundChat {
        message: String = string_utf8(MAX_CHAT_LENGTH),
        time_stamp: i64 = LONG,
    }
}

game_packet! {
    /// 玩家输了一条命令，不带开头的 `/`。上限是原版 `readUtf()` 的 32767 个字符。
    "minecraft:chat_command" ServerboundChatCommand {
        command: String = STRING_UTF8,
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundSystemChat>(CHAT)
        .add::<ClientboundPlayerInfoUpdate>(CHAT)
        .add::<ClientboundPlayerInfoRemove>(CHAT)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ServerboundChat>(CHAT).add::<ServerboundChatCommand>(CHAT)
}

pub(super) fn samples() -> Vec<Sample> {
    let steve = GameProfile::offline("Steve");
    let long = GameProfile { id: Uuid(u128::MAX), name: "abcdefghijklmnop".into(), properties: vec![
        Property { name: "textures".into(), value: "e30=".into(), signature: Some("c2ln".into()) },
        Property { name: "其他".into(), value: String::new(), signature: None },
    ] };
    let full = |p: &GameProfile, display_name: Option<Component>| PlayerInfoEntry {
        profile: Some(p.clone()),
        listed: true,
        latency: i32::MAX,
        game_mode: GameType::Spectator,
        display_name,
        show_hat: true,
        list_order: -5,
        ..PlayerInfoEntry::new(p.id)
    };
    vec![
        s2c(ClientboundSystemChat { content: Component::literal("服务器将在 5 分钟后重启"), overlay: false }),
        s2c(ClientboundSystemChat {
            content: Component::translatable_with("multiplayer.player.joined", ["史蒂夫"]),
            overlay: true,
        }),
        // 全部动作，两项：一项有显示名，一项没有。
        s2c(ClientboundPlayerInfoUpdate {
            actions: PlayerInfoActions::ALL,
            entries: vec![full(&steve, Some(Component::literal("[管理员] 史蒂夫"))), full(&long, None)],
        }),
        // 只改延迟：别的字段是默认值。
        s2c(ClientboundPlayerInfoUpdate {
            actions: PlayerInfoActions::of(&[PlayerInfoAction::UpdateLatency]),
            entries: vec![PlayerInfoEntry { latency: -1, ..PlayerInfoEntry::new(steve.id) }],
        }),
        s2c(ClientboundPlayerInfoUpdate {
            actions: PlayerInfoActions::of(&[PlayerInfoAction::UpdateGameMode, PlayerInfoAction::UpdateHat]),
            entries: vec![PlayerInfoEntry { game_mode: GameType::Creative, show_hat: true, ..PlayerInfoEntry::new(Uuid(0)) }],
        }),
        // 没有动作也没有项。
        s2c(ClientboundPlayerInfoUpdate { actions: PlayerInfoActions::default(), entries: Vec::new() }),
        s2c(ClientboundPlayerInfoRemove { profile_ids: vec![steve.id, Uuid(u128::MAX), Uuid(0)] }),
        s2c(ClientboundPlayerInfoRemove { profile_ids: Vec::new() }),
        c2s(ServerboundChat { message: "你好，世界！".repeat(42) + "好好好好", time_stamp: i64::MAX }),
        c2s(ServerboundChat { message: String::new(), time_stamp: -1 }),
        c2s(ServerboundChatCommand { command: "tp @s -30000000 -64 29999999".into() }),
        c2s(ServerboundChatCommand { command: "say 你好".into() }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode(p: &ClientboundPlayerInfoUpdate) -> Result<Vec<u8>, CodecError> {
        let mut o = FriendlyByteBuf::new();
        ClientboundPlayerInfoUpdate::codec().encode(&mut o, p)?;
        Ok(o.into_vec())
    }

    fn decode(bytes: &[u8]) -> Result<ClientboundPlayerInfoUpdate, CodecError> {
        let mut i = ByteReader::new(bytes);
        let p = ClientboundPlayerInfoUpdate::codec().decode(&mut i)?;
        assert_eq!(i.remaining(), 0);
        Ok(p)
    }

    #[test]
    fn 动作的集合按编号排() {
        use PlayerInfoAction::*;
        let set = PlayerInfoActions::of(&[UpdateHat, AddPlayer, UpdateLatency]);
        assert_eq!(set.iter().collect::<Vec<_>>(), [AddPlayer, UpdateLatency, UpdateHat]);
        assert_eq!(set.0, 0b1001_0001);
        assert!(set.contains(UpdateLatency) && !set.contains(UpdateListed));
        assert_eq!(PlayerInfoActions::ALL.iter().count(), PlayerInfoAction::ALL.len());
        assert_eq!(PlayerInfoActions::of(PlayerInfoAction::ALL), PlayerInfoActions::ALL);
    }

    #[test]
    fn 只写动作里有的字段() {
        let id = Uuid(0x0102_0304_0506_0708_090a_0b0c_0d0e_0f10);
        // 动作里只有延迟：名字、模式这些填了也不上线，解出来是默认值。
        let p = ClientboundPlayerInfoUpdate {
            actions: PlayerInfoActions::of(&[PlayerInfoAction::UpdateLatency]),
            entries: vec![PlayerInfoEntry {
                profile: Some(GameProfile { id, name: "Alex".into(), properties: vec![] }),
                listed: true,
                latency: 5,
                game_mode: GameType::Creative,
                ..PlayerInfoEntry::new(id)
            }],
        };
        let bytes = encode(&p).unwrap();
        let mut want = vec![1 << 4, 1];
        want.extend(1u8..=16);
        want.push(5);
        assert_eq!(bytes, want);
        let back = decode(&bytes).unwrap();
        assert_eq!(back.entries, [PlayerInfoEntry { latency: 5, ..PlayerInfoEntry::new(id) }]);
        assert!(back.new_entries().is_empty());
    }

    #[test]
    fn 加人时档案的_id_取这一项的() {
        let p = GameProfile::offline("Alex");
        let ok = ClientboundPlayerInfoUpdate {
            actions: PlayerInfoActions::of(&[PlayerInfoAction::AddPlayer]),
            entries: vec![PlayerInfoEntry { profile: Some(p.clone()), ..PlayerInfoEntry::new(p.id) }],
        };
        let back = decode(&encode(&ok).unwrap()).unwrap();
        assert_eq!(back, ok);
        assert_eq!(back.new_entries().len(), 1);

        let missing = ClientboundPlayerInfoUpdate { entries: vec![PlayerInfoEntry::new(p.id)], ..ok.clone() };
        assert!(encode(&missing).is_err());
        let other = ClientboundPlayerInfoUpdate {
            entries: vec![PlayerInfoEntry { profile: Some(p.clone()), ..PlayerInfoEntry::new(Uuid(1)) }],
            ..ok
        };
        assert!(encode(&other).is_err());
    }

    #[test]
    fn 聊天会话只能是没有() {
        let p = ClientboundPlayerInfoUpdate {
            actions: PlayerInfoActions::of(&[PlayerInfoAction::InitializeChat]),
            entries: vec![PlayerInfoEntry::new(Uuid(7))],
        };
        let mut bytes = encode(&p).unwrap();
        assert_eq!(bytes.len(), 2 + 16 + 1);
        assert_eq!(decode(&bytes).unwrap(), p);
        *bytes.last_mut().unwrap() = 1;
        assert!(decode(&bytes).is_err());
    }

    #[test]
    fn 项数超过上限是错误() {
        let mut o = FriendlyByteBuf::new();
        o.write_byte(0);
        o.write_var_int(MAX_PLAYER_INFO_ENTRIES as i32 + 1);
        o.write_bytes(&vec![0; (MAX_PLAYER_INFO_ENTRIES + 1) * 16]);
        assert!(decode(o.as_slice()).is_err());
    }

    #[test]
    fn 聊天消息最长_256_个字符() {
        let c = ServerboundChat::codec();
        let mut o = FriendlyByteBuf::new();
        assert!(c.encode(&mut o, &ServerboundChat { message: "好".repeat(MAX_CHAT_LENGTH), time_stamp: 0 }).is_ok());
        assert!(c.encode(&mut o, &ServerboundChat { message: "好".repeat(MAX_CHAT_LENGTH + 1), time_stamp: 0 }).is_err());
    }
}
