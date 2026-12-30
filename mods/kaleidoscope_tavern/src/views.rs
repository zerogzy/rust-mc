//! 截图自测 `--ui-test kaleidoscope_tavern:<什么>`：`scene` 在面前摆一屋子；`text` 对着黑板打开写字界面。
//! 只有单人时走得通：客户端记下来，服务端下一刻摆。

use modapi::client::event::{ClientEvents, UiTest};
use modapi::{Cmd, EditCx, Extra, IVec3, PlayerTick, Prio, Registrar, Slot};
use std::sync::{Arc, Mutex, PoisonError};

use crate::barrel::{self, Barrel};
use crate::bottles::filled;
use crate::decor::Board;
use crate::hand::*;
use crate::shaker::{Mix, SLOTS};
use crate::table::{base, st};
use crate::tub::Tub;

fn wine(name: &str, level: u8) -> Slot {
    st(name, 1).map(|s| filled(s.id, level))
}

fn stage(cx: &mut EditCx) {
    let o = cx.player.pos.floor().as_ivec3();
    let at = |x: i32, y: i32, z: i32| o + IVec3::new(x, y, z);
    let own = |n: &str| with(base(n), "facing", "north");
    let e = &mut *cx.edits;
    let clear = |e: &mut modapi::building::sim::place::Edits, p: IVec3, id| e.set(p, withb(id, "waterlogged", false));
    // 后排：开着的、盖着的酒桶
    for (x, open) in [(-4, true), (4, false)] {
        let p = at(x, 0, 11);
        let main = set_num(with(own("barrel"), "layer", "floor"), "index", 4);
        e.set(p, main);
        barrel::placed(e, p, main);
        *data::<Barrel>(e, p) = Barrel { fluid: 3000, kind: 3, open, ..Barrel::default() };
        (e.entity(p).items[0], e.entity(p).items[1]) = (st("grape", 8), modapi::Stack::named("sugar", 2));
    }
    let p = at(0, 0, 10);
    e.set(p, own("pressing_tub"));
    e.entity(p).items[0] = st("grape", 6);
    *data::<Tub>(e, p) = Tub { amount: 500, kind: 3 };
    // 酒架一排
    for (i, (n, b, count)) in [("holder", "wine", 1), ("tilted_rack", "wine", 3), ("circular_rack", "wine", 6), ("cellar_cabinet", "wine", 9), ("bar_cabinet", "rum", 2), ("glassware_holder", "empty_glassware", 4)].into_iter().enumerate() {
        let p = at(i as i32 * 2 - 5, 0, 7);
        clear(e, p, own(n));
        for s in e.entity(p).items.iter_mut().take(count) {
            *s = st(b, 1);
        }
    }
    // 前排：酒、鸡尾酒、雪克杯
    let p = at(-3, 0, 4);
    clear(e, p, set_num(own("wine"), "count", 3));
    e.entity(p).items[..3].fill(wine("wine", 4));
    clear(e, at(-2, 0, 4), own("mojito"));
    clear(e, at(-1, 0, 4), own("mystery_cocktail"));
    let mut m = Mix::default();
    for (i, s) in [wine("wine", 5), wine("rum", 6), wine("vodka", 6)].into_iter().enumerate() {
        if let Some(s) = s {
            m.put(i, &s);
        }
    }
    clear(e, at(0, 0, 4), own("signature_cocktail"));
    *data::<Mix>(e, at(0, 0, 4)) = m.clone();
    clear(e, at(1, 0, 4), base("shaker"));
    *data::<Mix>(e, at(1, 0, 4)) = m.clone();
    clear(e, at(2, 0, 4), own("sakura_incense"));
    let id = e.get(at(2, 0, 4));
    e.set(at(2, 0, 4), withb(id, "open", true));
    // 黑板、立牌、凳子、沙发
    for (x, position) in [(-9, "right"), (-8, "middle"), (-7, "left")] {
        for (y, h) in [(0, "bottom"), (1, "top")] {
            clear(e, at(x, y, 7), with(with(own("chalkboard"), "position", position), "half", h));
        }
    }
    e.entity(at(-8, 0, 7)).extra = Extra::new(Board { text: "今日特饮\n葡萄酒 ×3\n莫吉托 ×1".into(), ..Board::default() });
    for (y, h) in [(0, "bottom"), (1, "top")] {
        clear(e, at(8, y, 7), with(base("sunflower_sandwich_board"), "half", h));
    }
    e.entity(at(8, 0, 7)).extra = Extra::new(Board { text: "WELCOME".into(), color: 1, glow: true, ..Board::default() });
    clear(e, at(9, 0, 6), own("red_bar_stool"));
    clear(e, at(10, 0, 6), own("white_sofa"));
    // 葡萄：架子上挂着熟的、没熟的
    let vine = |n: &str, t: &str| withb(set_num(with(base(n), "type", t), "age", 3), "waterlogged", false);
    for y in 0..2 {
        e.set(at(-7, y, 4), vine("grapevine_trellis", "single"));
    }
    e.set(at(-7, 2, 4), vine("grapevine_trellis", "cross_east_west"));
    for (x, age) in [(-6, 5), (-5, 2)] {
        e.set(at(x, 2, 4), vine("grapevine_trellis", "east_west"));
        e.set(at(x, 1, 4), set_num(base("grape_crop"), "age", age));
    }
    let slots = &mut cx.items.slots;
    let mut full = m.clone();
    if let Some(s) = st("signature_cocktail", 1) {
        full.put(SLOTS, &s);
    }
    let bottles = [wine("wine", 5), st("mojito", 1), st("grape_bucket", 1), st("shaker", 1).map(|s| full.write(s)), st("signature_cocktail", 1).map(|s| m.write(s)), st("molotov", 3)];
    slots[..6].clone_from_slice(&bottles);
    cx.items.armor[2] = st("string_lights_red", 1);
}

pub fn register(r: &mut Registrar, open: crate::net::Open) {
    let ask: Arc<Mutex<Option<String>>> = Arc::default();
    let to = ask.clone();
    r.on_client::<UiTest>(Prio::Normal, move |ev| {
        if ev.mod_id == crate::MOD.id {
            *to.lock().unwrap_or_else(PoisonError::into_inner) = Some(ev.what.to_owned());
        }
    });
    r.on::<PlayerTick>(Prio::Late, move |_, ctx| {
        let Some(what) = ask.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
        let open = open.clone();
        ctx.cmd(Cmd::edit(move |cx| {
            stage(cx);
            if what == "text" {
                open.tell(cx.player.pos.floor().as_ivec3() + IVec3::new(-8, 0, 7));
            }
        }));
    });
}
