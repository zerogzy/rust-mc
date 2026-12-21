//! 搬运时手上抱着的东西画在哪（CarryRenderHelper / CarriedObjectRender）。
//! 方块用自己的模型画在实体顶点里；动物交给 mobs.rs，这里只给它一个摆放矩阵。

use glam::{DVec3, Mat4, Vec3};
use sim::haul::Load;
use sim::mob::Mob;
use sim::player::Player;
use world::BlockId;
use world::blocks::reg;

fn deg(d: f32) -> f32 {
    d.to_radians()
}

/// 箱子正面朝着自己，别的方块背面朝自己（facePlayer = false）。
fn chest(id: BlockId) -> bool {
    matches!(reg().block(id).name, "chest" | "trapped_chest" | "ender_chest")
}

/// applyGeneralTransformations：at = 玩家脚底相对相机。
fn general(p: &Player, pt: f32, at: Vec3) -> Mat4 {
    let body = p.y_body_rot_o + (p.y_body_rot - p.y_body_rot_o) * pt;
    let mut m = Mat4::from_translation(at) * Mat4::from_rotation_y(deg(-body)) * Mat4::from_scale(Vec3::splat(0.6));
    if p.is_crouching_pose() && !p.flying {
        m *= Mat4::from_translation(Vec3::new(0.0, -0.4, 0.0));
    }
    let swim = p.swim_amount_at(pt);
    if swim > 0.0 && p.gliding == 0 {
        let to = if p.water > 0.0 { -90.0 - p.x_rot } else { -90.0 };
        m *= Mat4::from_rotation_x(deg(-swim * to));
        m *= Mat4::from_translation(Vec3::new(0.0, -1.5, -1.848));
    }
    if p.gliding > 0 {
        let t = p.gliding as f32 + pt;
        m *= Mat4::from_rotation_x(deg(-(t * t / 100.0).min(1.0) * (-90.0 - p.x_rot)));
        // 原版这里两个长度都用了速度，会 acos 出 NaN；按玩家模型的算法
        let (l, v) = (p.look_vector(), p.delta.as_vec3());
        let (lh, vh) = (l.x * l.x + l.z * l.z, v.x * v.x + v.z * v.z);
        if lh > 0.0 && vh > 0.0 {
            let dot = (v.x * l.x + v.z * l.z) / (lh * vh).sqrt();
            m *= Mat4::from_rotation_y((v.x * l.z - v.z * l.x).signum() * dot.clamp(-1.0, 1.0).acos());
        }
        m *= Mat4::from_translation(Vec3::new(0.0, -0.2, -1.35));
    }
    m * Mat4::from_translation(Vec3::new(0.0, 1.6, 0.65))
}

/// 第三人称：方块角（0..1 的模型）→ 相对相机。
pub fn block_third(p: &Player, pt: f32, at: Vec3, l: &Load) -> Option<(BlockId, Mat4)> {
    let Load::Block { id, .. } = l else { return None };
    let mut m = general(p, pt, at);
    if chest(*id) {
        m *= Mat4::from_rotation_y(deg(180.0));
    }
    m *= Mat4::from_translation(Vec3::new(0.0, -(l.height() - 1.0) / 1.2, 0.0));
    Some((*id, m * Mat4::from_translation(Vec3::splat(-0.5))))
}

/// 第一人称：base = 手的相机空间（含视角晃动、滞后）。
pub fn block_first(base: Mat4, id: BlockId) -> Mat4 {
    let mut m = base * Mat4::from_scale(Vec3::splat(2.5)) * Mat4::from_translation(Vec3::new(0.0, -0.5, -1.0));
    m *= if chest(id) { Mat4::from_rotation_y(deg(180.0)) * Mat4::from_rotation_x(deg(-8.0)) } else { Mat4::from_rotation_x(deg(8.0)) };
    m * Mat4::from_translation(Vec3::splat(-0.5))
}

/// 抱着的动物：要画的样子和摆放矩阵（相对相机；乘在“转身体、翻转”之前）。
/// first = 第一人称时手的相机空间和相机空间 → 世界朝向。
pub fn beast(p: &Player, pt: f32, cam_pos: DVec3, l: &Load, first: Option<(Mat4, Mat4)>) -> Option<(Mob, Mat4)> {
    let Load::Beast(m) = l else { return None };
    let (h, w) = (m.height() as f32, m.width() as f32);
    let at = p.pos_at(pt as f64);
    let place = match first {
        Some((base, to_world)) => to_world * base * Mat4::from_scale(Vec3::splat(0.8)) * Mat4::from_rotation_y(deg(180.0)) * Mat4::from_translation(Vec3::new(0.0, -h - 0.1, w + 0.1)),
        None => {
            let mut t = general(p, pt, (at - cam_pos).as_vec3()) * Mat4::from_translation(Vec3::new(0.0, -1.6, -0.65)) * Mat4::from_scale(Vec3::splat(1.666 * (10.0 - (h * w).min(9.9)) * 0.08));
            let z = (w - 0.1).max(0.7);
            t *= Mat4::from_translation(Vec3::new(0.0, 1.0, z));
            if p.swim_amount_at(pt) > 0.0 || p.gliding > 0 {
                t *= Mat4::from_rotation_x(deg(-90.0)) * Mat4::from_translation(Vec3::new(0.0, -0.2 * h, if p.gliding > 0 { 0.2 } else { 0.0 }));
            }
            t
        }
    };
    let mut m = (**m).clone();
    // 画的时候当成站着不动、朝前的一只（EntityRenderer 转 180 − 0）
    (m.pos, m.old, m.yaw, m.yaw_o, m.head, m.head_o, m.pitch, m.pitch_o, m.hurt, m.on_ground) = (at, at, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0, true);
    Some((m, place * Mat4::from_rotation_y(deg(180.0))))
}
