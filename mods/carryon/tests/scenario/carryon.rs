//! 场景测试：能力 carryon（openspec 变更 mod-client-render，`specs/carryon/spec.md`）里
//! 「第一人称的画法」「第三人称的层」「手臂姿势」三个需求的全部场景（design.md D3、D4、D5、D8、D9）。
//!
//! 用 Carry On 自己建事件总线，取出 [`RenderContent`]，用假玩家（附件 `carryon:carry` 里放搬着的东西）和手工造的渲染状态触发
//! 画手事件、玩家模型的层、姿势后处理器；画的东西记在 [`RecordedWorld`] 里，矩阵每个分量差不超过 1e-5。
//! 期望矩阵照规格的乘法顺序用 glam 算。

use modapi::client::render::{
    HumanoidPose, HumanoidRenderState, InteractionHand, ItemDisplayContext, LayerCtx, Mat4, Mob, PartPose, Quat, RenderContent, RenderHand, Vec3,
};
use carryon::Carry;
use modapi::{Attachments, BlockId, BlockSnapshot, Env, Hooks, Kind, MobSnap, build, reg};
use modtest::client::{FakeAttachments, FakePlayer, RecordedWorld, WorldDraw, WorldDrawKind};
use std::sync::Arc;

const EPS: f32 = 1e-5;
const LAYER_ID: &str = "carryon:carrying_item";

// ---------------- 辅助 ----------------

/// 只有 Carry On 的事件总线。先装测试模组：后面按名字查原版方块要用全局注册表。
fn hooks() -> Hooks {
    modtest::install_test_mods();
    build(&[&carryon::MOD], &Env::default()).expect("只有 carryon 的模组列表应该能建起事件总线")
}

/// 模组列表里没有 carryon 时的事件总线（空列表）。
fn hooks_without_carryon() -> Hooks {
    modtest::install_test_mods();
    build(&[], &Env::default()).expect("空模组列表应该能建起事件总线")
}

fn block_state(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("注册表里没有 {name}"))
}

pub fn block_load(name: &str) -> Carry {
    Carry::Block(BlockSnapshot { state: block_state(name), entity: None })
}

fn beast_load(m: Mob) -> Carry {
    Carry::Entity(MobSnap(Arc::new(m)))
}

/// 一只成年的羊。
fn sheep() -> Mob {
    let mut m = Mob::default();
    m.kind = Kind::Sheep;
    m
}

/// 搬着 `load` 的玩家；附件的键是 `h` 里登记的那个。
pub fn carrying(h: &Hooks, load: Carry) -> FakePlayer {
    let mut a = Attachments::default();
    a.set_data(h.attachment("carryon:carry").expect("应登记了附件 carryon:carry"), load);
    FakePlayer { attachments: FakeAttachments(Arc::new(a)), ..FakePlayer::default() }
}

fn state(p: &FakePlayer, crouch: bool, swim: bool) -> HumanoidRenderState<'_> {
    HumanoidRenderState { is_crouching: crouch, is_fall_flying: false, is_visually_swimming: swim, swim_amount: if swim { 1.0 } else { 0.0 }, player: p }
}

fn deg(d: f32) -> f32 {
    d.to_radians()
}

/// 画手事件给的变换 P：带旋转和平移，不是单位矩阵。
fn p_matrix() -> Mat4 {
    Mat4::from_rotation_translation(rot(0.3, -0.2, 0.1), Vec3::new(0.12, -0.34, -0.56))
}

/// 层进入时的变换 L：带旋转、缩放和平移，不是单位矩阵。
fn l_matrix() -> Mat4 {
    Mat4::from_scale_rotation_translation(Vec3::splat(0.9375), rot(2.1, 0.15, -0.05), Vec3::new(1.5, -0.7, 2.3))
}

/// 依次绕 Y、X、Z 转（弧度）。
fn rot(y: f32, x: f32, z: f32) -> Quat {
    Quat::from_rotation_y(y) * Quat::from_rotation_x(x) * Quat::from_rotation_z(z)
}

fn assert_mat(got: Mat4, want: Mat4, what: &str) {
    let (g, w) = (got.to_cols_array(), want.to_cols_array());
    for i in 0..16 {
        assert!((g[i] - w[i]).abs() <= EPS, "{what}：矩阵第 {i} 个分量是 {}，应该是 {}\n实际 {got:?}\n期望 {want:?}", g[i], w[i]);
    }
}

fn assert_close(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() <= EPS, "{what}：是 {got}，应该是 {want}");
}

