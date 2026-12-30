//! 物品：吃的、喝的、厨具、农夫装备，提示文字，创造栏，以及手里拿着它们点方块、点动物、掉在水里时的事。

use modapi::dir::*;
use modapi::{
    AIR, ArmorProps, BlockCtx, BlockKey, Cause, Cmd, CreativeTab, DVec3, Effect, EntityInteract, FinishUse, Hit, HoverArg, HoverText, IVec3, InteractionResult, ItemBehaviour, ItemKey, ItemProps, ItemUse, Kind, LeftClickBlock, LevelTick, Mob, Prio,
    Registrar, ReleaseUse, Slot, Stack, StackClick, ThrownHit, UseItemOn, reg,
};

use crate::blocks::{K, kind};
use crate::hand::*;
use crate::table::{Bite, Item, NS, TABLE, effect, st};
use crate::deco::DYES;
use crate::{blocks, crops, lunch, recipe_item, stove, teapot, trash};

const GRAY: u32 = 0xFFAA_AAAA;
const DARK: u32 = 0xFF55_5555;
const BLUE: u32 = 0xFF55_55FF;
const RED: u32 = 0xFFFF_5555;

fn key(key: String) -> HoverArg {
    HoverArg::Key { before: String::new(), key, after: String::new() }
}

/// `PotionContents.addPotionTooltip`：每样效果 `名字 [等级] (分:秒)`；一样也没有写「没有效果」。只列一定会有的。
pub fn effect_lines(t: &mut HoverText, list: &[Bite]) {
    const ROMAN: [&str; 6] = ["", " II", " III", " IV", " V", " VI"];
    let list: Vec<_> = list.iter().filter(|b| b.3 >= 1.0).filter_map(|b| Some((b, effect(&b.0)?))).collect();
    if list.is_empty() {
        t.translatable("effect.none", GRAY);
    }
    for (Bite(_, ticks, amp, _), e) in list {
        let name = HoverArg::Key { before: String::new(), key: e.key(), after: ROMAN[(*amp as usize).min(5)].into() };
        let color = if e.good() { BLUE } else { RED };
        if *ticks > 20 {
            let s = ticks / 20;
            let time = HoverArg::Key { before: format!("{:02}:{:02}", s / 60, s % 60), key: String::new(), after: String::new() };
            t.translatable_with("potion.withDuration", vec![name, time], color);
        } else {
            t.translatable_with("%s", vec![name], color);
        }
    }
}

/// 斜的灰字。
fn motto(t: &mut HoverText, name: String) {
    t.translatable_with("%s", vec![HoverArg::Key { before: "§o".into(), key: name, after: String::new() }], DARK);
}

/// 吃下去的效果，照各自的机会抽。
pub fn affect(list: &[Bite], roll: &mut dyn FnMut() -> f32) -> Vec<Cmd> {
    list.iter().filter(|b| roll() < b.3).filter_map(|Bite(n, ticks, amp, _)| Some(Cmd::Potion(effect(n)?, *ticks, *amp))).collect()
}

/// 单独一类的物品：别的只看表。
#[derive(Clone, Copy, PartialEq)]
enum Act {
    None,
    /// 摆在碗里的菜：吃完把骨头这些也给人。
    Bowl,
    Teacup,
    MilkTea,
    Teapot,
    Recipe,
    LunchBag,
    Dough,
    Shovel,
    Sickle,
    Chili,
    Baozi,
    /// 能穿的。
    Wear(usize),
}

fn act_of(it: &Item) -> Act {
    match it.classes.first().map_or("", String::as_str) {
        "BowlFoodBlockItem" => Act::Bowl,
        "TeacupItem" => Act::Teacup,
        "ClayPotMilkTeaItem" => Act::MilkTea,
        "TeapotItem" => Act::Teapot,
        "RecipeItem" => Act::Recipe,
        "TransmutationLunchBagItem" => Act::LunchBag,
        "RawDoughItem" => Act::Dough,
        "KitchenShovelItem" => Act::Shovel,
        "SickleItem" => Act::Sickle,
        "ChiliItem" => Act::Chili,
        "StrawHatItem" => Act::Wear(3),
        _ => match it.name.as_str() {
            "farmer_chest_plate" => Act::Wear(2),
            "farmer_leggings" => Act::Wear(1),
            "farmer_boots" => Act::Wear(0),
            "baozi" => Act::Baozi,
            _ => Act::None,
        },
    }
}

