//! 玩家自己：位置纠正、血量、能力，和上行的移动、输入、挖放、攻击、使用。

use super::testing::{Sample, c2s, s2c};
use super::types::*;
use super::{AddGamePacket, GamePacket};
use crate::buf::{ByteReader, CodecError, FriendlyByteBuf};
use crate::codec::{StreamCodec, of};
use crate::component::Component;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};

const ACTION: PacketSpec = PacketSpec::on(PacketChannel::PlayerAction);
/// 移动和输入：丢了下一个会盖掉它。
const UNRELIABLE: PacketSpec = PacketSpec::on(PacketChannel::Unreliable);

/// 照 `PositionAndRotation`。
#[derive(Clone, Debug, PartialEq)]
pub struct PositionAndRotation {
    pub position: Vec3,
    pub y_rot: f32,
    pub x_rot: f32,
}

pub const POSITION_AND_ROTATION: PositionAndRotationCodec = PositionAndRotationCodec;

#[derive(Clone, Copy, Debug)]
pub struct PositionAndRotationCodec;

impl StreamCodec for PositionAndRotationCodec {
    type Value = PositionAndRotation;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &PositionAndRotation) -> Result<(), CodecError> {
        VEC3.encode(o, &v.position)?;
        o.write_float(v.y_rot);
        o.write_float(v.x_rot);
        Ok(())
    }

    fn decode(&self, i: &mut ByteReader) -> Result<PositionAndRotation, CodecError> {
        Ok(PositionAndRotation { position: VEC3.decode(i)?, y_rot: i.read_float()?, x_rot: i.read_float()? })
    }
}

/// 照 `Input`：这一刻按着哪些移动键。线上压成一个字节。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Input {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub shift: bool,
    pub sprint: bool,
}

impl Input {
    pub const FLAG_FORWARD: u8 = 1;
    pub const FLAG_BACKWARD: u8 = 2;
    pub const FLAG_LEFT: u8 = 4;
    pub const FLAG_RIGHT: u8 = 8;
    pub const FLAG_JUMP: u8 = 16;
    pub const FLAG_SHIFT: u8 = 32;
    pub const FLAG_SPRINT: u8 = 64;
    const FLAG_ALL: u8 = 127;

    pub const EMPTY: Input =
        Input { forward: false, backward: false, left: false, right: false, jump: false, shift: false, sprint: false };
}

pub const INPUT: InputCodec = InputCodec;

#[derive(Clone, Copy, Debug)]
pub struct InputCodec;

impl StreamCodec for InputCodec {
    type Value = Input;

    fn encode(&self, o: &mut FriendlyByteBuf, v: &Input) -> Result<(), CodecError> {
        o.write_byte(pack_bits(&[
            (v.forward, Input::FLAG_FORWARD),
            (v.backward, Input::FLAG_BACKWARD),
            (v.left, Input::FLAG_LEFT),
            (v.right, Input::FLAG_RIGHT),
            (v.jump, Input::FLAG_JUMP),
            (v.shift, Input::FLAG_SHIFT),
            (v.sprint, Input::FLAG_SPRINT),
        ]));
        Ok(())
    }

    fn decode(&self, i: &mut ByteReader) -> Result<Input, CodecError> {
        let f = read_bits(i, Input::FLAG_ALL)?;
        Ok(Input {
            forward: f & Input::FLAG_FORWARD != 0,
            backward: f & Input::FLAG_BACKWARD != 0,
            left: f & Input::FLAG_LEFT != 0,
            right: f & Input::FLAG_RIGHT != 0,
            jump: f & Input::FLAG_JUMP != 0,
            shift: f & Input::FLAG_SHIFT != 0,
            sprint: f & Input::FLAG_SPRINT != 0,
        })
    }
}

/// 几个 `bool` 压成一个字节。
fn pack_bits(bits: &[(bool, u8)]) -> u8 {
    bits.iter().filter(|(on, _)| *on).fold(0, |acc, (_, flag)| acc | flag)
}

/// 读一个标志字节；`mask` 以外的位是错误（原版不看它们，这里要求编码只有一种写法）。
fn read_bits(i: &mut ByteReader, mask: u8) -> Result<u8, CodecError> {
    match i.read_byte()? {
        v if v & !mask == 0 => Ok(v),
        v => Err(CodecError(format!("标志 {v:#x} 超出了 {mask:#x}"))),
    }
}

// ---- 下行 ----

game_packet! {
    /// 服务端纠正玩家的位置（传送、移动被拒）。客户端照做后回 [`ServerboundAcceptTeleportation`]。
    "minecraft:player_position" ClientboundPlayerPosition {
        /// 这次传送的编号，回执里带回来。
        id: i32 = VAR_INT,
        change: PositionMoveRotation = POSITION_MOVE_ROTATION,
        relatives: Relative = RELATIVE_SET,
    }
}

