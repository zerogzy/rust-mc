//! 雾的颜色，照原版 26.3 `FogRenderer.computeFogColor`，每一步的次序也照它：
//!
//! 1. 底色：空气里照 `AtmosphericFogEnvironment.getBaseColor`（[`air`]），水、岩浆、细雪里各有各的（[`In::color`]）。
//! 2. 变暗：靠近世界最低处（[`crate::horizon`]）和失明取大的，乘剩下的平方；岩浆、细雪里不变暗。
//! 3. 血条让天空变暗（[`Steps::boss`]）。
//! 4. 提亮：水里看适应了多少，别处看夜视，朝着最亮的分量是 1 提。有一个分量是 0 的不提。
//!
//! 水的底色和雾的远近各个群系不一样，按镜头周围的群系混（[`water_around`]），每刻取一次、帧内插值（[`WaterProbe`]），
//! 照 `EnvironmentAttributeProbe`。
//!
//! 没有的：黑暗效果（引擎里没有这种效果）。
//!
//! 原版画面和光影包用同一个结果。Iris（26.4 分支）交给包的 `fogColor` 就是 `setupFog` 的返回值（`MixinFogRenderer`）；
//! `skyColor` 直接取环境属性（`CommonUniforms.getSkyColor`），这几步都不经过。

use world::BiomeKey;
use world::biome::{Biomes, WaterFog};

pub type Rgb = [f32; 3];

/// 头在什么里面。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum In {
    Air,
    Water,
    Lava,
    Snow,
}

impl In {
    /// `attrs[11][0]` 的编号。
    pub fn of(n: f32) -> In {
        match n as i32 {
            1 => In::Water,
            2 => In::Lava,
            3 => In::Snow,
            _ => In::Air,
        }
    }

    /// 底色；空气里的看天气和时间，是 `air`；水里的看群系，是 `water`。
    pub fn color(self, air: Rgb, water: Rgb) -> Rgb {
        let rgb = |n: u32| [16, 8, 0].map(|s| (n >> s & 255) as f32 / 255.0);
        match self {
            In::Air => air,
            In::Water => water,
            // LavaFogEnvironment、PowderedSnowFogEnvironment 的 COLOR
            In::Lava => rgb(0x991900),
            In::Snow => rgb(0x9FBBC8),
        }
    }
}

/// `pos` 周围的群系混出来的水下雾（`GaussianSampler.sample` 加 `SpatialAttributeInterpolator`）：6×6×6 个四分之一格，
/// 越近份量越大。`at` 给四分之一格坐标的群系，没有的算默认的。
pub fn water_around(pos: glam::DVec3, biomes: &Biomes, at: impl Fn(i32, i32, i32) -> Option<BiomeKey>) -> WaterFog {
    const KERNEL: [f64; 7] = [0.0, 1.0, 4.0, 6.0, 4.0, 1.0, 0.0];
    let p = pos * 0.25 - 0.5;
    let (cell, part) = (p.floor().as_ivec3(), p - p.floor());
    let weight = |i: i32, part: f64| KERNEL[i as usize + 1] + (KERNEL[i as usize] - KERNEL[i as usize + 1]) * part;
    // 同一个群系的先加在一起，按第一次碰到的先后混
    let mut found: Vec<(Option<BiomeKey>, f64)> = Vec::new();
    for z in 0..6 {
        for x in 0..6 {
            for y in 0..6 {
                let w = weight(x, part.x) * weight(y, part.y) * weight(z, part.z);
                let b = at(cell.x - 2 + x, cell.y - 2 + y, cell.z - 2 + z);
                match found.iter_mut().find(|f| f.0 == b) {
                    Some(f) => f.1 += w,
                    None => found.push((b, w)),
                }
            }
        }
    }
    let (mut out, mut sum) = (WaterFog::DEFAULT, 0.0);
    for (b, w) in found {
        let fog = b.and_then(|b| biomes.get(b)).map_or(WaterFog::DEFAULT, |b| b.water_fog);
        sum += w;
        out = if sum == w { fog } else { out.lerp(fog, (w / sum) as f32) };
    }
    out
}

