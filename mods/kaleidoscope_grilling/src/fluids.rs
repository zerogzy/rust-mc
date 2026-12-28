//! 三种油（ModFluids）：菜籽油、秘制辣椒油像水，特级辣椒油像岩浆、会发光。

use modapi::client::fluid::{FluidModel, FluidModelsRegistrar};
use modapi::{BlockProps, FluidProps, FluidTypeProps, ItemKey, Registrar};

/// 名字、密度、黏度、亮度、染的颜色。
const OILS: [(&str, i32, i32, u8, i32); 3] = [("canola_oil", 900, 1600, 0, -4_158_940), ("secret_chili_oil", 950, 1800, 0, -2_077_910), ("premium_chili_oil", 1000, 2000, 15, -6_415_594)];

/// 登记流体、流体方块和桶；返回桶。
pub fn register(r: &mut Registrar) -> Vec<(&'static str, ItemKey)> {
    OILS.map(|(name, density, viscosity, light, tint)| {
        let ty = r.fluid_type(name, FluidTypeProps::of().density(density).viscosity(viscosity).light_level(light as i32));
        let f = r.fluid(name, &format!("flowing_{name}"), ty, FluidProps::of());
        r.fluid_block(name, f, BlockProps::liquid().light_level(light));
        let of = if light > 0 { "lava" } else { "water" };
        r.register_fluid_model(f, FluidModel::new(&format!("minecraft:block/{of}_still"), &format!("minecraft:block/{of}_flow")).tint(tint as u32 & 0xFF_FFFF));
        let bucket = crate::table::item(&format!("kaleidoscope_grilling:{name}_bucket")).expect("桶在物品表里");
        (bucket.name.as_str(), r.bucket(&bucket.name, f, bucket.props()))
    })
    .into()
}
