//! 记分板、队伍、boss 条、世界边界、路径点、玩家列表的页眉页脚。

use world::id::Identifier;

use super::AddGamePacket;
use super::GamePacket;
use super::testing::{Sample, s2c};
use super::types::*;
use crate::buf::CodecError;
use crate::codec::{StreamCodec, of};
use crate::component::Component;
use crate::info::{PacketChannel, PacketSpec, ProtocolInfoBuilder};
use crate::uuid::Uuid;

const WORLD: PacketSpec = PacketSpec::on(PacketChannel::World);

/// 一个队伍一次最多带多少个成员。
const MAX_TEAM_PLAYERS: usize = 65536;

wire_enum! {
    /// 照 `DisplaySlot`。
    DisplaySlot / DisplaySlotCodec {
        List, Sidebar, BelowName, TeamBlack, TeamDarkBlue, TeamDarkGreen, TeamDarkAqua, TeamDarkRed, TeamDarkPurple,
        TeamGold, TeamGray, TeamDarkGray, TeamBlue, TeamGreen, TeamAqua, TeamRed, TeamLightPurple, TeamYellow, TeamWhite,
    }
}

wire_enum! {
    /// 照 `ObjectiveCriteria.RenderType`。
    ObjectiveRenderType / ObjectiveRenderTypeCodec { Integer, Hearts }
}

/// 照 `NumberFormat`：分数那一列怎么写。
#[derive(Clone, Debug, PartialEq)]
pub enum NumberFormat {
    /// 不写。
    Blank,
    /// 写数字，用这个样式（`Style` 编成的字节，协议层不看内容）。
    Styled(net::Bytes),
    /// 不管多少分都写这个。
    Fixed(Component),
}

fn number_format() -> impl StreamCodec<Value = NumberFormat> {
    of(
        |o, v: &NumberFormat| match v {
            NumberFormat::Blank => {
                o.write_var_int(0);
                Ok(())
            }
            NumberFormat::Styled(style) => {
                o.write_var_int(1);
                DATA.encode(o, style)
            }
            NumberFormat::Fixed(text) => {
                o.write_var_int(2);
                COMPONENT.encode(o, text)
            }
        },
        |i| match i.read_var_int()? {
            0 => Ok(NumberFormat::Blank),
            1 => Ok(NumberFormat::Styled(DATA.decode(i)?)),
            2 => Ok(NumberFormat::Fixed(COMPONENT.decode(i)?)),
            n => no_variant("NumberFormat", n),
        },
    )
}

wire_struct! {
    /// 一个记分项怎么显示。
    ObjectiveParameters / objective_parameters {
        display_name: Component = COMPONENT,
        render_type: ObjectiveRenderType = ObjectiveRenderTypeCodec,
        number_format: Option<NumberFormat> = optional(number_format()),
    }
}

/// 照 `ClientboundSetObjectivePacket` 的三种 `method`，编号是次序。
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectiveMethod {
    Add(ObjectiveParameters),
    Remove,
    Change(ObjectiveParameters),
}

fn objective_method() -> impl StreamCodec<Value = ObjectiveMethod> {
    of(
        |o, v: &ObjectiveMethod| {
            let (n, parameters) = match v {
                ObjectiveMethod::Add(p) => (0, Some(p)),
                ObjectiveMethod::Remove => (1, None),
                ObjectiveMethod::Change(p) => (2, Some(p)),
            };
            o.write_var_int(n);
            parameters.map_or(Ok(()), |p| objective_parameters().encode(o, p))
        },
        |i| match i.read_var_int()? {
            0 => Ok(ObjectiveMethod::Add(objective_parameters().decode(i)?)),
            1 => Ok(ObjectiveMethod::Remove),
            2 => Ok(ObjectiveMethod::Change(objective_parameters().decode(i)?)),
            n => no_variant("ObjectiveMethod", n),
        },
    )
}

game_packet! {
    /// 建、删、改一个记分项。
    "minecraft:set_objective" ClientboundSetObjective {
        objective_name: String = STRING_UTF8,
        method: ObjectiveMethod = objective_method(),
    }
}