/// 水下雾上一刻和这一刻的值（`EnvironmentAttributeProbe.ValueProbe`）。
#[derive(Default)]
pub struct WaterProbe(Option<(u64, WaterFog, WaterFog)>);

impl WaterProbe {
    /// 头在水里的每一帧问一次；`tick` 是第几刻。隔了一刻以上没问过的（刚下水）从现在的值重新开始。
    pub fn at(&mut self, tick: u64, pt: f32, sample: impl FnOnce() -> WaterFog) -> WaterFog {
        let (old, new) = match self.0 {
            Some((t, old, new)) if t == tick => (old, new),
            Some((t, _, last)) if t + 1 == tick => (last, sample()),
            _ => {
                let now = sample();
                (now, now)
            }
        };
        self.0 = Some((tick, old, new));
        old.lerp(new, pt)
    }
}

/// 水里的雾多远全是雾：看不清时近一些（`WaterFogEnvironment.setupFog`）。
pub fn water_end(fog: WaterFog, vision: f32) -> f32 {
    fog.end * vision.max(0.25)
}

/// 交给光影包的 `fogStart`、`fogEnd`：头在水里是水的，失明时还是失明的（`FogRenderer.FOG_ENVIRONMENTS` 里失明在水前面）。
/// `air` 是空气里的，失明已经算在里面。
pub fn pack_distance(at: In, blind: bool, air: [f32; 2], water: [f32; 2]) -> [f32; 2] {
    if at == In::Water && !blind { water } else { air }
}

/// 空气里的底色。`a` = 环境属性（排列见 prelude.wgsl 的 Frame.env，天气已经算进去，失明还没有），
/// `view` = 视距（区块），`forward_x` = 镜头朝向的 x 分量。
pub fn air(a: &[[f32; 4]; 12], view: i32, forward_x: f32) -> Rgb {
    let mix = |a: Rgb, b: Rgb, k: f32| -> Rgb { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k) };
    let rgb = |c: [f32; 4]| [c[0], c[1], c[2]];
    let mut c = rgb(a[1]);
    // 朝着日出、日落看时混进霞光
    if view >= 4 {
        let look = forward_x * if a[8][0].to_radians().sin() > 0.0 { -1.0 } else { 1.0 };
        if look > 0.0 && a[6][3] > 0.0 {
            c = mix(c, rgb(a[6]), look * a[6][3]);
        }
    }
    let (rain, thunder) = (a[0][3], a[1][3]);
    let wet = [0.5, 0.5, 0.4].map(|k| (1.0 - rain * k) * (1.0 - thunder * 0.5));
    let sky = std::array::from_fn(|i| a[0][i] * wet[i]);
    let far = (a[9][2] / 16.0).min(view as f32);
    mix(c, sky, 1.0 - (0.25 + 0.75 * (far / 32.0).clamp(0.0, 1.0)).powf(0.25))
}

/// 底色以后的几步。
#[derive(Clone, Copy, Debug, Default)]
pub struct Steps {
    /// 靠近世界最低处变暗多少（`Horizon::void_darkness`）。
    pub void: f32,
    /// 失明还剩几刻。
    pub blind: Option<i32>,
    /// 血条让天空变暗了多少，0～1。
    pub boss: f32,
    /// 夜视的强度（`GameRenderer.nightVisionScale`），没有是 0。
    pub night: f32,
    /// 眼睛适应了水多少（`LocalPlayer.getWaterVision`）。
    pub water: f32,
}

impl Steps {
    pub fn apply(&self, mut c: Rgb, at: In) -> Rgb {
        // BlindnessFogEnvironment.getModifiedDarkness
        let dark = match self.blind {
            Some(left) if left <= 19 => (left as f32 / 20.0).max(self.void),
            Some(_) => 1.0,
            None => self.void,
        };
        if !matches!(at, In::Lava | In::Snow) {
            c = c.map(|v| v * (1.0 - dark) * (1.0 - dark));
        }
        for (v, k) in c.iter_mut().zip([0.7, 0.6, 0.6]) {
            *v *= 1.0 + (k - 1.0) * self.boss;
        }
        let lift = if at == In::Water { self.water } else { self.night };
        if c.iter().all(|&v| v != 0.0) {
            let top = c[0].max(c[1]).max(c[2]);
            c = c.map(|v| v + (v / top - v) * lift);
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AIR: Rgb = [0.25, 0.375, 0.5];
    const WATER: Rgb = WaterFog::DEFAULT.color;

    #[track_caller]
    fn near(got: Rgb, want: Rgb) {
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5), "得到 {got:?}，应该是 {want:?}");
    }

