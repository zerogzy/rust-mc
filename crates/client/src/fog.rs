//! 雾的颜色，照原版 26.3 `FogRenderer.computeFogColor`，每一步的次序也照它：
//!
//! 1. 底色：空气里照 `AtmosphericFogEnvironment.getBaseColor`（[`air`]），水、岩浆、细雪里各有各的（[`In::color`]）。
//! 2. 变暗：靠近世界最低处（[`crate::horizon`]）和失明取大的，乘剩下的平方；岩浆、细雪里不变暗。
//! 3. 血条让天空变暗（[`Steps::boss`]）。
//! 4. 提亮：水里看适应了多少，别处看夜视，朝着最亮的分量是 1 提。有一个分量是 0 的不提。
//!
//! 没有的：黑暗效果（引擎里没有这种效果）；各个群系自己的水下雾色（水里一律是默认的）。
//!
//! 原版画面和光影包用同一个结果。Iris（26.4 分支）交给包的 `fogColor` 就是 `setupFog` 的返回值（`MixinFogRenderer`）；
//! `skyColor` 直接取环境属性（`CommonUniforms.getSkyColor`），这几步都不经过。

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

    /// 底色；空气里的看天气和时间，是 `air`。
    pub fn color(self, air: Rgb) -> Rgb {
        let rgb = |n: u32| [16, 8, 0].map(|s| (n >> s & 255) as f32 / 255.0);
        match self {
            In::Air => air,
            // EnvironmentAttributes.WATER_FOG_COLOR 的默认值
            In::Water => rgb(0x050533),
            // LavaFogEnvironment、PowderedSnowFogEnvironment 的 COLOR
            In::Lava => rgb(0x991900),
            In::Snow => rgb(0x9FBBC8),
        }
    }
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
            near(Steps::default().apply(at.color(AIR), at), at.color(AIR));
        }
        near(In::Water.color(AIR), [0.019608, 0.019608, 0.2]);
        near(In::Lava.color(AIR), [0.6, 0.098039, 0.0]);
        near(In::Snow.color(AIR), [0.623529, 0.733333, 0.784314]);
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
        near(steps(|s| s.night = 1.0).apply(In::Lava.color(AIR), In::Lava), In::Lava.color(AIR));
        near(steps(|s| s.night = 1.0).apply(In::Snow.color(AIR), In::Snow), [0.795, 0.935, 1.0]);
    }

    /// 水里看久了提亮；出了水不算。
    #[test]
    fn 水里适应以后提亮() {
        let water = In::Water.color(AIR);
        near(steps(|s| s.water = 1.0).apply(water, In::Water), [0.098039, 0.098039, 1.0]);
        near(steps(|s| (s.water, s.void) = (1.0, 0.5)).apply(water, In::Water), [0.098039, 0.098039, 1.0]);
        near(steps(|s| s.water = 0.6).apply(water, In::Water), [0.066667, 0.066667, 0.68]);
        near(steps(|s| s.water = 1.0).apply(AIR, In::Air), AIR);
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
