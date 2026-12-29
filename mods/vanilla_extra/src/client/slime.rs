//! 史莱姆的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/monster/slime/SlimeModel.java、renderer/entity/{AbstractCubeMobRenderer,SlimeRenderer}.java、
//! layers/SlimeOuterLayer.java

use super::{layer, mc};
use crate::slime::SlimeData;
use glam::{Mat4, Vec3};
use modapi::client::baked::{BakedRegistrar, WorldTexture};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelPart, PartPose};
use modapi::client::render::{Light, WorldGraphics};
use modapi::{EntityKey, Identifier, Mob, Registrar};

pub struct SlimeModel(ModelPart);

pub fn create_outer_body_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    mesh.get_root().add_or_replace_child("cube", CubeListBuilder::create().tex_offs(0, 0).add_box(-4.0, 16.0, -4.0, 8.0, 8.0, 8.0), PartPose::ZERO);
    LayerDefinition::create(mesh, 64, 32)
}

pub fn create_inner_body_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    root.add_or_replace_child("cube", cube(0, 16).add_box(-3.0, 17.0, -3.0, 6.0, 6.0, 6.0), PartPose::ZERO);
    root.add_or_replace_child("right_eye", cube(32, 0).add_box(-3.25, 18.0, -3.5, 2.0, 2.0, 2.0), PartPose::ZERO);
    root.add_or_replace_child("left_eye", cube(32, 4).add_box(1.25, 18.0, -3.5, 2.0, 2.0, 2.0), PartPose::ZERO);
    root.add_or_replace_child("mouth", cube(32, 8).add_box(0.0, 21.0, -3.5, 1.0, 1.0, 1.0), PartPose::ZERO);
    LayerDefinition::create(mesh, 64, 32)
}

impl EntityModel for SlimeModel {
    fn root(&self) -> &ModelPart {
        &self.0
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.0
    }
    fn setup_anim(&mut self, _: &LivingEntityRenderState) {}
}

/// `SlimeRenderState`
#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    size: f32,
    squish: f32,
}

struct SlimeRenderer {
    model: SlimeModel,
    /// 外面半透明的一层。
    outer: SlimeModel,
    texture: WorldTexture,
}

const TEXTURE: &str = "textures/entity/slime/slime.png";

impl EntityRenderer for SlimeRenderer {
    fn textures(&self) -> Vec<Identifier> {
        vec![mc(TEXTURE)]
    }
    fn extract_render_state(&mut self, mob: &Mob, state: &mut LivingEntityRenderState, partial_tick: f32) {
        let d = mob.data::<SlimeData>().cloned().unwrap_or_default();
        state.data.set(State { size: d.size as f32, squish: d.squish_at(partial_tick) });
    }
    fn get_texture_location(&self, _: &LivingEntityRenderState) -> Identifier {
        mc(TEXTURE)
    }
    fn model(&mut self, _: &LivingEntityRenderState) -> &mut dyn EntityModel {
        &mut self.model
    }
    fn shadow_radius(&self) -> f32 {
        0.25
    }
    /// `downscaleSlightly`、`applySizeAndSquish`
    fn setup_rotations(&self, state: &LivingEntityRenderState) -> Mat4 {
        let s = state.data.get::<State>().copied().unwrap_or(State { size: 1.0, squish: 0.0 });
        let w = 1.0 / (s.squish / (s.size * 0.5 + 1.0) + 1.0);
        Mat4::from_scale(Vec3::splat(0.999)) * Mat4::from_translation(Vec3::new(0.0, -0.001, 0.0)) * Mat4::from_scale(Vec3::new(w * s.size, s.size / w, w * s.size))
    }
    fn submit_custom(&mut self, state: &LivingEntityRenderState, g: &mut dyn WorldGraphics, pose: Mat4, light: Light) {
        // LivingEntityRenderer.getOverlayCoords：受伤的红
        let color = if state.has_red_overlay { [1.0, 0.7, 0.7, 1.0] } else { [1.0; 4] };
        super::armor::draw_model(g, &self.outer.0, [64.0, 32.0], pose, self.texture, color, Some(light), [0.0; 2], true);
    }
}

pub fn register(r: &mut Registrar, key: EntityKey) {
    let texture = r.register_world_texture("entity/slime/slime");
    r.register_layer_definition(layer("slime", "main"), create_inner_body_layer);
    r.register_layer_definition(layer("slime", "outer"), create_outer_body_layer);
    r.register_entity_renderer(key, move |ctx| {
        Ok(Box::new(SlimeRenderer { model: SlimeModel(ctx.bake_layer(&layer("slime", "main"))?), outer: SlimeModel(ctx.bake_layer(&layer("slime", "outer"))?), texture }))
    });
}
