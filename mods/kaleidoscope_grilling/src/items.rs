//! 登记物品；吃串、摇调料、揉红薯粉、拆签子各找谁；提示文字。

use kaleidoscope_cookery::hand::{packed, unpack};
use kaleidoscope_cookery::items::effect_lines;
use kaleidoscope_cookery::stove::oil_of;
use kaleidoscope_cookery::table::Item;
use modapi::{
    BlockCtx, BlockKey, Cmd, CreativeTab, DVec3, FinishUse, HoverArg, HoverText, IVec3, InteractionResult, Hit, ItemBehaviour, ItemKey, ItemUse, Level, Registrar, ReleaseUse, Slot, Stack, reg,
    building::sim::player::Player,
};

use crate::effects::{particles, sound};
use crate::kit::voice;
use crate::rec::rec;
use crate::skewer::{SETTLE, expected, finish_secret, is_raw, make, own, profile, split};
use crate::table::TABLE;
use crate::{blocks, book, eat, plate, press, rack, spice};

const GRAY: u32 = 0xFFAA_AAAA;
const DARK: u32 = 0xFF55_5555;
const YELLOW: u32 = 0xFFFF_FF55;
const GOLD: u32 = 0xFFFF_AA00;
const RED: u32 = 0xFFFF_5555;
const DARK_RED: u32 = 0xFFAA_0000;
const AQUA: u32 = 0xFF55_FFFF;

/// 单独一类的物品：别的只看表。
#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    None,
    Skewer,
    Secret,
    Unfinished,
    Plate,
    Book,
    /// 空瓶、特制调料：只能放下。
    Bottle,
    /// 待摇匀的调料：站着摇，潜行放下。
    Pending,
    /// 红薯粉：揉成生苕皮。
    Powder,
    /// 油渣：双份骨粉。
    Residue,
}

fn act_of(it: &Item) -> Act {
    match it.classes.first().map_or("", String::as_str) {
        "MultiBiteSkewerItem" | "GoldenSkewerItem" | "CursedSkewerItem" => Act::Skewer,
        "SecretSkewerItem" => Act::Secret,
        "UnfinishedSkewerItem" => Act::Unfinished,
        "SkewerPlateItem" => Act::Plate,
        "SkewerRecipeBookItem" => Act::Book,
        "SeasoningBottleBlockItem" | "SeasoningItem" => Act::Bottle,
        "PendingSeasoningItem" => Act::Pending,
        "SweetPotatoPowderItem" => Act::Powder,
        "OilResidueItem" => Act::Residue,
        _ => Act::None,
    }
}

/// 摇几刻、揉几刻、端着盘子吃几刻。
const SHAKE: u32 = 80;
const KNEAD: u32 = 30;
const BITE: u32 = 16;

struct Thing {
    it: &'static Item,
    act: Act,
}

/// 嘴前面一点。
fn mouth(p: &Player) -> DVec3 {
    p.pos + DVec3::Y * (p.eye_height as f64 - 0.2) + p.look_vector().as_dvec3() * 0.35
}

/// 掉渣。
fn crumbs(p: &Player, lv: &mut Level, s: &Stack, count: u32) {
    lv.events.push(modapi::trees::Event::Bits { id: s.id, pos: mouth(p), count });
}

/// 这一串这回吃几刻；没记着的按平常的算。
fn eating(p: &Player, s: &Stack) -> &'static crate::skewer::Profile {
    let plain = profile(s.name(), false);
    let alt = profile(s.name(), true);
    if eat::meal(p).total == alt.ticks { alt } else { plain }
}

/// 副手上拆下来的一份都给人（disassemble）。
pub fn unthread(s: &Stack) -> Option<Vec<Cmd>> {
    Some(split(s)?.into_iter().map(Cmd::Give).collect())
}

impl Thing {
    fn tip(&self, rest: &str) -> String {
        format!("tooltip.kaleidoscope_grilling.{}{rest}", self.it.name)
    }

    fn start_skewer(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let Some(s) = u.stack() else { return InteractionResult::Pass };
        if self.act == Act::Secret && rec(&s).ings.len() != 3 {
            return InteractionResult::Fail;
        }
        if u.sneaking() {
            return InteractionResult::Pass;
        }
        let how = profile(s.name(), c.random_float() < 0.5);
        u.cmd(eat::note(eat::Meal { total: how.ticks, ..eat::meal(u.player()) }));
        c.sound_at(u.player().pos, how.sound, 1.0, 1.0);
        u.start_using(how.ticks)
    }
}

