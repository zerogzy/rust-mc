//! 实体：出现和消失、移动、同步数据、装备、事件、骑乘、药水效果。只有下行包。

use net::Bytes;

use super::testing::{Sample, s2c};
use super::types::*;
use super::AddGamePacket;
use crate::buf::CodecError;
use crate::codec::{StreamCodec, of};
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};
use crate::uuid::Uuid;
use world::id::Identifier;

const ENTITY: PacketSpec = PacketSpec::on(PacketChannel::Entity);
/// 移动、朝向、速度：丢了下一个会盖掉它。
const UNRELIABLE: PacketSpec = PacketSpec::on(PacketChannel::Unreliable);

/// 一个包最多带多少个实体编号（移除、乘客）。原版没有上限，多了由发的一侧拆开。
pub const MAX_ENTITY_IDS: usize = 65536;
/// 一个包最多带多少项同步数据。编号是一个字节，不会比这多。
pub const MAX_DATA_VALUES: usize = 256;
/// 一条分步路径最多多少步。原版没有上限。
pub const MAX_PATH_STEPS: usize = 256;

game_packet! {
    /// 实体进了视野。照 `ClientboundAddEntityPacket`。
    "minecraft:add_entity" ClientboundAddEntity {
        id: i32 = VAR_INT,
        uuid: Uuid = UUID,
        /// `entity_type` 注册表里的编号。
        ty: u32 = VAR_U32,
        /// 原版的 `x`、`y`、`z`。
        pos: Vec3 = VEC3,
        movement: Vec3 = VEC3,
        x_rot: f32 = FLOAT,
        y_rot: f32 = FLOAT,
        y_head_rot: f32 = FLOAT,
        /// 含义随实体类型变（掉落的方块是方块状态，弹射物是主人的编号）。
        data: i32 = VAR_INT,
    }
}

game_packet! {
    /// 实体出了视野或没了。
    "minecraft:remove_entities" ClientboundRemoveEntities {
        entity_ids: Vec<i32> = list_max(VAR_INT, MAX_ENTITY_IDS),
    }
    size(p) { 8 + p.entity_ids.len() * 5 }
}

game_packet! {
    /// 实体挪了一点。照 `ClientboundMoveEntityPacket.Pos`，`delta` 是相对上一次发的位置。
    "minecraft:move_entity_pos" ClientboundMoveEntityPos {
        entity_id: i32 = VAR_INT,
        delta: Vec3 = VEC3,
        on_ground: bool = BOOL,
    }
}

game_packet! {
    /// 照 `ClientboundMoveEntityPacket.PosRot`。
    "minecraft:move_entity_pos_rot" ClientboundMoveEntityPosRot {
        entity_id: i32 = VAR_INT,
        delta: Vec3 = VEC3,
        y_rot: f32 = FLOAT,
        x_rot: f32 = FLOAT,
        on_ground: bool = BOOL,
    }
}

game_packet! {
    /// 照 `ClientboundMoveEntityPacket.Rot`。
    "minecraft:move_entity_rot" ClientboundMoveEntityRot {
        entity_id: i32 = VAR_INT,
        y_rot: f32 = FLOAT,
        x_rot: f32 = FLOAT,
        on_ground: bool = BOOL,
    }
}

game_packet! {
    /// 把实体放到一个位置，`relatives` 里的项相对它现在的值。
    "minecraft:teleport_entity" ClientboundTeleportEntity {
        id: i32 = VAR_INT,
        change: PositionMoveRotation = POSITION_MOVE_ROTATION,
        relatives: Relative = RELATIVE_SET,
        on_ground: bool = BOOL,
    }
}

/// 照 `PositionStep`：路径上的一步。
#[derive(Clone, Debug, PartialEq)]
pub struct PositionStep {
    pub position: Vec3,
    pub tick_offset: i32,
}

/// 照 `PositionPath`：实体这一段时间走到哪。
#[derive(Clone, Debug, PartialEq)]
pub enum PositionPath {
    Linear(Vec3),
    /// 至少一步（原版拿最后一步当终点，空的会抛异常）。
    Stepped(Vec<PositionStep>),
}

