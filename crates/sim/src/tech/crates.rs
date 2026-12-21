//! 木箱（CrateBlock + WoodenCrateBlockEntity）和货架（ShelfLogic、ShelfMenu）。
//!
//! 木箱：27 格；潜行拿锤子敲 6 下封箱，封了打不开，打掉时东西跟着物品走（物品 tag = Level::packs 的编号，同潜影盒）；
//! 没封的打掉东西撒一地。方块实体 data[0] = 敲了几下，total[0] = 上次敲的刻（原版是锤子的 10 刻冷却，这里记在箱子上）。
//! 货架：主方块 24 格放箱子（木箱、加固木箱、潜影盒），箱子里的东西在箱子物品自己的那包里。

use super::machine::Mb;
use super::multiblock::mb_locate;
use super::{Tk, tk};
use crate::item::{Slot, Stack};
use crate::place::{DOWN, Edits};
use crate::uses::{Did, Hand, Menu};
use glam::IVec3;
use world::BlockId;

pub const SLOTS: usize = 27;
pub const HITS_TO_SEAL: u16 = 6;
pub const NUM_CRATES: usize = 24;

/// IEApi.isAllowedInCrate：canFitInsideContainerItems（潜影盒不行），forbidden_in_crates 标签原版是空的。
pub fn allowed(s: &Stack) -> bool {
    // canFitInsideContainerItems：潜影盒、工具箱不行
    !s.name().ends_with("shulker_box") && s.name() != "toolbox"
}

/// ShelfLogic.CRATE_VARIANTS：能放上货架的箱子 → (箱子贴图名，界面背景往下挪多少，颜色 -1 = 不染)。
pub fn variant(name: &str) -> Option<(&'static str, i32, i32)> {
    const DYES: [(&str, i32); 16] = [
        ("white", 0xF0F0F0),
        ("orange", 0xEB8844),
        ("magenta", 0xC354CD),
        ("light_blue", 0x6689D3),
        ("yellow", 0xDECF2A),
        ("lime", 0x41CD34),
        ("pink", 0xD88198),
        ("gray", 0x434343),
        ("light_gray", 0xABABAB),
        ("cyan", 0x287697),
        ("purple", 0x7B2FBE),
        ("blue", 0x253192),
        ("brown", 0x51301A),
        ("green", 0x3B511A),
        ("red", 0xB3312C),
        ("black", 0x1E1B1B),
    ];
    match name {
        "crate" => Some(("shelf_crate", 0, -1)),
        "reinforced_crate" => Some(("shelf_crate_reinforced", 0, -1)),
        // new CrateVariant("block/shulker_box", 5257040)
        "shulker_box" => Some(("shulker_box", 69, 5257040)),
        n => {
            let c = n.strip_suffix("_shulker_box")?;
            DYES.iter().position(|d| d.0 == c).map(|i| (VARIANT_NAMES[i + 3], 69, DYES[i].1))
        }
    }
}

/// 导出的货架箱子模型的贴图名（顺序和导出脚本 SHELF_CRATES 一样）。
pub const VARIANT_NAMES: [&str; 19] = [
    "shelf_crate",
    "shelf_crate_reinforced",
    "shulker_box",
    "white_shulker_box",
    "orange_shulker_box",
    "magenta_shulker_box",
    "light_blue_shulker_box",
    "yellow_shulker_box",
    "lime_shulker_box",
    "pink_shulker_box",
    "gray_shulker_box",
    "light_gray_shulker_box",
    "cyan_shulker_box",
    "purple_shulker_box",
    "blue_shulker_box",
    "brown_shulker_box",
    "green_shulker_box",
    "red_shulker_box",
    "black_shulker_box",
];

/// 箱子物品里装的东西（27 格）。
pub fn contents(packs: &[Vec<Slot>], s: &Stack) -> Vec<Slot> {
    let mut v = (s.tag as usize).checked_sub(1).and_then(|i| packs.get(i)).cloned().unwrap_or_default();
    v.resize(SLOTS, None);
    v
}

/// ShelfLogic.State.getCrateIndex。
pub fn crate_index(here: IVec3) -> usize {
    ((here.y - 1) * 8 + here.x * 2 + here.z) as usize
}

