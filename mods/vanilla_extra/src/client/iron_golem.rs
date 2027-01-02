//! 铁傀儡的模型和渲染器：裂纹盖在外面，递的虞美人拿在右手里。
//!
//! 照抄原版 26.3 net/minecraft/client/model/animal/golem/IronGolemModel.java、renderer/entity/IronGolemRenderer.java、
//! renderer/entity/layers/{IronGolemCrackinessLayer,IronGolemFlowerLayer}.java

use super::{RAD, layer, mc};
use crate::iron_golem::IronGolem;
use glam::{Mat4, Vec3};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRenderersRegistrar, LayerSubmit, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelPart, PartPose};
use modapi::client::render::{Light, WorldGraphics};
use modapi::{EntityKey, Identifier, Mob, Registrar, reg};

pub fn create_body_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    let top = PartPose::offset(0.0, -7.0, 0.0);
    let head = cube(0, 0).add_box(-4.0, -12.0, -5.5, 8.0, 10.0, 8.0).tex_offs(24, 0).add_box(-1.0, -5.0, -7.5, 2.0, 4.0, 2.0);
    root.add_or_replace_child("head", head, PartPose::offset(0.0, -7.0, -2.0));
    let body = cube(0, 40).add_box(-9.0, -2.0, -6.0, 18.0, 12.0, 11.0).tex_offs(0, 70).add_box_grown(-4.5, 10.0, -3.0, 9.0, 5.0, 6.0, 0.5);
    root.add_or_replace_child("body", body, top);
    root.add_or_replace_child("right_arm", cube(60, 21).add_box(-13.0, -2.5, -3.0, 4.0, 30.0, 6.0), top);
    root.add_or_replace_child("left_arm", cube(60, 58).add_box(9.0, -2.5, -3.0, 4.0, 30.0, 6.0), top);
    root.add_or_replace_child("right_leg", cube(37, 0).add_box(-3.5, -3.0, -3.0, 6.0, 16.0, 5.0), PartPose::offset(-4.0, 11.0, 0.0));
    root.add_or_replace_child("left_leg", cube(60, 0).mirror().add_box(-3.5, -3.0, -3.0, 6.0, 16.0, 5.0), PartPose::offset(5.0, 11.0, 0.0));
    LayerDefinition::create(mesh, 128, 128)
}

/// `Mth.triangleWave(index, period)`
fn triangle_wave(i: f32, period: f32) -> f32 {
    ((i % period - period * 0.5).abs() - period * 0.25) / (period * 0.25)
}

/// `IronGolemRenderState` 多出来的字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    /// 挥拳还剩几刻，减去这一刻走到哪儿了；不在挥是 0。
    attack: f32,
    flower: i32,
    cracks: u8,
}

fn state(s: &LivingEntityRenderState) -> State {
    s.data.get::<State>().copied().unwrap_or_default()
}

struct IronGolemModel(ModelPart);

impl EntityModel for IronGolemModel {
    fn root(&self) -> &ModelPart {
        &self.0
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.0
    }
    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        let st = state(s);
        let (pos, speed) = (s.walk_animation_pos, s.walk_animation_speed);
        let wave = triangle_wave(pos, 13.0);
        let [right, left] = if st.attack > 0.0 {
            [-2.0 + 1.5 * triangle_wave(st.attack, 10.0); 2]
        } else if st.flower > 0 {
            [-0.8 + 0.025 * triangle_wave(st.flower as f32, 70.0), 0.0]
        } else {
            [(-0.2 + 1.5 * wave) * speed, (-0.2 - 1.5 * wave) * speed]
        };
        let mut turn = |name: &str, x: f32, y: f32| {
            if let Ok(p) = self.0.get_child_mut(name) {
                (p.x_rot, p.y_rot) = (x, y);
            }
        };
        turn("right_arm", right, 0.0);
        turn("left_arm", left, 0.0);
        turn("head", s.x_rot * RAD, s.y_rot * RAD);
        turn("right_leg", -1.5 * wave * speed, 0.0);
        turn("left_leg", 1.5 * wave * speed, 0.0);
    }
}

