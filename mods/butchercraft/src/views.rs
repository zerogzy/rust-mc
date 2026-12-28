//! 截图自测 `--ui-test butchercraft:<什么>`：`scene` 是面前摆几个肉钩、屠宰台、绞肉机和每种头；
//! `wear=<头>,<胸>,<腿>,<脚>` 是穿上几件（不穿的写 `-`）。只有单人时走得通：客户端记下来，服务端下一刻摆。

use modapi::client::event::{ClientEvents, UiTest};
use modapi::{Cmd, EditCx, IVec3, PlayerTick, Prio, Registrar, reg};
use std::sync::{Arc, Mutex, PoisonError};

use crate::grinder::Mill;
use crate::items::st;
use crate::station::{self, Station};
use crate::table::{NS, TABLE};

/// 挂着什么、第几步。
const HOOKS: [(&str, u16); 6] = [("cow_carcass", 0), ("cow_carcass", 3), ("pig_carcass", 0), ("sheep_carcass", 1), ("goat_carcass", 0), ("chicken_carcass", 0)];
const TABLES: [&str; 3] = ["beef", "porkchop", "chicken"];

fn stage(what: &str, cx: &mut EditCx) {
    if let Some(l) = what.strip_prefix("wear=") {
        for (k, n) in l.split(',').take(4).enumerate() {
            cx.items.armor[3 - k] = st(n, 1);
        }
        return;
    }
    let o = cx.player.pos.floor().as_ivec3();
    // 默认状态是含水的（照原模组），这里放干的
    let own = |n: &str| {
        let id = reg().with(reg().default_of(&format!("{NS}{n}")).unwrap_or(modapi::AIR), "facing", "north");
        if reg().get(id, "waterlogged").is_some() { reg().with(id, "waterlogged", "false") } else { id }
    };
    for (i, (n, stage)) in HOOKS.into_iter().enumerate() {
        let p = o + IVec3::new(i as i32 * 2 - 5, 3, 7);
        cx.edits.set(p, own("meat_hook"));
        cx.edits.entity(p).items[0] = st(n, 1);
        *station::data(cx.edits, p) = Station { stage, ..Default::default() };
        station::fill(cx.edits, p, true);
    }
    for (i, n) in TABLES.into_iter().enumerate() {
        let p = o + IVec3::new(i as i32 * 2 - 4, 0, 4);
        cx.edits.set(p, own("butcher_block"));
        cx.edits.entity(p).items[0] = modapi::Stack::named(n, 1);
        station::fill(cx.edits, p, false);
    }
    let p = o + IVec3::new(2, 0, 4);
    cx.edits.set(p, own("grinder"));
    let e = cx.edits.entity(p);
    (e.items[0], e.items[1]) = (st("beef_scraps", 8), st("grinder_tip", 1));
    e.extra = modapi::Extra::new(Mill { grinds: 2, max: 4, used: 1, extruder: false, recipe: 1 });
    for (i, row) in TABLE.blocks.iter().filter(|b| b.is("AnimalHeadBlock")).enumerate() {
        let id = reg().default_of(&format!("{NS}{}", row.name)).unwrap_or(modapi::AIR);
        cx.edits.set(o + IVec3::new(i as i32 % 9 - 4, 0, 2 + i as i32 / 9), reg().with(id, "rotation", "0"));
    }
}

pub fn register(r: &mut Registrar) {
    let ask: Arc<Mutex<Option<String>>> = Arc::default();
    let to = ask.clone();
    r.on_client::<UiTest>(Prio::Normal, move |ev| {
        if ev.mod_id == crate::MOD.id {
            *to.lock().unwrap_or_else(PoisonError::into_inner) = Some(ev.what.to_owned());
        }
    });
    r.on::<PlayerTick>(Prio::Late, move |_, ctx| {
        if let Some(what) = ask.lock().unwrap_or_else(PoisonError::into_inner).take() {
            ctx.cmd(Cmd::edit(move |cx| stage(&what, cx)));
        }
    });
}