struct Thing {
    it: &'static Item,
    act: Act,
}

impl Thing {
    /// 提示文字的键。
    fn tip(&self, rest: &str) -> String {
        format!("tooltip.kaleidoscope_cookery.{}{rest}", self.it.name)
    }

    fn hover(&self, s: &Stack, t: &mut HoverText) {
        let is = |c: &str| self.it.is(c);
        if is("BowlFoodBlockItem") || is("FoodWithEffectsItem") {
            motto(t, self.tip(".maxim"));
            t.literal(" ", GRAY);
            effect_lines(t, &self.it.effects);
        } else if is("TeacupItem") {
            motto(t, self.tip(".maxim"));
            if self.it.effects.iter().any(|b| b.3 >= 1.0) {
                t.literal(" ", GRAY);
                effect_lines(t, &self.it.effects);
            }
        } else if is("BambooTubeRiceBlockItem") {
            motto(t, self.tip(".maxim"));
        } else if is("PlateBlockItem") || is("LiftBlockItem") {
            motto(t, self.tip(""));
        } else if is("ClayPotMilkTeaItem") {
            t.translatable(&self.tip(".effect"), GRAY);
        } else if is("TransmutationLunchBagItem") {
            (1..=3).for_each(|i| t.translatable(&self.tip(&format!(".line{i}")), GRAY));
        } else if is("OilPotItem") {
            if let Some(a) = crate::addon::addon() {
                return (a.pot_tip)(s, t);
            }
            match stove::oil_of(s).0 {
                0 => t.translatable(&self.tip(".empty"), GRAY),
                n => t.translatable_args(&self.tip(".count"), &[&n.to_string()], GRAY),
            }
        } else if is("TeaBannerItem") {
            let [dye, art] = trash::banner_of(s);
            t.translatable_with(&self.tip(".color"), vec![key(format!("color.minecraft.{}", DYES[trash::color(dye)]))], GRAY);
            let art = match trash::pattern(art) {
                "tea" => self.tip(".pattern.tea"),
                n => format!("item.minecraft.{n}_banner_pattern.desc"),
            };
            t.translatable_with(&self.tip(".pattern"), vec![key(art)], GRAY);
        } else if is("TeapotItem") {
            let f = teapot::filled(s);
            if let Some((tea, n)) = f.tea {
                let name = tea.strip_prefix(NS).unwrap_or(&tea);
                t.translatable_with("%s", vec![HoverArg::Key { before: String::new(), key: format!("block.kaleidoscope_cookery.{name}"), after: format!(" x{n}") }], GRAY);
            } else if f.fluid != 0 {
                t.translatable(["block.minecraft.water", "block.minecraft.lava", "fluid_type.minecraft.milk"][(f.fluid as usize - 1).min(2)], GRAY);
            }
        } else if is("KitchenKnifeItem") {
            t.translatable("tooltip.kaleidoscope_cookery.kitchen_knife", GRAY);
        } else if is("StrawHatItem") {
            t.translatable("tooltip.kaleidoscope_cookery.straw_hat", GRAY);
        } else if ["WithTooltipsItem", "WithTooltipsBlockItem", "KitchenShovelItem", "SickleItem", "StockpotLidItem", "RawDoughItem", "RecipeItem"].iter().any(|c| is(c)) {
            t.translatable(&self.tip(""), GRAY);
        }
    }
}

