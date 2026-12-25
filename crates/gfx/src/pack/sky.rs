//! 天空的几何体：地平线、天空圆盘、晨昏的霞光、太阳、月亮、星星。
//! 照原版 26.3 net/minecraft/client/renderer/SkyRenderer.java 和
//! Iris 82c5f0ad net/irisshaders/iris/{pathways/HorizonRenderer,mixin/MixinSkyRenderer}.java。
//! 改动：扇形拆成三角形，几种顶点合成一种（位置、颜色、uv）；脚下的黑盘 Iris 不画，这里也不画。

use super::Scene;
use glam::{Mat4, Vec3};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use std::ops::Range;

pub const STRIDE: u32 = 36;
/// 一颗星一个四边形。
pub type Quad = [[f32; 3]; 4];

/// 天体的贴图：太阳在 (0, 0)，第 i 个月相在 (32 + i % 4 × 32, i / 4 × 32)，每个 32×32。
const SHEET: [f32; 2] = [160.0, 64.0];

/// 用哪条管线：程序和混合方式。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Sunset,
    Stars,
    Celestial,
}

pub const KINDS: [Kind; 4] = [Kind::Plain, Kind::Sunset, Kind::Stars, Kind::Celestial];

/// 一次绘制。
pub struct Item {
    pub kind: Kind,
    pub vertices: Range<u32>,
    pub view: Mat4,
    pub color: [f32; 4],
    /// 渲染阶段的编号
    pub stage: i32,
}

pub struct Sky {
    pub vertices: Vec<f32>,
    horizon: Range<u32>,
    disc: Range<u32>,
    sunset: Range<u32>,
    stars: Range<u32>,
    sun: Range<u32>,
    moon: Range<u32>,
}

/// `view_distance` 单位格。
pub fn build(view_distance: f32, stars: &[Quad]) -> Sky {
    let mut v: Vec<f32> = Vec::new();
    let mut put = |list: &[([f32; 3], f32, [f32; 2])]| {
        let from = v.len() as u32 / 9;
        for (p, alpha, uv) in list {
            v.extend([p[0], p[1], p[2], 1.0, 1.0, 1.0, *alpha, uv[0], uv[1]]);
        }
        from..v.len() as u32 / 9
    };
    let fan = |center: [f32; 3], ring: &[[f32; 3]], edge: f32| -> Vec<([f32; 3], f32, [f32; 2])> {
        ring.windows(2).flat_map(|w| [(center, 1.0, [0.0; 2]), (w[0], edge, [0.0; 2]), (w[1], edge, [0.0; 2])]).collect()
    };
    let radius = view_distance.min(256.0);
    let ring: Vec<_> = (0..=8).map(|i| -i as f32 * FRAC_PI_4).map(|a| [radius * a.cos(), 16.0, radius * a.sin()]).collect();
    let horizon = put(&fan([0.0, -16.0, 0.0], &ring, 1.0));
    let ring: Vec<_> = (-4..=4).map(|i| i as f32 * FRAC_PI_4).map(|a| [512.0 * a.cos(), 16.0, 512.0 * a.sin()]).collect();
    let disc = put(&fan([0.0, 16.0, 0.0], &ring, 1.0));
    let ring: Vec<_> = (0..=16).map(|i| i as f32 * PI / 8.0).map(|a| [a.sin() * 120.0, a.cos() * 120.0, -a.cos() * 40.0]).collect();
    let sunset = put(&fan([0.0, 100.0, 0.0], &ring, 0.0));
    let quad = |c: [([f32; 3], [f32; 2]); 4]| [0, 1, 2, 0, 2, 3].map(|i| (c[i].0, 1.0, c[i].1));
    let all: Vec<_> = stars.iter().flat_map(|s| quad(s.map(|p| (p, [0.0; 2])))).collect();
    let stars = put(&all);
    let corner = [[-1.0, 0.0, -1.0], [1.0, 0.0, -1.0], [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0]];
    let tile = |x: f32, y: f32| [x / SHEET[0], y / SHEET[1], (x + 32.0) / SHEET[0], (y + 32.0) / SHEET[1]];
    let [u0, v0, u1, v1] = tile(0.0, 0.0);
    let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    let sun = put(&quad(std::array::from_fn(|i| (corner[i], uv[i]))));
    let mut moons = Vec::new();
    for m in 0..8 {
        let [u0, v0, u1, v1] = tile(32.0 + (m % 4) as f32 * 32.0, (m / 4) as f32 * 32.0);
        let uv = [[u1, v1], [u0, v1], [u0, v0], [u1, v0]];
        moons.extend(quad(std::array::from_fn(|i| (corner[i], uv[i]))));
    }
    let moon = put(&moons);
    Sky { vertices: v, horizon, disc, sunset, stars, sun, moon }
}

