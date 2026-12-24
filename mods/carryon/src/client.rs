//! Carry On 的客户端画法（design.md D8）。
//!
//! 照抄 Carry On 2.12.4（carryon-neoforge-26.3-2.12.4.jar）的字节码：
//! - `tschipp/carryon/events/ClientEvents#renderHand` → [`render_hand`]
//! - `tschipp/carryon/client/render/CarriedObjectRender`（`draw`、`drawBlock`、`drawEntity`）→ [`draw`]
//! - `tschipp/carryon/client/render/CarryRenderHelper`（`setupBlockTransformations`、`applyBlockTransformations`、
//!   `applyGeneralTransformations`、`setupEntityTransformations`、`applyEntityTransformations`、`getRenderItemStack`、
//!   `getRenderWidth`、`getRenderHeight`、`isChest`）→ 同名的函数
//! - `tschipp/carryon/client/render/CarryingItemRenderLayer#submit` → 层 `carryon:carrying_item`
//! - `tschipp/carryon/mixin/HumanoidModelMixin#onSetupAnimations` → [`setup_anim`]
//! - `tschipp/carryon/client/keybinds/CarryOnKeybinds#registerKeybinds` → [`init`] 里注册的按键 [`CARRY_KEY`]
//!
//! 改动：
//! - `PoseStack` 换成本项目的 `Mat4`（右乘，和 `PoseStack` 的 `mulPose`、`translate`、`scale` 同序）；画东西走 `WorldGraphics`。
//! - 搬着什么从 `LocalPlayer::legacy_carry` 读（遗留，见 lib.rs），不是 `CarryOnDataManager.getCarryData`。
//! - 客户端配置从参数 [`Client`] 读，不是全局的 `Constants.CLIENT_CONFIG`；脚本（`CarryOnScript`）和模型替换（`ModelOverrideHandler`）
//!   没有移植，按"没有脚本、没有替换"走（debt.md）。
//! - `doSneakCheck`（不在飞，且按着潜行键或姿势是潜行）用渲染状态的 `is_crouching` 近似；`Pose.SWIMMING`、`Pose.FALL_FLYING`
//!   用渲染状态的 `is_visually_swimming`、`is_fall_flying` 近似（review.md）。
//! - `draw` 里"装了 firstperson 模组就不画"的判断去掉（本项目没有那个模组）。

use crate::config::Client;
use modapi::Registrar;
use modapi::client::{ClientRegistrar, KeyMapping};
use modapi::client::render::{HumanoidPose, HumanoidRenderState, ItemDisplayContext, Light, Load, Mat4, Mob, Quat, RenderRegistrar, Vec3, WorldGraphics};
use modapi::{BlockId, Stack, reg};

/// 按键的名字（`CarryOnKeybinds#registerKeybinds`）。引擎按这个名字找它判断能不能搬起（遗留，design.md D7）。
pub const CARRY_KEY: &str = "key.carry.desc";

/// 注册按键、画手事件、层和姿势处理器（`CarryOnKeybinds`、`ClientEvents`、`ModClientEvents#addLayers`、`HumanoidModelMixin`）。
pub fn init(r: &mut Registrar, cfg: Client) {
    // KeyMapping.Category.register(Identifier.fromNamespaceAndPath("carryon", "key.carry.category"))；默认键 225 = 左 Shift
    r.register_key_mapping(KeyMapping::new(CARRY_KEY, 225, "carryon:key.carry.category"));
    let c = cfg.clone();
    r.on_render_hand(move |ev, g| {
        if render_hand(&c, ev.state, ev.pose, ev.light, ev.partial_tick, g) {
            ev.cancel();
        }
    });
    let c = cfg.clone();
    r.register_player_layer("carryon:carrying_item", move |g, ctx| {
        draw(&c, ctx.state, ctx.pose, ctx.light, ctx.partial_tick, g, false);
    });
    r.on_humanoid_setup_anim(move |pose, state| setup_anim(&cfg, pose, state));
}

/// `ClientEvents#renderHand`：`draw` 返回"搬着东西"并且是第一人称时取消（画手事件只在第一人称触发）。
pub fn render_hand(cfg: &Client, state: &HumanoidRenderState, pose: Mat4, light: Light, pt: f32, g: &mut dyn WorldGraphics) -> bool {
    draw(cfg, state, pose, light, pt, g, true)
}