game_packet! {
    /// 血量、饥饿值、饱和度。
    "minecraft:set_health" ClientboundSetHealth {
        health: f32 = FLOAT,
        food: i32 = VAR_INT,
        saturation: f32 = FLOAT,
    }
}

/// 玩家的能力（无敌、飞行、创造）和速度。照 `ClientboundPlayerAbilitiesPacket`，四个 `bool` 在线上是一个字节。
#[derive(Clone, Debug, PartialEq)]
pub struct ClientboundPlayerAbilities {
    pub invulnerable: bool,
    pub is_flying: bool,
    pub can_fly: bool,
    pub instabuild: bool,
    pub flying_speed: f32,
    pub walking_speed: f32,
}

impl ClientboundPlayerAbilities {
    pub const FLAG_INVULNERABLE: u8 = 1;
    pub const FLAG_FLYING: u8 = 2;
    pub const FLAG_CAN_FLY: u8 = 4;
    pub const FLAG_INSTABUILD: u8 = 8;
    const FLAG_ALL: u8 = 15;
}

impl GamePacket for ClientboundPlayerAbilities {
    const ID: &'static str = "minecraft:player_abilities";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                o.write_byte(pack_bits(&[
                    (v.invulnerable, Self::FLAG_INVULNERABLE),
                    (v.is_flying, Self::FLAG_FLYING),
                    (v.can_fly, Self::FLAG_CAN_FLY),
                    (v.instabuild, Self::FLAG_INSTABUILD),
                ]));
                o.write_float(v.flying_speed);
                o.write_float(v.walking_speed);
                Ok(())
            },
            |i| {
                let f = read_bits(i, Self::FLAG_ALL)?;
                Ok(ClientboundPlayerAbilities {
                    invulnerable: f & Self::FLAG_INVULNERABLE != 0,
                    is_flying: f & Self::FLAG_FLYING != 0,
                    can_fly: f & Self::FLAG_CAN_FLY != 0,
                    instabuild: f & Self::FLAG_INSTABUILD != 0,
                    flying_speed: i.read_float()?,
                    walking_speed: i.read_float()?,
                })
            },
        )
    }
}

game_packet! {
    /// 服务端改了玩家选中的快捷栏格子。
    "minecraft:set_held_slot" ClientboundSetHeldSlot {
        slot: i32 = VAR_INT,
    }
}

game_packet! {
    /// 玩家死了，`message` 是死亡界面上的那句话。
    "minecraft:player_combat_kill" ClientboundPlayerCombatKill {
        player_id: i32 = VAR_INT,
        message: Component = COMPONENT,
    }
}

// 下面三个是自己的包（openspec 变更 player-state）：原版用 `set_entity_data`、`update_mob_effect`、`set_entity_motion`
// 告诉本人，这里前两个要查还没同步的编号表，第三个登记在不可靠通道，击退只发一次，丢了就没有了。

game_packet! {
    /// 本人身上只有自己的界面和移动用得着的几项。
    "rmc:player_body" ClientboundPlayerBody {
        /// 黄心。
        absorption: f32 = FLOAT,
        air: i32 = VAR_INT,
        frozen: i32 = VAR_INT,
        burning: bool = BOOL,
        /// 滑翔时有几枚烟花推着；原版从烟花的实体数据知道。
        rockets: i32 = VAR_INT,
        /// 躺在哪张床上（床头），照实体数据的 `SLEEPING_POS_ID`。
        bed: Option<BlockPos> = optional(BLOCK_POS),
        /// 坐在哪把椅子上；原版的椅子是实体，走 `set_passengers`。骑着生物的不在这里。
        seat: Option<PlayerSeat> = optional(player_seat()),
    }
}

/// 模组的座位。
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSeat {
    /// 屁股在哪。
    pub at: Vec3,
    /// 脸朝哪，往两边转有限；None = 随便转。
    pub yaw: Option<f32>,
}

fn player_seat() -> impl StreamCodec<Value = PlayerSeat> {
    of(
        |o, v: &PlayerSeat| {
            VEC3.encode(o, &v.at)?;
            optional(FLOAT).encode(o, &v.yaw)
        },
        |i| Ok(PlayerSeat { at: VEC3.decode(i)?, yaw: optional(FLOAT).decode(i)? }),
    )
}

/// 身上的一种效果。
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerEffect {
    pub name: String,
    /// 还剩多少刻；负的是一直有。
    pub duration: i32,
    pub amplifier: u8,
    pub visible: bool,
    pub show_icon: bool,
    pub ambient: bool,
}

