//! 物品的属性修饰符写在提示框里的那几行：「在主手时：」「7 攻击伤害」（原版 26.3 `world/item/component/ItemAttributeModifiers`、
//! `ItemStack.addAttributeTooltips`），也显示附魔给的修饰符。
//! 写在组件里的修饰符会加到穿着、拿着物品的人身上（`LivingEntity.collectEquipmentChanges`）。

use crate::attribute::Attribute;
use crate::commands::full_id;
use crate::commands::nbt::{Compound, Tag};
use crate::components::{get, patch};
use crate::enchantment::{ENCHANTMENTS, Enchantment, Enchantments, read};
use crate::item::{Slot, Stack};
use crate::mob::attributes::{AttributeModifier, ModifierOperation};
use crate::mob::monster::EquipmentSlot;
use std::sync::Arc;
use world::Identifier;
use world::blocks::Item;

pub(crate) const KEY: &str = "minecraft:attribute_modifiers";
const ATTACK_DAMAGE: &str = "minecraft:attack_damage";
const ATTACK_SPEED: &str = "minecraft:attack_speed";
/// 客户端玩家的基础攻击伤害（`Player.createAttributes`）。服务端改了也不告诉客户端，提示框一直用它。
const BASE_DAMAGE: f64 = 1.0;

/// `EquipmentSlotGroup.values()`。
const GROUPS: [&str; 11] = ["any", "mainhand", "offhand", "hand", "feet", "legs", "chest", "head", "armor", "body", "saddle"];

const GRAY: u32 = 0xAAAAAA;
const DARK_GREEN: u32 = 0x00AA00;
const BLUE: u32 = 0x5555FF;
const RED: u32 = 0xFF5555;

/// 模组物品默认的修饰符，照它登记的武器、护甲数值写（`ToolMaterial` 的工具属性、`ArmorMaterial.createAttributes`）。
/// 护甲数值全是 0 的是只占那一格的东西（护目镜），没有修饰符。
pub(crate) fn of_item(item: &Item) -> Option<Tag> {
    let one = |attribute: &str, id: &str, amount: f64, slot: &str| {
        let word = |s: &str| Tag::String(s.to_string());
        Tag::Compound(Compound::from([
            ("type".to_string(), word(attribute)),
            ("id".to_string(), word(id)),
            ("amount".to_string(), Tag::Double(amount)),
            ("operation".to_string(), word("add_value")),
            ("slot".to_string(), word(slot)),
        ]))
    };
    let mut out = Vec::new();
    if let Some((damage, speed)) = item.weapon {
        out.push(one(ATTACK_DAMAGE, "minecraft:base_attack_damage", damage as f64 - 1.0, "mainhand"));
        out.push(one(ATTACK_SPEED, "minecraft:base_attack_speed", speed as f64 - 4.0, "mainhand"));
    }
    if let Some(a) = &item.armor
        && [a.defense, a.toughness, a.knockback_resistance].iter().any(|v| *v > 0.0)
        && let Some((slot, id)) = [("feet", "boots"), ("legs", "leggings"), ("chest", "chestplate"), ("head", "helmet")].get(a.slot)
    {
        let id = format!("minecraft:armor.{id}");
        out.push(one("minecraft:armor", &id, a.defense as f64, slot));
        out.push(one("minecraft:armor_toughness", &id, a.toughness as f64, slot));
        if a.knockback_resistance > 0.0 {
            out.push(one("minecraft:knockback_resistance", &id, a.knockback_resistance as f64, slot));
        }
    }
    (!out.is_empty()).then_some(Tag::List(out))
}

/// 物品默认的武器、护甲数值还算不算：自己写了修饰符组件的（战利品表、命令写的，或者去掉了）不算，坏了的也不算。
pub fn has_defaults(s: &Stack) -> bool {
    !(!s.comps.is_empty() && patch(&s.comps).contains_key(KEY)) && !broken(s)
}

/// 耐久掉光了还没碎（`ItemStack.isBroken`；命令给得出来）：什么修饰符都不起作用。
fn broken(s: &Stack) -> bool {
    s.damaged() && s.damage >= s.durability()
}