/// `CarriedObjectRender#draw`：搬着动物画动物，搬着方块画方块；返回是不是搬着东西。
pub fn draw(cfg: &Client, state: &HumanoidRenderState, pose: Mat4, light: Light, pt: f32, g: &mut dyn WorldGraphics, first: bool) -> bool {
    let _ = pt;
    match state.player.legacy_carry() {
        Some(Load::Beast(mob)) => {
            draw_entity(cfg, state, mob, pose, g, first);
            true
        }
        Some(l @ Load::Block { id, .. }) => {
            draw_block(cfg, state, l, *id, pose, light, g, first);
            true
        }
        None => false,
    }
}

/// `CarriedObjectRender#drawBlock`：画方块对应物品的模型，显示场合 `NONE`。
#[allow(clippy::too_many_arguments)]
fn draw_block(cfg: &Client, state: &HumanoidRenderState, l: &Load, id: BlockId, pose: Mat4, light: Light, g: &mut dyn WorldGraphics, first: bool) {
    let m = pose * setup_block_transformations(cfg, state, l, id, first);
    if let Some(stack) = get_render_item_stack(id) {
        g.item(&stack, ItemDisplayContext::None, m, light);
    }
}

/// `CarriedObjectRender#drawEntity`：转角清零、受伤闪红清掉，套上变换交给实体渲染。
fn draw_entity(cfg: &Client, state: &HumanoidRenderState, mob: &Mob, pose: Mat4, g: &mut dyn WorldGraphics, first: bool) {
    let mut m = mob.clone();
    // setXRot / setYRot / setYHeadRot、xRotO / yRotO、yBodyRot / yBodyRotO / yHeadRotO 都设成 0；hurtTime = 0
    (m.yaw, m.yaw_o, m.head, m.head_o, m.pitch, m.pitch_o, m.hurt) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0);
    let t = pose * setup_entity_transformations(cfg, state, mob, first);
    g.entity(&m, t);
}

/// `CarryRenderHelper#setupBlockTransformations`。
pub fn setup_block_transformations(cfg: &Client, state: &HumanoidRenderState, l: &Load, id: BlockId, first: bool) -> Mat4 {
    if first {
        let mut m = Mat4::from_scale(Vec3::splat(2.5)) * Mat4::from_translation(Vec3::new(0.0, -0.5, -1.0));
        m *= if *cfg.face_player.get() != is_chest(id) { yp(180.0) * xp(-8.0) } else { xp(8.0) };
        m
    } else {
        apply_block_transformations(cfg, state, l, id)
    }
}

/// `CarryRenderHelper#applyBlockTransformations`。
pub fn apply_block_transformations(cfg: &Client, state: &HumanoidRenderState, l: &Load, id: BlockId) -> Mat4 {
    // ZN 180
    let mut m = Mat4::from_quat(Quat::from_rotation_z(-180f32.to_radians()));
    m *= apply_general_transformations(state);
    if *cfg.face_player.get() != is_chest(id) {
        m *= yp(180.0);
    }
    let h = get_render_height(l);
    m * Mat4::from_translation(Vec3::new(0.0, -((h - 1.0) / 1.2), 0.0))
}

/// `CarryRenderHelper#applyGeneralTransformations`。
pub fn apply_general_transformations(state: &HumanoidRenderState) -> Mat4 {
    let mut m = Mat4::from_scale(Vec3::splat(0.6)) * Mat4::from_translation(Vec3::new(0.0, 0.0, -1.35));
    if do_sneak_check(state) {
        m *= Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0));
    }
    if swimming_or_fall_flying(state) {
        m *= Mat4::from_translation(Vec3::new(0.0, 0.0, 2.5)) * xp(90.0);
    }
    m * Mat4::from_translation(Vec3::new(0.0, -0.5, 0.65))
}

/// `CarryRenderHelper#setupEntityTransformations`。
pub fn setup_entity_transformations(cfg: &Client, state: &HumanoidRenderState, mob: &Mob, first: bool) -> Mat4 {
    let (h, w) = (entity_height(mob), entity_width(mob));
    if first {
        let mut m = yp(180.0) * Mat4::from_scale(Vec3::splat(0.8)) * Mat4::from_translation(Vec3::new(0.0, -h - 0.2, w * 1.3 + 0.1));
        if *cfg.rotate_entities_sideways.get() {
            m *= yp(90.0);
        }
        m
    } else {
        apply_entity_transformations(cfg, state, mob)
    }
}

