//! 鳕鱼、鲑鱼、热带鱼、河豚的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/animal/fish/{CodModel,SalmonModel,TropicalFishSmallModel,TropicalFishLargeModel,PufferfishSmallModel,PufferfishMidModel,PufferfishBigModel}.java、
//! renderer/entity/{CodRenderer,SalmonRenderer,TropicalFishRenderer,PufferfishRenderer}.java、layers/TropicalFishPatternLayer.java、LayerDefinitions.java

use super::{layer, mc};
use crate::fish::{FishData, PATTERNS, SALMON, unpack_variant};
use glam::{Mat4, Vec3};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRenderersRegistrar, LayerSubmit, LivingEntityRenderState, dye_color};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, MeshScaling, ModelPart, PartPose};
use modapi::{EntityKey, Identifier, Mob, Registrar};
use std::f32::consts::FRAC_PI_4;

fn cube(u: i32, v: i32) -> CubeListBuilder {
    CubeListBuilder::create().tex_offs(u, v)
}

fn at(x: f32, y: f32, z: f32) -> PartPose {
    PartPose::offset(x, y, z)
}

fn turned(x: f32, y: f32, z: f32, x_rot: f32, y_rot: f32, z_rot: f32) -> PartPose {
    PartPose::offset_and_rotation(x, y, z, x_rot, y_rot, z_rot)
}

pub fn cod_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    root.add_or_replace_child("body", cube(0, 0).add_box(-1.0, -2.0, 0.0, 2.0, 4.0, 7.0), at(0.0, 22.0, 0.0));
    root.add_or_replace_child("head", cube(11, 0).add_box(-1.0, -2.0, -3.0, 2.0, 4.0, 3.0), at(0.0, 22.0, 0.0));
    root.add_or_replace_child("nose", cube(0, 0).add_box(-1.0, -2.0, -1.0, 2.0, 3.0, 1.0), at(0.0, 22.0, -3.0));
    root.add_or_replace_child("right_fin", cube(22, 1).add_box(-2.0, 0.0, -1.0, 2.0, 0.0, 2.0), turned(-1.0, 23.0, 0.0, 0.0, 0.0, -FRAC_PI_4));
    root.add_or_replace_child("left_fin", cube(22, 4).add_box(0.0, 0.0, -1.0, 2.0, 0.0, 2.0), turned(1.0, 23.0, 0.0, 0.0, 0.0, FRAC_PI_4));
    root.add_or_replace_child("tail_fin", cube(22, 3).add_box(0.0, -2.0, 0.0, 0.0, 4.0, 4.0), at(0.0, 22.0, 7.0));
    root.add_or_replace_child("top_fin", cube(20, -6).add_box(0.0, -1.0, -1.0, 0.0, 1.0, 6.0), at(0.0, 20.0, 0.0));
    LayerDefinition::create(mesh, 32, 32)
}

pub fn salmon_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let front = root.add_or_replace_child("body_front", cube(0, 0).add_box(-1.5, -2.5, 0.0, 3.0, 5.0, 8.0), at(0.0, 20.0, -7.2));
    front.add_or_replace_child("top_front_fin", cube(2, 1).add_box(0.0, 0.0, 0.0, 0.0, 2.0, 3.0), at(0.0, -4.5, 5.0));
    let back = root.add_or_replace_child("body_back", cube(0, 13).add_box(-1.5, -2.5, 0.0, 3.0, 5.0, 8.0), at(0.0, 20.0, 0.800_000_2));
    back.add_or_replace_child("back_fin", cube(20, 10).add_box(0.0, -2.5, 0.0, 0.0, 5.0, 6.0), at(0.0, 0.0, 8.0));
    back.add_or_replace_child("top_back_fin", cube(0, 2).add_box(0.0, 0.0, 0.0, 0.0, 2.0, 4.0), at(0.0, -4.5, -1.0));
    root.add_or_replace_child("head", cube(22, 0).add_box(-1.0, -2.0, -3.0, 2.0, 4.0, 3.0), at(0.0, 20.0, -7.2));
    root.add_or_replace_child("right_fin", cube(-4, 0).add_box(-2.0, 0.0, 0.0, 2.0, 0.0, 2.0), turned(-1.5, 21.5, -7.2, 0.0, 0.0, -FRAC_PI_4));
    root.add_or_replace_child("left_fin", cube(0, 0).add_box(0.0, 0.0, 0.0, 2.0, 0.0, 2.0), turned(1.5, 21.5, -7.2, 0.0, 0.0, FRAC_PI_4));
    LayerDefinition::create(mesh, 32, 32)
}

