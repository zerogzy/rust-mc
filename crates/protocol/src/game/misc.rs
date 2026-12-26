//! 其余零碎的包：实体的动作和属性、改玩家自己的、挖掘裂纹、群系、光照、停声音、服务器信息。

use net::Bytes;
use world::id::Identifier;

use super::AddGamePacket;
use super::chunk::{ClientboundLightUpdatePacketData, LIGHT_LAYER_SIZE, MAX_CHUNK_BUFFER, light_data};
use super::player::{POSITION_AND_ROTATION, PositionAndRotation};
use super::testing::{Sample, c2s, s2c};
use super::types::*;
use crate::codec::StreamCodec;
use crate::component::Component;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};
use crate::uuid::Uuid;

const ENTITY: PacketSpec = PacketSpec::on(PacketChannel::Entity);
const ACTION: PacketSpec = PacketSpec::on(PacketChannel::PlayerAction);
const CHUNK: PacketSpec = PacketSpec::on(PacketChannel::Chunk);
const WORLD: PacketSpec = PacketSpec::on(PacketChannel::World);

/// 一个包最多几条属性，照 `ClientboundUpdateAttributesPacket`。
pub const MAX_ATTRIBUTES: usize = 128;
/// 一条属性最多几个修饰。原版没有上限。
pub const MAX_ATTRIBUTE_MODIFIERS: usize = 1024;
/// 一次最多重发多少个区块的群系。
pub const MAX_BIOME_CHUNKS: usize = 16384;
/// 一个采样最多几个数。原版现在是 4 个（`TpsDebugDimensions`）。
pub const MAX_DEBUG_SAMPLE: usize = 64;
/// 服务器图标（PNG）最多多少字节。
pub const MAX_SERVER_ICON: usize = 1 << 20;
/// 同时最多几个后处理效果。
pub const MAX_POST_EFFECTS: usize = 1024;

// ---------- 实体 ----------

wire_enum! {
    /// 照 `ClientboundAnimatePacket` 的常量。挥手在 26.3 里是 [`ClientboundSwingAnimation`]。
    AnimateAction / AnimateActionCodec { WakeUp, CriticalHit, MagicCriticalHit }
}

game_packet! {
    /// 实体起床，或者冒暴击的粒子。
    "minecraft:animate" ClientboundAnimate {
        id: i32 = VAR_INT,
        action: AnimateAction = AnimateActionCodec,
    }
}

wire_enum! {
    /// 照 `SwingAnimationType`。
    SwingAnimationType / SwingAnimationTypeCodec { None, Whack, Stab }
}

wire_struct! {
    /// 照 `SwingAnimation`。
    SwingAnimation / swing_animation {
        ty: SwingAnimationType = SwingAnimationTypeCodec,
        /// 几刻挥完。
        duration: i32 = VAR_INT,
    }
}

game_packet! {
    "minecraft:swing_animation" ClientboundSwingAnimation {
        entity_id: i32 = VAR_INT,
        hand: InteractionHand = INTERACTION_HAND,
        animation: SwingAnimation = swing_animation(),
    }
}

wire_enum! {
    /// 照 `AttributeModifier.Operation`。
    AttributeOperation / AttributeOperationCodec { AddValue, AddMultipliedBase, AddMultipliedTotal }
}

wire_struct! {
    /// 照 `AttributeModifier`。
    AttributeModifier / attribute_modifier {
        id: Identifier = IDENTIFIER,
        amount: f64 = DOUBLE,
        operation: AttributeOperation = AttributeOperationCodec,
    }
}

wire_struct! {
    /// 照 `ClientboundUpdateAttributesPacket.AttributeSnapshot`。
    AttributeSnapshot / attribute_snapshot {
        /// `attribute` 注册表里的编号。
        attribute: u32 = VAR_U32,
        base: f64 = DOUBLE,
        modifiers: Vec<AttributeModifier> = list_max(attribute_modifier(), MAX_ATTRIBUTE_MODIFIERS),
    }
}

game_packet! {
    "minecraft:update_attributes" ClientboundUpdateAttributes {
        entity_id: i32 = VAR_INT,
        attributes: Vec<AttributeSnapshot> = list_max(attribute_snapshot(), MAX_ATTRIBUTES),
    }
    size(p) { 16 + p.attributes.iter().map(|a| 12 + a.modifiers.len() * 40).sum::<usize>() }
}

game_packet! {
    /// 火球这类弹射物的加速度。
    "minecraft:projectile_power" ClientboundProjectilePower {
        id: i32 = VAR_INT,
        acceleration_power: f64 = DOUBLE,
    }
}

