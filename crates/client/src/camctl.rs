//! 第一人称镜头的模组控制器（`modapi::client::camera`，openspec 变更 realcamera-mod，design.md D1）：
//! 每帧问它镜头在哪，准星和自己的身体照它给的来。没有模组登记时什么也不做。

use glam::{Mat4, Vec3};
use modapi::client::ClientContent;
use modapi::client::camera::{CameraScene, CameraView};
use sim::collide::{Blocks, raycast};
use sim::item::Stack;
use sim::player::{GameMode, Player};

use crate::blockitem::Verts;
use crate::interact::Look;

/// 问一次控制器。`first` = 第一人称、没在睡觉、手没被占着。
pub fn update(first: bool, hooks: &modapi::Hooks, w: &impl Blocks, p: &Player, pt: f32, attack: f32, held: [Option<Stack>; 2], fov: f32) -> Option<CameraView> {
    let c = ClientContent::of(hooks).camera()?;
    if !first {
        c.reset();
        return None;
    }
    let b = p.bbox();
    let head = crate::player_model::pose(p, pt, attack, held.clone().map(|h| h.is_some()), false, &crate::modworld::ModRender::none()).head();
    c.update(&CameraScene {
        partial_tick: pt,
        tick_count: p.tick_count,
        feet: p.pos_at(pt as f64),
        eye_height: p.eye_height_at(pt),
        bb_height: (b.max.y - b.min.y) as f32,
        x_rot: p.x_rot,
        y_rot: p.y_rot,
        head,
        spectator: p.mode == GameMode::Spectator,
        crouching: p.is_crouching_pose(),
        crawling: p.is_crawling_pose(),
        gliding: p.gliding > 0,
        held,
        fov,
        clip: &|a, b| raycast(w, a, b),
    })
}

/// 准星从镜头出去时用的；照旧从眼睛出去时是 `None`。
pub fn look(view: Option<&CameraView>, p: &Player, pt: f32) -> Option<Look> {
    let v = view.filter(|v| !v.aim_from_eye)?;
    let shift = v.shift + Vec3::Y * (p.eye_height_at(pt) - p.eye_height_target());
    Some(Look { shift: shift.as_dvec3(), dir: if v.aim_along_camera { v.rotation * Vec3::NEG_Z } else { p.look_vector() }.as_dvec3() })
}

/// 把脚底坐标里的身体摆到镜头前，整个面都贴着镜头的不画（照 Real Camera 的 `RealCameraCore.renderCameraEntity`）。
pub fn attach(body: Verts, out: &mut Verts, place: &Mat4, back: Vec3, depth: f32) {
    for (from, to) in [(body.solid, &mut out.solid), (body.glass, &mut out.glass)] {
        for face in from.chunks_exact(6) {
            let at: [Vec3; 6] = std::array::from_fn(|i| place.transform_point3(Vec3::from(face[i].pos)));
            if at.iter().all(|p| p.dot(back) > -depth) {
                continue;
            }
            for (v, p) in face.iter().zip(at) {
                to.push(gfx::EntityVertex { pos: p.to_array(), normal: place.transform_vector3(Vec3::from(v.normal)).to_array(), ..*v });
            }
        }
    }
    // 背着、挂着的枪
    // 护甲：贴着镜头的骨头不画（头盔）
    out.geos.extend(body.geos.into_iter().map(|g| {
        let mats: Vec<Mat4> = g.mats.iter().map(|m| *place * *m).collect();
        let show = g.show.iter().zip(&mats).map(|(s, m)| *s && m.w_axis.truncate().dot(back) <= -depth).collect();
        crate::blockitem::Geo { mats, show, ..g }
    }));
    out.solids.extend(body.solids.into_iter().map(|s| crate::blockitem::Solid { at: *place * s.at, ..s }).filter(|s| s.at.w_axis.truncate().dot(back) <= -depth));
}