/// `TropicalFishSmallModel.createBodyLayer(g)`；花纹那一层外扩 0.008。
pub fn tropical_small_layer(g: f32) -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    root.add_or_replace_child("body", cube(0, 0).add_box_grown(-1.0, -1.5, -3.0, 2.0, 3.0, 6.0, g), at(0.0, 22.0, 0.0));
    root.add_or_replace_child("tail", cube(22, -6).add_box_grown(0.0, -1.5, 0.0, 0.0, 3.0, 6.0, g), at(0.0, 22.0, 3.0));
    root.add_or_replace_child("right_fin", cube(2, 16).add_box_grown(-2.0, -1.0, 0.0, 2.0, 2.0, 0.0, g), turned(-1.0, 22.5, 0.0, 0.0, FRAC_PI_4, 0.0));
    root.add_or_replace_child("left_fin", cube(2, 12).add_box_grown(0.0, -1.0, 0.0, 2.0, 2.0, 0.0, g), turned(1.0, 22.5, 0.0, 0.0, -FRAC_PI_4, 0.0));
    root.add_or_replace_child("top_fin", cube(10, -5).add_box_grown(0.0, -3.0, 0.0, 0.0, 3.0, 6.0, g), at(0.0, 20.5, -3.0));
    LayerDefinition::create(mesh, 32, 32)
}

pub fn tropical_large_layer(g: f32) -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    root.add_or_replace_child("body", cube(0, 20).add_box_grown(-1.0, -3.0, -3.0, 2.0, 6.0, 6.0, g), at(0.0, 19.0, 0.0));
    root.add_or_replace_child("tail", cube(21, 16).add_box_grown(0.0, -3.0, 0.0, 0.0, 6.0, 5.0, g), at(0.0, 19.0, 3.0));
    root.add_or_replace_child("right_fin", cube(2, 16).add_box_grown(-2.0, 0.0, 0.0, 2.0, 2.0, 0.0, g), turned(-1.0, 20.0, 0.0, 0.0, FRAC_PI_4, 0.0));
    root.add_or_replace_child("left_fin", cube(2, 12).add_box_grown(0.0, 0.0, 0.0, 2.0, 2.0, 0.0, g), turned(1.0, 20.0, 0.0, 0.0, -FRAC_PI_4, 0.0));
    root.add_or_replace_child("top_fin", cube(20, 11).add_box_grown(0.0, -4.0, 0.0, 0.0, 4.0, 6.0, g), at(0.0, 16.0, -3.0));
    root.add_or_replace_child("bottom_fin", cube(20, 21).add_box_grown(0.0, 0.0, 0.0, 0.0, 4.0, 6.0, g), at(0.0, 22.0, -3.0));
    LayerDefinition::create(mesh, 32, 32)
}

pub fn puffer_small_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    root.add_or_replace_child("body", cube(0, 27).add_box(-1.5, -2.0, -1.5, 3.0, 2.0, 3.0), at(0.0, 23.0, 0.0));
    root.add_or_replace_child("right_eye", cube(24, 6).add_box(-1.5, 0.0, -1.5, 1.0, 1.0, 1.0), at(0.0, 20.0, 0.0));
    root.add_or_replace_child("left_eye", cube(28, 6).add_box(0.5, 0.0, -1.5, 1.0, 1.0, 1.0), at(0.0, 20.0, 0.0));
    root.add_or_replace_child("back_fin", cube(-3, 0).add_box(-1.5, 0.0, 0.0, 3.0, 0.0, 3.0), at(0.0, 22.0, 1.5));
    root.add_or_replace_child("right_fin", cube(25, 0).add_box(-1.0, 0.0, 0.0, 1.0, 0.0, 2.0), at(-1.5, 22.0, -1.5));
    root.add_or_replace_child("left_fin", cube(25, 0).add_box(0.0, 0.0, 0.0, 1.0, 0.0, 2.0), at(1.5, 22.0, -1.5));
    LayerDefinition::create(mesh, 32, 32)
}

