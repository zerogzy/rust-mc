//! 手上和身上：扔燃烧瓶举过头、摇雪克杯来回晃（第一人称和第三人称），扔出去的燃烧瓶，挂在胸口的彩灯。

use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::render::{HumanoidPose, HumanoidRenderState, InteractionHand, ItemDisplayContext, RenderHand, RenderRegistrar, WorldGraphics};
use modapi::client::thrown::ThrownRendererRegistrar;
use modapi::client::worn::{WornCtx, WornRegistrar};
use modapi::{Registrar, Stack};
use std::f32::consts::PI;

use crate::blocks::{K, kind_named};
use crate::table::{NS, base, own};

#[derive(Clone, Copy, PartialEq)]
enum Pose {
    /// `UseAnim.SPEAR`。
    Spear,
    /// ShakerAnimation.SHAKING。
    Shake,
}

fn pose_of(s: Option<Stack>) -> Option<Pose> {
    match own(&s?)? {
        "molotov" => Some(Pose::Spear),
        "shaker" => Some(Pose::Shake),
        _ => None,
    }
}

fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// ItemInHandRenderer 里 SPEAR 那一段；摇雪克杯的照 ShakerAnimation。
fn first_person(ev: &mut RenderHand, g: &mut dyn WorldGraphics) {
    let off = ev.hand == InteractionHand::OffHand;
    let Some((_, used)) = ev.state.player.using_item().filter(|u| u.0 == off) else { return };
    let (Some(pose), Some(stack)) = (pose_of(ev.stack.clone()), ev.stack.clone()) else { return };
    // 这只手在左边
    let left = off != ev.state.player.left_handed();
    let i = if left { -1.0 } else { 1.0 };
    let t = used as f32 + ev.partial_tick;
    let m = match pose {
        Pose::Spear => {
            let t = t - 1.0;
            let pull = (t / 10.0).min(1.0);
            let shake = if pull > 0.1 { ((t - 0.1) * 1.3).sin() * (pull - 0.1) * 0.004 } else { 0.0 };
            shift(i * 0.56, -0.52, -0.72)
                * shift(i * -0.5, 0.7, 0.1)
                * Mat4::from_rotation_x(-55f32.to_radians())
                * Mat4::from_rotation_y((i * 35.3).to_radians())
                * Mat4::from_rotation_z((i * -9.785).to_radians())
                * shift(0.0, shake, 0.0)
                * shift(0.0, 0.0, pull * 0.2)
                * Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + pull * 0.2))
                * Mat4::from_rotation_y((-i * 45.0).to_radians())
        }
        Pose::Shake => {
            let o = (t * 1.5).sin() * 0.25;
            shift(i * 0.56, -0.52 - o * 0.6, -0.72) * Mat4::from_rotation_x(15f32.to_radians())
        }
    };
    let at = if left { ItemDisplayContext::FirstPersonLeftHand } else { ItemDisplayContext::FirstPersonRightHand };
    g.item(&stack, at, ev.pose * m, ev.light);
    ev.cancel();
}

fn arms(p: &mut HumanoidPose, s: &HumanoidRenderState) {
    let Some((off, _)) = s.player.using_item() else { return };
    let left = off != s.player.left_handed();
    let arm = if left { &mut p.left_arm } else { &mut p.right_arm };
    match pose_of(if off { s.player.off_hand() } else { s.player.main_hand() }) {
        Some(Pose::Spear) => (arm.x_rot, arm.y_rot) = (arm.x_rot * 0.5 - PI, 0.0),
        Some(Pose::Shake) => {
            let r = PI * (super::clock() * 1.5).sin() * 0.25;
            (arm.x_rot, arm.z_rot) = if left { (1.375 * PI + r, PI * 0.05) } else { (1.375 * PI - r, -PI * 0.05) };
        }
        None => {}
    }
}

/// StringLightsLayer：身体骨骼 → (0, −0.1875, −0.4375) → 转 Y180 → 缩放 (−0.625, −0.625, 0.625) → 物品的 head 摆法。
fn lights(g: &mut dyn WorldGraphics, c: &WornCtx) {
    let Some(s) = c.armor[2].clone().filter(|s| c.body && own(s).is_some_and(|n| kind_named(n) == K::Lights)) else { return };
    let b = c.model.body;
    let body = c.pose * Mat4::from_translation(Vec3::new(b.x, b.y, b.z) / 16.0) * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, b.z_rot, b.y_rot, b.x_rot));
    let head = shift(0.0, -12.25 / 16.0, -1.0 / 16.0) * Mat4::from_rotation_y(-PI);
    let m = body * shift(0.0, -0.1875, -0.4375) * Mat4::from_rotation_y(PI) * Mat4::from_scale(Vec3::new(-0.625, -0.625, 0.625)) * head;
    g.item(&s, ItemDisplayContext::None, m, c.light);
}

pub fn register(r: &mut Registrar) {
    r.on_render_hand(first_person);
    r.on_humanoid_setup_anim(arms);
    r.register_worn_layer(lights);
    // ThrownMolotovRenderer
    r.register_thrown_item_renderer(&format!("{NS}molotov"), |g, c| {
        let turn = Mat4::from_rotation_y((c.age * 20.0).to_radians()) * Mat4::from_rotation_x((c.age * 14.0).to_radians());
        g.block(base("molotov"), c.pose * Mat4::from_scale(Vec3::splat(0.5)) * turn * shift(-0.5, -0.5, -0.5), c.light);
    });
}
