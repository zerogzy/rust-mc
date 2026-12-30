//! 截图自测 `--ui-test kaleidoscope_cookery:<什么>`：`scene` 是一屋子厨具（炉灶上的锅、蒸笼、石磨在前，桌椅、架子在后）；
//! `dishes=<从第几样>` 摆 24 样菜；`wear` 是草帽和一身农夫装，从背后看。
//! 只有单人时走得通：客户端记下来，服务端摆。客户端自己那份世界也走每刻事件，头一次可能被它拿去，所以接连摆几刻。
//! 森罗烧烤的截图也走这里的 [`register`]。

use modapi::building::sim::Aabb;
use modapi::building::sim::place::{Edits, Use};
use modapi::client::event::{ClientEvents, UiTest};
use modapi::{AIR, BlockId, Cmd, DVec3, EditCx, IVec3, PlayerTick, Prio, Registrar, Slot, Stack, reg};
use std::sync::{Arc, Mutex, PoisonError};

use crate::blocks::K;
use crate::hand::*;
use crate::recipes;
use crate::stove::pot_result;
use crate::table::{NS, TABLE, st};
use crate::{recipe_item, table};

const TIMES: u32 = 20;

struct Ask {
    what: String,
    left: u32,
    /// 头一次站的那格。
    from: Option<IVec3>,
}

/// 登记一个模组的截图场景：`stage(什么, 改世界, 原点)` 摆好，接连叫几次；返回人站哪（相对原点）、低头几度，None 是站着不动。
pub fn register(r: &mut Registrar, id: &'static str, stage: fn(&str, &mut EditCx, IVec3) -> Option<(DVec3, f32)>) {
    let ask: Arc<Mutex<Option<Ask>>> = Arc::default();
    let to = ask.clone();
    r.on_client::<UiTest>(Prio::Normal, move |ev| {
        if ev.mod_id == id {
            *to.lock().unwrap_or_else(PoisonError::into_inner) = Some(Ask { what: ev.what.to_owned(), left: TIMES, from: None });
        }
    });
    r.on::<PlayerTick>(Prio::Late, move |ev, ctx| {
        let mut slot = ask.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(a) = &mut *slot else { return };
        let o = *a.from.get_or_insert(ev.actor.player.pos.floor().as_ivec3());
        let (what, first) = (a.what.clone(), a.left > TIMES - 4);
        a.left -= 1;
        if a.left == 0 {
            *slot = None;
        }
        ctx.cmd(Cmd::edit(move |cx| {
            if first {
                clear(cx.edits, o);
            }
            if let Some((at, pitch)) = stage(&what, cx, o) {
                // 脚下垫一块玻璃，不掉下去
                let pos = o.as_dvec3() + at;
                cx.edits.set((pos - DVec3::Y * 0.5).floor().as_ivec3(), base_vanilla("glass"));
                cx.cmds.push(Cmd::Teleport { pos, rot: Some([0.0, pitch]) });
            }
        }));
    });
}

/// 把前面这一片铲平铺上石头。
fn clear(e: &mut Edits, o: IVec3) {
    let floor = base_vanilla("smooth_stone");
    for (x, z) in (-10..11).flat_map(|x| (-5..18).map(move |z| (x, z))) {
        e.set(o + IVec3::new(x, -1, z), floor);
        for y in 0..9 {
            e.set(o + IVec3::new(x, y, z), AIR);
        }
    }
}

/// 干的、朝着镜头的。
pub fn own(id: BlockId) -> BlockId {
    let id = if reg().get(id, "facing").is_some() { with(id, "facing", "north") } else { id };
    if reg().get(id, "waterlogged").is_some() { withb(id, "waterlogged", false) } else { id }
}