pub fn puffer_mid_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let q = FRAC_PI_4;
    root.add_or_replace_child("body", cube(12, 22).add_box(-2.5, -5.0, -2.5, 5.0, 5.0, 5.0), at(0.0, 22.0, 0.0));
    root.add_or_replace_child("right_blue_fin", cube(24, 0).add_box(-2.0, 0.0, 0.0, 2.0, 0.0, 2.0), at(-2.5, 18.0, -1.5));
    root.add_or_replace_child("left_blue_fin", cube(24, 3).add_box(0.0, 0.0, 0.0, 2.0, 0.0, 2.0), at(2.5, 18.0, -1.5));
    root.add_or_replace_child("top_front_fin", cube(19, 17).add_box(-2.5, -1.0, 0.0, 5.0, 1.0, 0.0), turned(0.0, 17.0, -2.5, q, 0.0, 0.0));
    root.add_or_replace_child("top_back_fin", cube(11, 17).add_box(-2.5, -1.0, 0.0, 5.0, 1.0, 0.0), turned(0.0, 17.0, 2.5, -q, 0.0, 0.0));
    root.add_or_replace_child("right_front_fin", cube(5, 17).add_box(-1.0, -5.0, 0.0, 1.0, 5.0, 0.0), turned(-2.5, 22.0, -2.5, 0.0, -q, 0.0));
    root.add_or_replace_child("right_back_fin", cube(9, 17).add_box(-1.0, -5.0, 0.0, 1.0, 5.0, 0.0), turned(-2.5, 22.0, 2.5, 0.0, q, 0.0));
    root.add_or_replace_child("left_back_fin", cube(1, 17).add_box(0.0, -5.0, 0.0, 1.0, 5.0, 0.0), turned(2.5, 22.0, 2.5, 0.0, -q, 0.0));
    root.add_or_replace_child("left_front_fin", cube(1, 17).add_box(0.0, -5.0, 0.0, 1.0, 5.0, 0.0), turned(2.5, 22.0, -2.5, 0.0, q, 0.0));
    root.add_or_replace_child("bottom_back_fin", cube(18, 20).add_box(0.0, 0.0, 0.0, 5.0, 1.0, 0.0), turned(-2.5, 22.0, 2.5, q, 0.0, 0.0));
    root.add_or_replace_child("bottom_front_fin", cube(17, 19).add_box(-2.5, 0.0, 0.0, 5.0, 1.0, 1.0), turned(0.0, 22.0, -2.5, -q, 0.0, 0.0));
    LayerDefinition::create(mesh, 32, 32)
}

pub fn puffer_big_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let q = FRAC_PI_4;
    root.add_or_replace_child("body", cube(0, 0).add_box(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0), at(0.0, 22.0, 0.0));
    root.add_or_replace_child("right_blue_fin", cube(24, 0).add_box(-2.0, 0.0, -1.0, 2.0, 1.0, 2.0), at(-4.0, 15.0, -2.0));
    root.add_or_replace_child("left_blue_fin", cube(24, 3).add_box(0.0, 0.0, -1.0, 2.0, 1.0, 2.0), at(4.0, 15.0, -2.0));
    root.add_or_replace_child("top_front_fin", cube(15, 17).add_box(-4.0, -1.0, 0.0, 8.0, 1.0, 0.0), turned(0.0, 14.0, -4.0, q, 0.0, 0.0));
    root.add_or_replace_child("top_middle_fin", cube(14, 16).add_box(-4.0, -1.0, 0.0, 8.0, 1.0, 1.0), at(0.0, 14.0, 0.0));
    root.add_or_replace_child("top_back_fin", cube(23, 18).add_box(-4.0, -1.0, 0.0, 8.0, 1.0, 0.0), turned(0.0, 14.0, 4.0, -q, 0.0, 0.0));
    root.add_or_replace_child("right_front_fin", cube(5, 17).add_box(-1.0, -8.0, 0.0, 1.0, 8.0, 0.0), turned(-4.0, 22.0, -4.0, 0.0, -q, 0.0));
    root.add_or_replace_child("left_front_fin", cube(1, 17).add_box(0.0, -8.0, 0.0, 1.0, 8.0, 0.0), turned(4.0, 22.0, -4.0, 0.0, q, 0.0));
    root.add_or_replace_child("bottom_front_fin", cube(15, 20).add_box(-4.0, 0.0, 0.0, 8.0, 1.0, 0.0), turned(0.0, 22.0, -4.0, -q, 0.0, 0.0));
    root.add_or_replace_child("bottom_middle_fin", cube(15, 20).add_box(-4.0, 0.0, 0.0, 8.0, 1.0, 0.0), at(0.0, 22.0, 0.0));
    root.add_or_replace_child("bottom_back_fin", cube(15, 20).add_box(-4.0, 0.0, 0.0, 8.0, 1.0, 0.0), turned(0.0, 22.0, 4.0, q, 0.0, 0.0));
    root.add_or_replace_child("right_back_fin", cube(9, 17).add_box(-1.0, -8.0, 0.0, 1.0, 8.0, 0.0), turned(-4.0, 22.0, 4.0, 0.0, q, 0.0));
    root.add_or_replace_child("left_back_fin", cube(9, 17).add_box(0.0, -8.0, 0.0, 1.0, 8.0, 0.0), turned(4.0, 22.0, 4.0, 0.0, -q, 0.0));
    LayerDefinition::create(mesh, 32, 32)
}

