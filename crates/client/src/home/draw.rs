//! 各个老模组画方块上的东西共用的。

use gfx::EntityVertex;
use glam::Vec3;

/// 四个角一块面，颜色是 sRGB 数值。
pub fn quad(out: &mut Vec<EntityVertex>, p: [Vec3; 4], uv: [[f32; 2]; 4], color: [f32; 4], light: [f32; 2], info: [u32; 4]) {
    let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(Vec3::Y).to_array();
    for i in [0, 1, 2, 2, 3, 0] {
        out.push(EntityVertex { pos: p[i].to_array(), uv: uv[i], normal: n, color, light, info });
    }
}
