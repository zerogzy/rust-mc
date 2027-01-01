//! 加在别人掉落表上的（CropDropHandler、KnifeDropHandler、VillagePepperLootHandler）：戴草帽割草、拿厨刀宰鸡宰牛、
//! 村庄箱子里的花椒；对着龙蛋刮粉。

use kaleidoscope_cookery::hand::{is, knife};
use modapi::{BlockDrops, Cmd, Kind, LootCx, LootModifier, MobDrops, Prio, Registrar, Stack, UseItemOn, reg};

use crate::skewer::make;

/// 村庄箱子：四成有 3～10 粒花椒，两成有一棵花椒树苗。
struct Village;

impl LootModifier for Village {
    fn apply(&self, mut loot: Vec<Stack>, cx: &mut LootCx) -> Vec<Stack> {
        if cx.table().starts_with("minecraft:chests/village/") {
            if cx.random() < 0.4 {
                let n = 3 + (cx.random() * 8.0) as u8;
                loot.push(make("sichuan_pepper", n.min(10)));
            }
            if cx.random() < 0.2 {
                loot.push(make("pepper_sapling", 1));
            }
        }
        loot
    }
}

pub fn register(r: &mut Registrar) {
    r.loot_modifier("village_pepper", |_, _| Ok(Village));
    r.on::<BlockDrops>(Prio::Normal, |ev, ctx| {
        let hat = ev.actor.is_some_and(|a| is(a.armor[3].clone(), "kaleidoscope_cookery:straw_hat"));
        if reg().block(ev.state).name != "short_grass" || !hat {
            return;
        }
        for name in ["canola_seeds", "sweet_potato", "onion"] {
            if ctx.random() < 0.125 {
                ev.drops.push(make(name, 1));
            }
        }
    });
    r.on::<MobDrops>(Prio::Normal, |ev, ctx| {
        if !knife(ev.near.as_ref().and_then(|w| Stack::named(w.held?, 1))) {
            return;
        }
        let n = 1 + (ctx.random() < 0.5) as u8;
        match ev.kind {
            Kind::Chicken => ev.drops.push(make("chicken_wing", n)),
            Kind::Cow => ev.drops.extend(Stack::named("kaleidoscope_cookery:raw_cow_offal", n)),
            _ => {}
        }
    });
    // 拿厨刀右键龙蛋：刮一份粉，蛋照样跑
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        if !ev.cancel && reg().block(ev.state).name == "dragon_egg" && knife(ev.actor.held.clone()) {
            let p = ev.pos;
            ctx.cmd(Cmd::edit(move |cx| {
                cx.edits.pop(p, make("dragon_egg_powder", 1));
                crate::crops::wear(cx);
            }));
        }
    });
}