/// 怎么动：哪个零件摆尾、摆多大；河豚拍两边的鳍。
#[derive(Clone, Copy)]
enum Swing {
    /// 零件名、幅度、离了水幅度乘多少、快多少。
    Tail(&'static str, f32, f32, f32),
    Fins(&'static str, &'static str),
}

struct FishModel(ModelPart, Swing);

impl EntityModel for FishModel {
    fn root(&self) -> &ModelPart {
        &self.0
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.0
    }
    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        match self.1 {
            Swing::Tail(part, amount, more, faster) => {
                let (more, faster) = if s.is_in_water { (1.0, 1.0) } else { (more, faster) };
                if let Ok(p) = self.0.get_child_mut(part) {
                    p.y_rot = -more * amount * (faster * 0.6 * s.age_in_ticks).sin();
                }
            }
            Swing::Fins(right, left) => {
                let a = -0.2 + 0.4 * (s.age_in_ticks * 0.2).sin();
                for (name, a) in [(right, a), (left, -a)] {
                    if let Ok(p) = self.0.get_child_mut(name) {
                        p.z_rot = a;
                    }
                }
            }
        }
    }
}

/// 画的时候要知道的：`FishData` 的 `variant`、`puff`。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    variant: i32,
    puff: i32,
}

#[derive(Clone, Copy, PartialEq)]
enum Fish {
    Cod,
    Salmon,
    Tropical,
    Puffer,
}

/// 四种鱼共用的渲染器。`models`：鲑鱼是小中大，热带鱼是小身子、大身子，河豚是三档。
struct FishRenderer {
    fish: Fish,
    models: Vec<FishModel>,
    /// 热带鱼的花纹那一层，次序和 `models` 一样。
    patterns: Vec<FishModel>,
}

fn state(s: &LivingEntityRenderState) -> State {
    s.data.get().copied().unwrap_or_default()
}

/// 热带鱼是不是大身子的（`Pattern.base`），花纹的贴图。
fn pattern(variant: i32) -> (usize, Identifier) {
    let p = unpack_variant(variant).0;
    let large = (p & 0xFF) as usize;
    (large, mc(&format!("textures/entity/fish/tropical_{}_pattern_{}.png", ["a", "b"][large], (p >> 8) + 1)))
}

fn png(name: &str) -> Identifier {
    mc(&format!("textures/entity/fish/{name}.png"))
}

impl FishRenderer {
    fn which(&self, s: State) -> usize {
        match self.fish {
            Fish::Cod => 0,
            Fish::Salmon => s.variant.clamp(0, 2) as usize,
            Fish::Tropical => pattern(s.variant).0,
            Fish::Puffer => s.puff.clamp(0, 2) as usize,
        }
    }
}

impl EntityRenderer for FishRenderer {
    fn textures(&self) -> Vec<Identifier> {
        match self.fish {
            Fish::Cod => vec![png("cod")],
            Fish::Salmon => vec![png("salmon")],
            Fish::Tropical => [png("tropical_a"), png("tropical_b")].into_iter().chain(PATTERNS.iter().map(|p| pattern(p.1).1)).collect(),
            Fish::Puffer => vec![png("pufferfish")],
        }
    }
    fn extract_render_state(&mut self, mob: &Mob, s: &mut LivingEntityRenderState, _: f32) {
        if let Some(d) = mob.data::<FishData>() {
            s.data.set(State { variant: d.variant, puff: d.puff });
        }
    }
    fn get_texture_location(&self, s: &LivingEntityRenderState) -> Identifier {
        match self.fish {
            Fish::Cod => png("cod"),
            Fish::Salmon => png("salmon"),
            Fish::Tropical => png(["tropical_a", "tropical_b"][self.which(state(s))]),
            Fish::Puffer => png("pufferfish"),
        }
    }
    fn model(&mut self, s: &LivingEntityRenderState) -> &mut dyn EntityModel {
        let i = self.which(state(s));
        &mut self.models[i]
    }
    fn model_tint(&self, s: &LivingEntityRenderState) -> [f32; 3] {
        if self.fish == Fish::Tropical { dye_color(unpack_variant(state(s).variant).1 as u8) } else { [1.0; 3] }
    }
    /// `TropicalFishPatternLayer`
    fn submit_layers(&mut self, s: &LivingEntityRenderState, submit: &mut LayerSubmit) {
        let v = state(s).variant;
        let (large, texture) = pattern(v);
        if let Some(m) = self.patterns.get_mut(large) {
            submit(m, texture, dye_color(unpack_variant(v).2 as u8));
        }
    }
    fn shadow_radius(&self) -> f32 {
        match self.fish {
            Fish::Cod => 0.3,
            Fish::Salmon => 0.4,
            Fish::Tropical => 0.15,
            Fish::Puffer => 0.2,
        }
    }
    fn setup_rotations(&self, s: &LivingEntityRenderState) -> Mat4 {
        let t = s.age_in_ticks;
        let (more, faster, aside) = match self.fish {
            Fish::Puffer => return Mat4::from_translation(Vec3::Y * (t * 0.05).cos() * 0.08),
            Fish::Salmon if !s.is_in_water => (1.3, 1.7, Vec3::new(0.2, 0.1, 0.0)),
            Fish::Cod => (1.0, 1.0, Vec3::new(0.1, 0.1, -0.1)),
            _ => (1.0, 1.0, Vec3::new(0.2, 0.1, 0.0)),
        };
        let sway = Mat4::from_rotation_y((more * 4.3 * (faster * 0.6 * t).sin()).to_radians());
        if s.is_in_water { sway } else { sway * Mat4::from_translation(aside) * Mat4::from_rotation_z(90f32.to_radians()) }
    }
}