game_packet! {
    /// 从哪个实体的眼睛看。
    "minecraft:set_camera" ClientboundSetCamera {
        camera_id: i32 = VAR_INT,
    }
}

game_packet! {
    /// 跟着一个实体走的声音。
    "minecraft:sound_entity" ClientboundSoundEntity {
        sound: SoundHolder = SOUND_HOLDER,
        source: SoundSource = SOUND_SOURCE,
        id: i32 = VAR_INT,
        volume: f32 = FLOAT,
        pitch: f32 = FLOAT,
        seed: i64 = LONG,
    }
}

// ---------- 玩家自己 ----------

game_packet! {
    "minecraft:set_experience" ClientboundSetExperience {
        /// 这一级走了多少，0 到 1。
        experience_progress: f32 = FLOAT,
        experience_level: i32 = VAR_INT,
        total_experience: i32 = VAR_INT,
    }
}

game_packet! {
    /// 一组物品多少刻不能用；0 是马上能用。
    "minecraft:cooldown" ClientboundCooldown {
        cooldown_group: Identifier = IDENTIFIER,
        duration: i32 = VAR_INT,
    }
}

wire_enum! {
    /// 照 `EntityAnchorArgument.Anchor`。
    EntityAnchor / EntityAnchorCodec { Feet, Eyes }
}

wire_struct! {
    /// 看着的那个实体。
    LookAtEntity / look_at_entity {
        entity: i32 = VAR_INT,
        to_anchor: EntityAnchor = EntityAnchorCodec,
    }
}

game_packet! {
    /// 把玩家的头转过去看一个地方。
    "minecraft:player_look_at" ClientboundPlayerLookAt {
        from_anchor: EntityAnchor = EntityAnchorCodec,
        /// 看哪一点；看实体的，客户端找不到那个实体时用它。
        position: Vec3 = VEC3,
        at_entity: Option<LookAtEntity> = optional(look_at_entity()),
    }
}

game_packet! {
    "minecraft:player_rotation" ClientboundPlayerRotation {
        y_rot: f32 = FLOAT,
        /// 是在现在的朝向上加。
        relative_y: bool = BOOL,
        x_rot: f32 = FLOAT,
        relative_x: bool = BOOL,
    }
}

game_packet! {
    /// 服务端不认玩家驾驶的载具走到的地方，拉回来。
    "minecraft:move_vehicle" ClientboundMoveVehicle {
        moving_to: PositionAndRotation = POSITION_AND_ROTATION,
    }
}

game_packet! {
    /// 打开马、骆驼、鹦鹉螺这类坐骑的界面。
    "minecraft:mount_screen_open" ClientboundMountScreenOpen {
        container_id: i32 = VAR_INT,
        /// 箱子有几列。
        inventory_columns: i32 = VAR_INT,
        entity_id: i32 = VAR_INT,
    }
}

game_packet! {
    /// 脱离战斗。原版客户端不处理。
    "minecraft:player_combat_end" ClientboundPlayerCombatEnd {
        /// 打了多少刻。
        duration: i32 = VAR_INT,
    }
}

game_packet! {
    /// 进入战斗。原版客户端不处理。
    "minecraft:player_combat_enter" ClientboundPlayerCombatEnter {}
}

game_packet! {
    /// 合成器的一格开关了。
    "minecraft:container_slot_state_changed" ServerboundContainerSlotStateChanged {
        slot_id: i32 = VAR_INT,
        container_id: i32 = VAR_INT,
        new_state: bool = BOOL,
    }
}

game_packet! {
    /// 旁观者左键：附身到一个实体，空着是没点中。
    "minecraft:spectator_action" ServerboundSpectatorAction {
        spectate_entity_id: Option<i32> = optional(VAR_INT),
    }
}

game_packet! {
    /// 旁观者在菜单里选了传送到谁那里。
    "minecraft:teleport_to_entity" ServerboundTeleportToEntity {
        uuid: Uuid = UUID,
    }
}

// ---------- 区块 ----------

game_packet! {
    /// 别人挖方块的裂纹。
    "minecraft:block_destruction" ClientboundBlockDestruction {
        /// 谁在挖。同一个编号只有一处裂纹。
        id: i32 = VAR_INT,
        pos: BlockPos = BLOCK_POS,
        /// 0 到 9，别的数是去掉裂纹。
        progress: u8 = BYTE,
    }
}

wire_struct! {
    /// 照 `ClientboundChunksBiomesPacket.ChunkBiomeData`。
    ChunkBiomeData / chunk_biome_data {
        pos: ChunkPos = CHUNK_POS,
        /// 各个分段的群系，怎么编由 `game` 定。
        buffer: Bytes = bytes(MAX_CHUNK_BUFFER),
    }
}