impl ItemBehaviour for Thing {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        match self.act {
            Act::Pending if !u.sneaking() => self.use_item(c, u),
            Act::Book => book::hang(c, u, hit.pos, hit.face),
            Act::Plate if u.sneaking() => {
                let list = u.stack().map(|s| plate::items(&s)).unwrap_or_default();
                let yaw = u.player().y_rot;
                if !plate::place(c, hit.pos, hit.face, yaw, list) {
                    return InteractionResult::Pass;
                }
                u.consume(1);
                InteractionResult::Success
            }
            Act::Residue => {
                // 两次里有一次管用就算
                let first = c.perform_bonemeal(hit.pos);
                if !(c.perform_bonemeal(hit.pos) || first) {
                    return InteractionResult::Pass;
                }
                u.consume(1);
                InteractionResult::Success
            }
            _ => InteractionResult::Pass,
        }
    }

    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let Some(s) = u.stack() else { return InteractionResult::Pass };
        match self.act {
            Act::Skewer | Act::Secret => self.start_skewer(c, u),
            Act::Plate if u.sneaking() || plate::items(&s).is_empty() => InteractionResult::Pass,
            Act::Plate => u.start_using(BITE),
            Act::Pending if u.sneaking() || !spice::missing(&rec(&s).season).is_empty() => InteractionResult::Pass,
            Act::Pending => {
                c.sound_at(u.player().pos, voice!("shake_seasoning"), 0.8, 1.0);
                u.start_using(SHAKE)
            }
            Act::Powder => u.start_using(KNEAD),
            Act::Book => book::use_book(u),
            Act::Unfinished => {
                if u.sneaking() {
                    if let Some(list) = unthread(&s) {
                        list.into_iter().for_each(|x| u.cmd(x));
                        u.shrink(1);
                    }
                } else if let Some(out) = finish_secret(&s, &u.player().name) {
                    u.set_stack(out.with(s.count));
                }
                InteractionResult::Success
            }
            _ => u.start_consuming(),
        }
    }

    fn on_use_tick(&self, s: &Stack, p: &Player, lv: &mut Level, left: u32) {
        match self.act {
            Act::Skewer | Act::Secret => {
                let how = eating(p, s);
                let used = how.ticks.saturating_sub(left);
                if how.bitten(used + 1) > how.bitten(used) {
                    crumbs(p, lv, s, 5);
                }
            }
            Act::Plate if left.is_multiple_of(4) => {
                if let Some(beef) = Stack::named("cooked_beef", 1) {
                    crumbs(p, lv, &beef, 5);
                }
                let (v, pitch) = (0.5 + 0.5 * lv.int(2) as f32, (lv.float() - lv.float()) * 0.2 + 1.0);
                lv.sound_at(p.pos, "entity.generic.eat", v, pitch);
            }
            _ => {}
        }
    }

    /// 松手、用满了。
    fn release_using(&self, r: &mut ReleaseUse) {
        let Some(s) = r.stack() else { return };
        let (used, creative, now) = (r.used(), r.creative(), r.lv.time);
        let rolls: Vec<f32> = (0..32).map(|_| r.lv.float()).collect();
        let mut rolls = rolls.into_iter().cycle();
        let mut roll = || rolls.next().unwrap_or(0.0);
        match self.act {
            Act::Skewer | Act::Secret if used + 1 >= SETTLE => {
                let list = eat::swallow(r.player(), &s, now, creative, &mut roll);
                r.consume(1);
                list.into_iter().for_each(|c| r.cmd(c));
            }
            Act::Plate if used >= BITE => {
                let mut on = plate::items(&s);
                let Some(i) = eat::best(&on) else { return };
                let list = eat::swallow(r.player(), &on.remove(i), now, creative, &mut roll);
                r.set_stack((!on.is_empty()).then(|| plate::packed_with(s, &on)));
                list.into_iter().for_each(|c| r.cmd(c));
            }
            Act::Pending if used >= SHAKE => {
                let look = (roll() * 8.0) as u8;
                let at = r.player().pos;
                r.set_stack(Some(spice::shaken(&s, look.min(7))));
                r.cmd(sound(voice!("action_success"), at, 0.8, 1.0));
                r.cmd(particles("minecraft:happy_villager", at + DVec3::Y, 12, DVec3::new(0.25, 0.35, 0.25), 0.05));
            }
            // 整叠都揉成生苕皮
            Act::Powder if used >= KNEAD => {
                let at = r.player().pos;
                r.set_stack(Some(make("raw_sweet_potato_sheet", s.count)));
                r.cmd(sound("minecraft:item.armor.equip_leather", at, 0.8, 1.1));
            }
            _ => {}
        }
    }

    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        for x in kaleidoscope_cookery::items::affect(&self.it.effects, &mut || f.random_float()) {
            f.cmd(x);
        }
        f.consume();
        f.stack()
    }

    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, p: IVec3, s: &Stack) {
        blocks::fill(c, p, s);
    }

    /// 合成：空白菜谱加一串 = 串谱；一瓶调料单放 = 倒空的瓶子；三根折耳根加一壶特级辣椒油 = 凉拌折耳根。
    fn craft_special(&self, grid: &[Slot], _: usize) -> Slot {
        let used: Vec<Stack> = grid.iter().cloned().flatten().collect();
        match (self.act, self.it.name.as_str()) {
            (Act::Book, _) => book::written(&grid[book::recording(grid)?].clone()?).into(),
            (Act::Bottle, "empty_seasoning_bottle") => {
                let [s] = &used[..] else { return None };
                let full = spice::is_bottle(s) && (own(s) != "empty_seasoning_bottle" || !rec(s).season.is_empty());
                full.then(|| make("empty_seasoning_bottle", 1))
            }
            (_, "houttuynia") => cold(&used).then(|| make("cold_houttuynia", 1)),
            _ => None,
        }
    }

    /// 记串谱时那串还给人；拌凉菜的油壶还回来，少两份油。
    fn remaining_items(&self, grid: &[Slot]) -> Option<Vec<Slot>> {
        let mut out = vec![None; grid.len()];
        if let Some(i) = book::recording(grid) {
            out[i] = grid[i].clone().and_then(|s| s.with(1));
            return Some(out);
        }
        if !cold(&grid.iter().cloned().flatten().collect::<Vec<_>>()) {
            return None;
        }
        let i = (0..grid.len()).find(|&i| grid[i].clone().is_some_and(|s| premium(&s)))?;
        let pot = grid[i].clone()?;
        let (n, ty) = oil_of(&pot);
        out[i] = Some(kaleidoscope_cookery::stove::oil_pot(Stack { count: 1, ..pot }, n - 2, ty));
        Some(out)
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        self.hover(s, t);
    }
}

