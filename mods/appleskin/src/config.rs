//! 配置：固定为 AppleSkin 3.0.10+mc26.3 `squeek.appleskin.ModConfig` 的默认值（`<clinit>` 里 `define(name, true)` 八个、
//! `defineInRange("maxHudOverlayFlashAlpha", 0.65, 0.0, 1.0)`）。配置文件和配置界面不做（design.md Non-Goals）。

/// `showFoodValuesInTooltip`：按着 Shift 时提示框里显示饥饿和饱和度。
pub const SHOW_FOOD_VALUES_IN_TOOLTIP: bool = true;
/// `showFoodValuesInTooltipAlways`：不按 Shift 也显示。
pub const SHOW_FOOD_VALUES_IN_TOOLTIP_ALWAYS: bool = true;
/// `showSaturationHudOverlay`：饥饿条上画饱和度。
pub const SHOW_SATURATION_OVERLAY: bool = true;
/// `showFoodValuesHudOverlay`：画手上食物能恢复的饥饿和饱和度。
pub const SHOW_FOOD_VALUES_OVERLAY: bool = true;
/// `showFoodValuesHudOverlayWhenOffhand`：主手不行时看副手。
pub const SHOW_FOOD_VALUES_OVERLAY_WHEN_OFFHAND: bool = true;
/// `showFoodExhaustionHudUnderlay`：饥饿条后面画消耗度。
pub const SHOW_FOOD_EXHAUSTION_UNDERLAY: bool = true;
/// `showFoodHealthHudOverlay`：血条上画估算的回血。
pub const SHOW_FOOD_HEALTH_HUD_OVERLAY: bool = true;
/// `showVanillaAnimationsOverlay`：叠加跟着原版图标一起抖。
pub const SHOW_VANILLA_ANIMATION_OVERLAY: bool = true;
/// `maxHudOverlayFlashAlpha`：闪烁的图标最亮时的不透明度。
pub const MAX_HUD_OVERLAY_FLASH_ALPHA: f32 = 0.65;
