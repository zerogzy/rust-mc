//! 模组物品的行为（openspec 变更 mod-item-blockentity，design.md D2、D3；mod-item-actions 补了使用、耐久、提示文字）。
//!
//! - [`ItemBehaviour`]：照 26.3 `Item` 的方法，都有默认实现。使用时拿到的东西和派发在 [`crate::item_use`]。
//! - 行为表按物品下标（`Registry::items` 的下标）放，没带行为的是 None；`hooks::Built::install` 装一次就冻结。
//! - 吃完的结算顺序：`finish_using`（默认是加饥饿值和饱和、数量减 1）→ 换成 `usingConvertsTo` 的物品（物品栏在 client，
//!   由 client 做）→ 调 `finish_using_item`，交出的命令和事件处理器的命令走同一条执行路径。

use crate::behavior::{BlockCtx, Hit, InteractionResult};
use crate::hooks::Cmd;
use crate::item::{Slot, Stack};
use crate::item_use::{FinishUse, HoverText, ItemUse, ReleaseUse};
use crate::level::Level;
use crate::mob::Mob;
use crate::player::{GameMode, Player};
use crate::thrown::ThrownHit;
use crate::vitals::{Effect, Food};
use glam::{DVec3, IVec3};
use std::sync::OnceLock;
use world::BlockId;

/// 界面里两叠东西碰到一起（右键）。
pub struct StackClick<'a> {
    /// 自己这一叠。
    pub me: Stack,
    /// 对面那一叠：自己在光标上时是格子里的，自己在格子里时是光标上的。
    pub other: Slot,
    /// `other` 那边放得下几个这样的东西（放不进去是 0）。
    pub room: &'a dyn Fn(&Stack) -> u8,
    /// 响一声：声音事件、音量。
    pub sound: Option<(&'static str, f32)>,
}

/// 胸甲那一格（脚、腿、胸、头从 0 数）。
pub const CHEST: usize = 2;

/// 发射器射得多快、散得多开（`ProjectileItem.DispenseConfig`），和飞起来每刻往下加多少。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DispenseConfig {
    pub power: f32,
    pub uncertainty: f32,
    pub gravity: f64,
}