impl PositionPath {
    /// 照 `endPosition`。空的 `Stepped` 编不出来也解不出来，这里给 `None`。
    pub fn end_position(&self) -> Option<Vec3> {
        match self {
            PositionPath::Linear(p) => Some(*p),
            PositionPath::Stepped(steps) => steps.last().map(|s| s.position),
        }
    }
}

/// 类型编号照 `PositionPath.Type`：0 直线，1 分步。原版把没见过的编号当 0，这里算错误。
pub fn position_path() -> impl StreamCodec<Value = PositionPath> {
    of(
        |o, v: &PositionPath| match v {
            PositionPath::Linear(p) => {
                o.write_var_int(0);
                VEC3.encode(o, p)
            }
            PositionPath::Stepped(steps) => {
                if steps.is_empty() || steps.len() > MAX_PATH_STEPS {
                    return Err(CodecError(format!("分步路径有 {} 步，要 1 到 {MAX_PATH_STEPS}", steps.len())));
                }
                o.write_var_int(1);
                o.write_count(steps.len())?;
                for s in steps {
                    VEC3.encode(o, &s.position)?;
                    o.write_var_int(s.tick_offset);
                }
                Ok(())
            }
        },
        |i| match i.read_var_int()? {
            0 => Ok(PositionPath::Linear(VEC3.decode(i)?)),
            1 => {
                let n = i.read_count_max(MAX_PATH_STEPS)?;
                if n == 0 {
                    return Err(CodecError::new("分步路径是空的"));
                }
                let mut steps = Vec::with_capacity(n);
                for _ in 0..n {
                    steps.push(PositionStep { position: VEC3.decode(i)?, tick_offset: i.read_var_int()? });
                }
                Ok(PositionPath::Stepped(steps))
            }
            n => Err(CodecError(format!("PositionPath 没有第 {n} 种"))),
        },
    )
}

game_packet! {
    /// 实体的绝对位置，定期发和差值太大时发。走可靠通道：它是纠正位置用的。
    "minecraft:entity_position_sync" ClientboundEntityPositionSync {
        id: i32 = VAR_INT,
        position: PositionPath = position_path(),
        y_rot: f32 = FLOAT,
        x_rot: f32 = FLOAT,
        on_ground: bool = BOOL,
    }
    size(p) {
        match &p.position {
            PositionPath::Linear(_) => 48,
            PositionPath::Stepped(steps) => 24 + steps.len() * 29,
        }
    }
}

/// 照 `SynchedEntityData.DataValue`：一项实体同步数据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataValue {
    /// 这一项在实体上的编号，最大 [`DataValue::MAX_ID`]。
    pub id: u8,
    /// `EntityDataSerializers` 里的编号。
    pub serializer: u32,
    /// 值，怎么编由用它的一侧按 `serializer` 定。
    pub value: Bytes,
}

impl DataValue {
    /// 照 `SynchedEntityData.MAX_ID_VALUE`：255 在原版是结束符，不能当编号。
    pub const MAX_ID: u8 = 254;
    /// 只有装着东西的大物品用这个编号，别的同步数据仍限 2 MiB。
    pub const LARGE_ITEM: u32 = 256;
}

pub fn data_value() -> impl StreamCodec<Value = DataValue> {
    let check = |id: u8| match id {
        0..=DataValue::MAX_ID => Ok(id),
        _ => Err(CodecError(format!("同步数据的编号 {id} 超过 {}", DataValue::MAX_ID))),
    };
    of(
        move |o, v: &DataValue| {
            o.write_byte(check(v.id)?);
            VAR_U32.encode(o, &v.serializer)?;
            if v.serializer == DataValue::LARGE_ITEM { bytes(8 << 20).encode(o, &v.value) } else { DATA.encode(o, &v.value) }
        },
        move |i| {
            let id = check(i.read_byte()?)?;
            let serializer = VAR_U32.decode(i)?;
            let value = if serializer == DataValue::LARGE_ITEM { bytes(8 << 20).decode(i)? } else { DATA.decode(i)? };
            Ok(DataValue { id, serializer, value })
        },
    )
}

