//! 鱿鱼、发光鱿鱼的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/animal/squid/SquidModel.java、renderer/entity/{SquidRenderer,GlowSquidRenderer}.java

use super::{RAD, layer, mc};
use crate::squid::SquidData;
use glam::{Mat4, Vec3};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, MeshScaling, ModelPart, PartPose};
use modapi::{EntityKey, Identifier, Mob, Registrar};
use std::f32::consts::{FRAC_PI_2, TAU};

const TENTACLES: [&str; 8] = ["tentacle0", "tentacle1", "tentacle2", "tentacle3", "tentacle4", "tentacle5", "tentacle6", "tentacle7"];

pub fn create_body_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    root.add_or_replace_child("body", CubeListBuilder::create().tex_offs(0, 0).add_box_grown(-6.0, -8.0, -6.0, 12.0, 16.0, 12.0, 0.02), PartPose::offset(0.0, 8.0, 0.0));
    for (i, name) in TENTACLES.into_iter().enumerate() {
        let a = i as f32 * TAU / 8.0;
        let tentacle = CubeListBuilder::create().tex_offs(48, 0).add_box(-1.0, 0.0, -1.0, 2.0, 18.0, 2.0);
        root.add_or_replace_child(name, tentacle, PartPose::offset_and_rotation(a.cos() * 5.0, 15.0, a.sin() * 5.0, 0.0, FRAC_PI_2 - a, 0.0));
    }
    LayerDefinition::create(mesh, 64, 32)
}

/// `SquidRenderState`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    tentacle_angle: f32,
    x_body_rot: f32,
    z_body_rot: f32,
    dark_ticks: i32,
}

fn state(s: &LivingEntityRenderState) -> State {
    s.data.get().copied().unwrap_or_default()
}

struct SquidModel(ModelPart);

impl EntityModel for SquidModel {
    fn root(&self) -> &ModelPart {
        &self.0
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.0
    }
    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        for name in TENTACLES {
            if let Ok(p) = self.0.get_child_mut(name) {
                p.x_rot = state(s).tentacle_angle;
            }
        }
    }
}

struct SquidRenderer {
    adult: SquidModel,
    baby: SquidModel,
    glow: bool,
}

impl SquidRenderer {
    fn png(&self, baby: bool) -> Identifier {
        mc(&format!("textures/entity/squid/{}squid{}.png", if self.glow { "glow_" } else { "" }, if baby { "_baby" } else { "" }))
    }
}

impl EntityRenderer for SquidRenderer {
    fn textures(&self) -> Vec<Identifier> {
        vec![self.png(false), self.png(true)]
    }
    fn extract_render_state(&mut self, mob: &Mob, s: &mut LivingEntityRenderState, pt: f32) {
        let Some(d) = mob.data::<SquidData>() else { return };
        let lerp = |[a, b]: [f32; 2]| a + (b - a) * pt;
        s.data.set(State { tentacle_angle: lerp(d.tentacle_angle), x_body_rot: lerp(d.x_body_rot), z_body_rot: lerp(d.z_body_rot), dark_ticks: d.dark_ticks });
    }
    fn get_texture_location(&self, s: &LivingEntityRenderState) -> Identifier {
        self.png(s.is_baby)
    }
    fn model(&mut self, s: &LivingEntityRenderState) -> &mut dyn EntityModel {
        if s.is_baby { &mut self.baby } else { &mut self.adult }
    }
    fn shadow_radius(&self) -> f32 {
        0.7
    }
    /// `setupRotations`：前面的抬高和朝向互不影响，朝向引擎已经转过了。
    fn setup_rotations(&self, s: &LivingEntityRenderState) -> Mat4 {
        let (up, down) = if s.is_baby { (0.25, -0.6) } else { (0.5, -1.2) };
        let d = state(s);
        Mat4::from_translation(Vec3::Y * up) * Mat4::from_rotation_x(d.x_body_rot * RAD) * Mat4::from_rotation_y(d.z_body_rot * RAD) * Mat4::from_translation(Vec3::Y * down)
    }
    /// `GlowSquidRenderer.getBlockLightLevel`：自己发光，挨了打先暗下去再慢慢亮回来。
    fn block_light_level(&self, s: &LivingEntityRenderState, block: f32) -> f32 {
        if !self.glow {
            return block;
        }
        let own = ((1.0 - state(s).dark_ticks as f32 / 10.0).clamp(0.0, 1.0) * 15.0).floor();
        block.max(own)
    }
}

pub fn register(r: &mut Registrar, squid: EntityKey, glow_squid: EntityKey) {
    for (key, name, baby, glow) in [(squid, "squid", "squid_baby", false), (glow_squid, "glow_squid", "glow_squid_baby", true)] {
        r.register_layer_definition(layer(name, "main"), create_body_layer);
        r.register_layer_definition(layer(baby, "main"), || create_body_layer().apply(&MeshScaling(0.5)));
        r.register_entity_renderer(key, move |ctx| Ok(Box::new(SquidRenderer { adult: SquidModel(ctx.bake_layer(&layer(name, "main"))?), baby: SquidModel(ctx.bake_layer(&layer(baby, "main"))?), glow })));
    }
}
