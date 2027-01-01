//! 场景测试 entity-rendering（渲染状态和摆姿势），由测试子代理写。
//!
//! 规格：`openspec/specs/entity-rendering/spec.md` 的需求「渲染状态和摆姿势」；
//! 设计：`openspec/changes/archive/2026-12-24-mod-entities/design.md` D9、D10、D14。
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 测试模组 `rmc_test_p`（[`TEST_P`]）注册类型 `poser`，登记层 `rmc_test_p:poser#main`（根下只有一个零件 `head`，
//!   初始位置 (0, 12, 0)，所以 `head` 是第 1 根骨头）和一个 `AgeableMobRenderer`（成体、幼体都用这个层）。
//!   模型的 `setup_anim` 每次把 `head` 的 y 加 1.5，「每帧先还原」靠它看出有没有先还原。
//!   贴图声明了一张 jar 里没有的，读不到时用紫黑格子，不影响这里的断言。
//! - `render_state` 要种类的全名，种类必须是注册过的模组种类，所以凡是用到生物的场景都用 `testkit::with_mods`
//!   在子进程里装 [`TEST_P`]（子进程里的事件总线就是 `crate::hooks::shared()`）；一个子进程里只装这一份模组列表。
//! - 纯数学的「零件的矩阵」「带缩放的零件」不用生物，直接建 `LayerDefinition`、`bake_root()` 再 `part_matrices`。
//! - 规格的单位是像素，矩阵的平移按格：点先 ÷16 再变换，结果 ×16 和规格比。
//! - 画一帧用 `Herd::load_shared()` 和 `Herd::frame`（相机在原点、视线朝 −Z，生物放在 (0, 0, −3)，带影子的近处不做视锥剔除）。
//!   `MobFrame.bones` 每项是 3×4 行优先矩阵，第 i 行第 3 列是平移；实例的 `info[0]` 是它的第一根骨头（根）。
//! - 期望值一律来自规格。

use super::{part_matrices, render_state, root_matrix};
use crate::mobs::Herd;
use crate::testkit::with_mods;
use glam::{DVec3, Mat4, Vec3};
use modapi::Identifier;
use modapi::client::entity::{AgeableMobRenderer, EntityModel, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelLayerLocation, ModelPart, PartPose};
use sim::hooks::{ModDef, Registrar};
use sim::mob::types::{AttributeSupplier, EntityClass, EntityTypeBuilder, MobCategory};
use sim::mob::{Kind, Mob};

// ---------------- 测试模组 ----------------

const POSER: &str = "rmc_test_p:poser";
/// 声明的贴图（测试里没有 jar，读不到，用紫黑格子）。
const POSER_TEX: &str = "rmc_test_p:textures/entity/poser.png";

/// 层名 `rmc_test_p:poser#main`。
fn poser_layer() -> ModelLayerLocation {
    ModelLayerLocation::new(Identifier::parse(POSER).expect("层的模型名应合法"), "main")
}

/// 层定义：根下一个零件 `head`，位置 (0, 12, 0)，带一个方块。
fn poser_layer_def() -> LayerDefinition {
    let mut m = MeshDefinition::new();
    m.get_root().add_or_replace_child("head", CubeListBuilder::create().add_box(-2.0, -2.0, -2.0, 4.0, 4.0, 4.0), PartPose::offset(0.0, 12.0, 0.0));
    LayerDefinition::create(m, 32, 32)
}

/// 测试模型：`setup_anim` 每次把 `head` 的 y 加 1.5（引擎不还原的话会越加越多）。
struct PoserModel {
    root: ModelPart,
}

impl EntityModel for PoserModel {
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }
    fn setup_anim(&mut self, _state: &LivingEntityRenderState) {
        let head = self.root.get_child_mut("head").unwrap_or_else(|e| panic!("模型里应有 head：{e}"));
        head.y += 1.5;
    }
}

fn poser_tex() -> Identifier {
    Identifier::parse(POSER_TEX).expect("贴图名应合法")
}