/// 检查一次物品绘制：物品是方块 `block` 对应的物品，显示场合 NONE。
fn assert_item_of(d: &WorldDraw, block: &str) {
    assert_eq!(d.kind, WorldDrawKind::Item);
    let want = reg().item_id(block_state(block)).unwrap_or_else(|| panic!("{block} 没有对应的物品"));
    assert_eq!(d.item.clone().map(|s| s.id), Some(want), "画的物品应该是 {block} 对应的物品");
    assert_eq!(d.display, Some(ItemDisplayContext::None), "显示场合应该是 NONE");
}

/// 第一人称画一帧：主手、副手各触发一次画手事件。返回（主手取消了没有，副手取消了没有）。
fn first_person_frame(content: &RenderContent, st: &HumanoidRenderState, p: Mat4, g: &mut RecordedWorld) -> (bool, bool) {
    let mut main = RenderHand::new(InteractionHand::MainHand, p, 1.0, None, [1.0, 0.0], st);
    let main_cancelled = content.fire_render_hand(&mut main, g);
    assert_eq!(main_cancelled, main.is_cancelled());
    let mut off = RenderHand::new(InteractionHand::OffHand, p, 1.0, None, [1.0, 0.0], st);
    let off_cancelled = content.fire_render_hand(&mut off, g);
    assert_eq!(off_cancelled, off.is_cancelled());
    (main_cancelled, off_cancelled)
}

/// 第三人称画一帧：调一遍玩家模型的各层。
fn third_person_frame(content: &RenderContent, st: &HumanoidRenderState, l: Mat4, g: &mut RecordedWorld) {
    let model = HumanoidPose::default();
    let ctx = LayerCtx { pose: l, light: [1.0, 0.0], partial_tick: 1.0, state: st, model: &model };
    content.fire_layers(g, &ctx);
}

/// 第一人称熔炉的期望矩阵：P × 缩放(2.5) × 平移(0, -0.5, -1.0) × 绕 X 转(8°)。
fn fp_furnace(p: Mat4) -> Mat4 {
    p * Mat4::from_scale(Vec3::splat(2.5)) * Mat4::from_translation(Vec3::new(0.0, -0.5, -1.0)) * Mat4::from_rotation_x(deg(8.0))
}

/// 第三人称"站着搬熔炉"的期望矩阵。
fn tp_standing_furnace(l: Mat4) -> Mat4 {
    l * Mat4::from_rotation_z(deg(180.0))
        * Mat4::from_scale(Vec3::splat(0.6))
        * Mat4::from_translation(Vec3::new(0.0, 0.0, -1.35))
        * Mat4::from_translation(Vec3::new(0.0, -0.5, 0.65))
}

/// 一个不平凡的起始姿势（各部位都有非 0 的值），用来看处理器改了什么、没改什么。
fn base_pose() -> HumanoidPose {
    let part = |k: f32| PartPose { x: k, y: k + 0.5, z: k - 0.25, x_rot: 0.1 * k, y_rot: -0.07 * k, z_rot: 0.03 * k };
    HumanoidPose { head: part(1.0), body: part(2.0), right_arm: part(-5.0), left_arm: part(5.0), right_leg: part(-1.9), left_leg: part(1.9), ..Default::default() }
}

fn setup_anim(content: &RenderContent, st: &HumanoidRenderState) -> HumanoidPose {
    let mut m = base_pose();
    content.fire_setup_anim(&mut m, st);
    m
}

/// 搬着东西时的姿势：只有两臂的三个转角按规格改，别的部位和两臂的位置不动。
fn assert_arms(got: &HumanoidPose, x: f32, offset: f32) {
    let base = base_pose();
    assert_close(got.right_arm.x_rot, -x, "右臂 x_rot");
    assert_close(got.right_arm.y_rot, offset, "右臂 y_rot");
    assert_close(got.right_arm.z_rot, -0.05, "右臂 z_rot");
    assert_close(got.left_arm.x_rot, -x, "左臂 x_rot");
    assert_close(got.left_arm.y_rot, -offset, "左臂 y_rot");
    assert_close(got.left_arm.z_rot, 0.05, "左臂 z_rot");
    for (arm, b, name) in [(&got.right_arm, &base.right_arm, "右臂"), (&got.left_arm, &base.left_arm, "左臂")] {
        assert_eq!((arm.x, arm.y, arm.z), (b.x, b.y, b.z), "{name}的位置不该改");
    }
    assert_eq!((got.head, got.body, got.right_leg, got.left_leg), (base.head, base.body, base.right_leg, base.left_leg), "手臂以外的部位不该改");
}

// ---------------- 第一人称的画法 ----------------

