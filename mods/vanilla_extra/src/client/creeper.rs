//! 苦力怕的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/monster/creeper/CreeperModel.java、renderer/entity/CreeperRenderer.java、
//! layers/CreeperPowerLayer.java、layers/EnergySwirlLayer.java
//! 改动：带电的光圈用半透明画（原版是加亮的混合）。

use super::{RAD, layer, mc};
use crate::creeper::CreeperData;
use modapi::client::baked::{BakedRegistrar, WorldTexture};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRenderersRegistrar, LivingEntityRenderState};
use glam::{Mat4, Vec3};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelPart, PartPose, mth_cos, mth_sin};
use modapi::client::render::{Light, WorldGraphics};
use modapi::{EntityKey, Identifier, Mob, Registrar};
use std::f32::consts::PI;

pub struct CreeperModel(ModelPart);

pub fn create_body_layer(grow: f32) -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    root.add_or_replace_child("head", cube(0, 0).add_box_grown(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0, grow), PartPose::offset(0.0, 6.0, 0.0));
    root.add_or_replace_child("body", cube(16, 16).add_box_grown(-4.0, 0.0, -2.0, 8.0, 12.0, 4.0, grow), PartPose::offset(0.0, 6.0, 0.0));
    for (name, x, z) in [("right_hind_leg", -2.0, 4.0), ("left_hind_leg", 2.0, 4.0), ("right_front_leg", -2.0, -4.0), ("left_front_leg", 2.0, -4.0)] {
        root.add_or_replace_child(name, cube(0, 16).add_box_grown(-2.0, 0.0, -2.0, 4.0, 6.0, 4.0, grow), PartPose::offset(x, 18.0, z));
    }
    LayerDefinition::create(mesh, 64, 32)
}

impl EntityModel for CreeperModel {
    fn root(&self) -> &ModelPart {
        &self.0
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.0
    }
    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        let mut turn = |name: &str, x: f32, y: Option<f32>| {
            if let Ok(p) = self.0.get_child_mut(name) {
                p.x_rot = x;
                p.y_rot = y.unwrap_or(p.y_rot);
            }
        };
        turn("head", s.x_rot * RAD, Some(s.y_rot * RAD));
        let a = mth_cos(s.walk_animation_pos * 0.6662) * 1.4 * s.walk_animation_speed;
        let b = mth_cos(s.walk_animation_pos * 0.6662 + PI) * 1.4 * s.walk_animation_speed;
        // 原版的字段名左右反着取（rightHindLeg = getChild("left_hind_leg")）
        turn("left_hind_leg", a, None);
        turn("right_hind_leg", b, None);
        turn("left_front_leg", b, None);
        turn("right_front_leg", a, None);
    }
}

/// `CreeperRenderState` 多出来的字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    swelling: f32,
    is_powered: bool,
}

struct CreeperRenderer {
    model: CreeperModel,
    /// 带电的那一层。
    power: CreeperModel,
    glow: WorldTexture,
}

impl EntityRenderer for CreeperRenderer {
    fn textures(&self) -> Vec<Identifier> {
        vec![mc("textures/entity/creeper/creeper.png")]
    }
    fn extract_render_state(&mut self, mob: &Mob, state: &mut LivingEntityRenderState, partial_tick: f32) {
        let d = mob.data::<CreeperData>();
        state.data.set(State { swelling: d.map_or(0.0, |d| d.swelling(partial_tick)), is_powered: d.is_some_and(|d| d.powered) });
    }
    fn get_texture_location(&self, _: &LivingEntityRenderState) -> Identifier {
        mc("textures/entity/creeper/creeper.png")
    }
    fn model(&mut self, _: &LivingEntityRenderState) -> &mut dyn EntityModel {
        &mut self.model
    }
    fn shadow_radius(&self) -> f32 {
        0.5
    }
    /// `scale`：越胀越大，抖着。
    fn setup_rotations(&self, state: &LivingEntityRenderState) -> Mat4 {
        let g = state.data.get::<State>().map_or(0.0, |s| s.swelling);
        let wobble = 1.0 + mth_sin(g * 100.0) * g * 0.01;
        let g = g.clamp(0.0, 1.0).powi(4);
        let (s, h) = ((1.0 + g * 0.4) * wobble, (1.0 + g * 0.1) / wobble);
        Mat4::from_scale(Vec3::new(s, h, s))
    }
    fn white_overlay_progress(&self, state: &LivingEntityRenderState) -> f32 {
        let step = state.data.get::<State>().map_or(0.0, |s| s.swelling);
        if (step * 10.0) as i32 % 2 == 0 { 0.0 } else { step.clamp(0.5, 1.0) }
    }
    fn submit_custom(&mut self, state: &LivingEntityRenderState, g: &mut dyn WorldGraphics, pose: Mat4, _: Light) {
        if !state.data.get::<State>().is_some_and(|s| s.is_powered) {
            return;
        }
        // EnergySwirlLayer：贴图一直在滑
        let t = state.age_in_ticks * 0.01 % 1.0;
        self.power.0.reset_all();
        self.power.setup_anim(state);
        super::armor::draw_model(g, &self.power.0, [64.0, 32.0], pose, self.glow, [1.0, 1.0, 1.0, 0.5], None, [t, t], true);
    }
}

pub fn register(r: &mut Registrar, key: EntityKey) {
    let glow = r.register_world_texture("entity/creeper/creeper_armor");
    r.register_layer_definition(layer("creeper", "main"), || create_body_layer(0.0));
    r.register_layer_definition(layer("creeper", "armor"), || create_body_layer(2.0));
    r.register_entity_renderer(key, move |ctx| {
        Ok(Box::new(CreeperRenderer { model: CreeperModel(ctx.bake_layer(&layer("creeper", "main"))?), power: CreeperModel(ctx.bake_layer(&layer("creeper", "armor"))?), glow }))
    });
}
