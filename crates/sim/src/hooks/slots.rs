//! 玩家身上额外的格子（openspec 变更 curios-mod，design.md D1、D2）。
//!
//! NeoForge 没有这个，Curios 靠附件加数据包（`data/<模组>/curios/slots`、标签 `curios:<格子>`）；这里格子由模组登记，
//! 排成一张表，物品栏照着长出来。格号就是在表里的先后。

use super::{Hooks, Registrar};
use crate::item::Slot;
use std::sync::{Arc, LazyLock};
use world::{BlockId, Identifier};

type Fits = Box<dyn Fn(BlockId) -> bool + Send + Sync>;

/// 一种格子。
pub struct SlotType {
    path: &'static str,
    count: usize,
    wings: bool,
    fits: Option<Fits>,
}

impl SlotType {
    /// `<模组 id>:<path>`，一格，什么也放不进。
    pub fn new(path: &'static str) -> Self {
        Self { path, count: 1, wings: false, fits: None }
    }

    pub fn count(mut self, n: usize) -> Self {
        self.count = n;
        self
    }

    /// 放得进什么；别的模组还能用 [`Registrar::slot_items`] 往里加。
    pub fn fits(mut self, f: impl Fn(BlockId) -> bool + Send + Sync + 'static) -> Self {
        self.fits = Some(Box::new(f));
        self
    }

    /// 放在这里的鞘翅能飞，右键鞘翅时先往这里戴。
    pub fn wings(mut self) -> Self {
        self.wings = true;
        self
    }
}

/// 表里的一格。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotAt {
    pub id: Identifier,
    /// 同一种里的第几个。
    pub nth: usize,
    pub wings: bool,
}

/// 登记好的全部格子。
#[derive(Default)]
pub struct SlotTable {
    slots: Vec<SlotAt>,
    /// (格子 id, 放得进什么)。
    rules: Vec<(String, Fits)>,
}

impl std::fmt::Debug for SlotTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(&self.slots).finish()
    }
}

impl SlotTable {
    /// 没有模组登记时共用的空表。
    pub fn empty() -> Arc<SlotTable> {
        static EMPTY: LazyLock<Arc<SlotTable>> = LazyLock::new(Default::default);
        EMPTY.clone()
    }

    pub fn of(hooks: &Hooks) -> Arc<SlotTable> {
        hooks.ext::<Arc<SlotTable>>().cloned().unwrap_or_else(Self::empty)
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn slots(&self) -> &[SlotAt] {
        &self.slots
    }

    /// 这种格子的第一格。
    pub fn index(&self, id: &str) -> Option<usize> {
        self.slots.iter().position(|s| s.id.as_str() == id)
    }

    /// 第 `k` 格放不放得进。没有这一格是假。
    pub fn fits(&self, k: usize, item: BlockId) -> bool {
        self.slots.get(k).is_some_and(|s| self.rules.iter().any(|(id, f)| id == s.id.as_str() && f(item)))
    }
}

impl Registrar<'_> {
    /// 给玩家加一种格子。同一个 id 登记两次由 `build` 报错。
    pub fn player_slots(&mut self, ty: SlotType) {
        let Some(id) = self.own_id("玩家的格子", ty.path) else { return };
        if self.ext::<Building>().0.index(id.as_str()).is_some() {
            self.errors.push(format!("模组 {} 登记玩家的格子 {id}：这个 id 已经登记过了", self.mod_id));
            return;
        }
        let t = &mut self.ext::<Building>().0;
        t.slots.extend((0..ty.count).map(|nth| SlotAt { id, nth, wings: ty.wings }));
        t.rules.extend(ty.fits.map(|f| (id.to_string(), f)));
    }

    /// 让 `slot`（写全 id，可以是别的模组的）也放得进这些东西，照 Curios 的物品标签 `curios:<格子>`。
    /// 那种格子没有登记时不起作用。
    pub fn slot_items(&mut self, slot: &str, fits: impl Fn(BlockId) -> bool + Send + Sync + 'static) {
        self.ext::<Building>().0.rules.push((slot.to_string(), Box::new(fits)));
    }
}

/// 还在登记的表。
#[derive(Default)]
struct Building(SlotTable);

/// 全部模组初始化完以后调一次。
pub(super) fn finish(r: &mut Registrar) {
    let t = std::mem::take(&mut r.ext::<Building>().0);
    if !t.is_empty() {
        *r.ext::<Arc<SlotTable>>() = Arc::new(t);
    }
}

