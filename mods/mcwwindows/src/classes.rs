// 照抄 Macaw's Windows 2.4.3（mc26.3 neoforge）com/mcwwindows/kikoz/objects/ 下 13 个方块类的状态定义和形状
//（WindowBarred、Window、ConnectedWindow、WindowBase、ArrowSill、GothicWindow、Blinds、Curtain、CurtainRod、Parapet、
// Shutter、MosaicBlock、OneWayGlass、OneWayPane），以及 26.3 原版 IronBarsBlock / CrossCollisionBlock（马赛克玻璃板）
// 改动：createBlockStateDefinition / registerDefaultState 换成 BlockProps 的 prop / default_value；getShape 之类换成
// BlockBehaviour 的方法，形状按 1/16 换成 0..1；以字节码（javap）为准

//! 窗户模组的 14 个方块类（`com/mcwwindows/kikoz/objects/*` 和原版 `StainedGlassPaneBlock`）。
//!
//! 状态属性、默认状态、轮廓、碰撞、挡光，以及放置、形状更新、右键、连动这些行为（第 12 组照字节码写）。
//!
//! 照原样（26.3 里失效的覆写，按没有覆写算）：
//! - `Blinds.getLightBlock(BlockState, BlockGetter, BlockPos)`（关上时挡 15）：26.3 的方法是 `getLightDampening(BlockState)`，
//!   签名对不上，不会被调用。
//! - `Shutter.getOcclusionShape(BlockState, BlockGetter, BlockPos)`（空的遮挡形状）：26.3 是 `getOcclusionShape(BlockState)`，
//!   不会被调用，遮挡形状仍是轮廓。

use modapi::{BlockBehaviour, BlockCtx, BlockId, BlockKey, BlockProps, BlockView, Box6, Hit, IVec3, InteractionResult, PlaceCtx, Player, Property, Push, Registrar, Slot, StateView};
use std::sync::atomic::AtomicBool;

/// 方块用的是哪个类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    ArrowSill,
    Blinds,
    ConnectedWindow,
    Curtain,
    CurtainRod,
    GothicWindow,
    MosaicBlock,
    OneWayGlass,
    OneWayPane,
    Parapet,
    Shutter,
    /// 原版 `StainedGlassPaneBlock`（马赛克玻璃板）。
    StainedGlassPane,
    Window,
    WindowBarred,
}

/// 用类 `class` 的状态定义和行为注册方块 `mcwwindows:<path>`。
pub fn register(r: &mut Registrar, path: &str, props: BlockProps, class: Class) -> BlockKey {
    match class {
        Class::ArrowSill => r.block(path, window_base(props), ArrowSill),
        Class::Blinds => r.block(path, Blinds::props(props), Blinds),
        Class::ConnectedWindow => r.block(path, ConnectedWindow::props(props), ConnectedWindow::default()),
        Class::Curtain => r.block(path, Curtain::props(props), Curtain),
        Class::CurtainRod => r.block(path, props.prop(facing()), CurtainRod),
        Class::GothicWindow => r.block(path, window_base(props).prop(Property::bool("open")).default_value("open", "false"), GothicWindow::default()),
        Class::MosaicBlock => r.block(path, props.prop(window_part()), MosaicBlock),
        Class::OneWayGlass => r.block(path, props.prop(facing()), OneWayGlass),
        Class::OneWayPane => r.block(path, props.prop(facing()), OneWayPane),
        Class::Parapet => r.block(path, Parapet::props(props), Parapet),
        Class::Shutter => r.block(path, Shutter::props(props), Shutter),
        Class::StainedGlassPane => r.block(path, StainedGlassPane::props(props), StainedGlassPane),
        Class::Window => r.block(path, WindowBarred::props(props).prop(Property::of("part", &["base", "above", "middle", "below"])), Window),
        Class::WindowBarred => r.block(path, WindowBarred::props(props), WindowBarred),
    }
}

// ---------------- 共用 ----------------

/// 26.3 `Block.box`：1/16 为单位的盒子换成 0..1。
const fn bx(x0: f32, y0: f32, z0: f32, x1: f32, y1: f32, z1: f32) -> Box6 {
    [x0 / 16.0, y0 / 16.0, z0 / 16.0, x1 / 16.0, y1 / 16.0, z1 / 16.0]
}

