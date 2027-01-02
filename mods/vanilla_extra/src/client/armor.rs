//! 穿在身上的盔甲：怪物的当外加的层画，人和盔甲架的用世界画图接口画。
//!
//! 照抄原版 26.3 net/minecraft/client/model/HumanoidModel.java 的 `createArmorMeshSet`、`createBabyArmorMeshSet`，
//! renderer/entity/layers/HumanoidArmorLayer.java、EquipmentLayerRenderer.java
//! 改动：没有盔甲纹饰；皮革只有没染过的颜色（debt.md）。

use super::{layer, mc};
use crate::armor::{MATERIALS, Material, TURTLE};
use modapi::client::baked::{BakedRegistrar, WorldQuad, WorldTexture};
use modapi::client::entity::{EntityModel, EntityRendererContext, LayerSubmit, LivingEntityRenderState, rgb};
use modapi::client::entity::EntityRenderersRegistrar;
use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelPart, PartDefinition, PartPose};
use modapi::client::render::{HumanoidPose, Light, PartPose as Pose, WorldGraphics};
use modapi::client::worn::WornRegistrar;
use modapi::{Identifier, Registrar, Stack};

const OUTER: [f32; 3] = [1.0; 3];
const INNER: [f32; 3] = [0.5; 3];
const BABY_OUTER: [f32; 3] = [-0.1, 0.5, 0.3];
const BABY_INNER: [f32; 3] = [-0.1, 0.3, 0.3];
/// 没染过的皮革（`equipment/leather.json` 的 `color_when_undyed`）。
const LEATHER: u32 = 0xA06540;

/// 盔甲格（0 脚、1 腿、2 胸、3 头）的层名。
const LAYERS: [&str; 4] = ["boots", "leggings", "chestplate", "helmet"];
/// 画的先后：胸、腿、脚、头。
const ORDER: [usize; 4] = [2, 1, 0, 3];

fn extend(g: [f32; 3], by: f32) -> [f32; 3] {
    g.map(|v| v + by)
}

/// `createMesh(g, 0)`，腿用 `createBaseArmorMesh` 的（再缩 0.1）；只留这一格要的零件的方块（`retainExactParts`）。
/// `villager`：僵尸村民的（`ZombieVillagerModel.createBaseArmorMesh`），头高两像素，身子和腿大 0.1。
pub fn create_adult(slot: usize, villager: bool) -> LayerDefinition {
    let g = if slot == 1 { INNER } else { OUTER };
    let keep: &[&str] = match slot {
        0 => &["right_leg", "left_leg"],
        1 => &["right_leg", "left_leg", "body"],
        2 => &["body", "right_arm", "left_arm"],
        _ => &["head"],
    };
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |name: &'static str, u, v, mirror| {
        let c = CubeListBuilder::create().tex_offs(u, v).mirror_if(mirror);
        move |x, y, z, w, h, d, g| if keep.contains(&name) { c.add_box_deformed(x, y, z, w, h, d, g) } else { CubeListBuilder::create() }
    };
    let head = root.add_or_replace_child("head", cube("head", 0, 0, false)(-4.0, if villager { -10.0 } else { -8.0 }, -4.0, 8.0, 8.0, 8.0, g), PartPose::ZERO);
    head.add_or_replace_child("hat", cube("head", 32, 0, false)(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0, extend(g, 0.5)), PartPose::ZERO);
    root.add_or_replace_child("body", cube("body", 16, 16, false)(-4.0, 0.0, -2.0, 8.0, 12.0, 4.0, extend(g, if villager { 0.1 } else { 0.0 })), PartPose::ZERO);
    root.add_or_replace_child("right_arm", cube("right_arm", 40, 16, false)(-3.0, -2.0, -2.0, 4.0, 12.0, 4.0, g), PartPose::offset(-5.0, 2.0, 0.0));
    root.add_or_replace_child("left_arm", cube("left_arm", 40, 16, true)(-1.0, -2.0, -2.0, 4.0, 12.0, 4.0, g), PartPose::offset(5.0, 2.0, 0.0));
    let (x, leg) = if villager { (2.0, 0.1) } else { (1.9, -0.1) };
    root.add_or_replace_child("right_leg", cube("right_leg", 0, 16, false)(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0, extend(g, leg)), PartPose::offset(-x, 12.0, 0.0));
    root.add_or_replace_child("left_leg", cube("left_leg", 0, 16, true)(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0, extend(g, leg)), PartPose::offset(x, 12.0, 0.0));
    LayerDefinition::create(mesh, 64, 32)
}

