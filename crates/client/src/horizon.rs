//! 世界最低处和地平线怎么影响雾和天空，照原版 26.3：
//!
//! - `ClientLevel.ClientLevelData.{getHorizonHeight, voidDarknessOnsetRange}`：地平线多高、虚空变暗从多高开始，
//!   超平坦的世界和别的不一样。
//! - `FogRenderer.computeFogColor`：相机靠近世界最低处时雾色变黑（[`Horizon::void_darkness`]）。
//! - `SkyRenderer.shouldRenderDarkDisc`：眼睛低于地平线时盖上黑色的盘（[`Horizon::dark_disc`]）。
//!
//! 光影包拿到的雾色也是变暗以后的（[`pack_colors`]）。
//!
//! 光照贴图（`LightmapRenderStateExtractor`）不看世界高度。

use world::LevelHeight;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Horizon {
    /// 世界最低一层。
    pub min_y: i32,
    /// 是不是超平坦。
    pub flat: bool,
}

impl Horizon {
    /// `told` = 服务端在 `login`、`respawn` 里说的是不是超平坦；没有服务端说的（单人、世界就在这边）看 `here`。
    pub fn new(height: LevelHeight, told: Option<bool>, here: bool) -> Horizon {
        Horizon { min_y: height.min_y(), flat: told.unwrap_or(here) }
    }

    /// 地平线的高度。
    pub fn height(self) -> f64 {
        if self.flat { self.min_y as f64 } else { 63.0 }
    }

    /// 离世界最低处多少格开始变暗。
    pub fn onset_range(self) -> f32 {
        if self.flat { 1.0 } else { 32.0 }
    }

    /// 雾色变暗多少，0 = 不变，1 = 全黑。`camera_y` 是相机的高度，不是人的眼睛。
    pub fn void_darkness(self, camera_y: f64) -> f32 {
        let range = self.onset_range();
        ((range + self.min_y as f32 - camera_y as f32) / range).clamp(0.0, 1.0)
    }

    /// 画不画地平线下的暗盘。`eye_y` 是玩家眼睛的高度（第三人称时也是），`under_water` = 眼睛在水里。
    pub fn dark_disc(self, eye_y: f64, under_water: bool) -> bool {
        eye_y - self.height() < 0.0 && !under_water
    }
}

/// 交给光影包的天空色、雾色（`skyColor`、`fogColor`），照 Iris 26.4 分支：
///
/// - `fogColor` 取 `FogRenderer.setupFog` 的返回值（`MixinFogRenderer`），已经照世界最低处变暗；岩浆、细雪里不变暗。
/// - `skyColor` 直接取环境属性（`CommonUniforms.getSkyColor`），不变暗。
pub fn pack_colors(env: &gfx::Environment) -> ([f32; 3], [f32; 3]) {
    let rgb = |c: [f32; 4]| [c[0], c[1], c[2]];
    // attrs[11][0]：头在什么里面，2 岩浆、3 细雪
    let dark = if env.attrs[11][0] >= 2.0 { 0.0 } else { env.void_darkness };
    let bright = (1.0 - dark) * (1.0 - dark);
    (rgb(env.attrs[0]), rgb(env.attrs[1]).map(|c| c * bright))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 光影包拿到的颜色：雾色照原版变暗（亮度是没变暗部分的平方），天空色不变；岩浆、细雪里雾色也不变。
    #[test]
    fn 光影包的雾色跟着虚空变暗() {
        let (sky, fog) = ([0.5, 0.625, 1.0], [0.75, 0.875, 1.0]);
        let colors = |h: Horizon, y: f64, eye_in: f32| {
            let mut env = gfx::Environment { void_darkness: h.void_darkness(y), ..Default::default() };
            // 第四个数放的是别的东西（雨、雷），不能混进颜色
            env.attrs[0] = [sky[0], sky[1], sky[2], 0.25];
            env.attrs[1] = [fog[0], fog[1], fog[2], 0.25];
            env.attrs[11][0] = eye_in;
            pack_colors(&env)
        };
        let (air, water, lava, snow) = (0.0, 1.0, 2.0, 3.0);
        for (h, y, eye_in, bright) in [
            (NORMAL, 100.0, air, 1.0),
            (NORMAL, -32.0, air, 1.0),
            (NORMAL, -48.0, air, 0.25),
            (NORMAL, -48.0, water, 0.25),
            (NORMAL, -48.0, lava, 1.0),
            (NORMAL, -48.0, snow, 1.0),
            (NORMAL, -64.0, air, 0.0),
            // 超平坦只有最底下一格才暗
            (FLAT, -58.38, air, 1.0),
            (FLAT, -63.5, air, 0.25),
        ] {
            assert_eq!(colors(h, y, eye_in), (sky, fog.map(|c| c * bright)), "{h:?} 相机在 {y}，头在 {eye_in} 里");
        }
    }

    const NORMAL: Horizon = Horizon { min_y: -64, flat: false };
    const FLAT: Horizon = Horizon { min_y: -64, flat: true };

    #[test]
    fn 地平线和变暗的范围() {
        assert_eq!((NORMAL.height(), NORMAL.onset_range()), (63.0, 32.0));
        assert_eq!((FLAT.height(), FLAT.onset_range()), (-64.0, 1.0));
        // 厚平地从 0 开始，跟着世界真正的最低处走
        let thick = Horizon { min_y: 0, flat: true };
        assert_eq!((thick.height(), thick.void_darkness(1.0), thick.void_darkness(0.0)), (0.0, 0.0, 1.0));
    }

    /// 普通世界：−32 以上一点不暗，再往下 32 格变到全黑。
    #[test]
    fn 普通世界的虚空变暗() {
        for (y, want) in [(100.0, 0.0), (0.0, 0.0), (-32.0, 0.0), (-40.0, 0.25), (-48.0, 0.5), (-64.0, 1.0), (-80.0, 1.0)] {
            assert_eq!(NORMAL.void_darkness(y), want, "相机在 {y}");
        }
    }

    /// 超平坦：站在草地上（脚下 −60，眼睛 −58.38）不暗，只有最底下一格才暗。
    #[test]
    fn 超平坦的虚空变暗() {
        for (y, want) in [(-58.38, 0.0), (-63.0, 0.0), (-63.5, 0.5), (-64.0, 1.0), (-70.0, 1.0)] {
            assert_eq!(FLAT.void_darkness(y), want, "相机在 {y}");
        }
    }

    #[test]
    fn 暗盘() {
        assert!(!NORMAL.dark_disc(63.0, false), "正好在地平线上不画");
        assert!(NORMAL.dark_disc(62.9, false));
        assert!(!NORMAL.dark_disc(40.0, true), "眼睛在水里不画");
        assert!(!FLAT.dark_disc(-58.38, false), "站在超平坦的地上不画");
        assert!(FLAT.dark_disc(-64.1, false));
    }

    /// 连着服务器时这边的地形是占位的，听服务器的。
    #[test]
    fn 是不是超平坦听服务端的() {
        let h = LevelHeight::new(-64, 384).unwrap();
        assert_eq!(Horizon::new(h, Some(false), true), NORMAL);
        assert_eq!(Horizon::new(h, Some(true), false), FLAT);
        assert_eq!(Horizon::new(h, None, true), FLAT);
        assert_eq!(Horizon::new(h, None, false), NORMAL);
    }
}
