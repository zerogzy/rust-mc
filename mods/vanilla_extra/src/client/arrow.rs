//! 飞着的、扎着的箭。
//!
//! 照抄原版 26.3 net/minecraft/client/model/object/projectile/ArrowModel.java、renderer/entity/ArrowRenderer.java、TippableArrowRenderer.java

use super::RAD;
use modapi::Registrar;
use modapi::client::baked::BakedRegistrar;
use glam::{Mat4, Vec2, Vec3};
use modapi::client::baked::{WorldQuad, WorldTexture};
use modapi::client::render::{Light, WorldGraphics};
use modapi::client::thrown::ThrownRendererRegistrar;
use std::f32::consts::FRAC_PI_4;

/// 一张竖着的片：`at` 摆在哪，两个角（像素），贴图坐标（整张 32×32 的几分之几）。
fn sheet(g: &mut dyn WorldGraphics, tex: WorldTexture, at: Mat4, corners: [Vec3; 4], [u0, v0, u1, v1]: [f32; 4], light: Light) {
    let corners = corners.map(|c| at.transform_point3(c / 16.0));
    let uv = [Vec2::new(u0, v0), Vec2::new(u1, v0), Vec2::new(u1, v1), Vec2::new(u0, v1)].map(|u| u.to_array());
    g.face(&WorldQuad { corners, uv, texture: Some(tex), color: [1.0; 4], light: Some(light), translucent: false });
}

pub fn draw(g: &mut dyn WorldGraphics, tex: WorldTexture, pose: Mat4, [x_rot, y_rot]: [f32; 2], shake: f32, light: Light) {
    // ArrowModel.setupAnim
    let quiver = if shake > 0.0 { -(shake * 3.0).sin() * shake } else { 0.0 };
    // mesh.transformed(pose -> pose.scaled(0.9))
    let at = pose * Mat4::from_rotation_y((y_rot - 90.0) * RAD) * Mat4::from_rotation_z((x_rot + quiver) * RAD) * Mat4::from_scale(Vec3::splat(0.9));
    let p = Vec3::new;
    // back：5×5 的尾羽，(0,0) 起，深 5 的片，西面的贴图在 (0, 5) 到 (5, 10)
    let back = at * Mat4::from_translation(p(-11.0, 0.0, 0.0) / 16.0) * Mat4::from_rotation_x(FRAC_PI_4) * Mat4::from_scale(Vec3::splat(0.8));
    sheet(g, tex, back, [p(0.0, -2.5, -2.5), p(0.0, -2.5, 2.5), p(0.0, 2.5, 2.5), p(0.0, 2.5, -2.5)], [0.0, 5.0 / 32.0, 5.0 / 32.0, 10.0 / 32.0], light);
    // cross_1、cross_2：16×4 的箭身，贴图高乘了 0.8：(0,0) 到 (16, 5)
    for turn in [FRAC_PI_4, FRAC_PI_4 * 3.0] {
        let m = at * Mat4::from_rotation_x(turn);
        sheet(g, tex, m, [p(-12.0, -2.0, 0.0), p(4.0, -2.0, 0.0), p(4.0, 2.0, 0.0), p(-12.0, 2.0, 0.0)], [0.0, 0.0, 0.5, 5.0 / 32.0], light);
    }
}

pub fn register(r: &mut Registrar) {
    let tex = r.register_world_texture("entity/projectiles/arrow");
    let tipped = r.register_world_texture("entity/projectiles/arrow_tipped");
    // `TippableArrowRenderer`：颜色当有符号数比。算出来的颜色最高 8 位是满的，是负数，所以药箭射出去也是普通箭的样子；
    // 只有 `custom_color` 没写最高 8 位的才用另一张
    for item in [crate::items::ARROW, "minecraft:tipped_arrow"] {
        r.register_thrown_item_renderer(item, move |g, c| draw(g, if c.color > 0 { tipped } else { tex }, c.pose, c.rot, c.shake, c.light));
    }
}