/// `createBabyArmorMesh(g, PartPose.ZERO)`，只留这一格要的零件的方块。
pub fn create_baby(slot: usize) -> LayerDefinition {
    let g = if slot == 1 { BABY_INNER } else { BABY_OUTER };
    let keep: &[&str] = match slot {
        0 => &["right_foot", "left_foot"],
        1 => &["right_leg", "left_leg", "waist"],
        2 => &["body", "right_arm", "left_arm"],
        _ => &["head"],
    };
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let put = |root: &mut PartDefinition, name: &str, tex: [i32; 2], mirror: bool, at: [f32; 3], size: [f32; 3], g: [f32; 3], pose: PartPose| {
        let c = CubeListBuilder::create().tex_offs(tex[0], tex[1]).mirror_if(mirror);
        let c = if keep.contains(&name) { c.add_box_deformed(at[0], at[1], at[2], size[0], size[1], size[2], g) } else { c };
        root.add_or_replace_child(name, c, pose);
    };
    let at = PartPose::offset;
    put(root, "head", [0, 0], false, [-4.5, -7.0, -4.5], [9.0, 8.0, 8.0], g, at(0.0, 15.0, 0.0));
    put(root, "body", [0, 17], false, [-3.0, -3.0, -1.5], [6.0, 5.0, 3.0], g, at(0.0, 18.0, 0.0));
    put(root, "waist", [0, 36], false, [-3.0, -1.2, -1.49], [5.9, 2.0, 2.9], extend(g, -0.1), at(0.0, 19.0, 0.0));
    put(root, "right_arm", [30, 25], false, [-1.0, 0.0, -1.53], [2.0, 5.0, 3.0], g, at(-3.5, 15.5, 0.0));
    put(root, "left_arm", [30, 17], false, [-1.0, 0.0, -1.53], [2.0, 5.0, 3.0], g, at(3.5, 15.5, 0.0));
    put(root, "left_leg", [18, 24], false, [-2.0, -0.2, -2.0], [3.0, 4.0, 3.0], extend(g, -0.1), at(1.5, 20.0, 0.5));
    put(root, "right_leg", [18, 17], false, [-1.0, -0.2, -2.0], [3.0, 4.0, 3.0], extend(g, -0.1), at(-1.5, 20.0, 0.5));
    // 原版的右脚接在左腿下面、左脚接在右腿下面
    let leg = root.get_child_mut("left_leg").expect("刚加的");
    put(leg, "right_foot", [0, 25], false, [-2.0, 2.9, -2.0], [3.0, 1.0, 3.0], g, PartPose::ZERO);
    let leg = root.get_child_mut("right_leg").expect("刚加的");
    put(leg, "left_foot", [0, 29], true, [-1.0, 2.9, -2.0], [3.0, 1.0, 3.0], g, PartPose::ZERO);
    LayerDefinition::create(mesh, 64, 64)
}

fn materials() -> impl Iterator<Item = &'static Material> {
    MATERIALS.iter().chain([&TURTLE])
}

/// 贴图文件名：金的物品叫 golden，贴图叫 gold；海龟壳的叫 turtle_scute。
fn texture_name(material: &str) -> &str {
    match material {
        "golden" => "gold",
        "turtle" => "turtle_scute",
        m => m,
    }
}