/// 几种鱼的实体类型。
pub struct Keys {
    pub cod: EntityKey,
    pub pufferfish: EntityKey,
    pub salmon: EntityKey,
    pub tropical_fish: EntityKey,
}

pub fn register(r: &mut Registrar, k: &Keys) {
    r.register_layer_definition(layer("cod", "main"), cod_layer);
    r.register_layer_definition(layer("salmon_small", "main"), || salmon_layer().apply(&MeshScaling(SALMON[0].1 as f32)));
    r.register_layer_definition(layer("salmon", "main"), salmon_layer);
    r.register_layer_definition(layer("salmon_large", "main"), || salmon_layer().apply(&MeshScaling(SALMON[2].1 as f32)));
    r.register_layer_definition(layer("tropical_fish_small", "main"), || tropical_small_layer(0.0));
    r.register_layer_definition(layer("tropical_fish_large", "main"), || tropical_large_layer(0.0));
    r.register_layer_definition(layer("tropical_fish_small", "pattern"), || tropical_small_layer(0.008));
    r.register_layer_definition(layer("tropical_fish_large", "pattern"), || tropical_large_layer(0.008));
    r.register_layer_definition(layer("pufferfish_small", "main"), puffer_small_layer);
    r.register_layer_definition(layer("pufferfish_medium", "main"), puffer_mid_layer);
    r.register_layer_definition(layer("pufferfish_big", "main"), puffer_big_layer);

    let tail = Swing::Tail("tail", 0.45, 1.5, 1.0);
    let fins = Swing::Fins("right_blue_fin", "left_blue_fin");
    type Parts = &'static [(&'static str, &'static str)];
    let mut add = |key, fish, parts: Parts, swings: [Swing; 3], patterns: Parts| {
        r.register_entity_renderer(key, move |ctx| {
            let mut bake = |parts: Parts| parts.iter().zip(swings).map(|(&(name, part), s)| Ok(FishModel(ctx.bake_layer(&layer(name, part))?, s))).collect::<Result<Vec<_>, String>>();
            Ok(Box::new(FishRenderer { fish, models: bake(parts)?, patterns: bake(patterns)? }))
        });
    };
    add(k.cod, Fish::Cod, &[("cod", "main")], [Swing::Tail("tail_fin", 0.45, 1.5, 1.0); 3], &[]);
    add(k.salmon, Fish::Salmon, &[("salmon_small", "main"), ("salmon", "main"), ("salmon_large", "main")], [Swing::Tail("body_back", 0.25, 1.3, 1.7); 3], &[]);
    add(
        k.tropical_fish,
        Fish::Tropical,
        &[("tropical_fish_small", "main"), ("tropical_fish_large", "main")],
        [tail; 3],
        &[("tropical_fish_small", "pattern"), ("tropical_fish_large", "pattern")],
    );
    add(k.pufferfish, Fish::Puffer, &[("pufferfish_small", "main"), ("pufferfish_medium", "main"), ("pufferfish_big", "main")], [Swing::Fins("right_fin", "left_fin"), fins, fins], &[]);
}