game_packet! {
    /// 哪个位置显示哪个记分项。原版用空名字表示不显示，这里是 `None`。
    "minecraft:set_display_objective" ClientboundSetDisplayObjective {
        slot: DisplaySlot = DisplaySlotCodec,
        objective_name: Option<String> = optional(STRING_UTF8),
    }
}

game_packet! {
    "minecraft:set_score" ClientboundSetScore {
        /// 玩家名、实体的 UUID 或者随便一个名字。
        owner: String = STRING_UTF8,
        objective_name: String = STRING_UTF8,
        score: i32 = VAR_INT,
        /// 代替 `owner` 显示的字。
        display: Option<Component> = optional(COMPONENT),
        number_format: Option<NumberFormat> = optional(number_format()),
    }
}

game_packet! {
    /// 删掉一个分数；`objective_name` 空着是删掉他的全部分数。
    "minecraft:reset_score" ClientboundResetScore {
        owner: String = STRING_UTF8,
        objective_name: Option<String> = optional(STRING_UTF8),
    }
}

wire_enum! {
    /// 照 `Team.Visibility`。
    TeamVisibility / TeamVisibilityCodec { Always, Never, HideForOtherTeams, HideForOwnTeam }
}

wire_enum! {
    /// 照 `Team.CollisionRule`。
    CollisionRule / CollisionRuleCodec { Always, Never, PushOtherTeams, PushOwnTeam }
}

wire_enum! {
    /// 照 `TeamColor`。
    TeamColor / TeamColorCodec {
        Black, DarkBlue, DarkGreen, DarkAqua, DarkRed, DarkPurple, Gold, Gray, DarkGray, Blue, Green, Aqua, Red,
        LightPurple, Yellow, White,
    }
}

wire_struct! {
    /// 照 `ClientboundSetPlayerTeamPacket.Parameters`。
    TeamParameters / team_parameters {
        display_name: Component = COMPONENT,
        player_prefix: Component = COMPONENT,
        player_suffix: Component = COMPONENT,
        name_tag_visibility: TeamVisibility = TeamVisibilityCodec,
        collision_rule: CollisionRule = CollisionRuleCodec,
        color: Option<TeamColor> = optional(TeamColorCodec),
        /// [`TeamParameters::ALLOW_FRIENDLY_FIRE`]、[`TeamParameters::SEE_FRIENDLY_INVISIBLES`]。
        options: u8 = flags(3),
    }
}

impl TeamParameters {
    pub const ALLOW_FRIENDLY_FIRE: u8 = 1;
    pub const SEE_FRIENDLY_INVISIBLES: u8 = 2;
}

/// 照 `ClientboundSetPlayerTeamPacket` 的五种 `method`，编号是次序。
#[derive(Clone, Debug, PartialEq)]
pub enum TeamMethod {
    Add { parameters: TeamParameters, players: Vec<String> },
    Remove,
    Change(TeamParameters),
    /// 这些人加进来。
    Join(Vec<String>),
    Leave(Vec<String>),
}

fn team_method() -> impl StreamCodec<Value = TeamMethod> {
    let players = || list_max(STRING_UTF8, MAX_TEAM_PLAYERS);
    of(
        move |o, v: &TeamMethod| {
            let (n, parameters, list) = match v {
                TeamMethod::Add { parameters, players } => (0, Some(parameters), Some(players)),
                TeamMethod::Remove => (1, None, None),
                TeamMethod::Change(p) => (2, Some(p), None),
                TeamMethod::Join(p) => (3, None, Some(p)),
                TeamMethod::Leave(p) => (4, None, Some(p)),
            };
            o.write_var_int(n);
            if let Some(p) = parameters {
                team_parameters().encode(o, p)?;
            }
            list.map_or(Ok(()), |p| players().encode(o, p))
        },
        move |i| match i.read_var_int()? {
            0 => Ok(TeamMethod::Add { parameters: team_parameters().decode(i)?, players: players().decode(i)? }),
            1 => Ok(TeamMethod::Remove),
            2 => Ok(TeamMethod::Change(team_parameters().decode(i)?)),
            3 => Ok(TeamMethod::Join(players().decode(i)?)),
            4 => Ok(TeamMethod::Leave(players().decode(i)?)),
            n => no_variant("TeamMethod", n),
        },
    )
}

