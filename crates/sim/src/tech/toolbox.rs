//! 工具箱（ToolboxItem + ToolboxBlockEntity + ToolboxMenu + ToolboxHandler）。
//!
//! 物品 toolbox 带 23 格（GENERIC_ITEMS），东西存成一包（Level.packs），tag = 包号；右键开界面，潜行右键方块放成 toolbox_block。
//! 方块：右键开界面，潜行空手右键收回成物品（扔在脚下）；打掉也是带着东西的物品。
//! 格子分区：0..3 吃的、3..10 工具、10..16 接线、16..23 随便。

use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

use crate::item::{Slot, Stack};
use crate::place::Edits;
use crate::uses::{Did, Hand, Menu};

pub const SLOTS: usize = 23;
/// 手上拿着的工具箱开的界面：东西临时放在这个“位置”的方块实体里，关界面时拿掉（ToolboxMenu.makeFromItem）。
/// 一人一个（`who` = 玩家的实体编号），几个人同时开着才不会串。
pub fn hand(who: u32) -> IVec3 {
    IVec3::new(i32::MIN, i32::MIN + 1, who as i32)
}

/// 是不是 [`hand`]。
pub fn in_hand(p: IVec3) -> bool {
    (p.x, p.y) == (i32::MIN, i32::MIN + 1)
}

/// ToolboxHandler.isFood：有食物属性，或者在 toolbox/food 标签里。
pub fn is_food(s: &Stack) -> bool {
    crate::vitals::is_food(s.name()) || in_tag("immersiveengineering:toolbox/food", s.id)
}

/// ToolboxHandler.isTool：toolbox/tools 标签，或者能当镐、斧、锹、锄、剪刀用。
pub fn is_tool(s: &Stack) -> bool {
    let n = s.name();
    in_tag("immersiveengineering:toolbox/tools", s.id) || ["_pickaxe", "_axe", "_shovel", "_hoe"].iter().any(|t| n.ends_with(t)) || n == "shears"
}

/// ToolboxHandler.isWiring。
pub fn is_wiring(s: &Stack) -> bool {
    in_tag("immersiveengineering:toolbox/wiring", s.id)
}

fn in_tag(tag: &str, id: BlockId) -> bool {
    crate::rules::rules().tag(tag).contains(&id)
}

/// IEApi.isAllowedInCrate：canFitInsideContainerItems（潜影盒、工具箱不行）。
pub fn allowed(s: &Stack) -> bool {
    super::crates::allowed(s)
}

/// ToolboxMenu.canInsert。
pub fn can_insert(s: &Stack, slot: usize) -> bool {
    if !allowed(s) {
        return false;
    }
    match slot {
        0..3 => is_food(s),
        3..10 => is_tool(s),
        10..16 => is_wiring(s),
        _ => true,
    }
}

/// ToolboxCategory：先对上的那一类的格子。
fn category_slots(s: &Stack) -> std::ops::Range<usize> {
    if is_food(s) {
        0..3
    } else if is_tool(s) {
        3..10
    } else if is_wiring(s) {
        10..16
    } else {
        16..23
    }
}

/// 物品里的东西。
pub fn contents(packs: &[Vec<Slot>], s: &Stack) -> Vec<Slot> {
    let mut v = (s.tag as usize).checked_sub(1).and_then(|i| packs.get(i)).cloned().unwrap_or_default();
    v.resize(SLOTS, None);
    v
}

/// ToolboxItem.addItem（物品栏里拿着东西右键工具箱）：塞进那一类的格子（ComponentItemHandler.insertItem，照格子上限），返回塞了几个。
pub fn add_item(items: &mut [Slot], other: &Stack) -> u8 {
    if !allowed(other) {
        return 0;
    }
    let max = crate::item::max_stack(other.id);
    let mut left = other.count;
    for i in category_slots(other) {
        if left == 0 {
            break;
        }
        match &mut items[i] {
            None => {
                let n = left.min(max);
                items[i] = Some(Stack { count: n, ..other.clone() });
                left -= n;
            }
            Some(s) if s.same(other) => {
                let n = left.min(max.saturating_sub(s.count));
                s.count += n;
                left -= n;
            }
            _ => {}
        }
    }
    other.count - left
}

