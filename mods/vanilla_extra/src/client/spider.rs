//! 蜘蛛的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/monster/spider/SpiderModel.java、renderer/entity/{SpiderRenderer,CaveSpiderRenderer}.java、
//! layers/SpiderEyesLayer.java

use super::{RAD, layer, mc};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRenderersRegistrar, LivingEntityRenderState};
use glam::Mat4;
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, MeshScaling, ModelPart, PartPose, mth_cos, mth_sin};
use modapi::{EntityKey, Identifier, Registrar};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, FRAC_PI_8, PI};

/// 四对腿：名字、z、偏航、侧倾（右边的；左边的反过来），走路时差多少相位。
const LEGS: [(&str, f32, f32, f32, f32); 4] = [
    ("hind_leg", 2.0, FRAC_PI_4, -FRAC_PI_4, 0.0),
    ("middle_hind_leg", 1.0, FRAC_PI_8, -0.58119464, PI),
    ("middle_front_leg", 0.0, -FRAC_PI_8, -0.58119464, FRAC_PI_2),
    ("front_leg", -1.0, -FRAC_PI_4, -FRAC_PI_4, PI * 1.5),
];

pub struct SpiderModel(ModelPart);

pub fn create_spider_body_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    root.add_or_replace_child("head", cube(32, 4).add_box(-4.0, -4.0, -8.0, 8.0, 8.0, 8.0), PartPose::offset(0.0, 15.0, -3.0));
    root.add_or_replace_child("body0", cube(0, 0).add_box(-3.0, -3.0, -3.0, 6.0, 6.0, 6.0), PartPose::offset(0.0, 15.0, 0.0));
    root.add_or_replace_child("body1", cube(0, 12).add_box(-5.0, -4.0, -6.0, 10.0, 8.0, 12.0), PartPose::offset(0.0, 15.0, 9.0));
    for (name, z, y_rot, z_rot, _) in LEGS {
        root.add_or_replace_child(&format!("right_{name}"), cube(18, 0).add_box(-15.0, -1.0, -1.0, 16.0, 2.0, 2.0), PartPose::offset_and_rotation(-4.0, 15.0, z, 0.0, y_rot, z_rot));
        root.add_or_replace_child(&format!("left_{name}"), cube(18, 0).mirror().add_box(-1.0, -1.0, -1.0, 16.0, 2.0, 2.0), PartPose::offset_and_rotation(4.0, 15.0, z, 0.0, -y_rot, -z_rot));
    }
    LayerDefinition::create(mesh, 64, 32)
}

impl EntityModel for SpiderModel {
    fn root(&self) -> &ModelPart {
        &self.0
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.0
    }
    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        if let Ok(head) = self.0.get_child_mut("head") {
            (head.y_rot, head.x_rot) = (s.y_rot * RAD, s.x_rot * RAD);
        }
        let pos = s.walk_animation_pos * 0.6662;
        for (name, _, _, _, phase) in LEGS {
            let swing = -(mth_cos(pos * 2.0 + phase) * 0.4) * s.walk_animation_speed;
            let step = (mth_sin(pos + phase) * 0.4).abs() * s.walk_animation_speed;
            for (side, k) in [("right", 1.0), ("left", -1.0)] {
                if let Ok(leg) = self.0.get_child_mut(&format!("{side}_{name}")) {
                    leg.y_rot += swing * k;
                    leg.z_rot += step * k;
                }
            }
        }
    }
}

/// 洞穴蜘蛛是缩到七成的蜘蛛。
struct SpiderRenderer {
    model: SpiderModel,
    texture: &'static str,
    shadow: f32,
}

impl EntityRenderer for SpiderRenderer {
    fn textures(&self) -> Vec<Identifier> {
        vec![mc(self.texture), mc("textures/entity/spider/spider_eyes.png")]
    }
    fn get_texture_location(&self, _: &LivingEntityRenderState) -> Identifier {
        mc(self.texture)
    }
    fn model(&mut self, _: &LivingEntityRenderState) -> &mut dyn EntityModel {
        &mut self.model
    }
    fn shadow_radius(&self) -> f32 {
        self.shadow
    }
    fn eyes_layer(&self, _: &LivingEntityRenderState) -> Option<Identifier> {
        Some(mc("textures/entity/spider/spider_eyes.png"))
    }
    /// `getFlipDegrees` 是 180：死了翻成肚皮朝上。引擎已经转了 90 度的那一份，这里再转一份。
    fn setup_rotations(&self, s: &LivingEntityRenderState) -> Mat4 {
        let fall = if s.death_time > 0.0 { ((s.death_time - 1.0) / 20.0 * 1.6).max(0.0).sqrt().min(1.0) } else { 0.0 };
        Mat4::from_rotation_z(fall * 90.0 * RAD)
    }
}

pub fn register(r: &mut Registrar, spider: EntityKey, cave: EntityKey) {
    r.register_layer_definition(layer("spider", "main"), create_spider_body_layer);
    r.register_layer_definition(layer("cave_spider", "main"), || create_spider_body_layer().apply(&MeshScaling(0.7)));
    for (key, name, texture, shadow) in [(spider, "spider", "textures/entity/spider/spider.png", 0.8), (cave, "cave_spider", "textures/entity/spider/cave_spider.png", 0.56)] {
        r.register_entity_renderer(key, move |ctx| Ok(Box::new(SpiderRenderer { model: SpiderModel(ctx.bake_layer(&layer(name, "main"))?), texture, shadow })));
    }
}