/// 物品行为。方法名、默认行为照 26.3 `Item`。
pub trait ItemBehaviour: Send + Sync + 'static {
    /// 吃完、[`finish_using`](Self::finish_using)（默认结算）和换物品都做完以后调一次。只想在吃完时加点效果的写它就够；
    /// 要在默认结算之前做事、跳过它、换掉返回的物品的写 `finish_using`。
    fn finish_using_item(&self, c: &mut ItemCtx) {
        let _ = c;
    }

    // ---- mod-item-actions（design.md D1～D6） ----

    /// 照 26.3 `Item.useOn`：拿着它右键方块，方块自己没有反应时调。默认 `Pass`。
    /// 方块物品返回 `Pass` 等于调 `super.useOn`，接着照常放方块；不想放的返回 `Fail`。
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        let _ = (c, u, hit);
        InteractionResult::Pass
    }

    /// 照 26.3 `Item.use`（`use` 是关键字）：对空使用。默认是食物就开始吃（[`ItemUse::start_consuming`]），带
    /// `blocks_attacks` 的举起来挡。
    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let _ = c;
        if u.stack().is_some_and(|s| crate::blocking::raises(&s)) { u.start_using(crate::blocking::USE_DURATION) } else { u.start_consuming() }
    }

    /// 照 26.3 `Item.interactLivingEntity`：拿着它右键一只生物，生物自己没有反应时调。默认 `Pass`。
    fn interact_living_entity(&self, c: &mut BlockCtx, u: &mut ItemUse, target: &mut Mob) -> InteractionResult {
        let _ = (c, u, target);
        InteractionResult::Pass
    }

    /// 照 26.3 `Item.onUseTick`：按着用的时候每刻调一次；`left` 是还剩几刻。
    fn on_use_tick(&self, stack: &Stack, p: &Player, lv: &mut Level, left: u32) {
        let _ = (stack, p, lv, left);
    }

    /// 照 26.3 `Item.releaseUsing`：[`ItemUse::start_using`] 开始按住用的，松手或者用满了时调一次；中途换了手上的东西不调。
    fn release_using(&self, r: &mut ReleaseUse) {
        let _ = r;
    }

    /// 照 26.3 `ThrowableItemProjectile.onHit`：扔出去的它（[`Level::throw_item`]）砸到了东西，砸到方块的在方块自己的反应之后。
    fn on_projectile_hit(&self, c: &mut BlockCtx, hit: &ThrownHit) {
        let _ = (c, hit);
    }

    /// 照 26.3 `ProjectileItem.createDispenseConfig`：发射器把它当扔出去的东西射（[`Level::throw_item`]）。默认不是，照普通东西吐出来。
    fn create_dispense_config(&self) -> Option<DispenseConfig> {
        None
    }
    /// 是箭（26.3 `ArrowItem`）：弓认它当弹药，发射器射出去的是一支带着这件东西的箭，不是扔出去的东西。
    fn is_arrow(&self) -> bool {
        false
    }

    /// 照 26.3 `Item.finishUsingItem`：吃完时调，返回吃完以后手上的物品。默认做默认结算（[`FinishUse::consume`]）。
    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        f.consume();
        f.stack()
    }

    /// 照 NeoForge `IItemExtension.getEntityLifespan`：掉在地上多少刻以后消失。默认 6000。
    fn entity_lifespan(&self, stack: &Stack, lv: &Level) -> i32 {
        let _ = (stack, lv);
        6000
    }

    /// 照 1.21.1 `Item.getDrinkingSound`：喝的时候出什么声。
    fn drinking_sound(&self) -> &'static str {
        "entity.generic.drink"
    }

    /// 照 NeoForge `IItemExtension.canEquip`：能不能穿在第几格盔甲（脚、腿、胸、头从 0 数）。默认不能。
    fn can_equip(&self, slot: usize) -> bool {
        let _ = slot;
        false
    }

    /// 穿在身上（胸甲格、背上的饰品格）时把物品模型画在背后。默认不画。
    fn worn_on_back(&self) -> bool {
        false
    }

    /// 照 NeoForge `IItemExtension.shouldCauseReequipAnimation`：手上画着 `old`、拿着 `new`，手要不要落下去再升起来。
    /// 每刻都问 `old` 的，一样的也问；只差耐久的到这里已经一样了。`slot_changed` = 这一刻换了快捷栏的格子。
    fn should_cause_reequip_animation(&self, old: &Stack, new: &Stack, slot_changed: bool) -> bool {
        let _ = slot_changed;
        old != new
    }

    /// 照 26.3 `BlockItem.updatePlacementContext`：方块物品改放到哪。`hit` 是点到的地方，`at` 是本来要放的格子和朝向；
    /// 返回 None 就不放，换了格子的，那一格要能换掉才放得下。
    fn update_placement_context(&self, v: &crate::behavior::BlockView, hit: &Hit, sneaking: bool, at: (IVec3, usize)) -> Option<(IVec3, usize)> {
        let _ = (v, hit, sneaking);
        Some(at)
    }
    /// 照 26.3 `BlockItem.updateCustomBlockEntityTag`：它放下来的方块在 `pos`，把物品上带的东西交给方块实体。默认不管。
    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, pos: IVec3, stack: &Stack) {
        let _ = (c, pos, stack);
    }

    /// 方块实体连里面的东西整个复制了一份（`/clone`）：指着世界里某一份内容的，这里也复制一份。
    fn duplicated(&self, c: &mut BlockCtx, stack: &mut Stack) {
        let _ = (c, stack);
    }

    /// 用有形状的配方合出了它：`grid` 是合成格，`out` 可以改（代替模组自己写 `ShapedRecipe` 的子类、改写 `assemble`，
    /// 比如把原料里的内容带过来；sophisticatedbackpacks-mod design.md D5）。
    fn assembled(&self, out: &mut Stack, grid: &[Slot]) {
        let _ = (out, grid);
    }

    /// 合成格里有它、别的配方都对不上时问它能合出什么（代替模组自己写 `CustomRecipe` 的子类）；`w` 是一行几格。
    fn craft_special(&self, grid: &[Slot], w: usize) -> Slot {
        let _ = (grid, w);
        None
    }

    /// 合成格里有它时，合成一次以后每一格剩什么（代替模组自己写 `CustomRecipe` 的子类、改写 `getRemainingItems`）：
    /// `grid` 是合成前的格子，返回一样长的一串；None = 不是自己的配方，照平常留空桶这些。
    fn remaining_items(&self, grid: &[Slot]) -> Option<Vec<Slot>> {
        let _ = grid;
        None
    }

    /// 界面里光标上拿着它，在格子上点右键（`Item.overrideStackedOnOther`）。返回 true = 办完了，改过的 [`StackClick`] 写回去，
    /// 不再照平常拿放。
    fn override_stacked_on_other(&self, c: &mut StackClick) -> bool {
        let _ = c;
        false
    }

    /// 它在格子里，被光标上的东西（或者空着手）点了右键（`Item.overrideOtherStackedOnMe`）。返回值同上。
    fn override_other_stacked_on_me(&self, c: &mut StackClick) -> bool {
        let _ = c;
        false
    }

    /// 照 26.3 `Item.appendHoverText`：提示框里物品名字下面加几行。默认没有。
    fn append_hover_text(&self, stack: &Stack, t: &mut HoverText) {
        let _ = (stack, t);
    }

    /// 照 26.3 `Item.getName(ItemStack)`：按内容起的名字的翻译键。None = 物品本来的名字（或者 `item_name`）；起过名的不问。
    fn name(&self, stack: &Stack) -> Option<String> {
        let _ = stack;
        None
    }

    /// 创造模式物品栏里摆哪几样（代替 `CreativeModeTabs` 里往一页放同一种物品的好几种内容）。None = 就摆一个。
    fn creative_stacks(&self, item: BlockId) -> Option<Vec<Stack>> {
        let _ = item;
        None
    }
}