impl Edits<'_> {
    /// interact：潜行收回成物品（扔在脚下），不然开界面。
    pub(crate) fn toolbox_use(&mut self, p: IVec3, h: &mut Hand) -> Did {
        if h.shift {
            let Some(s) = self.toolbox_item(p) else { return Did::Pass };
            self.set(p, world::AIR);
            self.lv.events.push(crate::level::Event::Throw { pos: h.eye - DVec3::Y * 1.27, vel: DVec3::ZERO, stack: s });
            return Did::Done;
        }
        let be = self.entity(p);
        if be.items.len() < SLOTS {
            be.items.resize(SLOTS, None);
        }
        Did::Open(Menu::Device(p))
    }

    /// getBlockEntityDrop：东西、名字跟着走。
    fn toolbox_item(&mut self, p: IVec3) -> Option<Stack> {
        let s = Stack::named("toolbox", 1)?;
        let (items, title) = self.lv.entities.get_mut(&p).map_or_else(Default::default, |b| (std::mem::take(&mut b.items), b.title.clone()));
        let tag = self.lv.pack(items);
        Some(Stack { tag, ..s }.with_title(title))
    }

    pub(crate) fn toolbox_drop(&mut self, p: IVec3) -> Option<Vec<Stack>> {
        self.toolbox_item(p).map(|s| vec![s])
    }

    /// onBEPlaced。
    pub(crate) fn toolbox_placed(&mut self, p: IVec3, s: Stack) {
        let items = contents(&self.lv.packs, &s);
        let be = self.entity(p);
        be.items = items;
        be.title = s.title().clone();
    }

    /// ToolboxItem.useOn 潜行：点的那格能替换就放那格，不然放旁边（不看有没有挡着人，setBlockAndUpdate）；
    /// 朝向 = HORIZONTAL 反过来（面朝玩家），东西、名字装进去。
    pub fn toolbox_place(&mut self, s: Stack, u: crate::place::Use) -> Option<IVec3> {
        let free = |id: BlockId| id == world::AIR || reg().state(id).flag(world::blocks::flag::REPLACEABLE);
        let p = if free(self.get(u.pos)) { u.pos } else { u.pos + crate::place::vec(u.face) };
        if !self.height.contains(p.y) || !free(self.get(p)) {
            return None;
        }
        let f = world::blocks::opposite(crate::place::from_yaw(u.yaw));
        let state = crate::place::with(reg().default_of("toolbox_block")?, "facing", world::blocks::DIR_NAMES[f]);
        self.put_placed(p, state);
        self.toolbox_placed(p, s);
        self.lv.events.push(crate::level::Event::Placed { pos: p, id: state });
        Some(p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories() {
        let hammer = Stack::named("hammer", 1).unwrap();
        let bread = Stack::named("bread", 5).unwrap();
        let coil = Stack::named("wirecoil_copper", 3).unwrap();
        let stone = Stack::named("stone", 64).unwrap();
        assert!(can_insert(&hammer, 3) && !can_insert(&hammer, 0));
        assert!(can_insert(&bread, 0) && !can_insert(&bread, 10));
        assert!(can_insert(&coil, 10) && can_insert(&stone, 16) && !can_insert(&stone, 15));
        assert!(!can_insert(&Stack::named("toolbox", 1).unwrap(), 20));
        let mut items = vec![None; SLOTS];
        assert_eq!(add_item(&mut items, &bread), 5);
        assert_eq!(items[0].clone().map(|s| s.count), Some(5));
        assert_eq!(add_item(&mut items, &Stack::named("iron_pickaxe", 1).unwrap()), 1);
        assert!(items[3].is_some());
    }
}