/// `HorizontalDirectionalBlock.FACING`（`BlockStateProperties.HORIZONTAL_FACING`）：取值按 `Direction` 的声明顺序过滤水平方向。
fn facing() -> Property {
    Property::of("facing", &["north", "south", "west", "east"])
}

/// `com/mcwwindows/kikoz/util/WindowPart`。
fn window_part() -> Property {
    Property::of("part", &["base", "top", "middle", "bottom"])
}

/// `WindowBase`：`FACING`、`PART`（`WindowPart`），默认 facing=north。
fn window_base(p: BlockProps) -> BlockProps {
    p.prop(facing()).prop(window_part())
}

fn facing_of(s: &StateView) -> &'static str {
    s.get("facing").unwrap_or("north")
}

/// `facing` 的轴是 X（east、west）。
fn axis_x(s: &StateView) -> bool {
    matches!(facing_of(s), "east" | "west")
}

/// 平开窗、连通窗、单向玻璃板的薄板：`EE` 横在 z=7..9，`NN` 竖在 x=7..9。
const EE: Box6 = bx(0.0, 0.0, 7.0, 16.0, 16.0, 9.0);
const NN: Box6 = bx(7.0, 0.0, 0.0, 9.0, 16.0, 16.0);

/// 轴是 X 时 `NN`，否则 `EE`（`WindowBarred`、`ConnectedWindow`、`OneWayPane` 的 `getShape`）。
fn pane(s: &StateView) -> Vec<Box6> {
    vec![if axis_x(s) { NN } else { EE }]
}

/// 按 facing 取四个形状里的一个（north、south、east、west 的顺序）。
fn by_facing(s: &StateView, n: Box6, so: Box6, e: Box6, w: Box6) -> Vec<Box6> {
    vec![match facing_of(s) {
        "south" => so,
        "east" => e,
        "west" => w,
        _ => n,
    }]
}

// ---------------- 平开窗 ----------------

/// `WindowBarred`（带栏杆的平开窗）。
pub struct WindowBarred;

impl WindowBarred {
    /// `FACING`、`WINDOWSTATE`，默认 facing=north、windowstate=closed；`getPistonPushReaction` 恒为 POPPED。
    fn props(p: BlockProps) -> BlockProps {
        p.prop(facing()).prop(Property::of("windowstate", &["closed", "open_left", "open_right", "locked"])).push_reaction(Push::Pop)
    }
}

/// 平开窗的轮廓和碰撞（`Window` 继承 `WindowBarred` 的这两个方法）。
fn window_shape(s: &StateView) -> Vec<Box6> {
    pane(s)
}

/// 开着（open_left、open_right）时碰撞是 `FIX`：`box(0,0,0,0,0.1,0)` 体积为 0，是空形状。
fn window_collision(s: &StateView) -> Vec<Box6> {
    match s.get("windowstate") {
        Some("open_left" | "open_right") => Vec::new(),
        _ => vec![if matches!(facing_of(s), "north" | "south") { EE } else { NN }],
    }
}

impl BlockBehaviour for WindowBarred {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, player, hit);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        window_shape(s)
    }
    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        window_collision(s)
    }
}

/// `Window`（竖排、可接高的平开窗），继承 `WindowBarred`，多一个 `PART`（`ExtendablePart`），默认 part=base。
pub struct Window;

impl BlockBehaviour for Window {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, state, pos, dir, neighbor);
        todo!()
    }
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, player, hit);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        window_shape(s)
    }
    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        window_collision(s)
    }
}

/// `ConnectedWindow`（连通窗）：`FACING` 只有 north、east，`PART` 是 16 种 `ConnectionStatus`，默认 north、base。
///
/// `wasInteractedWith` 是方块对象上的字段（不是方块状态），每个注册的连通窗方块一份、所有格子共用。
#[derive(Default)]
pub struct ConnectedWindow {
    interacted: AtomicBool,
}

impl ConnectedWindow {
    fn props(p: BlockProps) -> BlockProps {
        p.prop(Property::of(
            "part",
            &["base", "top", "middle", "bottom", "top_l", "top_m", "top_r", "mid_l", "mid_m", "mid_r", "bot_l", "bot_m", "bot_r", "single_l", "single_m", "single_r"],
        ))
        .prop(Property::of("facing", &["north", "east"]))
    }
}