game_packet! {
    /// 实体的同步数据变了的那几项。原版用 0xff 结尾，这里带个数。
    "minecraft:set_entity_data" ClientboundSetEntityData {
        id: i32 = VAR_INT,
        packed_items: Vec<DataValue> = list_max(data_value(), MAX_DATA_VALUES),
    }
    size(p) { 8 + p.packed_items.iter().map(|v| 12 + v.value.len()).sum::<usize>() }
}

game_packet! {
    /// 实体的速度。
    "minecraft:set_entity_motion" ClientboundSetEntityMotion {
        id: i32 = VAR_INT,
        movement: Vec3 = VEC3,
    }
}

fn equipment() -> impl StreamCodec<Value = (EquipmentSlot, ItemStack)> {
    of(
        |o, v: &(EquipmentSlot, ItemStack)| {
            EQUIPMENT_SLOT.encode(o, &v.0)?;
            ITEM_STACK.encode(o, &v.1)
        },
        |i| Ok((EQUIPMENT_SLOT.decode(i)?, ITEM_STACK.decode(i)?)),
    )
}

game_packet! {
    /// 实体身上的装备变了。原版用槽位字节的最高位表示后面还有，这里带个数。
    "minecraft:set_equipment" ClientboundSetEquipment {
        entity: i32 = VAR_INT,
        slots: Vec<(EquipmentSlot, ItemStack)> = list_max(equipment(), ClientboundSetEquipment::MAX_SLOTS),
    }
    size(p) { 8 + p.slots.iter().map(|(_, s)| 5 + s.wire_bound()).sum::<usize>() }
}

impl ClientboundSetEquipment {
    /// 每个槽位最多出现一次就够了。
    pub const MAX_SLOTS: usize = EquipmentSlot::ALL.len();
}

game_packet! {
    /// 头的朝向。
    "minecraft:rotate_head" ClientboundRotateHead {
        entity_id: i32 = VAR_INT,
        y_head_rot: f32 = FLOAT,
    }
}

game_packet! {
    /// 实体事件（受伤、死亡、爱心粒子等），`event_id` 照 `EntityEvent`。
    "minecraft:entity_event" ClientboundEntityEvent {
        entity_id: i32 = VAR_INT,
        event_id: u8 = BYTE,
    }
}

game_packet! {
    /// 受伤时镜头往哪边歪。
    "minecraft:hurt_animation" ClientboundHurtAnimation {
        id: i32 = VAR_INT,
        yaw: f32 = FLOAT,
    }
}

game_packet! {
    /// 实体受到了伤害，客户端据此播声音和受击效果。
    "minecraft:damage_event" ClientboundDamageEvent {
        entity_id: i32 = VAR_INT,
        /// `damage_type` 注册表里的编号。
        source_type: u32 = VAR_U32,
        /// 谁造成的（射箭的人）。原版是"编号加一、0 表示没有"。
        source_cause_id: Option<i32> = optional(VAR_INT),
        /// 直接打中的实体（箭）。
        source_direct_id: Option<i32> = optional(VAR_INT),
        source_position: Option<Vec3> = optional(VEC3),
    }
}

game_packet! {
    /// 拴绳：`source_id` 被拴在 `dest_id` 上，`dest_id` 是 0 表示解开（照原版）。
    "minecraft:set_entity_link" ClientboundSetEntityLink {
        source_id: i32 = VAR_INT,
        dest_id: i32 = VAR_INT,
    }
}

game_packet! {
    /// 载具上现在坐着谁。
    "minecraft:set_passengers" ClientboundSetPassengers {
        vehicle: i32 = VAR_INT,
        passengers: Vec<i32> = list_max(VAR_INT, MAX_ENTITY_IDS),
    }
    size(p) { 8 + p.passengers.len() * 5 }
}

game_packet! {
    /// 掉落物被捡走的动画。
    "minecraft:take_item_entity" ClientboundTakeItemEntity {
        item_id: i32 = VAR_INT,
        player_id: i32 = VAR_INT,
        amount: i32 = VAR_INT,
    }
}

