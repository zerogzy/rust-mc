//! 模组客户端扩展点在 client 这边的事（openspec 变更 mod-client-ui，design.md D7、D8）：只读的玩家数据 [`ClientPlayer`]、
//! 客户端每刻事件 [`client_tick`]。HUD 层在 `gui/hudlayers.rs`，画图接口在 `gui/modgfx.rs`。

use crate::interact::EditWorld;
use crate::inventory::Inventory;
use modapi::client::{ClientContent, ClientTick, LocalPlayer};
use modapi::{Effect, Stack};
use sim::level::Level;
use sim::player::Player;

/// 只读的本地玩家数据：包着玩家和物品栏，不拷贝、不分配。
pub struct ClientPlayer<'a> {
    pub player: &'a Player,
    pub inv: &'a Inventory,
}

impl<'a> ClientPlayer<'a> {
    pub fn new(player: &'a Player, inv: &'a Inventory) -> Self {
        Self { player, inv }
    }
}

impl LocalPlayer for ClientPlayer<'_> {
    fn food_level(&self) -> i32 {
        self.player.vitals.food
    }
    fn saturation(&self) -> f32 {
        self.player.vitals.saturation
    }
    fn exhaustion(&self) -> f32 {
        self.player.vitals.exhaustion
    }
    fn health(&self) -> f32 {
        self.player.vitals.health
    }
    fn max_health(&self) -> f32 {
        self.player.vitals.max_health()
    }
    fn absorption(&self) -> f32 {
        self.player.vitals.absorption
    }
    fn main_hand(&self) -> Option<Stack> {
        self.inv.selected_stack()
    }
    fn off_hand(&self) -> Option<Stack> {
        self.inv.offhand
    }
    fn can_hurt(&self) -> bool {
        self.player.mortal()
    }
    fn has_effect(&self, e: Effect) -> bool {
        self.player.vitals.has(e)
    }
    fn can_eat(&self, always: bool) -> bool {
        self.player.can_eat(always)
    }
    /// 还没有难度设置：恒为假。
    fn peaceful(&self) -> bool {
        false
    }
    /// 还没有游戏规则：恒为真（原版默认）。
    fn natural_regeneration(&self) -> bool {
        true
    }
    fn attachments(&self) -> &modapi::Attachments {
        &self.player.attachments
    }
    /// 遗留：Carry On 的逻辑迁成模组以后删（mod-client-render D7）。
    fn legacy_carry(&self) -> Option<&modapi::client::render::Load> {
        self.inv.carry.as_deref()
    }
}

/// 客户端每刻事件（照 NeoForge `ClientTickEvent.Post`）：按模组列表顺序调 `lv.hooks` 里的客户端每刻处理器。
pub fn client_tick(p: &Player, inv: &Inventory, lv: &Level) {
    let content = ClientContent::of(&lv.hooks);
    if !content.has_tick_handlers() {
        return;
    }
    let player = ClientPlayer::new(p, inv);
    content.fire_client_tick(&ClientTick { player: &player });
}

/// 世界每走一刻、这一刻的世界更新做完以后：先玩家每刻事件（`hooks::player_tick`），再客户端每刻事件。`camera.rs` 每刻调它。
pub fn after_tick(n: u64, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<String>) {
    crate::hooks::player_tick(n, p, inv, w, lv, note);
    client_tick(p, inv, lv);
}
