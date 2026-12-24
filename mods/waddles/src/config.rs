//! 配置 `waddles-local.toml`（openspec 变更 mod-config-commands，design.md D4）。
//!
//! 照抄 Waddles 0.15.0 com/girafi/waddles/utils/ConfigurationHandler.class、ConfigurationHandler$General.class；
//! `Waddles` 的构造里 `registerConfig(Type.LOCAL, spec)`。

use modapi::{ConfigSpec, ConfigType, ConfigValue, Registrar};

/// `ConfigurationHandler$General`
#[derive(Clone)]
pub struct Config {
    /// `shouldDropLoot` 返回它。引擎不读模组实体的战利品表，jar 的表也放错了目录，开了也不掉（mod-entities debt）。
    pub drop_fish: ConfigValue<bool>,
    /// 引擎的生物都不掉经验，改了没有效果（mod-entities design.md Non-Goals 10）。
    pub drop_exp: ConfigValue<bool>,
    /// 没有特殊名字的企鹅用 `darkosto` 贴图。
    pub darkosto_default: ConfigValue<bool>,
}

impl Config {
    pub fn register(r: &mut Registrar) -> Self {
        let mut b = ConfigSpec::builder();
        b.push("general");
        let c = Self {
            drop_fish: b.comment("Enable that penguins drop fish (0 - 2 Raw Cod)").define("dropFish", false),
            drop_exp: b.comment("Penguins should drop experience?").define("dropExp", true),
            darkosto_default: b.comment("Use the Darkosto skin variant by default?").define("darkostoDefault", false),
        };
        b.pop();
        r.register_config(ConfigType::Local, b);
        c
    }
}
