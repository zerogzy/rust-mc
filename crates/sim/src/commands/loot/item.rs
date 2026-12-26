//! 掷的过程中的一叠物品（`ItemStack`）。和 [`Stack`] 不同：个数可以很大，引擎没有的原版物品也能表示
//! （照样占权重、照样掷随机数，最后才丢掉；design.md D6）。

use crate::commands::item_test::ItemPredicate;
use crate::commands::nbt::{Compound, Tag};
use crate::commands::{full_id, item_nbt};
use crate::components::{self, Patch};
use crate::item::Stack;
use world::blocks::reg;

const CONTAINER: &str = "minecraft:container";
/// 装着物品的组件（`ContainerComponentManipulators`）。
pub(crate) const HOLDING: [&str; 3] = [CONTAINER, "minecraft:bundle_contents", "minecraft:charged_projectiles"];

#[derive(Clone, Debug)]
pub(crate) struct Item {
    /// 完整 id。
    pub id: String,
    pub count: i32,
    patch: Patch,
}

impl Item {
    pub fn new(id: &str) -> Self {
        Self { id: id.to_string(), count: 1, patch: Patch::new() }
    }

    pub fn of(s: &Stack) -> Self {
        let id = reg().item_ident(s.id).map_or_else(String::new, |i| i.as_str().to_string());
        Self { id, count: s.count as i32, patch: components::of_stack(s) }
    }

    /// 从组件里的写法（`{id, count, components}`）读。
    pub fn read(c: &Compound) -> Option<Self> {
        let count = c.get("count").map_or(1, |t| t.as_i64() as i32);
        let patch = c.get("components").and_then(Tag::as_compound).map(item_nbt::patch).unwrap_or_default();
        Some(Self { id: full_id(c.get("id")?.as_str()?), count, patch })
    }

    pub fn write(&self) -> Compound {
        let mut c = Compound::from([("id".to_string(), Tag::String(self.id.clone())), ("count".to_string(), Tag::Int(self.count))]);
        if !self.patch.is_empty() {
            c.insert("components".into(), Tag::Compound(item_nbt::write_patch(&self.patch)));
        }
        c
    }

    pub fn empty(&self) -> bool {
        self.count <= 0 || self.id == "minecraft:air"
    }

    /// 变成引擎里的一叠；空的、引擎没有的是 None。
    pub fn stack(&self) -> Option<Stack> {
        let id = reg().item(&self.id).filter(|_| !self.empty())?;
        let mut s = Stack::new(id, self.count.min(99) as u8);
        components::apply(&mut s, &self.patch);
        Some(s)
    }

    pub fn is(&self, name: &str) -> bool {
        self.id.strip_prefix("minecraft:") == Some(name)
    }

    pub fn get(&self, key: &str) -> Option<Tag> {
        match self.patch.get(key) {
            Some(v) => v.clone(),
            None => components::default_named(&self.id, key),
        }
    }

    pub fn int(&self, key: &str) -> Option<i32> {
        self.get(key).map(|t| t.as_i64() as i32)
    }

    /// `ItemStack.set`；None 是去掉。和默认一样的不留在补丁里。
    pub fn set(&mut self, key: &str, v: Option<Tag>) {
        let own = components::default_named(&self.id, key);
        let same = match (&v, &own) {
            (Some(a), Some(b)) => components::equal(a, b),
            (None, None) => true,
            _ => false,
        };
        if same {
            self.patch.remove(key);
        } else {
            self.patch.insert(key.to_string(), v);
        }
    }

    /// 改一个装着几项的组件；没有的当空的。
    pub fn edit(&mut self, key: &str, f: impl FnOnce(&mut Compound)) {
        let mut c = match self.get(key) {
            Some(Tag::Compound(c)) => c,
            _ => Compound::new(),
        };
        f(&mut c);
        self.set(key, Some(Tag::Compound(c)));
    }

    pub fn apply(&mut self, more: &Patch) {
        for (k, v) in more {
            self.set(k, v.clone());
        }
    }

    pub fn max_stack(&self) -> i32 {
        self.int("minecraft:max_stack_size").unwrap_or(1).max(1)
    }

    /// `transmuteCopy`：换一种物品，补丁带着。
    pub fn transmute(&self, id: &str) -> Self {
        let mut out = Self { id: id.to_string(), count: self.count, patch: Patch::new() };
        out.apply(&self.patch);
        out
    }

    /// 按谓词比；引擎没有的物品比不了，不算过。
    pub fn fits(&self, p: &ItemPredicate) -> bool {
        self.stack().is_some_and(|s| p.has(&s))
    }

    /// `ContainerComponentManipulator.getSlots`：组件里装着的，空的格子是 None；没有这个组件是空的。
    pub fn inside(&self, key: &str) -> Vec<Option<Item>> {
        let Some(Tag::List(l)) = self.get(key) else { return Vec::new() };
        let maps = l.iter().filter_map(Tag::as_compound);
        if key != CONTAINER {
            return maps.map(Item::read).collect();
        }
        let mut out = Vec::new();
        for c in maps {
            let at = c.get("slot").map_or(0, |t| t.as_i64()).clamp(0, 255) as usize;
            if out.len() <= at {
                out.resize(at + 1, None);
            }
            out[at] = c.get("item").and_then(Tag::as_compound).and_then(Item::read);
        }
        out
    }

    /// `ContainerComponentManipulator.setContents`：容器记着格子，收纳袋和弩只留有东西的。
    pub fn put_inside(&mut self, key: &str, list: Vec<Option<Item>>) {
        let one = |(n, i): (usize, Option<Item>)| {
            let i = i.filter(|i| !i.empty())?.write();
            let slot = |i| Compound::from([("slot".to_string(), Tag::Int(n as i32)), ("item".to_string(), Tag::Compound(i))]);
            Some(Tag::Compound(if key == CONTAINER { slot(i) } else { i }))
        };
        self.set(key, Some(Tag::List(list.into_iter().enumerate().filter_map(one).collect())));
    }

    /// 附魔的等级；没有是 0。
    pub fn enchantment(&self, id: &str) -> i32 {
        level(self.get("minecraft:enchantments").as_ref(), id)
    }
}

/// `ItemEnchantments.getLevel`
pub(super) fn level(have: Option<&Tag>, id: &str) -> i32 {
    have.and_then(Tag::as_compound).and_then(|c| c.get(id)).map_or(0, |t| t.as_i64() as i32)
}