game_packet! {
    /// 建、删、改一个队伍，或者进出队伍。
    "minecraft:set_player_team" ClientboundSetPlayerTeam {
        name: String = STRING_UTF8,
        method: TeamMethod = team_method(),
    }
}

wire_enum! {
    /// 照 `BossEvent.BossBarColor`。
    BossBarColor / BossBarColorCodec { Pink, Blue, Red, Green, Yellow, Purple, White }
}

wire_enum! {
    /// 照 `BossEvent.BossBarOverlay`：不分格，或者分成几格。
    BossBarOverlay / BossBarOverlayCodec { Progress, Notched6, Notched10, Notched12, Notched20 }
}

wire_struct! {
    /// 照 `ClientboundBossEventPacket.AddOperation`。
    BossBar / boss_bar {
        name: Component = COMPONENT,
        progress: f32 = FLOAT,
        color: BossBarColor = BossBarColorCodec,
        overlay: BossBarOverlay = BossBarOverlayCodec,
        /// [`BossBar::DARKEN`] 等。
        properties: u8 = flags(7),
    }
}

impl BossBar {
    /// 屏幕变暗。
    pub const DARKEN: u8 = 1;
    /// 放 boss 音乐。
    pub const MUSIC: u8 = 2;
    /// 起雾。
    pub const FOG: u8 = 4;
}

/// 照 `ClientboundBossEventPacket.OperationType`，编号是次序。
#[derive(Clone, Debug, PartialEq)]
pub enum BossEventOperation {
    Add(BossBar),
    Remove,
    UpdateProgress(f32),
    UpdateName(Component),
    UpdateStyle(BossBarColor, BossBarOverlay),
    /// [`BossBar::DARKEN`] 等。
    UpdateProperties(u8),
}

fn boss_operation() -> impl StreamCodec<Value = BossEventOperation> {
    use BossEventOperation::*;
    of(
        |o, v: &BossEventOperation| {
            o.write_var_int(match v {
                Add(_) => 0,
                Remove => 1,
                UpdateProgress(_) => 2,
                UpdateName(_) => 3,
                UpdateStyle(..) => 4,
                UpdateProperties(_) => 5,
            });
            match v {
                Add(bar) => boss_bar().encode(o, bar),
                Remove => Ok(()),
                UpdateProgress(p) => FLOAT.encode(o, p),
                UpdateName(name) => COMPONENT.encode(o, name),
                UpdateStyle(color, overlay) => {
                    BossBarColorCodec.encode(o, color)?;
                    BossBarOverlayCodec.encode(o, overlay)
                }
                UpdateProperties(p) => flags(7).encode(o, p),
            }
        },
        |i| {
            Ok(match i.read_var_int()? {
                0 => Add(boss_bar().decode(i)?),
                1 => Remove,
                2 => UpdateProgress(i.read_float()?),
                3 => UpdateName(COMPONENT.decode(i)?),
                4 => UpdateStyle(BossBarColorCodec.decode(i)?, BossBarOverlayCodec.decode(i)?),
                5 => UpdateProperties(flags(7).decode(i)?),
                n => return no_variant("BossEventOperation", n),
            })
        },
    )
}

game_packet! {
    /// 屏幕顶上的 boss 条。
    "minecraft:boss_event" ClientboundBossEvent {
        id: Uuid = UUID,
        operation: BossEventOperation = boss_operation(),
    }
}

game_packet! {
    /// 进世界时发一次边界的全部。
    "minecraft:initialize_border" ClientboundInitializeBorder {
        new_center_x: f64 = DOUBLE,
        new_center_z: f64 = DOUBLE,
        old_size: f64 = DOUBLE,
        new_size: f64 = DOUBLE,
        /// 从旧大小变到新大小还要多少刻。
        lerp_time: i64 = VAR_LONG,
        new_absolute_max_size: i32 = VAR_INT,
        warning_blocks: i32 = VAR_INT,
        warning_time: i32 = VAR_INT,
    }
}

