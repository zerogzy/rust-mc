//! 所有配方摆成一条条能画的样子（尺寸、位置照 JEI 的 VanillaPlugin）。和语言无关，第一次查配方时才建。

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::gui::screen::{self, Tab};
use crate::inventory::{Slot as Cell, Stack};
use sim::rules::{Ids, Recipe, rules};
use world::BlockId;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    In,
    Out,
    /// 只给看（熔炉下面的燃料），不参与查找。
    Show,
}

pub struct Slot {
    pub x: f32,
    pub y: f32,
    pub role: Role,
    /// 大的结果格。
    pub big: bool,
    /// 底图上已经画了格子。
    pub bare: bool,
    /// 能放的东西，一秒换一个。
    pub items: Vec<Stack>,
}

pub enum Part {
    Arrow(f32, f32),
    /// 慢慢填满的箭头（刻）。
    Cook(f32, f32, u32),
    Flame(f32, f32, u32),
    Plus(f32, f32),
    /// 下边居中：几秒。
    Seconds(u32),
    /// 能烧几个。
    Count(f32),
    Chance(u8),
    /// 贴图里的一块 [u, v, w, h]，垫在格子下面。
    Image(&'static str, f32, f32, [f32; 4]),
    /// 会慢慢填满的一块（往右，或者往下），几刻填满。
    Fill(&'static str, f32, f32, [f32; 4], u32, bool),
    /// 炉子里的火：三张轮着换。
    Fire(f32, f32),
    /// 正中在 x：几秒。
    Time(f32, f32, u32),
    /// 小图标。
    Icon(f32, f32, Stack),
}

/// “+” 摆什么。
#[derive(Clone, Copy)]
pub enum Place {
    Recipe(&'static Recipe),
    Fuel(BlockId),
}

pub struct Entry {
    pub slots: Vec<Slot>,
    pub parts: Vec<Part>,
    pub shapeless: bool,
    pub place: Option<Place>,
    /// 同一页里摆法一模一样（每格第一样东西都一样）的第几条：书签名后面加上，免得认错（农夫乐事的牛奶瓶蛋糕和原版蛋糕）。
    pub nth: u8,
}

pub struct Category {
    pub uid: &'static str,
    /// 页签图标；flame = 右下角加一小团火（燃料页）。
    pub icon: Stack,
    pub flame: bool,
    /// 宽 0 = 看文字多长（燃料页）。
    pub w: f32,
    pub h: f32,
    pub stations: Vec<Stack>,
    pub list: Vec<Entry>,
}

impl Category {
    /// 名字在语言文件里的键。
    pub fn key(&self) -> String {
        if self.uid.contains('_') && !self.flame { format!("furniture.jei_category.{}", self.uid) } else { format!("jei.{}", self.uid) }
    }

    /// 能不能收藏（燃料、堆肥没什么好收藏的）。
    pub fn marks(&self) -> bool {
        !self.flame && self.uid != "compost"
    }
}

impl Entry {
    pub fn out(&self) -> Option<Stack> {
        self.slots.iter().find(|s| s.role == Role::Out).and_then(|s| s.items.first().copied())
    }

    pub fn has(&self, id: BlockId, role: Role) -> bool {
        self.slots.iter().any(|s| s.role == role && s.items.iter().any(|i| i.id == id))
    }

    /// 存书签用的名字：每格的第一样东西连起来。
    pub fn key(&self, uid: &str) -> String {
        let l: Vec<String> = self.slots.iter().filter(|s| s.role != Role::Show).map(|s| s.items.first().map_or(String::new(), |i| format!("{}*{}", i.name(), i.count))).collect();
        if self.nth > 0 { format!("{uid}/{}#{}", l.join(","), self.nth) } else { format!("{uid}/{}", l.join(",")) }
    }
}

static TABLE: LazyLock<Vec<Category>> = LazyLock::new(build);

pub fn table() -> &'static [Category] {
    &TABLE
}

pub fn find(key: &str) -> Option<(usize, usize)> {
    let uid = key.split('/').next()?;
    let c = table().iter().position(|c| c.uid == uid)?;
    Some((c, table()[c].list.iter().position(|e| e.key(uid) == key)?))
}

fn slot(x: f32, y: f32, role: Role, items: Vec<Stack>) -> Slot {
    Slot { x, y, role, big: role == Role::Out, bare: false, items }
}

/// 画在底图上的格子（家具模组的各类）。
fn bare(x: f32, y: f32, role: Role, items: Vec<Stack>) -> Slot {
    Slot { x, y, role, big: false, bare: true, items }
}

fn stacks(ids: &[BlockId]) -> Vec<Stack> {
    ids.iter().map(|&i| Stack::new(i, 1)).collect()
}

/// 第 i 个原料放 3×3 的哪一格（CraftingGridHelper.getCraftingIndex）。
fn cell(i: usize, w: usize, h: usize) -> usize {
    match (w, h) {
        (1, 2 | 3) => i * 3 + 1,
        (1, _) => 4,
        (_, 1) => i + 3,
        (2, _) => i / 2 * 3 + i % 2,
        (_, 2) => i + 3,
        _ => i,
    }
}

/// 结果跟着原料变的那些（rules.rs 的 special）：烟花、烟火之星、复制和放大地图。结果直接拿合成规则算。
static SPECIAL: LazyLock<Vec<(Recipe, Vec<Stack>)>> = LazyLock::new(|| {
    let r = rules();
    let dyes = r.tag("dyes").to_vec();
    let one = |n: &str| Stack::named(n, 1).map(|s| vec![s]).unwrap_or_default();
    let dye: Vec<Stack> = stacks(&dyes);
    let craft = |l: &[Vec<Stack>], w: usize| -> Vec<Stack> {
        let n = l.iter().map(Vec::len).max().unwrap_or(0);
        let at = |k: usize| -> Vec<Cell> { l.iter().map(|s| s.get(k % s.len().max(1)).copied()).chain(std::iter::repeat(None)).take(w * w).collect() };
        (0..n).filter_map(|k| r.craft(&at(k), w)).collect()
    };
    let (powder, paper) = (one("gunpowder"), one("paper"));
    let mut all: Vec<(Vec<Vec<Stack>>, usize)> = (1..=3).map(|n| ([vec![paper.clone()], vec![powder.clone(); n]].concat(), 3)).collect();
    let star = craft(&[powder.clone(), dye.clone()], 3);
    all.push((vec![powder.clone(), dye.clone()], 3));
    for n in ["charcoal", "gold_nugget", "feather", "diamond", "glow_ink_sac"] {
        all.push((vec![powder.clone(), dye.clone(), one(n)], 3));
    }
    all.push((vec![star.clone(), dye], 3));
    all.push((vec![paper.clone(), powder, star], 3));
    let map: Vec<Stack> = one("filled_map").into_iter().map(|s| Stack { tag: 1, ..s }).collect();
    all.push((vec![map.clone(), one("map")], 3));
    let mut ring = vec![paper; 9];
    ring[4] = map;
    all.push((ring, 3));
    all.into_iter()
        .filter_map(|(l, w)| {
            let mut out = craft(&l, w);
            if out.first()?.name() == "filled_map" {
                out.iter_mut().for_each(|s| s.tag = 0);
            }
            let ids = |s: &Vec<Stack>| {
                let mut v: Vec<BlockId> = s.iter().map(|s| s.id).collect();
                v.dedup();
                v.into()
            };
            let key: Vec<Ids> = l.iter().map(ids).collect();
            let (w, h) = if key.len() == 9 { (3, 3) } else { (0, 0) };
            Some((Recipe { w, h, key, out: out[0], cook: 0, page: String::new(), group: String::new(), station: None }, out))
        })
        .collect()
});

fn crafting(r: &'static Recipe, out: Vec<Stack>) -> Entry {
    let mut slots: Vec<Slot> = (0..9).map(|i| slot((i % 3 * 18 + 1) as f32, (i / 3 * 18 + 1) as f32, Role::In, vec![])).collect();
    let size = match r.key.len() {
        _ if r.w > 0 => (r.w, r.h),
        5.. => (3, 3),
        2.. => (2, 2),
        _ => (1, 1),
    };
    for (i, k) in r.key.iter().enumerate() {
        if let Some(s) = slots.get_mut(cell(i, size.0, size.1)) {
            s.items = stacks(k);
        }
    }
    slots.push(slot(95.0, 19.0, Role::Out, out));
    // 地图要的是那一张，没法自动摆
    let place = (!r.key.iter().any(|k| k.iter().any(|&i| ["filled_map", "firework_star"].contains(&sim::item::name(i))))).then_some(Place::Recipe(r));
    Entry { slots, parts: vec![Part::Arrow(61.0, 19.0)], shapeless: r.w == 0, nth: 0, place }
}

fn build() -> Vec<Category> {
    let r = rules();
    let all: Vec<BlockId> = Tab::Search.items();
    let named = |l: &[&str]| l.iter().filter_map(|n| Stack::named(n, 1)).collect::<Vec<_>>();
    let mut fuels: Vec<(u16, BlockId)> = all.iter().map(|&i| (r.fuel(i), i)).filter(|f| f.0 > 0).collect();
    fuels.sort_by_key(|f| f.0);
    let any_fuel: Vec<Stack> = fuels.iter().map(|f| Stack::new(f.1, 1)).collect();
    let mut out = Vec::new();
    let mut add = |uid, icon: &str, w: f32, h: f32, stations: &[&str], mut list: Vec<Entry>| {
        let mut seen: HashMap<String, u8> = HashMap::new();
        for e in &mut list {
            let n = seen.entry(e.key(uid)).or_insert(0);
            e.nth = *n;
            *n += 1;
        }
        if let (Some(icon), false) = (Stack::named(icon, 1), list.is_empty()) {
            out.push(Category { uid, icon, flame: uid.ends_with("_fuel"), w, h, stations: named(stations), list });
        }
    };

    let list = r.book.iter().filter(|b| b.cook == 0).map(|b| crafting(b, vec![b.out])).chain(SPECIAL.iter().map(|(b, o)| crafting(b, o.clone()))).collect();
    add("crafting", "crafting_table", 116.0, 54.0, &["crafting_table", "crafter"], list);

    let cut = |&i: &BlockId| {
        r.cut(i).iter().map(move |&o| Entry {
            slots: vec![slot(1.0, 9.0, Role::In, stacks(&[i])), slot(61.0, 9.0, Role::Out, vec![o])],
            parts: vec![Part::Arrow(26.0, 9.0)],
            shapeless: false,
            nth: 0, place: None,
        })
    };
    add("stonecutting", "stonecutter", 82.0, 34.0, &["stonecutter"], all.iter().flat_map(cut).collect());

    let furnaces = [("smelting", "furnace", 116.0), ("smoking", "smoker", 82.0), ("blasting", "blast_furnace", 82.0)];
    for (uid, block, w) in furnaces {
        let list = r.book.iter().filter(|b| b.cook > 0).filter_map(|b| {
            // 模组 jar 的只归写明的那种炉子（mod-recipes-loot design.md D2）
            let time = match b.station {
                Some(s) if s == block => b.cook,
                Some(_) => return None,
                None => r.smelt_in(block, *b.key[0].first()?)?.1,
            };
            let time = time as u32;
            Some(Entry {
                slots: vec![slot(1.0, 1.0, Role::In, stacks(&b.key[0])), slot(1.0, 37.0, Role::Show, any_fuel.clone()), slot(w - 21.0, 19.0, Role::Out, vec![b.out])],
                parts: vec![Part::Cook(if w == 82.0 { 26.0 } else { (w - 24.0) / 2.0 }, 17.0, time), Part::Flame(1.0, 20.0, 300), Part::Seconds(time / 20)],
                shapeless: false,
                nth: 0, place: Some(Place::Recipe(b)),
            })
        });
        add(uid, block, w, 54.0, &[block], list.collect());
    }

    let camp = |&i: &BlockId| {
        let (o, time) = r.campfire_cook(i)?;
        Some(Entry {
            slots: vec![slot(1.0, 1.0, Role::In, stacks(&[i])), slot(61.0, 9.0, Role::Out, vec![o])],
            parts: vec![Part::Cook(26.0, 7.0, time as u32), Part::Flame(1.0, 20.0, 300), Part::Seconds(time as u32 / 20)],
            shapeless: false,
            nth: 0, place: None,
        })
    };
    add("campfire", "campfire", 82.0, 44.0, &["campfire", "soul_campfire"], all.iter().filter_map(camp).collect());

    let compost = |&i: &BlockId| {
        let p = r.compost(i).filter(|&p| p > 0)?;
        Some(Entry { slots: vec![slot(1.0, 1.0, Role::In, stacks(&[i]))], parts: vec![Part::Chance(p)], shapeless: false, nth: 0, place: None })
    };
    add("compost", "composter", 120.0, 18.0, &["composter"], all.iter().filter_map(compost).collect());

    for (uid, block, speed) in [("smelting_fuel", "furnace", 1), ("smoking_fuel", "smoker", 2), ("blasting_fuel", "blast_furnace", 2)] {
        let list = fuels.iter().map(|&(burn, i)| Entry {
            slots: vec![slot(1.0, 17.0, Role::In, stacks(&[i]))],
            parts: vec![Part::Flame(1.0, 0.0, (burn as u32 / speed).max(1)), Part::Count(burn as f32 / 200.0)],
            shapeless: false,
            nth: 0, place: Some(Place::Fuel(i)),
        });
        add(uid, block, 0.0, 34.0, &[block], list.collect());
    }

    // 铁砧：每件会坏的东西，和自己修、和材料修。结果拿铁砧的规则算。
    let mut anvil = Vec::new();
    for &i in &all {
        let s = Stack::new(i, 1);
        let max = s.durability();
        if max == 0 {
            continue;
        }
        let worn = Stack { damage: max / 4 * 3, ..s };
        let old = Stack { damage: max - 1, ..s };
        for (a, b) in [(worn, vec![worn]), (old, stacks(&screen::materials(s.name())))] {
            let Some(o) = b.first().and_then(|&b| screen::forge(Some(a), Some(b), "", "").0) else { continue };
            let mut slots = vec![slot(1.0, 1.0, Role::In, vec![a]), slot(50.0, 1.0, Role::In, b), slot(108.0, 1.0, Role::Out, vec![o])];
            slots[2].big = false;
            anvil.push(Entry { slots, parts: vec![Part::Plus(27.0, 3.0), Part::Arrow(76.0, 1.0)], shapeless: false, nth: 0, place: None });
        }
    }
    add("anvil", "anvil", 125.0, 18.0, &["anvil"], anvil);

    // 武器打印机
    let print = |p: &crate::guns::data::Print| {
        let need = p.need.iter().enumerate().map(|(i, (n, c))| {
            let items = crate::guns::ui::choices(n).into_iter().map(|s| Stack { count: *c as u8, ..s }).collect();
            slot((i % 3 * 18 + 1) as f32, (i / 3 * 18 + 1) as f32, Role::In, items)
        });
        let out = slot(95.0, 10.0, Role::Out, vec![Stack { count: p.count as u8, ..Stack::new(p.id, 1) }]);
        Entry { slots: need.chain([out]).collect(), parts: vec![Part::Arrow(61.0, 10.0)], shapeless: false, nth: 0, place: None }
    };
    // 家具模组：尺寸、位置照它的 JEI 插件，底图用它自己的。
    const A: &str = "furniture/gui/jei";
    const B: &str = "furniture/gui/jei2";
    let plain = |slots, parts| Entry { slots, parts, shapeless: false, nth: 0, place: None };
    let of = |i: BlockId| stacks(&[i]);
    for (uid, way, icon, size, uv, at, bar, bar_uv, secs) in [
        ("freezer_solidifying", "freeze", "light_fridge", [93.0, 36.0], [0.0, 0.0], [[7.0, 10.0], [67.0, 10.0]], [30.0, 9.0], [93.0, 0.0], [42.0, 28.0]),
        ("microwave_heating", "microwave", "light_microwave", [93.0, 36.0], [0.0, 154.0], [[7.0, 10.0], [67.0, 10.0]], [30.0, 9.0], [93.0, 154.0], [42.0, 28.0]),
        ("toaster_heating", "toast", "light_toaster", [105.0, 57.0], [151.0, 0.0], [[18.0, 4.0], [83.0, 19.0]], [52.0, 19.0], [93.0, 0.0], [64.0, 38.0]),
    ] {
        let list = r.bakes(way).into_iter().map(|(i, o, t)| {
            plain(
                vec![bare(at[0][0], at[0][1], Role::In, of(i)), bare(at[1][0], at[1][1], Role::Out, vec![o])],
                vec![Part::Image(A, 0.0, 0.0, [uv[0], uv[1], size[0], size[1]]), Part::Fill(A, bar[0], bar[1], [bar_uv[0], bar_uv[1], 24.0, 17.0], t as u32, false), Part::Time(secs[0], secs[1], t as u32)],
            )
        });
        let dark = icon.replace("light", "dark");
        let (a, b) = if uid == "freezer_solidifying" { ("light_freezer", "dark_freezer") } else { (icon, dark.as_str()) };
        add(uid, icon, size[0], size[1], &[a, b], list.collect());
    }
    let list = r.bakes("oven").into_iter().map(|(i, o, t)| {
        plain(
            vec![bare(58.0, 5.0, Role::In, of(i)), bare(58.0, 41.0, Role::Out, vec![o])],
            vec![Part::Image(B, 0.0, 0.0, [177.0, 0.0, 79.0, 62.0]), Part::Fire(5.0, 10.0), Part::Fill(B, 57.0, 23.0, [160.0, 0.0, 17.0, 16.0], t as u32, true), Part::Time(14.0, 53.0, t as u32)],
        )
    });
    add("oven_baking", "light_stove", 79.0, 62.0, &["light_stove", "dark_stove"], list.collect());
    // 煎锅：自己的，加上营火能烤的；烤架就是营火那些
    let spatula = named(&["spatula"]);
    let fry = r.bakes("fry");
    let camp: Vec<(BlockId, Stack, u16)> = all.iter().filter_map(|&i| r.campfire(i).map(|(o, t)| (i, Stack::new(o, 1), t))).collect();
    let cook = |pan: bool, (i, o, t): (BlockId, Stack, u16), own: bool| {
        let (image, bar, [ix, iy], [ox, oy], [sx, sy], at) = if pan {
            ([0.0, 72.0, 124.0, 82.0], ([71.0, 36.0], [93.0, 0.0, 24.0, 17.0]), [27.0, 6.0], [102.0, 36.0], [74.0, 8.0], [83.0, 55.0])
        } else {
            ([135.0, 57.0, 121.0, 79.0], ([68.0, 31.0], [133.0, 136.0, 24.0, 17.0]), [26.0, 6.0], [99.0, 31.0], [71.0, 3.0], [80.0, 50.0])
        };
        let mut parts = vec![Part::Image(A, 0.0, 0.0, image), Part::Fill(A, bar.0[0], bar.0[1], bar.1, t as u32, false), Part::Time(at[0], at[1], t as u32)];
        if !own && let Some(c) = Stack::named("campfire", 1) {
            parts.push(Part::Icon(ox, 5.0, c));
        }
        plain(vec![bare(ix, iy, Role::In, of(i)), bare(ox, oy, Role::Out, vec![o]), bare(sx, sy, Role::Show, spatula.clone())], parts)
    };
    let list = fry.iter().map(|&f| cook(true, f, true)).chain(camp.iter().filter(|c| fry.iter().all(|f| f.0 != c.0)).map(|&c| cook(true, c, false)));
    add("frying_pan_cooking", "frying_pan", 124.0, 82.0, &["frying_pan"], list.collect());
    add("grill_cooking", "red_grill", 121.0, 79.0, &["red_grill"], camp.iter().map(|&c| cook(false, c, false)).collect());
    let knives = named(&["knife"]);
    let list = r.slices().into_iter().map(|(i, o)| {
        plain(vec![bare(25.0, 6.0, Role::In, of(i)), bare(111.0, 10.0, Role::Out, vec![o]), bare(73.0, 11.0, Role::Show, knives.clone())], vec![Part::Image(A, 0.0, 0.0, [0.0, 36.0, 133.0, 36.0])])
    });
    add("cutting_board_slicing", "knife", 133.0, 36.0, &["oak_cutting_board"], list.collect());
    let list = r.combine.iter().map(|(l, o)| {
        let mut slots: Vec<Slot> = l.iter().enumerate().map(|(i, ids)| bare(25.0, 69.0 - i as f32 * 16.0, Role::In, stacks(ids))).collect();
        slots.push(bare(77.0, 69.0, Role::Out, vec![*o]));
        plain(slots, vec![Part::Image(A, 0.0, 0.0, [157.0, 156.0, 99.0, 100.0])])
    });
    add("cutting_board_combining", "oak_cutting_board", 99.0, 100.0, &["oak_cutting_board"], list.collect());
    let list = r.workbench.iter().map(|b| {
        let n = b.need.len();
        let (w, h) = (n.clamp(1, 3) as f32 * 18.0, n.div_ceil(3).clamp(1, 3) as f32 * 18.0);
        let mut parts = vec![Part::Image(B, 0.0, 0.0, [0.0, 0.0, 118.0, 64.0])];
        let mut slots = Vec::new();
        for (i, (ids, c)) in b.need.iter().enumerate() {
            let (x, y) = (6.0 + (i % 3) as f32 * 18.0 + (54.0 - w) / 2.0, 6.0 + (i / 3) as f32 * 18.0 + (54.0 - h) / 2.0);
            parts.push(Part::Image(B, x - 1.0, y - 1.0, [0.0, 64.0, 18.0, 18.0]));
            slots.push(bare(x, y, Role::In, ids.iter().map(|&i| Stack::new(i, *c)).collect()));
        }
        slots.push(bare(96.0, 24.0, Role::Out, vec![b.out]));
        plain(slots, parts)
    });
    add("workbench_constructing", "workbench", 118.0, 64.0, &["workbench"], list.collect());

    add("printing", "printer", 116.0, 36.0, &["printer"], crate::guns::data::data().prints.iter().map(print).collect());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_recipe_is_listed() {
        let t = table();
        let uids: Vec<_> = t.iter().map(|c| c.uid).collect();
        assert_eq!(uids, ["crafting", "stonecutting", "smelting", "campfire", "compost", "smelting_fuel", "anvil", "freezer_solidifying", "microwave_heating", "toaster_heating", "oven_baking", "frying_pan_cooking", "grill_cooking", "cutting_board_slicing", "cutting_board_combining", "workbench_constructing", "printing"]); // 高炉、烟熏炉游戏里没有
        let id = |n: &str| Stack::named(n, 1).unwrap().id;
        let count = |n: &str, role: Role| t.iter().map(|c| c.list.iter().filter(|e| e.has(id(n), role)).count()).sum::<usize>();
        assert!(count("stick", Role::Out) >= 2 && count("oak_planks", Role::In) > 20 && count("glass", Role::Out) == 1);
        assert!(count("firework_star", Role::Out) >= 7 && count("firework_rocket", Role::Out) >= 4 && count("filled_map", Role::Out) == 2);
        // 书签的名字不能重
        for c in t.iter().filter(|c| c.marks()) {
            let mut seen = std::collections::HashSet::new();
            for e in &c.list {
                assert!(seen.insert(e.key(c.uid)), "重复：{}", e.key(c.uid));
            }
        }
        // 摆法和合成规则对得上：照格子摆一遍，合出来的就是写的那样
        for e in &t[0].list {
            let grid: Vec<Cell> = e.slots[..9].iter().map(|s| s.items.first().copied()).collect();
            if grid.iter().flatten().any(|s| ["filled_map", "firework_star"].contains(&s.name())) {
                continue; // 要看里面装的是什么
            }
            let got = rules().craft(&grid, 3).unwrap_or_else(|| panic!("合不出来：{}", e.key("crafting")));
            let want = e.out().unwrap();
            assert_eq!((got.id, got.count), (want.id, want.count), "{}", e.key("crafting"));
        }
    }
}