impl Sky {
    /// 清完颜色就画的地平线。
    pub fn horizon(&self, s: &Scene) -> Item {
        let [r, g, b] = s.fog_color;
        Item { kind: Kind::Plain, vertices: self.horizon.clone(), view: s.view, color: [r, g, b, 1.0], stage: 1 }
    }

    /// 画地形之前的，按次序。`on` 是包里 `sky`、`sun`、`moon`、`stars` 四个开关，`path` 是太阳轨迹的倾角（度）。
    pub fn items(&self, s: &Scene, path: f32, on: [bool; 4]) -> Vec<Item> {
        let mut out = Vec::new();
        let sun = s.sun_angle.to_radians();
        let [r, g, b] = s.sky_color;
        if on[0] {
            out.push(Item { kind: Kind::Plain, vertices: self.disc.clone(), view: s.view, color: [r, g, b, 1.0], stage: 1 });
        }
        let alpha = s.sunset[3];
        // 眼睛在水里、岩浆里、雪里时不画霞光
        if alpha > 0.001 && s.eye_in == 0 {
            let turn = if sun.sin() < 0.0 { PI } else { 0.0 };
            let view = s.view * Mat4::from_rotation_x(FRAC_PI_2) * Mat4::from_rotation_z(turn + FRAC_PI_2) * Mat4::from_scale(Vec3::new(1.0, 1.0, alpha));
            out.push(Item { kind: Kind::Sunset, vertices: self.sunset.clone(), view, color: s.sunset, stage: 2 });
        }
        let base = s.view * Mat4::from_rotation_y(-FRAC_PI_2) * Mat4::from_rotation_z(path.to_radians());
        let body = |angle: f32, scale: f32| base * Mat4::from_rotation_x(angle) * Mat4::from_translation(Vec3::Y * 100.0) * Mat4::from_scale(Vec3::new(scale, 1.0, scale));
        let color = [1.0, 1.0, 1.0, 1.0 - s.rain];
        if on[1] {
            out.push(Item { kind: Kind::Celestial, vertices: self.sun.clone(), view: body(sun, 30.0), color, stage: 4 });
        }
        if on[2] {
            let from = self.moon.start + s.moon_phase.rem_euclid(8) as u32 * 6;
            out.push(Item { kind: Kind::Celestial, vertices: from..from + 6, view: body(s.moon_angle.to_radians(), 20.0), color, stage: 5 });
        }
        if on[3] && s.star_brightness > 0.0 {
            let view = base * Mat4::from_rotation_x(s.star_angle.to_radians());
            out.push(Item { kind: Kind::Stars, vertices: self.stars.clone(), view, color: [s.star_brightness; 4], stage: 6 });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 太阳画在 uniform `sunPosition` 说的那个方向上，轨迹倾斜以后也一样。
    #[test]
    fn the_sun_is_drawn_where_the_uniform_says() {
        let sky = build(128.0, &[]);
        for (angle, path) in [(0.0, 0.0), (40.0, 0.0), (300.0, 25.0), (120.0, -40.0)] {
            let mut d = shaderpack::PackDirectives::new();
            d.sun_path_rotation = path;
            let mut f = shaderpack::values::FrameValues::new(&d, Default::default());
            let s = Scene { sun_angle: angle, moon_angle: angle + 180.0, ..Default::default() };
            f.step(&s);
            let Some(shaderpack::Value::Vec3(want)) = f.get("sunPosition") else { panic!("没有 sunPosition") };
            let items = sky.items(&s, path, [true; 4]);
            let at = items.iter().find(|i| i.stage == 4).unwrap().view.transform_point3(Vec3::ZERO);
            assert!((at - Vec3::from(want)).length() < 0.01, "{angle} {path}: 画在 {at}，uniform 是 {want:?}");
        }
    }
}
