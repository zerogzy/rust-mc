//! 场景测试 entity-rendering（登记模型层和渲染器、贴图从模组 jar 读、没有模组登记时原有画法不变），由测试子代理写。
//!
//! 规格：`openspec/specs/entity-rendering/spec.md` 的需求「没有模组登记时原有生物的画法不变」
//! 「登记模型层和渲染器」「贴图从模组 jar 读」；设计：`openspec/changes/archive/2026-12-24-mod-entities/design.md` D9、D10、D14。
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 测试模组都叫 `rmc_test_e`，注册类型 `critter`（全名 `rmc_test_e:critter`）；不同场景要的登记方式不同，各定义一个
//!   [`ModDef`]，一个子进程里只装其中一份（`testkit::with_mods`）；
//! - 层：`rmc_test_e:critter#main`（成体，1 个方块）、`rmc_test_e:critter_baby#main`（幼体，2 个方块）；
//! - 贴图：红 `rmc_test_e:textures/entity/critter.png`、蓝 `rmc_test_e:textures/entity/critter_blue.png`，
//!   都是 32×32 纯色；测试 jar 在系统临时目录 `rmc-test-entity-rendering-*` 里现场用 `zip` 拼，在子进程里 `modjar::install`；
//!   jar 文件在子进程里一直开着（Windows 上删不掉），所以目录由父进程在子进程结束后删（[`TempJar`] 的 drop，断言失败也删）；
//! - 画一帧：相机在原点、朝 -Z，生物放在前方几格；`shadow = true` 且离得近，不走视锥剔除；
//! - 期望值一律来自规格。

use super::*;
use crate::mobs::Herd;
use crate::testkit::with_mods;
use glam::{DVec3, Mat4, Vec3};
use modapi::client::entity::{AgeableMobRenderer, EntityModel, EntityRenderContent, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelLayerLocation, ModelPart, PartPose};
use modapi::Identifier;
use sim::hooks::{Env, ModDef, Registrar, build_all};
use sim::mob::types::{AttributeSupplier, EntityClass, EntityKey, EntityTypeBuilder, MobCategory};
use sim::mob::{Kind, Mob};
use std::io::Write;
use std::path::PathBuf;

// ---------------- 名字 ----------------

const CRITTER: &str = "rmc_test_e:critter";
const MAIN_LAYER: &str = "rmc_test_e:critter#main";
const RED: &str = "rmc_test_e:textures/entity/critter.png";
const BLUE: &str = "rmc_test_e:textures/entity/critter_blue.png";
const MISSING: &str = "rmc_test_e:textures/entity/missing.png";
const OTHER: &str = "rmc_test_e:textures/entity/other.png";

const RED_PX: [u8; 4] = [255, 0, 0, 255];
const BLUE_PX: [u8; 4] = [0, 0, 255, 255];
const GREEN_PX: [u8; 4] = [0, 255, 0, 255];

fn id(s: &str) -> Identifier {
    Identifier::parse(s).unwrap_or_else(|e| panic!("测试里的名字应合法：{e}"))
}

/// 成体的层 `rmc_test_e:critter#main`。
fn main_layer() -> ModelLayerLocation {
    ModelLayerLocation::new(id(CRITTER), "main")
}

/// 幼体的层 `rmc_test_e:critter_baby#main`。
fn baby_layer() -> ModelLayerLocation {
    ModelLayerLocation::new(id("rmc_test_e:critter_baby"), "main")
}

// ---------------- 层定义 ----------------

/// 根下 `n` 个零件，每个零件 1 个方块（每个方块 6 个面）。
fn cubes(n: usize) -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    for (i, name) in ["body", "head", "tail"].into_iter().take(n).enumerate() {
        let y = 16.0 - i as f32 * 4.0;
        root.add_or_replace_child(name, CubeListBuilder::create().tex_offs(0, 0).add_box(-2.0, -2.0, -2.0, 4.0, 4.0, 4.0), PartPose::offset(0.0, y, 0.0));
    }
    LayerDefinition::create(mesh, 32, 32)
}

fn one_cube() -> LayerDefinition {
    cubes(1)
}

fn two_cubes() -> LayerDefinition {
    cubes(2)
}