impl BlockBehaviour for ConnectedWindow {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        let _ = (c, state, pos, old);
        todo!()
    }
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, state, pos, dir, neighbor);
        todo!()
    }
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, player, hit);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        pane(s)
    }
}

// ---------------- WindowBase 一族 ----------------

/// `ArrowSill`（箭缝）：形状按 facing × part 取。
///
/// 照原样：`getShape` 的 switch 里 facing=east 取的是 `WEST*` 那组形状、west 取 `EAST*`；south、north 各取自己的。
pub struct ArrowSill;

/// 箭缝的 16 组形状，按 [north, east, south, west] × [base, top, middle, bottom]（字段名 `NORTH`、`NORTH_TOP`、
/// `NORTH_MIDDLE`、`NORTH_BOT`……）。
static ARROW_SILL: [[&[Box6]; 4]; 4] = [
    [
        &[bx(1.0, 3.0, 0.0, 5.0, 13.0, 6.0), bx(0.0, 13.0, 0.0, 6.0, 16.0, 16.0), bx(1.0, 3.0, 10.0, 5.0, 13.0, 16.0), bx(0.0, 0.0, 0.0, 6.0, 3.0, 16.0)],
        &[bx(1.0, 1.0, 10.0, 5.0, 10.0, 16.0), bx(1.0, 1.0, 0.0, 5.0, 10.0, 6.0), bx(1.0, 0.0, 0.0, 5.0, 1.0, 3.0), bx(1.0, 0.0, 13.0, 5.0, 1.0, 16.0), bx(0.0, 10.0, 0.0, 6.0, 16.0, 16.0)],
        &[
            bx(1.0, 1.0, 10.0, 5.0, 15.0, 16.0),
            bx(1.0, 1.0, 0.0, 5.0, 15.0, 6.0),
            bx(1.0, 0.0, 0.0, 5.0, 1.0, 3.0),
            bx(1.0, 0.0, 13.0, 5.0, 1.0, 16.0),
            bx(1.0, 15.0, 0.0, 5.0, 16.0, 3.0),
            bx(1.0, 15.0, 13.0, 5.0, 16.0, 16.0),
        ],
        &[bx(1.0, 6.0, 0.0, 5.0, 15.0, 6.0), bx(1.0, 6.0, 10.0, 5.0, 15.0, 16.0), bx(1.0, 15.0, 13.0, 5.0, 16.0, 16.0), bx(1.0, 15.0, 0.0, 5.0, 16.0, 3.0), bx(0.0, 0.0, 0.0, 6.0, 6.0, 16.0)],
    ],
    [
        &[bx(10.0, 3.0, 11.0, 16.0, 13.0, 15.0), bx(0.0, 13.0, 10.0, 16.0, 16.0, 16.0), bx(0.0, 3.0, 11.0, 6.0, 13.0, 15.0), bx(0.0, 0.0, 10.0, 16.0, 3.0, 16.0)],
        &[bx(0.0, 1.0, 11.0, 6.0, 10.0, 15.0), bx(10.0, 1.0, 11.0, 16.0, 10.0, 15.0), bx(13.0, 0.0, 11.0, 16.0, 1.0, 15.0), bx(0.0, 0.0, 11.0, 3.0, 1.0, 15.0), bx(0.0, 10.0, 10.0, 16.0, 16.0, 16.0)],
        &[
            bx(0.0, 1.0, 11.0, 6.0, 15.0, 15.0),
            bx(10.0, 1.0, 11.0, 16.0, 15.0, 15.0),
            bx(13.0, 0.0, 11.0, 16.0, 1.0, 15.0),
            bx(0.0, 0.0, 11.0, 3.0, 1.0, 15.0),
            bx(13.0, 15.0, 11.0, 16.0, 16.0, 15.0),
            bx(0.0, 15.0, 11.0, 3.0, 16.0, 15.0),
        ],
        &[bx(10.0, 6.0, 11.0, 16.0, 15.0, 15.0), bx(0.0, 6.0, 11.0, 6.0, 15.0, 15.0), bx(0.0, 15.0, 11.0, 3.0, 16.0, 15.0), bx(13.0, 15.0, 11.0, 16.0, 16.0, 15.0), bx(0.0, 0.0, 10.0, 16.0, 6.0, 16.0)],
    ],
    [
        &[bx(11.0, 3.0, 10.0, 15.0, 13.0, 16.0), bx(10.0, 13.0, 0.0, 16.0, 16.0, 16.0), bx(11.0, 3.0, 0.0, 15.0, 13.0, 6.0), bx(10.0, 0.0, 0.0, 16.0, 3.0, 16.0)],
        &[bx(11.0, 1.0, 0.0, 15.0, 10.0, 6.0), bx(11.0, 1.0, 10.0, 15.0, 10.0, 16.0), bx(11.0, 0.0, 13.0, 15.0, 1.0, 16.0), bx(11.0, 0.0, 0.0, 15.0, 1.0, 3.0), bx(10.0, 10.0, 0.0, 16.0, 16.0, 16.0)],
        &[
            bx(11.0, 1.0, 0.0, 15.0, 15.0, 6.0),
            bx(11.0, 1.0, 10.0, 15.0, 15.0, 16.0),
            bx(11.0, 0.0, 13.0, 15.0, 1.0, 16.0),
            bx(11.0, 0.0, 0.0, 15.0, 1.0, 3.0),
            bx(11.0, 15.0, 13.0, 15.0, 16.0, 16.0),
            bx(11.0, 15.0, 0.0, 15.0, 16.0, 3.0),
        ],
        &[bx(11.0, 6.0, 10.0, 15.0, 15.0, 16.0), bx(11.0, 6.0, 0.0, 15.0, 15.0, 6.0), bx(11.0, 15.0, 0.0, 15.0, 16.0, 3.0), bx(11.0, 15.0, 13.0, 15.0, 16.0, 16.0), bx(10.0, 0.0, 0.0, 16.0, 6.0, 16.0)],
    ],
    [
        &[bx(0.0, 3.0, 1.0, 6.0, 13.0, 5.0), bx(0.0, 13.0, 0.0, 16.0, 16.0, 6.0), bx(10.0, 3.0, 1.0, 16.0, 13.0, 5.0), bx(0.0, 0.0, 0.0, 16.0, 3.0, 6.0)],
        &[bx(10.0, 1.0, 1.0, 16.0, 10.0, 5.0), bx(0.0, 1.0, 1.0, 6.0, 10.0, 5.0), bx(0.0, 0.0, 1.0, 3.0, 1.0, 5.0), bx(13.0, 0.0, 1.0, 16.0, 1.0, 5.0), bx(0.0, 10.0, 0.0, 16.0, 16.0, 6.0)],
        &[
            bx(10.0, 1.0, 1.0, 16.0, 15.0, 5.0),
            bx(0.0, 1.0, 1.0, 6.0, 15.0, 5.0),
            bx(0.0, 0.0, 1.0, 3.0, 1.0, 5.0),
            bx(13.0, 0.0, 1.0, 16.0, 1.0, 5.0),
            bx(0.0, 15.0, 1.0, 3.0, 16.0, 5.0),
            bx(13.0, 15.0, 1.0, 16.0, 16.0, 5.0),
        ],
        &[bx(0.0, 6.0, 1.0, 6.0, 15.0, 5.0), bx(10.0, 6.0, 1.0, 16.0, 15.0, 5.0), bx(13.0, 15.0, 1.0, 16.0, 16.0, 5.0), bx(0.0, 15.0, 1.0, 3.0, 16.0, 5.0), bx(0.0, 0.0, 0.0, 16.0, 6.0, 6.0)],
    ],
];

