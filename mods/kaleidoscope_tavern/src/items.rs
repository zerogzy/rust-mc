//! 物品：酒和鸡尾酒喝、放、扔，雪克杯摇，燃烧瓶，果汁桶，彩灯能挂在身上；提示和两页创造栏。

use modapi::player::Player;
use modapi::building::world::blocks::ITEM_BASE;
use modapi::{
    BlockCtx, BlockKey, Cmd, CreativeTab, DVec3, Effect, FinishUse, FoodProps, Hit, HoverArg, HoverText, IVec3, InteractionResult, ItemBehaviour, ItemKey, ItemProps, ItemUse, Level, Registrar, ReleaseUse, Slot, Stack, ThrownHit,
};

use crate::blocks::{K, kind_named};
use crate::hand::say;
use crate::shaker::{COLOR_NAMES, Mix, SLOTS, color_of, filled_slots, pour, shake, signature};
use crate::table::{Entry, Item, NS, TABLE, effect, own};
use crate::{bottles, effects, shaker};

const GRAY: u32 = 0xFFAA_AAAA;

/// 摇多久算一轮（配方那一段在 89～99 刻）；按到头也算松手。
const SHAKE: u32 = 111;

/// 一样东西名字的翻译键。
fn name_key(s: &Stack) -> String {
    let n = s.name();
    let (ns, path) = n.split_once(':').unwrap_or(("minecraft", n));
    format!("{}.{ns}.{path}", if s.id < ITEM_BASE { "block" } else { "item" })
}

/// PotionContents.addPotionTooltip：空一行，每样效果 `名字 [等级] (分:秒)`，有益、中性是蓝的，有害是红的。只列一定会有的。
fn effect_lines(t: &mut HoverText, list: &[Entry]) {
    let list: Vec<_> = list.iter().filter(|e| e.3 >= 1.0).filter_map(|e| Some((e, effect(&e.0)?))).collect();
    if !list.is_empty() {
        t.literal("", GRAY);
    }
    for (Entry(_, seconds, amp, _), e) in list {
        const ROMAN: [&str; 6] = ["", " II", " III", " IV", " V", " VI"];
        let name = HoverArg::Key { before: String::new(), key: e.key(), after: ROMAN[(*amp as usize).min(5)].into() };
        let color = if e.good() { 0xFF55_55FF } else { 0xFFFF_5555 };
        if *seconds > 1 {
            let time = HoverArg::Key { before: format!("{:02}:{:02}", seconds / 60, seconds % 60), key: String::new(), after: String::new() };
            t.translatable_with("potion.withDuration", vec![name, time], color);
        } else {
            t.translatable_with("%s", vec![name], color);
        }
    }
}

/// 一行 `§<色>` 的翻译文字，前面有不翻译的。
fn colored(t: &mut HoverText, before: String, key: String) {
    t.translatable_with("%s", vec![HoverArg::Key { before, key, after: String::new() }], GRAY);
}

/// 喝下去：每样效果照概率上身，再减一个（容器由引擎换）。
fn swallow(f: &mut FinishUse, list: &[Entry]) -> Slot {
    for e in list {
        let (roll, health) = (f.random_float(), f.player().vitals.health);
        if let Some(c) = effects::drink(e, roll, health) {
            f.cmd(c);
        }
    }
    f.consume();
    f.stack()
}

/// 潜行才放下，平时对着方块也是喝。
fn place_or_drink(u: &mut ItemUse) -> InteractionResult {
    if u.sneaking() { InteractionResult::Pass } else { u.start_consuming() }
}

/// 酒（DrinkBlockItem）。
struct Drink;

impl ItemBehaviour for Drink {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        if let Some(s) = u.stack()
            && bottles::add(c, hit.pos, s)
        {
            u.consume(1);
            return InteractionResult::Success;
        }
        place_or_drink(u)
    }

    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        let list = f.stack().map_or(&[][..], |s| bottles::entries(&s));
        swallow(f, list)
    }

    fn on_projectile_hit(&self, c: &mut BlockCtx, hit: &ThrownHit) {
        bottles::splash(c.edits(), hit);
    }

    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, p: IVec3, s: &Stack) {
        bottles::store(c, p, s);
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        if let Some(k) = color_of(s) {
            let key = |n: &str| format!("color.kaleidoscope_tavern.{n}");
            let name = HoverArg::Key { before: format!("§{k:x}"), key: key(COLOR_NAMES[k as usize]), after: String::new() };
            t.translatable_with("%s%s", vec![HoverArg::Key { before: String::new(), key: key("prefix"), after: String::new() }, name], GRAY);
        }
        let l = bottles::brew_level(s);
        if l > 0 {
            let l = HoverArg::Key { before: String::new(), key: bottles::level_key(l).into(), after: String::new() };
            t.translatable_with("tooltip.kaleidoscope_tavern.bottle_block.brew_level", vec![l], GRAY);
            effect_lines(t, bottles::entries(s));
        }
    }
}