fn three_cubes() -> LayerDefinition {
    cubes(3)
}

// ---------------- 模型和渲染器 ----------------

/// 只有零件树、不摆姿势的模型。
struct Plain {
    root: ModelPart,
}

impl EntityModel for Plain {
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }
    fn setup_anim(&mut self, _state: &LivingEntityRenderState) {}
}

/// 成体用 `critter#main`、幼体用 `critter_baby#main`；声明红、蓝两张，成体回答红的、幼体回答蓝的。
fn ageable_renderer(ctx: &mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String> {
    let adult = Plain { root: ctx.bake_layer(&main_layer())? };
    let baby = Plain { root: ctx.bake_layer(&baby_layer())? };
    Ok(Box::new(AgeableMobRenderer::new(adult, baby, 0.5, vec![id(RED), id(BLUE)], |s: &LivingEntityRenderState| if s.is_baby { id(BLUE) } else { id(RED) })))
}

/// 成体、幼体都用 `critter#main`；只声明红的、回答红的。
fn single_renderer(ctx: &mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String> {
    let adult = Plain { root: ctx.bake_layer(&main_layer())? };
    let baby = Plain { root: ctx.bake_layer(&main_layer())? };
    Ok(Box::new(AgeableMobRenderer::new(adult, baby, 0.5, vec![id(RED)], |_: &LivingEntityRenderState| id(RED))))
}

/// 声明并回答 `missing.png`（测试 jar 里没有）。
fn missing_renderer(ctx: &mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String> {
    let adult = Plain { root: ctx.bake_layer(&main_layer())? };
    let baby = Plain { root: ctx.bake_layer(&main_layer())? };
    Ok(Box::new(AgeableMobRenderer::new(adult, baby, 0.5, vec![id(MISSING)], |_: &LivingEntityRenderState| id(MISSING))))
}

/// 只声明红的，却回答没声明过的 `other.png`。
fn other_renderer(ctx: &mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String> {
    let adult = Plain { root: ctx.bake_layer(&main_layer())? };
    let baby = Plain { root: ctx.bake_layer(&main_layer())? };
    Ok(Box::new(AgeableMobRenderer::new(adult, baby, 0.5, vec![id(RED)], |_: &LivingEntityRenderState| id(OTHER))))
}

// ---------------- 测试模组 ----------------

/// 注册类型 `critter`（动物属性）。
fn register_critter(r: &mut Registrar) -> EntityKey {
    let critter = r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature));
    r.entity_attributes(critter, AttributeSupplier::animal());
    critter
}

fn init_ageable(r: &mut Registrar) {
    let critter = register_critter(r);
    r.register_layer_definition(main_layer(), one_cube);
    r.register_layer_definition(baby_layer(), two_cubes);
    r.register_entity_renderer(critter, ageable_renderer);
}

/// 登记成体层（1 个方块）、幼体层（2 个方块）和 [`ageable_renderer`]（声明红、蓝两张贴图）。
static TEST_E: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_ageable };

fn init_override(r: &mut Registrar) {
    let critter = register_critter(r);
    r.register_layer_definition(main_layer(), one_cube);
    r.register_layer_definition(main_layer(), three_cubes);
    r.register_entity_renderer(critter, single_renderer);
}

/// 同一个层名先登记 1 个方块、再登记 3 个方块的定义。
static TEST_E_OVERRIDE: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_override };

fn init_no_layer(r: &mut Registrar) {
    let critter = register_critter(r);
    r.register_entity_renderer(critter, single_renderer);
}

/// 渲染器要 `rmc_test_e:critter#main`，却没有登记这个层。
static TEST_E_NO_LAYER: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_no_layer };

fn init_no_renderer(r: &mut Registrar) {
    register_critter(r);
}

/// 只注册类型，不登记渲染器。
static TEST_E_NO_RENDERER: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_no_renderer };

fn init_missing(r: &mut Registrar) {
    let critter = register_critter(r);
    r.register_layer_definition(main_layer(), one_cube);
    r.register_entity_renderer(critter, missing_renderer);
}

/// 渲染器声明了 jar 里没有的 `missing.png`。
static TEST_E_MISSING: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_missing };

