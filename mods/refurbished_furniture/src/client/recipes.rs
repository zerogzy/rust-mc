//! 配方页（照它自己的 JEI 插件：尺寸、位置、底图）。

use modapi::client::recipe_view::{Category, Entry, Part, RecipeSlot, Role};
use modapi::{BlockId, Stack, reg, rules};

use crate::home::NS;
use crate::table::recipes;

/// 有几页。
pub const PAGES: usize = 9;

fn stacks(ids: &[BlockId]) -> Vec<Stack> {
    ids.iter().map(|&i| Stack::new(i, 1)).collect()
}

/// 全部几页，次序不变。
pub fn all() -> Vec<Category> {
    const A: &str = "refurbished_furniture:textures/gui/jei.png";
    const B: &str = "refurbished_furniture:textures/gui/jei2.png";
    let r = recipes();
    let own = |n: &str| Stack::named(&format!("{NS}{n}"), 1);
    let named = |l: &[&str]| l.iter().filter_map(|n| own(n)).collect::<Vec<_>>();
    // 画在底图上的格子
    let bare = |x: f32, y: f32, role: Role, items: Vec<Stack>| RecipeSlot { x, y, role, big: false, bare: true, items: items.into() };
    let plain = |slots, parts| Entry { slots, parts, shapeless: false, nth: 0, place: None };
    let mut out = Vec::new();
    let mut add = |uid: &'static str, icon: &str, w: f32, h: f32, stations: &[&str], list: Vec<Entry>| {
        if let Some(icon) = own(icon) {
            let title = format!("jei_category.refurbished_furniture.{uid}");
            out.push(Category { uid, title, icon, flame: false, w, h, stations: named(stations), list });
        }
    };
    for (uid, way, icon, size, uv, at, bar, bar_uv, secs) in [
        ("freezer_solidifying", &r.freeze, "light_fridge", [93.0, 36.0], [0.0, 0.0], [[7.0, 10.0], [67.0, 10.0]], [30.0, 9.0], [93.0, 0.0], [42.0, 28.0]),
        ("microwave_heating", &r.microwave, "light_microwave", [93.0, 36.0], [0.0, 154.0], [[7.0, 10.0], [67.0, 10.0]], [30.0, 9.0], [93.0, 154.0], [42.0, 28.0]),
        ("toaster_heating", &r.toast, "light_toaster", [105.0, 57.0], [151.0, 0.0], [[18.0, 4.0], [83.0, 19.0]], [52.0, 19.0], [93.0, 0.0], [64.0, 38.0]),
    ] {
        let list = way.iter().map(|(i, o, t)| {
            plain(
                vec![bare(at[0][0], at[0][1], Role::In, stacks(i)), bare(at[1][0], at[1][1], Role::Out, vec![o.clone()])],
                vec![Part::Image(A, 0.0, 0.0, [uv[0], uv[1], size[0], size[1]]), Part::Fill(A, bar[0], bar[1], [bar_uv[0], bar_uv[1], 24.0, 17.0], *t as u32, false), Part::Time(secs[0], secs[1], *t as u32)],
            )
        });
        let dark = icon.replace("light", "dark");
        let (a, b) = if uid == "freezer_solidifying" { ("light_freezer", "dark_freezer") } else { (icon, dark.as_str()) };
        add(uid, icon, size[0], size[1], &[a, b], list.collect());
    }
    let list = r.oven.iter().map(|(i, o, t)| {
        plain(
            vec![bare(58.0, 5.0, Role::In, stacks(i)), bare(58.0, 41.0, Role::Out, vec![o.clone()])],
            vec![
                Part::Image(B, 0.0, 0.0, [177.0, 0.0, 79.0, 62.0]),
                Part::Frames(B, 5.0, 10.0, [120.0, 0.0, 40.0, 40.0], 3, 2),
                Part::Fill(B, 57.0, 23.0, [160.0, 0.0, 17.0, 16.0], *t as u32, true),
                Part::Time(14.0, 53.0, *t as u32),
            ],
        )
    });
    add("oven_baking", "light_stove", 79.0, 62.0, &["light_stove", "dark_stove"], list.collect());
    // 煎锅：自己的，加上营火能烤的；烤架就是营火那些
    let spatula = named(&["spatula"]);
    let fry: Vec<_> = r.fry.iter().map(|(i, o, t)| (stacks(i), o.clone(), *t)).collect();
    let camp: Vec<(Vec<Stack>, Stack, u16)> = reg().items.iter().filter_map(|i| rules().campfire(i.id).map(|(o, t)| (stacks(&[i.id]), Stack::new(o, 1), t))).collect();
    let cook = |pan: bool, (i, o, t): &(Vec<Stack>, Stack, u16), own: bool| {
        let (image, bar, [ix, iy], [ox, oy], [sx, sy], at) = if pan {
            ([0.0, 72.0, 124.0, 82.0], ([71.0, 36.0], [93.0, 0.0, 24.0, 17.0]), [27.0, 6.0], [102.0, 36.0], [74.0, 8.0], [83.0, 55.0])
        } else {
            ([135.0, 57.0, 121.0, 79.0], ([68.0, 31.0], [133.0, 136.0, 24.0, 17.0]), [26.0, 6.0], [99.0, 31.0], [71.0, 3.0], [80.0, 50.0])
        };
        let mut parts = vec![Part::Image(A, 0.0, 0.0, image), Part::Fill(A, bar.0[0], bar.0[1], bar.1, *t as u32, false), Part::Time(at[0], at[1], *t as u32)];
        if !own && let Some(c) = Stack::named("campfire", 1) {
            parts.push(Part::Icon(ox, 5.0, c));
        }
        plain(vec![bare(ix, iy, Role::In, i.clone()), bare(ox, oy, Role::Out, vec![o.clone()]), bare(sx, sy, Role::Show, spatula.clone())], parts)
    };
    let list = fry.iter().map(|f| cook(true, f, true)).chain(camp.iter().filter(|c| fry.iter().all(|f| !f.0.contains(&c.0[0]))).map(|c| cook(true, c, false)));
    add("frying_pan_cooking", "frying_pan", 124.0, 82.0, &["frying_pan"], list.collect());
    add("grill_cooking", "red_grill", 121.0, 79.0, &["red_grill"], camp.iter().map(|c| cook(false, c, false)).collect());
    let knives = named(&["knife"]);
    let list = r.slice.iter().map(|(i, o)| {
        plain(vec![bare(25.0, 6.0, Role::In, stacks(i)), bare(111.0, 10.0, Role::Out, vec![o.clone()]), bare(73.0, 11.0, Role::Show, knives.clone())], vec![Part::Image(A, 0.0, 0.0, [0.0, 36.0, 133.0, 36.0])])
    });
    add("cutting_board_slicing", "knife", 133.0, 36.0, &["oak_cutting_board"], list.collect());
    let list = r.combine.iter().map(|(l, o)| {
        let mut slots: Vec<RecipeSlot> = l.iter().enumerate().map(|(i, ids)| bare(25.0, 69.0 - i as f32 * 16.0, Role::In, stacks(ids))).collect();
        slots.push(bare(77.0, 69.0, Role::Out, vec![o.clone()]));
        plain(slots, vec![Part::Image(A, 0.0, 0.0, [157.0, 156.0, 99.0, 100.0])])
    });
    add("cutting_board_combining", "oak_cutting_board", 99.0, 100.0, &["oak_cutting_board"], list.collect());
    let list = r.bench.iter().map(|b| {
        let n = b.need.len();
        let (w, h) = (n.clamp(1, 3) as f32 * 18.0, n.div_ceil(3).clamp(1, 3) as f32 * 18.0);
        let mut parts = vec![Part::Image(B, 0.0, 0.0, [0.0, 0.0, 118.0, 64.0])];
        let mut slots = Vec::new();
        for (i, (ids, c)) in b.need.iter().enumerate() {
            let (x, y) = (6.0 + (i % 3) as f32 * 18.0 + (54.0 - w) / 2.0, 6.0 + (i / 3) as f32 * 18.0 + (54.0 - h) / 2.0);
            parts.push(Part::Image(B, x - 1.0, y - 1.0, [0.0, 64.0, 18.0, 18.0]));
            slots.push(bare(x, y, Role::In, ids.iter().map(|&i| Stack::new(i, *c as u8)).collect()));
        }
        slots.push(bare(96.0, 24.0, Role::Out, vec![b.out.clone()]));
        plain(slots, parts)
    });
    add("workbench_constructing", "workbench", 118.0, 64.0, &["workbench"], list.collect());
    out
}
