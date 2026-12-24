//! 原版 26.3 有哪些 id（design.md D5）。`data/vanilla_ids.txt` 由 `tools/命令导出/ids.py` 导出。
//! 引擎没有的内容靠它分清"原版有、引擎还没有"和"写错了"。

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Registry {
    Block,
    Item,
    Entity,
    Particle,
    Effect,
    EntityTag,
}

impl Registry {
    const ALL: [(Registry, &'static str); 6] = [
        (Registry::Block, "block"),
        (Registry::Item, "item"),
        (Registry::Entity, "entity"),
        (Registry::Particle, "particle"),
        (Registry::Effect, "effect"),
        (Registry::EntityTag, "entity_tag"),
    ];
}

/// 完整 id `minecraft:<路径>` 是不是原版的。
pub(crate) fn vanilla(kind: Registry, id: &str) -> bool {
    static IDS: OnceLock<HashMap<Registry, HashSet<&'static str>>> = OnceLock::new();
    let ids = IDS.get_or_init(|| {
        include_str!("../../data/vanilla_ids.txt")
            .lines()
            .filter_map(|l| {
                let mut w = l.split(' ');
                let name = w.next()?;
                let kind = Registry::ALL.iter().find(|k| k.1 == name)?.0;
                Some((kind, w.collect()))
            })
            .collect()
    });
    id.strip_prefix("minecraft:").is_some_and(|p| ids.get(&kind).is_some_and(|s| s.contains(p)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::Kind;
    use crate::vitals::Effect;

    /// 引擎里算作 `minecraft:` 的生物、效果都在清单里。
    #[test]
    fn engine_content_is_listed() {
        for k in Kind::all() {
            let id = super::super::entity::kind_id(k);
            assert!(!id.starts_with("minecraft:") || vanilla(Registry::Entity, &id), "{id} 不在原版实体清单里");
        }
        for n in ["speed", "slowness", "bad_omen", "night_vision"] {
            assert!(Effect::parse(n).is_some() && vanilla(Registry::Effect, &format!("minecraft:{n}")), "{n}");
        }
        assert!(vanilla(Registry::Entity, "minecraft:item_display"));
        assert!(!vanilla(Registry::Entity, "minecraft:nosuch") && !vanilla(Registry::Entity, "pig"));
    }
}
