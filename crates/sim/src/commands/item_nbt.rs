//! 物品的 NBT（`ItemStack.CODEC`）：`{id, count, components}`（openspec 变更 commands-entity-data design.md D3、D5）。
//! 组件这一步只认引擎已有的两样：`minecraft:damage`、`minecraft:custom_name`；别的忽略。

use super::entities::flat;
use super::nbt::{Compound, Tag};
use crate::item::{Stack, title_id, title_text};
use world::blocks::reg;

/// 读一个物品；引擎没有这种物品、个数不对是 None（`ItemStack.EMPTY`）。
pub(crate) fn read(c: &Compound) -> Option<Stack> {
    let id = reg().item(&super::full_id(c.get("id")?.as_str()?))?;
    let count = match c.get("count") {
        None => 1,
        Some(t) => t.as_f64()? as i32,
    };
    // ExtraCodecs.intRange(1, 99)
    if !(1..=99).contains(&count) {
        return None;
    }
    let mut s = Stack::new(id, count as u8);
    if let Some(Tag::Compound(comps)) = c.get("components") {
        if let Some(d) = comps.get("minecraft:damage").and_then(Tag::as_f64) {
            s.damage = (d.max(0.0) as u16).min(s.durability().saturating_sub(1));
        }
        if let Some(t) = comps.get("minecraft:custom_name") {
            let mut name = (String::new(), None);
            flat(t, &mut name);
            s.title = title_id(&name.0);
        }
    }
    Some(s)
}

pub(crate) fn write(s: &Stack) -> Compound {
    let id = reg().item_ident(s.id).map_or(String::new(), |i| i.as_str().to_string());
    let mut c = Compound::from([("id".to_string(), Tag::String(id)), ("count".to_string(), Tag::Int(s.count as i32))]);
    let mut comps = Compound::new();
    if s.damage > 0 {
        comps.insert("minecraft:damage".into(), Tag::Int(s.damage as i32));
    }
    if s.title != 0 {
        comps.insert("minecraft:custom_name".into(), Tag::String(title_text(s.title).to_string()));
    }
    if !comps.is_empty() {
        c.insert("components".into(), Tag::Compound(comps));
    }
    c
}