/// 主手拿着这一叠，物品默认的伤害、攻击速度（[`crate::item::weapon`]）；默认的不算时和空手一样，自己写的那些由 [`changes`] 加。
pub fn weapon(s: Option<&Stack>) -> (f32, f32) {
    crate::item::weapon(s.filter(|s| has_defaults(s)).map_or("", |s| s.name()))
}

/// 这一叠自己写的修饰符里，放在 `slot` 时起作用的（`ItemAttributeModifiers.forEach`）。
fn own(s: &Stack, slot: EquipmentSlot) -> Vec<(Attribute, AttributeModifier)> {
    if s.comps.is_empty() {
        return Vec::new();
    }
    let Some(Some(Tag::List(all))) = patch(&s.comps).get(KEY) else { return Vec::new() };
    let one = |t: &Tag| {
        let m = t.as_compound()?;
        let word = |k: &str| m.get(k).and_then(Tag::as_str);
        if !crate::enchantment_helper::fits(word("slot").unwrap_or("any"), slot) {
            return None;
        }
        let (id, amount, operation) = (Identifier::parse(word("id")?).ok()?, m.get("amount")?.as_f64()?, ModifierOperation::named(word("operation")?)?);
        Some((Attribute::from_id(&full_id(word("type")?))?, AttributeModifier { id, amount, operation }))
    };
    all.iter().filter_map(one).collect()
}

/// 要去掉的修饰符。
pub type Gone = Vec<(Attribute, Identifier)>;
/// 要加上的修饰符。
pub type Added = Vec<(Attribute, AttributeModifier)>;

/// 六个装备格（按 [`EquipmentSlot::ALL`]）从 `was` 换成 `now`，物品自己写的修饰符要去掉哪些、再加上哪些。
/// 一格一格换，按名字去掉：两格的名字一样时只算一个，拿走一格的，另一格的也没了，要等那一格也变了才回来（原版也这样）。
pub fn changes(was: &[Slot; 6], now: &[Slot; 6]) -> (Gone, Added) {
    let (mut gone, mut added) = (Vec::new(), Vec::new());
    for (k, slot) in EquipmentSlot::ALL.into_iter().enumerate().filter(|(k, _)| was[*k] != now[*k]) {
        gone.extend(was[k].iter().flat_map(|s| own(s, slot)).map(|(a, m)| (a, m.id)));
        added.extend(now[k].iter().filter(|s| !broken(s)).flat_map(|s| own(s, slot)));
    }
    (gone, added)
}

/// 提示框里这一叠的修饰符那几行：(字, 颜色)，物品自己的在前，附魔给的（效率的挖掘效率）在后。`base_speed` 是玩家的基础攻击速度，
/// `all` 是这个世界的附魔。附魔书存着的附魔不算。几种附魔都给的，原版的先后看哈希表，这里按 id。
pub fn lines(s: &Stack, base_speed: f64, all: &Enchantments, tr: &dyn Fn(&str, &[String]) -> String) -> Vec<(String, u32)> {
    if !crate::components::shown(s, KEY) {
        return Vec::new();
    }
    let own = match get(s, KEY) {
        Some(Tag::List(own)) => own,
        _ => Vec::new(),
    };
    let enchanted: Vec<_> = read(s, ENCHANTMENTS).into_iter().filter_map(|(id, level)| Some((all.get(&id)?, level))).collect();
    rows(&own, &enchanted, base_speed, tr)
}

