//! 截图自测 `--ui-test farmersdelight:<什么>`：`scene` 在面前摆一厨房、一片地；`pot` 打开一口正在煮的厨锅。
//! 只有单人时走得通：客户端记下来，服务端下一刻摆。

use modapi::building::sim::place::Edits;
use modapi::client::event::{ClientEvents, UiTest};
use modapi::{Cmd, EditCx, IVec3, PlayerTick, Prio, Registrar, Stack};
use std::sync::{Arc, Mutex, PoisonError};

use crate::hand::*;
use crate::kitchen::{Pot, fill};
use crate::menu::Menus;
use crate::table::{base, st};

fn stage(cx: &mut EditCx) {
    let o = cx.player.pos.floor().as_ivec3();
    let at = |x: i32, y: i32, z: i32| o + IVec3::new(x, y, z);
    let own = |n: &str| withb(with(base(n), "facing", "north"), "waterlogged", false);
    let e: &mut Edits = cx.edits;
    let lit = |id| withb(id, "lit", true);
    // 中间一排：灶、灶上的锅、砧板、橱柜
    e.set(at(-3, 0, 4), lit(own("stove")));
    let food: Vec<_> = (0..6).map(|i| (i, Stack::named(["beef", "porkchop", "chicken", "potato", "mutton", "cod"][i], 1))).collect();
    fill(e, at(-3, 0, 4), &food, None);
    e.set(at(-2, 0, 4), lit(own("stove")));
    e.set(at(-2, 1, 4), own("cooking_pot"));
    e.set(at(-1, 0, 4), lit(own("stove")));
    e.set(at(-1, 1, 4), own("skillet"));
    fill(e, at(-1, 1, 4), &[(0, Stack::named("beef", 12))], None);
    e.set(at(0, 0, 4), own("oak_cabinet"));
    e.set(at(0, 1, 4), own("cutting_board"));
    fill(e, at(0, 1, 4), &[(0, st("cabbage", 3))], None);
    e.set(at(1, 0, 4), own("wooden_basket"));
    e.set(at(2, 0, 4), withb(own("oak_cabinet"), "open", true));
    // 桌上的
    for (i, n) in ["roast_chicken_block", "honey_glazed_ham_block", "shepherds_pie_block", "gleaming_salad_block", "rice_roll_medley_block", "stuffed_pumpkin_block", "apple_pie", "chocolate_pie"].into_iter().enumerate() {
        e.set(at(i as i32 - 4, 0, 6), own("tomato_crate"));
        let id = own(n);
        e.set(at(i as i32 - 4, 1, 6), if n == "chocolate_pie" { set_num(id, "bites", 2) } else { id });
    }
    // 地里的
    for x in -5..=5 {
        e.set(at(x, -1, 9), set_num(base("rich_soil_farmland"), "moisture", 7));
    }
    for (x, id) in [
        (-5, set_num(base("cabbages"), "age", 7)),
        (-4, set_num(base("onions"), "age", 7)),
        (-3, set_num(base("budding_tomatoes"), "age", 3)),
        (-2, set_num(base("tomatoes"), "age", 3)),
        (0, base("wild_cabbages")),
        (1, base("wild_onions")),
        (2, base("wild_tomatoes")),
        (4, set_num(base("brown_mushroom_colony"), "age", 3)),
    ] {
        e.set(at(x, 0, 9), id);
    }
    e.set(at(-2, 1, 9), set_num(base("tomatoes_on_rope"), "age", 3));
    // 告示牌、榻榻米、绳子
    e.set(at(5, 0, 6), withb(with(base("canvas_sign"), "rotation", "8"), "waterlogged", false));
    e.set(at(6, 0, 6), withb(with(base("blue_canvas_sign"), "rotation", "8"), "waterlogged", false));
    e.set(at(6, 0, 4), base("tatami"));
    e.set(at(6, 1, 4), own("half_tatami_mat"));
    for x in 4..=7 {
        e.set(at(x, 0, 8), withb(withb(own("rope_fence"), "east", x < 7), "west", x > 4));
    }
    let slots = &mut cx.items.slots;
    for (i, n) in ["iron_knife", "skillet", "cooking_pot", "rope", "hamburger", "vegetable_soup", "hot_cocoa", "canvas_sign", "stove"].into_iter().enumerate() {
        slots[i] = st(n, 1);
    }
}

fn pot(cx: &mut EditCx, menus: Menus) {
    let p = cx.player.pos.floor().as_ivec3() + IVec3::new(0, 1, 2);
    cx.edits.set(p - IVec3::Y, withb(with(base("stove"), "facing", "north"), "lit", true));
    cx.edits.set(p, withb(with(base("cooking_pot"), "facing", "north"), "waterlogged", false));
    let items = [(0, st("tomato", 8)), (1, st("onion", 4)), (2, Stack::named("beef", 3)), (6, st("beef_stew", 3)), (7, Stack::named("bowl", 5))];
    // 碗格放着碗会马上盛走：出口先占满别的
    fill(cx.edits, p, &items, Some(Pot { vessel: "bowl".into(), ..Pot::default() }));
    cx.edits.entity(p).items[8] = st("vegetable_soup", 1);
    cx.level().open_menu(p, menus.pot);
}

pub fn register(r: &mut Registrar, menus: Menus) {
    let ask: Arc<Mutex<Option<String>>> = Arc::default();
    let to = ask.clone();
    r.on_client::<UiTest>(Prio::Normal, move |ev| {
        if ev.mod_id == crate::MOD.id {
            *to.lock().unwrap_or_else(PoisonError::into_inner) = Some(ev.what.to_owned());
        }
    });
    r.on::<PlayerTick>(Prio::Late, move |_, ctx| {
        let Some(what) = ask.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
        ctx.cmd(Cmd::edit(move |cx| if what == "pot" { pot(cx, menus) } else { stage(cx) }));
    });
}