/// 渲染器：成体、幼体都烘焙同一个层。
fn make_poser_renderer(ctx: &mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String> {
    let adult = PoserModel { root: ctx.bake_layer(&poser_layer())? };
    let baby = PoserModel { root: ctx.bake_layer(&poser_layer())? };
    Ok(Box::new(AgeableMobRenderer::new(adult, baby, 0.3, vec![poser_tex()], |_| poser_tex())))
}

fn init_p(r: &mut Registrar) {
    // 先注册类型拿到 EntityKey，再登记层和渲染器
    let poser = r.entity_type("poser", EntityTypeBuilder::of(EntityClass::animal().should_drop_loot(false), MobCategory::Creature));
    r.entity_attributes(poser, AttributeSupplier::animal());
    r.register_layer_definition(poser_layer(), poser_layer_def);
    r.register_entity_renderer(poser, make_poser_renderer);
}

/// 测试模组 `rmc_test_p`：类型 `poser`、层 `poser#main`、渲染器。
static TEST_P: ModDef = ModDef { id: "rmc_test_p", deps: &[], init: init_p };

// ---------------- 辅助 ----------------

fn poser() -> Kind {
    Kind::named(POSER).unwrap_or_else(|| panic!("类型表里应有 {POSER}"))
}

/// 一只活着的成体 `poser`，站在 `pos`（上一刻也在那里），各个朝向都是 0。
fn poser_at(pos: DVec3) -> Mob {
    let mut m = Mob::default();
    (m.kind, m.id, m.health, m.on_ground) = (poser(), 1, 10.0, true);
    (m.pos, m.old) = (pos, pos);
    assert!(!m.kind.is_builtin(), "前提：{POSER} 是模组种类");
    m
}

/// 点（像素）经矩阵变换后的位置（像素）：先 ÷16，变换，再 ×16。
fn px(mat: &Mat4, p: [f32; 3]) -> Vec3 {
    mat.transform_point3(Vec3::from_array(p) / 16.0) * 16.0
}

fn assert_near(got: Vec3, want: [f32; 3], eps: f32, what: &str) {
    let want = Vec3::from_array(want);
    assert!((got - want).abs().max_element() <= eps, "{what}：应是 {want}，实际 {got}（误差不超过 {eps}）");
}

fn assert_close(got: f32, want: f32, eps: f32, what: &str) {
    assert!((got - want).abs() <= eps, "{what}：应是 {want}，实际 {got}（误差不超过 {eps}）");
}

/// 画一帧：相机在原点、视线朝 −Z，带影子（近处不做视锥剔除），亮度满。
fn draw(herd: &mut Herd, m: &Mob) -> gfx::MobFrame {
    let cam = gfx::Camera { block: Default::default(), frac: Vec3::ZERO, view: Mat4::IDENTITY, fov_y: 1.2 };
    herd.frame(&mut Default::default(), std::iter::once(m), &[], DVec3::ZERO, &cam, 1.0, 1.0, true, |_, _, _| (15, 0), |_| world::AIR)
}

// ---------------- 渲染状态和摆姿势 ----------------

// entity-rendering / 渲染状态和摆姿势 / 头的角度
#[test]
fn 头的角度() {
    with_mods(concat!(module_path!(), "::头的角度"), &[&TEST_P], || {
        let mut m = poser_at(DVec3::new(0.5, 64.0, 0.5));
        (m.yaw, m.yaw_o) = (90.0, 90.0);
        (m.head, m.head_o) = (120.0, 120.0);
        (m.pitch, m.pitch_o) = (10.0, 10.0);
        let s = render_state(&m, 0.5, 0.0);
        assert_close(s.body_rot, 90.0, 0.001, "身体朝向");
        assert_close(s.y_rot, 30.0, 0.001, "头的左右角");
        assert_close(s.x_rot, 10.0, 0.001, "俯仰");
    });
}

// entity-rendering / 渲染状态和摆姿势 / 头的角度折到 ±180
#[test]
fn 头的角度折到正负180() {
    with_mods(concat!(module_path!(), "::头的角度折到正负180"), &[&TEST_P], || {
        let mut m = poser_at(DVec3::new(0.5, 64.0, 0.5));
        (m.yaw, m.yaw_o) = (170.0, 170.0);
        (m.head, m.head_o) = (-170.0, -170.0);
        let s = render_state(&m, 1.0, 0.0);
        assert_close(s.y_rot, 20.0, 0.001, "头的左右角（−340 折到 ±180 是 20）");
    });
}

// entity-rendering / 渲染状态和摆姿势 / 走路的位置和幅度
#[test]
fn 走路的位置和幅度() {
    with_mods(concat!(module_path!(), "::走路的位置和幅度"), &[&TEST_P], || {
        let mut m = poser_at(DVec3::new(0.5, 64.0, 0.5));
        m.walk = 5.0;
        (m.stride, m.stride_o) = (0.5, 0.5);
        let s = render_state(&m, 1.0, 0.0);
        assert_close(s.walk_animation_pos, 5.0, 0.001, "走路的位置");
        assert_close(s.walk_animation_speed, 0.5, 0.001, "走路的幅度");
    });
}

// entity-rendering / 渲染状态和摆姿势 / 幼体和变红
#[test]
fn 幼体和变红() {
    with_mods(concat!(module_path!(), "::幼体和变红"), &[&TEST_P], || {
        let mut m = poser_at(DVec3::new(0.0, 0.0, -3.0));
        m.age = -24000;
        m.hurt = 10; // 刚被打了一下
        assert!(m.baby() && m.alive(), "前提：活着的幼体");
        let s = render_state(&m, 1.0, 0.0);
        assert!(s.is_baby, "渲染状态里应是幼体");
        assert!(s.has_red_overlay, "渲染状态里应要变红");

        let (mut herd, _) = Herd::load_shared();
        let f = draw(&mut herd, &m);
        assert_eq!(f.mobs.len(), 1, "这一帧应有它的 1 个实例");
        assert_eq!(f.mobs[0].tint[3], 0.3, "实例带的红色应和原有生物受伤时一样（0.3）");
    });
}

// entity-rendering / 渲染状态和摆姿势 / 每帧先还原
#[test]
fn 每帧先还原() {
    with_mods(concat!(module_path!(), "::每帧先还原"), &[&TEST_P], || {
        let m = poser_at(DVec3::new(0.0, 0.0, -3.0));
        let (mut herd, _) = Herd::load_shared();
        let mut last = None;
        for _ in 0..3 {
            last = Some(draw(&mut herd, &m));
        }
        let f = last.expect("画了 3 帧");
        assert_eq!(f.mobs.len(), 1, "第 3 帧应有它的 1 个实例");
        let first = f.mobs[0].info[0] as usize;
        // head 是根下第一个零件，骨头号 1；根在原点、head 无旋转，平移就是 head 的位置
        let head = f.bones.get(first + 1).unwrap_or_else(|| panic!("应有 head 的骨头（第一根 {first}，共 {}）", f.bones.len()));
        assert_close(head[1][3] * 16.0, 13.5, 0.001, "第 3 帧 head 的 y（像素）");
    });
}

// entity-rendering / 渲染状态和摆姿势 / 零件的矩阵
#[test]
fn 零件的矩阵() {
    let mut mesh = MeshDefinition::new();
    mesh.get_root().add_or_replace_child("part", CubeListBuilder::create(), PartPose::offset(0.0, 12.0, 0.0));
    let mut root = LayerDefinition::create(mesh, 16, 16).bake_root();
    // 相当于 setup_anim 把它的 xRot 设成 π/2
    root.get_child_mut("part").unwrap_or_else(|e| panic!("{e}")).x_rot = std::f32::consts::FRAC_PI_2;
    let mut mats = Vec::new();
    part_matrices(&root, &mut mats);
    assert_eq!(mats.len(), 2, "根和一个零件，应有 2 个矩阵");
    assert_near(px(&mats[1], [0.0, 0.0, 16.0]), [0.0, -4.0, 0.0], 0.01, "零件里的点 (0,0,16) 在模型空间里");
}

// entity-rendering / 渲染状态和摆姿势 / 带缩放的零件
#[test]
fn 带缩放的零件() {
    let mut mesh = MeshDefinition::new();
    mesh.get_root().add_or_replace_child("part", CubeListBuilder::create(), PartPose::offset(0.0, 18.0, 0.5).with_scale(0.5));
    let root = LayerDefinition::create(mesh, 16, 16).bake_root();
    let mut mats = Vec::new();
    part_matrices(&root, &mut mats);
    assert_eq!(mats.len(), 2, "根和一个零件，应有 2 个矩阵");
    assert_near(px(&mats[1], [0.0, 2.0, 0.0]), [0.0, 19.0, 0.5], 0.001, "零件里的点 (0,2,0) 在模型空间里");
}

// entity-rendering / 渲染状态和摆姿势 / 整只的摆放
#[test]
fn 整只的摆放() {
    with_mods(concat!(module_path!(), "::整只的摆放"), &[&TEST_P], || {
        let pos = DVec3::new(10.0, 64.0, 10.0);
        let m = poser_at(pos);
        assert!(!m.baby() && m.alive(), "前提：活着的成体");
        let s = render_state(&m, 1.0, 0.0);
        // 相机在原点，相对相机的位置就是生物的位置
        let root = root_matrix(&m, &s, pos.as_vec3(), None);
        assert_near(root.transform_point3(Vec3::new(0.0, 24.0, 0.0) / 16.0), [10.0, 64.001, 10.0], 0.001, "模型空间里的 (0,24,0)");
        assert_near(root.transform_point3(Vec3::ZERO), [10.0, 65.501, 10.0], 0.001, "模型空间里的 (0,0,0)");
    });
}