/// `ItemStack.addAttributeTooltips`：一组格子一段，标题写一次。附魔的看它的 `slots` 里有没有写着这一组
/// （`EnchantmentHelper.forEachModifier`），写着 `armor` 的不会拆成四格。
fn rows(own: &[Tag], enchanted: &[(&Arc<Enchantment>, i32)], base_speed: f64, tr: &dyn Fn(&str, &[String]) -> String) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for group in GROUPS {
        let mut first = true;
        let mut title = |out: &mut Vec<_>| {
            if std::mem::take(&mut first) {
                out.push((String::new(), GRAY));
                out.push((tr(&format!("item.modifiers.{group}"), &[]), GRAY));
            }
        };
        for m in own.iter().filter_map(Tag::as_compound) {
            let word = |k: &str| m.get(k).and_then(Tag::as_str);
            let display = m.get("display").and_then(Tag::as_compound);
            let kind = display.and_then(|d| d.get("type")).and_then(Tag::as_str).map(full_id);
            if word("slot").unwrap_or("any") != group || kind.as_deref() == Some("minecraft:hidden") {
                continue;
            }
            title(&mut out);
            if kind.as_deref() == Some("minecraft:override") {
                if let Some(text) = display.and_then(|d| d.get("value")) {
                    let (text, color) = crate::components::show(text, tr);
                    out.push((text, color.unwrap_or(0xFFFFFF)));
                }
                continue;
            }
            let (Some(attribute), Some(amount), Some(op)) = (word("type"), m.get("amount").and_then(Tag::as_f64), word("operation").and_then(ModifierOperation::named)) else { continue };
            out.extend(line(&full_id(attribute), &full_id(word("id").unwrap_or_default()), amount, op, base_speed, tr));
        }
        for (e, level) in enchanted.iter().filter(|(e, _)| e.slots.iter().any(|s| s == group)) {
            for m in &e.works.attributes {
                title(&mut out);
                let Some(op) = ModifierOperation::named(&m.operation) else { continue };
                // EnchantmentAttributeEffect.idForSlot：名字后面接着格子，不会是武器自己的那两个
                out.extend(line(&m.attribute, &format!("{}/{group}", m.id), (m.amount)(*level) as f64, op, base_speed, tr));
            }
        }
    }
    out
}

/// `ItemAttributeModifiers.Display.Default.apply`：武器自己的伤害、速度加上玩家的基础值，写深绿的总数；别的写加减多少。
fn line(attribute: &str, id: &str, amount: f64, op: ModifierOperation, base_speed: f64, tr: &dyn Fn(&str, &[String]) -> String) -> Option<(String, u32)> {
    let base = match id {
        "minecraft:base_attack_damage" => Some(BASE_DAMAGE),
        "minecraft:base_attack_speed" => Some(base_speed),
        _ => None,
    };
    let amount = amount + base.unwrap_or(0.0);
    let scale = match op {
        ModifierOperation::AddValue if attribute == "minecraft:knockback_resistance" => 10.0,
        ModifierOperation::AddValue => 1.0,
        _ => 100.0,
    };
    let name = tr(&format!("attribute.name.{}", attribute.split_once(':').map_or(attribute, |a| a.1)), &[]);
    let say = |kind: &str, v: f64| tr(&format!("attribute.modifier.{kind}.{}", op as u8), &[number(v * scale), name.clone()]);
    if base.is_some() {
        return Some((format!(" {}", say("equals", amount)), DARK_GREEN));
    }
    if amount == 0.0 {
        return None;
    }
    Some(if amount > 0.0 { (say("plus", amount), color(attribute, true)) } else { (say("take", -amount), color(attribute, false)) })
}

/// `Attribute.Sentiment.getStyle`：好的变多是蓝的，变少是红的；坏的反过来；说不上好坏的是灰的。
fn color(attribute: &str, more: bool) -> u32 {
    match attribute {
        "minecraft:gravity" | "minecraft:scale" | "minecraft:waypoint_transmit_range" | "minecraft:waypoint_receive_range" => GRAY,
        "minecraft:burning_time" | "minecraft:fall_damage_multiplier" => if more { RED } else { BLUE },
        _ => if more { BLUE } else { RED },
    }
}