/// carryon / 第一人称的画法 / 搬着熔炉
#[test]
fn first_person_furnace() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, block_load("furnace"));
    let st = state(&player, false, false);
    let p = p_matrix();
    let mut g = RecordedWorld::default();
    let mut ev = RenderHand::new(InteractionHand::MainHand, p, 1.0, None, [1.0, 0.0], &st);
    let cancelled = content.fire_render_hand(&mut ev, &mut g);
    assert!(cancelled && ev.is_cancelled(), "主手的画手事件应该被取消");
    let items = g.of(WorldDrawKind::Item);
    assert_eq!(items.len(), 1, "主手应该画 1 次物品模型，记录：{:?}", g.draws);
    assert_item_of(items[0], "furnace");
    assert_mat(items[0].pose, fp_furnace(p), "第一人称熔炉");
}

/// carryon / 第一人称的画法 / 搬着箱子
#[test]
fn first_person_chest() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, block_load("chest"));
    let st = state(&player, false, false);
    let p = p_matrix();
    let mut g = RecordedWorld::default();
    let mut ev = RenderHand::new(InteractionHand::MainHand, p, 1.0, None, [1.0, 0.0], &st);
    assert!(content.fire_render_hand(&mut ev, &mut g), "主手的画手事件应该被取消");
    let items = g.of(WorldDrawKind::Item);
    assert_eq!(items.len(), 1, "主手应该画 1 次物品模型，记录：{:?}", g.draws);
    assert_item_of(items[0], "chest");
    let want = p
        * Mat4::from_scale(Vec3::splat(2.5))
        * Mat4::from_translation(Vec3::new(0.0, -0.5, -1.0))
        * Mat4::from_rotation_y(deg(180.0))
        * Mat4::from_rotation_x(deg(-8.0));
    assert_mat(items[0].pose, want, "第一人称箱子");
}

/// carryon / 第一人称的画法 / 两只手各画一遍
#[test]
fn first_person_both_hands() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, block_load("furnace"));
    let st = state(&player, false, false);
    let p = p_matrix();
    let mut g = RecordedWorld::default();
    let (main, off) = first_person_frame(content, &st, p, &mut g);
    assert!(main, "主手的画手事件应该被取消");
    assert!(off, "副手的画手事件应该被取消");
    let items = g.of(WorldDrawKind::Item);
    assert_eq!(items.len(), 2, "一帧应该画 2 次物品模型，记录：{:?}", g.draws);
    for d in &items {
        assert_item_of(d, "furnace");
    }
    assert_mat(items[1].pose, items[0].pose, "两次的矩阵应该一样");
    assert_mat(items[0].pose, fp_furnace(p), "第一人称熔炉");
}

/// carryon / 第一人称的画法 / 搬着动物
#[test]
fn first_person_beast() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, beast_load(sheep()));
    let st = state(&player, false, false);
    let mut g = RecordedWorld::default();
    let (main, off) = first_person_frame(content, &st, p_matrix(), &mut g);
    assert!(main, "主手的画手事件应该被取消");
    assert!(off, "副手的画手事件应该被取消");
    let ents = g.of(WorldDrawKind::Entity);
    assert!(!ents.is_empty(), "这一帧应该有羊的实体绘制，记录：{:?}", g.draws);
    assert!(ents.iter().all(|d| d.mob == Some(Kind::Sheep)), "画的实体应该是羊，记录：{:?}", g.draws);
}

/// carryon / 第一人称的画法 / 没搬东西
#[test]
fn first_person_nothing() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let p = p_matrix();

    // 对照：同一个事件总线，搬着熔炉时处理器确实接上了（取消、有绘制）
    let loaded = carrying(&h, block_load("furnace"));
    let st = state(&loaded, false, false);
    let mut g = RecordedWorld::default();
    assert_eq!(first_person_frame(content, &st, p, &mut g), (true, true), "对照：搬着熔炉时两只手都应该被取消");
    assert!(!g.draws.is_empty(), "对照：搬着熔炉时应该有绘制");

    let empty = FakePlayer::default();
    for (crouch, swim) in [(false, false), (true, false), (false, true)] {
        let st = state(&empty, crouch, swim);
        let mut g = RecordedWorld::default();
        let (main, off) = first_person_frame(content, &st, p, &mut g);
        assert!(!main, "没搬东西时主手的事件不该被取消（潜行 {crouch}，游泳 {swim}）");
        assert!(!off, "没搬东西时副手的事件不该被取消（潜行 {crouch}，游泳 {swim}）");
        assert!(g.draws.is_empty(), "没搬东西时不该有绘制（潜行 {crouch}，游泳 {swim}），记录：{:?}", g.draws);
    }
}

// ---------------- 第三人称的层 ----------------

