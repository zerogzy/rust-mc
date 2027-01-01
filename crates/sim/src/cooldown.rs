//! 物品的冷却，照 26.3 `ItemCooldowns`：按组记，玩家每刻走一下，不存档。
//!
//! 服务端告诉本人的包在 `server::sync::own`；客户端照包记，自己也走刻。

use crate::commands::nbt::Tag;
use crate::item::Stack;
use std::collections::BTreeMap;

/// 一组冷却从哪一刻到哪一刻（[`ItemCooldowns`] 自己的刻数）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cooldown {
    pub start: i32,
    pub end: i32,
}

#[derive(Clone, Debug, Default)]
pub struct ItemCooldowns {
    now: i32,
    groups: BTreeMap<String, Cooldown>,
}

impl ItemCooldowns {
    /// 哪一组：组件 `use_cooldown` 写了 `cooldown_group` 就照它，没写是物品自己的 id。
    pub fn group(s: &Stack) -> String {
        let own = crate::components::get(s, "minecraft:use_cooldown").and_then(|t| t.as_compound()?.get("cooldown_group").and_then(Tag::as_str).map(str::to_owned));
        let id = own.unwrap_or_else(|| s.name().to_owned());
        if id.contains(':') { id } else { format!("minecraft:{id}") }
    }

    pub fn is_on_cooldown(&self, s: &Stack) -> bool {
        self.percent(s, 0.0) > 0.0
    }

    /// 还剩几分之几（`getCooldownPercent`）；`partial` 是这一刻走了多少。
    pub fn percent(&self, s: &Stack, partial: f32) -> f32 {
        if self.groups.is_empty() {
            return 0.0;
        }
        self.groups.get(&Self::group(s)).map_or(0.0, |c| ((c.end as f32 - (self.now as f32 + partial)) / (c.end - c.start) as f32).clamp(0.0, 1.0))
    }

    pub fn tick(&mut self) {
        self.now = self.now.wrapping_add(1);
        let now = self.now;
        self.groups.retain(|_, c| c.end > now);
    }

    /// `addCooldown(ItemStack, int)`。
    pub fn add(&mut self, s: &Stack, ticks: i32) {
        self.add_group(Self::group(s), ticks);
    }

    /// 0 刻和负数等于没有冷却。
    pub fn add_group(&mut self, group: String, ticks: i32) {
        if ticks > 0 {
            self.groups.insert(group, Cooldown { start: self.now, end: self.now.saturating_add(ticks) });
        } else {
            self.remove(&group);
        }
    }

    pub fn remove(&mut self, group: &str) {
        self.groups.remove(group);
    }

    pub fn groups(&self) -> &BTreeMap<String, Cooldown> {
        &self.groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str) -> Stack {
        Stack::named(name, 1).unwrap()
    }

    #[test]
    fn runs_out_after_its_ticks() {
        let (mut c, s) = (ItemCooldowns::default(), stack("stick"));
        c.add(&s, 100);
        assert_eq!((c.percent(&s, 0.0), c.percent(&s, 0.5)), (1.0, 0.995));
        for n in 1..100 {
            c.tick();
            assert!(c.is_on_cooldown(&s), "第 {n} 刻");
        }
        assert_eq!(c.percent(&s, 0.0), 0.01);
        c.tick();
        assert!(!c.is_on_cooldown(&s) && c.groups().is_empty());
    }

    #[test]
    fn groups_come_from_the_component_or_the_item() {
        let own = Stack { comps: crate::components::load(r#"{"minecraft:use_cooldown":{seconds:1.0f,cooldown_group:"minecraft:wand"}}"#), ..stack("stick") };
        assert_eq!((ItemCooldowns::group(&stack("stick")), ItemCooldowns::group(&own)), ("minecraft:stick".into(), "minecraft:wand".into()));
        let mut c = ItemCooldowns::default();
        c.add(&own, 5);
        assert!(c.is_on_cooldown(&own) && !c.is_on_cooldown(&stack("stick")));
    }

    #[test]
    fn a_new_one_replaces_the_old() {
        let (mut c, s) = (ItemCooldowns::default(), stack("stick"));
        c.add(&s, 100);
        c.tick();
        c.add(&s, 2);
        assert_eq!(c.percent(&s, 0.0), 1.0);
        c.add(&s, 0);
        assert!(!c.is_on_cooldown(&s));
    }
}
