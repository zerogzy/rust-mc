//! 雨、雪、闪电的画面，以及下雨打雷时天空的颜色（原版 WeatherEffectRenderer、LightningBoltRenderer、WeatherAttributes）。

use glam::{DVec3, Vec3};
use gfx::EntityVertex;
use sim::level::Level;
use world::stream::Streamer;
use world::visual::BIG;

use crate::blockitem::Verts;
use crate::entities::SPRITES;
use crate::game::drops::Rng;

/// entity.wgsl 的贴图编号：纯白、竖着切成 4 层的雨雪。
const TEX_WHITE: u32 = 4;
const TEX_COLUMN: u32 = 5;
/// 材质类别：雨雪、自己发光。
const KIND_RAIN: u32 = 5;
const KIND_GLOW: u32 = 4;

/// 雨和雪的贴图各切成 4 段，烘焙时要一起读。
pub fn textures() -> Vec<String> {
    ["rain", "snow"].iter().flat_map(|n| (0..4).map(move |k| format!("environment/{n}|{k}"))).collect()
}

fn first_layer(n: &str) -> Option<u32> {
    Some(SPRITES.get()?.get(&format!("environment/{n}|0"))?.0 & !BIG)
}

pub fn emit(out: &mut Verts, lv: &Level, weather: &sim::weather::Weather, st: &Streamer, cam: DVec3, pt: f32) {
    columns(out, lv, weather, st, cam, pt);
    for b in &lv.bolts {
        bolt(out, b.seed, (b.pos - cam).as_vec3());
    }
}