fn init_other(r: &mut Registrar) {
    let critter = register_critter(r);
    r.register_layer_definition(main_layer(), one_cube);
    r.register_entity_renderer(critter, other_renderer);
}

/// 渲染器只声明红的，每帧回答 `other.png`。
static TEST_E_OTHER: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_other };

// ---------------- 测试 jar ----------------

/// 32×32 纯色 RGBA 的 PNG。
fn png(px: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, 32, 32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().expect("写 PNG 头");
        let data: Vec<u8> = std::iter::repeat_n(px, 32 * 32).flatten().collect();
        w.write_image_data(&data).expect("写 PNG 像素");
    }
    out
}

/// 测试 jar 所在的临时目录 `rmc-test-entity-rendering-<tag>-<测试二进制路径的哈希>`：父进程和子进程算出来的一样，
/// 不同 worktree 的测试二进制不会撞名。丢掉时删目录（子进程里 jar 还开着会删不掉，不管；父进程等子进程结束后再删）。
struct TempJar {
    dir: PathBuf,
}

impl TempJar {
    fn new(tag: &str) -> Self {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        std::env::current_exe().expect("找不到测试二进制").hash(&mut h);
        Self { dir: std::env::temp_dir().join(format!("rmc-test-entity-rendering-{tag}-{:016x}", h.finish())) }
    }

    /// 在子进程里：拼一个 `rmc_test_e` 的 jar（`neoforge.mods.toml` 加 `files`），扫目录，装成全局的模组 jar 表。
    fn install(&self, files: &[(&str, Vec<u8>)]) {
        let _ = std::fs::remove_dir_all(&self.dir);
        std::fs::create_dir_all(&self.dir).expect("建临时目录");
        {
            let f = std::fs::File::create(self.dir.join("rmc_test_e.jar")).expect("建测试 jar");
            let mut z = zip::ZipWriter::new(f);
            let opt = zip::write::SimpleFileOptions::default();
            z.start_file("META-INF/neoforge.mods.toml", opt).unwrap();
            z.write_all(b"[[mods]]\nmodId=\"rmc_test_e\"\nversion=\"1\"\n").unwrap();
            for (name, bytes) in files {
                z.start_file(*name, opt).unwrap();
                z.write_all(bytes).unwrap();
            }
            z.finish().unwrap();
        }
        let jars = modjar::Jars::scan(&self.dir).unwrap_or_else(|e| panic!("扫测试 jar 失败：{e}"));
        assert!(jars.by_mod("rmc_test_e").is_some(), "前提：认出了测试 jar");
        modjar::install(jars).unwrap_or_else(|e| panic!("装模组 jar 表失败：{e}"));
    }
}

impl Drop for TempJar {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 红、蓝两张贴图（加一张绿的 `other.png`，没人声明它，不该被读进来用）。
fn jar_files() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("assets/rmc_test_e/textures/entity/critter.png", png(RED_PX)),
        ("assets/rmc_test_e/textures/entity/critter_blue.png", png(BLUE_PX)),
        ("assets/rmc_test_e/textures/entity/other.png", png(GREEN_PX)),
    ]
}

// ---------------- 辅助 ----------------

fn critter() -> Kind {
    Kind::named(CRITTER).unwrap_or_else(|| panic!("类型表里应有 {CRITTER}"))
}

/// 一只 `kind`，在相机前方 (x, 0, -4)；`baby` 时是幼体。
fn mob(kind: Kind, n: u32, x: f64, baby: bool) -> Mob {
    let mut m = Mob::default();
    m.kind = kind;
    m.id = n;
    m.pos = DVec3::new(x, 0.0, -4.0);
    m.old = m.pos;
    m.health = 10.0;
    m.on_ground = true;
    m.peck = 100;
    if baby {
        m.age = -24000;
    }
    assert_eq!(m.baby(), baby, "前提：成体、幼体放对了");
    m
}

/// 画一帧：相机在原点朝 -Z，白天，近的投影子，光照全亮。
fn draw(herd: &mut Herd, mobs: &[Mob]) -> gfx::MobFrame {
    let cam = gfx::Camera { block: Default::default(), frac: Vec3::ZERO, view: Mat4::IDENTITY, fov_y: 1.2 };
    herd.frame(&mut Default::default(), mobs.iter(), &[], DVec3::ZERO, &cam, 1.0, 0.0, true, |_, _, _| (15, 0), |_| world::AIR)
}