    fn steps(f: impl FnOnce(&mut Steps)) -> Steps {
        let mut s = Steps::default();
        f(&mut s);
        s
    }

    #[test]
    fn 什么都没有时是底色() {
        for at in [In::Air, In::Water, In::Lava, In::Snow] {
            near(Steps::default().apply(at.color(AIR, WATER), at), at.color(AIR, WATER));
        }
        near(In::Water.color(AIR, WATER), [0.019608, 0.019608, 0.2]);
        near(In::Lava.color(AIR, WATER), [0.6, 0.098039, 0.0]);
        near(In::Snow.color(AIR, WATER), [0.623529, 0.733333, 0.784314]);
        assert_eq!([0.0, 1.0, 2.0, 3.0].map(In::of), [In::Air, In::Water, In::Lava, In::Snow]);
    }

    /// 世界最低处：乘没变暗部分的平方；岩浆、细雪里不变暗。
    #[test]
    fn 世界最低处变暗() {
        let s = steps(|s| s.void = 0.5);
        near(s.apply(AIR, In::Air), AIR.map(|c| c * 0.25));
        near(s.apply(AIR, In::Water), AIR.map(|c| c * 0.25));
        near(s.apply(AIR, In::Lava), AIR);
        near(s.apply(AIR, In::Snow), AIR);
        near(steps(|s| s.void = 1.0).apply(AIR, In::Air), [0.0; 3]);
    }

    /// 失明：剩 20 刻以上全黑，最后 19 刻慢慢散，和世界最低处的取大的、不是乘起来。
    #[test]
    fn 失明变暗() {
        let blind = |left, void| steps(|s| (s.blind, s.void) = (Some(left), void)).apply(AIR, In::Air);
        near(blind(200, 0.0), [0.0; 3]);
        near(blind(20, 0.0), [0.0; 3]);
        near(blind(10, 0.0), AIR.map(|c| c * 0.25));
        near(blind(10, 0.25), AIR.map(|c| c * 0.25));
        near(blind(5, 0.5), AIR.map(|c| c * 0.25));
        near(steps(|s| s.blind = Some(200)).apply(AIR, In::Lava), AIR);
    }

    #[test]
    fn 血条变暗() {
        near(steps(|s| s.boss = 1.0).apply(AIR, In::Air), [0.175, 0.225, 0.3]);
        near(steps(|s| s.boss = 0.5).apply(AIR, In::Air), [0.2125, 0.3, 0.4]);
        near(steps(|s| s.boss = 1.0).apply(AIR, In::Lava), [0.175, 0.225, 0.3]);
    }

    /// 夜视：在变暗以后朝最亮的分量是 1 提；水里不看夜视。
    #[test]
    fn 夜视提亮() {
        near(steps(|s| s.night = 1.0).apply(AIR, In::Air), [0.5, 0.75, 1.0]);
        near(steps(|s| s.night = 0.5).apply(AIR, In::Air), [0.375, 0.5625, 0.75]);
        near(steps(|s| (s.night, s.void) = (1.0, 0.5)).apply(AIR, In::Air), [0.5, 0.75, 1.0]);
        near(steps(|s| (s.night, s.void) = (0.5, 0.5)).apply(AIR, In::Air), [0.28125, 0.421875, 0.5625]);
        near(steps(|s| (s.night, s.void) = (1.0, 1.0)).apply(AIR, In::Air), [0.0; 3]);
        near(steps(|s| s.night = 1.0).apply(AIR, In::Water), AIR);
        // 岩浆没有蓝色，不提；细雪提
        near(steps(|s| s.night = 1.0).apply(In::Lava.color(AIR, WATER), In::Lava), In::Lava.color(AIR, WATER));
        near(steps(|s| s.night = 1.0).apply(In::Snow.color(AIR, WATER), In::Snow), [0.795, 0.935, 1.0]);
    }

