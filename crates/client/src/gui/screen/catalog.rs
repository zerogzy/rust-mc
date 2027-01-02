//! 移植 Horizon 833aa39ae crates/horizon-client/src/creative/catalog.rs 的 append_unique_stacks、
//! crates/horizon-client/src/game/interface/creative_screen.rs 的分类构建与缓存、
//! crates/horizon-client/src/game/native_hooks/build_creative_mode_tab_contents.rs 的逐页调用。
//! 改动：复用注册表和 ClientBus，按 26.3 分分类与搜索两份。栈有完整哈希，统一数量后直接入集合。
use super::*;
use modapi::client::creative::BuildCreativeModeTabContentsEvent as Build;
use modapi::client::event::ClientBus;
use std::collections::HashSet;
use world::Identifier;

const VANILLA: [&str; 10] = [
    "minecraft:building_blocks", "minecraft:colored_blocks", "minecraft:natural_blocks", "minecraft:functional_blocks",
    "minecraft:redstone_blocks", "minecraft:tools_and_utilities", "minecraft:combat", "minecraft:food_and_drinks",
    "minecraft:ingredients", "minecraft:spawn_eggs",
];

#[derive(Default)]
struct Entries {
    parent: Vec<Stack>,
    search: Vec<Stack>,
}

pub(super) struct Catalog {
    pub(super) order: Vec<usize>,
    tabs: Vec<Entries>,
    search: Vec<Stack>,
}

fn unique(items: &mut Vec<Stack>) {
    let mut seen = HashSet::with_capacity(items.len());
    items.retain(|s| {
        let mut key = s.clone();
        key.count = 1;
        seen.insert(key)
    });
}

impl Catalog {
    pub(super) fn build(hooks: &Hooks, enchantments: &sim::enchantment::Enchantments) -> Self {
        let bus = ClientBus::of(hooks);
        let mut tabs = Vec::with_capacity(reg().tabs.len());
        let mut order = Vec::new();
        let mut search = Vec::new();
        let book = reg().item(sim::enchantment::ENCHANTED_BOOK);
        for i in 0..reg().tabs.len() {
            let tab = Tab::Items(i);
            let mut entries = Entries::default();
            for id in tab.items() {
                if Some(id) == book {
                    for e in enchantments.iter() {
                        for level in 1..=e.max_level {
                            if let Some(stack) = sim::enchantment::create_book(&e.id, level) {
                                if level == e.max_level {
                                    entries.parent.push(stack.clone());
                                }
                                entries.search.push(stack);
                            }
                        }
                    }
                } else {
                    let stacks = if sim::item::name(id) == "blueprint" {
                        sim::tech::workbench::categories().into_iter().filter_map(sim::tech::workbench::blueprint).collect()
                    } else {
                        sim::item_behavior::of(id).and_then(|b| b.creative_stacks(id)).unwrap_or_else(|| vec![Stack::new(id, 1)])
                    };
                    entries.parent.extend_from_slice(&stacks);
                    entries.search.extend(stacks);
                }
            }
            unique(&mut entries.parent);
            unique(&mut entries.search);
            if bus.has::<Build>() && let Some(key) = tab.own().map(|t| t.id).or_else(|| VANILLA.get(i).and_then(|s| Identifier::parse(s).ok())) {
                let mut event = Build::new(key, entries.parent, entries.search);
                bus.fire::<Build>(&mut event);
                (entries.parent, entries.search) = event.into_entries();
            }
            if !entries.parent.is_empty() {
                order.push(i);
            }
            search.extend_from_slice(&entries.search);
            tabs.push(entries);
        }
        unique(&mut search);
        Self { order, tabs, search }
    }

    pub(super) fn contains(&self, index: usize, stack: &Stack) -> bool {
        self.tabs[index].search.iter().any(|s| stack.same(s))
    }

    pub(super) fn stacks(&self, tab: Tab) -> &[Stack] {
        match tab {
            Tab::Items(i) => &self.tabs[i].parent,
            Tab::Search => &self.search,
            Tab::Inventory => &[],
        }
    }
}
