//! 世界最低处和地平线怎么影响雾和天空，照原版 26.3：
//!
//! - `ClientLevel.ClientLevelData.{getHorizonHeight, voidDarknessOnsetRange}`：地平线多高、虚空变暗从多高开始，
//!   超平坦的世界和别的不一样。
//! - `FogRenderer.computeFogColor`：相机靠近世界最低处时雾色变黑（[`Horizon::void_darkness`]），接下去的几步在 [`crate::fog`]。
//! - `SkyRenderer.shouldRenderDarkDisc`：眼睛低于地平线时盖上黑色的盘（[`Horizon::dark_disc`]）。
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

#[cfg(test)]
mod tests {
    use super::*;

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
