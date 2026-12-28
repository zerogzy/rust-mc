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
//! - 按键每个客户端刻的开头看一眼，变了就发 `carryon:carry_key`（照 `CarryOnCommonClient#checkForKeybinds`、
//!   `ServerboundCarryKeyPressedPacket`）；解绑了改看潜行。
//! - 客户端配置从参数 [`Client`] 读，不是全局的 `Constants.CLIENT_CONFIG`；脚本（`CarryOnScript`）和模型替换（`ModelOverrideHandler`）
//!   没有移植，按"没有脚本、没有替换"走（debt.md）。
//! - `doSneakCheck`（不在飞，且按着潜行键或姿势是潜行）用渲染状态的 `is_crouching` 近似；`Pose.SWIMMING`、`Pose.FALL_FLYING`
//!   用渲染状态的 `is_visually_swimming`、`is_fall_flying` 近似（review.md）。
//! - `draw` 里"装了 firstperson 模组就不画"的判断去掉（本项目没有那个模组）。

use crate::config::Client;
use crate::data::{Carry, Data, State};
use modapi::client::event::{ClientEvents, ClientTickPre};
use modapi::client::render::{HumanoidPose, HumanoidRenderState, ItemDisplayContext, Light, Mat4, Mob, Quat, RenderRegistrar, Vec3, WorldGraphics};
use modapi::client::{ClientRegistrar, KeyMapping};
use modapi::payload::{RegisterPayloads, byte_buf_codecs::BOOL};
use modapi::{BlockId, Holder, Prio, Registrar, Stack, reg};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// 按键的名字（`CarryOnKeybinds#registerKeybinds`）。
pub const CARRY_KEY: &str = "key.carry.desc";

/// 注册按键、画手事件、层和姿势处理器（`CarryOnKeybinds`、`ClientEvents`、`ModClientEvents#addLayers`、`HumanoidModelMixin`）。
pub fn init(r: &mut Registrar, cfg: Client, d: Data) {
    // KeyMapping.Category.register(Identifier.fromNamespaceAndPath("carryon", "key.carry.category"))；默认键 225 = 左 Shift
    let key = KeyMapping::new(CARRY_KEY, 225, "carryon:key.carry.category");
    r.register_key_mapping(key.clone());
    let packet = r.payloads("1").play_to_server("carry_key", BOOL, move |down, _, ctx| {
        let s = ctx.data(Holder::Player, d.state);
        ctx.cmd(d.set_state(State { key_pressed: down, ..s }));
        // 原件整份重设一遍，所以搬着的东西也重发：刚进来的人靠这一次看见（`CarrySync`）
        let carry = ctx.data(Holder::Player, d.carry);
        if !carry.is_none() {
            ctx.cmd(d.set_carry(carry));
        }
    });
    // 告诉过服务端的；离开世界就忘掉，下一个世界里的玩家是没按着的
    let told = AtomicBool::new(false);
    r.on_client::<ClientTickPre>(Prio::Normal, move |t| {
        let Some(p) = t.player.filter(|_| t.in_world) else { return told.store(false, Relaxed) };
        let down = if key.is_unbound() { p.is_shift_key_down() } else { key.is_down() };
        if told.swap(down, Relaxed) != down {
            packet.send_to_server(down);
        }
    });
    let c = cfg.clone();
    r.on_render_hand(move |ev, g| {
        if render_hand(&c, d, ev.state, ev.pose, ev.light, ev.partial_tick, g) {
            ev.cancel();
        }
    });
    let c = cfg.clone();
    r.register_player_layer("carryon:carrying_item", move |g, ctx| {
        draw(&c, d, ctx.state, ctx.pose, ctx.light, ctx.partial_tick, g, false);
    });
    r.on_humanoid_setup_anim(move |pose, state| setup_anim(&cfg, d, pose, state));
}

/// `ClientEvents#renderHand`：`draw` 返回"搬着东西"并且是第一人称时取消（画手事件只在第一人称触发）。
pub fn render_hand(cfg: &Client, d: Data, state: &HumanoidRenderState, pose: Mat4, light: Light, pt: f32, g: &mut dyn WorldGraphics) -> bool {
    draw(cfg, d, state, pose, light, pt, g, true)
}

/// `CarriedObjectRender#draw`：搬着动物画动物，搬着方块画方块；返回是不是搬着东西。
#[allow(clippy::too_many_arguments)]
pub fn draw(cfg: &Client, d: Data, state: &HumanoidRenderState, pose: Mat4, light: Light, pt: f32, g: &mut dyn WorldGraphics, first: bool) -> bool {
    let _ = pt;
    match d.carried(state.player.attachments()) {
        Some(Carry::Entity(m)) => draw_entity(cfg, state, &m.0, pose, g, first),
        Some(Carry::Block(b)) => draw_block(cfg, state, b.state, pose, light, g, first),
        Some(Carry::None) | None => return false,
    }
    true
}

/// `CarriedObjectRender#drawBlock`：画方块对应物品的模型，显示场合 `NONE`。
fn draw_block(cfg: &Client, state: &HumanoidRenderState, id: BlockId, pose: Mat4, light: Light, g: &mut dyn WorldGraphics, first: bool) {
    let m = pose * setup_block_transformations(cfg, state, id, first);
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
pub fn setup_block_transformations(cfg: &Client, state: &HumanoidRenderState, id: BlockId, first: bool) -> Mat4 {
    if first {
        let mut m = Mat4::from_scale(Vec3::splat(2.5)) * Mat4::from_translation(Vec3::new(0.0, -0.5, -1.0));
        m *= if *cfg.face_player.get() != is_chest(id) { yp(180.0) * xp(-8.0) } else { xp(8.0) };
        m
    } else {
        apply_block_transformations(cfg, state, id)
    }
}

/// `CarryRenderHelper#applyBlockTransformations`。
pub fn apply_block_transformations(cfg: &Client, state: &HumanoidRenderState, id: BlockId) -> Mat4 {
    // ZN 180
    let mut m = Mat4::from_quat(Quat::from_rotation_z(-180f32.to_radians()));
    m *= apply_general_transformations(state);
    if *cfg.face_player.get() != is_chest(id) {
        m *= yp(180.0);
    }
    // getRenderHeight：形状的高
    let h = span(id, 1);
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
pub fn setup_anim(cfg: &Client, d: Data, pose: &mut HumanoidPose, state: &HumanoidRenderState) {
    if !cfg.render_arms.get() {
        return;
    }
    let Some(l) = d.carried(state.player.attachments()) else { return };
    if swimming_or_fall_flying(state) {
        return;
    }
    let block = matches!(l, Carry::Block(_));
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
pub fn get_render_width(cfg: &Client, l: &Carry) -> f32 {
    match l {
        Carry::None => 1.0,
        Carry::Block(b) => span(b.state, 0),
        Carry::Entity(m) => {
            let w = entity_width(&m.0);
            if *cfg.rotate_entities_sideways.get() { w - w * w * 0.35 } else { w * 0.9 }
        }
    }
}

/// 方块默认状态的选中框沿一个轴有多长（没有就算一格）。
fn span(id: BlockId, axis: usize) -> f32 {
    let r = reg();
    let b = r.outline(r.default_of(r.block(id).name).unwrap_or(id));
    let (lo, hi) = b.iter().fold((1.0f32, 0.0f32), |a, b| (a.0.min(b[axis]), a.1.max(b[axis + 3])));
    if hi > lo { hi - lo } else { 1.0 }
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