/// 鸡尾酒（CocktailBlockItem）。
struct Cocktail;

impl ItemBehaviour for Cocktail {
    fn use_on(&self, _: &mut BlockCtx, u: &mut ItemUse, _: Hit) -> InteractionResult {
        place_or_drink(u)
    }

    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        let list = f.stack().map_or(&[][..], |s| bottles::entries(&s));
        swallow(f, list)
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        effect_lines(t, bottles::entries(s));
    }
}

/// 特调（SignatureCocktailBlockItem）：效果看放了哪三样。
struct Signature;

impl ItemBehaviour for Signature {
    fn use_on(&self, _: &mut BlockCtx, u: &mut ItemUse, _: Hit) -> InteractionResult {
        place_or_drink(u)
    }

    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        let list = f.stack().map_or_else(Vec::new, |s| signature(&Mix::of(&s)).0);
        swallow(f, &list)
    }

    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, p: IVec3, s: &Stack) {
        shaker::store(c, p, s);
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        effect_lines(t, &signature(&Mix::of(s)).0);
    }
}

/// 雪克杯（ShakerItem）：三样齐了按住摇，松手看摇了多久。
struct Shaker;

impl ItemBehaviour for Shaker {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        let Some(s) = u.stack().and_then(|s| pour(c, hit.pos, s)) else { return InteractionResult::Pass };
        u.set_stack(Some(s));
        InteractionResult::Success
    }

    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let m = u.stack().map(|s| Mix::of(&s)).unwrap_or_default();
        match filled_slots(&m) {
            _ if m.result().is_some() => InteractionResult::Pass,
            0 => InteractionResult::Pass,
            SLOTS => u.start_using(SHAKE),
            _ => {
                say(c, "message.kaleidoscope_tavern.shaker.amount_too_low");
                InteractionResult::Pass
            }
        }
    }

    fn on_use_tick(&self, _: &Stack, p: &Player, lv: &mut Level, left: u32) {
        if left.is_multiple_of(10) {
            let (v, pitch) = (0.75 + lv.float() * 0.2, 0.8 + lv.float() * 0.2);
            lv.sound_at(p.pos, "kaleidoscope_tavern:item.shaker.shaking", v, pitch);
        }
    }

    fn release_using(&self, r: &mut ReleaseUse) {
        let Some(s) = r.stack() else { return };
        let mut m = Mix::of(&s);
        let Some(out) = shake(&m, r.used()) else { return };
        m.put(SLOTS, &out);
        r.set_stack(Some(m.write(s)));
        let at = r.player().pos;
        r.lv.sound_at(at, "kaleidoscope_tavern:item.shaker.end", 1.0, 1.0);
    }

    fn update_custom_block_entity_tag(&self, c: &mut BlockCtx, p: IVec3, s: &Stack) {
        shaker::store(c, p, s);
    }

    /// 摇好了列摇出来的，没摇列三样料（有颜色的按颜色）。
    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        let slots = Mix::of(s).slots();
        if let Some(r) = &slots[SLOTS] {
            return colored(t, "▶ §7".into(), name_key(r));
        }
        for i in slots[..SLOTS].iter().flatten() {
            colored(t, format!("▶ §{:x}", color_of(i).unwrap_or(7)), name_key(i));
        }
    }
}

/// 燃烧瓶（MolotovBlockItem）：按住半秒以上松手扔出去。
struct Molotov;

impl ItemBehaviour for Molotov {
    fn use_item(&self, _: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        u.start_using(72000)
    }

    fn release_using(&self, r: &mut ReleaseUse) {
        let Some(s) = r.stack().filter(|_| r.used() >= 10) else { return };
        let (pos, vel, ground) = (r.player().pos, r.player().known_movement(), r.player().on_ground);
        let from = pos + DVec3::Y * (r.player().eye_height_target() as f64 - 0.1);
        let look = r.player().look_vector().as_dvec3();
        // Projectile.shoot：每个方向 triangle(0, 0.0172275 × 1)，速度 0.8，加上人自己的速度
        let mut off = || (r.lv.float() - r.lv.float()) as f64 * 0.0172275;
        let dir = look + DVec3::new(off(), off(), off());
        let own = DVec3::new(vel.x, if ground { 0.0 } else { vel.y }, vel.z);
        let by = r.player_id();
        r.lv.throw_item(from, dir * 0.8 + own, s, bottles::MOLOTOV, by);
        let pitch = 0.4 / (r.lv.float() * 0.4 + 0.8);
        r.lv.sound_at(pos, "entity.snowball.throw", 0.5, pitch);
        r.consume(1);
    }