/// `CarryRenderHelper#applyEntityTransformations`。
pub fn apply_entity_transformations(cfg: &Client, state: &HumanoidRenderState, mob: &Mob) -> Mat4 {
    let mut m = apply_general_transformations(state);
    m *= xp(180.0) * Mat4::from_translation(Vec3::new(0.0, -3.1, -0.65)) * Mat4::from_scale(Vec3::splat(1.666));
    let (h, w) = (entity_height(mob), entity_width(mob));
    let mult = 9.9f32.min(h * w);
    m *= Mat4::from_scale(Vec3::splat((10.0 - mult) * 0.08));
    // 字节码：w - 0.1 小于 0.7 时是 (w - 0.1) + (0.7 - (w - 0.1))，否则 w - 0.1
    let z = if w - 0.1 < 0.7 { (w - 0.1) + (0.7 - (w - 0.1)) } else { w - 0.1 };
    m *= Mat4::from_translation(Vec3::new(0.0, h / 2.0 + -(h / 4.0) + 1.0, z));
    if do_sneak_check(state) {
        m *= Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0));
    }
    if swimming_or_fall_flying(state) {
        // XN 180
        m *= xp(-180.0) * Mat4::from_translation(Vec3::new(0.0, 0.2 * h - 2.0, -0.5));
    }
    if *cfg.rotate_entities_sideways.get() {
        m *= yp(90.0);
    }
    m
}

/// `HumanoidModelMixin#onSetupAnimations`：`renderArms` 开着、搬着东西、不在游泳或滑翔姿势时两条手臂往前端着。
pub fn setup_anim(cfg: &Client, pose: &mut HumanoidPose, state: &HumanoidRenderState) {
    if !cfg.render_arms.get() {
        return;
    }
    let Some(l) = state.player.legacy_carry() else { return };
    if swimming_or_fall_flying(state) {
        return;
    }
    let block = matches!(l, Load::Block { .. });
    let x = 1.0 + if state.is_crouching { 0.2 } else { 0.0 } + if block { 0.0 } else { 0.3 };
    let offset = ((get_render_width(cfg, l) - 1.0) / 1.5).min(0.2);
    (pose.right_arm.x_rot, pose.right_arm.y_rot, pose.right_arm.z_rot) = (-x, offset, -0.05);
    (pose.left_arm.x_rot, pose.left_arm.y_rot, pose.left_arm.z_rot) = (-x, -offset, 0.05);
}

/// `CarryRenderHelper#getRenderItemStack`：方块默认状态的 `asItem`，数量 1（没有脚本、没有模型替换时）。
pub fn get_render_item_stack(id: BlockId) -> Option<Stack> {
    reg().item_id(id).map(|item| Stack::new(item, 1))
}

/// `CarryRenderHelper#getRenderWidth`：方块是形状的宽，动物是实体宽 × 0.9，侧过来时是 宽 − 宽² × 0.35。
/// 前两种引擎的 `Load::width` 就是这么算的。
pub fn get_render_width(cfg: &Client, l: &Load) -> f32 {
    match l {
        Load::Beast(m) if *cfg.rotate_entities_sideways.get() => {
            let w = entity_width(m);
            w - w * w * 0.35
        }
        _ => l.width(),
    }
}

/// `CarryRenderHelper#getRenderHeight`：方块是形状的高。
pub fn get_render_height(l: &Load) -> f32 {
    l.height()
}

/// `CarryRenderHelper#isChest`：箱子、末影箱、陷阱箱，或者是 `ChestBlock` 的子类。
pub fn is_chest(id: BlockId) -> bool {
    let b = reg().block(id);
    matches!(b.name, "chest" | "ender_chest" | "trapped_chest") || b.class == "ChestBlock"
}

/// `SizeHelper.getEntityHeight`（没有配置覆盖时是实体的高）。
fn entity_height(mob: &Mob) -> f32 {
    mob.height() as f32
}

/// `SizeHelper.getEntityWidth`（没有配置覆盖时是实体的宽）。
fn entity_width(mob: &Mob) -> f32 {
    mob.width() as f32
}

/// `doSneakCheck` 的近似：渲染状态的潜行。
fn do_sneak_check(state: &HumanoidRenderState) -> bool {
    state.is_crouching
}

/// 姿势是 `SWIMMING` 或 `FALL_FLYING` 的近似。
fn swimming_or_fall_flying(state: &HumanoidRenderState) -> bool {
    state.is_visually_swimming || state.is_fall_flying
}

/// `Axis.YP.rotationDegrees`。
fn yp(deg: f32) -> Mat4 {
    Mat4::from_rotation_y(deg.to_radians())
}

/// `Axis.XP.rotationDegrees`（`XN` 传负的）。
fn xp(deg: f32) -> Mat4 {
    Mat4::from_rotation_x(deg.to_radians())
}
