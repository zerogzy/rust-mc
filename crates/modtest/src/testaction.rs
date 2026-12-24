//! 测试模组 `rmc_test_a` 里规格 mod-item-actions 用的物品和方块（openspec 变更 mod-item-actions）。
//!
//! 行为被调用时往本线程的记录 [`action_calls`] 里加一条，格式是 `<物品>.<方法>`，后面可能跟一个空格和参数：
//! `refuser.use_on`、`refuser.use_item`、`passer.use_on`、`passer.use_item`、`quiet.use_item`、`shrugger.use_item`、
//! `tamer.interact cow`（生物种类的名字）、`taster.food 10`（饥饿值）。

use sim::behavior::{BlockBehaviour, BlockCtx, Hit, InteractionResult, Mirror, PlaceCtx, Rotation};
use sim::hooks::Registrar;
use sim::item::{Slot, Stack};
use sim::item_behavior::ItemBehaviour;
use sim::item_use::{FinishUse, GRAY, HoverText, ItemUse};
use sim::mob::Mob;
use std::cell::RefCell;
use world::BlockId;
use world::blocks::{BlockProps, FoodProps, ItemProps, Property, reg};

thread_local! {
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn log(s: impl Into<String>) {
    CALLS.with(|c| c.borrow_mut().push(s.into()));
}

/// 本线程里这些物品的行为被调用的记录，按先后。
pub fn action_calls() -> Vec<String> {
    CALLS.with(|c| c.borrow().clone())
}

/// 清空记录。
pub fn clear_action_calls() {
    CALLS.with(|c| c.borrow_mut().clear());
}

/// `wand`（耐久 3）：在点到的面外面那格放金块，掉 1 点耐久，返回 `Success`。
struct Wand;

impl ItemBehaviour for Wand {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        c.set(hit.pos + sim::place::vec(hit.face), reg().default_of("gold_block").expect("应有金块"));
        u.hurt_and_break(1);
        InteractionResult::Success
    }
}

/// `refuser`：`use_on` 返回 `Fail`；`use_item` 返回 `Success`。都记一条。
struct Refuser;

impl ItemBehaviour for Refuser {
    fn use_on(&self, _: &mut BlockCtx, _: &mut ItemUse, _: Hit) -> InteractionResult {
        log("refuser.use_on");
        InteractionResult::Fail
    }
    fn use_item(&self, _: &mut BlockCtx, _: &mut ItemUse) -> InteractionResult {
        log("refuser.use_item");
        InteractionResult::Success
    }
}

/// `passer`：`use_on` 返回 `Pass`；`use_item` 消耗 1 个、返回 `Success`。都记一条。
struct Passer;

impl ItemBehaviour for Passer {
    fn use_on(&self, _: &mut BlockCtx, _: &mut ItemUse, _: Hit) -> InteractionResult {
        log("passer.use_on");
        InteractionResult::Pass
    }
    fn use_item(&self, _: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        log("passer.use_item");
        u.consume(1);
        InteractionResult::Success
    }
}

/// `stamp`：`use_on` 用 `shrink` 减 1 个（创造模式也减）、返回 `Success`。
struct Stamp;

impl ItemBehaviour for Stamp {
    fn use_on(&self, _: &mut BlockCtx, u: &mut ItemUse, _: Hit) -> InteractionResult {
        u.shrink(1);
        InteractionResult::Success
    }
}

/// `swapper`：`use_item` 换成 1 个木棍、返回 `Success`。
struct Swapper;

impl ItemBehaviour for Swapper {
    fn use_item(&self, _: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        u.transform_to(Stack::named("stick", 1));
        InteractionResult::Success
    }
}

/// `quiet`：`use_item` 返回 `Consume`。
struct Quiet;

impl ItemBehaviour for Quiet {
    fn use_item(&self, _: &mut BlockCtx, _: &mut ItemUse) -> InteractionResult {
        log("quiet.use_item");
        InteractionResult::Consume
    }
}

/// `shrugger`：`use_item` 返回 `Pass`。
struct Shrugger;

impl ItemBehaviour for Shrugger {
    fn use_item(&self, _: &mut BlockCtx, _: &mut ItemUse) -> InteractionResult {
        log("shrugger.use_item");
        InteractionResult::Pass
    }
}