/// 照玩家的做法放（几格的一起出现）。
fn place(e: &mut Edits, name: &str, p: IVec3) {
    if e.get(p) != AIR {
        return;
    }
    let far = Aabb::at_feet(DVec3::new(0.0, 200.0, 0.0), 0.6, 1.8);
    let u = Use { pos: p - IVec3::Y, face: 2, point: DVec3::new(p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5), inside: false, yaw: 0.0, pitch: 30.0, shift: false };
    if let Some(s) = st(name, 1) {
        e.place(s.id, u, &far);
    }
}

fn any(name: &str, n: u8) -> Slot {
    st(name, n).or_else(|| Stack::named(name, n))
}

fn kitchen(e: &mut Edits, o: IVec3) {
    let at = |x: i32, y: i32, z: i32| o + IVec3::new(x, y, z);
    let b = |n: &str| own(table::base(n));
    let stove = |e: &mut Edits, x: i32, lit: bool| e.set(at(x, 0, 3), withb(b("stove"), "lit", lit));
    // 前排：下了料的炒锅、炒好的、放了汤底和料的汤锅、盖着的、蒸笼两层
    for x in [-5, -3, -1, 1, 3] {
        stove(e, x, x != 1);
    }
    let oiled = withb(withb(b("pot"), "has_oil", true), "show_oil", true);
    e.set(at(-5, 1, 3), oiled);
    let p = e.entity(at(-5, 1, 3));
    p.items[..4].clone_from_slice(&[any("beef", 1), any("tomato", 1), any("red_chili", 1), any("egg", 1)]);
    p.data = [0, 1000, 0, 1];
    e.set(at(-3, 1, 3), oiled);
    let beef: Vec<BlockId> = ["beef"; 3].iter().filter_map(|n| Stack::named(n, 1)).map(|s| s.id).collect();
    let p = e.entity(at(-3, 1, 3));
    p.items[9] = Some(pot_result(&beef).0);
    p.data = [2, 700, 0, 1];
    e.set(at(-1, 1, 3), b("stockpot"));
    let p = e.entity(at(-1, 1, 3));
    p.items[..3].clone_from_slice(&[any("potato", 1), any("carrot", 1), any("beef", 1)]);
    p.data = [1, 0, 0, 0];
    e.set(at(1, 1, 3), withb(b("stockpot"), "has_lid", true));
    e.entity(at(1, 1, 3)).items[10] = st("stockpot_lid", 1);
    e.set(at(3, 1, 3), withb(withb(b("steamer"), "half", false), "has_base", true));
    e.entity(at(3, 1, 3)).items[..6].fill(st("mantou", 1));
    e.set(at(3, 2, 3), b("steamer"));
    e.entity(at(3, 2, 3)).items[..4].fill(st("baozi", 1));
    e.set(at(5, 0, 3), withb(set_num(b("enamel_basin"), "oil_count", 20), "has_lid", false));
    e.set(at(6, 0, 3), withb(b("oil_pot"), "has_oil", true));
    e.entity(at(6, 0, 3)).data[0] = 100;
    place(e, "millstone", at(-8, 0, 4));
    e.entity(at(-8, 0, 4)).items[0] = any("wheat", 6);
    // 第二排：桌椅、砧板、竹筛、果篮、茶壶
    for (x, n) in [(-6, "table_oak"), (-5, "table_oak"), (-4, "chair_oak"), (-3, "cook_stool_oak"), (-2, "long_bench"), (-1, "long_bench")] {
        place(e, n, at(x, 0, 7));
    }
    let t = at(-6, 0, 7);
    let id = withb(e.get(t), "has_carpet", true);
    e.set(t, id);
    e.entity(t).items[..5].clone_from_slice(&[any("bread", 1), any("tomato", 1), any("carrot", 1), any("pumpkin", 1), any("light_blue_carpet", 1)]);
    e.set(at(1, 0, 7), b("chopping_board"));
    let cod = Stack::named("cooked_cod", 1).filter(|s| recipes::board(s.id).is_some()).or(st("raw_dough", 1));
    if let Some(s) = cod {
        e.entity(at(1, 0, 7)).items[0] = Some(s.clone());
        e.entity(at(1, 0, 7)).data[0] = 2;
        data::<Home>(e, at(1, 0, 7)).recipe = recipes::board(s.id).unwrap_or(0);
    }
    e.set(at(3, 0, 7), b("bamboo_tray"));
    e.entity(at(3, 0, 7)).items[..4].clone_from_slice(&[any("fresh_tea_leaves", 1), any("kelp", 20), any("rice", 64), any("dried_kelp", 3)]);
    e.set(at(5, 0, 7), b("fruit_basket"));
    e.entity(at(5, 0, 7)).items[..6].clone_from_slice(&["apple", "carrot", "golden_apple", "potato", "beetroot", "melon_slice"].map(|n| any(n, 1)));
    e.set(at(7, 0, 7), b("teapot"));
    // 后排：墙上的厨具架、菜谱、茶旗，烤肉架，垃圾桶，挂着的辣椒和蘑菇
    for x in -9..=9 {
        for y in 0..5 {
            e.set(at(x, y, 12), base_vanilla("oak_planks"));
        }
    }
    e.set(at(-7, 1, 11), b("kitchenware_racks"));
    e.entity(at(-7, 1, 11)).items[..2].clone_from_slice(&[any("iron_sword", 1), any("iron_kitchen_knife", 1)]);
    let card = st("recipe_item", 1).map(|s| recipe_item::written(s, false, pot_result(&beef).0, vec![Stack { count: 1, ..Stack::new(beef[0], 1) }; 3]));
    e.set(at(-5, 1, 11), with(b("recipe_block"), "face", "wall"));
    e.entity(at(-5, 1, 11)).items[0] = card;
    e.set(at(-3, 2, 11), with(b("tea_banner"), "face", "wall"));
    e.entity(at(-3, 2, 11)).data[..2].copy_from_slice(&[6, 3]);
    place(e, "shawarma_spit", at(0, 0, 11));
    let spit = e.entity(at(0, 0, 11));
    spit.items[..2].clone_from_slice(&[any("beef", 8), any("cooked_beef", 8)]);
    e.set(at(2, 0, 11), b("trash_can"));
    e.entity(at(2, 0, 11)).items[..2].clone_from_slice(&[any("rotten_flesh", 3), any("dirt", 5)]);
    for (x, n) in [(4, "chili_ristra"), (6, "strung_mushrooms"), (8, "red_lantern")] {
        e.set(at(x, 4, 11), base_vanilla("oak_planks"));
        e.set(at(x, 3, 11), b(n));
    }
    place(e, "eight_immortals_table", at(6, 0, 10));
}

