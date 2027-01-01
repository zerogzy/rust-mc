// 照抄 Macaw's Windows 2.4.3（mc26.3 neoforge）com/mcwwindows/kikoz/objects/ 下 14 个方块类的状态定义和形状
//（WindowBarred、Window、ConnectedWindow、WindowBase、ArrowSill、GothicWindow、Blinds、Curtain、CurtainRod、Parapet、
// Shutter、MosaicBlock、OneWayGlass、OneWayPane），以及 26.3 原版 IronBarsBlock / CrossCollisionBlock（马赛克玻璃板）
// 改动：createBlockStateDefinition / registerDefaultState 换成 BlockProps 的 prop / default_value；getShape、useItemOn、
// getStateForPlacement、updateShape、onPlace 换成 BlockBehaviour 的同名方法，形状按 1/16 换成 0..1；Level、BlockPos、Direction
// 换成 BlockCtx / BlockView、IVec3、方向名；`getBlock() == this` 换成和传进来的状态比是不是同一种方块；以 26.3 jar 的字节码
// （javap）为准，和 1.21.1 反编译源码不一样的地方在各处注释里写明

//! 窗户模组用到的方块类：原模组 `com/mcwwindows/kikoz/objects/` 的 14 个，加上原版 `StainedGlassPaneBlock`（马赛克玻璃板）。
//! `WindowBase` 没有自己的结构体（它的规则在 `base_part` 里，箭缝和马赛克玻璃共用），所以结构体是原模组 13 个加
//! `StainedGlassPane`，共 14 个。
//!
//! 状态属性、默认状态、轮廓、碰撞、挡光，以及放置、形状更新、右键、连动这些行为（第 12 组照字节码写）。
//!
//! 和 1.21.1 源码不一样的地方（以 26.3 字节码为准）：
//! - 右键不处理时，1.21.1 返回 `ItemInteractionResult.PASS_TO_DEFAULT_BLOCK_INTERACTION`（接着调 `useWithoutItem`），26.3 的
//!   `useItemOn` 返回 `InteractionResult.PASS`（不再调 `useWithoutItem`，直接轮到物品自己的使用）。这些类都没覆写
//!   `useWithoutItem`，结果一样。
//! - 平开窗的活塞推动反应：1.21.1 是 `DESTROY`，26.3 是 `POPPED`。
//!
//! 照原样（26.3 里失效的覆写，按没有覆写算）：
//! - `Blinds.getLightBlock(BlockState, BlockGetter, BlockPos)`（关上时挡 15）：26.3 的方法是 `getLightDampening(BlockState)`，
//!   签名对不上，不会被调用。
//! - `Shutter.getOcclusionShape(BlockState, BlockGetter, BlockPos)`（空的遮挡形状）：26.3 是 `getOcclusionShape(BlockState)`，
//!   不会被调用，遮挡形状仍是轮廓。

use modapi::{BlockBehaviour, BlockCtx, BlockId, BlockKey, BlockProps, BlockView, Box6, DVec3, FluidState, Hit, IVec3, Identifier, InteractionResult, Mirror, PlaceCtx, Player, Property, Push, Registrar, Rotation, Slot, StateView, Support, reg};
use std::sync::atomic::{AtomicBool, Ordering};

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
        Class::CurtainRod => r.block(path, props.extends(HORIZONTAL_DIRECTIONAL).prop(facing()), CurtainRod),
        Class::GothicWindow => r.block(path, window_base(props).prop(Property::bool("open")).default_value("open", "false"), GothicWindow::default()),
        Class::MosaicBlock => r.block(path, props.extends(STAINED_GLASS).prop(window_part()), MosaicBlock),
        Class::OneWayGlass => r.block(path, props.extends(HALF_TRANSPARENT).prop(facing()), OneWayGlass),
        Class::OneWayPane => r.block(path, props.extends(HALF_TRANSPARENT).prop(facing()), OneWayPane),
        Class::Parapet => r.block(path, Parapet::props(props), Parapet),
        Class::Shutter => r.block(path, Shutter::props(props), Shutter),
        Class::StainedGlassPane => r.block(path, StainedGlassPane::props(props.extends(STAINED_GLASS_PANE)), StainedGlassPane),
        Class::Window => r.block(path, WindowBarred::props(props).prop(Property::of("part", &EXTENDABLE_PART)), Window),
        Class::WindowBarred => r.block(path, WindowBarred::props(props), WindowBarred),
    }
}

// ---------------- 共用 ----------------