fn player_effect() -> impl StreamCodec<Value = PlayerEffect> {
    of(
        |o, v: &PlayerEffect| {
            string_utf8(256).encode(o, &v.name)?;
            o.write_var_int(v.duration);
            o.write_byte(v.amplifier);
            o.write_byte(pack_bits(&[(v.visible, 1), (v.show_icon, 2), (v.ambient, 4)]));
            Ok(())
        },
        |i| {
            let name = string_utf8(256).decode(i)?;
            let (duration, amplifier) = (i.read_var_int()?, i.read_byte()?);
            let f = read_bits(i, 7)?;
            Ok(PlayerEffect { name, duration, amplifier, visible: f & 1 != 0, show_icon: f & 2 != 0, ambient: f & 4 != 0 })
        },
    )
}

game_packet! {
    /// 本人身上现在的全部效果。
    "rmc:player_effects" ClientboundPlayerEffects {
        effects: Vec<PlayerEffect> = list(player_effect()),
    }
}

game_packet! {
    /// 本人被打飞、炸飞：速度换成这个。
    "rmc:player_motion" ClientboundPlayerMotion {
        movement: Vec3 = VEC3,
    }
}

game_packet! {
    /// 本人被爆炸、风爆推了一把：加在自己现在的速度上（26.3 `ClientboundExplodePacket.playerKnockback`）。
    "rmc:player_push" ClientboundPlayerPush {
        movement: Vec3 = VEC3,
    }
}

// ---- 上行 ----

game_packet! {
    /// [`ClientboundPlayerPosition`] 的回执：编号和照做之后的位置、朝向。
    "minecraft:accept_teleportation" ServerboundAcceptTeleportation {
        id: i32 = VAR_INT,
        x: f64 = DOUBLE,
        y: f64 = DOUBLE,
        z: f64 = DOUBLE,
        y_rot: f32 = FLOAT,
        x_rot: f32 = FLOAT,
    }
}

/// `ServerboundMovePlayerPacket` 的两个标志，压在一个字节里。
pub const MOVE_PLAYER_FLAG_ON_GROUND: u8 = 1;
pub const MOVE_PLAYER_FLAG_HORIZONTAL_COLLISION: u8 = 2;

fn write_move_flags(o: &mut FriendlyByteBuf, on_ground: bool, horizontal_collision: bool) {
    o.write_byte(pack_bits(&[
        (on_ground, MOVE_PLAYER_FLAG_ON_GROUND),
        (horizontal_collision, MOVE_PLAYER_FLAG_HORIZONTAL_COLLISION),
    ]));
}

/// 读出 `(on_ground, horizontal_collision)`。
fn read_move_flags(i: &mut ByteReader) -> Result<(bool, bool), CodecError> {
    let f = read_bits(i, MOVE_PLAYER_FLAG_ON_GROUND | MOVE_PLAYER_FLAG_HORIZONTAL_COLLISION)?;
    Ok((f & MOVE_PLAYER_FLAG_ON_GROUND != 0, f & MOVE_PLAYER_FLAG_HORIZONTAL_COLLISION != 0))
}

game_packet! {
    /// 自己走到哪了、按着什么（openspec 变更 prediction-move）。原版没有：它是 [`ServerboundMovePlayerPosRot`]
    /// 那几个加 [`ServerboundPlayerInput`]，变了才发，靠 TCP 不丢不乱；这里走不可靠通道，要带序号，丢了靠下一刻的补上。
    "rmc:walk" ServerboundWalk {
        /// 照做过的最后一次 [`ClientboundPlayerPosition`]。
        teleport: i32 = VAR_INT,
        /// 第几个，从 1 数。
        seq: i32 = VAR_INT,
        x: f64 = DOUBLE,
        y: f64 = DOUBLE,
        z: f64 = DOUBLE,
        y_rot: f32 = FLOAT,
        x_rot: f32 = FLOAT,
        on_ground: bool = BOOL,
        horizontal_collision: bool = BOOL,
        input: Input = INPUT,
        /// 按住趴下，原版没有这个键。
        crawl: bool = BOOL,
    }
}

game_packet! {
    /// 自己驾驶的坐骑走到哪了（openspec 变更 net-mounts）。原版没有：它是 [`ServerboundMoveVehicle`]，
    /// 走 TCP 不丢不乱；这里走不可靠通道，要带序号。
    "rmc:ride" ServerboundRide {
        /// 骑的是谁。
        vehicle: i32 = VAR_INT,
        /// 一共收到过几次 `ClientboundMoveVehicle`。
        pulls: i32 = VAR_INT,
        /// 第几个，从 1 数。
        seq: i32 = VAR_INT,
        x: f64 = DOUBLE,
        y: f64 = DOUBLE,
        z: f64 = DOUBLE,
        y_rot: f32 = FLOAT,
        on_ground: bool = BOOL,
    }
}

