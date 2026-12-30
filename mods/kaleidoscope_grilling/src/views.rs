//! 截图自测 `--ui-test kaleidoscope_grilling:<什么>`：`scene` 是烤架、调料、榨油机、大缸、盘子、串谱、厨具架一排，后面花椒树；
//! `rack` 站到厨具架跟前，手上几样带数据的东西。摆法走厨房的 `views`。

use kaleidoscope_cookery::hand::*;
use kaleidoscope_cookery::stove::oil_pot;
use kaleidoscope_cookery::views::own;
use modapi::{BlockId, DVec3, EditCx, IVec3, Registrar, Slot, Stack, reg};

use crate::grill::Grill;
use crate::rec::{Rec, put};
use crate::skewer::make;
use crate::table::base;
use crate::{book, crops, plate};

/// 一瓶调料，放了前 `n` 样。
fn spice(name: &str, n: usize, look: u8, uses: u8) -> Slot {
    let all = ["kaleidoscope_grilling:green_chili_powder", "kaleidoscope_grilling:sichuan_pepper", "kaleidoscope_grilling:onion_powder", "redstone", "gunpowder"];
    Some(put(make(name, 1), &Rec { season: all[..n].iter().map(|s| s.to_string()).collect(), look, uses, ..Rec::default() }))
}

fn pot(n: u16, ty: u8) -> Slot {
    Stack::named("kaleidoscope_cookery:oil_pot", 1).map(|s| oil_pot(s, n, ty))
}

fn stage(what: &str, cx: &mut EditCx, o: IVec3) -> Option<(DVec3, f32)> {
    let at = |x: i32, y: i32, z: i32| o + IVec3::new(x, y, z);
    let b = |n: &str| own(base(n));
    let beef = make("raw_beef_skewer", 1);
    let e = &mut *cx.edits;
    let g = at(-6, 0, 4);
    e.set(g, withb(b("grill"), "lit", true));
    e.entity(g).items[..3].fill(Some(beef.clone()));
    e.entity(g).data[0] = Grill { phase: 1, seasoned: false, flips: 2 }.bits();
    let p = at(-4, 0, 4);
    e.set(p, set_num(b("seasoning_bottle"), "count", 3));
    e.entity(p).items[..3].clone_from_slice(&[spice("empty_seasoning_bottle", 2, 0, 0), spice("pending_seasoning", 4, 0, 0), spice("special_seasoning", 5, 3, 6)]);
    let p = at(-2, 0, 4);
    e.set(p, set_num(set_num(b("oil_press"), "cake_count", 4), "press_stage", 2));
    e.entity(p).data = [4, 6, 0, 0];
    e.set(at(0, 0, 4), b("big_vat"));
    e.entity(at(0, 0, 4)).data = [6000, 2, 0, 0];
    e.set(at(2, 0, 4), b("skewer_plate"));
    e.entity(at(2, 0, 4)).items[..3].clone_from_slice(&["grilled_beef_skewer", "grilled_lamb_skewer", "grilled_mushroom_skewer"].map(|n| Some(make(n, 1))));
    // 墙上的串谱、厨具架
    for x in 4..=8 {
        for y in 0..3 {
            e.set(at(x, y, 5), base_vanilla("stone"));
        }
    }
    e.set(at(5, 1, 4), b("skewer_recipe"));
    e.entity(at(5, 1, 4)).items[0] = Some(book::written(&beef));
    let k = at(7, 1, 4);
    e.set(k, set_num(b("advanced_rack"), "spice_level", 3));
    let items = &mut e.entity(k).items;
    items.resize(18, None);
    let named = |n: &str| Stack::named(n, 1);
    items[..8].clone_from_slice(&[pot(40, 1), Stack::named("kaleidoscope_grilling:empty_seasoning_bottle", 2), spice("special_seasoning", 4, 2, 3), None, None, named("kaleidoscope_cookery:iron_kitchen_knife"), named("kaleidoscope_cookery:kitchen_shovel"), named("flint_and_steel")]);
    items[9 + 3] = Some(make("pending_seasoning", 1));
    // 花椒树、树苗、红绿折耳根、熟了的三种作物
    let grass: BlockId = base_vanilla("grass_block");
    for (x, z) in (-9..5).flat_map(|x| (8..15).map(move |z| (x, z))) {
        e.set(at(x, -1, z), grass);
    }
    if reg().block(e.get(at(-6, 0, 11))).name != "kaleidoscope_grilling:pepper_log" {
        crops::pepper_tree(e, at(-6, 0, 11));
    }
    e.set(at(-3, 0, 9), base("pepper_sapling"));
    for (i, id) in [base("houttuynia_crop"), withb(base("houttuynia_crop"), "red_variant", true), base("canola_crop"), base("onion_crop"), base("sweet_potato_crop")].into_iter().enumerate() {
        let x = i as i32 - 1;
        e.set(at(x, -1, 9), base_vanilla("farmland"));
        e.set(at(x, 0, 9), set_num(id, "age", max_num(id, "age")));
    }
    let hand = [spice("special_seasoning", 5, 5, 10), spice("pending_seasoning", 3, 0, 0), Some(plate::packed_with(make("skewer_plate", 1), &[make("grilled_beef_skewer", 1), make("grilled_fish_skewer", 1)])), pot(40, 1), Some(book::written(&beef)), Some(beef)];
    cx.items.slots[..6].clone_from_slice(&hand);
    Some(if what == "rack" { (DVec3::new(6.5, 1.0, 1.5), 5.0) } else { (DVec3::new(0.5, 4.0, -1.5), 30.0) })
}

pub fn register(r: &mut Registrar) {
    kaleidoscope_cookery::views::register(r, crate::MOD.id, stage);
}