impl BlockBehaviour for ArrowSill {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, state, pos, dir, neighbor);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        // 照原样：east → WEST*，west → EAST*
        let row = match facing_of(s) {
            "east" => 3,
            "west" => 1,
            "south" => 2,
            _ => 0,
        };
        let col = match s.get("part") {
            Some("top") => 1,
            Some("middle") => 2,
            Some("bottom") => 3,
            _ => 0,
        };
        ARROW_SILL[row][col].to_vec()
    }
}

/// `GothicWindow`（哥特窗）：`PART`、`FACING`、`OPEN`，默认 open=false、north、base。
/// 东西向是 `box(3,0,-1,13,16,17)`，南北向是 `box(-1,0,3,17,16,13)`（伸出这一格）。
///
/// `wasInteractedWith` 同连通窗：方块对象上的字段，每个注册的哥特窗方块一份。
#[derive(Default)]
pub struct GothicWindow {
    interacted: AtomicBool,
}

impl BlockBehaviour for GothicWindow {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, state, pos, dir, neighbor);
        todo!()
    }
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, player, hit);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        vec![if axis_x(s) { bx(3.0, 0.0, -1.0, 13.0, 16.0, 17.0) } else { bx(-1.0, 0.0, 3.0, 17.0, 16.0, 13.0) }]
    }
}

