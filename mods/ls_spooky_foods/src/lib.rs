//! Spooky Foods（`ls_spooky_foods`）：照 26.3 NeoForge 版 1.0.3 的 jar 移植（openspec 变更 mod-item-blockentity，
//! `specs/ls-spooky-foods`）。
//!
//! 14 个物品各是一个 `Item` 子类：构造函数里写食物数值，`finishUsingItem` 先调 `super`（默认结算）再调一个过程类。
//! 这里物品属性照构造函数，过程类换成一个 [`ItemBehaviour`]（[`Eaten`]），数据在 [`table`]。
//! 贴图、模型、语言文件、配方从 `run/mods/` 里的 jar 读（mod-resources），不在这里。

pub mod table;

use modapi::{Cmd, CreativeTab, FoodProps, ItemBehaviour, ItemCtx, ItemKey, ItemProps, ModDef, Registrar};

/// Spooky Foods 模组。
pub static MOD: ModDef = ModDef { id: "ls_spooky_foods", deps: &[], init };

/// 移植时对照的 jar 版本。
pub const VERSION: &str = "1.0.3";

/// 一个物品吃完时的过程类（`*Procedure.execute`）：按表里的先后加药水效果，概率小于 1 的取一次确定的随机数。
pub struct Eaten(pub &'static table::Food);

impl ItemBehaviour for Eaten {
    fn finish_using_item(&self, c: &mut ItemCtx) {
        for &(e, ticks, amp, chance) in self.0.gains {
            // `if (Math.random() < p)`：必得的不取随机数（字节码里没有这次调用）
            if chance >= 1.0 || c.random_float() < chance {
                c.cmd(Cmd::Potion(e, ticks, amp));
            }
        }
    }
}

/// 注册 14 个物品和创造模式物品页 `ls_spooky_foods:spooky_foods`。
pub fn init(r: &mut Registrar) {
    // 资源和数据从 run/mods/ 里的 jar 读
    r.resources_from_jar(VERSION);
    let mut keys: Vec<(&str, ItemKey)> = Vec::with_capacity(table::FOODS.len());
    for f in &table::FOODS {
        let mut food = FoodProps::of(f.nutrition, f.saturation_modifier);
        if f.always {
            food = food.always_edible();
        }
        let mut p = ItemProps::of().stacks_to(f.max_stack).food(food).consume_seconds(f.seconds);
        if let Some(to) = f.converts_to {
            p = p.using_converts_to(to);
        }
        keys.push((f.name, r.item_with(f.name, p, Eaten(f))));
    }
    let inv = |name: &str| keys.iter().find(|k| k.0 == name).map_or(modapi::AIR, |k| k.1.item);
    r.creative_tab("spooky_foods", CreativeTab { title: table::TAB_TITLE.into(), icon: inv(table::TAB_ICON), items: table::TAB.iter().map(|n| inv(n)).collect() });
}
