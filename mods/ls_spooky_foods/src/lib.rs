//! Spooky Foods（`ls_spooky_foods`）：照 26.3 NeoForge 版 1.0.3 的 jar 移植（openspec 变更 mod-item-blockentity，
//! `specs/ls-spooky-foods`）。
//!
//! 14 个物品各是一个 `Item` 子类：构造函数里写食物数值，`finishUsingItem` 先调 `super`（默认结算）再调一个过程类。
//! 这里物品属性照构造函数，过程类换成一个 [`ItemBehaviour`]（[`Eaten`]），数据在 [`table`]。
//! 贴图、模型、语言文件、配方从 `run/mods/` 里的 jar 读（mod-resources），不在这里。

pub mod table;

use modapi::{Cmd, CreativeTab, ExplosionInteraction, FoodProps, Identifier, ItemBehaviour, ItemCtx, ItemKey, ItemProps, ModDef, Registrar};
use table::Step;

/// Spooky Foods 模组。
pub static MOD: ModDef = ModDef { id: "ls_spooky_foods", deps: &[], init };

/// 移植时对照的 jar 版本。
pub const VERSION: &str = "1.0.3";

/// 一个物品吃完时的过程类（`*Procedure.execute`）：按表里的先后一步一步做。
pub struct Eaten(pub &'static table::Food);

impl ItemBehaviour for Eaten {
    fn finish_using_item(&self, c: &mut ItemCtx) {
        let mut cmds = Vec::new();
        for s in self.0.steps {
            step(s, c, &mut cmds);
        }
        for x in cmds {
            c.cmd(x);
        }
    }
}

/// 过程类里的一步换成命令，追加到 `out`。
fn step(s: &Step, c: &mut ItemCtx, out: &mut Vec<Cmd>) {
    // 表里写死的名字都合法；写错了这一步不做，测试会发现
    let id = Identifier::try_parse;
    match *s {
        Step::Give(e, ticks, amp) => out.push(Cmd::Potion(e, ticks, amp)),
        Step::Chance(p, then) => {
            if c.random_float() < p {
                step(then, c, out);
            }
        }
        Step::Spawn(entity) => out.extend(id(entity).map(|entity| Cmd::SpawnMob { entity, pos: c.pos().floor().as_ivec3() })),
        // 原版点燃会清掉冻结（`Entity.igniteForTicks` 里的 `clearFreeze`）
        Step::Ignite(secs) => out.extend([Cmd::Fire(secs), Cmd::Freeze(0)]),
        Step::Freeze(ticks) => out.push(Cmd::Freeze(ticks)),
        Step::Later(ticks, then) => {
            let mut cmds = Vec::new();
            step(then, c, &mut cmds);
            out.push(Cmd::After { ticks, cmds });
        }
        Step::ExplodeTnt(power) => out.push(Cmd::Explode { pos: c.pos(), power, interaction: ExplosionInteraction::Tnt }),
        Step::AddParticle(p, vel) => out.extend(id(p).map(|p| Cmd::add_particle(p, c.pos(), vel.into()))),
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