game_packet! {
    "minecraft:set_border_center" ClientboundSetBorderCenter {
        new_center_x: f64 = DOUBLE,
        new_center_z: f64 = DOUBLE,
    }
}

game_packet! {
    "minecraft:set_border_lerp_size" ClientboundSetBorderLerpSize {
        old_size: f64 = DOUBLE,
        new_size: f64 = DOUBLE,
        lerp_time: i64 = VAR_LONG,
    }
}

game_packet! {
    "minecraft:set_border_size" ClientboundSetBorderSize {
        size: f64 = DOUBLE,
    }
}

game_packet! {
    "minecraft:set_border_warning_delay" ClientboundSetBorderWarningDelay {
        warning_delay: i32 = VAR_INT,
    }
}

game_packet! {
    "minecraft:set_border_warning_distance" ClientboundSetBorderWarningDistance {
        warning_blocks: i32 = VAR_INT,
    }
}

game_packet! {
    /// 按住 Tab 看到的玩家列表上面和下面的字。
    "minecraft:tab_list" ClientboundTabList {
        header: Component = COMPONENT,
        footer: Component = COMPONENT,
    }
}

wire_enum! {
    /// 照 `ClientboundTrackedWaypointPacket.Operation`。原版越界时绕回去，这里是错误。
    WaypointOperation / WaypointOperationCodec { Track, Untrack, Update }
}

wire_struct! {
    /// 照 `Waypoint.Icon`。
    WaypointIcon / waypoint_icon {
        /// `waypoint_style` 里的名字。
        style: Identifier = IDENTIFIER,
        /// `0xRRGGBB`；空着按 `id` 算一个颜色。
        color: Option<i32> = optional(INT),
    }
}

/// 照 `TrackedWaypoint` 的四种，编号是次序。越远的给得越粗。
#[derive(Clone, Debug, PartialEq)]
pub enum WaypointTarget {
    /// 去掉路径点时用。
    Empty,
    Position([i32; 3]),
    Chunk(ChunkPos),
    /// 只知道方向，弧度。
    Azimuth(f32),
}

fn waypoint_target() -> impl StreamCodec<Value = WaypointTarget> {
    of(
        |o, v: &WaypointTarget| {
            match v {
                WaypointTarget::Empty => o.write_var_int(0),
                WaypointTarget::Position(p) => {
                    o.write_var_int(1);
                    p.iter().for_each(|c| o.write_var_int(*c));
                }
                WaypointTarget::Chunk(p) => {
                    o.write_var_int(2);
                    p.iter().for_each(|c| o.write_var_int(*c));
                }
                WaypointTarget::Azimuth(a) => {
                    o.write_var_int(3);
                    o.write_float(*a);
                }
            }
            Ok(())
        },
        |i| match i.read_var_int()? {
            0 => Ok(WaypointTarget::Empty),
            1 => Ok(WaypointTarget::Position([i.read_var_int()?, i.read_var_int()?, i.read_var_int()?])),
            2 => Ok(WaypointTarget::Chunk([i.read_var_int()?, i.read_var_int()?])),
            3 => Ok(WaypointTarget::Azimuth(i.read_float()?)),
            n => no_variant("WaypointTarget", n),
        },
    )
}

/// 定位条上的一个路径点。照 `ClientboundTrackedWaypointPacket` 加 `TrackedWaypoint`。
#[derive(Clone, Debug, PartialEq)]
pub struct ClientboundTrackedWaypoint {
    pub operation: WaypointOperation,
    /// 实体的 UUID，或者一个名字。
    pub id: Either<Uuid, String>,
    pub icon: WaypointIcon,
    pub target: WaypointTarget,
    /// 开始跟踪时给它的编号，[`ClientboundWaypointMoves`] 用它说是哪个；不会那样挪的没有。原版没有这个字段。
    pub slot: Option<u32>,
}

impl GamePacket for ClientboundTrackedWaypoint {
    const ID: &'static str = "minecraft:waypoint";