impl ItemBehaviour for Thing {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        let Some(s) = u.stack() else { return InteractionResult::Pass };
        match self.act {
            // 潜行才放下
            Act::Teacup if !u.sneaking() => u.start_consuming(),
            Act::Teapot if !u.sneaking() => match teapot::scoop(c, u) {
                InteractionResult::Pass => InteractionResult::Fail,
                r => r,
            },
            Act::Recipe => recipe_item::use_on_pot(c, u, hit.pos),
            Act::LunchBag => match lunch::use_on_basket(c, u, hit.pos) {
                InteractionResult::Pass => self.use_item(c, u),
                r => r,
            },
            Act::Dough => u.start_using(HOLD),
            Act::Sickle => {
                crops::sickle(c, hit.pos, s, u.creative());
                c.sound_at(u.player().pos, "entity.player.attack.sweep", 1.0, 1.0);
                u.hurt_and_break(1);
                InteractionResult::Success
            }
            Act::Shovel => {
                if u.sneaking()
                    && let Some(dish) = stove::scoop(c, hit.pos)
                {
                    u.cmd(Cmd::Give(dish));
                    return InteractionResult::Success;
                }
                if !flatten(c, hit.pos, hit.face) {
                    return InteractionResult::Pass;
                }
                if stove::oily(&s) {
                    u.set_stack(Some(stove::oil_shovel(s, false)));
                }
                u.hurt_and_break(1);
                InteractionResult::Success
            }
            _ => InteractionResult::Pass,
        }
    }

    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        match self.act {
            Act::Teapot => teapot::scoop(c, u),
            Act::Dough => u.start_using(HOLD),
            Act::LunchBag if !u.stack().is_some_and(|s| lunch::edible(&s)) => InteractionResult::Fail,
            _ => u.start_consuming(),
        }
    }

    /// `TeapotItem.interactLivingEntity`：泡好的茶倒一杯、装着岩浆的有三成倒光，烫 3 点。
    fn interact_living_entity(&self, c: &mut BlockCtx, u: &mut ItemUse, target: &mut Mob) -> InteractionResult {
        let Some(s) = u.stack().filter(|_| self.act == Act::Teapot) else { return InteractionResult::Pass };
        if teapot::pour_out(&s).is_some() {
            u.set_stack(Some(teapot::poured(s)));
        } else if teapot::filled(&s).fluid != teapot::LAVA {
            return InteractionResult::Pass;
        } else if c.random_float() < 0.3 {
            u.set_stack(Some(teapot::fill(s, &teapot::Filled::default())));
            c.sound_at(u.player().pos, "item.bucket.empty", 1.0, 1.0);
        }
        c.sound_at(u.player().pos, "block.fire.extinguish", 1.0, 1.0);
        c.puff("lava", target.pos + DVec3::Y * (target.height() * 0.85 + 0.25), DVec3::splat(0.33), 10);
        let id = target.id;
        u.cmd(Cmd::edit_mobs(move |cx| {
            if let Some(i) = cx.mobs.find(id) {
                cx.mobs.hurt_from(&*cx.edits, i, 3.0, Cause::InFire, 0, None, 0.0);
            }
        }));
        InteractionResult::Success
    }

    /// 拉够一秒半，整叠变成面条。
    fn release_using(&self, r: &mut ReleaseUse) {
        let Some(s) = r.stack().filter(|_| self.act == Act::Dough && r.used() >= 30) else { return };
        r.set_stack(st("raw_noodles", s.count));
        let at = r.player().pos;
        r.lv.sound_at(at, "kaleidoscope_cookery:item.dough_transform", 1.0, 1.0);
    }

    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        match self.act {
            Act::LunchBag => return lunch::eat(f),
            Act::Bowl => leftovers(f, self.it),
            Act::Chili => f.cmd(Cmd::Damage(if self.it.name == "red_chili" { 2.0 } else { 1.0 })),
            Act::MilkTea => {
                let bad: Vec<Effect> = f.player().vitals.effects.iter().map(|e| e.0).filter(|e| !e.good()).collect();
                bad.into_iter().for_each(|e| f.cmd(Cmd::RemoveEffect(e)));
            }
            _ => {}
        }
        for x in affect(&self.it.effects, &mut || f.random_float()) {
            f.cmd(x);
        }
        f.consume();
        f.stack()
    }

    fn drinking_sound(&self) -> &'static str {
        if self.act == Act::MilkTea { "item.honey_bottle.drink" } else { "entity.generic.drink" }
    }

    /// 包子打狗：狼补满血。
    fn on_projectile_hit(&self, c: &mut BlockCtx, hit: &ThrownHit) {
        if self.act != Act::Baozi {
            return;
        }
        c.sound_at(hit.pos, "block.snow.hit", 1.0, 1.0);
        let Some(id) = hit.entity else { return };
        c.cmd(Cmd::edit_mobs(move |cx| {
            if let Some(m) = cx.mobs.find(id).map(|i| &mut cx.mobs.list[i]).filter(|m| m.kind == Kind::Wolf && m.alive()) {
                m.health = m.kind.spec().hp;
                cx.edits.lv.puff("heart", m.pos + DVec3::Y * (m.height() * 0.5 + 0.5), DVec3::splat(0.5), 7);
            }
        }));
    }

    fn can_equip(&self, slot: usize) -> bool {
        self.act == Act::Wear(slot)
    }

    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, p: IVec3, s: &Stack) {
        blocks::fill(c, p, s);
    }

    fn override_stacked_on_other(&self, c: &mut StackClick) -> bool {
        self.act == Act::LunchBag && lunch::on_other(c)
    }

    fn override_other_stacked_on_me(&self, c: &mut StackClick) -> bool {
        self.act == Act::LunchBag && lunch::on_me(c)
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        self.hover(s, t);
    }
}