game_packet! {
    /// 实体得到或刷新了一个药水效果。
    "minecraft:update_mob_effect" ClientboundUpdateMobEffect {
        entity_id: i32 = VAR_INT,
        /// `mob_effect` 注册表里的编号。
        effect: u32 = VAR_U32,
        effect_amplifier: i32 = VAR_INT,
        effect_duration_ticks: i32 = VAR_INT,
        flags: u8 = flags(ClientboundUpdateMobEffect::FLAG_ALL),
    }
}

impl ClientboundUpdateMobEffect {
    pub const FLAG_AMBIENT: u8 = 1;
    pub const FLAG_VISIBLE: u8 = 2;
    pub const FLAG_SHOW_ICON: u8 = 4;
    pub const FLAG_BLEND: u8 = 8;
    const FLAG_ALL: u8 = 15;

    pub fn is_effect_visible(&self) -> bool {
        self.flags & Self::FLAG_VISIBLE != 0
    }

    pub fn is_effect_ambient(&self) -> bool {
        self.flags & Self::FLAG_AMBIENT != 0
    }

    pub fn effect_shows_icon(&self) -> bool {
        self.flags & Self::FLAG_SHOW_ICON != 0
    }

    pub fn should_blend(&self) -> bool {
        self.flags & Self::FLAG_BLEND != 0
    }
}

game_packet! {
    "minecraft:remove_mob_effect" ClientboundRemoveMobEffect {
        entity_id: i32 = VAR_INT,
        effect: u32 = VAR_U32,
    }
}

game_packet! {
    /// 原版没有：后面这一批实体是生物走完第几刻的样子。
    "rmc:tick" ClientboundMobTick {
        tick: u32 = VAR_U32,
    }
}

/// 一种附件：名字，写出来的；None = 去掉了。
#[derive(Clone, Debug, PartialEq)]
pub struct SyncedAttachment {
    pub id: Identifier,
    pub data: Option<Bytes>,
}

fn synced_attachment() -> impl StreamCodec<Value = SyncedAttachment> {
    let data = std::sync::Arc::new(optional(DATA));
    let read = data.clone();
    of(
        move |o, v: &SyncedAttachment| {
            o.write_identifier(v.id)?;
            data.encode(o, &v.data)
        },
        move |i| Ok(SyncedAttachment { id: i.read_identifier()?, data: read.decode(i)? }),
    )
}

/// 一个包最多带几种附件。
pub const MAX_ATTACHMENTS: usize = 1024;

game_packet! {
    /// 模组挂在玩家身上的数据附件。照 NeoForge `SyncAttachmentsPayload`，目标只有实体，类型写名字。
    "neoforge:sync_attachments" ClientboundSyncAttachments {
        entity_id: i32 = VAR_INT,
        /// 换了一副身体（重生）：先把旧的全丢掉。
        fresh: bool = BOOL,
        attachments: Vec<SyncedAttachment> = list_max(synced_attachment(), MAX_ATTACHMENTS),
    }
    size(p) { 8 + p.attachments.iter().map(|a| 64 + a.data.as_ref().map_or(0, |d| d.len())).sum::<usize>() }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundAddEntity>(ENTITY)
        .add::<ClientboundMobTick>(ENTITY)
        .add::<super::motion::ClientboundEntityMove>(ENTITY)
        .add::<ClientboundRemoveEntities>(ENTITY)
        .add::<ClientboundMoveEntityPos>(UNRELIABLE)
        .add::<ClientboundMoveEntityPosRot>(UNRELIABLE)
        .add::<ClientboundMoveEntityRot>(UNRELIABLE)
        .add::<ClientboundTeleportEntity>(ENTITY)
        .add::<ClientboundEntityPositionSync>(ENTITY)
        .add::<ClientboundSetEntityData>(ENTITY)
        .add::<ClientboundSetEntityMotion>(UNRELIABLE)
        .add::<ClientboundSetEquipment>(ENTITY)
        .add::<ClientboundRotateHead>(UNRELIABLE)
        .add::<ClientboundEntityEvent>(ENTITY)
        .add::<ClientboundHurtAnimation>(ENTITY)
        .add::<ClientboundDamageEvent>(ENTITY)
        .add::<ClientboundSetEntityLink>(ENTITY)
        .add::<ClientboundSetPassengers>(ENTITY)
        .add::<ClientboundTakeItemEntity>(ENTITY)
        .add::<ClientboundUpdateMobEffect>(ENTITY)
        .add::<ClientboundRemoveMobEffect>(ENTITY)
        .add::<ClientboundSyncAttachments>(ENTITY)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b
}