/// `Blinds`（百叶窗帘）：`PART` 是它自己的 `GaragePart`（top、bottom，盖掉 `WindowBase` 的 `PART`）、`FACING`、
/// `BLINDSSTATE`（closed、open、raised），默认 north、open、bottom。
pub struct Blinds;

impl Blinds {
    fn props(p: BlockProps) -> BlockProps {
        p.prop(Property::of("part", &["top", "bottom"]))
            .prop(facing())
            .prop(Property::of("blindsstate", &["closed", "open", "raised"]))
            .default_value("blindsstate", "open")
            .default_value("part", "bottom")
    }
}

impl BlockBehaviour for Blinds {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, state, pos, dir, neighbor);
        todo!()
    }
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, player, hit);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        by_facing(s, bx(0.0, 0.0, 12.0, 16.0, 16.0, 15.9), bx(0.0, 0.0, 0.1, 16.0, 16.0, 4.0), bx(0.1, 0.0, 0.0, 4.0, 16.0, 16.0), bx(12.0, 0.0, 0.0, 15.9, 16.0, 16.0))
    }
}

// ---------------- 窗帘、窗帘杆、女儿墙、护窗板 ----------------

/// `Curtain`（窗帘）：`TIED`（13 种）、`FACING`，默认 north、none；碰撞为空。
pub struct Curtain;

impl Curtain {
    fn props(p: BlockProps) -> BlockProps {
        p.prop(Property::of(
            "tied",
            &["none", "left", "right", "half_right_tie", "half_right", "half_right_bottom", "half_left_tie", "half_left", "half_left_bottom", "single", "half_single", "base_wave", "base_half_wave"],
        ))
        .prop(facing())
    }
}

impl BlockBehaviour for Curtain {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, player, hit);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        by_facing(s, bx(0.0, 0.0, 0.0, 2.0, 16.0, 16.0), bx(14.0, 0.0, 0.0, 16.0, 16.0, 16.0), bx(0.0, 0.0, 0.0, 16.0, 16.0, 2.0), bx(0.0, 0.0, 14.0, 16.0, 16.0, 16.0))
    }
    fn collision_shape(&self, _: &StateView) -> Vec<Box6> {
        Vec::new()
    }
}

/// `CurtainRod`（窗帘杆）：只有 `FACING`。
pub struct CurtainRod;

impl BlockBehaviour for CurtainRod {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        by_facing(s, bx(0.0, 0.0, 13.0, 16.0, 3.0, 16.0), bx(0.0, 0.0, 0.0, 16.0, 3.0, 3.0), bx(0.0, 0.0, 0.0, 3.0, 3.0, 16.0), bx(13.0, 0.0, 0.0, 16.0, 3.0, 16.0))
    }
}

/// `Parapet`（女儿墙）：`FACING`、`part`（`Flower`：flower、empty），默认 north、empty。
pub struct Parapet;

impl Parapet {
    fn props(p: BlockProps) -> BlockProps {
        p.prop(facing()).prop(Property::of("part", &["flower", "empty"])).default_value("part", "empty")
    }
}

impl BlockBehaviour for Parapet {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, state, pos, dir, neighbor);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        by_facing(s, bx(0.0, 12.0, 0.0, 7.0, 16.0, 16.0), bx(9.0, 12.0, 0.0, 16.0, 16.0, 16.0), bx(0.0, 12.0, 0.0, 16.0, 16.0, 7.0), bx(0.0, 12.0, 9.0, 16.0, 16.0, 16.0))
    }
}

/// `Shutter`（护窗板）：`FACING`、`OPEN`、`HINGE`，默认 north、false、left；形状按 facing × hinge 取，和开没开无关。
pub struct Shutter;