/// 行为被调用时拿到的东西：玩家的状态（只读）、确定的随机数、交出命令。
pub struct ItemCtx<'a> {
    player: &'a Player,
    stack: Stack,
    lv: &'a mut Level,
    cmds: Vec<Cmd>,
}

impl<'a> ItemCtx<'a> {
    /// 测试和 client 用：给这个玩家、这个物品（背包编号）建一个。
    pub fn new(player: &'a Player, item: BlockId, lv: &'a mut Level) -> Self {
        Self { player, stack: Stack::new(item, 1), lv, cmds: Vec::new() }
    }

    /// 吃掉的物品（背包编号）。
    pub fn item(&self) -> BlockId {
        self.stack.id
    }

    /// 吃之前手上的那一叠，带着内容。
    pub fn stack(&self) -> &Stack {
        &self.stack
    }

    /// 玩家的饥饿值（`FoodData.getFoodLevel`）。
    pub fn food_level(&self) -> i32 {
        self.player.vitals.food
    }

    /// 玩家的饱和（`FoodData.getSaturationLevel`）。
    pub fn saturation(&self) -> f32 {
        self.player.vitals.saturation
    }

    /// 玩家身上的效果：(效果, 剩余刻, amplifier)。
    pub fn effects(&self) -> &[(Effect, i32, u8)] {
        &self.player.vitals.effects
    }

    /// 玩家身上有没有这个效果（`hasEffect`）。
    pub fn has_effect(&self, e: Effect) -> bool {
        self.player.vitals.has(e)
    }

    /// 玩家脚下的位置。
    pub fn pos(&self) -> DVec3 {
        self.player.pos
    }

    /// 玩家是不是创造模式。
    pub fn creative(&self) -> bool {
        self.player.mode == GameMode::Creative
    }

    /// 随机小数 0..1（26.3 `RandomSource.nextFloat()`），取世界的随机数，和 `BlockCtx::random_float` 同一个来源。
    /// 模组字节码里的 `Math.random()` 一律换成它（design.md D2，有意不照搬）。
    pub fn random_float(&mut self) -> f32 {
        self.lv.float()
    }

