//! 物品的 NBT（`ItemStack.CODEC`）：`{id, count, components}`（openspec 变更 commands-entity-data design.md D3、D5，
//! commands-items design.md D1）。

use super::nbt::{Compound, Tag};
use crate::components::{self, Patch};
use crate::item::Stack;
use world::blocks::reg;

/// 读一个物品；引擎没有这种物品、个数不对是 None（`ItemStack.EMPTY`）。
/// 不认识的、写错的组件丢掉，别的留着（`resultOrPartial`）。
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
    if let Some(Tag::Compound(c)) = c.get("components") {
        components::apply(&mut s, &patch(c));
        let max = components::get(&s, "minecraft:max_damage").map_or(0, |t| t.as_i64().min(u16::MAX as i64) as u16);
        s.damage = s.damage.min(max.saturating_sub(1));
    }
    Some(s)
}

/// `DataComponentPatch.CODEC`：`{组件: 值, "!组件": {}}`。
pub(crate) fn patch(c: &Compound) -> Patch {
    let one = |(k, v): (&String, &Tag)| {
        let (id, value) = match k.strip_prefix('!') {
            Some(k) => (super::full_id(k), None),
            None => {
                let id = super::full_id(k);
                let v = match components::check_kept(&id, v.clone()) {
                    Ok(v) => v,
                    // 登记它的模组没装：原样留着，装回来还在（vanilla-extra-potions design.md D2）
                    Err(_) if id == crate::alchemy::POTION_CONTENTS => v.clone(),
                    Err(_) => return None,
                };
                (id, Some(v))
            }
        };
        components::is_component(&id).then_some((id, value))
    };
    c.iter().filter_map(one).collect()
}

pub(crate) fn write(s: &Stack) -> Compound {
    let id = reg().item_ident(s.id).map_or(String::new(), |i| i.as_str().to_string());
    let mut c = Compound::from([("id".to_string(), Tag::String(id)), ("count".to_string(), Tag::Int(s.count as i32))]);
    let comps = write_patch(&components::of_stack(s));
    if !comps.is_empty() {
        c.insert("components".into(), Tag::Compound(comps));
    }
    c
}

pub(crate) fn write_patch(p: &Patch) -> Compound {
    p.iter().map(|(k, v)| v.as_ref().map_or_else(|| (format!("!{k}"), Tag::compound()), |v| (k.clone(), v.clone()))).collect()
}
