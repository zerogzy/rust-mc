//! 森罗烧烤往厨具里加的东西（原模组用 mixin 改）：油壶装别的油、锅里撒调料、菜盛出来是热的、砧板切鸡皮。
//! 烧烤装着时在注册阶段交过来一份，没装就都是厨房自己的样子。

use modapi::{BlockCtx, HoverText, IVec3, InteractionResult, Stack};
use std::sync::OnceLock;

/// 油壶里是哪种油（方块状态 `grilling_oil`）；0 是厨房自己的动物油。
pub const OILS: [&str; 4] = ["default", "canola", "secret_chili", "premium_chili"];

pub struct Addon {
    /// 油壶右键，先问它：(方块, 几份油, 哪种油)。返回 None 就照厨房的来。
    pub use_oil_pot: fn(&mut BlockCtx, IVec3, u16, u8) -> Option<InteractionResult>,
    /// 炒锅、汤锅右键，先问它（撒调料）。
    pub season: fn(&mut BlockCtx, IVec3) -> Option<InteractionResult>,
    /// 菜盛出来时改一改；炒锅给刷的油（1 动物油，往后是 `OILS`），汤锅没有。
    pub serve: fn(&mut BlockCtx, IVec3, Stack, Option<u8>) -> Stack,
    /// 砧板切完，除了配方的还多出什么。
    pub chopped: fn(&mut BlockCtx, IVec3, &str),
    /// 油壶的提示，换掉厨房那几行。
    pub pot_tip: fn(&Stack, &mut HoverText),
}

static ADDON: OnceLock<Addon> = OnceLock::new();

pub fn install(a: Addon) {
    let _ = ADDON.set(a);
}

/// 烧烤装着时的那一份。
pub fn addon() -> Option<&'static Addon> {
    // 同一个进程里别的一局可能没装烧烤（测试），按这一局装没装的算
    ADDON.get().filter(|_| modapi::reg().default_of("kaleidoscope_grilling:grill").is_some())
}

/// 油壶装得下几份：动物油 256，别的 64。
pub fn oil_cap(ty: u8) -> u16 {
    if ty == 0 { 256 } else { 64 }
}