/// 装着至少两份特级辣椒油的油壶。
fn premium(s: &Stack) -> bool {
    s.name() == "kaleidoscope_cookery:oil_pot" && matches!(oil_of(s), (2.., PREMIUM))
}

/// 油壶里特级辣椒油的编号（`kaleidoscope_cookery::addon::OILS`，0 是油脂）。
const PREMIUM: u8 = 3;

/// ColdHouttuyniaCraftingRecipe。
fn cold(used: &[Stack]) -> bool {
    used.len() == 4 && used.iter().filter(|s| premium(s)).count() == 1 && used.iter().filter(|s| modapi::item_tag(s, "kaleidoscope_grilling:ingredients/houttuynia")).count() == 3
}

// ---- 提示 ----

/// 一样东西的名字，前面加几个字。
pub fn name_arg(before: &str, name: &str) -> HoverArg {
    let (ns, path) = name.split_once(':').unwrap_or(("minecraft", name));
    let block = Stack::named(name, 1).and_then(|s| reg().item_of(s.id)).and_then(|i| i.block).is_some_and(|b| reg().blocks[b as usize].name == name);
    HoverArg::Key { before: before.into(), key: format!("{}.{ns}.{path}", if block { "block" } else { "item" }), after: String::new() }
}

fn lines<'a>(t: &mut HoverText, names: impl IntoIterator<Item = &'a String>, color: u32) {
    for n in names {
        t.translatable_with("%s", vec![name_arg("- ", n)], color);
    }
}

fn italic(t: &mut HoverText, key: String, color: u32) {
    t.translatable_with("%s", vec![HoverArg::Key { before: "§o".into(), key, after: String::new() }], color);
}

fn blank(t: &mut HoverText) {
    t.literal(" ", GRAY);
}

macro_rules! tip {
    ($n:literal) => {
        concat!("tooltip.kaleidoscope_grilling.", $n)
    };
}

/// SeasoningEffects.describe：这些调料给什么效果。
fn describe(season: &[String]) -> Vec<(&'static str, usize)> {
    let mut out: Vec<_> = ["speed", "strength", "duration", "totem", "vitality"].into_iter().map(|k| (k, spice::count(season, k))).filter(|x| x.1 > 0).collect();
    match spice::count(season, "numbness") {
        0 => {}
        n if n >= 4 => out.push(("numbness", n)),
        n => out.push(("numbness_pending", n)),
    }
    out
}