/// 玩家这一刻只动了位置。照 `ServerboundMovePlayerPacket.Pos`。
#[derive(Clone, Debug, PartialEq)]
pub struct ServerboundMovePlayerPos {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub on_ground: bool,
    pub horizontal_collision: bool,
}

impl GamePacket for ServerboundMovePlayerPos {
    const ID: &'static str = "minecraft:move_player_pos";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                o.write_double(v.x);
                o.write_double(v.y);
                o.write_double(v.z);
                write_move_flags(o, v.on_ground, v.horizontal_collision);
                Ok(())
            },
            |i| {
                let (x, y, z) = (i.read_double()?, i.read_double()?, i.read_double()?);
                let (on_ground, horizontal_collision) = read_move_flags(i)?;
                Ok(ServerboundMovePlayerPos { x, y, z, on_ground, horizontal_collision })
            },
        )
    }
}

/// 位置和朝向都动了。照 `ServerboundMovePlayerPacket.PosRot`。
#[derive(Clone, Debug, PartialEq)]
pub struct ServerboundMovePlayerPosRot {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub y_rot: f32,
    pub x_rot: f32,
    pub on_ground: bool,
    pub horizontal_collision: bool,
}

impl GamePacket for ServerboundMovePlayerPosRot {
    const ID: &'static str = "minecraft:move_player_pos_rot";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                o.write_double(v.x);
                o.write_double(v.y);
                o.write_double(v.z);
                o.write_float(v.y_rot);
                o.write_float(v.x_rot);
                write_move_flags(o, v.on_ground, v.horizontal_collision);
                Ok(())
            },
            |i| {
                let (x, y, z) = (i.read_double()?, i.read_double()?, i.read_double()?);
                let (y_rot, x_rot) = (i.read_float()?, i.read_float()?);
                let (on_ground, horizontal_collision) = read_move_flags(i)?;
                Ok(ServerboundMovePlayerPosRot { x, y, z, y_rot, x_rot, on_ground, horizontal_collision })
            },
        )
    }
}

/// 只转了头。照 `ServerboundMovePlayerPacket.Rot`。
#[derive(Clone, Debug, PartialEq)]
pub struct ServerboundMovePlayerRot {
    pub y_rot: f32,
    pub x_rot: f32,
    pub on_ground: bool,
    pub horizontal_collision: bool,
}

impl GamePacket for ServerboundMovePlayerRot {
    const ID: &'static str = "minecraft:move_player_rot";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                o.write_float(v.y_rot);
                o.write_float(v.x_rot);
                write_move_flags(o, v.on_ground, v.horizontal_collision);
                Ok(())
            },
            |i| {
                let (y_rot, x_rot) = (i.read_float()?, i.read_float()?);
                let (on_ground, horizontal_collision) = read_move_flags(i)?;
                Ok(ServerboundMovePlayerRot { y_rot, x_rot, on_ground, horizontal_collision })
            },
        )
    }
}

/// 没动，只报着地和撞墙。照 `ServerboundMovePlayerPacket.StatusOnly`。
#[derive(Clone, Debug, PartialEq)]
pub struct ServerboundMovePlayerStatusOnly {
    pub on_ground: bool,
    pub horizontal_collision: bool,
}

impl GamePacket for ServerboundMovePlayerStatusOnly {
    const ID: &'static str = "minecraft:move_player_status_only";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                write_move_flags(o, v.on_ground, v.horizontal_collision);
                Ok(())
            },
            |i| {
                let (on_ground, horizontal_collision) = read_move_flags(i)?;
                Ok(ServerboundMovePlayerStatusOnly { on_ground, horizontal_collision })
            },
        )
    }
}

game_packet! {
    /// 玩家驾驶的载具（船、马）动了。
    "minecraft:move_vehicle" ServerboundMoveVehicle {
        moving_to: PositionAndRotation = POSITION_AND_ROTATION,
        on_ground: bool = BOOL,
    }
}

game_packet! {
    /// 按着的移动键变了。
    "minecraft:player_input" ServerboundPlayerInput {
        input: Input = INPUT,
    }
}

game_packet! {
    /// 攻击一个实体。26.3 里它和 [`ServerboundInteract`] 是两个包。
    "minecraft:attack" ServerboundAttack {
        entity_id: i32 = VAR_INT,
    }
}

