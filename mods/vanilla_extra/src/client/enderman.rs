//! 末影人的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/monster/enderman/EndermanModel.java、
//! renderer/entity/EndermanRenderer.java、layers/{EnderEyesLayer,CarriedBlockLayer}.java

use super::humanoid::{HumanoidModel, State as HumanoidState, Style, swing_animation};
use super::{RAD, layer, mc};
use crate::enderman::EndermanData;
use glam::{Mat4, Vec3};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelPart, PartPose};
use modapi::client::render::{Light, WorldGraphics};
use modapi::{BlockId, EntityKey, Identifier, Mob, Registrar};
use std::sync::atomic::{AtomicU32, Ordering};

/// `EndermanRenderState` 比人形的多出来的字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    is_creepy: bool,
    carried_block: Option<BlockId>,
}

pub struct EndermanModel(HumanoidModel);

pub fn create_body_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    let head = root.add_or_replace_child("head", cube(0, 0).add_box(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0), PartPose::offset(0.0, -13.0, 0.0));
    head.add_or_replace_child("hat", cube(0, 16).add_box_grown(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0, -0.5), PartPose::ZERO);
    root.add_or_replace_child("body", cube(32, 16).add_box(-4.0, 0.0, -2.0, 8.0, 12.0, 4.0), PartPose::offset(0.0, -14.0, 0.0));
    for (name, y, at) in [("arm", -2.0, [5.0, -12.0]), ("leg", 0.0, [2.0, -5.0])] {
        root.add_or_replace_child(&format!("right_{name}"), cube(56, 0).add_box(-1.0, y, -1.0, 2.0, 30.0, 2.0), PartPose::offset(-at[0], at[1], 0.0));
        root.add_or_replace_child(&format!("left_{name}"), cube(56, 0).mirror().add_box(-1.0, y, -1.0, 2.0, 30.0, 2.0), PartPose::offset(at[0], at[1], 0.0));
    }
    LayerDefinition::create(mesh, 64, 32)
}

impl EntityModel for EndermanModel {
    fn root(&self) -> &ModelPart {
        self.0.root()
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        self.0.root_mut()
    }
    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        self.0.setup_anim(s);
        let st = s.data.get::<State>().copied().unwrap_or_default();
        let root = self.0.root_mut();
        for name in ["right_arm", "left_arm", "right_leg", "left_leg"] {
            if let Ok(p) = root.get_child_mut(name) {
                p.x_rot = (p.x_rot * 0.5).clamp(-0.4, 0.4);
            }
        }
        if st.carried_block.is_some() {
            for (name, z) in [("right_arm", 0.05), ("left_arm", -0.05)] {
                if let Ok(p) = root.get_child_mut(name) {
                    (p.x_rot, p.z_rot) = (-0.5, z);
                }
            }
        }
        if st.is_creepy
            && let Ok(head) = root.get_child_mut("head")
        {
            head.y -= 5.0;
            if let Ok(hat) = head.get_child_mut("hat") {
                hat.y += 5.0;
            }
        }
    }
}

struct EndermanRenderer {
    model: EndermanModel,
    /// `random`：发抖用。
    random: AtomicU32,
}

impl EndermanRenderer {
    fn next_float(&self) -> f32 {
        // xorshift，只管画面
        let mut x = self.random.load(Ordering::Relaxed);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.random.store(x, Ordering::Relaxed);
        (x >> 8) as f32 / (1u32 << 24) as f32
    }
    /// `nextGaussian`
    fn next_gaussian(&self) -> f32 {
        let r = (-2.0 * (1.0 - self.next_float()).ln()).sqrt();
        r * (std::f32::consts::TAU * self.next_float()).cos()
    }
}

/// `CarriedBlockLayer` 里方块相对模型根的摆法。
pub fn carried_block_pose() -> Mat4 {
    Mat4::from_translation(Vec3::new(0.0, 0.6875, -0.75))
        * Mat4::from_rotation_x(20.0 * RAD)
        * Mat4::from_rotation_y(45.0 * RAD)
        * Mat4::from_translation(Vec3::new(0.25, 0.1875, 0.25))
        * Mat4::from_scale(Vec3::new(-0.5, -0.5, 0.5))
        * Mat4::from_rotation_y(90.0 * RAD)
}

const TEXTURE: &str = "textures/entity/enderman/enderman.png";
const EYES: &str = "textures/entity/enderman/enderman_eyes.png";

impl EntityRenderer for EndermanRenderer {
    fn textures(&self) -> Vec<Identifier> {
        vec![mc(TEXTURE), mc(EYES)]
    }
    fn extract_render_state(&mut self, m: &Mob, state: &mut LivingEntityRenderState, pt: f32) {
        state.data.set(HumanoidState { swing_animation: swing_animation(m, pt), ..HumanoidState::default() });
        let own = m.data::<EndermanData>().map_or(State::default(), |d| State { is_creepy: d.creepy, carried_block: d.carried });
        state.data.set(own);
    }
    fn get_texture_location(&self, _: &LivingEntityRenderState) -> Identifier {
        mc(TEXTURE)
    }
    fn model(&mut self, _: &LivingEntityRenderState) -> &mut dyn EntityModel {
        &mut self.model
    }
    fn shadow_radius(&self) -> f32 {
        0.5
    }
    fn eyes_layer(&self, _: &LivingEntityRenderState) -> Option<Identifier> {
        Some(mc(EYES))
    }
    /// `getRenderOffset`：张着嘴时原地发抖。原版加在转身之前，左右前后一样抖，放在转身之后也一样。
    fn setup_rotations(&self, s: &LivingEntityRenderState) -> Mat4 {
        if !s.data.get::<State>().is_some_and(|d| d.is_creepy) {
            return Mat4::IDENTITY;
        }
        let d = 0.02 * s.scale;
        Mat4::from_translation(Vec3::new(self.next_gaussian() * d, 0.0, self.next_gaussian() * d))
    }
    fn submit_custom(&mut self, s: &LivingEntityRenderState, g: &mut dyn WorldGraphics, pose: Mat4, light: Light) {
        if let Some(id) = s.data.get::<State>().and_then(|d| d.carried_block) {
            g.block(id, pose * carried_block_pose(), light);
        }
    }
}

pub fn register(r: &mut Registrar, key: EntityKey) {
    r.register_layer_definition(layer("enderman", "main"), create_body_layer);
    r.register_entity_renderer(key, |ctx| {
        let model = EndermanModel(HumanoidModel::new(ctx.bake_layer(&layer("enderman", "main"))?, Style::Enderman));
        Ok(Box::new(EndermanRenderer { model, random: AtomicU32::new(0x9E37_79B9) }))
    });
}