pub(super) fn samples() -> Vec<Sample> {
    let far = [-29_999_999.5, -64.0, 29_999_999.75];
    let change = PositionMoveRotation { position: far, delta_movement: [0.0, -0.0784, 3.9], y_rot: -180.0, x_rot: 90.0 };
    vec![
        s2c(ClientboundAddEntity {
            id: i32::MAX,
            uuid: Uuid(u128::MAX - 7),
            ty: 147,
            pos: far,
            movement: [-1.5, 0.0, 1e-9],
            x_rot: -90.0,
            y_rot: 359.5,
            y_head_rot: -0.25,
            data: -1,
        }),
        s2c(ClientboundRemoveEntities { entity_ids: vec![1, -1, i32::MAX, i32::MIN] }),
        s2c(ClientboundRemoveEntities { entity_ids: vec![] }),
        s2c(ClientboundSyncAttachments {
            entity_id: 3,
            fresh: true,
            attachments: vec![
                SyncedAttachment { id: Identifier::parse("rmc_test:a").unwrap(), data: Some(vec![0, 255, 7].into()) },
                SyncedAttachment { id: Identifier::parse("rmc_test:b").unwrap(), data: None },
            ],
        }),
        s2c(ClientboundMobTick { tick: u32::MAX }),
        s2c(ClientboundMoveEntityPos { entity_id: 9, delta: [-7.99, 0.000244140625, 8.0], on_ground: true }),
        s2c(ClientboundMoveEntityPosRot {
            entity_id: 300,
            delta: [0.0, -0.5, 1e300],
            y_rot: 179.9,
            x_rot: -45.0,
            on_ground: false,
        }),
        s2c(ClientboundMoveEntityRot { entity_id: 9, y_rot: -720.0, x_rot: 90.0, on_ground: true }),
        s2c(ClientboundTeleportEntity { id: 12, change: change.clone(), relatives: Relative::ALL, on_ground: false }),
        s2c(ClientboundTeleportEntity { id: 12, change, relatives: Relative::NONE, on_ground: true }),
        s2c(ClientboundEntityPositionSync {
            id: 12,
            position: PositionPath::Linear(far),
            y_rot: 45.0,
            x_rot: -12.5,
            on_ground: true,
        }),
        s2c(ClientboundEntityPositionSync {
            id: -3,
            position: PositionPath::Stepped(vec![
                PositionStep { position: [0.5, 70.0, -0.5], tick_offset: 0 },
                PositionStep { position: far, tick_offset: i32::MAX },
            ]),
            y_rot: 0.0,
            x_rot: 0.0,
            on_ground: false,
        }),
        s2c(ClientboundSetEntityData {
            id: 12,
            packed_items: vec![
                DataValue { id: 0, serializer: 0, value: Bytes::from_static(&[0x20]) },
                DataValue { id: DataValue::MAX_ID, serializer: u32::MAX, value: Bytes::from("名字".as_bytes().to_vec()) },
                DataValue { id: 8, serializer: 3, value: Bytes::new() },
            ],
        }),
        s2c(ClientboundSetEntityData { id: 0, packed_items: vec![] }),
        s2c(ClientboundSetEntityMotion { id: 12, movement: [-3.92, 0.0, 1e-5] }),
        s2c(ClientboundSetEquipment {
            entity: 12,
            slots: vec![
                (EquipmentSlot::MainHand, ItemStack::new(820, 1)),
                (EquipmentSlot::Saddle, ItemStack::EMPTY),
                (EquipmentSlot::Head, ItemStack::new(u32::MAX, 99)),
            ],
        }),
        s2c(ClientboundSetEquipment { entity: 12, slots: vec![] }),
        s2c(ClientboundRotateHead { entity_id: 12, y_head_rot: -179.99 }),
        s2c(ClientboundEntityEvent { entity_id: -1, event_id: 255 }),
        s2c(ClientboundHurtAnimation { id: 12, yaw: 270.0 }),
        s2c(ClientboundDamageEvent {
            entity_id: 12,
            source_type: 31,
            source_cause_id: Some(0),
            source_direct_id: Some(i32::MAX),
            source_position: None,
        }),
        s2c(ClientboundDamageEvent {
            entity_id: 12,
            source_type: 0,
            source_cause_id: None,
            source_direct_id: None,
            source_position: Some(far),
        }),
        s2c(ClientboundSetEntityLink { source_id: 12, dest_id: 0 }),
        s2c(ClientboundSetEntityLink { source_id: 12, dest_id: i32::MAX }),
        s2c(ClientboundSetPassengers { vehicle: 40, passengers: vec![12, 13, i32::MAX] }),
        s2c(ClientboundSetPassengers { vehicle: 40, passengers: vec![] }),
        s2c(ClientboundTakeItemEntity { item_id: 77, player_id: 1, amount: 64 }),
        s2c(ClientboundUpdateMobEffect {
            entity_id: 12,
            effect: 26,
            effect_amplifier: 255,
            effect_duration_ticks: -1,
            flags: ClientboundUpdateMobEffect::FLAG_ALL,
        }),
        s2c(ClientboundUpdateMobEffect { entity_id: 12, effect: 0, effect_amplifier: 0, effect_duration_ticks: 600, flags: 0 }),
        s2c(ClientboundRemoveMobEffect { entity_id: 12, effect: 26 }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buf::{ByteReader, FriendlyByteBuf};

    fn encode<C: StreamCodec>(c: &C, v: &C::Value) -> Result<Vec<u8>, CodecError> {
        let mut o = FriendlyByteBuf::new();
        c.encode(&mut o, v)?;
        Ok(o.into_vec())
    }

    #[test]
    fn data_value_rejects_the_vanilla_end_marker_as_id() {
        let c = data_value();
        let v = DataValue { id: 255, serializer: 1, value: Bytes::new() };
        assert!(encode(&c, &v).is_err());
        assert!(c.decode(&mut ByteReader::new(&[255, 1, 0])).is_err());
        assert_eq!(
            c.decode(&mut ByteReader::new(&[254, 1, 0])).unwrap(),
            DataValue { id: 254, serializer: 1, value: Bytes::new() }
        );
    }

    #[test]
    fn position_path_rejects_empty_steps_and_unknown_type() {
        let c = position_path();
        assert!(encode(&c, &PositionPath::Stepped(vec![])).is_err());
        assert_eq!(PositionPath::Stepped(vec![]).end_position(), None);
        // 类型 1、0 步。
        assert!(c.decode(&mut ByteReader::new(&[1, 0])).is_err());
        // 类型 2 没有。
        assert!(c.decode(&mut ByteReader::new(&[2; 32])).is_err());
        let steps = vec![PositionStep { position: [1.0, 2.0, 3.0], tick_offset: 5 }];
        let path = PositionPath::Stepped(steps);
        let bytes = encode(&c, &path).unwrap();
        assert_eq!(c.decode(&mut ByteReader::new(&bytes)).unwrap(), path);
        assert_eq!(path.end_position(), Some([1.0, 2.0, 3.0]));
    }

    #[test]
    fn lists_over_the_limit_are_rejected() {
        use super::super::GamePacket;
        let p = ClientboundSetEquipment {
            entity: 1,
            slots: vec![(EquipmentSlot::Head, ItemStack::EMPTY); ClientboundSetEquipment::MAX_SLOTS + 1],
        };
        assert!(encode(&ClientboundSetEquipment::codec(), &p).is_err());
        let p = ClientboundSetEntityData {
            id: 1,
            packed_items: vec![DataValue { id: 0, serializer: 0, value: Bytes::new() }; MAX_DATA_VALUES + 1],
        };
        assert!(encode(&ClientboundSetEntityData::codec(), &p).is_err());
    }
}
