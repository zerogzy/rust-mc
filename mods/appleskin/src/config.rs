//! 配置 `appleskin-client.toml`（openspec 变更 mod-config-commands，design.md D4）。
//!
//! 照抄 AppleSkin 3.0.10+mc26.3 `squeek/appleskin/ModConfig.class` 的 `<clinit>`：配置项的名字、先后、默认值、注释。
//! 26.3 版的 jar 里没有 `showFoodStatsInDebugOverlay`（1.21.1 版有）。

use modapi::{ConfigBuilder, ConfigSpec, ConfigType, ConfigValue, Registrar};

/// `ModConfig` 的静态字段。
#[derive(Clone)]
pub struct Config {
    /// 按着 Shift 时提示框里显示饥饿和饱和度。
    pub show_food_values_in_tooltip: ConfigValue<bool>,
    /// 不按 Shift 也显示。
    pub show_food_values_in_tooltip_always: ConfigValue<bool>,
    /// 饥饿条上画饱和度。
    pub show_saturation_overlay: ConfigValue<bool>,
    /// 画手上食物能恢复的饥饿和饱和度。
    pub show_food_values_overlay: ConfigValue<bool>,
    /// 主手不行时看副手。
    pub show_food_values_overlay_when_offhand: ConfigValue<bool>,
    /// 饥饿条后面画消耗度。
    pub show_food_exhaustion_underlay: ConfigValue<bool>,
    /// 血条上画估算的回血。
    pub show_food_health_hud_overlay: ConfigValue<bool>,
    /// 叠加跟着原版图标一起抖。
    pub show_vanilla_animation_overlay: ConfigValue<bool>,
    /// 闪烁的图标最亮时的不透明度。
    pub max_hud_overlay_flash_alpha: ConfigValue<f64>,
}

impl Config {
    fn declare(b: &mut ConfigBuilder) -> Self {
        b.push("client");
        let c = Self {
            show_food_values_in_tooltip: b
                .comment("If true, shows the hunger and saturation values of food in its tooltip while holding SHIFT")
                .define("showFoodValuesInTooltip", true),
            show_food_values_in_tooltip_always: b
                .comment("If true, shows the hunger and saturation values of food in its tooltip automatically (without needing to hold SHIFT)")
                .define("showFoodValuesInTooltipAlways", true),
            show_saturation_overlay: b.comment("If true, shows your current saturation level overlayed on the hunger bar").define("showSaturationHudOverlay", true),
            show_food_values_overlay: b
                .comment("If true, shows the hunger (and saturation if showSaturationHudOverlay is true) that would be restored by food you are currently holding")
                .define("showFoodValuesHudOverlay", true),
            show_food_values_overlay_when_offhand: b
                .comment("If true, enables the hunger/saturation/health overlays for food in your off-hand")
                .define("showFoodValuesHudOverlayWhenOffhand", true),
            show_food_exhaustion_underlay: b
                .comment("If true, shows your food exhaustion as a progress bar behind the hunger bars")
                .define("showFoodExhaustionHudUnderlay", true),
            show_food_health_hud_overlay: b.comment("If true, shows estimated health restored by food on the health bar").define("showFoodHealthHudOverlay", true),
            show_vanilla_animation_overlay: b
                .comment("If true, health/hunger overlay will shake to match Minecraft's icon animations")
                .define("showVanillaAnimationsOverlay", true),
            max_hud_overlay_flash_alpha: b
                .comment("Alpha value of the flashing icons at their most visible point (1.0 = fully opaque, 0.0 = fully transparent)")
                .define_in_range("maxHudOverlayFlashAlpha", 0.65, 0.0, 1.0),
        };
        b.pop();
        c
    }

    /// `AppleSkin` 的构造：`registerConfig(Type.CLIENT, ModConfig.SPEC)`。
    pub fn register(r: &mut Registrar) -> Self {
        let mut b = ConfigSpec::builder();
        let c = Self::declare(&mut b);
        r.register_config(ConfigType::Client, b);
        c
    }
}

impl Default for Config {
    /// 不读文件，全是默认值。
    fn default() -> Self {
        Self::declare(&mut ConfigSpec::builder())
    }
}
