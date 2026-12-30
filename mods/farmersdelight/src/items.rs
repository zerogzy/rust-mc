//! 物品：吃的和喝的、刀、平底锅、绳子、稻子、烂番茄、狗粮马粮；提示和创造栏。

use modapi::building::world::blocks::ITEM_BASE;
use modapi::dir::*;
use modapi::{
    BlockCtx, BlockKey, BlockView, Cmd, CreativeTab, DVec3, Effect, Hit, HoverArg, HoverText, IVec3, InteractionResult, ItemBehaviour, ItemCtx, ItemKey, ItemProps, ItemUse, Mob, Prio, Registrar, Stack, ThrownHit, UseItemOn, reg,
};

use crate::feasts::cut_cake;
use crate::hand::*;
use crate::kitchen::Skillet;
use crate::plants::source;
use crate::table::{Bite, Item, NS, TABLE, block_name, effect};

const GRAY: u32 = 0xFFAA_AAAA;
const BLUE: u32 = 0xFF55_55FF;
const RED: u32 = 0xFFFF_5555;

/// TextUtils.addFoodEffectTooltip：每样效果 `名字 [等级] (分:秒)`，有害的红，别的蓝。
fn effect_lines(t: &mut HoverText, list: &[Bite]) {
    const ROMAN: [&str; 6] = ["", " II", " III", " IV", " V", " VI"];
    for Bite(name, ticks, amp, _) in list {
        let Some(e) = effect(name) else { continue };
        let name = HoverArg::Key { before: String::new(), key: e.key(), after: ROMAN[(*amp as usize).min(5)].into() };
        let color = if e.good() { BLUE } else { RED };
        if *ticks > 20 {
            let secs = ticks / 20;
            let time = HoverArg::Key { before: format!("{:02}:{:02}", secs / 60, secs % 60), key: String::new(), after: String::new() };
            t.translatable_with("potion.withDuration", vec![name, time], color);
        } else {
            t.translatable_with("%s", vec![name], color);
        }
    }
}

/// 吃下去：每样效果照概率上身。
pub fn affect(list: &[Bite], roll: &mut dyn FnMut() -> f32) -> Vec<Cmd> {
    list.iter().filter(|b| roll() < b.3).filter_map(|Bite(n, ticks, amp, _)| Some(Cmd::Potion(effect(n)?, *ticks, *amp))).collect()
}

/// 吃的、喝的（ConsumableItem 和它的子类）。
pub struct Meal(pub &'static Item);

impl ItemBehaviour for Meal {
    fn finish_using_item(&self, c: &mut ItemCtx) {
        match self.0.name.as_str() {
            "melon_juice" => c.cmd(Cmd::edit(|cx| cx.cmds.push(Cmd::SetHealth(cx.player.vitals.health + 2.0)))),
            "melon_popsicle" => c.cmd(Cmd::ClearFire),
            // 解掉随便一样；可可只解有害的
            n @ ("milk_bottle" | "hot_cocoa") => {
                let list: Vec<Effect> = c.effects().iter().map(|e| e.0).filter(|e| n == "milk_bottle" || !e.good()).collect();
                if !list.is_empty() {
                    let i = (c.random_float() * list.len() as f32) as usize;
                    c.cmd(Cmd::RemoveEffect(list[i.min(list.len() - 1)]));
                }
            }
            _ => {}
        }
        for x in affect(&self.0.effects, &mut || c.random_float()) {
            c.cmd(x);
        }
    }

    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        if let n @ ("milk_bottle" | "hot_cocoa" | "melon_juice") = self.0.name.as_str() {
            t.translatable(&format!("tooltip.farmersdelight.{n}"), BLUE);
        }
        effect_lines(t, &self.0.effects);
    }
}

/// 喂了会全好的（DogFoodItem、HorseFeedItem）：驯服了的才吃。
struct Feed {
    name: &'static str,
    eaters: &'static [&'static str],
    effects: &'static [(&'static str, u8)],
    sound: &'static str,
}

const DOG: Feed = Feed { name: "dog_food", eaters: &["wolf"], effects: &[("speed", 0), ("strength", 0), ("resistance", 0)], sound: "entity.generic.eat" };
const HORSE: Feed = Feed {
    name: "horse_feed",
    eaters: &["horse", "donkey", "mule", "skeleton_horse", "zombie_horse", "llama", "trader_llama"],
    effects: &[("speed", 1), ("jump_boost", 0)],
    sound: "entity.horse.eat",
};

