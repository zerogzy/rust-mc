//! 所有配方摆成一条条能画的样子（尺寸、位置照 JEI 的 VanillaPlugin）。和语言无关，首次排版和换表时构建。

use modapi::client::overlay::RecipeSource;
use modapi::client::recipe_view::{Category, Entry, Part, Place, RecipeSlot, Role};
use modapi::{BlockId, BookRecipe, Stack, WorldRules, rules};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

static TABLE: OnceLock<Vec<Category>> = OnceLock::new();

/// 默认规则的全部分类；还没 [`init`] 时是空的。
pub fn table() -> &'static [Category] {
    TABLE.get().map_or(&[], |t| t)
}

/// 第一次调时建默认表。
pub fn init(src: &dyn RecipeSource) {
    TABLE.get_or_init(|| build(src, &WorldRules::default()));
}

/// 书签里的“类/配方”是哪一类的第几条。
pub fn find(key: &str) -> Option<(usize, usize)> {
    find_in(table(), key)
}

/// 排版条目和它们使用的配方书一起持有，摆放下标只在这份书里解释。
pub(crate) struct Table {
    pub(crate) world: WorldRules,
    pub(crate) categories: Vec<Category>,
}

impl Table {
    pub(crate) fn new(src: &dyn RecipeSource, world: WorldRules) -> Self {
        let categories = build(src, &world);
        Self { world, categories }
    }

    pub(crate) fn find(&self, key: &str) -> Option<(usize, usize)> {
        find_in(&self.categories, key)
    }
}

fn find_in(table: &[Category], key: &str) -> Option<(usize, usize)> {
    let uid = key.split('/').next()?;
    let c = table.iter().position(|c| c.uid == uid)?;
    Some((c, table[c].list.iter().position(|e| e.key(uid) == key)?))
}

fn slot(x: f32, y: f32, role: Role, items: Arc<[Stack]>) -> RecipeSlot {
    RecipeSlot { x, y, role, big: role == Role::Out, bare: false, items }
}

fn entry(slots: Vec<RecipeSlot>, parts: Vec<Part>, place: Option<Place>) -> Entry {
    Entry { slots, parts, shapeless: false, place, nth: 0 }
}