fn seasoning(s: &Stack, t: &mut HoverText) {
    let r = rec(s);
    let added = |t: &mut HoverText| {
        t.translatable(tip!("seasoning.added_ingredients"), DARK);
        lines(t, &r.season, DARK);
    };
    if own(s) == "special_seasoning" {
        t.translatable_args(tip!("seasoning.uses_full"), &[&spice::left(s).to_string(), &spice::USES.to_string()], GRAY);
        t.translatable(tip!("seasoning.shift_details"), GOLD);
        if t.shift() {
            t.translatable(tip!("seasoning.provided_effects"), AQUA);
            let list = describe(&r.season);
            if list.is_empty() {
                t.translatable_with("- %s", vec![HoverArg::Key { before: String::new(), key: "hud.kaleidoscope_grilling.seasoning.no_effect".into(), after: String::new() }], AQUA);
            }
            for (k, n) in list {
                t.translatable_with("- %s", vec![HoverArg::Nested(format!("hud.kaleidoscope_grilling.seasoning.{k}"), n.to_string())], AQUA);
            }
            added(t);
        }
        return;
    }
    t.translatable_args(tip!("seasoning.capacity"), &[&r.season.len().to_string(), &spice::ROOM.to_string()], GRAY);
    if r.season.is_empty() {
        return t.translatable(tip!("seasoning.place_and_shake"), DARK);
    }
    match &spice::missing(&r.season)[..] {
        [] => t.translatable(tip!("seasoning.ready_to_shake"), YELLOW),
        list => {
            let names = list.iter().enumerate().map(|(i, n)| name_arg(if i > 0 { "、" } else { "" }, n)).collect();
            t.translatable_with(tip!("seasoning.missing_required"), vec![HoverArg::Joined(names)], RED);
        }
    }
    added(t);
}

impl Thing {
    fn hover(&self, s: &Stack, t: &mut HoverText) {
        let effects = |t: &mut HoverText| {
            if !self.it.effects.is_empty() {
                blank(t);
                effect_lines(t, &self.it.effects);
            }
        };
        match self.it.classes.first().map_or("", String::as_str) {
            "MultiBiteSkewerItem" | "GoldenSkewerItem" => {
                if is_raw(s) {
                    blank(t);
                    t.translatable(tip!("secret_skewer.raw"), DARK);
                } else {
                    italic(t, self.tip(".maxim"), DARK);
                }
                effects(t);
            }
            "CursedSkewerItem" => t.translatable(&self.tip(".maxim"), DARK_RED),
            "SecretSkewerItem" => {
                let r = rec(s);
                lines(t, &r.ings, GRAY);
                let who = if r.maker.is_empty() { HoverArg::Key { before: "§o".into(), key: tip!("secret_skewer.someone").into(), after: String::new() } } else { HoverArg::Key { before: format!("§o{}", r.maker), key: String::new(), after: String::new() } };
                t.translatable_with(tip!("secret_skewer.creator_story"), vec![who], DARK);
                // 热着的时候只写还热多久
                if r.hot == 0 {
                    blank(t);
                    if r.cooked { t.translatable(tip!("secret_skewer.cooked"), GOLD) } else { t.translatable(tip!("secret_skewer.raw"), DARK) }
                }
                if eat::repeats(&r.ings) {
                    t.translatable(tip!("secret_skewer.duplicate_penalty"), DARK);
                }
            }
            "UnfinishedSkewerItem" => {
                let ings = rec(s).ings;
                t.translatable_args(tip!("skewer_progress"), &[&ings.len().to_string(), &expected(&ings).to_string()], YELLOW);
                lines(t, &ings, GRAY);
                t.translatable(tip!("skewer_finish"), DARK);
                t.translatable(tip!("skewer_remove_last"), DARK);
            }
            "SkewerPlateItem" => {
                let on = plate::items(s);
                t.translatable_args(tip!("skewer_plate.count"), &[&on.len().to_string(), &plate::PLATE.to_string()], GRAY);
                t.translatable(tip!("skewer_plate.use"), YELLOW);
                t.translatable(tip!("skewer_plate.place"), DARK);
                if !on.is_empty() {
                    t.translatable(tip!("skewer_plate.contents"), DARK);
                    on.iter().for_each(|x| t.translatable_with("%s", vec![name_arg("- ", x.name())], DARK));
                }
            }
            "SkewerRecipeBookItem" => match book::recorded(s) {
                Some(x) => {
                    t.translatable_with(tip!("recipe_book_records"), vec![name_arg("", x.name())], GRAY);
                    t.translatable(tip!("recipe_book.usage"), GRAY);
                    t.translatable(tip!("recipe_book.wall_usage"), DARK);
                }
                None => {
                    t.translatable(tip!("recipe_book_empty"), DARK);
                    t.translatable(tip!("recipe_book.recording"), GRAY);
                }
            },
            "SeasoningBottleBlockItem" | "SeasoningItem" | "PendingSeasoningItem" => seasoning(s, t),
            "AdvancedRackBlockItem" if packed(s) => {
                t.translatable(tip!("advanced_rack.saved_contents"), GRAY);
                for x in unpack(s, rack::RACK).into_iter().flatten() {
                    let HoverArg::Key { before, key, .. } = name_arg("- ", x.name()) else { continue };
                    t.translatable_with("%s", vec![HoverArg::Key { before, key, after: format!(" x{}", x.count) }], DARK);
                }
            }
            "FunctionalBlockItem" => {
                t.translatable(&self.tip(".usage"), if self.it.name == "grill" { GRAY } else { DARK });
                if self.it.name != "grill" {
                    blank(t);
                    t.translatable(&self.tip(".requirement"), DARK);
                }
            }
            "EffectFoodItem" if self.it.name == "sichuan_pepper" => {
                t.translatable(&self.tip(""), DARK);
                effects(t);
            }
            "EffectFoodItem" | "DualEffectFoodItem" => {
                italic(t, self.tip(".maxim"), DARK);
                effects(t);
            }
            "FlavorFoodItem" => italic(t, self.tip(".maxim"), DARK),
            "WeddingCandyItem" => {
                italic(t, self.tip(".1"), DARK);
                italic(t, self.tip(".2"), DARK);
                effects(t);
            }
            "SweetPotatoPowderItem" => t.translatable(&self.tip(".knead"), GRAY),
            "RawSweetPotatoSheetItem" => t.translatable(&self.tip(""), GRAY),
            "DescriptionItem" => t.translatable(tip!("oil_brush.unobtainable"), DARK),
            _ => {}
        }
    }
}