    fn codec() -> impl StreamCodec<Value = Self> {
        of(
            |o, v: &Self| -> Result<(), CodecError> {
                WaypointOperationCodec.encode(o, &v.operation)?;
                either(UUID, STRING_UTF8).encode(o, &v.id)?;
                waypoint_icon().encode(o, &v.icon)?;
                waypoint_target().encode(o, &v.target)?;
                o.write_var_int(v.slot.map_or(0, |s| s.wrapping_add(1) as i32));
                Ok(())
            },
            |i| {
                Ok(ClientboundTrackedWaypoint {
                    operation: WaypointOperationCodec.decode(i)?,
                    id: either(UUID, STRING_UTF8).decode(i)?,
                    icon: waypoint_icon().decode(i)?,
                    target: waypoint_target().decode(i)?,
                    slot: (i.read_var_int()? as u32).checked_sub(1),
                })
            },
        )
    }
}

/// 路径点从上次说的地方挪了多少（openspec 变更 net-waypoint-slim D2）。差按 32 位回绕，多远都一位不差。
#[derive(Clone, Debug, PartialEq)]
pub enum WaypointStep {
    Position([i32; 3]),
    Chunk([i32; 2]),
    /// 现在的方向，不是差。
    Azimuth(f32),
}

impl WaypointStep {
    /// 种类不一样的、没有目标的是 None。
    pub fn between(was: &WaypointTarget, now: &WaypointTarget) -> Option<Self> {
        Some(match (was, now) {
            (WaypointTarget::Position(a), WaypointTarget::Position(b)) => Self::Position(std::array::from_fn(|k| b[k].wrapping_sub(a[k]))),
            (WaypointTarget::Chunk(a), WaypointTarget::Chunk(b)) => Self::Chunk(std::array::from_fn(|k| b[k].wrapping_sub(a[k]))),
            (WaypointTarget::Azimuth(_), WaypointTarget::Azimuth(b)) => Self::Azimuth(*b),
            _ => return None,
        })
    }

    /// 挪过去；种类对不上的不动。
    pub fn apply(&self, to: &mut WaypointTarget) {
        match (self, to) {
            (Self::Position(d), WaypointTarget::Position(p)) => p.iter_mut().zip(d).for_each(|(p, d)| *p = p.wrapping_add(*d)),
            (Self::Chunk(d), WaypointTarget::Chunk(p)) => p.iter_mut().zip(d).for_each(|(p, d)| *p = p.wrapping_add(*d)),
            (Self::Azimuth(a), WaypointTarget::Azimuth(p)) => *p = *a,
            _ => {}
        }
    }
}

/// 比这小的是挪到相邻的方块：三个坐标各差 −1、0、1，一共 27 种。
const STEP_FAR: u8 = 27;
const STEP_CHUNK: u8 = 28;
const STEP_AZIMUTH: u8 = 29;

fn waypoint_step() -> impl StreamCodec<Value = WaypointStep> {
    // "之"字形：绝对值小的正负数都短
    fn write(o: &mut crate::FriendlyByteBuf, d: &[i32]) {
        d.iter().for_each(|d| o.write_var_int(d << 1 ^ d >> 31));
    }
    fn read<const N: usize>(i: &mut crate::ByteReader) -> Result<[i32; N], CodecError> {
        let mut d = [0; N];
        for d in &mut d {
            let n = i.read_var_int()?;
            *d = (n as u32 >> 1) as i32 ^ -(n & 1);
        }
        Ok(d)
    }
    of(
        |o, v: &WaypointStep| {
            match v {
                WaypointStep::Position(d) if d.iter().all(|d| (-1..=1).contains(d)) => o.write_byte(d.iter().fold(0, |n, d| n * 3 + (d + 1) as u8)),
                WaypointStep::Position(d) => {
                    o.write_byte(STEP_FAR);
                    write(o, d);
                }
                WaypointStep::Chunk(d) => {
                    o.write_byte(STEP_CHUNK);
                    write(o, d);
                }
                WaypointStep::Azimuth(a) => {
                    o.write_byte(STEP_AZIMUTH);
                    o.write_float(*a);
                }
            }
            Ok(())
        },
        |i| match i.read_byte()? {
            n @ 0..STEP_FAR => Ok(WaypointStep::Position([n / 9, n / 3 % 3, n % 3].map(|d| d as i32 - 1))),
            STEP_FAR => Ok(WaypointStep::Position(read(i)?)),
            STEP_CHUNK => Ok(WaypointStep::Chunk(read(i)?)),
            STEP_AZIMUTH => Ok(WaypointStep::Azimuth(i.read_float()?)),
            n => no_variant("WaypointStep", n as i32),
        },
    )
}

