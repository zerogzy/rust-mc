//! 生物手里、掉出来要用的物品，底层没有的。
//!
//! 照抄原版 26.3 net/minecraft/world/item/Items.java 的 `BOW`、`ARROW`、`ENDER_PEARL`、`TROPICAL_FISH`、`PUFFERFISH`，
//! 和 `TURTLE_SCUTE`、`NETHER_WART`、`GLOWSTONE_DUST`、`RABBIT_FOOT`、`GLISTERING_MELON_SLICE`、`MAGMA_CREAM`，
//! `BLAZE_ROD` 到 `PHANTOM_MEMBRANE` 这些酿造材料
//! 改动：没有光灵箭（player-bow debt.md）。

use modapi::{BlockCtx, Cmd, DispenseConfig, FoodProps, InteractionResult, ItemBehaviour, ItemKey, ItemProps, ItemUse, Pickup, PlayerItems, Rarity, Registrar, ReleaseUse, Stack, bow_power_for_time};

/// 弓的物品名。
pub const BOW: &str = "minecraft:bow";
/// 箭的物品名。
pub const ARROW: &str = "minecraft:arrow";

/// `ARROW_ONLY`。原版看标签 `#arrows`（箭、药箭、光灵箭，正好是所有 `ArrowItem`）。
fn is_arrow(s: &Stack) -> bool {
    modapi::item_behaviour(s.id).is_some_and(|b| b.is_arrow())
}

/// 发射器射箭用默认的 `ProjectileItem.DispenseConfig`。
pub(crate) const ARROW_DISPENSE: DispenseConfig = DispenseConfig { power: 1.1, uncertainty: 6.0, gravity: 0.05 };

/// `ArrowItem`
struct ArrowItem;

impl ItemBehaviour for ArrowItem {
    fn create_dispense_config(&self) -> Option<DispenseConfig> {
        Some(ARROW_DISPENSE)
    }

    fn is_arrow(&self) -> bool {
        true
    }
}

/// 照抄 net/minecraft/world/item/BowItem.java、ProjectileWeaponItem.java。
struct BowItem;

impl ItemBehaviour for BowItem {
    fn use_item(&self, _: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        if !u.creative() && u.projectile(is_arrow).is_none() {
            return InteractionResult::Fail;
        }
        u.start_using(72000)
    }

    fn release_using(&self, r: &mut ReleaseUse) {
        let pow = bow_power_for_time(r.used() as i32);
        if pow < 0.1 {
            return;
        }
        let offhand = r.player().holding == 2;
        let creative = r.creative();
        r.cmd(Cmd::edit_mobs(move |cx| {
            let at = cx.items.projectile(is_arrow);
            if at.is_none() && !creative {
                return;
            }
            // 创造模式身上没有箭也射得出普通的
            let Some(ammo) = at.and_then(|i| cx.items.slots[i].clone()).or_else(|| modapi::reg().item(ARROW).map(|i| Stack::new(i, 1))) else { return };
            let hand = if offhand { PlayerItems::OFFHAND } else { cx.items.selected };
            let bow = cx.items.slots[hand].clone();
            // useAmmo：无限的不用箭，射出去的捡不起来
            let mut free = creative;
            if !creative && let Some(s) = at.and_then(|i| cx.items.slots.get_mut(i)) {
                let n = s.clone().map_or(0, |ammo| bow.clone().map_or(1, |b| cx.edits.lv.ammo_use(&b, &ammo)));
                if s.clone().is_none_or(|s| n > s.count as u16) {
                    return;
                }
                free = n == 0;
                *s = s.clone().and_then(|s| s.with(s.count - n as u8));
            }
            let pickup = if free { Pickup::CreativeOnly } else { Pickup::Allowed };
            let id = cx.mobs.shoot_arrow_by_player(cx.id, cx.player, ammo.id, pow as f64 * 3.0, 1.0, pow == 1.0, pickup);
            cx.mobs.set_pickup_item(id, ammo);
            cx.mobs.fired_from(id, bow);
            if !creative {
                cx.items.slots[hand] = cx.items.slots[hand].clone().and_then(|s| cx.edits.lv.wear(s, 1));
            }
            let pitch = 1.0 / (cx.edits.lv.float() * 0.4 + 1.2) + pow * 0.5;
            cx.edits.lv.sound_at(cx.player.pos, "entity.arrow.shoot", 1.0, pitch);
        }));
    }
}

/// 返回弓。
pub fn register(r: &mut Registrar, turtle: ItemKey) -> ItemKey {
    // Item.Properties().cookingFuel(COOKING_TIME_WOOD_ITEMS_SMALL).durability(384)
    let bow = r.item("bow", ItemProps::of().durability(384).cooking_fuel(300));
    r.behave(bow, BowItem);
    let arrow = r.item_with("arrow", ItemProps::of(), ArrowItem);
    r.combat_tab_accept(bow);
    r.combat_tab_accept(arrow);
    // 只有物品，扔不出去（vanilla-extra-enderman debt.md）
    let pearl = r.item("ender_pearl", ItemProps::of().stacks_to(16));
    r.vanilla_tab_accept("tools_and_utilities", pearl);
    // 吃了多少、中什么毒在引擎的食物表里（`sim::vitals::food`）
    let tropical = r.item("tropical_fish", ItemProps::of().food(FoodProps::of(1, 0.1)));
    let puffer = r.item("pufferfish", ItemProps::of().food(FoodProps::of(1, 0.1)));
    r.vanilla_tab_accept("food_and_drinks", tropical);
    r.vanilla_tab_accept("food_and_drinks", puffer);
    // 酿造的材料，村民也买卖（次序照 CreativeModeTabs）
    let wart = crate::nether_wart::register(r);
    let [scute, dust, foot, melon, cream] = ["turtle_scute", "glowstone_dust", "rabbit_foot", "glistering_melon_slice", "magma_cream"].map(|n| r.item(n, ItemProps::of()));
    // COOKING_TIME_BLAZE_ROD 是 2400 刻
    let rod = r.item("blaze_rod", ItemProps::of().cooking_fuel(2400));
    let breath = r.item("dragon_breath", ItemProps::of().craft_remainder("minecraft:glass_bottle").rarity(Rarity::Uncommon));
    let [breeze, eye, powder, tear, membrane] = ["breeze_rod", "fermented_spider_eye", "blaze_powder", "ghast_tear", "phantom_membrane"].map(|n| r.item(n, ItemProps::of()));
    // 创造模式里按登记的附魔展开成几本（客户端 `Tab::stacks`），排在这一页最后
    let book = r.item("enchanted_book", ItemProps::of().stacks_to(1).rarity(Rarity::Rare));
    for item in [scute, rod, breeze, pearl, wart, dust, breath, eye, powder, foot, melon, puffer, cream, tear, turtle, membrane, book] {
        r.vanilla_tab_accept("ingredients", item);
    }
    bow
}
