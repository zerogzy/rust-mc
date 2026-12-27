//! 模组客户端扩展点在 client 这边的事（openspec 变更 mod-client-ui，design.md D7、D8）：只读的玩家数据 [`ClientPlayer`]、
//! 客户端每刻事件 [`client_tick`]。HUD 层在 `gui/hudlayers.rs`，画图接口在 `gui/modgfx.rs`。

#[cfg(test)]
use crate::interact::EditWorld;
use crate::inventory::Inventory;
use modapi::client::{ClientContent, ClientLevel, ClientTick, LocalPlayer};
use modapi::{Effect, Stack};
use sim::level::Level;
use sim::player::Player;

/// 只读的本地玩家数据：包着玩家和物品栏，不拷贝、不分配。
pub struct ClientPlayer<'a> {
    pub player: &'a Player,
    pub inv: &'a Inventory,
    /// 拿不到世界的地方是 `None`。
    pub level: Option<&'a dyn ClientLevel>,
}

impl<'a> ClientPlayer<'a> {
    pub fn new(player: &'a Player, inv: &'a Inventory) -> Self {
        Self { player, inv, level: None }
    }
}

/// 客户端的世界给模组看的：地图、出生点、画面上的时刻。
pub struct ClientWorld<'a> {
    pub maps: &'a crate::replica::maps::Pictures,
    pub home: glam::DVec3,
    pub now: f64,
}

impl ClientLevel for ClientWorld<'_> {
    fn day_time(&self) -> f64 {
        self.now
    }
    fn shared_spawn_pos(&self) -> glam::DVec3 {
        self.home
    }
    fn map_data(&self, id: u32) -> Option<&dyn modapi::client::MapData> {
        self.maps.get(id).map(|m| m as _)
    }
}

impl LocalPlayer for ClientPlayer<'_> {
    fn extension(&self) -> Option<&dyn modapi::player::PlayerExt> {
        self.player.ext.0.as_deref()
    }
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
    fn is_shift_key_down(&self) -> bool {
        self.player.keys.shift
    }
    fn extra_slots(&self) -> Option<&modapi::ExtraSlots> {
        Some(&self.inv.extra)
    }
    fn position(&self) -> (glam::DVec3, f32) {
        (self.player.pos, self.player.y_rot)
    }
    fn is_spectator(&self) -> bool {
        self.player.mode == sim::player::GameMode::Spectator
    }
    fn level(&self) -> Option<&dyn ClientLevel> {
        self.level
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

/// 世界里每刻的开头（`ClientTickPre`）、末尾（`ClientTickPost`）的事件（mod-client-events D2）。`camera.rs` 每刻调。
pub fn world_tick<E>(p: &Player, inv: &Inventory, lv: &Level)
where
    E: for<'a> modapi::client::event::ClientEvent<Of<'a> = modapi::client::event::TickInfo<'a>>,
{
    let bus = modapi::client::event::ClientBus::of(&lv.hooks);
    if bus.has::<E>() {
        bus.fire::<E>(&mut modapi::client::event::TickInfo { in_world: true, paused: false, player: Some(&ClientPlayer::new(p, inv)) });
    }
}

/// 测试视图（design.md D12）：`appleskin:hud` 生存、饥饿 14、饱和度 5、消耗度 2、血量 10，主手先空着（面包由
/// [`ui_test_appleskin_tick`] 放）；`appleskin:tooltip` 生存、快捷栏第 2 格放面包（物品栏由调用方打开）。
pub fn ui_test_appleskin(p: &mut Player, inv: &mut Inventory, mode: &str) {
    p.set_mode(sim::player::GameMode::Survival);
    match mode {
        "appleskin:hud" => {
            let v = &mut p.vitals;
            (v.food, v.saturation, v.exhaustion, v.health) = (14, 5.0, 2.0, 10.0);
            inv.items[inv.selected] = None;
        }
        "appleskin:tooltip" => inv.items[1] = Stack::named("bread", 1),
        _ => {}
    }
}

/// `appleskin:hud` 第 50 刻起主手放面包：手上没食物时 AppleSkin 每帧把闪烁清零，放上以后走 10 刻，
/// 第 60 刻截图时闪烁正好在最亮（0.65）。
pub fn ui_test_appleskin_tick(inv: &mut Inventory, ticks: u64) {
    if ticks >= 50 && inv.items[inv.selected].is_none() {
        inv.items[inv.selected] = Stack::named("bread", 1);
    }
}

/// 世界每走一刻、这一刻的世界更新做完以后：先玩家每刻事件（`hooks::player_tick`），再客户端每刻事件。
/// 只给测试用：整帧走的时候前一半在 `Game::tick` 里，后一半在 `Controller::ticked` 里。
#[cfg(test)]
pub fn after_tick(n: u64, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, note: &mut Option<sim::text::Text>) {
    crate::hooks::player_tick(n, p, inv, w, lv, note);
    client_tick(p, inv, lv);
}