/// 点的那一格的界面里 8 个箱子（getMenuItemHandler：前 4 个是这一面，后 4 个是背面）。
pub fn menu_crates(here: IVec3) -> [usize; 8] {
    let f = ((here.y - 1) * 8 + here.z) as usize;
    if here.z > 0 {
        let b = f - 1;
        [f, f + 2, f + 4, f + 6, b, b + 2, b + 4, b + 6]
    } else {
        let b = f + 1;
        [f + 6, f + 4, f + 2, f, b + 6, b + 4, b + 2, b]
    }
}

/// 货架界面：主方块和这一格的 8 个箱子（客户端开界面时按方块状态算）。
pub fn shelf_menu(p: IVec3, id: BlockId) -> Option<(IVec3, [usize; 8])> {
    if super::machine::mb_of(id) != Some(Mb::Shelf) {
        return None;
    }
    let (m, here) = mb_locate(p, id)?;
    (here.y >= 1).then(|| (m, menu_crates(here)))
}

/// ShelfItemHandler.insertItem(0, s)：先找同样的、没满的格子；没有就从最后一个同样的格子往后找能放的。
fn shelf_insert(boxes: &mut [Vec<Slot>], s: Stack) -> Slot {
    let n = boxes.len() * SLOTS;
    let at = |b: &[Vec<Slot>], i: usize| b[i / SLOTS][i % SLOTS];
    let mut last = 0;
    for i in 0..n {
        if let Some(x) = at(boxes, i)
            && x.same(&s)
        {
            last = i;
            if s.max() > 1 && x.count < x.max() {
                return put(&mut boxes[i / SLOTS][i % SLOTS], s);
            }
        }
    }
    for i in last..n {
        let r = put(&mut boxes[i / SLOTS][i % SLOTS], s);
        if r.is_none_or(|r| r.count < s.count) {
            return r;
        }
    }
    put(&mut boxes[0][0], s)
}

/// insertItemInternal：空格整个放进去；同样的加到 min(堆叠上限, 64)。
fn put(slot: &mut Slot, s: Stack) -> Slot {
    match slot {
        None => {
            *slot = Some(s);
            None
        }
        Some(x) if x.same(&s) => {
            let took = (x.max().min(64) - x.count).min(s.count);
            x.count += took;
            s.with(s.count - took)
        }
        _ => Some(s),
    }
}

