//! 进出世界：登录、重生、出生点。

use world::id::Identifier;

use super::testing::{Sample, c2s, s2c};
use super::types::*;
use super::AddGamePacket;
use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
use crate::codec::StreamCodec;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};

const CONTROL: PacketSpec = PacketSpec::on(PacketChannel::Control);

/// 照 `CommonPlayerSpawnInfo`：进世界和重生都带的那一段。
#[derive(Clone, Debug, PartialEq)]
pub struct CommonPlayerSpawnInfo {
    /// `dimension_type` 注册表里的名字。
    pub dimension_type: Identifier,
    pub dimension: Identifier,
    /// 种子的散列，只给群系的噪声用。
    pub seed: i64,
    pub game_type: GameType,
    pub previous_game_type: Option<GameType>,
    pub is_debug: bool,
    pub is_flat: bool,
    pub last_death_location: Option<GlobalPos>,
    pub portal_cooldown: i32,
    pub sea_level: i32,
}

pub const COMMON_PLAYER_SPAWN_INFO: CommonPlayerSpawnInfoCodec = CommonPlayerSpawnInfoCodec;

#[derive(Clone, Copy, Debug)]
pub struct CommonPlayerSpawnInfoCodec;

impl StreamCodec for CommonPlayerSpawnInfoCodec {
    type Value = CommonPlayerSpawnInfo;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &CommonPlayerSpawnInfo) -> Result<(), CodecError> {
        o.write_identifier(v.dimension_type)?;
        o.write_identifier(v.dimension)?;
        o.write_long(v.seed);
        GAME_TYPE.encode(o, &v.game_type)?;
        optional(GAME_TYPE).encode(o, &v.previous_game_type)?;
        o.write_bool(v.is_debug);
        o.write_bool(v.is_flat);
        optional(GLOBAL_POS).encode(o, &v.last_death_location)?;
        o.write_var_int(v.portal_cooldown);
        o.write_var_int(v.sea_level);
        Ok(())
    }

    fn decode(&self, i: &mut ByteReader) -> Result<CommonPlayerSpawnInfo, CodecError> {
        Ok(CommonPlayerSpawnInfo {
            dimension_type: i.read_identifier()?,
            dimension: i.read_identifier()?,
            seed: i.read_long()?,
            game_type: GAME_TYPE.decode(i)?,
            previous_game_type: optional(GAME_TYPE).decode(i)?,
            is_debug: i.read_bool()?,
            is_flat: i.read_bool()?,
            last_death_location: optional(GLOBAL_POS).decode(i)?,
            portal_cooldown: i.read_var_int()?,
            sea_level: i.read_var_int()?,
        })
    }
}

game_packet! {
    /// 进世界。照 `ClientboundLoginPacket`。
    "minecraft:login" ClientboundLogin {
        player_id: i32 = INT,
        hardcore: bool = BOOL,
        levels: Vec<Identifier> = list(IDENTIFIER),
        max_players: i32 = VAR_INT,
        chunk_radius: i32 = VAR_INT,
        simulation_distance: i32 = VAR_INT,
        reduced_debug_info: bool = BOOL,
        show_death_screen: bool = BOOL,
        do_limited_crafting: bool = BOOL,
        common_player_spawn_info: CommonPlayerSpawnInfo = COMMON_PLAYER_SPAWN_INFO,
        online_mode: bool = BOOL,
        enforces_secure_chat: bool = BOOL,
    }
}

game_packet! {
    /// 重生或换维度。`data_to_keep` 是 [`ClientboundRespawn::KEEP_ATTRIBUTE_MODIFIERS`] 等标志。
    "minecraft:respawn" ClientboundRespawn {
        common_player_spawn_info: CommonPlayerSpawnInfo = COMMON_PLAYER_SPAWN_INFO,
        data_to_keep: u8 = flags(ClientboundRespawn::KEEP_ALL_DATA),
    }
}

impl ClientboundRespawn {
    pub const KEEP_ATTRIBUTE_MODIFIERS: u8 = 1;
    pub const KEEP_ENTITY_DATA: u8 = 2;
    pub const KEEP_ALL_DATA: u8 = 3;