/// 能一直按着的。
const HOLD: u32 = 72000;

/// 铲平成土径，或者铲灭营火（`ShovelItem.useOn`）。
fn flatten(c: &mut BlockCtx, p: IVec3, d: usize) -> bool {
    let id = c.get(p);
    if reg().block(id).is("CampfireBlock") && on(id, "lit") {
        c.set(p, withb(id, "lit", false));
        sound(c, p, "entity.generic.extinguish_fire", 0.5, 2.6);
        return true;
    }
    if d == DOWN || c.get(p + IVec3::Y) != AIR || !tag(id, "turns_into_dirt_path") {
        return false;
    }
    c.set(p, base_vanilla("dirt_path"));
    sound(c, p, "item.shovel.flatten", 1.0, 1.0);
    true
}

/// `BowlFoodBlockItem.finishUsingItem`：方块吃光时会掉的（碗除外）也给人。
fn leftovers(f: &mut FinishUse, it: &'static Item) {
    let Some(id) = it.block.as_deref().and_then(|b| reg().default_of(&format!("{NS}{b}"))).filter(|&id| reg().block(id).has("bites")) else { return };
    let gone = set_num(id, "bites", max_num(id, "bites"));
    f.cmd(Cmd::edit(move |cx| {
        let p = cx.player.pos.floor().as_ivec3();
        for s in cx.edits.drops(p, gone, None) {
            if Some(s.name()) != it.left.as_deref().map(|n| n.trim_start_matches("minecraft:")) {
                cx.cmds.push(Cmd::Give(s));
            }
        }
    }));
}

fn props(it: &Item, act: Act) -> ItemProps {
    let p = it.props();
    let worn = |slot, defense| ArmorProps { slot, defense, toughness: 0.0, knockback_resistance: 0.0, equip_sound: Some("item.armor.equip_leather") };
    match act {
        Act::Teacup | Act::MilkTea => p.drink(),
        // 里面有没有能吃的由 use_item 看
        Act::LunchBag => p.food(modapi::FoodProps::of(0, 0.0).always_edible()).consume_seconds(1.6).rarity(modapi::Rarity::Uncommon),
        // `OilItem.getBurnTime`
        _ if it.name == "oil" => p.cooking_fuel(1600),
        Act::Wear(slot) => p.armor(worn(slot, [2.0, 5.0, 4.0, 3.0][slot])),
        _ => p,
    }
}

/// 面粉泡在水里：每 10 刻看一次，变成面团。
fn soak(t: &mut LevelTick) {
    let Some(dough) = st("raw_dough", 1) else { return };
    let e = &mut *t.edits;
    if e.lv.time % 10 != 0 {
        return;
    }
    for k in 0..e.lv.loose.len() {
        let (pos, Some(s)) = (e.lv.loose[k].pos, e.lv.loose[k].stack.clone()) else { continue };
        if s.name() == "kaleidoscope_cookery:flour" && reg().state(e.get(pos.floor().as_ivec3())).water() {
            e.lv.loose[k].stack = dough.with(s.count);
        }
    }
}

/// 主手里这一件用掉 1 点耐久。
fn wear(cx: &mut modapi::EditCx) {
    let i = cx.items.selected;
    let Some(s) = cx.items.slots[i].clone().filter(|_| cx.player.mode != modapi::GameMode::Creative) else { return };
    let broken = s.damage + 1 >= s.durability();
    cx.items.slots[i] = (!broken).then_some(Stack { damage: s.damage + 1, ..s });
    if broken {
        cx.edits.lv.sound_at(cx.player.pos, "entity.item.break", 0.8, 1.0);
    }
}