/// `decoy`（食物）：`use_item` 返回 `Success`，不调默认实现。
struct Decoy;

impl ItemBehaviour for Decoy {
    fn use_item(&self, _: &mut BlockCtx, _: &mut ItemUse) -> InteractionResult {
        InteractionResult::Success
    }
}

/// `tamer`：右键生物时记下种类、消耗 1 个、返回 `Success`。
struct Tamer;

impl ItemBehaviour for Tamer {
    fn interact_living_entity(&self, _: &mut BlockCtx, u: &mut ItemUse, target: &mut Mob) -> InteractionResult {
        log(format!("tamer.interact {}", target.kind.spec().name));
        u.consume(1);
        InteractionResult::Success
    }
}

/// `gilded`：默认结算以后换成 1 个金锭。
struct Gilded;

impl ItemBehaviour for Gilded {
    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        f.consume();
        Stack::named("gold_ingot", 1)
    }
}

/// `mirage`：不做默认结算，原样返回。
struct Mirage;

impl ItemBehaviour for Mirage {
    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        f.stack()
    }
}

/// `taster`：默认结算前后各记一次饥饿值。
struct Taster;

impl ItemBehaviour for Taster {
    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        log(format!("taster.food {}", f.food_level()));
        f.consume();
        log(format!("taster.food {}", f.food_level()));
        f.stack()
    }
}

/// `gulp`（吃完换成碗）：默认结算以后返回空。
struct Gulp;

impl ItemBehaviour for Gulp {
    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        f.consume();
        None
    }
}

/// `labeled`（耐久 10）：一行灰色的翻译键，一行金色的文字。
struct Labeled;

impl ItemBehaviour for Labeled {
    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        t.translatable("rmc_test_a.labeled.desc", GRAY);
        t.literal("第二行", 0xFFFF_AA00);
    }
}

/// 方块 `turner`：四个水平方向的 `facing`，放下时朝玩家看的方向；`rotate` 转 `facing`，`mirror` 照 `HorizontalDirectionalBlock`。
struct Turner;

impl BlockBehaviour for Turner {
    fn get_state_for_placement(&self, c: &PlaceCtx) -> Option<BlockId> {
        const DIRS: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
        Some(reg().with(c.default, "facing", DIRS[c.horizontal_direction()]))
    }
    fn rotate(&self, state: BlockId, rotation: Rotation) -> BlockId {
        reg().with(state, "facing", rotation.rotate(reg().get(state, "facing").unwrap_or("north")))
    }
    fn mirror(&self, state: BlockId, mirror: Mirror) -> BlockId {
        self.rotate(state, mirror.rotation_of(reg().get(state, "facing").unwrap_or("north")))
    }
}

/// `turner` 的方块物品：`use_on` 潜行时返回 `Success`，否则返回 `Pass`。
struct TurnerItem;

impl ItemBehaviour for TurnerItem {
    fn use_on(&self, _: &mut BlockCtx, u: &mut ItemUse, _: Hit) -> InteractionResult {
        if u.sneaking() { InteractionResult::Success } else { InteractionResult::Pass }
    }
}

pub(crate) fn register(r: &mut Registrar) {
    let p = ItemProps::of;
    let meal = || ItemProps::of().food(FoodProps::of(4, 1.2));
    r.item_with("wand", p().durability(3), Wand);
    r.item_with("refuser", p(), Refuser);
    r.item_with("passer", p(), Passer);
    r.item_with("stamp", p(), Stamp);
    r.item_with("swapper", p(), Swapper);
    r.item_with("quiet", p(), Quiet);
    r.item_with("shrugger", p(), Shrugger);
    r.item_with("decoy", meal(), Decoy);
    r.item_with("tamer", p(), Tamer);
    r.item_with("gilded", meal(), Gilded);
    r.item_with("mirage", meal(), Mirage);
    r.item_with("taster", meal(), Taster);
    r.item_with("gulp", meal().using_converts_to("minecraft:bowl"), Gulp);
    r.item_with("labeled", p().durability(10), Labeled);
    r.item("coal_chip", p().cooking_fuel(300));
    let b = r.block("turner", BlockProps::of().prop(Property::of("facing", &["north", "south", "west", "east"])).default_value("facing", "north"), Turner);
    r.block_item_with(b, p(), TurnerItem);
}