/// 各类继承的原版类（design.md D4 的类链，写法同原版导出）：原版按 `instanceof` 判断的地方认得到它们。
const HORIZONTAL_DIRECTIONAL: &str = "HorizontalDirectionalBlock>Block>BlockBehaviour";
const HALF_TRANSPARENT: &str = "HalfTransparentBlock>Block>BlockBehaviour";
const STAINED_GLASS: &str = "StainedGlassBlock>TransparentBlock>HalfTransparentBlock>Block>BlockBehaviour";
const STAINED_GLASS_PANE: &str = "StainedGlassPaneBlock>IronBarsBlock>CrossCollisionBlock>Block>BlockBehaviour";

/// 枚举属性的取值，按 Java 枚举的声明顺序（`cycle`、`ordinal` 照它；注册表里默认值会排到第一个，不能拿注册表的顺序当 ordinal）。
const WINDOW_PART: [&str; 4] = ["base", "top", "middle", "bottom"];
const EXTENDABLE_PART: [&str; 4] = ["base", "above", "middle", "below"];
const CONNECTION_STATUS: [&str; 16] =
    ["base", "top", "middle", "bottom", "top_l", "top_m", "top_r", "mid_l", "mid_m", "mid_r", "bot_l", "bot_m", "bot_r", "single_l", "single_m", "single_r"];
const TIED: [&str; 13] =
    ["none", "left", "right", "half_right_tie", "half_right", "half_right_bottom", "half_left_tie", "half_left", "half_left_bottom", "single", "half_single", "base_wave", "base_half_wave"];

// ---------------- 方向、状态的小工具 ----------------

/// `sim::place` 的方向编号（E W UP DOWN S N）对应的 `Direction` 名字。
const DIR_NAMES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
const UP: IVec3 = IVec3::new(0, 1, 0);

/// `Direction.getClockWise`（从上往下看顺时针，只有水平方向）。
fn cw(f: &str) -> &'static str {
    match f {
        "north" => "east",
        "east" => "south",
        "south" => "west",
        _ => "north",
    }
}

/// `Direction.getCounterClockWise`。
fn ccw(f: &str) -> &'static str {
    match f {
        "north" => "west",
        "west" => "south",
        "south" => "east",
        _ => "north",
    }
}

/// `Direction.getOpposite`（水平方向）。
fn opposite(f: &str) -> &'static str {
    match f {
        "north" => "south",
        "south" => "north",
        "east" => "west",
        _ => "east",
    }
}

/// `Direction.getStepX/Z`（水平方向）。
fn step(f: &str) -> IVec3 {
    match f {
        "north" => IVec3::new(0, 0, -1),
        "south" => IVec3::new(0, 0, 1),
        "east" => IVec3::new(1, 0, 0),
        _ => IVec3::new(-1, 0, 0),
    }
}

/// 玩家水平朝向的名字（`BlockPlaceContext.getHorizontalDirection`）。
fn looking(c: &PlaceCtx) -> &'static str {
    DIR_NAMES[c.horizontal_direction()]
}

/// 属性的值（没有这个属性是空串）。
fn val(s: BlockId, prop: &str) -> &'static str {
    reg().get(s, prop).unwrap_or("")
}

fn set(s: BlockId, prop: &str, v: &str) -> BlockId {
    reg().with(s, prop, v)
}

/// `rotate`：`state.setValue(FACING, rotation.rotate(state.getValue(FACING)))`。
fn turned(s: BlockId, rotation: Rotation) -> BlockId {
    set(s, "facing", rotation.rotate(reg().get(s, "facing").unwrap_or("north")))
}

/// `mirror`：`state.rotate(mirror.getRotation(state.getValue(FACING)))`（只有 `WindowBarred`、`Window`、`CurtainRod` 写了）。
fn mirrored(s: BlockId, mirror: Mirror) -> BlockId {
    turned(s, mirror.rotation_of(reg().get(s, "facing").unwrap_or("north")))
}

fn same(a: BlockId, b: BlockId) -> bool {
    reg().same_block(a, b)
}

/// `BlockState.cycle(prop)`：按 Java 枚举顺序 `order` 换到下一个，最后一个之后回到第一个。
fn cycle(s: BlockId, prop: &str, order: &[&str]) -> BlockId {
    let i = order.iter().position(|v| *v == val(s, prop)).unwrap_or(0);
    set(s, prop, order[(i + 1) % order.len()])
}

/// 布尔属性的 `cycle`。
fn flip(s: BlockId, prop: &str) -> BlockId {
    reg().with_bool(s, prop, val(s, prop) != "true")
}