/// 是这六套里的哪一套（贴图文件名）、哪一格。
fn worn(stack: &Stack, slot: usize) -> Option<&'static str> {
    let name = stack.name().trim_start_matches("minecraft:");
    let (material, piece) = name.rsplit_once('_')?;
    (piece == LAYERS[slot]).then(|| materials().find(|m| m.name == material).map(|m| texture_name(m.name)))?
}

/// 要画的一遍：贴图、颜色。皮革两遍：染色的一层、不染的一层。
fn passes(material: &'static str) -> Vec<(String, [f32; 3])> {
    if material == "leather" { vec![("leather".into(), rgb(LEATHER)), ("leather_overlay".into(), [1.0; 3])] } else { vec![(material.into(), [1.0; 3])] }
}

fn texture(kind: &str, name: &str) -> Identifier {
    mc(&format!("textures/entity/equipment/{kind}/{name}.png"))
}

/// 海龟壳只有头盔，没有护腿的贴图。
fn has_texture(kind: &str, name: &str) -> bool {
    (kind, name) != ("humanoid_leggings", "turtle_scute")
}

/// 怪物身上的盔甲贴图，渲染器都要声明。
pub fn textures() -> Vec<Identifier> {
    let names = materials().map(|m| texture_name(m.name)).chain(["leather_overlay"]);
    names.flat_map(|n| ["humanoid", "humanoid_leggings", "humanoid_baby"].into_iter().filter(move |&k| has_texture(k, n)).map(move |k| texture(k, n))).collect()
}

/// `ArmorModelSet`：四格各一个模型，成体、幼体。
pub struct ArmorModels([[super::humanoid::HumanoidModel; 4]; 2]);

impl ArmorModels {
    pub fn bake(ctx: &mut EntityRendererContext, style: super::humanoid::Style, adult: &'static str) -> Result<Self, String> {
        let mut set = |part: &'static str| -> Result<[super::humanoid::HumanoidModel; 4], String> {
            let mut out = Vec::new();
            for slot in LAYERS {
                out.push(super::humanoid::HumanoidModel::new(ctx.bake_layer(&layer(&format!("{part}/{slot}"), "main"))?, style));
            }
            Ok(out.try_into().ok().expect("四格"))
        };
        Ok(Self([set(adult)?, set("humanoid_baby_armor")?]))
    }

    /// `HumanoidArmorLayer.submit`。
    pub fn submit(&mut self, state: &LivingEntityRenderState, armor: &[Option<Stack>; 4], submit: &mut LayerSubmit) {
        for slot in ORDER {
            let Some(material) = armor[slot].as_ref().and_then(|s| worn(s, slot)) else { continue };
            let kind = if state.is_baby { "humanoid_baby" } else if slot == 1 { "humanoid_leggings" } else { "humanoid" };
            let model = &mut self.0[state.is_baby as usize][slot];
            for (i, (name, color)) in passes(material).into_iter().enumerate() {
                model.foil = i == 0 && armor[slot].as_ref().is_some_and(Stack::has_foil);
                submit(model as &mut dyn EntityModel, texture(kind, &name), color);
            }
        }
    }
}

/// 把一个摆好姿势的零件树的面用世界画图接口画出来。`size` 是贴图多大（像素），`shift` 是贴图坐标往哪滑（一张图是 1）；
/// 没有 `light` 的全亮。
#[allow(clippy::too_many_arguments)]
pub fn draw_model(g: &mut dyn WorldGraphics, part: &ModelPart, size: [f32; 2], pose: Mat4, texture: WorldTexture, color: [f32; 4], light: Option<Light>, shift: [f32; 2], translucent: bool) {
    draw_layer(g, part, size, pose, texture, color, light, shift, translucent, false);
}

