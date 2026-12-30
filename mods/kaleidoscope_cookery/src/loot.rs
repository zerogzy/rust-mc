//! 加在别人掉落表上的：厨刀杀猪那几样出油、戴草帽割草出种子（`loot_modifiers/*`）。

use modapi::{BlockDrops, Kind, MobDrops, Prio, Registrar, Stack, reg};

use crate::hand::{is, knife};

/// 杀了出几份 1～2 块油。僵尸猪灵、猪灵、疣猪兽这些游戏里还没有，见 debt.md。
fn oil_rolls(kind: Kind) -> u32 {
    if kind == Kind::Pig { 1 } else { 0 }
}

/// 一次抽一样：每样先各有八分之一的机会入选，入选的里面均匀挑一样。
const SEEDS: [&str; 8] = [
    "kaleidoscope_cookery:tomato_seed",
    "kaleidoscope_cookery:chili_seed",
    "kaleidoscope_cookery:lettuce_seed",
    "kaleidoscope_cookery:wild_rice",
    "kaleidoscope_cookery:tea_seed",
    "beetroot_seeds",
    "pumpkin_seeds",
    "melon_seeds",
];

pub fn register(r: &mut Registrar) {
    r.on::<MobDrops>(Prio::Normal, |ev, ctx| {
        if !knife(ev.near.as_ref().and_then(|w| Stack::named(w.held?, 1))) {
            return;
        }
        for _ in 0..oil_rolls(ev.kind) {
            ev.drops.extend(Stack::named("kaleidoscope_cookery:oil", if ctx.random() < 0.5 { 1 } else { 2 }));
        }
    });
    r.on::<BlockDrops>(Prio::Normal, |ev, ctx| {
        if reg().block(ev.state).name != "short_grass" || !ev.actor.is_some_and(|a| is(a.armor[3].clone(), "kaleidoscope_cookery:straw_hat")) {
            return;
        }
        let picked: Vec<&str> = SEEDS.iter().copied().filter(|_| ctx.random() < 0.125).collect();
        if !picked.is_empty() {
            let i = (ctx.random() * picked.len() as f32) as usize;
            ev.drops.extend(Stack::named(picked[i.min(picked.len() - 1)], 1));
        }
    });
}