/// 手里是不是物品 `ident`（`stack.getItem() == ItemInit.KEY.get()` 之类；空手是 `minecraft:air`，什么都不是）。
fn holding(stack: Slot, ident: &str) -> bool {
    stack.is_some_and(|s| reg().item_ident(s.id).is_some_and(|i| i.as_str() == ident))
}

/// 手里是不是这个方块自己的物品（`stack.getItem() == this.asItem()`）。
fn holding_self(stack: Slot, state: BlockId) -> bool {
    let r = reg();
    stack.is_some_and(|s| r.item_id(s.id).is_some() && r.item_id(s.id) == r.item_id(state))
}

/// `level.playSound(null, pos, sound, BLOCKS, 0.5F, level.getRandom().nextFloat() * 0.1F + 0.8F)`。
fn play(c: &mut BlockCtx, pos: IVec3, sound: &str) {
    let pitch = c.random_float() * 0.1 + 0.8;
    c.sound(pos, Identifier::parse(sound).expect("声音名"), 0.5, pitch);
}

/// `WindowBase.WindowState`（箭孔、哥特窗、马赛克玻璃同一条规则）：上下都是同种为 middle，只有下方为 top，只有上方为
/// bottom，都没有为 base。`get` 读世界（放置时是放之前的世界）。
fn base_part(get: &dyn Fn(IVec3) -> BlockId, state: BlockId, pos: IVec3) -> BlockId {
    let above = same(get(pos + UP), state);
    let below = same(get(pos - UP), state);
    set(
        state,
        "part",
        match (above, below) {
            (true, true) => "middle",
            (false, true) => "top",
            (true, false) => "bottom",
            (false, false) => "base",
        },
    )
}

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
    Property::of("part", &WINDOW_PART)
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

/// `WindowBarred.useItemOn`（`Window` 继承它）。
fn barred_use(c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, hit: Hit) -> InteractionResult {
    let ws = val(state, "windowstate");
    if holding(stack.clone(), "mcwwindows:key") {
        // 钥匙：没锁就锁上、锁着就解开，扩散到窗面里相连的同种同朝向的窗
        lock_window(c, state, pos, ws != "locked", val(state, "facing"), 1000);
        play(c, pos, "minecraft:block.iron_trapdoor.close");
        // 照原样：这一格在上面的扩散里已经改过，这里再按右键前的状态设一次（结果一样，setBlock 不再改）
        c.set_block(pos, set(state, "windowstate", if ws == "locked" { "closed" } else { "locked" }), 10);
        return InteractionResult::Success;
    }
    if ws == "locked" || holding_self(stack, state) {
        return InteractionResult::Pass;
    }
    let target = if ws == "closed" {
        let t = hinge(val(state, "facing"), pos, hit.point);
        toggle_window_state(c, state, pos, t);
        play(c, pos, "mcwwindows:block.window_open");
        t
    } else {
        toggle_window_state(c, state, pos, "closed");
        play(c, pos, "mcwwindows:block.window_close");
        "closed"
    };
    c.set_block(pos, set(state, "windowstate", target), 10);
    InteractionResult::Success
}

/// `WindowBarred.getHingeDirectionFromContext`：按点到的位置定往哪边开。
fn hinge(facing: &str, pos: IVec3, point: DVec3) -> &'static str {
    let s = step(facing);
    let x = point.x - pos.x as f64;
    let z = point.z - pos.z as f64;
    let left = s.x < 0 && z < 0.5 || s.x > 0 && z > 0.5 || s.z < 0 && x > 0.5 || s.z > 0 && x < 0.5;
    if left { "open_left" } else { "open_right" }
}

/// `WindowBarred.toggleWindowState`：这一格改成 `target`，再往上、往下连动。
fn toggle_window_state(c: &mut BlockCtx, me: BlockId, pos: IVec3, target: &str) {
    let s = c.get(pos);
    let facing = val(s, "facing");
    if val(s, "windowstate") == target {
        return;
    }
    c.set(pos, set(s, "windowstate", target));
    toggle_adjacent(c, me, pos + UP, facing, target, 0, 100);
    toggle_adjacent(c, me, pos - UP, facing, target, 0, 100);
}

