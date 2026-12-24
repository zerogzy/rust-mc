//! 测试模组 `rmc_test_fluid`（openspec 变更 mod-fluids，design.md D7）：三种流体。
//!
//! - `syrup`（流动的是 `flowing_syrup`）：每格降 2 级、流速 10 刻、不能成源、不能游泳，在里面走得慢（[`thick`]）；
//!   方块 `syrup`、桶 `syrup_bucket`，倒、舀的声音是蜂蜜块的。橙色的水贴图。
//! - `spring`（`flowing_spring`）：像水、能成源，其余默认；方块 `spring`、桶 `spring_bucket`。绿色的水贴图。
//! - `glue`（`flowing_glue`）：类型和流体的属性全是默认值，有方块 `glue`，没有桶，也没有登记画面。
//!
//! 不在 [`crate::install_test_mods`] 装的两个模组里：要用的测试自己装（`install_test_mods_with(&[&testfluid::MOD])`），
//! 客户端只在 `--ui-test fluids*` 时装。

use modapi::client::fluid::{FluidModel, FluidModelsRegistrar};
use sim::hooks::{ModDef, Registrar};
use world::blocks::{BlockProps, FluidMover, FluidProps, FluidTypeProps, ItemProps};

pub static MOD: ModDef = ModDef { id: "rmc_test_fluid", deps: &[], init };

/// 糖浆的颜色（0xRRGGBB）。
pub const SYRUP_TINT: u32 = 0xE0_80_20;
pub const SPRING_TINT: u32 = 0x40_E0_80;
pub const STILL: &str = "minecraft:block/water_still";
pub const FLOWING: &str = "minecraft:block/water_flow";
pub const OVERLAY: &str = "minecraft:block/water_overlay";

pub const FILL_SOUND: &str = "block.honey_block.break";
pub const EMPTY_SOUND: &str = "block.honey_block.place";

/// `syrup` 覆盖的 `FluidType.move`：方向键的加速度 0.03，水平速度每刻乘 0.4、竖直乘 0.6，重力减到四分之一。
pub fn thick(m: &mut dyn FluidMover, input: glam::DVec3, gravity: f64) -> bool {
    m.move_relative(0.03, input);
    m.do_move();
    let v = m.delta() * glam::DVec3::new(0.4, 0.6, 0.4);
    m.set_delta(v - glam::DVec3::Y * (gravity / 4.0));
    true
}

fn init(r: &mut Registrar) {
    let ty = r.fluid_type("syrup", FluidTypeProps::of().can_swim(false).density(1400).viscosity(6000).movement(thick).sound_fill(FILL_SOUND).sound_empty(EMPTY_SOUND));
    let syrup = r.fluid("syrup", "flowing_syrup", ty, FluidProps::of().level_decrease_per_block(2).tick_rate(10));
    r.fluid_block("syrup", syrup, BlockProps::liquid());
    r.bucket("syrup_bucket", syrup, ItemProps::of().stacks_to(1));
    r.register_fluid_model(syrup, FluidModel::new(STILL, FLOWING).overlay(OVERLAY).tint(SYRUP_TINT));

    let ty = r.fluid_type("spring", FluidTypeProps::of().is_water_like(true).can_convert_to_source(true));
    let spring = r.fluid("spring", "flowing_spring", ty, FluidProps::of());
    r.fluid_block("spring", spring, BlockProps::liquid());
    r.bucket("spring_bucket", spring, ItemProps::of().stacks_to(1));
    r.register_fluid_model(spring, FluidModel::new(STILL, FLOWING).overlay(OVERLAY).tint(SPRING_TINT));

    let ty = r.fluid_type("glue", FluidTypeProps::of());
    let glue = r.fluid("glue", "flowing_glue", ty, FluidProps::of());
    r.fluid_block("glue", glue, BlockProps::liquid());
}