impl ItemBehaviour for Feed {
    fn interact_living_entity(&self, c: &mut BlockCtx, u: &mut ItemUse, m: &mut Mob) -> InteractionResult {
        if !self.eaters.contains(&m.kind.spec().name) || m.owner.is_none() {
            return InteractionResult::Pass;
        }
        m.health = m.max_hp();
        c.sound_at(m.pos, self.sound, 0.8, 0.8);
        c.puff("happy", m.pos + DVec3::Y * 0.5, DVec3::splat(0.4), 5);
        if !u.creative() {
            u.shrink(1);
            if self.name == "dog_food"
                && let Some(bowl) = Stack::named("bowl", 1)
            {
                c.give(bowl);
            }
        }
        InteractionResult::Success
    }

    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        t.translatable(&format!("tooltip.farmersdelight.{}.when_feeding", self.name), GRAY);
        for (n, amp) in self.effects {
            let Some(e) = effect(n) else { continue };
            let after = if *amp > 0 { " II (05:00)" } else { " (05:00)" };
            t.translatable_with("%s", vec![HoverArg::Key { before: " ".into(), key: e.key(), after: after.into() }], if e.good() { BLUE } else { RED });
        }
    }
}

/// 刀（KnifeItem）：右键南瓜刻脸。切蛋糕在 [`register`] 的事件里，要赶在蛋糕自己被吃以前。
struct Knife;

impl ItemBehaviour for Knife {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        let p = hit.pos;
        if reg().block(c.get(p)).name != "pumpkin" {
            return InteractionResult::Pass;
        }
        let d = if horizontal(hit.face) { hit.face } else { opposite(from_yaw(u.player().y_rot)) };
        sound(c.edits(), p, "block.pumpkin.carve", 1.0, 1.0);
        c.set(p, face(base_vanilla("carved_pumpkin"), d));
        if let Some(seeds) = Stack::named("pumpkin_seeds", 4) {
            let v = vec(d).as_dvec3();
            let mut off = || c.random_float() as f64 * 0.02;
            let vel = DVec3::new(0.05 * v.x + off(), 0.05, 0.05 * v.z + off());
            throw(c.edits(), p.as_dvec3() + DVec3::new(0.5 + v.x * 0.65, 0.1, 0.5 + v.z * 0.65), vel, seeds);
        }
        u.hurt_and_break(1);
        InteractionResult::Success
    }
}

/// 平底锅（SkilletItem）：潜行才放下；放下的是这一口，磨损跟着。
struct Pan;

impl ItemBehaviour for Pan {
    fn use_on(&self, _: &mut BlockCtx, u: &mut ItemUse, _: Hit) -> InteractionResult {
        // Consume：不接着放方块，也不挥手
        if u.sneaking() { InteractionResult::Pass } else { InteractionResult::Consume }
    }

    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, p: IVec3, s: &Stack) {
        data::<Skillet>(c.edits(), p).damage = s.damage;
    }

    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        t.translatable("tooltip.farmersdelight.placeable_sneaking", GRAY);
    }
}

/// 绳子（RopeItem）：点着绳子就接在最底下，潜行从点到的那面接出去。
struct Rope;

impl ItemBehaviour for Rope {
    fn update_placement_context(&self, v: &BlockView, hit: &Hit, sneaking: bool, at: (IVec3, usize)) -> Option<(IVec3, usize)> {
        let rope = |q| block_name(v.get(q)) == Some("rope");
        if !rope(hit.pos) {
            return Some(at);
        }
        let d = if sneaking { hit.face } else { DOWN };
        let mut q = hit.pos + vec(d);
        while rope(q) {
            if d != DOWN {
                return None;
            }
            q += vec(d);
        }
        let there = reg().state(v.get(q));
        let free = there.flag(modapi::building::world::blocks::flag::REPLACEABLE) || v.get(q) == modapi::AIR;
        (free && (there.water() || there.fluid_amount() == 0)).then_some((q, d))
    }
}

/// 稻子（RiceItem）：种在旱地上时说一声。
struct Rice;

impl ItemBehaviour for Rice {
    fn use_on(&self, c: &mut BlockCtx, _: &mut ItemUse, hit: Hit) -> InteractionResult {
        let soil = c.get(hit.pos);
        let dry = !source(c.get(hit.pos + vec(UP)));
        if hit.face == UP && dry && (tag(soil, "substrate_overworld") || reg().block(soil).is("FarmlandBlock")) {
            say(c, "block.farmersdelight.rice.invalid_placement");
        }
        InteractionResult::Pass
    }
}

/// 烂番茄（RottenTomatoItem）：和雪球一样扔。
struct Rotten;

impl ItemBehaviour for Rotten {
    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let Some(s) = u.stack() else { return InteractionResult::Pass };
        let (pos, vel, ground) = (u.player().pos, u.player().known_movement(), u.player().on_ground);
        let from = pos + DVec3::Y * (u.player().eye_height_target() as f64 - 0.1);
        let look = u.player().look_vector().as_dvec3();
        let mut off = || (c.random_float() - c.random_float()) as f64 * 0.0172275;
        let dir = look + DVec3::new(off(), off(), off());
        let own = DVec3::new(vel.x, if ground { 0.0 } else { vel.y }, vel.z);
        let pitch = 0.4 / (c.random_float() * 0.4 + 0.8);
        c.sound_at(pos, "farmersdelight:entity.rotten_tomato.throw", 0.5, pitch);
        if let Some(one) = s.with(1) {
            c.edits().lv.throw_item(from, dir * 1.5 + own, one, 0.03, 0);
        }
        u.consume(1);
        InteractionResult::Success
    }

    fn on_projectile_hit(&self, c: &mut BlockCtx, hit: &ThrownHit) {
        c.sound_at(hit.pos, "farmersdelight:entity.rotten_tomato.hit", 1.0, 1.0);
    }
}

