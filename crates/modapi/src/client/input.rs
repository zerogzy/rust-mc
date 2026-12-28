//! 按下攻击键、使用键的事件（openspec 变更 effortless-mod，design.md D2），照 NeoForge `InputEvent.InteractionKeyMappingTriggered`。

use super::LocalPlayer;
use super::event::ClientEvent;

/// 世界里没有开界面时按下了攻击键或使用键，引擎还没处理。旁观时、手被模组占着时不触发。
pub struct InteractionKey<'a> {
    /// 真是攻击键，假是使用键。
    pub attack: bool,
    pub player: &'a dyn LocalPlayer,
    pub cancel: bool,
}

impl InteractionKey<'_> {
    /// 取消：引擎不挖、不打、不用，直到松开都不算按着。
    pub fn cancel(&mut self) {
        self.cancel = true;
    }
}

/// 订阅用的名字：`r.on_client::<InteractionKeyMappingTriggered>(…)`。
pub struct InteractionKeyMappingTriggered;
impl ClientEvent for InteractionKeyMappingTriggered {
    type Of<'a> = InteractionKey<'a>;
    fn cancelled(ev: &InteractionKey<'_>) -> bool {
        ev.cancel
    }
}