/// `WindowBarred.toggleAdjacentWindows`：同种、同朝向的窗一直往上下传，最多 100 层；碰到已经是 `target` 的就停。
fn toggle_adjacent(c: &mut BlockCtx, me: BlockId, p: IVec3, dir: &str, target: &str, depth: i32, max: i32) {
    let s = c.get(p);
    if depth > max || !same(s, me) || val(s, "facing") != dir {
        return;
    }
    if val(s, "windowstate") != target {
        c.set(p, set(s, "windowstate", target));
        toggle_adjacent(c, me, p + UP, dir, target, depth + 1, max);
        toggle_adjacent(c, me, p - UP, dir, target, depth + 1, max);
    }
}

/// `WindowBarred.lockWindow`：同种、同朝向、锁没锁和目标不同的窗改掉，再往窗面里的两个水平方向、上下各 1、2 格传，
/// 每传一步 `depth` 减 2。
fn lock_window(c: &mut BlockCtx, me: BlockId, p: IVec3, lock: bool, dir: &str, depth: i32) {
    if depth <= 0 {
        return;
    }
    let s = c.get(p);
    if !same(s, me) {
        return;
    }
    let f = val(s, "facing");
    if (val(s, "windowstate") == "locked") != lock && f == dir {
        c.set(p, set(s, "windowstate", if lock { "locked" } else { "closed" }));
        let sides = if matches!(f, "east" | "west") { ["south", "north"] } else { ["east", "west"] };
        for d in sides {
            lock_window(c, me, p + step(d), lock, dir, depth - 2);
        }
        for i in 1..=2 {
            lock_window(c, me, p + UP * i, lock, dir, depth - 2);
            lock_window(c, me, p - UP * i, lock, dir, depth - 2);
        }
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
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        mirrored(state, mirror)
    }
    /// `defaultBlockState().setValue(FACING, getHorizontalDirection())`。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(set(c.default, "facing", looking(c)))
    }
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _player: &Player, hit: Hit) -> InteractionResult {
        barred_use(c, stack, state, pos, hit)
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
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        mirrored(state, mirror)
    }
    /// `WindowBarred.getStateForPlacement` 再 `WindowState`，再设一次朝向。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let s = set(c.default, "facing", looking(c));
        Some(set(extendable_part(&|p| c.view.get(p), s, c.pos), "facing", looking(c)))
    }
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _dir: usize, _neighbor: BlockId) -> BlockId {
        extendable_part(&|p| c.get(p), state, pos)
    }
    // onPlace 照原样不覆写：26.3 的 Window.onPlace 算了 WindowState 但丢掉了结果
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _player: &Player, hit: Hit) -> InteractionResult {
        barred_use(c, stack, state, pos, hit)
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        window_shape(s)
    }
    fn collision_shape(&self, s: &StateView) -> Vec<Box6> {
        window_collision(s)
    }
}

/// `Window.WindowState`：上下都是同种为 middle，只有下方为 above，只有上方为 below，都没有为 base。
fn extendable_part(get: &dyn Fn(IVec3) -> BlockId, state: BlockId, pos: IVec3) -> BlockId {
    let above = same(get(pos + UP), state);
    let below = same(get(pos - UP), state);
    set(
        state,
        "part",
        match (above, below) {
            (true, true) => "middle",
            (false, true) => "above",
            (true, false) => "below",
            (false, false) => "base",
        },
    )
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
        p.prop(Property::of("part", &CONNECTION_STATUS)).prop(Property::of("facing", &["north", "east"]))
    }

    /// `ConnectedWindow.WindowState`：竖向按上下，横向按 facing（north 看东西，east 看南北）。六个邻居只看是不是同种方块。
    fn part(get: &dyn Fn(IVec3) -> BlockId, state: BlockId, pos: IVec3) -> BlockId {
        let is = |d: IVec3| same(get(pos + d), state);
        let (above, below) = (is(UP), is(-UP));
        let (north, east, south, west) = (is(step("north")), is(step("east")), is(step("south")), is(step("west")));
        // 竖向：只有下方为顶，上下都有为中，只有上方为底，都没有为单层
        let row = match (above, below) {
            (false, true) => 0,
            (true, true) => 1,
            (true, false) => 2,
            (false, false) => 3,
        };
        const PLAIN: [&str; 4] = ["top", "middle", "bottom", "base"];
        const SIDE: [[&str; 3]; 4] = [["top_l", "top_m", "top_r"], ["mid_l", "mid_m", "mid_r"], ["bot_l", "bot_m", "bot_r"], ["single_l", "single_m", "single_r"]];
        // 横向：(左, 右) 两侧有没有同种；north 时左是西、右是东，east 时左是北、右是南
        let (l, r) = match val(state, "facing") {
            "north" => (west, east),
            "east" => (north, south),
            _ => return set(state, "part", "base"),
        };
        set(
            state,
            "part",
            match (l, r) {
                (true, true) => SIDE[row][1],
                (true, false) => SIDE[row][0],
                (false, true) => SIDE[row][2],
                (false, false) => PLAIN[row],
            },
        )
    }
}