/// RightClickEvent、LeftClickEvent、HoeUseEvent。
fn clicks(r: &mut Registrar) {
    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        let Some(s) = ev.actor.held.clone().filter(|_| !ev.cancel) else { return };
        let p = ev.pos;
        if ev.actor.player.keys.shift && kind(ev.state) == K::Fruit && !matches!(s.name(), "debug_stick" | "firework_rocket") {
            // 拿着方块只有点顶上才算取
            if reg().item_of(s.id).is_some_and(|i| i.block.is_some()) && ev.face != IVec3::Y {
                return;
            }
            ev.cancel = true;
            ctx.cmd(Cmd::edit(move |cx| {
                if let Some(s) = cx.edits.entity(p).items.iter_mut().find_map(Option::take) {
                    cx.edits.lv.sound(p, "entity.item_frame.remove_item", 1.0, 1.0);
                    cx.cmds.push(Cmd::Give(s));
                }
            }));
            return;
        }
        // 水底下也能锄
        if s.name().ends_with("_hoe") && matches!(reg().block(ev.state).name, "dirt" | "grass_block" | "dirt_path") && reg().state(ctx.block(p + IVec3::Y)).water() {
            ev.cancel = true;
            ctx.cmd(Cmd::edit(move |cx| {
                cx.edits.set(p, base_vanilla("farmland"));
                cx.edits.lv.sound(p, "item.hoe.till", 1.0, 1.0);
                wear(cx);
            }));
            ctx.cmd(Cmd::Swing { offhand: false });
        }
    });
    // 潜行左键方块，茶壶里的全倒掉
    r.on::<LeftClickBlock>(Prio::Normal, |ev, ctx| {
        if !ev.actor.player.keys.shift ||!ev.actor.held.clone().is_some_and(|s| s.name() == "kaleidoscope_cookery:teapot") {
            return;
        }
        ev.cancel = true;
        ctx.cmd(Cmd::edit(|cx| {
            let i = cx.items.selected;
            cx.items.slots[i] = cx.items.slots[i].clone().map(|s| teapot::fill(s, &teapot::Filled::default()));
            cx.edits.lv.sound_at(cx.player.pos, "item.bucket.empty", 1.0, 1.0);
        }));
    });
    // 菜青虫喂小鸡：立刻长大
    r.on::<EntityInteract>(Prio::Normal, |ev, ctx| {
        let m = ev.target;
        if ev.cancel || m.kind != Kind::Chicken || !m.baby() || !is(ev.actor.held.clone(), "kaleidoscope_cookery:caterpillars") {
            return;
        }
        let id = m.id;
        ctx.cmd(Cmd::edit_mobs(move |cx| {
            let Some(m) = cx.mobs.find(id).map(|k| &mut cx.mobs.list[k]).filter(|m| m.baby()) else { return };
            m.age = 0;
            let pos = m.pos;
            cx.edits.lv.puff("heart", pos + DVec3::Y * 0.25, DVec3::new(0.2, 0.1, 0.2), 5);
            let pitch = 1.0 + (cx.edits.lv.float() - cx.edits.lv.float()) * 0.2;
            cx.edits.lv.sound_at(pos, "entity.parrot.eat", 1.0, pitch);
            let i = cx.items.selected;
            cx.items.slots[i] = cx.items.slots[i].clone().and_then(|s| s.with(s.count - 1));
        }));
    });
}

/// 登记全部物品：(名字, 键)。
pub fn register(r: &mut Registrar, blocks: &[(&'static str, BlockKey)]) -> Vec<(&'static str, ItemKey)> {
    let list: Vec<_> = TABLE
        .items
        .iter()
        .map(|it| {
            let (name, act) = (it.name.as_str(), act_of(it));
            let (p, thing) = (props(it, act), Thing { it, act });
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
        r.creative_tab(tab, CreativeTab { title: format!("item_group.kaleidoscope_cookery.{tab}.name"), icon, items });
    }
    r.on_level_tick(soak);
    clicks(r);
    list
}