struct IronGolemRenderer {
    model: IronGolemModel,
}

const TEXTURE: &str = "textures/entity/iron_golem/iron_golem.png";
const CRACKS: [&str; 3] = [
    "textures/entity/iron_golem/iron_golem_crackiness_low.png",
    "textures/entity/iron_golem/iron_golem_crackiness_medium.png",
    "textures/entity/iron_golem/iron_golem_crackiness_high.png",
];

/// `IronGolemFlowerLayer`：花相对右臂的摆法，花的一个角在原点。
fn flower_pose() -> Mat4 {
    Mat4::from_translation(Vec3::new(-1.1875, 1.0625, -0.9375))
        * Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_scale(Vec3::splat(0.5))
        * Mat4::from_rotation_x(-90.0 * RAD)
        * Mat4::from_translation(Vec3::splat(-0.5))
}

/// 右臂的 `translateAndRotate`
fn arm_pose(x_rot: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(0.0, -7.0 / 16.0, 0.0)) * Mat4::from_rotation_x(x_rot)
}

impl EntityRenderer for IronGolemRenderer {
    fn textures(&self) -> Vec<Identifier> {
        [TEXTURE].into_iter().chain(CRACKS).map(mc).collect()
    }
    fn extract_render_state(&mut self, m: &Mob, s: &mut LivingEntityRenderState, pt: f32) {
        let Some(d) = m.data::<IronGolem>() else { return };
        let attack = if d.attack_tick > 0 { d.attack_tick as f32 - pt } else { 0.0 };
        s.data.set(State { attack, flower: d.flower_tick, cracks: d.cracks });
    }
    fn get_texture_location(&self, _: &LivingEntityRenderState) -> Identifier {
        mc(TEXTURE)
    }
    fn model(&mut self, _: &LivingEntityRenderState) -> &mut dyn EntityModel {
        &mut self.model
    }
    fn shadow_radius(&self) -> f32 {
        0.7
    }
    /// `IronGolemCrackinessLayer`
    fn submit_layers(&mut self, s: &LivingEntityRenderState, submit: &mut LayerSubmit) {
        if let Some(png) = (state(s).cracks as usize).checked_sub(1).and_then(|i| CRACKS.get(i)) {
            submit(&mut self.model, mc(png), [1.0; 3]);
        }
    }
    /// 走路时身子左右晃。
    fn setup_rotations(&self, s: &LivingEntityRenderState) -> Mat4 {
        if s.walk_animation_speed < 0.01 {
            return Mat4::IDENTITY;
        }
        let wave = (((s.walk_animation_pos + 6.0) % 13.0 - 6.5).abs() - 3.25) / 3.25;
        Mat4::from_rotation_z(6.5 * wave * RAD)
    }
    /// `IronGolemFlowerLayer`
    fn submit_custom(&mut self, s: &LivingEntityRenderState, g: &mut dyn WorldGraphics, pose: Mat4, light: Light) {
        if state(s).flower <= 0 {
            return;
        }
        let Some(poppy) = reg().default_of("poppy") else { return };
        // 这一帧的模型已经摆好了，花跟着右臂
        self.model.setup_anim(s);
        let arm = self.model.0.get_child_mut("right_arm").map_or(0.0, |p| p.x_rot);
        g.block(poppy, pose * arm_pose(arm) * flower_pose(), light);
    }
}

pub fn register(r: &mut Registrar, key: EntityKey) {
    r.register_layer_definition(layer("iron_golem", "main"), create_body_layer);
    r.register_entity_renderer(key, |ctx| Ok(Box::new(IronGolemRenderer { model: IronGolemModel(ctx.bake_layer(&layer("iron_golem", "main"))?) })));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Mth.triangleWave`：一个周期里从 1 到 −1 再回来。
    #[test]
    fn triangle() {
        assert_eq!([0.0, 2.5, 5.0, 7.5, 10.0].map(|i| triangle_wave(i, 10.0)), [1.0, 0.0, -1.0, 0.0, 1.0]);
    }
}