game_packet! {
    /// 对着实体按使用键。
    "minecraft:interact" ServerboundInteract {
        entity_id: i32 = VAR_INT,
        hand: InteractionHand = INTERACTION_HAND,
        /// 点中的那一点，相对实体的位置。
        location: Vec3 = VEC3,
        using_secondary_action: bool = BOOL,
    }
}

game_packet! {
    /// 空挥一下（左键没打到实体）。26.3 的 `ServerboundPunchPacket`，没有字段，手一定是主手；
    /// 旧版本的 `ServerboundSwingPacket` 在 26.3 里没有了。
    "minecraft:punch" ServerboundPunch {}
}

game_packet! {
    /// 对着方块按选取键。
    "minecraft:pick_item_from_block" ServerboundPickItemFromBlock {
        pos: BlockPos = BLOCK_POS,
        include_data: bool = BOOL,
    }
}

game_packet! {
    /// 对着实体按选取键。
    "minecraft:pick_item_from_entity" ServerboundPickItemFromEntity {
        id: i32 = VAR_INT,
        include_data: bool = BOOL,
    }
}

/// 客户端自己开关飞行。照 `ServerboundPlayerAbilitiesPacket`，线上是一个字节，只有 `FLAG_FLYING` 这一位。
#[derive(Clone, Debug, PartialEq)]
pub struct ServerboundPlayerAbilities {
    pub is_flying: bool,
}

impl ServerboundPlayerAbilities {
    pub const FLAG_FLYING: u8 = 2;
}

impl GamePacket for ServerboundPlayerAbilities {
    const ID: &'static str = "minecraft:player_abilities";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| {
                o.write_byte(pack_bits(&[(v.is_flying, Self::FLAG_FLYING)]));
                Ok(())
            },
            |i| Ok(ServerboundPlayerAbilities { is_flying: read_bits(i, Self::FLAG_FLYING)? != 0 }),
        )
    }
}

wire_enum! {
    /// 照 `ServerboundPlayerActionPacket.Action`。
    PlayerActionAction / PlayerActionActionCodec {
        StartDestroyBlock,
        ChangeDestroyDirection,
        AbortDestroyBlock,
        StopDestroyBlock,
        DropAllItems,
        DropItem,
        ReleaseUseItem,
        SwapItemWithOffhand,
        Stab,
    }
}

game_packet! {
    /// 挖方块的几步、丢物品、松开使用键、换副手、刺。
    "minecraft:player_action" ServerboundPlayerAction {
        action: PlayerActionAction = PlayerActionActionCodec,
        pos: BlockPos = BLOCK_POS,
        direction: Direction = DIRECTION,
        /// 第几次挖放，服务端用 `ClientboundBlockChangedAck` 回。
        sequence: i32 = VAR_INT,
    }
}

wire_enum! {
    /// 照 `ServerboundPlayerCommandPacket.Action`。
    PlayerCommandAction / PlayerCommandActionCodec {
        StopSleeping,
        StartSprinting,
        StopSprinting,
        StartRidingJump,
        StopRidingJump,
        OpenInventory,
        StartFallFlying,
    }
}

game_packet! {
    /// 起床、疾跑、骑乘跳、打开坐骑的物品栏、开始滑翔。
    "minecraft:player_command" ServerboundPlayerCommand {
        id: i32 = VAR_INT,
        action: PlayerCommandAction = PlayerCommandActionCodec,
        /// 只有 `StartRidingJump` 用：蓄力 0～100。
        data: i32 = VAR_INT,
    }
}

game_packet! {
    /// 玩家换了选中的快捷栏格子。
    "minecraft:set_carried_item" ServerboundSetCarriedItem {
        /// 原版线上是 `short`。
        slot: i16 = SHORT,
    }
}

game_packet! {
    /// 对着方块按使用键。
    "minecraft:use_item_on" ServerboundUseItemOn {
        hand: InteractionHand = INTERACTION_HAND,
        hit_result: BlockHitResult = BLOCK_HIT_RESULT,
        sequence: i32 = VAR_INT,
    }
}

game_packet! {
    /// 对着空气按使用键。
    "minecraft:use_item" ServerboundUseItem {
        hand: InteractionHand = INTERACTION_HAND,
        sequence: i32 = VAR_INT,
        y_rot: f32 = FLOAT,
        x_rot: f32 = FLOAT,
    }
}

game_packet! {
    /// 原版没有：对着方块按使用键之前先说朝向。原版靠前面的移动包，这里移动包走不可靠通道，会丢、会晚到。
    "rmc:look" ServerboundLook {
        y_rot: f32 = FLOAT,
        x_rot: f32 = FLOAT,
    }
}

