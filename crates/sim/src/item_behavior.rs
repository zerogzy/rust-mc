//! 模组物品的行为（openspec 变更 mod-item-blockentity，design.md D2、D3）。
//!
//! - [`ItemBehaviour`]：照 26.3 `Item` 的方法，现在只有吃完时调的 [`ItemBehaviour::finish_using_item`]；
//!   以后加 `use_`、`use_on` 时在这里加带默认实现的方法，已有的模组不用改。
//! - 行为表按物品下标（`Registry::items` 的下标）放，没带行为的是 None；`hooks::Built::install` 装一次就冻结。
//! - 吃完的结算顺序（D3）：加饥饿值和饱和（`FoodData.eat`）→ 数量减 1、换成 `usingConvertsTo` 的物品（物品栏在 client，
//!   由 client 做）→ 调 `finish_using_item`，交出的命令和事件处理器的命令走同一条执行路径。

use crate::hooks::Cmd;
use crate::level::Level;
use crate::player::{GameMode, Player};
use crate::vitals::{Effect, Food};
use glam::DVec3;
use std::sync::OnceLock;
use world::BlockId;

/// 物品行为。方法名、默认行为照 26.3 `Item`。
pub trait ItemBehaviour: Send + Sync + 'static {
    /// 照 26.3 `Item.finishUsingItem`：吃完、默认结算（加饥饿值和饱和、减数量、换物品）做完以后调一次。
    /// 和原版不同：不能在默认结算之前做事，也不能换掉返回的物品（debt.md）。
    fn finish_using_item(&self, c: &mut ItemCtx) {
        let _ = c;
    }
}

/// 行为被调用时拿到的东西：玩家的状态（只读）、确定的随机数、交出命令。
pub struct ItemCtx<'a> {
    player: &'a Player,
    item: BlockId,
    lv: &'a mut Level,
    cmds: Vec<Cmd>,
}

impl<'a> ItemCtx<'a> {
    /// 测试和 client 用：给这个玩家、这个物品（背包编号）建一个。
    pub fn new(player: &'a Player, item: BlockId, lv: &'a mut Level) -> Self {
        Self { player, item, lv, cmds: Vec::new() }
    }

    /// 吃掉的物品（背包编号）。
    pub fn item(&self) -> BlockId {
        self.item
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

/// 模组物品自己带的食物数值折成 [`Food`]（`left` 是吃完换成的物品的名字）；没有食物数值时是 None。
/// `sim::vitals::food` 查不到固定表时调它（design.md D1）。只看带命名空间的名字（模组物品的名字是完整 id），
/// 原版和老模块的短名不查注册表。
pub fn registered_food(name: &str) -> Option<Food> {
    if !name.contains(':') {
        return None;
    }
    let r = world::blocks::reg();
    let f = r.item_of(r.item(name)?)?.food?;
    Some(Food {
        nutrition: f.food.nutrition,
        modifier: f.food.saturation_modifier,
        always: f.food.can_always_eat,
        ticks: f.ticks,
        drink: false,
        left: f.converts_to.and_then(|to| r.item_of(to)).map(|i| i.name),
        effects: &[],
    })
}

/// 吃完时调物品行为（D3 的第 3 步），返回交出的命令（还没执行）。没带行为时返回空，只多一次判空。
pub fn finish_using_item(p: &Player, item: BlockId, lv: &mut Level) -> Vec<Cmd> {
    let Some(b) = of(item) else { return Vec::new() };
    let mut c = ItemCtx::new(p, item, lv);
    b.finish_using_item(&mut c);
    c.finish()
}

/// 不经过物品栏的结算（D3 的第 1、3 步）：按物品的食物数值加饥饿值和饱和（`FoodData.eat`，和原版食物同一个 `Player::consume`），
/// 再调行为，返回交出的命令。不是食物时什么也不做、返回空。数量和换成的物品由 client 的物品栏处理。
pub fn settle(p: &mut Player, item: BlockId, lv: &mut Level) -> Vec<Cmd> {
    let name = crate::item::name(item);
    let Some(f) = crate::vitals::food(name) else { return Vec::new() };
    p.consume(name, &f);
    finish_using_item(p, item, lv)
}