impl Shutter {
    fn props(p: BlockProps) -> BlockProps {
        p.prop(facing()).prop(Property::bool("open")).prop(Property::of("hinge", &["left", "right"])).default_value("open", "false")
    }
}

impl BlockBehaviour for Shutter {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, hit: Hit) -> InteractionResult {
        let _ = (c, stack, state, pos, player, hit);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        let right = s.get("hinge") == Some("right");
        vec![match (facing_of(s), right) {
            ("south", false) => bx(14.0, 0.0, 0.0, 16.0, 16.0, 11.0),
            ("south", true) => bx(14.0, 0.0, 5.0, 16.0, 16.0, 16.0),
            ("west", false) => bx(5.0, 0.0, 14.0, 16.0, 16.0, 16.0),
            ("west", true) => bx(0.0, 0.0, 14.0, 11.0, 16.0, 16.0),
            ("east", false) => bx(0.0, 0.0, 0.0, 11.0, 16.0, 2.0),
            ("east", true) => bx(5.0, 0.0, 0.0, 16.0, 16.0, 2.0),
            (_, false) => bx(0.0, 0.0, 5.0, 2.0, 16.0, 16.0),
            (_, true) => bx(0.0, 0.0, 0.0, 2.0, 16.0, 11.0),
        }]
    }
}

// ---------------- 玻璃 ----------------

/// `MosaicBlock`（马赛克玻璃，继承 `StainedGlassBlock` → `TransparentBlock`）：只有 `PART`（`WindowPart`），默认 base；整格。
pub struct MosaicBlock;

impl BlockBehaviour for MosaicBlock {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, state, pos, dir, neighbor);
        todo!()
    }
    /// `TransparentBlock.propagatesSkylightDown` 恒为 true，又不是 solidRender（noOcclusion），所以挡光 0。
    fn get_light_dampening(&self, _: &StateView) -> Option<u8> {
        Some(0)
    }
}

/// `OneWayGlass`（单向玻璃，继承 `HalfTransparentBlock`）：只有 `FACING`；整格。
pub struct OneWayGlass;

impl BlockBehaviour for OneWayGlass {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
}

/// `OneWayPane`（单向玻璃板，继承 `OneWayGlass`）：形状同平开窗的薄板。
pub struct OneWayPane;

impl BlockBehaviour for OneWayPane {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        pane(s)
    }
}

/// 原版 `StainedGlassPaneBlock`（→ `IronBarsBlock` → `CrossCollisionBlock(2, 16, 2, 16, 16)`）：`NORTH`、`EAST`、`WEST`、
/// `SOUTH`、`WATERLOGGED`，默认都是 false。柱子 `column(2, 0, 16)`，每连一边加一条 2 宽的臂；轮廓和碰撞一样。
pub struct StainedGlassPane;

impl StainedGlassPane {
    fn props(p: BlockProps) -> BlockProps {
        let mut p = p;
        for side in ["north", "east", "west", "south", "waterlogged"] {
            p = p.prop(Property::bool(side)).default_value(side, "false");
        }
        p
    }
}

impl BlockBehaviour for StainedGlassPane {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let _ = c;
        todo!()
    }
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        let _ = (c, state, pos, dir, neighbor);
        todo!()
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        let mut v = vec![bx(7.0, 0.0, 7.0, 9.0, 16.0, 9.0)];
        // Shapes.rotateHorizontal(boxZ(2, 0, 16, 0, 8))：north 的臂转到另外三边
        for (side, arm) in [
            ("north", bx(7.0, 0.0, 0.0, 9.0, 16.0, 8.0)),
            ("east", bx(8.0, 0.0, 7.0, 16.0, 16.0, 9.0)),
            ("south", bx(7.0, 0.0, 8.0, 9.0, 16.0, 16.0)),
            ("west", bx(0.0, 0.0, 7.0, 8.0, 16.0, 9.0)),
        ] {
            if s.get(side) == Some("true") {
                v.push(arm);
            }
        }
        v
    }
    /// `CrossCollisionBlock.propagatesSkylightDown` 是 `!waterlogged`；不是 solidRender，所以泡水时挡 1、否则 0。
    fn get_light_dampening(&self, s: &StateView) -> Option<u8> {
        Some(if s.get("waterlogged") == Some("true") { 1 } else { 0 })
    }
}