/// 图集里从 `uv`（左上角，像素）起 `w`×`h` 的像素。
fn region(skin: &gfx::Skin, uv: [f32; 2], w: u32, h: u32) -> Vec<[u8; 4]> {
    let (x0, y0) = (uv[0] as u32, uv[1] as u32);
    assert!(x0 + w <= skin.width && y0 + h <= skin.height, "{uv:?} 起 {w}×{h} 超出了图集 {}×{}", skin.width, skin.height);
    let mut out = Vec::new();
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            let i = ((y * skin.width + x) * 4) as usize;
            out.push(skin.pixels[i..i + 4].try_into().unwrap());
        }
    }
    out
}

/// 这块像素全是 `px`。
fn all_px(skin: &gfx::Skin, uv: [f32; 2], px: [u8; 4], what: &str) {
    let r = region(skin, uv, 32, 32);
    let bad = r.iter().filter(|p| **p != px).count();
    assert_eq!(bad, 0, "{what}：{uv:?} 起 32×32 应全是 {px:?}，有 {bad} 个不是（例如 {:?}）", r.iter().find(|p| **p != px));
}

fn modded(herd: &Herd) -> &crate::modmobs::ModMobs {
    herd.modded()
}

/// `incontrol` 这个模组。
fn incontrol() -> &'static ModDef {
    modlist::ALL.iter().copied().find(|m| m.id == "incontrol").expect("模组列表里应有 incontrol")
}

// ---------------- 模组登记的不影响别的生物 ----------------

// entity-rendering / 模组登记的不影响别的生物 / 只有原版的动物和内置的生物
#[test]
fn 只有原版的动物和内置的生物() {
    with_mods(concat!(module_path!(), "::只有原版的动物和内置的生物"), &[incontrol()], || {
        let (mut herd, models) = Herd::load_shared();
        assert_eq!(models.skins.width, 1024, "图集应宽 1024");
        // 和不给模组内容时加载出来的一模一样
        let (mut base, builtin) = Herd::load(None);
        assert_eq!(models.vertices.len(), builtin.vertices.len(), "模型的面数应和内置数据一样");
        assert!(models.vertices == builtin.vertices, "模型的面应和内置数据一样");
        assert!(models.skins.pixels == builtin.skins.pixels, "图集像素应和内置数据一样");
        // 牛、鸡、猪各画一次；羊的羊毛是另一个模型，画两次
        for (k, name, draws) in [(Kind::Cow, "cow", 1), (Kind::Chicken, "chicken", 1), (Kind::Pig, "pig", 1), (Kind::Sheep, "sheep", 2)] {
            let f = draw(&mut herd, &[mob(k, 1, 0.0, false)]);
            let want = draw(&mut base, &[mob(k, 1, 0.0, false)]);
            assert_eq!(f.draws.len(), draws, "{name} 应画得出（{draws} 次绘制）");
            assert_eq!(f.mobs.len(), draws, "{name} 应有 {draws} 个实例");
            assert_eq!(f.mobs.len(), want.mobs.len(), "{name} 的实例数应和只读内置数据时一样");
            assert_eq!((f.draws[0].first_quad, f.draws[0].quads), (want.draws[0].first_quad, want.draws[0].quads), "{name} 画的面应和只读内置数据时一样");
            assert!(f.draws[0].quads > 0, "{name} 的模型应有面");
        }
    });
}

