//! 截图自测 `--ui-test refurbished_furniture:<什么>`：面前摆两排家具，接上电。
//!
//! `scene` 只摆着，`wires` 拿着扳手，`use=<方块名>` 走到这件跟前按右键（开界面、坐下），`computer=<第几个程序>`、`mat`、`mailbox`
//! 直接打开那一页。

use modapi::{Cmd, DVec3, EditCx, IVec3, Payload, Stack, reg};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::home::*;
use crate::net::{Page, Tell};
use crate::table::MATS;
use crate::{bench, power, water};

/// 这个进程是带着 `--ui-test` 开的：服务端只认自己这边的截图自测，不听别的客户端说摆就摆。
pub static ON: AtomicBool = AtomicBool::new(false);

const NEAR: [&str; 19] = [
    "oak_chair", "yellow_sofa", "red_stool", "oak_drawer", "birch_storage_cabinet", "oak_crate", "oak_storage_jar", "workbench", "oak_mail_box", "post_box", "red_trampoline",
    "azalea_hedge", "oak_lattice_fence", "door_mat", "stone_stepping_stones", "light_electricity_generator", "recycle_bin", "red_grill", "blue_cooler",
];
const FAR: [&str; 13] = [
    "oak_table", "oak_desk", "oak_kitchen_drawer", "oak_kitchen_cabinetry", "oak_kitchen_sink", "light_stove", "light_freezer", "white_kitchen_storage_cabinet",
    "cherry_kitchen_cabinetry", "spruce_kitchen_cabinetry", "oak_toilet", "oak_basin", "dark_oak_drawer",
];
const ON_TOP: [(i32, &str); 9] = [
    (-8, "plate"), (-7, "computer"), (-6, "light_microwave"), (-5, "light_toaster"), (-3, "frying_pan"), (-2, "light_fridge"), (0, "oak_cutting_board"), (4, "television"),
    (1, "white_lamp"),
];
/// 从发电机开始一个接一个连。
const CHAIN: [&str; 12] = [
    "recycle_bin", "workbench", "light_stove", "light_freezer", "light_microwave", "light_toaster", "computer", "television", "oak_dark_ceiling_fan", "light_ceiling_light",
    "dark_lightswitch", "doorbell",
];

/// 东西的名字：有这个家具就是它，没有就是原版的。
fn st(n: &str, k: u8) -> Option<Stack> {
    Stack::named(&format!("{NS}{n}"), k).or_else(|| Stack::named(n, k))
}

/// 手里拿快捷栏第几格的：`wires` 拿扳手。
pub fn slot(what: &str) -> usize {
    if what == "wires" { 0 } else { 8 }
}