/// 玩家额外的格子里放着什么。
#[derive(Clone, Debug)]
pub struct ExtraSlots {
    table: Arc<SlotTable>,
    pub slots: Vec<Slot>,
    /// 小眼睛关掉的：戴着但不显示。
    pub hidden: Vec<bool>,
}

impl PartialEq for ExtraSlots {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.table, &o.table) && self.slots == o.slots && self.hidden == o.hidden
    }
}

impl Default for ExtraSlots {
    fn default() -> Self {
        Self::new(SlotTable::empty())
    }
}

impl ExtraSlots {
    pub fn new(table: Arc<SlotTable>) -> Self {
        Self { slots: vec![None; table.len()], hidden: vec![false; table.len()], table }
    }

    pub fn table(&self) -> &Arc<SlotTable> {
        &self.table
    }

    /// 换成这张表的格子；已经是就不动，换了表东西清空。
    pub fn install(&mut self, table: &Arc<SlotTable>) {
        if !Arc::ptr_eq(&self.table, table) {
            *self = Self::new(table.clone());
        }
    }

    /// 清空，格子留着。
    pub fn clear(&mut self) {
        *self = Self::new(self.table.clone());
    }

    /// 这种格子的第一格里的东西。
    pub fn get(&self, id: &str) -> Slot {
        self.table.index(id).and_then(|k| self.slots[k].clone())
    }

    /// 同上，关掉显示的当作没有。
    pub fn shown(&self, id: &str) -> Slot {
        self.table.index(id).filter(|&k| !self.hidden[k]).and_then(|k| self.slots[k].clone())
    }

    pub fn slot_mut(&mut self, id: &str) -> Option<&mut Slot> {
        let k = self.table.index(id)?;
        self.slots.get_mut(k)
    }

    /// 能放鞘翅飞的格子。
    pub fn wings(&self) -> Vec<usize> {
        self.table.slots.iter().enumerate().filter(|(_, s)| s.wings).map(|(k, _)| k).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{Env, ModDef, build};

    static BAG: ModDef = ModDef {
        id: "rmc_test_bag",
        deps: &[],
        init: |r| {
            r.player_slots(SlotType::new("ring").count(2));
            r.player_slots(SlotType::new("back").fits(|i| i == world::DIRT).wings());
        },
    };
    static STONES: ModDef = ModDef { id: "rmc_test_stones", deps: &[], init: |r| r.slot_items("rmc_test_bag:ring", |i| i == world::STONE) };
    static TWICE: ModDef = ModDef {
        id: "rmc_test_twice",
        deps: &[],
        init: |r| {
            r.player_slots(SlotType::new("ring"));
            r.player_slots(SlotType::new("ring"));
        },
    };

    fn table(mods: &[&ModDef]) -> Arc<SlotTable> {
        SlotTable::of(&build(mods, &Env::default()).unwrap())
    }

    #[test]
    fn other_mods_add_items() {
        let t = table(&[&BAG, &STONES]);
        assert_eq!((t.len(), t.index("rmc_test_bag:back"), t.slots()[1].nth), (3, Some(2), 1));
        assert!(t.fits(0, world::STONE) && t.fits(1, world::STONE) && !t.fits(0, world::DIRT));
        assert!(t.fits(2, world::DIRT) && !t.fits(2, world::STONE) && !t.fits(3, world::STONE));
        assert!(!table(&[&BAG]).fits(0, world::STONE), "没有别的模组声明时放不进");
        assert!(table(&[&STONES]).is_empty(), "格子没有登记，声明不起作用");
    }

    #[test]
    fn same_id_twice_fails() {
        let e = build(&[&TWICE], &Env::default()).err().unwrap();
        assert!(e.contains("rmc_test_twice:ring"), "{e}");
    }

    #[test]
    fn slots_follow_the_table() {
        let t = table(&[&BAG, &STONES]);
        let mut e = ExtraSlots::default();
        assert!(e.slots.is_empty() && e.get("rmc_test_bag:back").is_none());
        e.install(&t);
        *e.slot_mut("rmc_test_bag:back").unwrap() = crate::item::Stack::named("dirt", 1);
        e.hidden[2] = true;
        e.install(&t);
        assert!(e.get("rmc_test_bag:back").is_some() && e.shown("rmc_test_bag:back").is_none(), "同一张表不清空");
        assert_eq!(e.wings(), [2]);
        e.clear();
        assert!(e.slots.iter().all(Option::is_none) && !e.hidden[2] && e.slots.len() == 3);
    }
}