// entity-rendering / 模组登记的不影响别的生物 / 原有生物一帧的结果
#[test]
fn 原有生物一帧的结果() {
    let jar = TempJar::new("builtin");
    with_mods(concat!(module_path!(), "::原有生物一帧的结果"), &[&TEST_E], || {
        jar.install(&jar_files());
        // 对照：只读内置数据（和模组列表只有 incontrol 时一样）时，牛的模型和皮的位置
        let (mut plain, _) = Herd::load(None);
        let f = draw(&mut plain, &[mob(Kind::Cow, 1, 0.0, false)]);
        assert_eq!(f.draws.len(), 1, "前提：对照里牛画得出");
        let cow_draw = f.draws[0];
        let cow_uv = f.mobs[cow_draw.first as usize].uv;

        let (mut herd, _) = Herd::load_shared();
        assert!(modded(&herd).has_renderer(critter()), "前提：测试模组登记的渲染器加载了");
        let f = draw(&mut herd, &[mob(Kind::Cow, 1, -1.0, false), mob(Kind::Chicken, 2, 1.0, false)]);
        assert_eq!(f.draws.len(), 2, "这一帧应有 2 次绘制");
        assert_eq!(f.mobs.len(), 2, "这一帧应有 2 个实例");
        let d = f.draws.iter().find(|d| d.first_quad == cow_draw.first_quad && d.quads == cow_draw.quads).unwrap_or_else(|| panic!("应有一次绘制画牛的模型（first_quad {}、quads {}）：{:?}", cow_draw.first_quad, cow_draw.quads, f.draws));
        assert_eq!(d.count, 1, "牛那次绘制应是 1 个实例");
        assert_eq!(f.mobs[d.first as usize].uv, cow_uv, "牛用的皮在图集里的位置应和只有 incontrol 时一样");
    });
}

// ---------------- 登记模型层和渲染器 ----------------

// entity-rendering / 登记模型层和渲染器 / 登记了就画得出
#[test]
fn 登记了就画得出() {
    with_mods(concat!(module_path!(), "::登记了就画得出"), &[&TEST_E], || {
        let (mut herd, _) = Herd::load_shared();
        assert!(modded(&herd).has_renderer(critter()), "critter 应有渲染器");
        let cow = mob(Kind::Cow, 1, -1.0, false);
        let before = draw(&mut herd, std::slice::from_ref(&cow));
        let after = draw(&mut herd, &[cow.clone(), mob(critter(), 2, 1.0, false)]);
        assert_eq!(after.draws.len(), before.draws.len() + 1, "这一帧应多 1 次绘制");
        assert_eq!(after.mobs.len(), before.mobs.len() + 1, "这一帧应多 1 个实例");
        let new: Vec<&gfx::MobDraw> = after.draws.iter().filter(|d| !before.draws.iter().any(|b| b.first_quad == d.first_quad && b.quads == d.quads)).collect();
        assert_eq!(new.len(), 1, "多出来的应是 1 次绘制：前 {:?}，后 {:?}", before.draws, after.draws);
        assert_eq!(new[0].quads, 6, "画 6 个面");
        assert_eq!(new[0].count, 1, "1 个实例");
    });
}

// entity-rendering / 登记模型层和渲染器 / 幼体用幼体的层
#[test]
fn 幼体用幼体的层() {
    with_mods(concat!(module_path!(), "::幼体用幼体的层"), &[&TEST_E], || {
        let (mut herd, _) = Herd::load_shared();
        assert_eq!(modded(&herd).layer_quads(&main_layer()), Some(6), "前提：成体的层 6 个面");
        assert_eq!(modded(&herd).layer_quads(&baby_layer()), Some(12), "前提：幼体的层 12 个面");
        let f = draw(&mut herd, &[mob(critter(), 1, 0.0, true)]);
        assert_eq!(f.draws.len(), 1, "应有 1 次绘制：{:?}", f.draws);
        assert_eq!(f.draws[0].quads, 12, "幼体画的应是 12 个面的那个模型");
        assert_eq!(f.draws[0].count, 1, "1 个实例");
    });
}

// entity-rendering / 登记模型层和渲染器 / 后登记的盖掉先登记的
#[test]
fn 后登记的盖掉先登记的() {
    with_mods(concat!(module_path!(), "::后登记的盖掉先登记的"), &[&TEST_E_OVERRIDE], || {
        let (herd, _) = Herd::load_shared();
        assert_eq!(modded(&herd).layer_quads(&main_layer()), Some(18), "加载出来这个层应有 18 个面");
    });
}

