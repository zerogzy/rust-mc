//! 世界边界的四面墙，照抄原版 26.3 `WorldBorderRenderer`（openspec 变更 commands-world design.md D4）。
//! 改动：走枪械特效那一层，不单开管线；深度偏移没有，只留往里收的 0.01 格。红边在 `gui/vitals.rs`。

use crate::guns::look::{self, Paint};
use gfx::{FxVertex, ModelTexture};
use glam::{DVec3, Mat4, Vec3};
use sim::border::{Border, Bounds};
use world::swap::Swap;

/// `misc/forcefield`，换资源包时跟着换（`packswap::Looks`）；没有 jar 时不画。
pub static TEXTURE: Swap<assets::Rgba> = Swap::new();

/// 四个角：离相机的位置、贴图坐标。
type Wall = [(Vec3, [f32; 2]); 4];

/// 要画的墙和透明度。`reach`：视距（格）。
fn walls(b: &Bounds, eye: DVec3, reach: f64) -> (Vec<Wall>, f32) {
    let away = b.distance(eye.x, eye.z);
    // 离得远，或者在外面走远了
    if away >= reach || away < -reach {
        return (Vec::new(), 0.0);
    }
    let alpha = (1.0 - away / reach).powi(4).clamp(0.0, 1.0) as f32;
    let (min_x, max_x) = ((eye.x - reach).floor().max(b.min_x + 0.01), (eye.x + reach).ceil().min(b.max_x - 0.01));
    let (min_z, max_z) = ((eye.z - reach).floor().max(b.min_z + 0.01), (eye.z + reach).ceil().min(b.max_z - 0.01));
    // 一张贴图两格宽、两格高，和世界对齐
    let u = |min: f64, v: f64| ((min.floor() as i64 & 1) as f64 * 0.5 + (v - min) / 2.0) as f32;
    let half = reach * 4.0;
    let wall = |ends: [(f64, f64, f32); 2]| {
        let [a, z] = ends;
        let at = |(x, z, u): (f64, f64, f32), up: f64| {
            let y = eye.y.floor() + up * half;
            (DVec3::new(x - eye.x, y - eye.y, z - eye.z).as_vec3(), [u, (up * half / -2.0 - eye.y.floor().rem_euclid(2.0) / 2.0) as f32])
        };
        [at(a, -1.0), at(z, -1.0), at(z, 1.0), at(a, 1.0)]
    };
    let mut out = Vec::new();
    for (x, d) in [(b.min_x + 0.01, eye.x - b.min_x), (b.max_x - 0.01, b.max_x - eye.x)] {
        if d < reach && min_z < max_z {
            out.push(wall([(x, min_z, u(min_z, min_z)), (x, max_z, u(min_z, max_z))]));
        }
    }
    for (z, d) in [(b.min_z + 0.01, eye.z - b.min_z), (b.max_z - 0.01, b.max_z - eye.z)] {
        if d < reach && min_x < max_x {
            out.push(wall([(min_x, z, u(min_x, min_x)), (max_x, z, u(min_x, max_x))]));
        }
    }
    (out, alpha)
}

/// `clip`：离相机的位置 → 投影。`ms`：现在的毫秒数，3 秒滚一圈。
pub fn draw(paint: &mut Paint, border: &Border, eye: DVec3, clip: &Mat4, partial: f32, reach: f64, ms: u128) {
    let (list, alpha) = walls(&border.bounds_at(partial as f64), eye, reach);
    if list.is_empty() || alpha <= 0.0 {
        return;
    }
    let Some(img) = TEXTURE.get() else { return };
    // 放进显卡的贴图不能改，换一次包占一个编号
    let texture = look::texture_of(&format!("misc/forcefield#{}", world::visual::version()), || ModelTexture { width: img.width, height: img.height, pixels: img.pixels.clone() });
    let c = border.status().color();
    let color = [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0);
    let roll = (ms % 3000) as f32 / 3000.0;
    let quads: Vec<FxVertex> = list.iter().flatten().map(|(p, uv)| look::vert(*clip * p.extend(1.0), uv.map(|v| v + roll), [color[0], color[1], color[2], alpha], true)).collect();
    paint.fx(texture, None, true, &quads);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds(size: f64) -> Bounds {
        let mut b = Border::default();
        b.set_size(size);
        b.bounds()
    }

    #[test]
    fn far_border_draws_nothing() {
        assert!(walls(&Border::default().bounds(), DVec3::ZERO, 160.0).0.is_empty());
        assert!(walls(&bounds(400.0), DVec3::ZERO, 160.0).0.is_empty(), "四条边都在 200 格外");
    }

    #[test]
    fn only_near_sides_and_nearer_is_clearer() {
        let b = bounds(400.0);
        let (one, a) = walls(&b, DVec3::new(100.0, 70.0, 0.0), 160.0);
        assert_eq!(one.len(), 1, "只有东边在视距以内");
        assert!(one[0].iter().all(|(p, _)| (p.x - 99.99).abs() < 0.001));
        assert!((a - (1.0f32 - 100.0 / 160.0).powi(4)).abs() < 1e-6);
        let (two, nearer) = walls(&b, DVec3::new(190.0, 70.0, 190.0), 160.0);
        assert_eq!(two.len(), 2);
        assert!(nearer > a);
    }

    #[test]
    fn texture_stays_put_in_the_world() {
        // 相机挪了，同一处的贴图坐标差整数张
        let b = bounds(100.0);
        let v = |eye: DVec3| {
            let w = walls(&b, eye, 160.0).0[1];
            let (p, uv) = w[0];
            let (z, y) = (p.z as f64 + eye.z, p.y as f64 + eye.y);
            // 换算到世界原点那一处
            [uv[0] as f64 - z / 2.0, uv[1] as f64 + y / 2.0]
        };
        let (a, z) = (v(DVec3::new(20.0, 64.3, 5.5)), v(DVec3::new(20.0, 71.9, 9.1)));
        for (a, z) in a.into_iter().zip(z) {
            assert!(((a - z).rem_euclid(1.0) + 0.001).rem_euclid(1.0) < 0.002, "{a} {z}");
        }
    }
}
