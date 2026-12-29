//! 北极熊的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/QuadrupedModel.java、model/animal/polarbear/{PolarBearModel,BabyPolarBearModel}.java、
//! renderer/entity/PolarBearRenderer.java

use super::{RAD, layer, mc};
use crate::polar_bear::PolarBearData;
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, MeshScaling, ModelPart, PartPose};
use modapi::{EntityKey, Identifier, Mob, Registrar};
use std::f32::consts::{FRAC_PI_2, PI};

fn cube(u: i32, v: i32) -> CubeListBuilder {
    CubeListBuilder::create().tex_offs(u, v)
}

pub fn adult_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let head = cube(0, 0).add_box(-3.5, -3.0, -3.0, 7.0, 7.0, 7.0).tex_offs(0, 44).add_box(-2.5, 1.0, -6.0, 5.0, 3.0, 3.0);
    let head = head.tex_offs(26, 0).add_box(-4.5, -4.0, -1.0, 2.0, 2.0, 1.0).mirror().add_box(2.5, -4.0, -1.0, 2.0, 2.0, 1.0);
    root.add_or_replace_child("head", head, PartPose::offset(0.0, 10.0, -16.0));
    let body = cube(0, 19).add_box(-5.0, -13.0, -7.0, 14.0, 14.0, 11.0).tex_offs(39, 0).add_box(-4.0, -25.0, -7.0, 12.0, 12.0, 10.0);
    root.add_or_replace_child("body", body, PartPose::offset_and_rotation(-2.0, 9.0, 12.0, FRAC_PI_2, 0.0, 0.0));
    for (name, x) in [("right_hind_leg", -4.5), ("left_hind_leg", 4.5)] {
        root.add_or_replace_child(name, cube(50, 22).add_box(-2.0, 0.0, -2.0, 4.0, 10.0, 8.0), PartPose::offset(x, 14.0, 6.0));
    }
    for (name, x) in [("right_front_leg", -3.5), ("left_front_leg", 3.5)] {
        root.add_or_replace_child(name, cube(50, 40).add_box(-2.0, 0.0, -2.0, 4.0, 10.0, 6.0), PartPose::offset(x, 14.0, -8.0));
    }
    LayerDefinition::create(mesh, 128, 64).apply(&MeshScaling(1.2))
}

pub fn baby_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    root.add_or_replace_child("body", cube(0, 9).add_box(-4.0, -3.5, -6.0, 8.0, 7.0, 12.0), PartPose::offset(0.0, 17.5, 0.0));
    let head = cube(0, 0).add_box(-3.0, -2.625, -4.25, 6.0, 5.0, 4.0).tex_offs(20, 3).add_box(-2.0, 0.375, -6.25, 4.0, 2.0, 2.0);
    let head = head.tex_offs(20, 0).add_box(-4.0, -3.625, -2.75, 2.0, 2.0, 1.0).tex_offs(26, 0).add_box(2.0, -3.625, -2.75, 2.0, 2.0, 1.0);
    root.add_or_replace_child("head", head, PartPose::offset(0.0, 18.625, -5.75));
    for (name, u, v, x, z) in [("right_hind_leg", 0, 34, -2.5, 4.5), ("left_hind_leg", 12, 34, 2.5, 4.5), ("right_front_leg", 0, 28, -2.5, -4.5), ("left_front_leg", 12, 28, 2.5, -4.5)] {
        root.add_or_replace_child(name, cube(u, v).add_box(-1.5, -0.5, -1.5, 3.0, 3.0, 3.0), PartPose::offset(x, 21.5, z));
    }
    LayerDefinition::create(mesh, 64, 64)
}

/// `QuadrupedModel.setupAnim`：头跟着看，四条腿对角摆。
pub fn quadruped_anim(root: &mut ModelPart, s: &LivingEntityRenderState) {
    if let Ok(p) = root.get_child_mut("head") {
        (p.x_rot, p.y_rot) = (s.x_rot * RAD, s.y_rot * RAD);
    }
    let swing = |phase: f32| (s.walk_animation_pos * 0.6662 + phase).cos() * 1.4 * s.walk_animation_speed;
    for (name, phase) in [("right_hind_leg", 0.0), ("left_hind_leg", PI), ("right_front_leg", PI), ("left_front_leg", 0.0)] {
        if let Ok(p) = root.get_child_mut(name) {
            p.x_rot = swing(phase);
        }
    }
}

/// `PolarBearRenderState.standScale`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct StandScale(f32);

struct PolarBearModel(ModelPart);

impl EntityModel for PolarBearModel {
    fn root(&self) -> &ModelPart {
        &self.0
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.0
    }
    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        quadruped_anim(&mut self.0, s);
        let scale = s.data.get::<StandScale>().map_or(0.0, |s| s.0);
        let (stand, age) = (scale * scale, s.age_scale);
        if let Ok(p) = self.0.get_child_mut("body") {
            p.x_rot -= stand * PI * 0.35;
            p.y += stand * age * 2.0;
        }
        for name in ["right_front_leg", "left_front_leg"] {
            if let Ok(p) = self.0.get_child_mut(name) {
                p.y -= stand * age * 20.0;
                p.z += stand * age * 4.0;
                p.x_rot -= stand * PI * 0.45;
            }
        }
        if let Ok(p) = self.0.get_child_mut("head") {
            p.y -= stand * 24.0;
            p.z += stand * 13.0;
            p.x_rot += stand * PI * 0.15;
        }
    }
}

struct PolarBearRenderer {
    adult: PolarBearModel,
    baby: PolarBearModel,
}

fn png(baby: bool) -> Identifier {
    mc(if baby { "textures/entity/bear/polarbear_baby.png" } else { "textures/entity/bear/polarbear.png" })
}

impl EntityRenderer for PolarBearRenderer {
    fn textures(&self) -> Vec<Identifier> {
        vec![png(false), png(true)]
    }
    fn extract_render_state(&mut self, mob: &Mob, s: &mut LivingEntityRenderState, pt: f32) {
        // getStandingAnimationScale
        let [old, now] = mob.data::<PolarBearData>().map_or([0.0; 2], |d| d.stand.map(f32::from));
        s.data.set(StandScale((old + (now - old) * pt) / 6.0));
    }
    fn get_texture_location(&self, s: &LivingEntityRenderState) -> Identifier {
        png(s.is_baby)
    }
    fn model(&mut self, s: &LivingEntityRenderState) -> &mut dyn EntityModel {
        if s.is_baby { &mut self.baby } else { &mut self.adult }
    }
    fn shadow_radius(&self) -> f32 {
        0.9
    }
}

pub fn register(r: &mut Registrar, key: EntityKey) {
    r.register_layer_definition(layer("polar_bear", "main"), adult_layer);
    r.register_layer_definition(layer("polar_bear_baby", "main"), baby_layer);
    r.register_entity_renderer(key, |ctx| {
        Ok(Box::new(PolarBearRenderer { adult: PolarBearModel(ctx.bake_layer(&layer("polar_bear", "main"))?), baby: PolarBearModel(ctx.bake_layer(&layer("polar_bear_baby", "main"))?) }))
    });
}