fn stacks(ids: &[BlockId]) -> Arc<[Stack]> {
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

fn crafting(r: &BookRecipe, out: Vec<Stack>, place: Option<Place>) -> Entry {
    let empty: Arc<[Stack]> = [].into();
    let mut slots: Vec<RecipeSlot> = (0..9).map(|i| slot((i % 3 * 18 + 1) as f32, (i / 3 * 18 + 1) as f32, Role::In, Arc::clone(&empty))).collect();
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
    slots.push(slot(95.0, 19.0, Role::Out, out.into()));
    // 地图要的是那一张，没法自动摆
    let place = place.filter(|_| !r.key.iter().any(|k| k.iter().any(|&i| ["filled_map", "firework_star"].contains(&Stack::new(i, 1).name()))));
    Entry { shapeless: r.w == 0, ..entry(slots, vec![Part::Arrow(61.0, 19.0)], place) }
}

fn build(src: &dyn RecipeSource, r: &WorldRules) -> Vec<Category> {
    let default = r.same(&WorldRules::default());
    // 先取配方书下标再分组，界面条目下标不参与摆放。
    let book_place = |i: usize| {
        if default {
            Some(Place::Recipe(&rules().book[i]))
        } else {
            u32::try_from(i).ok().map(Place::WorldRecipe)
        }
    };
    let all = src.items();
    let fuels_for = |block: &str| {
        let burn = |i| if default { r.fuel(i) } else { r.fuel_in(block, i) };
        let mut fuels: Vec<_> = all.iter().map(|&i| (burn(i), i)).filter(|f| f.0 > 0).collect();
        fuels.sort_by_key(|f| f.0);
        fuels
    };
    let mut out = Vec::new();
    let mut add = |uid: &'static str, icon: &str, w: f32, h: f32, stations: &[&str], list: Vec<Entry>| {
        if let Some(icon) = Stack::named(icon, 1) {
            let stations = stations.iter().filter_map(|n| Stack::named(n, 1)).collect();
            out.push(Category { uid, title: format!("jei.{uid}"), icon, flame: uid.ends_with("_fuel"), w, h, stations, list });
        }
    };

    let list = r.book.iter().enumerate().filter(|(_, b)| b.cook == 0)
        .map(|(i, b)| crafting(b, vec![b.out.clone()], book_place(i)))
        .chain(src.special().into_iter().map(|(b, o)| crafting(b, o, Some(Place::Recipe(b)))))
        .collect();
    add("crafting", "crafting_table", 116.0, 54.0, &["crafting_table", "crafter"], list);

    let cut = |&i: &BlockId| r.cut(i).iter().map(move |o| entry(vec![slot(1.0, 9.0, Role::In, stacks(&[i])), slot(61.0, 9.0, Role::Out, [o.clone()].into())], vec![Part::Arrow(26.0, 9.0)], None));
    add("stonecutting", "stonecutter", 82.0, 34.0, &["stonecutter"], all.iter().flat_map(cut).collect());

    let furnaces = [
        ("smelting", "smelting_fuel", "furnace", 116.0, 1),
        ("smoking", "smoking_fuel", "smoker", 82.0, 2),
        ("blasting", "blasting_fuel", "blast_furnace", 82.0, 2),
    ];
    let fuels = furnaces.map(|(_, _, block, _, _)| fuels_for(block));
    for ((uid, _, block, w, _), fuels) in furnaces.into_iter().zip(&fuels) {
        let any_fuel: Arc<[Stack]> = fuels.iter().map(|&(_, i)| Stack::new(i, 1)).collect();
        let list = r.book.iter().enumerate().filter(|(_, b)| b.cook > 0).filter_map(|(i, b)| {
            let ingredients = b.key.first()?;
            // 模组 jar 的只归写明的那种炉子（mod-recipes-loot design.md D2）
            let time = match b.station {
                Some(s) if s == block => b.cook,
                Some(_) => return None,
                None => i32::from(r.smelt_in(block, *ingredients.first()?)?.1),
            };
            let time = r.display_time(block, *ingredients.first()?, time) as u32;
            Some(entry(
                vec![slot(1.0, 1.0, Role::In, stacks(ingredients)), slot(1.0, 37.0, Role::Show, Arc::clone(&any_fuel)), slot(w - 21.0, 19.0, Role::Out, [b.out.clone()].into())],
                vec![Part::Cook(if w == 82.0 { 26.0 } else { (w - 24.0) / 2.0 }, 17.0, time), Part::Flame(1.0, 20.0, 300), Part::Seconds(time / 20)],
                book_place(i),
            ))
        });
        add(uid, block, w, 54.0, &[block], list.collect());
    }

    let camp = |&i: &BlockId| {
        let (o, time) = r.campfire_cook(i)?;
        Some(entry(
            vec![slot(1.0, 1.0, Role::In, stacks(&[i])), slot(61.0, 9.0, Role::Out, [o].into())],
            vec![Part::Cook(26.0, 7.0, time as u32), Part::Flame(1.0, 20.0, 300), Part::Seconds(time as u32 / 20)],
            None,
        ))
    };
    add("campfire", "campfire", 82.0, 44.0, &["campfire", "soul_campfire"], all.iter().filter_map(camp).collect());

    let compost = |&i: &BlockId| {
        let p = r.compost(i).filter(|&p| p > 0)?;
        Some(entry(vec![slot(1.0, 1.0, Role::In, stacks(&[i]))], vec![Part::Chance(p)], None))
    };
    add("compost", "composter", 120.0, 18.0, &["composter"], all.iter().filter_map(compost).collect());

    for ((_, uid, block, _, speed), fuels) in furnaces.into_iter().zip(&fuels) {
        let list = fuels.iter().map(|&(burn, i)| {
            // 世界表给出该炉的实际耗时，默认表仍按原来的速度换算。
            let time = if default { burn / speed } else { burn };
            entry(
                vec![slot(1.0, 17.0, Role::In, stacks(&[i]))],
                vec![Part::Flame(1.0, 0.0, (time as u32).max(1)), Part::Count(time as f32 / r.nominal_time(block, 200).max(1) as f32)],
                Some(Place::Fuel(i)),
            )
        });
        add(uid, block, 0.0, 34.0, &[block], list.collect());
    }

    let anvil = src.anvil().into_iter().map(|(a, b, o)| {
        let mut slots = vec![slot(1.0, 1.0, Role::In, [a].into()), slot(50.0, 1.0, Role::In, b.into()), slot(108.0, 1.0, Role::Out, [o].into())];
        slots[2].big = false;
        entry(slots, vec![Part::Plus(27.0, 3.0), Part::Arrow(76.0, 1.0)], None)
    });
    add("anvil", "anvil", 125.0, 18.0, &["anvil"], anvil.collect());

    out.extend(src.categories());
    out.retain(|c| !c.list.is_empty());
    for c in &mut out {
        let mut seen: HashMap<String, u8> = HashMap::new();
        for e in &mut c.list {
            let n = seen.entry(e.key(c.uid)).or_insert(0);
            e.nth = *n;
            *n = n.saturating_add(1);
        }
    }
    out
}