impl BlockBehaviour for ConnectedWindow {
    /// 朝向只有 north、east：west 当 east，south 当 north。照原样：分段按默认状态（facing=north）算，再设朝向；
    /// 写进世界后 `on_place` 按真实朝向重算。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let f = match looking(c) {
            "west" => "east",
            "south" => "north",
            f => f,
        };
        Some(set(Self::part(&|p| c.view.get(p), c.default, c.pos), "facing", f))
    }
    /// 原来不是同种方块时，按邻居重算（标志 2，邻居不收邻居变化），并清掉锤子的标记。
    fn on_place(&self, c: &mut BlockCtx, state: BlockId, pos: IVec3, old: BlockId) {
        if !same(old, state) {
            let s = Self::part(&|p| c.get(p), state, pos);
            c.set_block(pos, s, 2);
            self.interacted.store(false, Ordering::Relaxed);
        }
    }
    /// 照原样：锤子用过以后（`wasInteractedWith`）这种连通窗不再按邻居重算。
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _dir: usize, _neighbor: BlockId) -> BlockId {
        if self.interacted.load(Ordering::Relaxed) {
            return state;
        }
        Self::part(&|p| c.get(p), state, pos)
    }
    /// 锤子或剪刀：`part` 换到下一个，并打上标记。
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        if holding(stack.clone(), "mcwwindows:hammer") || holding(stack, "minecraft:shears") {
            c.set(pos, cycle(state, "part", &CONNECTION_STATUS));
            self.interacted.store(true, Ordering::Relaxed);
            return InteractionResult::Success;
        }
        InteractionResult::Pass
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
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    /// `WindowBase.getStateForPlacement`：分段照 `WindowState`，朝向是玩家朝向逆时针转 90°。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(set(base_part(&|p| c.view.get(p), c.default, c.pos), "facing", ccw(looking(c))))
    }
    /// `WindowBase.updateShape`。`onPlace` 照原样不覆写：26.3 的 WindowBase.onPlace 算了 WindowState 但丢掉了结果。
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _dir: usize, _neighbor: BlockId) -> BlockId {
        base_part(&|p| c.get(p), state, pos)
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
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    /// `WindowBase.getStateForPlacement` 再 `WindowState`，朝向改成玩家朝向的反方向。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let get = |p| c.view.get(p);
        let s = set(base_part(&get, c.default, c.pos), "facing", ccw(looking(c)));
        Some(set(base_part(&get, s, c.pos), "facing", opposite(looking(c))))
    }
    /// 照原样：锤子用过以后这种哥特窗不再按邻居重算，标记永远不清（26.3 的 onPlace 不清，算了 WindowState 也丢掉了）。
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _dir: usize, _neighbor: BlockId) -> BlockId {
        if self.interacted.load(Ordering::Relaxed) {
            return state;
        }
        base_part(&|p| c.get(p), state, pos)
    }
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        if holding_self(stack.clone(), state) {
            return InteractionResult::Pass;
        }
        if holding(stack, "mcwwindows:hammer") {
            c.set(pos, cycle(state, "part", &WINDOW_PART));
            self.interacted.store(true, Ordering::Relaxed);
            return InteractionResult::Success;
        }
        gothic_open(c, state, pos, val(state, "open") != "true", val(state, "facing"));
        play(c, pos, "mcwwindows:block.bars_open");
        // 照原样：这一格在上面已经改过，这里再按右键前的状态翻一次（结果一样）
        c.set_block(pos, flip(state, "open"), 10);
        InteractionResult::Success
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        vec![if axis_x(s) { bx(3.0, 0.0, -1.0, 13.0, 16.0, 17.0) } else { bx(-1.0, 0.0, 3.0, 17.0, 16.0, 13.0) }]
    }
}

/// `GothicWindow.openWindow`：同种、同朝向、开关和目标不同的窗改掉，再往周围 3×3×3（含自己）传。
///
/// 照原样（用户定）：递归，没有深度上限；相连的太多时栈溢出，和原模组一样会崩。
fn gothic_open(c: &mut BlockCtx, me: BlockId, p: IVec3, open: bool, dir: &str) {
    let s = c.get(p);
    if !same(s, me) || (val(s, "open") == "true") == open || val(s, "facing") != dir {
        return;
    }
    c.set(p, reg().with_bool(s, "open", open));
    for x in -1..=1 {
        for y in -1..=1 {
            for z in -1..=1 {
                gothic_open(c, me, p + IVec3::new(x, y, z), open, dir);
            }
        }
    }
}

