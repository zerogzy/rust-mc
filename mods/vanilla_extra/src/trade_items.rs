//! 村民的交易要用、底层没有、又不归别的线的物品和方块。
//!
//! 照抄原版 26.3 net/minecraft/world/item/Items.java 里同名的那些，net/minecraft/world/level/block/Blocks.java 的 `GLOWSTONE`、
//! `QUARTZ_BLOCK`、`QUARTZ_PILLAR`，
//! 和 component/SuspiciousStewEffects.java
//! 改动：附魔之瓶扔不出去，画挂不上墙，钓鱼竿、鳕鱼桶、船、弩、书与笔、皮革马铠只是物品，还不能用（vanilla-extra-villager-mob debt.md）。

use modapi::components::{self, Tag};
use modapi::{BlockBehaviour, BlockProps, Cmd, Effect, FinishUse, FoodProps, ItemBehaviour, ItemProps, MobEffectInstance, Property, Rarity, Registrar, Slot, SoundType, Stack};

/// `SuspiciousStewEffects`：一碗里带的效果（不带 `minecraft:`）和几刻；没写时长的是 160 刻。
fn stew_effects(s: &Stack) -> Vec<(String, i32)> {
    let Some(Tag::List(list)) = components::get(s, "minecraft:suspicious_stew_effects") else { return Vec::new() };
    list.iter()
        .filter_map(|t| {
            let c = t.as_compound()?;
            let id = c.get("id")?.as_str()?;
            Some((id.strip_prefix("minecraft:").unwrap_or(id).to_string(), c.get("duration").map_or(160, |t| t.as_i64() as i32)))
        })
        .collect()
}

struct SuspiciousStew;

impl ItemBehaviour for SuspiciousStew {
    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        let effects = f.stack().map(|s| stew_effects(&s)).unwrap_or_default();
        f.consume();
        for (name, ticks) in effects {
            // 引擎没有饱和效果（`SaturationMobEffect`，每刻 `eat(1, 1.0)`），别处也没有来源：一次加完，只少了那几刻的图标
            if name == "saturation" {
                (0..ticks.min(20)).for_each(|_| f.feed(1, 1.0));
                continue;
            }
            let Some(e) = Effect::parse(&name).map(|e| MobEffectInstance::new(e, ticks, 0)) else { continue };
            f.cmd(Cmd::AddEffect(e));
        }
        f.stack()
    }
}

/// 引擎的类管着的、没有自己行为的方块。
struct Plain;

impl BlockBehaviour for Plain {}

/// 26.3 `MapColor` 的编号。
const SAND: u8 = 2;
const QUARTZ: u8 = 14;

fn blocks(r: &mut Registrar) {
    let glowstone = r.block("glowstone", BlockProps::of().map_color(SAND).instrument("pling").strength(0.3, 0.3).sound(SoundType::GLASS).light_level(15).not_redstone_conductor(), Plain);
    let item = r.block_item(glowstone, ItemProps::of());
    r.vanilla_tab_accept("natural_blocks", item);
    r.vanilla_tab_accept("functional_blocks", item);
    let quartz = || BlockProps::of().map_color(QUARTZ).instrument("basedrum").requires_correct_tool_for_drops().strength(0.8, 0.8).sound(SoundType::STONE);
    let block = r.block("quartz_block", quartz(), Plain);
    let item = r.block_item(block, ItemProps::of());
    r.vanilla_tab_accept("building_blocks", item);
    let axis = Property::of("axis", &["x", "y", "z"]);
    let pillar = r.block("quartz_pillar", quartz().engine_class("RotatedPillarBlock>Block>BlockBehaviour").prop(axis).default_value("axis", "y"), Plain);
    let item = r.block_item(pillar, ItemProps::of());
    r.vanilla_tab_accept("building_blocks", item);
}

/// 一页里的次序照 `CreativeModeTabs`。
fn items(r: &mut Registrar) {
    let one = || ItemProps::of().stacks_to(1);
    let mut add = |tab: &str, name: &str, props: ItemProps| {
        let item = r.item(name, props);
        r.vanilla_tab_accept(tab, item);
        item
    };
    add("functional_blocks", "painting", ItemProps::of());
    add("tools_and_utilities", "cod_bucket", one());
    // cookingFuel(COOKING_TIME_WOOD_ITEMS_SMALL)
    add("tools_and_utilities", "fishing_rod", ItemProps::of().durability(64).cooking_fuel(300));
    add("tools_and_utilities", "writable_book", one());
    for wood in ["oak", "spruce", "jungle", "acacia", "dark_oak"] {
        // cookingFuel(COOKING_TIME_BOATS)
        add("tools_and_utilities", &format!("{wood}_boat"), one().cooking_fuel(1200));
    }
    add("combat", "leather_horse_armor", one());
    add("combat", "crossbow", ItemProps::of().durability(465).cooking_fuel(300));
    add("food_and_drinks", "rabbit", ItemProps::of().food(FoodProps::of(3, 0.3)));
    add("food_and_drinks", "rabbit_stew", one().food(FoodProps::of(10, 0.6)).using_converts_to("minecraft:bowl"));
    add("ingredients", "quartz", ItemProps::of());
    // 原版的物品页上有每种花的一碗，物品页带不了组件，不放
    let stew = r.item("suspicious_stew", one().food(FoodProps::of(6, 0.6).always_edible()).using_converts_to("minecraft:bowl"));
    r.behave(stew, SuspiciousStew);
}

pub fn register(r: &mut Registrar) {
    let bottle = r.item("experience_bottle", ItemProps::of().rarity(Rarity::Uncommon));
    r.vanilla_tab_accept("ingredients", bottle);
    let hide = r.item("rabbit_hide", ItemProps::of());
    r.vanilla_tab_accept("ingredients", hide);
    blocks(r);
    items(r);
}
