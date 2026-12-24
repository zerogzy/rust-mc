//! 走桥的物品（compat-bridge-2 design.md D7）。

use std::cell::Cell;

thread_local! {
    /// 正在进行的吃完回调里，默认结算做过没有：抛了异常时靠它决定要不要补做。
    static CONSUMED: Cell<bool> = const { Cell::new(false) };
}

/// `super.finishUsingItem` 做过默认结算了。
pub fn consumed() {
    CONSUMED.set(true);
}