#[allow(clippy::too_many_arguments)]
fn draw_layer(g: &mut dyn WorldGraphics, part: &ModelPart, size: [f32; 2], pose: Mat4, texture: WorldTexture, color: [f32; 4], light: Option<Light>, shift: [f32; 2], translucent: bool, foil: bool) {
    let at = pose
        * Mat4::from_translation(Vec3::new(part.x, part.y, part.z) / 16.0)
        * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, part.z_rot, part.y_rot, part.x_rot))
        * Mat4::from_scale(Vec3::new(part.x_scale, part.y_scale, part.z_scale));
    for cube in &part.cubes {
        for (corners, uv) in modapi::client::model::cube_polygons(cube) {
            let corners = corners.map(|c| at.transform_point3(Vec3::from(c) / 16.0));
            let uv = uv.map(|[u, v]| [u / size[0] + shift[0], v / size[1] + shift[1]]);
            let q = WorldQuad { corners, uv, texture: Some(texture), color, light, translucent };
            if foil { g.armor_foil_face(&q) } else { g.face(&q) }
        }
    }
    for (_, c) in part.children() {
        draw_layer(g, c, size, at, texture, color, light, shift, translucent, foil);
    }
}

fn posed(part: &mut ModelPart, name: &str, p: &Pose) {
    if let Ok(c) = part.get_child_mut(name) {
        (c.x, c.y, c.z, c.x_rot, c.y_rot, c.z_rot) = (p.x, p.y, p.z, p.x_rot, p.y_rot, p.z_rot);
    }
}

fn pose_all(root: &mut ModelPart, m: &HumanoidPose) {
    for (name, p) in [("head", &m.head), ("body", &m.body), ("right_arm", &m.right_arm), ("left_arm", &m.left_arm), ("right_leg", &m.right_leg), ("left_leg", &m.left_leg)] {
        posed(root, name, p);
    }
}

pub fn register(r: &mut Registrar) {
    for (slot, name) in LAYERS.iter().enumerate() {
        r.register_layer_definition(layer(&format!("humanoid_armor/{name}"), "main"), move || create_adult(slot, false));
        r.register_layer_definition(layer(&format!("zombie_villager_armor/{name}"), "main"), move || create_adult(slot, true));
        // 尸壳大一圈，盔甲也大一圈；小的一样大
        r.register_layer_definition(layer(&format!("husk_armor/{name}"), "main"), move || create_adult(slot, false).apply(&super::humanoid::HUSK_SCALE));
        r.register_layer_definition(layer(&format!("humanoid_baby_armor/{name}"), "main"), move || create_baby(slot));
    }
    let mut world = Vec::new();
    for name in materials().map(|m| texture_name(m.name)).chain(["leather_overlay"]) {
        for kind in ["humanoid", "humanoid_leggings"].into_iter().filter(|k| has_texture(k, name)) {
            world.push(((kind, name), r.register_world_texture(&format!("entity/equipment/{kind}/{name}"))));
        }
    }
    let models: [ModelPart; 4] = std::array::from_fn(|slot| create_adult(slot, false).bake_root());
    r.register_worn_layer(move |g, ctx| {
        for slot in ORDER {
            if !(if slot == 3 { ctx.head } else { ctx.body }) {
                continue;
            }
            let Some(material) = ctx.armor[slot].as_ref().and_then(|s| worn(s, slot)) else { continue };
            let mut root = models[slot].clone();
            pose_all(&mut root, ctx.model);
            let kind = if slot == 1 { "humanoid_leggings" } else { "humanoid" };
            for (i, (name, [red, green, blue])) in passes(material).into_iter().enumerate() {
                let Some((_, tex)) = world.iter().find(|(k, _)| *k == (kind, name.as_str())) else { continue };
                let foil = i == 0 && ctx.armor[slot].as_ref().is_some_and(Stack::has_foil);
                draw_layer(g, &root, [64.0, 32.0], ctx.pose, *tex, [red, green, blue, 1.0], Some(ctx.light), [0.0; 2], false, foil);
            }
        }
    });
}