wire_struct! {
    WaypointMove / waypoint_move {
        /// [`ClientboundTrackedWaypoint::slot`]
        slot: u32 = VAR_U32,
        step: WaypointStep = waypoint_step(),
    }
}

game_packet! {
    /// 已经在跟踪的路径点，这一刻里挪了的那些。原版没有这个包：它一个一个发 `waypoint` 的 `Update`，每个都重写 UUID 和图标
    /// （openspec 变更 net-waypoint-slim）。
    "rmc:waypoint_moves" ClientboundWaypointMoves {
        moves: Vec<WaypointMove> = list(waypoint_move()),
    }
}

pub(super) fn clientbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b.add::<ClientboundSetObjective>(WORLD)
        .add::<ClientboundSetDisplayObjective>(WORLD)
        .add::<ClientboundSetScore>(WORLD)
        .add::<ClientboundResetScore>(WORLD)
        .add::<ClientboundSetPlayerTeam>(WORLD)
        .add::<ClientboundBossEvent>(WORLD)
        .add::<ClientboundInitializeBorder>(WORLD)
        .add::<ClientboundSetBorderCenter>(WORLD)
        .add::<ClientboundSetBorderLerpSize>(WORLD)
        .add::<ClientboundSetBorderSize>(WORLD)
        .add::<ClientboundSetBorderWarningDelay>(WORLD)
        .add::<ClientboundSetBorderWarningDistance>(WORLD)
        .add::<ClientboundTabList>(WORLD)
        .add::<ClientboundTrackedWaypoint>(WORLD)
        .add::<ClientboundWaypointMoves>(WORLD)
}

pub(super) fn serverbound(b: ProtocolInfoBuilder) -> ProtocolInfoBuilder {
    b
}