fn columns(out: &mut Verts, lv: &Level, weather: &sim::weather::Weather, st: &Streamer, cam: DVec3, pt: f32) {
    let rain = weather.levels(pt)[0];
    let (Some(wet), Some(snow)) = (first_layer("rain"), first_layer("snow")) else { return };
    if rain <= 0.0 {
        return;
    }
    // 雨柱画到多远（格）
    let far = crate::drawopts::weather_radius();
    let c = cam.floor().as_ivec3();
    let ticks = lv.time as i64;
    let mut list = Vec::new();
    for z in c.z - far..=c.z + far {
        for x in c.x - far..=c.x + far {
            let climate = st.climate(x, z);
            if !climate.rain {
                continue;
            }
            let roof = st.roof(x, z);
            let (y0, y1) = ((c.y - far).max(roof), (c.y + far).max(roof));
            if y0 >= y1 {
                continue;
            }
            let d = glam::DVec2::new(x as f64 + 0.5 - cam.x, z as f64 + 0.5 - cam.z).as_vec2();
            list.push((d.length_squared(), x, z, y0, y1, climate.cold(y0), d));
        }
    }
    // 半透明：先画远的
    list.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (d2, x, z, y0, y1, cold, d) in list {
        let seed = (x.wrapping_mul(x).wrapping_mul(3121).wrapping_add(x.wrapping_mul(45_238_971))) ^ (z.wrapping_mul(z).wrapping_mul(418_711).wrapping_add(z.wrapping_mul(13_761)));
        let mut r = Rng::new((seed as u32 as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (s, b) = st.light_at(x, c.y.max(y0), z);
        let (mut light, u, v, most) = ([s as f32 / 15.0, b as f32 / 15.0], 0.0, 0.0, 1.0);
        let (layer, u, v, most) = if cold {
            let t = ticks as f32 + pt;
            let mut gauss = || (0..6).map(|_| r.f()).sum::<f32>() - 3.0;
            let (g, h) = (gauss(), gauss());
            // 雪要亮一点
            light = light.map(|l| (l * 3.0 + 1.0) / 4.0);
            (snow, u + r.f() + t * 0.01 * g, v + r.f() + t * h * 0.001 - ((ticks & 511) as f32 + pt) / 512.0, 0.8)
        } else {
            let t = (ticks & 0x1FFFF) as i32 + (seed & 255);
            let speed = 3.0 + r.f();
            (wet, u, -((t as f32 + pt) / 32.0 * speed).rem_euclid(32.0), most)
        };
        let near = (d2 / (far * far) as f32).min(1.0);
        let color = [1.0, 1.0, 1.0, (most + (0.5 - most) * near) * rain];
        let side = glam::Vec2::new(-d.y, d.x).normalize_or_zero() * 0.5;
        let normal = Vec3::new(-d.x, 0.0, -d.y).normalize_or(Vec3::Z).to_array();
        let at = |k: f32, y: i32, uu: f32| EntityVertex {
            pos: [d.x + side.x * k, (y as f64 - cam.y) as f32, d.y + side.y * k],
            uv: [u + uu, v - y as f32 * 0.25],
            normal,
            color,
            light,
            info: [TEX_COLUMN, layer, KIND_RAIN, 0],
        };
        let q = [at(-1.0, y1, 0.0), at(1.0, y1, 1.0), at(1.0, y0, 1.0), at(-1.0, y0, 0.0)];
        out.glass.extend([0, 1, 2, 2, 3, 0].map(|i| q[i]));
    }
}

/// 一道闪电：8 段、每段 16 格，主干加两个分叉，4 层套着画。
fn bolt(out: &mut Verts, seed: u64, at: Vec3) {
    let start = || Rng::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let step = |r: &mut Rng, n: i32| ((r.f() * (n * 2 + 1) as f32) as i32 - n) as f32;
    let mut r = start();
    let (mut xs, mut x, mut z) = ([(0.0f32, 0.0f32); 8], 0.0, 0.0);
    for h in (0..8).rev() {
        xs[h] = (x, z);
        x += step(&mut r, 5);
        z += step(&mut r, 5);
    }
    for layer in 0..4 {
        let mut r = start();
        for branch in 0..3usize {
            let first = 7 - branch;
            let last = if branch == 0 { 0 } else { first - 2 };
            let mut p = (xs[first].0 - x, xs[first].1 - z);
            for h in (last..=first).rev() {
                let q = p;
                let n = if branch == 0 { 5 } else { 15 };
                p.0 += step(&mut r, n);
                p.1 += step(&mut r, n);
                let (mut top, mut low) = (0.1 + layer as f32 * 0.2, 0.1 + layer as f32 * 0.2);
                if branch == 0 {
                    top *= h as f32 * 0.1 + 1.0;
                    low *= (h as f32 - 1.0) * 0.1 + 1.0;
                }
                let (y0, y1) = (h as f32 * 16.0, (h + 1) as f32 * 16.0);
                for [rx, rz, lx, lz] in [[-1.0, -1.0, 1.0, -1.0], [1.0, -1.0, 1.0, 1.0], [1.0, 1.0, -1.0, 1.0], [-1.0, 1.0, -1.0, -1.0f32]] {
                    let v = |c: (f32, f32), y: f32, r: f32, sx: f32, sz: f32| EntityVertex {
                        pos: (at + Vec3::new(c.0 + sx * r, y, c.1 + sz * r)).to_array(),
                        uv: [0.0; 2],
                        normal: [0.0, 1.0, 0.0],
                        color: [0.86, 0.88, 1.0, 0.3],
                        light: [1.0, 1.0],
                        info: [TEX_WHITE, 0, KIND_GLOW, 0],
                    };
                    let f = [v(p, y0, low, rx, rz), v(q, y1, top, rx, rz), v(q, y1, top, lx, lz), v(p, y0, low, lx, lz)];
                    out.glass.extend([0, 1, 2, 2, 3, 0].map(|i| f[i]));
                }
            }
        }
    }
}

/// 下雨打雷对环境颜色的影响。排列见 prelude.wgsl 的 Frame.env。fog = 雨雾的浓度 0..1。
pub fn tint(a: &mut [[f32; 4]; 12], [rain, thunder]: [f32; 2], fog: f32) {
    let mix = |c: &mut f32, to: f32, k: f32| *c += (to - *c) * k;
    let gray = |c: &mut [f32; 4], bright: f32, amount: f32, k: f32| {
        let g = (c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11) * bright;
        (0..3).for_each(|i| mix(&mut c[i], g, amount * k));
    };
    for (k, t) in [((rain - thunder).max(0.0), false), (thunder, true)] {
        let pick = |a: f32, b: f32| if t { b } else { a };
        gray(&mut a[0], pick(0.6, 0.24), pick(0.75, 0.94), k);
        gray(&mut a[2], pick(0.24, 0.095), pick(0.5, 0.94), k);
        let (f, fb) = (pick(0.5, 0.25), pick(0.6, 0.3));
        for c in [1, 6] {
            for (i, m) in [f, f, fb].into_iter().enumerate() {
                a[c][i] *= 1.0 + (m - 1.0) * k;
            }
        }
        for (i, n) in [0.48, 0.48, 1.0].into_iter().enumerate() {
            mix(&mut a[3][i], n, pick(0.3125, 0.52734375) * k);
        }
        mix(&mut a[7][0], 0.24, pick(0.3125, 0.52734375) * k);
        a[7][1] *= 1.0 - k;
    }
    // 雨雾（AtmosphericFogEnvironment.setupFog）
    a[9][0] -= 160.0 * fog;
    a[9][1] = (a[9][1] - 256.0 * fog).max(a[9][1].min(96.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// vanilla-clouds / 云的颜色 / 下雨打雷。原版 `WeatherAttributes`：雨 BlendToGray(0.24, 0.5)，雷 (0.095, 0.94)
    #[test]
    fn clouds_turn_gray_in_rain_and_thunder() {
        for (levels, want) in [([0.0, 0.0], 1.0), ([1.0, 0.0], 0.62), ([1.0, 1.0], 0.1493)] {
            let mut a = [[0.0; 4]; 12];
            a[2] = [1.0, 1.0, 1.0, 0.8];
            tint(&mut a, levels, 0.0);
            assert!(a[2][..3].iter().all(|c| (c - want).abs() < 1e-3), "{levels:?} {:?}", a[2]);
            assert_eq!(a[2][3], 0.8);
        }
    }
}