/// carryon / 第三人称的层 / 站着搬熔炉
#[test]
fn layer_standing_furnace() {
    let h = hooks();
    let content = RenderContent::of(&h);
    assert!(content.layer_ids().contains(&LAYER_ID), "应该注册了层 {LAYER_ID}，现有 {:?}", content.layer_ids());
    let player = carrying(&h, block_load("furnace"));
    let st = state(&player, false, false);
    let l = l_matrix();
    let mut g = RecordedWorld::default();
    third_person_frame(content, &st, l, &mut g);
    let items = g.of(WorldDrawKind::Item);
    assert_eq!(items.len(), 1, "层应该画 1 次物品模型，记录：{:?}", g.draws);
    assert_item_of(items[0], "furnace");
    assert_mat(items[0].pose, tp_standing_furnace(l), "站着搬熔炉");
}

/// carryon / 第三人称的层 / 潜行搬熔炉
#[test]
fn layer_crouching_furnace() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, block_load("furnace"));
    let st = state(&player, true, false);
    let l = l_matrix();
    let mut g = RecordedWorld::default();
    third_person_frame(content, &st, l, &mut g);
    let items = g.of(WorldDrawKind::Item);
    assert_eq!(items.len(), 1, "层应该画 1 次物品模型，记录：{:?}", g.draws);
    assert_item_of(items[0], "furnace");
    let want = l
        * Mat4::from_rotation_z(deg(180.0))
        * Mat4::from_scale(Vec3::splat(0.6))
        * Mat4::from_translation(Vec3::new(0.0, 0.0, -1.35))
        * Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0))
        * Mat4::from_translation(Vec3::new(0.0, -0.5, 0.65));
    assert_mat(items[0].pose, want, "潜行搬熔炉");
}

/// carryon / 第三人称的层 / 游泳姿势搬熔炉
#[test]
fn layer_swimming_furnace() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, block_load("furnace"));
    let st = state(&player, false, true);
    let l = l_matrix();
    let mut g = RecordedWorld::default();
    third_person_frame(content, &st, l, &mut g);
    let items = g.of(WorldDrawKind::Item);
    assert_eq!(items.len(), 1, "层应该画 1 次物品模型，记录：{:?}", g.draws);
    assert_item_of(items[0], "furnace");
    let want = l
        * Mat4::from_rotation_z(deg(180.0))
        * Mat4::from_scale(Vec3::splat(0.6))
        * Mat4::from_translation(Vec3::new(0.0, 0.0, -1.35))
        * Mat4::from_translation(Vec3::new(0.0, 0.0, 2.5))
        * Mat4::from_rotation_x(deg(90.0))
        * Mat4::from_translation(Vec3::new(0.0, -0.5, 0.65));
    assert_mat(items[0].pose, want, "游泳姿势搬熔炉");
}

/// carryon / 第三人称的层 / 站着搬箱子
#[test]
fn layer_standing_chest() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, block_load("chest"));
    let st = state(&player, false, false);
    let l = l_matrix();
    let mut g = RecordedWorld::default();
    third_person_frame(content, &st, l, &mut g);
    let items = g.of(WorldDrawKind::Item);
    assert_eq!(items.len(), 1, "层应该画 1 次物品模型，记录：{:?}", g.draws);
    assert_item_of(items[0], "chest");
    let want = tp_standing_furnace(l) * Mat4::from_rotation_y(deg(180.0)) * Mat4::from_translation(Vec3::new(0.0, 0.125 / 1.2, 0.0));
    assert_mat(items[0].pose, want, "站着搬箱子");
}

/// carryon / 第三人称的层 / 搬着动物
#[test]
fn layer_beast() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, beast_load(sheep()));
    let st = state(&player, false, false);
    let mut g = RecordedWorld::default();
    third_person_frame(content, &st, l_matrix(), &mut g);
    let ents = g.of(WorldDrawKind::Entity);
    assert!(!ents.is_empty(), "这一帧应该有羊的实体绘制，记录：{:?}", g.draws);
    assert!(ents.iter().all(|d| d.mob == Some(Kind::Sheep)), "画的实体应该是羊，记录：{:?}", g.draws);
    assert!(g.of(WorldDrawKind::Item).is_empty(), "搬着动物时不该有物品模型的绘制，记录：{:?}", g.draws);
}