game_packet! {
    /// 群系改了（`/fillbiome`），方块没变。
    "minecraft:chunks_biomes" ClientboundChunksBiomes {
        chunk_biome_data: Vec<ChunkBiomeData> = list_max(chunk_biome_data(), MAX_BIOME_CHUNKS),
    }
    size(p) { 16 + p.chunk_biome_data.iter().map(|c| 12 + c.buffer.len()).sum::<usize>() }
}

game_packet! {
    /// 只有光照变了的那几段。
    "minecraft:light_update" ClientboundLightUpdate {
        x: i32 = VAR_INT,
        z: i32 = VAR_INT,
        light_data: ClientboundLightUpdatePacketData = light_data(),
    }
    size(p) { 16 + p.light_data.size() }
}

// ---------- 世界和服务器 ----------

game_packet! {
    /// 停声音：两个都空着全停，给了的都要对上才停。
    "minecraft:stop_sound" ClientboundStopSound {
        source: Option<SoundSource> = optional(SOUND_SOURCE),
        name: Option<Identifier> = optional(IDENTIFIER),
    }
}

wire_enum! {
    /// 照 `RemoteDebugSampleType`。
    RemoteDebugSampleType / RemoteDebugSampleTypeCodec { TickTime }
}

game_packet! {
    /// 服务器一刻花的时间，画 F3 的图用。
    "minecraft:debug_sample" ClientboundDebugSample {
        /// 纳秒。
        sample: Vec<i64> = long_array(MAX_DEBUG_SAMPLE),
        debug_sample_type: RemoteDebugSampleType = RemoteDebugSampleTypeCodec,
    }
    size(p) { 16 + p.sample.len() * 8 }
}

game_packet! {
    /// 服务器的介绍和图标，进来以后更新服务器列表用。
    "minecraft:server_data" ClientboundServerData {
        motd: Component = COMPONENT,
        /// PNG。
        icon_bytes: Option<Bytes> = optional(bytes(MAX_SERVER_ICON)),
    }
    size(p) { 64 + p.icon_bytes.as_ref().map_or(0, |i| i.len()) }
}

game_packet! {
    /// 现在开着哪些后处理效果，整份换掉。
    "minecraft:post_effects" ClientboundPostEffects {
        post_effects: Vec<Identifier> = list_max(IDENTIFIER, MAX_POST_EFFECTS),
    }
    size(p) { 16 + p.post_effects.len() * 32 }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundAnimate>(ENTITY)
        .add::<ClientboundSwingAnimation>(ENTITY)
        .add::<ClientboundUpdateAttributes>(ENTITY)
        .add::<ClientboundProjectilePower>(ENTITY)
        // 指着的实体要先到，所以和 `add_entity` 一条（design.md D4）。
        .add::<ClientboundSetCamera>(ENTITY)
        .add::<ClientboundSoundEntity>(ENTITY)
        .add::<ClientboundSetExperience>(ACTION)
        .add::<ClientboundCooldown>(ACTION)
        .add::<ClientboundPlayerLookAt>(ACTION)
        .add::<ClientboundPlayerRotation>(ACTION)
        .add::<ClientboundMoveVehicle>(ACTION)
        .add::<ClientboundMountScreenOpen>(ACTION)
        .add::<ClientboundPlayerCombatEnd>(WORLD)
        .add::<ClientboundPlayerCombatEnter>(WORLD)
        .add::<ClientboundBlockDestruction>(WORLD)
        .add::<ClientboundChunksBiomes>(CHUNK.compress())
        .add::<ClientboundLightUpdate>(CHUNK.compress())
        .add::<ClientboundStopSound>(WORLD)
        .add::<ClientboundDebugSample>(WORLD)
        .add::<ClientboundServerData>(WORLD)
        .add::<ClientboundPostEffects>(WORLD)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ServerboundContainerSlotStateChanged>(ACTION)
        .add::<ServerboundSpectatorAction>(ACTION)
        .add::<ServerboundTeleportToEntity>(ACTION)
}