/// 只有一行提示的（PlaceableItem）。
struct Placeable;

impl ItemBehaviour for Placeable {
    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        t.translatable("tooltip.farmersdelight.placeable", GRAY);
    }
}

/// 喝的（按类），没写营养的也能喝。
pub fn food_props(it: &Item) -> ItemProps {
    let mut p = it.props();
    let drink = ["DrinkableItem", "FDDrinkItem", "ItemDrinkBase"].iter().any(|c| it.is(c));
    if drink && it.food.is_none() {
        p = p.food(modapi::FoodProps::of(0, 0.0).always_edible()).consume_seconds(1.6);
        if let Some(l) = &it.left {
            p = p.using_converts_to(l);
        }
    }
    if drink { p.drink() } else { p }
}

/// 刀的攻击加成：材料。
fn sharpness(name: &str) -> f32 {
    match name.strip_suffix("_knife") {
        Some("flint") => 1.0,
        Some("iron") => 2.0,
        Some("diamond") => 3.0,
        Some("netherite") => 4.0,
        _ => 0.0,
    }
}

/// 立着的告示牌配哪块贴墙的。
fn wall_of(name: &str) -> String {
    match name.strip_suffix("hanging_canvas_sign") {
        Some(dye) => format!("{dye}wall_hanging_canvas_sign"),
        None => name.replace("canvas_sign", "canvas_wall_sign"),
    }
}

/// 登记全部物品。
pub fn register(r: &mut Registrar, blocks: &[(&'static str, BlockKey)]) {
    let find = |n: &str| blocks.iter().find(|x| x.0 == n).unwrap_or_else(|| panic!("方块 {n} 不在表里")).1;
    let mut list: Vec<(&'static str, ItemKey)> = Vec::new();
    for it in &TABLE.items {
        let (name, mut p) = (it.name.as_str(), food_props(it));
        if it.is("KnifeItem") {
            p = p.attributes(0.5 + sharpness(name), -2.0);
        } else if it.is("SkilletItem") {
            p = p.attributes(5.0 + 2.0, -3.1);
        }
        // 两种都自己写了 postHurtEnemy：打一下 1 点；挖方块也是 1 点
        if it.is("KnifeItem") || it.is("SkilletItem") {
            p = p.damage_per_block(1).damage_per_attack(1);
        }
        let key = match &it.block {
            Some(b) if b.ends_with("canvas_sign") => r.standing_and_wall_block_item(name, find(b), find(&wall_of(b)), b.contains("hanging"), p),
            Some(b) => r.block_item_named(name, find(b), p),
            None => r.item(name, p),
        };
        let key = match it.classes.first().map(String::as_str) {
            Some("KnifeItem") => r.behave(key, Knife),
            Some("SkilletItem") => r.behave(key, Pan),
            Some("RopeItem") => r.behave(key, Rope),
            Some("RiceItem") => r.behave(key, Rice),
            Some("RottenTomatoItem") => r.behave(key, Rotten),
            Some("PlaceableItem") => r.behave(key, Placeable),
            Some("DogFoodItem") => r.behave(key, DOG),
            Some("HorseFeedItem") => r.behave(key, HORSE),
            _ if it.food.is_some() || it.is("ConsumableItem") => r.behave(key, Meal(it)),
            _ => key,
        };
        list.push((name, key));
    }
    tabs(r, &TABLE, NS, &list);

    r.on::<UseItemOn>(Prio::Normal, |ev, ctx| {
        let cake = tag(ev.state, "farmersdelight:drops_cake_slice") || reg().block(ev.state).name == "cake";
        if ev.cancel || !cake || !knife(ev.actor.held.clone()) {
            return;
        }
        ev.cancel = true;
        let p = ev.pos;
        ctx.cmd(Cmd::edit(move |cx| {
            cut_cake(cx.edits, p);
        }));
        ctx.cmd(Cmd::Swing { offhand: false });
    });
}

/// 创造栏，按表里的次序。
pub fn tabs(r: &mut Registrar, table: &'static crate::table::Table, ns: &str, list: &[(&'static str, ItemKey)]) {
    for (i, (tab, icon)) in table.tabs.iter().enumerate() {
        let items: Vec<_> = table.items.iter().zip(list).filter(|x| x.0.tab == Some(i)).map(|x| x.1.1.item).collect();
        let icon = icon.strip_prefix(ns).unwrap_or(icon);
        let icon = list.iter().find(|x| x.0 == icon).map_or(items[0], |x| x.1.item);
        r.creative_tab(tab, CreativeTab { title: format!("itemGroup.{tab}"), icon, items });
    }
}

/// 物品是不是一个有厚度的方块（平放在砧板上的不算）。
pub fn thick(s: &Stack) -> bool {
    s.id < ITEM_BASE && !reg().collision(s.id).is_empty() && !crate::kitchen::lies_flat(s)
}

