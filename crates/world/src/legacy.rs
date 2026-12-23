//! 老模块的新名字（openspec 变更 mod-registry，design.md D5）。
//!
//! 还没迁成模组的老模块，方块和物品的完整 id 挂回原模组的 modid 和路径；表由 `tools/方块导出/legacy_ids.py` 生成。
//! 旧名字留作短名（[`crate::blocks::Block::name`]），另外登记别名 `minecraft:<旧名字>` → 新 id。

use crate::id::Identifier;
use std::collections::HashMap;

static DATA: &str = include_str!("../data/legacy_ids.tsv");

/// 合并过的名字（design.md D5）：别名 → 合并到的 id。方块、物品两张表都登记。
pub(crate) const MERGED: &[(&str, &str)] = &[
    // 沉浸工程的铜粒并进原版的（26.3 有铜粒了）
    ("immersiveengineering:nugget_copper", "minecraft:copper_nugget"),
    // 煎蛋、牛奶瓶归农夫乐事
    ("kaleidoscope_cookery:fried_egg", "farmersdelight:fried_egg"),
    ("farmers_dislikes:fried_egg", "farmersdelight:fried_egg"),
    ("farmers_dislikes:milk_bottle", "farmersdelight:milk_bottle"),
];

/// 旧名字 → 完整 id，方块、物品各一张。
pub(crate) struct Legacy {
    pub blocks: HashMap<&'static str, Identifier>,
    pub items: HashMap<&'static str, Identifier>,
}

pub(crate) fn load() -> Legacy {
    let mut out = Legacy { blocks: HashMap::new(), items: HashMap::new() };
    for line in DATA.lines() {
        let mut f = line.split('\t');
        let (Some(kind), Some(old), Some(id)) = (f.next(), f.next(), f.next()) else { panic!("legacy_ids.tsv 坏了：{line}") };
        let id = Identifier::parse(id).unwrap_or_else(|e| panic!("legacy_ids.tsv：{e}"));
        match kind {
            "b" => out.blocks.insert(old, id),
            "i" => out.items.insert(old, id),
            _ => panic!("legacy_ids.tsv 坏了：{line}"),
        };
    }
    out
}

/// 完整 id：在表里的是老模块的，不在的是原版的 `minecraft:<名字>`。
pub(crate) fn ident(table: &HashMap<&'static str, Identifier>, name: &str) -> Identifier {
    match table.get(name) {
        Some(&id) => id,
        None => Identifier::of(crate::id::MINECRAFT, name).unwrap_or_else(|e| panic!("原版名字不合法：{e}")),
    }
}

/// 方块标签的完整名字：带 `:` 的照旧，不带的是原版的；家具模组的 `tuckable` 当初导出时丢了命名空间，补回来
/// （tools/家具导出/导出.py 把 refurbished_furniture 和 minecraft 两个命名空间的标签按路径合在了一起）。
pub(crate) fn tag_ident(t: &str) -> Identifier {
    let full = match t {
        "tuckable" => Identifier::of("refurbished_furniture", t),
        _ if t.contains(':') => Identifier::parse(t),
        _ => Identifier::of(crate::id::MINECRAFT, t),
    };
    full.unwrap_or_else(|e| panic!("标签名不合法：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::reg;

    #[test]
    fn non_vanilla_blocks_have_mod_ids() {
        // 原版的方块排在最前面，老模块从圆枝干开始（blocks.rs 的 load）
        let r = reg();
        let first = r.blocks.iter().position(|b| b.name == "oak_branch").unwrap();
        let bad: Vec<_> = r.blocks[first..].iter().filter(|b| b.ident.namespace() == crate::id::MINECRAFT).map(|b| b.name).collect();
        assert!(bad.is_empty(), "老模块的方块没在 legacy_ids.tsv 里：{bad:?}");
        assert!(r.blocks[..first].iter().all(|b| b.ident.namespace() == crate::id::MINECRAFT && b.ident.path() == b.name));
    }

    /// 物品版的 `non_vanilla_blocks_have_mod_ids`：原版物品排在前面（中间夹着一段 betteranimalsplus 的），老模块的从
    /// farmers_dislikes 的成熟堆肥开始；从那里往后没有 minecraft 命名空间的，完整 id 不重复。以后老模块加了物品却没重新
    /// 生成 legacy_ids.tsv，`ident` 会悄悄给出 `minecraft:<旧名字>`，这里会失败。
    #[test]
    fn non_vanilla_items_have_mod_ids() {
        let r = reg();
        let first = r.items.iter().position(|i| i.ident.as_str() == "farmers_dislikes:mature_compost").expect("没有 farmers_dislikes:mature_compost");
        let bad: Vec<_> = r.items[first..].iter().filter(|i| i.ident.namespace() == crate::id::MINECRAFT).map(|i| i.name).collect();
        assert!(bad.is_empty(), "老模块的物品没在 legacy_ids.tsv 里：{bad:?}");
        assert!(r.items[..first].iter().filter(|i| i.ident.namespace() == crate::id::MINECRAFT).all(|i| i.ident.path() == i.name));
        let mut seen = std::collections::HashSet::new();
        for i in &r.items {
            assert!(seen.insert(i.ident), "物品完整 id 重复：{}", i.ident);
        }
    }

    #[test]
    fn every_row_used_and_ids_unique() {
        let r = reg();
        let t = load();
        for (old, id) in &t.blocks {
            assert_eq!(r.find(old).map(|b| b.ident), Some(*id), "方块 {old}");
        }
        for (old, id) in &t.items {
            assert_eq!(r.item(old).and_then(|i| r.item_ident(i)), Some(*id), "物品 {old}");
        }
        let mut seen = std::collections::HashSet::new();
        for b in &r.blocks {
            assert!(seen.insert(b.ident), "方块完整 id 重复：{}", b.ident);
        }
    }

    #[test]
    fn old_names_and_merged_aliases() {
        let r = reg();
        assert_eq!(r.default_of("minecraft:ie_workbench"), r.default_of("immersiveengineering:workbench"));
        assert!(r.default_of("immersiveengineering:workbench").is_some());
        let egg = r.item("farmersdelight:fried_egg");
        assert!(egg.is_some());
        for a in ["fried_egg", "kaleidoscope_cookery:fried_egg", "farmers_dislikes:fried_egg"] {
            assert_eq!(r.item(a), egg, "{a}");
        }
        assert_eq!(r.item("farmers_dislikes:milk_bottle"), r.item("farmersdelight:milk_bottle"));
        assert_eq!(r.item("immersiveengineering:nugget_copper"), r.item("minecraft:copper_nugget"));
        assert!(r.item("copper_nugget").is_some());
    }

    #[test]
    fn tags_by_full_id() {
        let r = reg();
        let table = r.default_of("oak_table").unwrap();
        assert!(r.tag(table, "refurbished_furniture:tuckable"));
        assert!(!r.tag(table, "tuckable"), "不带命名空间的是 minecraft:tuckable，没有这个标签");
        let log = r.default_of("oak_log").unwrap();
        assert!(r.tag(log, "logs") && r.tag(log, "minecraft:logs") && r.tag(log, ":logs"));
        assert!(r.tag_names(log).all(|t| t.contains(':')));
    }
}