pub(super) fn samples() -> Vec<Sample> {
    let id = |s: &str| Identifier::parse(s).expect("写死的名字");
    let modifier = |operation| AttributeModifier { id: id("minecraft:sprinting"), amount: -0.3, operation };
    vec![
        s2c(ClientboundAnimate { id: i32::MAX, action: AnimateAction::MagicCriticalHit }),
        s2c(ClientboundSwingAnimation {
            entity_id: 300,
            hand: InteractionHand::OffHand,
            animation: SwingAnimation { ty: SwingAnimationType::Stab, duration: 6 },
        }),
        s2c(ClientboundUpdateAttributes {
            entity_id: 7,
            attributes: vec![
                AttributeSnapshot {
                    attribute: 21,
                    base: 0.1,
                    modifiers: vec![
                        modifier(AttributeOperation::AddValue),
                        modifier(AttributeOperation::AddMultipliedBase),
                        modifier(AttributeOperation::AddMultipliedTotal),
                    ],
                },
                AttributeSnapshot { attribute: 0, base: f64::MAX, modifiers: vec![] },
            ],
        }),
        s2c(ClientboundUpdateAttributes { entity_id: 7, attributes: vec![] }),
        s2c(ClientboundProjectilePower { id: 7, acceleration_power: 0.1 }),
        s2c(ClientboundSetCamera { camera_id: 7 }),
        s2c(ClientboundSoundEntity {
            sound: SoundHolder::Reference(1500),
            source: SoundSource::Ui,
            id: 7,
            volume: 1.0,
            pitch: 0.5,
            seed: i64::MIN,
        }),
        s2c(ClientboundSetExperience { experience_progress: 0.25, experience_level: 30, total_experience: i32::MAX }),
        s2c(ClientboundCooldown { cooldown_group: id("minecraft:ender_pearl"), duration: 20 }),
        s2c(ClientboundPlayerLookAt {
            from_anchor: EntityAnchor::Eyes,
            position: [-3e7, 64.5, 3e7],
            at_entity: Some(LookAtEntity { entity: 7, to_anchor: EntityAnchor::Feet }),
        }),
        s2c(ClientboundPlayerLookAt { from_anchor: EntityAnchor::Feet, position: [0.0; 3], at_entity: None }),
        s2c(ClientboundPlayerRotation { y_rot: -180.0, relative_y: true, x_rot: 90.0, relative_x: false }),
        s2c(ClientboundMoveVehicle {
            moving_to: PositionAndRotation { position: [-0.5, -64.0, 1e7], y_rot: 359.0, x_rot: -90.0 },
        }),
        s2c(ClientboundMountScreenOpen { container_id: 100, inventory_columns: 5, entity_id: 300 }),
        s2c(ClientboundPlayerCombatEnd { duration: 1200 }),
        s2c(ClientboundPlayerCombatEnter {}),
        s2c(ClientboundBlockDestruction { id: 7, pos: [-1, -64, 29_999_999], progress: 255 }),
        s2c(ClientboundChunksBiomes {
            chunk_biome_data: vec![
                ChunkBiomeData { pos: [-1, 2], buffer: Bytes::from_static(&[0, 1, 2, 3]) },
                ChunkBiomeData { pos: [1_875_000, -1_875_000], buffer: Bytes::new() },
            ],
        }),
        s2c(ClientboundChunksBiomes { chunk_biome_data: vec![] }),
        s2c(ClientboundLightUpdate {
            x: -3,
            z: 1_875_000,
            light_data: ClientboundLightUpdatePacketData {
                sky_y_mask: vec![0b10],
                block_y_mask: vec![],
                empty_sky_y_mask: vec![],
                empty_block_y_mask: vec![-1],
                sky_updates: vec![Bytes::from(vec![0xf0; LIGHT_LAYER_SIZE])],
                block_updates: vec![],
            },
        }),
        s2c(ClientboundStopSound { source: Some(SoundSource::Music), name: Some(id("minecraft:music.game")) }),
        s2c(ClientboundStopSound { source: None, name: None }),
        s2c(ClientboundDebugSample {
            sample: vec![50_000_000, 0, i64::MAX, -1],
            debug_sample_type: RemoteDebugSampleType::TickTime,
        }),
        s2c(ClientboundServerData {
            motd: Component::literal("一台服务器"),
            icon_bytes: Some(Bytes::from_static(b"\x89PNG")),
        }),
        s2c(ClientboundServerData { motd: Component::literal(""), icon_bytes: None }),
        s2c(ClientboundPostEffects { post_effects: vec![id("minecraft:creeper"), id("minecraft:invert")] }),
        s2c(ClientboundPostEffects { post_effects: vec![] }),
        c2s(ServerboundContainerSlotStateChanged { slot_id: 8, container_id: 100, new_state: true }),
        c2s(ServerboundSpectatorAction { spectate_entity_id: Some(i32::MAX) }),
        c2s(ServerboundSpectatorAction { spectate_entity_id: None }),
        c2s(ServerboundTeleportToEntity { uuid: Uuid(u128::MAX) }),
    ]
}