game_packet! {
    /// 原版没有：紧接着的那次攻击时，画面上的生物在第 `tick` 刻，往下一刻走了 `partial` / 256。
    "rmc:attack_time" ServerboundAttackTime {
        tick: u32 = VAR_U32,
        partial: u8 = BYTE,
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundPlayerPosition>(ACTION)
        .add::<ClientboundSetHealth>(ACTION)
        .add::<ClientboundPlayerAbilities>(ACTION)
        .add::<ClientboundSetHeldSlot>(ACTION)
        // 照原版 `isSkippable`。
        .add::<ClientboundPlayerCombatKill>(ACTION.skippable())
        .add::<ClientboundPlayerBody>(ACTION)
        .add::<ClientboundPlayerEffects>(ACTION)
        .add::<ClientboundPlayerMotion>(ACTION)
        .add::<ClientboundPlayerPush>(ACTION)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ServerboundAcceptTeleportation>(ACTION)
        .add::<ServerboundMovePlayerPos>(UNRELIABLE)
        .add::<ServerboundMovePlayerPosRot>(UNRELIABLE)
        .add::<ServerboundMovePlayerRot>(UNRELIABLE)
        .add::<ServerboundMovePlayerStatusOnly>(UNRELIABLE)
        .add::<ServerboundMoveVehicle>(UNRELIABLE)
        .add::<ServerboundPlayerInput>(UNRELIABLE)
        .add::<ServerboundAttackTime>(ACTION)
        .add::<ServerboundAttack>(ACTION)
        .add::<ServerboundInteract>(ACTION)
        .add::<ServerboundPunch>(ACTION)
        .add::<ServerboundPickItemFromBlock>(ACTION)
        .add::<ServerboundPickItemFromEntity>(ACTION)
        .add::<ServerboundWalk>(UNRELIABLE)
        .add::<ServerboundRide>(UNRELIABLE)
        .add::<ServerboundPlayerAbilities>(ACTION)
        .add::<ServerboundPlayerAction>(ACTION)
        .add::<ServerboundPlayerCommand>(ACTION)
        .add::<ServerboundSetCarriedItem>(ACTION)
        .add::<ServerboundUseItemOn>(ACTION)
        .add::<ServerboundUseItem>(ACTION)
        .add::<ServerboundLook>(ACTION)
}

pub(super) fn samples() -> Vec<Sample> {
    let all_keys =
        Input { forward: true, backward: true, left: true, right: true, jump: true, shift: true, sprint: true };
    vec![
        s2c(ClientboundPlayerPosition {
            id: i32::MAX,
            change: PositionMoveRotation {
                position: [-29_999_999.5, -64.0, 29_999_999.5],
                delta_movement: [0.0, -3.92, 0.1],
                y_rot: -180.0,
                x_rot: 90.0,
            },
            relatives: Relative::ALL,
        }),
        s2c(ClientboundPlayerPosition {
            id: 0,
            change: PositionMoveRotation { position: [0.5, 70.0, 0.5], delta_movement: [0.0; 3], y_rot: 0.0, x_rot: 0.0 },
            relatives: Relative::NONE,
        }),
        s2c(ClientboundSetHealth { health: 20.0, food: 20, saturation: 5.0 }),
        s2c(ClientboundSetHealth { health: 0.0, food: 0, saturation: 0.0 }),
        s2c(ClientboundPlayerAbilities {
            invulnerable: true,
            is_flying: true,
            can_fly: true,
            instabuild: true,
            flying_speed: 0.05,
            walking_speed: 0.1,
        }),
        s2c(ClientboundPlayerAbilities {
            invulnerable: false,
            is_flying: false,
            can_fly: true,
            instabuild: false,
            flying_speed: 0.05,
            walking_speed: 0.1,
        }),
        s2c(ClientboundSetHeldSlot { slot: 8 }),
        s2c(ClientboundPlayerBody { absorption: 4.0, air: -20, frozen: 140, burning: true, rockets: 2, bed: Some([-30_000_000, -64, 29_999_999]), seat: None }),
        s2c(ClientboundPlayerBody { absorption: 0.0, air: 300, frozen: 0, burning: false, rockets: 0, bed: None, seat: Some(PlayerSeat { at: [-0.5, 64.6, 1e7], yaw: Some(-90.0) }) }),
        s2c(ClientboundPlayerBody { absorption: 0.0, air: 300, frozen: 0, burning: false, rockets: 0, bed: None, seat: Some(PlayerSeat { at: [0.5, -63.5, 0.5], yaw: None }) }),
        s2c(ClientboundPlayerBody { absorption: 0.0, air: 300, frozen: 0, burning: false, rockets: 0, bed: None, seat: None }),
        s2c(ClientboundPlayerEffects {
            effects: vec![
                PlayerEffect { name: "speed".into(), duration: -1, amplifier: 255, visible: false, show_icon: true, ambient: false },
                PlayerEffect { name: "some_mod:odd".into(), duration: i32::MAX, amplifier: 0, visible: true, show_icon: false, ambient: true },
            ],
        }),
        s2c(ClientboundPlayerMotion { movement: [-0.4, 0.4, 1e-5] }),
        s2c(ClientboundPlayerPush { movement: [0.3, 1.2, -1e-5] }),
        s2c(ClientboundPlayerCombatKill { player_id: 7, message: Component::literal("玩家掉出了这个世界") }),
        s2c(ClientboundPlayerCombatKill {
            player_id: -1,
            message: Component::translatable_with("death.attack.mob", ["玩家", "僵尸"]),
        }),
        c2s(ServerboundAcceptTeleportation {
            id: 3,
            x: -29_999_999.5,
            y: 319.0,
            z: 0.25,
            y_rot: 359.9,
            x_rot: -90.0,
        }),
        c2s(ServerboundMovePlayerPos { x: -0.5, y: -64.0, z: 1e7, on_ground: true, horizontal_collision: false }),
        c2s(ServerboundMovePlayerPos { x: 0.0, y: 0.0, z: 0.0, on_ground: false, horizontal_collision: true }),
        c2s(ServerboundMovePlayerPosRot {
            x: 100.25,
            y: 64.0,
            z: -100.75,
            y_rot: -45.5,
            x_rot: 30.0,
            on_ground: true,
            horizontal_collision: true,
        }),
        c2s(ServerboundMovePlayerRot { y_rot: 720.5, x_rot: -90.0, on_ground: false, horizontal_collision: false }),
        c2s(ServerboundMovePlayerStatusOnly { on_ground: true, horizontal_collision: false }),
        c2s(ServerboundMovePlayerStatusOnly { on_ground: false, horizontal_collision: true }),
        c2s(ServerboundMoveVehicle {
            moving_to: PositionAndRotation { position: [-12.5, 62.4375, 8.0], y_rot: 91.0, x_rot: 0.0 },
            on_ground: false,
        }),
        c2s(ServerboundPlayerInput { input: all_keys }),
        c2s(ServerboundRide { vehicle: 8, pulls: 1, seq: 300, x: 1.5, y: 64.0, z: -2.5, y_rot: 90.0, on_ground: true }),
        c2s(ServerboundWalk {
            teleport: 3,
            seq: 70_000,
            x: -0.5,
            y: -64.0,
            z: 1e7,
            y_rot: 720.5,
            x_rot: -90.0,
            on_ground: true,
            horizontal_collision: false,
            input: all_keys,
            crawl: true,
        }),
        c2s(ServerboundPlayerInput { input: Input::EMPTY }),
        c2s(ServerboundPlayerInput { input: Input { jump: true, sprint: true, ..Input::EMPTY } }),
        c2s(ServerboundAttackTime { tick: u32::MAX, partial: 255 }),
        c2s(ServerboundAttack { entity_id: i32::MAX }),
        c2s(ServerboundInteract {
            entity_id: 42,
            hand: InteractionHand::OffHand,
            location: [-0.3, 1.62, 0.3],
            using_secondary_action: true,
        }),
        c2s(ServerboundInteract {
            entity_id: 1,
            hand: InteractionHand::MainHand,
            location: [0.0; 3],
            using_secondary_action: false,
        }),
        c2s(ServerboundPunch {}),
        c2s(ServerboundPickItemFromBlock { pos: [-30_000_000, -64, 29_999_999], include_data: true }),
        c2s(ServerboundPickItemFromEntity { id: 9, include_data: false }),
        c2s(ServerboundLook { y_rot: -179.5, x_rot: 90.0 }),
        c2s(ServerboundPlayerAbilities { is_flying: true }),
        c2s(ServerboundPlayerAbilities { is_flying: false }),
        c2s(ServerboundPlayerAction {
            action: PlayerActionAction::StartDestroyBlock,
            pos: [-5, 70, 9],
            direction: Direction::Up,
            sequence: 41,
        }),
        c2s(ServerboundPlayerAction {
            action: PlayerActionAction::Stab,
            pos: [0, 0, 0],
            direction: Direction::Down,
            sequence: 0,
        }),
        c2s(ServerboundPlayerCommand { id: 7, action: PlayerCommandAction::StartRidingJump, data: 100 }),
        c2s(ServerboundPlayerCommand { id: 7, action: PlayerCommandAction::StartFallFlying, data: 0 }),
        c2s(ServerboundSetCarriedItem { slot: 8 }),
        c2s(ServerboundSetCarriedItem { slot: i16::MIN }),
        c2s(ServerboundUseItemOn {
            hand: InteractionHand::MainHand,
            hit_result: BlockHitResult {
                block_pos: [-5, -64, 9],
                direction: Direction::East,
                location: [-4.0, -63.5, 9.25],
                inside: false,
                world_border_hit: true,
            },
            sequence: i32::MAX,
        }),
        c2s(ServerboundUseItem { hand: InteractionHand::OffHand, sequence: 5, y_rot: -179.5, x_rot: 89.0 }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode<P: GamePacket>(p: &P) -> Vec<u8> {
        let mut o = FriendlyByteBuf::new();
        P::codec().encode(&mut o, p).expect("编码");
        o.into_vec()
    }

    fn decode<P: GamePacket>(bytes: &[u8]) -> Result<P, CodecError> {
        P::codec().decode(&mut ByteReader::new(bytes))
    }

    #[test]
    fn move_player_flags_are_one_byte_like_vanilla() {
        let flags = |on_ground, horizontal_collision| {
            encode(&ServerboundMovePlayerStatusOnly { on_ground, horizontal_collision })
        };
        assert_eq!(flags(false, false), [0]);
        assert_eq!(flags(true, false), [1]);
        assert_eq!(flags(false, true), [2]);
        assert_eq!(flags(true, true), [3]);
        // 位置包里标志在三个 double 后面。
        let pos = encode(&ServerboundMovePlayerPos { x: 1.0, y: 2.0, z: 3.0, on_ground: true, horizontal_collision: true });
        assert_eq!(pos.len(), 25);
        assert_eq!(pos[24], 3);
    }

    #[test]
    fn move_player_rejects_extra_flag_bits() {
        assert!(decode::<ServerboundMovePlayerStatusOnly>(&[3]).is_ok());
        assert!(decode::<ServerboundMovePlayerStatusOnly>(&[4]).is_err());
        assert!(decode::<ServerboundMovePlayerStatusOnly>(&[0x83]).is_err());
        let mut rot = encode(&ServerboundMovePlayerRot { y_rot: 1.0, x_rot: 2.0, on_ground: true, horizontal_collision: false });
        *rot.last_mut().expect("有标志字节") = 0x10;
        assert!(decode::<ServerboundMovePlayerRot>(&rot).is_err());
    }

    #[test]
    fn input_packs_seven_keys_like_vanilla() {
        let one = |input| encode(&ServerboundPlayerInput { input });
        assert_eq!(one(Input::EMPTY), [0]);
        assert_eq!(one(Input { forward: true, ..Input::EMPTY }), [1]);
        assert_eq!(one(Input { backward: true, ..Input::EMPTY }), [2]);
        assert_eq!(one(Input { left: true, ..Input::EMPTY }), [4]);
        assert_eq!(one(Input { right: true, ..Input::EMPTY }), [8]);
        assert_eq!(one(Input { jump: true, ..Input::EMPTY }), [16]);
        assert_eq!(one(Input { shift: true, ..Input::EMPTY }), [32]);
        assert_eq!(one(Input { sprint: true, ..Input::EMPTY }), [64]);
        for bits in 0..=127u8 {
            let p = decode::<ServerboundPlayerInput>(&[bits]).expect("七位以内都认");
            assert_eq!(encode(&p), [bits]);
        }
        assert!(decode::<ServerboundPlayerInput>(&[128]).is_err());
    }

    #[test]
    fn abilities_flags_like_vanilla() {
        let base = ClientboundPlayerAbilities {
            invulnerable: false,
            is_flying: false,
            can_fly: false,
            instabuild: false,
            flying_speed: 0.05,
            walking_speed: 0.1,
        };
        assert_eq!(encode(&ClientboundPlayerAbilities { invulnerable: true, ..base.clone() })[0], 1);
        assert_eq!(encode(&ClientboundPlayerAbilities { is_flying: true, ..base.clone() })[0], 2);
        assert_eq!(encode(&ClientboundPlayerAbilities { can_fly: true, ..base.clone() })[0], 4);
        assert_eq!(encode(&ClientboundPlayerAbilities { instabuild: true, ..base.clone() })[0], 8);
        let mut bad = encode(&base);
        bad[0] = 16;
        assert!(decode::<ClientboundPlayerAbilities>(&bad).is_err());

        assert_eq!(encode(&ServerboundPlayerAbilities { is_flying: true }), [2]);
        assert_eq!(encode(&ServerboundPlayerAbilities { is_flying: false }), [0]);
        assert!(decode::<ServerboundPlayerAbilities>(&[1]).is_err());
        assert!(decode::<ServerboundPlayerAbilities>(&[3]).is_err());
    }
}