    /// 水里看久了提亮；出了水不算。
    #[test]
    fn 水里适应以后提亮() {
        let water = In::Water.color(AIR, WATER);
        near(steps(|s| s.water = 1.0).apply(water, In::Water), [0.098039, 0.098039, 1.0]);
        near(steps(|s| (s.water, s.void) = (1.0, 0.5)).apply(water, In::Water), [0.098039, 0.098039, 1.0]);
        near(steps(|s| s.water = 0.6).apply(water, In::Water), [0.066667, 0.066667, 0.68]);
        near(steps(|s| s.water = 1.0).apply(AIR, In::Air), AIR);
    }

    fn biomes() -> Biomes {
        let of = |attributes: &str| format!(r##"{{"temperature": 0.8, "downfall": 0.4, "has_precipitation": true, "effects": {{"water_color": "#3f76e4"}}, "attributes": {{{attributes}}}}}"##);
        let swamp = of(r##""minecraft:visual/water_fog_color": "#ff0033", "minecraft:visual/water_fog_end_distance": {"argument": 0.5, "modifier": "multiply"}"##);
        let far = of(r##""minecraft:visual/water_fog_start_distance": 8.0, "minecraft:visual/water_fog_end_distance": 200.0"##);
        Biomes::from_json(&[("minecraft:plains", &of("")), ("minecraft:swamp", &swamp), ("minecraft:river", &far)], Default::default()).unwrap()
    }

    #[track_caller]
    fn same(got: WaterFog, want: WaterFog) {
        near(got.color, want.color);
        near([got.start, got.end, 0.0], [want.start, want.end, 0.0]);
    }

    /// 群系自己的水下雾色、起点、终点；没写的是默认的，不认识的写法报错。
    #[test]
    fn 群系的水下雾() {
        let at = |name: &'static str| water_around(glam::DVec3::new(3.0, 50.0, -7.0), &biomes(), |_, _, _| Some(BiomeKey::of(name)));
        same(at("minecraft:plains"), WaterFog::DEFAULT);
        same(at("minecraft:swamp"), WaterFog { color: [1.0, 0.0, 0.2], start: -8.0, end: 48.0 });
        same(at("minecraft:river"), WaterFog { start: 8.0, end: 200.0, ..WaterFog::DEFAULT });
        same(water_around(glam::DVec3::ZERO, &biomes(), |_, _, _| None), WaterFog::DEFAULT);
        let odd = r##"{"temperature": 0.8, "downfall": 0.4, "has_precipitation": true, "effects": {"water_color": "#3f76e4"}, "attributes": {"minecraft:visual/water_fog_end_distance": {"argument": 1, "modifier": "no"}}}"##;
        assert!(Biomes::from_json(&[("minecraft:plains", odd)], Default::default()).is_err());
    }

    /// 群系交界处按 1 4 6 4 1 的份量混，走过去时连续地变。x < 0 是沼泽、别处是平原。
    #[test]
    fn 水下雾在群系交界处混() {
        let biomes = biomes();
        // 平原占几成，看终点：沼泽 48，平原 96
        let along = |f: &dyn Fn(i32, i32, i32) -> bool, p: [f64; 3]| {
            let fog = water_around(p.into(), &biomes, |x, y, z| Some(BiomeKey::of(if f(x, y, z) { "minecraft:swamp" } else { "minecraft:plains" })));
            let k = (fog.end - 48.0) / 48.0;
            near(fog.color, [1.0 + (WATER[0] - 1.0) * k, WATER[1] * k, 0.2]);
            k
        };
        let close = |a: f32, b: f32| assert!((a - b).abs() < 1e-5, "平原占 {a}，应该是 {b}");
        for (axis, west) in [(0, &(|x, _, _| x < 0) as &dyn Fn(i32, i32, i32) -> bool), (1, &|_, y, _| y < 0), (2, &|_, _, z| z < 0)] {
            let at = |d: f64| {
                let mut p = [1.0; 3];
                p[axis] = d;
                along(west, p)
            };
            // 正中间的四分之一格份量最大：格子中心在 2，那一格和右边两格是平原
            close(at(2.0), 11.0 / 16.0);
            close(at(0.0), 0.5);
            close(at(-2.0), 5.0 / 16.0);
            close(at(1.0), (11.0 / 16.0 + 0.5) / 2.0);
            close(at(12.0), 1.0);
            close(at(-12.0), 0.0);
        }
    }

    /// 每刻取一次，帧内从上一刻的值变到这一刻的；刚下水时没有上一刻。
    #[test]
    fn 水下雾每刻取一次() {
        let fog = |end: f32| WaterFog { end, ..WaterFog::DEFAULT };
        let mut p = WaterProbe::default();
        let mut end = |tick, pt, now: Option<f32>| p.at(tick, pt, || fog(now.expect("这一刻已经取过了"))).end;
        assert_eq!(end(5, 0.5, Some(40.0)), 40.0);
        assert_eq!(end(5, 0.75, None), 40.0);
        assert_eq!(end(6, 0.25, Some(80.0)), 50.0);
        assert_eq!(end(6, 0.5, None), 60.0);
        assert_eq!(end(7, 0.5, Some(80.0)), 80.0);
        assert_eq!(end(9, 0.0, Some(20.0)), 20.0);
        assert_eq!(end(1, 0.0, Some(30.0)), 30.0);
    }

    #[test]
    fn 水里看不清时雾近() {
        let swamp = WaterFog { end: 81.6, ..WaterFog::DEFAULT };
        near([0.0, 0.5, 1.0].map(|v| water_end(swamp, v)), [20.4, 40.8, 81.6]);
    }

    /// 水里的底色是给进来的那个（群系混出来的），别处不看它。
    #[test]
    fn 水里的底色看群系() {
        let swamp = [0.137255, 0.137255, 0.090196];
        assert_eq!(In::Water.color(AIR, swamp), swamp);
        for at in [In::Air, In::Lava, In::Snow] {
            assert_eq!(at.color(AIR, swamp), at.color(AIR, WATER));
        }
    }

    #[test]
    fn 光影包的雾多远() {
        let (air, water) = ([0.0, 1024.0], [-8.0, 81.6]);
        assert_eq!(pack_distance(In::Water, false, air, water), water);
        assert_eq!(pack_distance(In::Water, true, air, water), air);
        for at in [In::Air, In::Lava, In::Snow] {
            assert_eq!(pack_distance(at, false, air, water), air);
        }
    }

    /// 血条在提亮以前：先各乘各的，再提到最亮的是 1。
    #[test]
    fn 几步的次序() {
        near(steps(|s| (s.boss, s.night, s.void) = (1.0, 1.0, 0.5)).apply(AIR, In::Air), [0.583333, 0.75, 1.0]);
    }

    /// 空气里的底色（AtmosphericFogEnvironment.getBaseColor）。
    #[test]
    fn 空气里的底色() {
        let mut a = [[0.0; 4]; 12];
        (a[0], a[1], a[6]) = ([0.5, 0.6, 1.0, 0.0], [0.8, 0.8, 0.8, 0.0], [1.0, 0.4, 0.2, 0.5]);
        a[8][0] = 90.0;
        a[9][2] = 512.0;
        // 视距 32：不混天空色。太阳角在 0～180 之间时霞光在 -x
        near(air(&a, 32, 1.0), [0.8; 3]);
        near(air(&a, 32, -1.0), [0.9, 0.6, 0.5]);
        near(air(&a, 32, -0.5), [0.85, 0.7, 0.65]);
        a[8][0] = 270.0;
        near(air(&a, 32, 1.0), [0.9, 0.6, 0.5]);
        // 视距不到 4 没有霞光；混天空色的份量 1 - (0.25 + 0.75 × 2/32)^0.25
        let k = 1.0 - 0.296875f32.powf(0.25);
        near(air(&a, 2, 1.0), [0.8 - 0.3 * k, 0.8 - 0.2 * k, 0.8 + 0.2 * k]);
        // 下雨打雷：天空色再暗一遍
        (a[0][3], a[1][3]) = (1.0, 1.0);
        near(air(&a, 2, -1.0), [0.8 + (0.125 - 0.8) * k, 0.8 + (0.15 - 0.8) * k, 0.8 + (0.3 - 0.8) * k]);
    }
}
