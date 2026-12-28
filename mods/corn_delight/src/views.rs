//! 截图自测 `--ui-test corn_delight:scene`：在面前摆一排玉米和两样桌上的。只有单人时走得通。

use farmersdelight::hand::*;
use modapi::client::event::{ClientEvents, UiTest};
use modapi::{Cmd, EditCx, IVec3, PlayerTick, Prio, Registrar, Stack, reg};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::NS;

fn stage(cx: &mut EditCx) {
    let o = cx.player.pos.floor().as_ivec3();
    let at = |x: i32, y: i32, z: i32| o + IVec3::new(x, y, z);
    let base = |n: &str| reg().default_of(&format!("{NS}{n}")).unwrap_or_else(|| panic!("没有方块 {n}"));
    let e = &mut *cx.edits;
    for (i, age) in [1, 3, 5, 7].into_iter().enumerate() {
        let x = i as i32 * 2 - 4;
        e.set(at(x, -1, 5), set_num(base_vanilla("farmland"), "moisture", 7));
        e.set(at(x, 0, 5), set_num(base("corn_crop"), "age", age));
        if age >= 5 {
            e.set(at(x, 1, 5), set_num(withb(base("corn_crop"), "upper", true), "age", age));
        }
    }
    e.set(at(4, 0, 5), base("wild_corn"));
    for (x, n) in [(-3, "nachos_block"), (-1, "popcorn_box"), (1, "corn_crate"), (3, "corn_kernel_bag")] {
        e.set(at(x, 0, 3), with(base(n), "facing", "north"));
    }
    for (i, n) in ["corn", "corn_soup", "taco", "creamy_corn_drink", "corn_dog", "cob_pipe"].into_iter().enumerate() {
        cx.items.slots[i] = Stack::named(&format!("{NS}{n}"), 1);
    }
}

pub fn register(r: &mut Registrar) {
    let ask = Arc::new(AtomicBool::new(false));
    let to = ask.clone();
    r.on_client::<UiTest>(Prio::Normal, move |ev| {
        if ev.mod_id == crate::MOD.id {
            to.store(true, Relaxed);
        }
    });
    r.on::<PlayerTick>(Prio::Late, move |_, ctx| {
        if ask.swap(false, Relaxed) {
            ctx.cmd(Cmd::edit(stage));
        }
    });
}