/// 油壶的提示（换掉厨房那几行）。
pub fn pot_tip(s: &Stack, t: &mut HoverText) {
    let (n, ty) = oil_of(s);
    let n = n.to_string();
    match ty {
        _ if n == "0" => t.translatable(tip!("oil_pot.empty_tooltip"), GRAY),
        0 => t.translatable_args(tip!("oil_pot.fat"), &[&n], GRAY),
        ty => {
            let oil = press::VAT[ty.min(PREMIUM) as usize + 1];
            t.translatable_args(&format!("tooltip.kaleidoscope_grilling.oil_pot.{oil}"), &[&n], GRAY);
            t.translatable(&format!("tooltip.kaleidoscope_grilling.oil_pot.{oil}.heat"), DARK);
        }
    }
}

/// 登记全部物品：(名字, 键)。
pub fn register(r: &mut Registrar, blocks: &[(&'static str, BlockKey)], buckets: &[(&'static str, ItemKey)]) -> Vec<(&'static str, ItemKey)> {
    let list: Vec<_> = TABLE
        .items
        .iter()
        .map(|it| {
            let (name, act) = (it.name.as_str(), act_of(it));
            if let Some(b) = buckets.iter().find(|b| b.0 == name) {
                return *b;
            }
            let (p, thing) = (it.props(), Thing { it, act });
            let key = match &it.block {
                Some(b) => {
                    let b = blocks.iter().find(|x| x.0 == b).unwrap_or_else(|| panic!("物品 {name} 的方块 {b} 不在表里")).1;
                    let key = r.block_item_named(name, b, p);
                    r.behave(key, thing)
                }
                None => r.item_with(name, p, thing),
            };
            (name, key)
        })
        .collect();
    for (i, (tab, icon)) in TABLE.tabs.iter().enumerate() {
        let items: Vec<_> = TABLE.items.iter().zip(&list).filter(|x| x.0.tab == Some(i)).map(|x| x.1.1.item).collect();
        let icon = list.iter().find(|x| x.0 == icon).map_or(items[0], |x| x.1.item);
        r.creative_tab(tab, CreativeTab { title: format!("itemGroup.kaleidoscope_grilling.{tab}"), icon, items });
    }
    list
}
