//! 物品：方块的、食物、工具、包裹；创造栏那一页。

use modapi::{
    BlockCtx, BlockKey, Cmd, CreativeTab, DVec3, Effect, FoodProps, Hit, HoverArg, HoverText, IVec3, InteractionResult, ItemBehaviour, ItemCtx, ItemProps, ItemUse, Registrar, Slot, Stack,
};

use crate::home::*;
use crate::menu::Menus;
use crate::net::Page;
use crate::table::TABLE;
use crate::{bench, tv};

const GRAY: u32 = 0xFFAA_AAAA;
const AQUA: u32 = 0xFF55_FFFF;
const YELLOW: u32 = 0xFFFF_FF55;

/// 食物：营养、饱和系数。
#[rustfmt::skip]
const FOODS: [(&str, i32, f32); 9] = [
    ("bread_slice", 1, 0.2), ("toast", 1, 0.3), ("sweet_berry_jam_toast", 6, 0.6), ("glow_berry_jam_toast", 6, 0.6), ("cheese", 2, 0.6),
    ("cheese_sandwich", 6, 0.5), ("cheese_toastie", 6, 0.7), ("vegetable_pizza_slice", 5, 0.8), ("meatlovers_pizza_slice", 8, 0.8),
];

/// 要接电的。
struct Electric;
impl ItemBehaviour for Electric {
    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        let from = HoverArg::Key { before: String::new(), key: "gui.refurbished_furniture.electricity_generator".into(), after: String::new() };
        t.translatable_with("gui.refurbished_furniture.requires_power", vec![from], GRAY);
    }
}

/// 门垫：物品上带着画。
struct Mat(Menus);
impl ItemBehaviour for Mat {
    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, pos: IVec3, stack: &Stack) {
        match bench::image_of(stack) {
            Some(i) => c.edits().home(pos).image = i,
            // 还没画过：放下来就画（DoorMatBlock.setPlacedBy）
            None => self.0.page(c, Page::Mat, pos),
        }
    }

    /// 一张画过的、一张没画过的，照着再画一张（引擎里原来就这样，搬过来不变）。
    fn craft_special(&self, grid: &[Slot], _: usize) -> Slot {
        let mut it = grid.iter().flatten();
        let (a, b) = (it.next()?, it.next()?);
        if it.next().is_some() || a.name() != b.name() {
            return None;
        }
        let image = match (bench::image_of(a), bench::image_of(b)) {
            (Some(i), None) | (None, Some(i)) => i,
            _ => return None,
        };
        bench::mat(&image).map(|s| Stack { count: 2, ..s })
    }
}

/// 拆包裹，里面的东西掉在脚边（PackageItem）。
struct Package;
impl ItemBehaviour for Package {
    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let Some(s) = u.stack() else { return InteractionResult::Pass };
        let at = u.player().pos;
        bench::open_package(c.edits(), at, &s);
        u.set_stack(s.with(s.count - 1));
        InteractionResult::Success
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        let Some(p) = bench::unwrap(s) else { return };
        if !p.from.is_empty() {
            t.translatable_args("gui.refurbished_furniture.package_sent_by", &[&p.from], AQUA);
        }
        p.note.lines().for_each(|l| t.literal(l, GRAY));
        t.translatable("gui.refurbished_furniture.package_open", YELLOW);
    }
}

/// 遥控器：对着电视按，换台（TelevisionRemoteItem）。
struct Remote;
impl ItemBehaviour for Remote {
    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let p = u.player();
        let (eye, look) = (p.pos + DVec3::Y * p.eye_height_target() as f64, p.look_vector().as_dvec3());
        if tv::remote(c.edits(), eye, look) { InteractionResult::Success } else { InteractionResult::Pass }
    }
}

/// 扳手：接线点归客户端选（[`crate::client::wires`]），对着别的方块什么都不做。
struct Wrench;
impl ItemBehaviour for Wrench {
    fn use_on(&self, _: &mut BlockCtx, _: &mut ItemUse, _: Hit) -> InteractionResult {
        InteractionResult::Success
    }
}

/// 荤披萨：急迫 5 秒。
struct Meaty;
impl ItemBehaviour for Meaty {
    fn finish_using_item(&self, c: &mut ItemCtx) {
        c.cmd(Cmd::Potion(Effect::Haste, 100, 0));
    }
}

pub fn register(r: &mut Registrar, blocks: &[(&'static str, BlockKey)], menus: &Menus) {
    let mut list = Vec::new();
    for name in &TABLE.items {
        let id = if let Some(&(_, b)) = blocks.iter().find(|b| b.0 == name) {
            let row = TABLE.blocks.iter().find(|r| r.name == *name).expect("方块是从这张表登记的");
            if name == "door_mat" {
                r.block_item_with(b, ItemProps::of(), Mat(menus.clone())).item
            } else if !matches!(node(kind_of(row)), 0 | SOURCE) {
                r.block_item_with(b, ItemProps::of(), Electric).item
            } else {
                r.block_item(b, ItemProps::of()).item
            }
        } else if let Some(&(_, n, sat)) = FOODS.iter().find(|f| f.0 == name) {
            let p = ItemProps::of().food(FoodProps::of(n, sat));
            // FoodProperties.Builder.fast
            let p = if matches!(name.as_str(), "bread_slice" | "toast") { p.consume_seconds(0.8) } else { p };
            if name == "meatlovers_pizza_slice" { r.item_with(name, p, Meaty).item } else { r.item(name, p).item }
        } else {
            match name.as_str() {
                // 都是 SwordItem，木剑、石剑那一级的耐久
                "spatula" => r.item(name, ItemProps::of().durability(59).damage_per_block(2).damage_per_attack(1)).item,
                "knife" => r.item(name, ItemProps::of().durability(131).damage_per_block(2).damage_per_attack(1)).item,
                "wheat_flour" => r.item(name, ItemProps::of().craft_remainder("minecraft:bowl")).item,
                "package" => r.item_with(name, ItemProps::of().stacks_to(1), Package).item,
                "television_remote" => r.item_with(name, ItemProps::of().stacks_to(1), Remote).item,
                "wrench" => r.item_with(name, ItemProps::of().stacks_to(1), Wrench).item,
                _ => r.item(name, ItemProps::of()).item,
            }
        };
        list.push((name.as_str(), id));
    }
    let icon = list.iter().find(|i| i.0 == "oak_table").map_or(list[0].1, |i| i.1);
    // 包裹只能寄出来，不在创造栏里
    let items = list.iter().filter(|i| i.0 != "package").map(|i| i.1).collect();
    r.creative_tab("creative_tab", CreativeTab { title: "itemGroup.refurbished_furniture".into(), icon, items });
}