// entity-rendering / 登记模型层和渲染器 / 要的层没登记
#[test]
fn 要的层没登记() {
    with_mods(concat!(module_path!(), "::要的层没登记"), &[&TEST_E_NO_LAYER], || {
        let h = crate::hooks::shared();
        let content = EntityRenderContent::of(&h).expect("测试模组登记了渲染器，扩展槽里应有内容");
        let mut skin = gfx::Skin { width: 1024, height: 512, pixels: vec![0; 1024 * 512 * 4] };
        match ModMobs::load(content, &mut Vec::new(), &mut skin, None) {
            Ok(_) => panic!("要的层没登记时加载应失败"),
            Err(e) => {
                assert!(e.contains(MAIN_LAYER), "报错里应有 {MAIN_LAYER}：{e}");
                assert!(e.contains(CRITTER), "报错里应有 {CRITTER}：{e}");
            }
        }
    });
}

// entity-rendering / 登记模型层和渲染器 / 没有渲染器的类型
#[test]
fn 没有渲染器的类型() {
    with_mods(concat!(module_path!(), "::没有渲染器的类型"), &[&TEST_E_NO_RENDERER], || {
        let log = world::log::Capture::start();
        let (mut herd, _) = Herd::load_shared();
        let lines = log.lines();
        assert!(lines.iter().any(|l| l.contains(CRITTER)), "日志里应有一条警告，里面有 {CRITTER}：{lines:?}");
        assert!(!herd.modded().has_renderer(critter()), "critter 不应有渲染器");
        let f = draw(&mut herd, &[mob(critter(), 1, 0.0, false)]);
        assert_eq!(f.draws.len(), 0, "这一帧不应为它绘制：{:?}", f.draws);
        assert_eq!(f.mobs.len(), 0, "这一帧不应有它的实例");
    });
}

// entity-rendering / 登记模型层和渲染器 / 不建客户端时不受影响
#[test]
fn 不建客户端时不受影响() {
    let rules = modtest::RulesDir::new();
    let env = Env { rules_dir: rules.path().to_path_buf() };
    if let Err(e) = build_all(&[&TEST_E], &env) {
        panic!("只建事件总线时，登记了层和渲染器的测试模组应能启动：{e}");
    }
}

// ---------------- 贴图从模组 jar 读 ----------------

// entity-rendering / 贴图从模组 jar 读 / 贴图进了图集
#[test]
fn 贴图进了图集() {
    let jar = TempJar::new("atlas");
    with_mods(concat!(module_path!(), "::贴图进了图集"), &[&TEST_E], || {
        jar.install(&jar_files());
        let (mut herd, models) = Herd::load_shared();
        assert_eq!(models.skins.width, 1024, "图集宽还是 1024");
        assert_eq!(models.skins.pixels.len(), (models.skins.width * models.skins.height * 4) as usize, "图集像素数应和宽高对得上");
        let f = draw(&mut herd, &[mob(critter(), 1, 0.0, false)]);
        assert_eq!(f.mobs.len(), 1, "应有 1 个实例");
        let uv = f.mobs[0].uv;
        assert_eq!(Some(uv), modded(&herd).texture_at(id(RED)), "实例应指向红贴图在图集里的位置");
        // 和原版动物的、模组别的贴图都不重叠
        let sizes = modded(&herd).sizes();
        assert!(sizes.len() >= 3, "前提：除了模组的红、蓝两张，图集里还有别的（没有官方 jar 时原版动物的共用一块紫黑格子）：{sizes:?}");
        let mine = sizes.iter().find(|s| s.0 == uv).expect("有它的大小").1;
        assert_eq!(mine, [32, 32]);
        let apart = |a: usize, at: [f32; 2], size: [u32; 2]| at[a] + size[a] as f32 <= uv[a] || uv[a] + 32.0 <= at[a];
        for &(at, size) in sizes.iter().filter(|s| s.0 != uv) {
            assert!(apart(0, at, size) || apart(1, at, size), "和 {at:?}（{size:?}）重叠了：{uv:?}");
        }
        all_px(&models.skins, uv, RED_PX, "实例用的皮");
    });
}

