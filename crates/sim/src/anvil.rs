//! 铁砧的规则（AnvilMenu.createResult）：界面和模组共用。

use crate::item::{Name, Slot, Stack};
use crate::rules::rules;
use world::BlockId;
use world::blocks::reg;

/// 发来的名字（`AnvilMenu.validateName`）：去掉不许有的字符；还超过 50 个 UTF-16 单位的不要，铁砧上的名字不变。
pub fn typed_name(name: &str) -> Option<String> {
    let name: String = name.chars().filter(|&c| crate::text::is_allowed_chat_character(c)).collect();
    (name.encode_utf16().count() <= 50).then_some(name)
}

/// 铁砧：修、改名，或者一起（AnvilMenu.createResult；没有经验，所以不花钱）。typed 空着 = 去掉名字。
pub fn forge(a: Slot, b: Slot, typed: &str, plain: &str) -> (Slot, u8) {
    let Some(s) = a else { return (None, 0) };
    let typed = if s.title().is_empty() && typed == plain { "" } else { typed };
    let title = if typed.trim().is_empty() { Name::default() } else { Name::new(typed) };
    let (fixed, n) = match &b {
        None => (s.clone(), 0),
        Some(b) => match repair(&s, b) {
            (Some(f), n) => (f, n),
            _ if s.id == b.id && s.durability() > 0 => (s.clone(), 1),
            _ => return (None, 0),
        },
    };
    let out = fixed.with_title(title);
    ((out != s).then_some(out), n)
}

/// 这件东西拿什么材料修：标签或者物品名。
fn material(name: &str) -> Option<&'static str> {
    Some(match name.split('_').next().unwrap_or("") {
        "wooden" => "planks",
        "stone" => "stone_tool_materials",
        "iron" => "iron_ingot",
        "golden" => "gold_ingot",
        "copper" => "copper_ingot",
        "diamond" => "diamond",
        "netherite" => "netherite_ingot",
        "elytra" => "phantom_membrane",
        _ if name == "shield" => "planks",
        _ => return None,
    })
}

/// 第二格的物品能否作为第一格的修理材料（ItemStack.isValidRepairItem）。
pub fn is_valid_repair_item(_s: &Stack, _with: &Stack) -> bool {
    todo!()
}

pub fn materials(s: &Stack) -> Vec<BlockId> {
    let Some(of) = material(s.name()) else { return vec![] };
    let l = rules().tag(of);
    if l.is_empty() { reg().item(of).into_iter().collect() } else { l.to_vec() }
}

/// 铁砧：两件一样的工具合起来（多给 12%），或者用材料一次修四分之一。返回 (修好的, 用掉几个材料)。
fn repair(a: &Stack, b: &Stack) -> (Slot, u8) {
    let max = a.durability();
    if max == 0 || a.damage == 0 {
        return (None, 0);
    }
    if a.id == b.id {
        let left = (max - a.damage) as u32 + (max - b.damage) as u32 + max as u32 * 12 / 100;
        return (Some(Stack { damage: (max as u32).saturating_sub(left) as u16, ..a.clone() }), 1);
    }
    let Some(of) = material(a.name()) else { return (None, 0) };
    if b.name() != of && !rules().tag(of).contains(&b.id) {
        return (None, 0);
    }
    let (mut damage, mut n) = (a.damage, 0);
    while damage > 0 && n < b.count {
        damage -= damage.min(max / 4);
        n += 1;
    }
    (Some(Stack { damage, ..a.clone() }), n)
}