impl Edits<'_> {
    // ---------------- 木箱 ----------------

    /// WoodenCrateBlockEntity.interact + 打开界面。
    pub(crate) fn crate_use(&mut self, p: IVec3, h: &mut Hand) -> Did {
        let held = h.held.map_or("", |s| s.name());
        // 记的是刻 + 1（0 = 没敲过）
        let now = (self.lv.time as u16).wrapping_add(1).max(1);
        let be = self.entity(p);
        if be.items.len() < SLOTS {
            be.items.resize(SLOTS, None);
        }
        if held == "hammer" && h.shift {
            if now.wrapping_sub(be.total[0]) < 10 && be.total[0] != 0 || be.data[0] >= HITS_TO_SEAL {
                return Did::Done;
            }
            be.data[0] += 1;
            be.total[0] = now;
            if be.data[0] >= HITS_TO_SEAL {
                h.say = Some(("chat.immersiveengineering.info.crate_sealed", Vec::new()));
            }
            self.lv.sound(p, "entity.zombie.attack_wooden_door", 1.0, 1.0);
            return Did::Done;
        }
        // canOpen：封了就打不开
        if be.data[0] >= HITS_TO_SEAL {
            return Did::Done;
        }
        Did::Open(Menu::Device(p))
    }

    /// 封了吗。
    pub fn crate_sealed(&self, p: IVec3) -> bool {
        self.lv.entities.get(&p).is_some_and(|b| b.data[0] >= HITS_TO_SEAL)
    }

    /// getBlockEntityDrop：封了的连东西带走，没封的东西撒出来（这里只管箱子本身；撒在拆方块时）。
    pub(crate) fn crate_drop(&mut self, p: IVec3, id: BlockId) -> Option<Vec<Stack>> {
        let item = reg_item(id)?;
        let sealed = self.crate_sealed(p);
        let be = self.lv.entities.get_mut(&p)?;
        let title = be.title;
        let tag = if sealed {
            let items = std::mem::take(&mut be.items);
            self.lv.pack(items)
        } else {
            0
        };
        Some(vec![Stack { tag, title, ..item }])
    }

    /// 放下：物品里的东西装回来（RandomizableContainerBlockEntity 读 CONTAINER），没封。
    pub(crate) fn crate_placed(&mut self, p: IVec3, s: Stack) {
        let items = contents(&self.lv.packs, &s);
        let be = self.entity(p);
        be.items = items;
        be.title = s.title;
    }

    // ---------------- 货架 ----------------

    /// ShelfLogic.click。
    pub(crate) fn shelf_click(&mut self, m: IVec3, here: IVec3, cell: IVec3, h: &mut Hand) -> Did {
        if here.y < 1 {
            return Did::Pass;
        }
        let i = crate_index(here);
        let stored = self.lv.entities.get(&m).and_then(|b| b.items.get(i).copied().flatten());
        let holding = h.held.is_some_and(|s| variant(s.name()).is_some());
        if h.shift && h.held.is_none() && stored.is_some() {
            *h.held = stored;
            self.entity(m).items[i] = None;
            self.lv.mark(m);
        } else if holding && stored.is_none() {
            self.entity(m).items[i] = h.held.take();
            self.lv.mark(m);
        } else {
            return Did::Open(Menu::Device(cell));
        }
        Did::Done
    }

    /// 货架一格某一面的物品接口（State.getItemHandler）：哪几个箱子（按顺序，空的不算）。None = 这一面没有。
    fn shelf_handler(&self, m: IVec3, id: BlockId, here: IVec3, side: usize) -> Option<Vec<usize>> {
        if here.y == 0 || side == DOWN {
            return None;
        }
        // RelativeBlockFace：FRONT = -z，BACK = +z，LEFT = +x，RIGHT = -x
        let faces = [(IVec3::Y, 3), (IVec3::NEG_Z, 2), (IVec3::Z, 2), (IVec3::X, 4), (IVec3::NEG_X, 4)];
        let (v, len) = faces.into_iter().find(|&(v, _)| self.mb_dir(m, id, v) == Some(side))?;
        let ok = match (v.x, v.y, v.z) {
            (0, 1, 0) => here.y == 3,
            (0, 0, -1) => here.z == 0,
            (0, 0, 1) => here.z == 1,
            (1, 0, 0) => here.x == 3,
            _ => here.x == 0,
        };
        if !ok {
            return None;
        }
        let crates = &self.lv.entities.get(&m)?.items;
        Some((0..len).map(|k| here - v * k).map(crate_index).filter(|&i| crates.get(i).copied().flatten().is_some()).collect())
    }

    /// 漏斗往货架里塞。None = 这一格没有接口（下层、底面）。
    pub(crate) fn shelf_put(&mut self, p: IVec3, side: usize, s: Stack) -> Option<Slot> {
        let id = self.get(p);
        let (m, here) = self.mb_master(p, id)?;
        let Some(list) = self.shelf_handler(m, id, here, side) else { return Some(Some(s)) };
        if list.is_empty() || !allowed(&s) {
            return Some(Some(s));
        }
        let crates: Vec<Stack> = list.iter().map(|&i| self.lv.entities[&m].items[i].unwrap()).collect();
        let mut boxes: Vec<Vec<Slot>> = crates.iter().map(|c| contents(&self.lv.packs, c)).collect();
        let left = shelf_insert(&mut boxes, s);
        if left != Some(s) {
            for (k, &i) in list.iter().enumerate() {
                let tag = self.lv.pack(std::mem::take(&mut boxes[k]));
                if let Some(c) = &mut self.entity(m).items[i] {
                    c.tag = tag;
                }
            }
            self.lv.mark(m);
        }
        Some(left)
    }
}

impl crate::level::Level {
    /// 界面里改过的箱子内容写回去（客户端把 8 个箱子、每个 27 格交回来）。
    pub fn shelf_store(&mut self, m: IVec3, crates: [usize; 8], bag: &[Slot]) -> bool {
        let mut changed = false;
        for (k, &i) in crates.iter().enumerate() {
            let Some(c) = self.entities.get(&m).and_then(|b| b.items.get(i).copied().flatten()) else { continue };
            let new: Vec<Slot> = bag[k * SLOTS..(k + 1) * SLOTS].to_vec();
            if contents(&self.packs, &c) != new {
                let tag = self.pack(new);
                if let Some(c) = &mut self.entities.get_mut(&m).unwrap().items[i] {
                    c.tag = tag;
                }
                self.mark(m);
                changed = true;
            }
        }
        changed
    }
}

fn reg_item(id: BlockId) -> Option<Stack> {
    world::blocks::reg().item_id(id).map(|i| Stack::new(i, 1))
}

/// 是木箱吗（加固的也算）。
pub fn is_crate(id: BlockId) -> bool {
    matches!(tk(id), Tk::Crate { .. })
}