/// `Blinds`（百叶窗帘）：`PART` 是它自己的 `GaragePart`（top、bottom，盖掉 `WindowBase` 的 `PART`）、`FACING`、
/// `BLINDSSTATE`（closed、open、raised），默认 north、open、bottom。
pub struct Blinds;

impl Blinds {
    /// `Blinds.WindowState`（盖掉 `WindowBase` 的）：上下都是同种或只有上方为 bottom，否则为 top。
    fn part(get: &dyn Fn(IVec3) -> BlockId, state: BlockId, pos: IVec3) -> BlockId {
        let above = same(get(pos + UP), state);
        let below = same(get(pos - UP), state);
        set(
            state,
            "part",
            match (above, below) {
                (true, true) => "bottom",
                (false, true) => "top",
                (true, false) => "bottom",
                (false, false) => "top",
            },
        )
    }

    fn props(p: BlockProps) -> BlockProps {
        p.prop(Property::of("part", &["top", "bottom"]))
            .prop(facing())
            .prop(Property::of("blindsstate", &["closed", "open", "raised"]))
            .default_value("blindsstate", "open")
            .default_value("part", "bottom")
    }
}

impl BlockBehaviour for Blinds {
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    /// `WindowBase.getStateForPlacement`（分段用的是 `Blinds.WindowState`）再 `WindowState`，朝向改成玩家朝向的反方向。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let get = |p| c.view.get(p);
        let s = set(Self::part(&get, c.default, c.pos), "facing", ccw(looking(c)));
        Some(set(Self::part(&get, s, c.pos), "facing", opposite(looking(c))))
    }
    /// 继承 `WindowBase.updateShape`，调的是 `Blinds.WindowState`。
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _dir: usize, _neighbor: BlockId) -> BlockId {
        Self::part(&|p| c.get(p), state, pos)
    }
    /// 不是这种百叶窗的物品：`blindsstate` 换到下一个（closed → open → raised → closed），先播声音再扩散。
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        if holding_self(stack, state) {
            return InteractionResult::Pass;
        }
        let next = match val(state, "blindsstate") {
            "closed" => "open",
            "open" => "raised",
            _ => "closed",
        };
        play(c, pos, "mcwwindows:block.blinds_close");
        toggle_blinds(c, state, pos, next, 1000);
        InteractionResult::Success
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        by_facing(s, bx(0.0, 0.0, 12.0, 16.0, 16.0, 15.9), bx(0.0, 0.0, 0.1, 16.0, 16.0, 4.0), bx(0.1, 0.0, 0.0, 4.0, 16.0, 16.0), bx(12.0, 0.0, 0.0, 15.9, 16.0, 16.0))
    }
}

/// `Blinds.toggleBlinds`：同种、状态和目标不同的改掉，再按南、北、东、西、下、上的顺序传，不看朝向，每步 `depth` 减 1。
fn toggle_blinds(c: &mut BlockCtx, me: BlockId, p: IVec3, target: &str, depth: i32) {
    if depth <= 0 {
        return;
    }
    let s = c.get(p);
    if !same(s, me) {
        return;
    }
    if val(s, "blindsstate") != target {
        c.set(p, set(s, "blindsstate", target));
        for d in [step("south"), step("north"), step("east"), step("west"), -UP, UP] {
            toggle_blinds(c, me, p + d, target, depth - 1);
        }
    }
}

// ---------------- 窗帘、窗帘杆、女儿墙、护窗板 ----------------

/// `Curtain`（窗帘）：`TIED`（13 种）、`FACING`，默认 north、none；碰撞为空。
pub struct Curtain;

impl Curtain {
    fn props(p: BlockProps) -> BlockProps {
        p.prop(Property::of("tied", &TIED)).prop(facing())
    }
}