pub fn stage(what: &str, cx: &mut EditCx, tell: &Payload<Tell>) {
    if !ON.load(Relaxed) {
        return;
    }
    let o = cx.player.pos.floor().as_ivec3();
    let mut at: HashMap<&'static str, IVec3> = HashMap::new();
    let mut put = |cx: &mut EditCx, x: i32, y: i32, z: i32, n: &'static str, props: &[(&str, &str)]| {
        let p = o + IVec3::new(x, y, z);
        let id = props.iter().fold(reg().with(own(n), "facing", "south"), |id, (k, v)| reg().with(id, k, v));
        cx.edits.set(p, id);
        at.insert(n, p);
    };
    // 铲平铺上石头，天然地形和树不挡着
    let floor = reg().default_of("smooth_stone").unwrap_or(modapi::AIR);
    for (x, z) in (-10..11).flat_map(|x| (1..14).map(move |z| (x, z))) {
        cx.edits.set(o + IVec3::new(x, -1, z), floor);
        for y in 0..7 {
            cx.edits.set(o + IVec3::new(x, y, z), modapi::AIR);
        }
    }
    let wall = reg().default_of("white_concrete").unwrap_or(modapi::AIR);
    for (x, y) in (-10..11).flat_map(|x| (0..4).map(move |y| (x, y))) {
        cx.edits.set(o + IVec3::new(x, y, 13), wall);
    }
    for (i, n) in NEAR.into_iter().enumerate() {
        put(cx, i as i32 - 9, 0, 5, n, &[]);
    }
    for (i, n) in FAR.into_iter().enumerate() {
        put(cx, i as i32 - 8, 0, 9, n, &[]);
    }
    for (x, n) in ON_TOP {
        put(cx, x, 1, 9, n, &[]);
    }
    put(cx, -3, 3, 9, "light_range_hood", &[]);
    put(cx, 6, 1, 12, "dark_lightswitch", &[("face", "wall"), ("facing", "north")]);
    put(cx, 7, 1, 12, "doorbell", &[("facing", "north")]);
    put(cx, 2, 4, 8, "oak_dark_ceiling_fan", &[("facing", "down")]);
    put(cx, -6, 4, 8, "light_ceiling_light", &[("face", "ceiling")]);
    put(cx, 7, 0, 9, "oak_bath", &[("type", "bottom")]);
    put(cx, 7, 0, 10, "oak_bath", &[("type", "head")]);
    let mut fill = |n: &str, l: &[(usize, Option<Stack>)]| {
        let b = cx.edits.entity(at[n]);
        l.iter().for_each(|(i, s)| b.items[*i] = s.clone());
    };
    fill("light_electricity_generator", &[(0, st("coal", 20))]);
    fill("light_stove", &[(0, st("beef", 5)), (1, st("raw_vegetable_pizza", 2)), (3, st("cooked_beef", 2))]);
    fill("light_freezer", &[(0, st("water_bucket", 1))]);
    fill("light_microwave", &[(0, st("potato", 4))]);
    fill("recycle_bin", &[(0, st("cobblestone", 40))]);
    fill("workbench", &[(0, st("oak_planks", 64)), (1, st("stick", 30)), (2, st("iron_ingot", 9))]);
    fill("post_box", &[(0, st("apple", 3))]);
    fill("plate", &[(0, st("cooked_beef", 1))]);
    fill("frying_pan", &[(0, st("beef", 1))]);
    fill("oak_cutting_board", &[(0, st("bread_slice", 1)), (1, st("cheese", 1)), (2, st("bread_slice", 1))]);
    fill("red_grill", &[(0, st("charcoal", 1)), (9, st("beef", 1)), (10, st("porkchop", 1)), (12, st("chicken", 1))]);
    fill("light_toaster", &[(0, st("bread_slice", 1))]);
    fill("oak_storage_jar", &[(0, st("cookie", 1)), (1, st("cookie", 1)), (2, st("cookie", 1)), (3, st("cookie", 1))]);
    let e = &mut *cx.edits;
    e.home(at["door_mat"]).image.clone_from(&MATS[1]);
    e.home(at["television"]).channel = 9;
    e.home(at["oak_mail_box"]).name = "我家".into();
    for n in ["oak_kitchen_sink", "oak_bath", "oak_basin"] {
        let h = e.home(at[n]);
        (h.fluid, h.amount) = (water::WATER, 1000);
    }
    let mut last = at["light_electricity_generator"];
    for n in CHAIN {
        power::wire_up(e, last, at[n], true);
        last = at[n];
    }
    for n in ["light_electricity_generator", "light_stove", "light_freezer", "light_microwave", "recycle_bin"] {
        power::toggle(e, at[n]);
    }
    e.home(at["workbench"]).recipe = 1;
    let hand = [
        st("wrench", 1), st("spatula", 1), st("knife", 1), bench::mat(&MATS[2]), st("television_remote", 1), st("light_stove", 1), st("oak_chair", 1), st("cheese_sandwich", 3),
        st("raw_meatlovers_pizza", 1),
    ];
    cx.items.slots[..9].clone_from_slice(&hand);
    cx.items.selected = slot(what);
    let page = match what.split('=').next().unwrap_or_default() {
        "computer" => Some((Page::Computer, at["computer"])),
        "mat" => Some((Page::Mat, at["door_mat"])),
        "mailbox" => Some((Page::Mailbox, at["oak_mail_box"])),
        _ => None,
    };
    if let Some((page, p)) = page {
        // 电脑要站在跟前
        cx.cmds.push(Cmd::Teleport { pos: p.as_dvec3() + DVec3::new(0.5, (o.y - p.y) as f64, -2.0), rot: Some([0.0, 10.0]) });
        tell.reply(Tell::Open { page, pos: p.to_array() });
    }
    if let Some(&p) = what.strip_prefix("use=").and_then(|n| at.get(n)) {
        // 站在两格外，低头看着它的中间
        let dy = p.y as f64 + 0.5 - (o.y as f64 + 1.62);
        cx.cmds.push(Cmd::Teleport { pos: DVec3::new(p.x as f64 + 0.5, o.y as f64, p.z as f64 - 1.5), rot: Some([0.0, (-dy).atan2(2.0).to_degrees() as f32]) });
    }
}