    fn on_projectile_hit(&self, c: &mut BlockCtx, hit: &ThrownHit) {
        bottles::burst(c, hit.pos);
    }
}

/// 果汁桶（JuiceBucketItem）：喝下去解中毒。
struct Juice;

impl ItemBehaviour for Juice {
    fn finish_using(&self, f: &mut FinishUse) -> Slot {
        if let Some(e) = Effect::parse("poison") {
            f.cmd(Cmd::RemoveEffect(e));
        }
        f.consume();
        f.stack()
    }

    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        tip(s, t);
    }
}

/// 只有提示的（TooltipItem、TooltipBlockItem）。
struct Tip(u8);

impl ItemBehaviour for Tip {
    fn append_hover_text(&self, s: &Stack, t: &mut HoverText) {
        match self.0 {
            0 => tip(s, t),
            n => (1..=n).for_each(|i| t.translatable(&format!("tooltip.{}.{i}", s.name().replace(':', ".")), GRAY)),
        }
    }
}

fn tip(s: &Stack, t: &mut HoverText) {
    if let Some(n) = own(s) {
        t.translatable(&format!("tooltip.kaleidoscope_tavern.{n}"), GRAY);
    }
}

/// 彩灯能挂在胸口（StringLightsBlockItem.getEquipmentSlot）。
struct Lights;

impl ItemBehaviour for Lights {
    fn can_equip(&self, slot: usize) -> bool {
        // 胸甲那一格（脚、腿、胸、头从 0 数）
        slot == 2
    }
}

fn props(it: &Item) -> ItemProps {
    let mut p = ItemProps::of();
    if let Some(n) = it.stack {
        p = p.stacks_to(n);
    }
    if let Some(l) = &it.left {
        p = p.craft_remainder(l);
    }
    if let Some((n, sat, always, secs)) = it.food {
        // 表里是饱和本身，原版的系数 = 饱和 / 营养 / 2
        let f = FoodProps::of(n, sat / n as f32 / 2.0);
        p = p.food(if always { f.always_edible() } else { f }).consume_seconds(secs);
    }
    match it.name.as_str() {
        "grape" | "ice_grape" | "gold_grape" | "green_grape" => p.compostable(0.5),
        "grapevine" => p.cooking_fuel(200).compostable(0.25),
        _ => p,
    }
}

/// 登记全部物品：(名字, 键)。
pub fn register(r: &mut Registrar, blocks: &[(&'static str, BlockKey)]) -> Vec<(&'static str, ItemKey)> {
    let sip = |p: ItemProps, left: &str| p.food(FoodProps::of(0, 0.0).always_edible()).consume_seconds(1.6).drink().using_converts_to(left);
    let mut list = Vec::new();
    for it in &TABLE.items {
        let (name, mut p) = (it.name.as_str(), props(it));
        let key = if let Some(b) = &it.block {
            let k = kind_named(b);
            let cocktail = matches!(k, K::Signature | K::Glass) && name != "empty_glassware";
            if k == K::Drink {
                p = sip(p, &format!("{NS}empty_bottle"));
            } else if cocktail {
                p = sip(p, &format!("{NS}empty_glassware"));
            }
            let b = blocks.iter().find(|x| x.0 == b).unwrap_or_else(|| panic!("物品 {name} 的方块 {b} 不在表里")).1;
            let key = r.block_item_named(name, b, p);
            match k {
                K::Drink => r.behave(key, Drink),
                K::Signature => r.behave(key, Signature),
                K::Glass if cocktail => r.behave(key, Cocktail),
                K::Shaker => r.behave(key, Shaker),
                K::Lights => r.behave(key, Lights),
                _ if name == "molotov" => r.behave(key, Molotov),
                _ if name == "trellis" => r.behave(key, Tip(2)),
                _ => key,
            }
        } else if it.is("JuiceBucketItem") {
            r.item_with(name, sip(p, "minecraft:bucket"), Juice)
        } else if name == "grapevine" {
            r.item_with(name, p, Tip(3))
        } else if it.is("TooltipItem") {
            r.item_with(name, p, Tip(0))
        } else {
            r.item(name, p)
        };
        list.push((name, key));
    }
    for (i, (tab, icon)) in TABLE.tabs.iter().enumerate() {
        let items: Vec<_> = TABLE.items.iter().zip(&list).filter(|x| x.0.tab == Some(i)).map(|x| x.1.1.item).collect();
        let icon = list.iter().find(|x| x.0 == icon).map_or(items[0], |x| x.1.item);
        r.creative_tab(tab, CreativeTab { title: format!("item_group.kaleidoscope_tavern.{tab}.name"), icon, items });
    }
    list
}