    /// 交出一条命令（给玩家加药水效果用 `Cmd::Potion`）。
    pub fn cmd(&mut self, c: Cmd) {
        self.cmds.push(c);
    }

    /// 交出的命令。
    pub fn finish(self) -> Vec<Cmd> {
        self.cmds
    }
}

static BEHAVIOURS: OnceLock<Vec<Option<Box<dyn ItemBehaviour>>>> = OnceLock::new();
static ANY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 装行为表（按物品下标），只能一次；`hooks::Built::install` 装好注册表以后调。
pub(crate) fn install(list: Vec<Option<Box<dyn ItemBehaviour>>>) -> Result<(), String> {
    let some = list.iter().any(Option::is_some);
    BEHAVIOURS.set(list).map_err(|_| "物品行为表已经冻结：已经装过一次，不能再装".to_string())?;
    ANY.store(some, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

/// 物品（背包编号）的行为；没带行为、或者还没装时是 None。
pub fn of(item: BlockId) -> Option<&'static dyn ItemBehaviour> {
    if !ANY.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    let i = world::blocks::reg().item_index_of(item)?;
    BEHAVIOURS.get()?.get(i as usize)?.as_deref()
}

/// 行为按内容起的名字（[`ItemBehaviour::name`]）。
pub fn name(s: &Stack) -> Option<String> {
    of(s.id)?.name(s)
}

/// 模组物品自己带的食物数值折成 [`Food`]（`left` 是吃完换成的物品的名字）；没有食物数值时是 None。
/// `sim::vitals::food` 查不到固定表时调它（design.md D1）。挂在 `minecraft` 名下的模组物品是短名，
/// 一样查得到（vanilla-extra-potions design.md D5）。
pub fn registered_food(name: &str) -> Option<Food> {
    let r = world::blocks::reg();
    let f = r.item_of(r.item(name)?)?.food?;
    Some(Food {
        nutrition: f.food.nutrition,
        modifier: f.food.saturation_modifier,
        always: f.food.can_always_eat,
        ticks: f.ticks,
        drink: f.drink,
        left: f.converts_to.and_then(|to| r.item_of(to)).map(|i| i.name),
        effects: &[],
    })
}

/// 用的时候手不动、没声音、没碎屑（`ItemProps::no_use_animation`）。
pub fn still(item: BlockId) -> bool {
    world::blocks::reg().item_of(item).and_then(|i| i.food).is_some_and(|f| f.still)
}

/// 吃完时调物品行为（D3 的第 3 步），返回交出的命令（还没执行）。没带行为时返回空，只多一次判空。
pub fn finish_using_item(p: &Player, item: BlockId, lv: &mut Level) -> Vec<Cmd> {
    finish_using_stack(p, &Stack::new(item, 1), lv)
}

/// 同上，行为看得到这一叠的内容。
pub fn finish_using_stack(p: &Player, held: &Stack, lv: &mut Level) -> Vec<Cmd> {
    let Some(b) = of(held.id) else { return Vec::new() };
    let mut c = ItemCtx { stack: held.clone(), ..ItemCtx::new(p, held.id, lv) };
    b.finish_using_item(&mut c);
    c.finish()
}

/// 不经过物品栏的结算（D3 的第 1、3 步）：按物品的食物数值加饥饿值和饱和（`FoodData.eat`，和原版食物同一个 `Player::consume`），
/// 再调行为，返回交出的命令。不是食物时什么也不做、返回空。数量和换成的物品由 client 的物品栏处理。
pub fn settle(p: &mut Player, item: BlockId, lv: &mut Level) -> Vec<Cmd> {
    let name = crate::item::name(item);
    let Some(f) = crate::vitals::food(name) else { return Vec::new() };
    let (_, mut cmds) = crate::item_use::finish(p, lv, Stack::new(item, 1), &mut |p, _, s| p.consume(s.name(), &f));
    cmds.extend(finish_using_item(p, item, lv));
    cmds
}