/// carryon / 第三人称的层 / 没搬东西
#[test]
fn layer_nothing() {
    let h = hooks();
    let content = RenderContent::of(&h);
    assert_eq!(content.layer_ids(), [LAYER_ID], "只装 carryon 时层只有 {LAYER_ID}");
    let l = l_matrix();

    // 对照：同一个事件总线，搬着熔炉时层确实画了
    let loaded = carrying(&h, block_load("furnace"));
    let mut g = RecordedWorld::default();
    third_person_frame(content, &state(&loaded, false, false), l, &mut g);
    assert!(!g.draws.is_empty(), "对照：搬着熔炉时层应该有绘制");

    let empty = FakePlayer::default();
    for (crouch, swim) in [(false, false), (true, false), (false, true)] {
        let mut g = RecordedWorld::default();
        third_person_frame(content, &state(&empty, crouch, swim), l, &mut g);
        assert!(g.draws.is_empty(), "没搬东西时层不该有绘制（潜行 {crouch}，游泳 {swim}），记录：{:?}", g.draws);
    }
}

// ---------------- 手臂姿势 ----------------

/// carryon / 手臂姿势 / 站着搬熔炉
#[test]
fn arms_standing_furnace() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, block_load("furnace"));
    let m = setup_anim(content, &state(&player, false, false));
    // x = 1.0；offset = min((1 - 1) / 1.5, 0.2) = 0
    assert_arms(&m, 1.0, 0.0);
}

/// carryon / 手臂姿势 / 潜行搬熔炉
#[test]
fn arms_crouching_furnace() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, block_load("furnace"));
    let m = setup_anim(content, &state(&player, true, false));
    assert_close(m.right_arm.x_rot, -1.2, "右臂 x_rot");
    assert_close(m.left_arm.x_rot, -1.2, "左臂 x_rot");
    // 其余照规格：offset 0，z_rot ∓0.05
    assert_arms(&m, 1.2, 0.0);
}

/// carryon / 手臂姿势 / 搬着羊
#[test]
fn arms_sheep() {
    let s = sheep();
    assert!((s.width() - 0.9).abs() < 1e-9, "前提：默认的成年羊宽 0.9，实际 {}", s.width());
    let h = hooks();
    let content = RenderContent::of(&h);
    let player = carrying(&h, beast_load(s));
    let m = setup_anim(content, &state(&player, false, false));
    // x = 1.0 + 0.3；渲染宽 0.9 × 0.9 = 0.81，offset = min((0.81 - 1) / 1.5, 0.2) = -0.19 / 1.5
    assert_close(m.right_arm.x_rot, -1.3, "右臂 x_rot");
    assert_close(m.left_arm.x_rot, -1.3, "左臂 x_rot");
    assert_close(m.right_arm.y_rot, -0.19 / 1.5, "右臂 y_rot");
    assert_close(m.left_arm.y_rot, 0.19 / 1.5, "左臂 y_rot");
    assert_arms(&m, 1.3, -0.19 / 1.5);
}

/// carryon / 手臂姿势 / 游泳姿势不改
#[test]
fn arms_swimming_unchanged() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let loaded = carrying(&h, block_load("furnace"));
    let empty = FakePlayer::default();

    // 对照：同一个事件总线，不游泳时搬着熔炉确实改了手臂
    let standing = setup_anim(content, &state(&loaded, false, false));
    assert_ne!(standing, setup_anim(content, &state(&empty, false, false)), "对照：站着搬熔炉时手臂应该和没搬东西时不一样");

    let swimming = setup_anim(content, &state(&loaded, false, true));
    let swimming_empty = setup_anim(content, &state(&empty, false, true));
    assert_eq!(swimming, swimming_empty, "游泳姿势里搬着熔炉，姿势应该和没搬东西时一样");
}

/// carryon / 手臂姿势 / 没搬东西不改
#[test]
fn arms_nothing_unchanged() {
    let h = hooks();
    let content = RenderContent::of(&h);
    let without = hooks_without_carryon();
    let content_without = RenderContent::of(&without);
    assert!(content.has_setup_anim(), "前提：装了 carryon 时有姿势处理器");

    // 对照：同一个事件总线，搬着熔炉时确实改了手臂
    let loaded = carrying(&h, block_load("furnace"));
    assert_ne!(setup_anim(content, &state(&loaded, false, false)), base_pose(), "对照：搬着熔炉时手臂应该被改");

    let empty = FakePlayer::default();
    for (crouch, swim) in [(false, false), (true, false), (false, true)] {
        let st = state(&empty, crouch, swim);
        let with = setup_anim(content, &st);
        let no_mod = setup_anim(content_without, &st);
        assert_eq!(no_mod, base_pose(), "前提：没有 carryon 时姿势不变");
        assert_eq!(with, no_mod, "没搬东西时姿势应该和模组列表里没有 carryon 时一样（潜行 {crouch}，游泳 {swim}）");
    }
}