impl BlockBehaviour for Curtain {
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    /// `Block.getStateForPlacement`（默认状态），朝向是玩家朝向顺时针转 90°。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(set(c.default, "facing", cw(looking(c))))
    }
    /// 不是这种窗帘的物品：`tied` 往后换一个，蹲着往前换一个（标志 2），不播声音。
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, player: &Player, _hit: Hit) -> InteractionResult {
        if holding_self(stack, state) {
            return InteractionResult::Pass;
        }
        let d: i32 = if player.crouching { -1 } else { 1 };
        let n = TIED.len() as i32;
        let i = TIED.iter().position(|v| *v == val(state, "tied")).unwrap_or(0) as i32;
        c.set_block(pos, set(state, "tied", TIED[((i + d + n) % n) as usize]), 2);
        InteractionResult::Success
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
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        mirrored(state, mirror)
    }
    /// 朝向是玩家朝向的反方向。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(set(c.default, "facing", opposite(looking(c))))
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
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    /// `part` 看正上方是不是花盆（`Flower.byState`），朝向是玩家朝向顺时针转 90°。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let s = set(c.default, "part", flower(c.view.get(c.pos + UP)));
        Some(set(s, "facing", cw(looking(c))))
    }
    /// 只有上方变了才重算 `part`，其他方向照父类原样返回。
    fn update_shape(&self, _c: &BlockView, state: BlockId, _pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        if DIR_NAMES[dir] == "up" { set(state, "part", flower(neighbor)) } else { state }
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        by_facing(s, bx(0.0, 12.0, 0.0, 7.0, 16.0, 16.0), bx(9.0, 12.0, 0.0, 16.0, 16.0, 16.0), bx(0.0, 12.0, 0.0, 16.0, 16.0, 7.0), bx(0.0, 12.0, 9.0, 16.0, 16.0, 16.0))
    }
}

/// `Parapet.Flower.byState`：在 `#minecraft:flower_pots` 里为 flower，否则 empty。
fn flower(s: BlockId) -> &'static str {
    if reg().tag(s, "minecraft:flower_pots") { "flower" } else { "empty" }
}

/// `Shutter`（护窗板）：`FACING`、`OPEN`、`HINGE`，默认 north、false、left；形状按 facing × hinge 取，和开没开无关。
pub struct Shutter;

impl Shutter {
    fn props(p: BlockProps) -> BlockProps {
        p.prop(facing()).prop(Property::bool("open")).prop(Property::of("hinge", &["left", "right"])).default_value("open", "false")
    }
}

impl BlockBehaviour for Shutter {
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    /// `hinge` 照 `getHinge`（按玩家朝向和点的位置），朝向是玩家朝向顺时针转 90°。`updateShape` 只调父类，不覆写。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let s = step(looking(c));
        let at = c.click_location();
        let x = at.x - c.pos.x as f64;
        let z = at.z - c.pos.z as f64;
        let right = s.x < 0 && z < 0.5 || s.x > 0 && z > 0.5 || s.z < 0 && x > 0.5 || s.z > 0 && x < 0.5;
        let st = set(c.default, "hinge", if right { "right" } else { "left" });
        Some(set(st, "facing", cw(looking(c))))
    }
    /// 不是这种护窗板的物品：开关取反，扩散到相连的同朝向护窗板，再把这一格设一次（标志 2）。
    fn use_item_on(&self, c: &mut BlockCtx, stack: Slot, state: BlockId, pos: IVec3, _player: &Player, _hit: Hit) -> InteractionResult {
        if holding_self(stack, state) {
            return InteractionResult::Pass;
        }
        toggle_shutter(c, state, pos, val(state, "open") != "true", val(state, "facing"), 100);
        play(c, pos, "mcwwindows:block.window_open");
        c.set_block(pos, flip(state, "open"), 2);
        InteractionResult::Success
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

/// `Shutter.toggleShutter`：同种、同朝向、开关和目标不同的改掉，再按南 1、北 1、东 1、西 1、下 1、下 2、上 1 格的顺序传，
/// 每步 `depth` 减 2（照原样：往下能隔一格，往上不能）。
fn toggle_shutter(c: &mut BlockCtx, me: BlockId, p: IVec3, open: bool, dir: &str, depth: i32) {
    if depth <= 0 {
        return;
    }
    let s = c.get(p);
    if !same(s, me) {
        return;
    }
    if (val(s, "open") == "true") != open && val(s, "facing") == dir {
        c.set(p, reg().with_bool(s, "open", open));
        for d in [step("south"), step("north"), step("east"), step("west"), -UP, -UP * 2, UP] {
            toggle_shutter(c, me, p + d, open, dir, depth - 2);
        }
    }
}

// ---------------- 玻璃 ----------------

/// `MosaicBlock`（马赛克玻璃，继承 `StainedGlassBlock` → `TransparentBlock`）：只有 `PART`（`WindowPart`），默认 base；整格。
pub struct MosaicBlock;

impl BlockBehaviour for MosaicBlock {
    /// `StainedGlassBlock.getStateForPlacement`（默认状态）再 `WindowState`（同 `WindowBase`）。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(base_part(&|p| c.view.get(p), c.default, c.pos))
    }
    /// `onPlace` 照原样不覆写：算了 WindowState 但丢掉了结果。
    fn update_shape(&self, c: &BlockView, state: BlockId, pos: IVec3, _dir: usize, _neighbor: BlockId) -> BlockId {
        base_part(&|p| c.get(p), state, pos)
    }
    /// `TransparentBlock.propagatesSkylightDown` 恒为 true，又不是 solidRender（noOcclusion），所以挡光 0。
    fn get_light_dampening(&self, _: &StateView) -> Option<u8> {
        Some(0)
    }
}