/// `new DecimalFormat("#.##")`：最多两位小数，末尾的 0 不写，正好一半的取偶数。
fn number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{Comps, Patch};

    fn words(k: &str, a: &[String]) -> String {
        if a.is_empty() { k.to_string() } else { format!("{k}({})", a.join(", ")) }
    }

    fn stack(name: &str) -> Stack {
        Stack::named(name, 1).unwrap_or_else(|| panic!("没有 {name}"))
    }

    fn of(s: &Stack) -> Vec<(String, u32)> {
        lines(s, 4.0, &Enchantments::default(), &words)
    }

    /// 26.3 的这种物品默认的那几行。引擎没有的物品（下界合金的、盔甲）也查得到。
    fn default(name: &str) -> Vec<(String, u32)> {
        match crate::components::default_named(&format!("minecraft:{name}"), KEY) {
            Some(Tag::List(all)) => rows(&all, &[], 4.0, &words),
            t => panic!("{name}：{t:?}"),
        }
    }

    fn with(name: &str, key: &str, value: &str) -> Stack {
        let v = crate::components::of_json(&serde_json::from_str(value).unwrap());
        Stack { comps: Comps::new(Patch::from([(key.to_string(), Some(v))])), ..stack(name) }
    }

    fn weapon(damage: &str, speed: &str) -> Vec<(String, u32)> {
        vec![
            (String::new(), GRAY),
            ("item.modifiers.mainhand".into(), GRAY),
            (format!(" attribute.modifier.equals.0({damage}, attribute.name.attack_damage)"), DARK_GREEN),
            (format!(" attribute.modifier.equals.0({speed}, attribute.name.attack_speed)"), DARK_GREEN),
        ]
    }

    /// 数值照 26.3 `Items.java`、`ToolMaterial.java` 算。
    #[test]
    fn tools_show_damage_and_speed() {
        for (name, damage, speed) in [
            ("wooden_sword", "4", "1.6"),
            ("diamond_sword", "7", "1.6"),
            ("netherite_axe", "10", "1"),
            ("iron_axe", "9", "0.9"),
            ("stone_pickaxe", "3", "1.2"),
            ("iron_shovel", "4.5", "1"),
            ("golden_hoe", "1", "1"),
            ("diamond_hoe", "1", "4"),
            ("netherite_hoe", "1", "4"),
        ] {
            assert_eq!(default(name), weapon(damage, speed), "{name}");
        }
        assert_eq!(of(&stack("diamond_sword")), weapon("7", "1.6"), "拿着的一叠也一样");
        assert_eq!(of(&stack("stone")), []);
        assert_eq!(lines(&stack("iron_sword"), 10.0, &Enchantments::default(), &words)[3], weapon("6", "7.6")[3], "改了玩家的基础攻击速度");
    }

    /// 打架用的数值（`item::weapon_of`）和从 26.3 导出的默认组件一样。
    #[test]
    fn combat_values_match_the_exported_ones() {
        for mat in ["wooden", "golden", "stone", "copper", "iron", "diamond", "netherite"] {
            for tool in ["sword", "axe", "pickaxe", "shovel", "hoe"] {
                let name = format!("{mat}_{tool}");
                let (damage, speed) = crate::item::weapon_of(&name).unwrap_or_else(|| panic!("{name} 应是武器"));
                assert_eq!(default(&name), weapon(&number(damage as f64), &number(speed as f64)), "{name}");
            }
        }
        assert_eq!(crate::item::weapon_of("stone"), None);
    }

    #[test]
    fn armor_shows_its_slot() {
        let plus = |n: &str, k: &str| (format!("attribute.modifier.plus.0({n}, attribute.name.{k})"), BLUE);
        let head = |slot: &str| [(String::new(), GRAY), (format!("item.modifiers.{slot}"), GRAY)];
        assert_eq!(default("iron_chestplate"), [&head("chest")[..], &[plus("6", "armor")]].concat());
        let boots = [plus("3", "armor"), plus("3", "armor_toughness"), plus("1", "knockback_resistance")];
        assert_eq!(default("netherite_boots"), [&head("feet")[..], &boots].concat());
        assert_eq!(of(&stack("carved_pumpkin")), [], "只有不显示的修饰符，标题也不写");
    }

    #[test]
    fn patches_and_hiding() {
        let list = r#"[
            {"type":"attack_damage","id":"rmc:a","amount":-0.125,"operation":"add_multiplied_base","slot":"offhand"},
            {"type":"minecraft:burning_time","id":"rmc:b","amount":2,"operation":"add_value"},
            {"type":"minecraft:scale","id":"rmc:c","amount":0.5,"operation":"add_multiplied_total"},
            {"type":"minecraft:luck","id":"rmc:d","amount":0,"operation":"add_value","slot":"offhand"},
            {"type":"minecraft:luck","id":"rmc:e","amount":1,"operation":"add_value","slot":"legs","display":{"type":"hidden"}},
            {"type":"minecraft:luck","id":"rmc:f","amount":1,"operation":"add_value","slot":"head","display":{"type":"override","value":"own"}}
        ]"#;
        let want = [
            ("", GRAY),
            ("item.modifiers.any", GRAY),
            ("attribute.modifier.plus.0(2, attribute.name.burning_time)", RED),
            ("attribute.modifier.plus.2(50, attribute.name.scale)", GRAY),
            ("", GRAY),
            ("item.modifiers.offhand", GRAY),
            ("attribute.modifier.take.1(12.5, attribute.name.attack_damage)", RED),
            ("", GRAY),
            ("item.modifiers.head", GRAY),
            ("own", 0xFFFFFF),
        ];
        assert_eq!(of(&with("iron_sword", KEY, list)), want.map(|(s, c)| (s.to_string(), c)));
        for hide in [r#"{"hide_tooltip":true}"#, r#"{"hidden_components":["attribute_modifiers"]}"#] {
            assert_eq!(of(&with("iron_sword", "minecraft:tooltip_display", hide)), [], "{hide}");
        }
        assert_eq!(of(&with("iron_sword", "minecraft:tooltip_display", r#"{"hidden_components":["minecraft:lore"]}"#)).len(), 4);
    }

    /// 附魔给的属性（`EnchantmentHelper.forEachModifier`）：和物品自己的同一组的写在同一个标题下、它后面；数值照等级；
    /// 一组一组看，写着 `armor` 的单独一段。附魔是客户端从网上收到的样子。
    #[test]
    fn enchantments_add_their_own() {
        let one = |id: &str, slots: &str, effects: &str| {
            let json = format!(
                r#"{{"description":"x","supported_items":["minecraft:iron_sword"],"weight":1,"max_level":5,"anvil_cost":1,"slots":{slots},
                    "min_cost":{{"base":1,"per_level_above_first":0}},"max_cost":{{"base":2,"per_level_above_first":0}},"effects":{{{effects}}}}}"#
            );
            let e = Enchantment::from_bytes(id, json.as_bytes()).unwrap_or_else(|e| panic!("{id}：{e}"));
            Arc::new(Enchantment::from_bytes(id, &e.to_bytes()).unwrap_or_else(|e| panic!("{id} 再读一遍：{e}")))
        };
        let gives = |attribute: &str, amount: &str, op: &str| format!(r#"{{"id":"t:x","attribute":"minecraft:{attribute}","amount":{amount},"operation":"{op}"}}"#);
        let linear = r#"{"type":"minecraft:linear","base":0.15,"per_level_above_first":0.1}"#;
        let all = Enchantments::new(
            vec![
                one("t:a", r#"["mainhand"]"#, &format!(r#""minecraft:attributes":[{}]"#, gives("mining_efficiency", r#"{"type":"minecraft:levels_squared","added":1}"#, "add_value"))),
                one("t:b", r#"["armor","mainhand"]"#, &format!(r#""minecraft:attributes":[{},{}]"#, gives("burning_time", linear, "add_multiplied_base"), gives("luck", "0", "add_value"))),
                one("t:c", r#"["mainhand"]"#, r#""minecraft:damage":[]"#),
                one("t:d", r#"["head"]"#, &format!(r#""attributes":[{}],"minecraft:attributes":[{}]"#, gives("luck", "3", "add_value"), gives("luck", "0", "add_value"))),
            ],
            Default::default(),
        );
        let text = |s: &Stack| lines(s, 4.0, &all, &words);
        let title = |slot: &str| [(String::new(), GRAY), (format!("item.modifiers.{slot}"), GRAY)];
        let dig = |n: &str| (format!("attribute.modifier.plus.0({n}, attribute.name.mining_efficiency)"), BLUE);
        let burn = |n: &str| (format!("attribute.modifier.plus.1({n}, attribute.name.burning_time)"), RED);
        let sword = |list: &str| with("iron_sword", "minecraft:enchantments", list);
        assert_eq!(text(&sword(r#"{"t:a":3,"t:b":2,"t:c":1,"t:none":1}"#)), [&weapon("6", "1.6")[..], &[dig("10"), burn("25")], &title("armor"), &[burn("25")]].concat());
        assert_eq!(text(&with("stick", "minecraft:enchantments", r#"{"t:a":1}"#)), [&title("mainhand")[..], &[dig("2")]].concat(), "自己没有修饰符的");
        assert_eq!(text(&sword(r#"{"t:c":1}"#)), weapon("6", "1.6"), "不给属性的附魔");
        assert_eq!(text(&with("stick", "minecraft:enchantments", r#"{"t:d":1}"#)), title("head"), "数值是 0 的不写，标题照写；写了两遍的算后一条");
        assert_eq!(text(&with("stick", "minecraft:stored_enchantments", r#"{"t:a":1}"#)), [], "存着的不算");
        let mut hidden = crate::components::patch(&sword(r#"{"t:a":1}"#).comps).clone();
        hidden.insert("minecraft:tooltip_display".into(), Some(crate::commands::snbt::parse(r#"{hidden_components:["attribute_modifiers"]}"#).unwrap()));
        assert_eq!(text(&Stack { comps: Comps::new(hidden), ..stack("iron_sword") }), [], "藏了修饰符，附魔的也不写");
    }

    /// 提示框里：lore、修饰符、「无法破坏」这个先后（`ItemStack.addDetailsToTooltip`）。
    #[test]
    fn between_lore_and_unbreakable() {
        let text = |s: &Stack| crate::components::tooltip(s, 4.0, &Enchantments::default(), &words).into_iter().map(|l| l.0).collect::<Vec<_>>();
        let own: Vec<String> = weapon("6", "1.6").into_iter().map(|l| l.0).collect();
        assert_eq!(text(&stack("iron_sword")), own, "没有补丁的也写");
        let patch = Patch::from([("minecraft:lore".into(), Some(Tag::List(vec![Tag::String("old".into())]))), ("minecraft:unbreakable".into(), Some(Tag::Compound(Compound::new())))]);
        let s = Stack { comps: Comps::new(patch), ..stack("iron_sword") };
        assert_eq!(text(&s), [&["old".to_string()][..], &own, &["item.unbreakable".to_string()]].concat());
        // `tooltip_display` 藏起来的不写，三样各管各的
        let hide = |display: &str| {
            let mut p = crate::components::patch(&s.comps).clone();
            p.insert("minecraft:tooltip_display".into(), Some(crate::commands::snbt::parse(display).unwrap()));
            text(&Stack { comps: Comps::new(p), ..s.clone() })
        };
        assert_eq!(hide(r#"{hidden_components:["lore"]}"#), [&own[..], &["item.unbreakable".to_string()]].concat());
        assert_eq!(hide(r#"{hidden_components:["minecraft:unbreakable"]}"#), [&["old".to_string()][..], &own].concat());
        assert_eq!(hide("{hide_tooltip:true}"), [""; 0]);
    }

    #[test]
    fn mod_items_get_their_own() {
        let id = |t: Option<Tag>| match t {
            Some(Tag::List(l)) => l.iter().map(|m| {
                let c = m.as_compound().unwrap();
                let word = |k: &str| c[k].as_str().unwrap().trim_start_matches("minecraft:").to_string();
                (word("type"), word("id"), word("slot"), number(c["amount"].as_f64().unwrap()))
            }).collect::<Vec<_>>(),
            None => Vec::new(),
            t => panic!("{t:?}"),
        };
        let row = |t: &str, i: &str, s: &str, n: &str| (t.to_string(), i.to_string(), s.to_string(), n.to_string());
        let mut item = world::blocks::reg().item_of(stack("stone").id).unwrap().clone();
        assert_eq!(of_item(&item), None);
        item.weapon = Some((7.5, 0.9));
        assert_eq!(id(of_item(&item)), [row("attack_damage", "base_attack_damage", "mainhand", "6.5"), row("attack_speed", "base_attack_speed", "mainhand", "-3.1")]);
        item.weapon = None;
        let mut armor = world::blocks::ArmorProps { slot: 3, defense: 2.0, toughness: 0.0, knockback_resistance: 0.0, equip_sound: None };
        item.armor = Some(armor);
        assert_eq!(id(of_item(&item)), [row("armor", "armor.helmet", "head", "2"), row("armor_toughness", "armor.helmet", "head", "0")]);
        armor.defense = 0.0;
        item.armor = Some(armor);
        assert_eq!(of_item(&item), None, "只占那一格的");
    }

    #[test]
    fn numbers_like_decimal_format() {
        for (v, s) in [(1.5999999046325684, "1.6"), (0.5, "0.5"), (0.125, "0.12"), (0.375, "0.38"), (10.0, "10"), (100.0, "100")] {
            assert_eq!(number(v), s);
        }
    }
}
