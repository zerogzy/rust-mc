//! 蝙蝠的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/ambient/BatModel.java、animation/definitions/BatAnimation.java、renderer/entity/BatRenderer.java
//! 改动：两段动画都从世界时刻数起（原版从刚倒挂、刚起飞数起，只差循环到哪一格）。

use super::{RAD, layer, mc};
use crate::bat::BatData;
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelPart, PartPose};
use modapi::{EntityKey, Identifier, Mob, Registrar};

pub fn create_body_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    let at = PartPose::offset;
    let body = root.add_or_replace_child("body", cube(0, 0).add_box(-1.5, 0.0, -1.0, 3.0, 5.0, 2.0), at(0.0, 17.0, 0.0));
    body.add_or_replace_child("right_wing", cube(12, 0).add_box(-2.0, -2.0, 0.0, 2.0, 7.0, 0.0), at(-1.5, 0.0, 0.0)).add_or_replace_child(
        "right_wing_tip",
        cube(16, 0).add_box(-6.0, -2.0, 0.0, 6.0, 8.0, 0.0),
        at(-2.0, 0.0, 0.0),
    );
    body.add_or_replace_child("left_wing", cube(12, 7).add_box(0.0, -2.0, 0.0, 2.0, 7.0, 0.0), at(1.5, 0.0, 0.0)).add_or_replace_child("left_wing_tip", cube(16, 8).add_box(0.0, -2.0, 0.0, 6.0, 8.0, 0.0), at(2.0, 0.0, 0.0));
    body.add_or_replace_child("feet", cube(16, 16).add_box(-1.5, 0.0, 0.0, 3.0, 2.0, 0.0), at(0.0, 5.0, 0.0));
    let head = root.add_or_replace_child("head", cube(0, 7).add_box(-2.0, -3.0, -1.0, 4.0, 3.0, 2.0), at(0.0, 17.0, 0.0));
    head.add_or_replace_child("right_ear", cube(1, 15).add_box(-2.5, -4.0, 0.0, 3.0, 5.0, 0.0), at(-1.5, -2.0, 0.0));
    head.add_or_replace_child("left_ear", cube(8, 15).add_box(-0.1, -3.0, 0.0, 3.0, 5.0, 0.0), at(1.1, -3.0, 0.0));
    LayerDefinition::create(mesh, 32, 32)
}

/// 半秒一圈，关键帧之间是直线：时刻（秒）和值。
type Track = &'static [(f32, f32)];

fn sample(track: Track, t: f32) -> f32 {
    let k = track.partition_point(|f| f.0 <= t);
    match (k.checked_sub(1).map(|i| track[i]), track.get(k)) {
        (Some(a), Some(b)) => a.1 + (b.1 - a.1) * (t - a.0) / (b.0 - a.0),
        (Some(a), None) => a.1,
        (None, b) => b.map_or(0.0, |b| b.1),
    }
}

// `BAT_FLYING`：度数和像素（y 往上）
const HEAD_X: Track = &[(0.0, 0.0), (0.125, 20.0), (0.5, 0.0)];
const RISE: Track = &[(0.0, 0.0), (0.125, 2.0), (0.25, 1.0), (0.375, 0.0), (0.4583, -1.0), (0.5, 0.0)];
const BODY_X: Track = &[(0.0, 40.0), (0.25, 52.5), (0.5, 40.0)];
const FEET_X: Track = &[(0.0, 10.0), (0.125, -21.25), (0.25, -12.5), (0.5, 10.0)];
const WING_Y: Track = &[(0.0, 85.0), (0.125, -55.0), (0.25, 50.0), (0.375, 70.0), (0.5, 85.0)];
const TIP_Y: Track = &[(0.0, 10.5), (0.0417, 65.5), (0.2083, -135.0), (0.5, 10.5)];

pub struct BatModel(ModelPart);

impl EntityModel for BatModel {
    fn root(&self) -> &ModelPart {
        &self.0
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.0
    }
    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        let resting = s.data.get::<Resting>().is_some_and(|r| r.0);
        let t = s.age_in_ticks / 20.0 % 0.5;
        let at = |track| sample(track, t);
        // `posVec` 的 y 往下才是正的
        let [head, rise, body, feet, wing, wing_z, tip] = if resting { [180.0, 0.5, 180.0, 0.0, -10.0, 1.0, -120.0] } else { [at(HEAD_X), at(RISE), at(BODY_X), at(FEET_X), at(WING_Y), 0.0, at(TIP_Y)] };
        let look = if resting { s.y_rot * RAD } else { 0.0 };
        if let Ok(p) = self.0.get_child_mut("head") {
            (p.x_rot, p.y_rot) = (p.x_rot + head * RAD, p.y_rot + look);
            p.y -= rise;
        }
        let Ok(b) = self.0.get_child_mut("body") else { return };
        b.x_rot += body * RAD;
        b.y -= rise;
        if let Ok(p) = b.get_child_mut("feet") {
            p.x_rot += feet * RAD;
        }
        for (side, k) in [("right", 1.0), ("left", -1.0)] {
            let Ok(w) = b.get_child_mut(&format!("{side}_wing")) else { continue };
            w.y_rot += wing * k * RAD;
            w.z += wing_z;
            if let Ok(p) = w.get_child_mut(&format!("{side}_wing_tip")) {
                p.y_rot += tip * k * RAD;
            }
        }
    }
}

/// `BatRenderState.isResting`
#[derive(Clone, Copy, Debug, PartialEq)]
struct Resting(bool);

struct BatRenderer(BatModel);

const TEXTURE: &str = "textures/entity/bat/bat.png";

impl EntityRenderer for BatRenderer {
    fn textures(&self) -> Vec<Identifier> {
        vec![mc(TEXTURE)]
    }
    fn extract_render_state(&mut self, mob: &Mob, state: &mut LivingEntityRenderState, _: f32) {
        state.data.set(Resting(mob.data::<BatData>().is_some_and(|d| d.resting)));
    }
    fn get_texture_location(&self, _: &LivingEntityRenderState) -> Identifier {
        mc(TEXTURE)
    }
    fn model(&mut self, _: &LivingEntityRenderState) -> &mut dyn EntityModel {
        &mut self.0
    }
    fn shadow_radius(&self) -> f32 {
        0.25
    }
}

pub fn register(r: &mut Registrar, key: EntityKey) {
    r.register_layer_definition(layer("bat", "main"), create_body_layer);
    r.register_entity_renderer(key, |ctx| Ok(Box::new(BatRenderer(BatModel(ctx.bake_layer(&layer("bat", "main"))?)))));
}