pub(super) fn samples() -> Vec<Sample> {
    let id = Uuid(0x1234_5678_9abc_4def_8123_4567_89ab_cdef);
    let objective = |number_format| ObjectiveParameters {
        display_name: Component::literal("击杀"),
        render_type: ObjectiveRenderType::Hearts,
        number_format,
    };
    let set_objective = |method| s2c(ClientboundSetObjective { objective_name: "kills".into(), method });
    let team = |color| TeamParameters {
        display_name: Component::literal("红队"),
        player_prefix: Component::literal("["),
        player_suffix: Component::literal("]"),
        name_tag_visibility: TeamVisibility::HideForOwnTeam,
        collision_rule: CollisionRule::PushOwnTeam,
        color,
        options: TeamParameters::ALLOW_FRIENDLY_FIRE | TeamParameters::SEE_FRIENDLY_INVISIBLES,
    };
    let set_team = |method| s2c(ClientboundSetPlayerTeam { name: "red".into(), method });
    let boss = |operation| s2c(ClientboundBossEvent { id, operation });
    let bar = BossBar {
        name: Component::translatable("entity.minecraft.ender_dragon"),
        progress: 0.5,
        color: BossBarColor::White,
        overlay: BossBarOverlay::Notched20,
        properties: BossBar::DARKEN | BossBar::MUSIC | BossBar::FOG,
    };
    let style = Identifier::parse("minecraft:default").expect("写死的名字");
    let waypoint = |operation, id, color, target, slot| {
        s2c(ClientboundTrackedWaypoint { operation, id, icon: WaypointIcon { style, color }, target, slot })
    };
    let step = |slot, step| WaypointMove { slot, step };
    vec![
        set_objective(ObjectiveMethod::Add(objective(None))),
        set_objective(ObjectiveMethod::Remove),
        set_objective(ObjectiveMethod::Change(objective(Some(NumberFormat::Blank)))),
        s2c(ClientboundSetDisplayObjective { slot: DisplaySlot::TeamWhite, objective_name: Some("kills".into()) }),
        s2c(ClientboundSetDisplayObjective { slot: DisplaySlot::List, objective_name: None }),
        s2c(ClientboundSetScore {
            owner: "Alice".into(),
            objective_name: "kills".into(),
            score: i32::MIN,
            display: Some(Component::literal("爱丽丝")),
            number_format: Some(NumberFormat::Fixed(Component::literal("很多"))),
        }),
        s2c(ClientboundSetScore {
            owner: "#假人".into(),
            objective_name: "kills".into(),
            score: 7,
            display: None,
            number_format: Some(NumberFormat::Styled(net::Bytes::from_static(b"{}"))),
        }),
        s2c(ClientboundResetScore { owner: "Alice".into(), objective_name: Some("kills".into()) }),
        s2c(ClientboundResetScore { owner: "Alice".into(), objective_name: None }),
        set_team(TeamMethod::Add { parameters: team(Some(TeamColor::White)), players: vec!["Alice".into(), "鲍勃".into()] }),
        set_team(TeamMethod::Remove),
        set_team(TeamMethod::Change(team(None))),
        set_team(TeamMethod::Join(vec!["Bob".into()])),
        set_team(TeamMethod::Leave(vec![])),
        boss(BossEventOperation::Add(bar)),
        boss(BossEventOperation::Remove),
        boss(BossEventOperation::UpdateProgress(1.0)),
        boss(BossEventOperation::UpdateName(Component::literal("末影龙"))),
        boss(BossEventOperation::UpdateStyle(BossBarColor::Pink, BossBarOverlay::Progress)),
        boss(BossEventOperation::UpdateProperties(0)),
        s2c(ClientboundInitializeBorder {
            new_center_x: -0.5,
            new_center_z: 1e7,
            old_size: 5.999_996_8e7,
            new_size: 100.0,
            lerp_time: i64::MAX,
            new_absolute_max_size: 29_999_984,
            warning_blocks: 5,
            warning_time: 300,
        }),
        s2c(ClientboundSetBorderCenter { new_center_x: 8.0, new_center_z: -8.0 }),
        s2c(ClientboundSetBorderLerpSize { old_size: 10.0, new_size: 20.0, lerp_time: 1200 }),
        s2c(ClientboundSetBorderSize { size: 1.0 }),
        s2c(ClientboundSetBorderWarningDelay { warning_delay: 15 }),
        s2c(ClientboundSetBorderWarningDistance { warning_blocks: i32::MAX }),
        s2c(ClientboundTabList { header: Component::literal("欢迎"), footer: Component::literal("") }),
        waypoint(WaypointOperation::Track, Either::Left(id), Some(0xff_8800), WaypointTarget::Position([-300, 64, 3_000_000]), Some(0)),
        waypoint(WaypointOperation::Untrack, Either::Left(id), None, WaypointTarget::Empty, Some(300)),
        waypoint(WaypointOperation::Update, Either::Right("家".into()), None, WaypointTarget::Chunk([-1, 2]), None),
        waypoint(WaypointOperation::Update, Either::Left(id), None, WaypointTarget::Azimuth(-1.5), None),
        s2c(ClientboundWaypointMoves { moves: vec![] }),
        s2c(ClientboundWaypointMoves {
            moves: vec![
                step(0, WaypointStep::Position([-1, -1, -1])),
                step(1, WaypointStep::Position([1, 0, -1])),
                step(127, WaypointStep::Position([1, 1, 1])),
                step(128, WaypointStep::Position([i32::MIN, 2, i32::MAX])),
                step(u32::MAX, WaypointStep::Chunk([-1, 0])),
                step(3, WaypointStep::Azimuth(-1.5)),
            ],
        }),
    ]
}