/// `OneWayGlass`（单向玻璃，继承 `HalfTransparentBlock`）：只有 `FACING`；整格。
pub struct OneWayGlass;

impl BlockBehaviour for OneWayGlass {
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    /// 朝向是玩家朝向逆时针转 90°。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(set(c.default, "facing", ccw(looking(c))))
    }
}

/// `OneWayPane`（单向玻璃板，继承 `OneWayGlass`）：形状同平开窗的薄板。
pub struct OneWayPane;

impl BlockBehaviour for OneWayPane {
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        turned(state, rotation)
    }
    /// 朝向就是玩家朝向（盖掉 `OneWayGlass` 的）。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        Some(set(c.default, "facing", looking(c)))
    }
    fn shape(&self, s: &StateView) -> Vec<Box6> {
        pane(s)
    }
}

/// 26.3 `IronBarsBlock.attachsTo(state, state.isFaceSturdy(level, 邻居, 朝玻璃板那面))`：`side` 是邻居在玻璃板哪一边。
/// 不是 `Block.isExceptionForConnection` 的方块而且朝这边那面完整，或者邻居是 `IronBarsBlock`，或者在 `#minecraft:walls` 里。
fn attaches_to(n: BlockId, side: &str) -> bool {
    let r = reg();
    let face = DIR_NAMES.iter().position(|d| *d == opposite(side)).expect("水平方向");
    let b = r.block(n);
    let exception = b.is("LeavesBlock")
        || ["minecraft:barrier", "minecraft:carved_pumpkin", "minecraft:jack_o_lantern", "minecraft:melon", "minecraft:pumpkin"].contains(&b.ident.as_str())
        || r.tag(n, "minecraft:shulker_boxes");
    !exception && r.state(n).sturdy(face, Support::Full) || b.is("IronBarsBlock") || r.tag(n, "minecraft:walls")
}

/// 玻璃板每一边的连接挪到 `to` 说的那一边。
fn moved(state: BlockId, to: impl Fn(&str) -> &'static str) -> BlockId {
    ["north", "east", "south", "west"].iter().fold(state, |s, side| set(s, to(side), reg().get(state, side).unwrap_or("false")))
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
    /// `CrossCollisionBlock.rotate`：四边的连接跟着转。
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        moved(state, |side| rotation.rotate(side))
    }
    /// `CrossCollisionBlock.mirror`：四边的连接跟着翻。
    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        moved(state, |side| mirror.mirror(side))
    }
    /// 26.3 `IronBarsBlock.getStateForPlacement`：四边按 `attachsTo` 连，放在水源里就泡水。
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        let r = reg();
        let here = r.state(c.view.get(c.pos));
        // 和原版玻璃板一样按"水、量 8"认水源（sim::place 的 placement）
        let mut s = r.with_bool(c.default, "waterlogged", here.water() && here.fluid_amount() == 8);
        for side in ["north", "south", "west", "east"] {
            s = r.with_bool(s, side, attaches_to(c.view.get(c.pos + step(side)), side));
        }
        Some(s)
    }
    /// 26.3 `IronBarsBlock.updateShape`：水平方向的邻居变了就重算那一边。泡水时 26.3 在这里排水的计划刻，本项目由原版泡水方块
    /// 共用的邻居变化代码排（design.md D6），这里不写。
    fn update_shape(&self, _c: &BlockView, state: BlockId, _pos: IVec3, dir: usize, neighbor: BlockId) -> BlockId {
        match DIR_NAMES[dir] {
            "up" | "down" => state,
            side => reg().with_bool(state, side, attaches_to(neighbor, side)),
        }
    }
    /// `SimpleWaterloggedBlock`：泡水时是静止的水源。
    fn get_fluid_state(&self, s: &StateView) -> FluidState {
        if s.get("waterlogged") == Some("true") { FluidState::Water } else { FluidState::Empty }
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