fn stage(what: &str, cx: &mut EditCx, o: IVec3) -> Option<(DVec3, f32)> {
    let e = &mut *cx.edits;
    if what == "wear" {
        for (i, n) in ["farmer_boots", "farmer_leggings", "farmer_chest_plate", "straw_hat_flower"].into_iter().enumerate() {
            cx.items.armor[i] = st(n, 1);
        }
        return None;
    }
    if let Some(from) = what.strip_prefix("dishes=") {
        let from: usize = from.parse().unwrap_or(0);
        let all = TABLE.blocks.iter().filter_map(|b| reg().default_of(&format!("{NS}{}", b.name))).filter(|&id| matches!(crate::blocks::kind(id), K::Bite | K::Plate | K::Stack | K::Cup | K::Teacup | K::MilkTea));
        for (k, id) in all.skip(from).take(24).enumerate() {
            e.set(o + IVec3::new(5 - k as i32 % 6 * 2, 0, 2 + k as i32 / 6 * 2), own(id));
        }
        return Some((DVec3::new(0.5, 4.0, -1.5), 40.0));
    }
    kitchen(e, o);
    if what == "back" { Some((DVec3::new(0.5, 2.0, 4.5), 12.0)) } else { Some((DVec3::new(0.5, 4.0, -2.5), 28.0)) }
}

pub fn views(r: &mut Registrar) {
    register(r, crate::MOD.id, stage);
}