// entity-rendering / 贴图从模组 jar 读 / 按状态换贴图
#[test]
fn 按状态换贴图() {
    let jar = TempJar::new("state");
    with_mods(concat!(module_path!(), "::按状态换贴图"), &[&TEST_E], || {
        jar.install(&jar_files());
        let (mut herd, models) = Herd::load_shared();
        let red = modded(&herd).texture_at(id(RED)).expect("红的应声明过");
        let blue = modded(&herd).texture_at(id(BLUE)).expect("蓝的应声明过");
        assert_ne!(red, blue, "前提：红、蓝在图集里不是同一块");
        all_px(&models.skins, red, RED_PX, "红的那块");
        all_px(&models.skins, blue, BLUE_PX, "蓝的那块");
        let f = draw(&mut herd, &[mob(critter(), 1, -1.0, false), mob(critter(), 2, 1.0, true)]);
        assert_eq!(f.mobs.len(), 2, "应有 2 个实例");
        // 成体用 6 个面的层、幼体用 12 个面的层，各一次绘制
        let by_quads = |q: u32| f.draws.iter().find(|d| d.quads == q).unwrap_or_else(|| panic!("应有一次 {q} 个面的绘制：{:?}", f.draws));
        let (adult, baby) = (by_quads(6), by_quads(12));
        assert_eq!((adult.count, baby.count), (1, 1), "成体、幼体各 1 个实例");
        assert_eq!(f.mobs[adult.first as usize].uv, red, "成体的实例应指向红的那块");
        assert_eq!(f.mobs[baby.first as usize].uv, blue, "幼体的实例应指向蓝的那块");
    });
}

// entity-rendering / 贴图从模组 jar 读 / 读不到的贴图
#[test]
fn 读不到的贴图() {
    let jar = TempJar::new("missing");
    with_mods(concat!(module_path!(), "::读不到的贴图"), &[&TEST_E_MISSING], || {
        // jar 在，但里面没有 missing.png
        jar.install(&[("assets/rmc_test_e/textures/entity/critter.png", png(RED_PX))]);
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        let lines = log.lines();
        assert!(lines.iter().any(|l| l.contains(MISSING)), "日志里应有一条警告，里面有 {MISSING}：{lines:?}");
        let f = draw(&mut herd, &[mob(critter(), 1, 0.0, false)]);
        assert_eq!(f.mobs.len(), 1, "应有 1 个实例");
        let uv = f.mobs[0].uv;
        assert_eq!(Some(uv), modded(&herd).texture_at(id(MISSING)), "实例应指向这张贴图的替身");
        // 紫黑格子：16×16 里只有黑和紫两种颜色，两种都有
        let px = region(&models.skins, uv, 16, 16);
        let black = |p: &[u8; 4]| *p == [0, 0, 0, 255];
        let purple = |p: &[u8; 4]| p[3] == 255 && p[0] >= 128 && p[2] >= 128 && p[1] < 64;
        assert!(px.iter().all(|p| black(p) || purple(p)), "16×16 应只有黑和紫：{:?}", px.iter().find(|p| !black(p) && !purple(p)));
        assert!(px.iter().any(black) && px.iter().any(purple), "黑、紫两种都应有");
    });
}

// entity-rendering / 贴图从模组 jar 读 / 回答了没声明的贴图
#[test]
fn 回答了没声明的贴图() {
    let jar = TempJar::new("undeclared");
    with_mods(concat!(module_path!(), "::回答了没声明的贴图"), &[&TEST_E_OTHER], || {
        jar.install(&jar_files());
        let log = world::log::Capture::start();
        let (mut herd, models) = Herd::load_shared();
        let red = modded(&herd).texture_at(id(RED)).expect("红的应声明过");
        all_px(&models.skins, red, RED_PX, "红的那块");
        let critter = mob(critter(), 1, 0.0, false);
        for i in 0..3 {
            let f = draw(&mut herd, std::slice::from_ref(&critter));
            assert_eq!(f.mobs.len(), 1, "第 {} 帧应有 1 个实例", i + 1);
            assert_eq!(f.mobs[0].uv, red, "第 {} 帧的实例应指向红的那块", i + 1);
        }
        let lines = log.lines();
        let warned: Vec<&String> = lines.iter().filter(|l| l.contains("other.png")).collect();
        assert_eq!(warned.len(), 1, "日志里含 other.png 的警告应只有 1 条：{warned:?}");
    });
}