    pub fn should_keep(&self, mask: u8) -> bool {
        self.data_to_keep & mask != 0
    }
}

/// 照 `LevelData.RespawnData`。
#[derive(Clone, Debug, PartialEq)]
pub struct RespawnData {
    pub global_pos: GlobalPos,
    pub yaw: f32,
    pub pitch: f32,
}

fn respawn_data() -> impl StreamCodec<Value = RespawnData> {
    crate::codec::of(
        |o, v: &RespawnData| {
            GLOBAL_POS.encode(o, &v.global_pos)?;
            o.write_float(v.yaw);
            o.write_float(v.pitch);
            Ok(())
        },
        |i| Ok(RespawnData { global_pos: GLOBAL_POS.decode(i)?, yaw: i.read_float()?, pitch: i.read_float()? }),
    )
}

game_packet! {
    /// 世界的出生点。
    "minecraft:set_default_spawn_position" ClientboundSetDefaultSpawnPosition {
        respawn_data: RespawnData = respawn_data(),
    }
}

game_packet! {
    "minecraft:set_simulation_distance" ClientboundSetSimulationDistance {
        simulation_distance: i32 = VAR_INT,
    }
}

wire_enum! {
    /// 照 `ServerboundClientCommandPacket.Action`。
    ClientCommandAction / ClientCommandActionCodec { PerformRespawn, RequestStats, RequestGameruleValues }
}

game_packet! {
    /// 死亡界面点了重生等。
    "minecraft:client_command" ServerboundClientCommand {
        action: ClientCommandAction = ClientCommandActionCodec,
    }
}

game_packet! {
    /// 客户端加载完世界，可以开始动了。
    "minecraft:player_loaded" ServerboundPlayerLoaded {}
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundLogin>(CONTROL.fence())
        .add::<ClientboundRespawn>(CONTROL.fence())
        .add::<ClientboundSetDefaultSpawnPosition>(CONTROL)
        .add::<ClientboundSetSimulationDistance>(CONTROL)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ServerboundClientCommand>(CONTROL).add::<ServerboundPlayerLoaded>(CONTROL)
}

pub(super) fn samples() -> Vec<Sample> {
    let id = |s: &str| Identifier::parse(s).expect("写死的名字");
    let info = CommonPlayerSpawnInfo {
        dimension_type: id("minecraft:overworld"),
        dimension: id("minecraft:overworld"),
        seed: -77,
        game_type: GameType::Survival,
        previous_game_type: Some(GameType::Creative),
        is_debug: false,
        is_flat: true,
        last_death_location: Some(GlobalPos { dimension: id("minecraft:overworld"), pos: [-30_000_000, -64, 29_999_999] }),
        portal_cooldown: 300,
        sea_level: 63,
    };
    let bare = CommonPlayerSpawnInfo { previous_game_type: None, last_death_location: None, ..info.clone() };
    vec![
        s2c(ClientboundLogin {
            player_id: 7,
            hardcore: false,
            levels: vec![id("minecraft:overworld")],
            max_players: 20,
            chunk_radius: 12,
            simulation_distance: 10,
            reduced_debug_info: false,
            show_death_screen: true,
            do_limited_crafting: false,
            common_player_spawn_info: info.clone(),
            online_mode: false,
            enforces_secure_chat: false,
        }),
        s2c(ClientboundRespawn { common_player_spawn_info: bare, data_to_keep: ClientboundRespawn::KEEP_ALL_DATA }),
        s2c(ClientboundSetDefaultSpawnPosition {
            respawn_data: RespawnData { global_pos: info.last_death_location.clone().unwrap(), yaw: 90.0, pitch: -12.5 },
        }),
        s2c(ClientboundSetSimulationDistance { simulation_distance: 10 }),
        c2s(ServerboundClientCommand { action: ClientCommandAction::PerformRespawn }),
        c2s(ServerboundPlayerLoaded {}),
    ]
}
