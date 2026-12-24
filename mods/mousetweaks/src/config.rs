//! 配置：固定为 Mouse Tweaks 2.31 `Config` 的默认值（`Config.<init>` 和 `read()` 的缺省值）。
//!
//! 照抄 `yalter/mousetweaks/Config`、`WheelSearchOrder`、`WheelScrollDirection`、`ScrollItemScaling` 的字节码。
//! 改动：不读写 `config/MouseTweaks.cfg`，写成常量。

/// `RMBTweak`
pub const RMB_TWEAK: bool = true;
/// `LMBTweakWithItem`
pub const LMB_TWEAK_WITH_ITEM: bool = true;
/// `LMBTweakWithoutItem`
pub const LMB_TWEAK_WITHOUT_ITEM: bool = true;
/// `WheelTweak`
pub const WHEEL_TWEAK: bool = true;
/// `WheelSearchOrder`：缺省 id 1 = `LAST_TO_FIRST`。
pub const WHEEL_SEARCH_ORDER: WheelSearchOrder = WheelSearchOrder::LastToFirst;
/// `WheelScrollDirection`：缺省 id 0 = `NORMAL`。
pub const WHEEL_SCROLL_DIRECTION: WheelScrollDirection = WheelScrollDirection::Normal;
/// `ScrollItemScaling`：缺省 id 0 = `PROPORTIONAL`。
pub const SCROLL_ITEM_SCALING: ScrollItemScaling = ScrollItemScaling::Proportional;

/// `WheelSearchOrder`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WheelSearchOrder {
    FirstToLast,
    LastToFirst,
}

/// `WheelScrollDirection`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum WheelScrollDirection {
    Normal,
    Inverted,
    InventoryPositionAware,
    InventoryPositionAwareInverted,
}

impl WheelScrollDirection {
    pub fn is_inverted(self) -> bool {
        matches!(self, Self::Inverted | Self::InventoryPositionAwareInverted)
    }

    pub fn is_position_aware(self) -> bool {
        matches!(self, Self::InventoryPositionAware | Self::InventoryPositionAwareInverted)
    }
}

/// `ScrollItemScaling`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum ScrollItemScaling {
    /// 滚多少算多少
    Proportional,
    /// 一次滚动只算一格
    AlwaysOne,
}

impl ScrollItemScaling {
    pub fn scale(self, d: f64) -> f64 {
        match self {
            Self::Proportional => d,
            Self::AlwaysOne => java_signum(d),
        }
    }
}

/// `Math.signum`：0 还是 0（Rust 的 `f64::signum(0.0)` 是 1）。
pub fn java_signum(d: f64) -> f64 {
    if d == 0.0 || d.is_nan() { d } else { d.signum() }
}
