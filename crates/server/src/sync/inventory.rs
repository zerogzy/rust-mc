//! 背包和开着的容器（openspec 变更 net-inventory D1、D2）。照 26.3 `AbstractContainerMenu.broadcastChanges`、
//! `ServerPlayer.openMenu`、`Inventory` 的格子编号。
//!
//! 和原版不同：箱子开着时护甲、副手这些容器没列出来的格子变了，当场用 `set_player_inventory` 发，原版要等关掉。

use super::entity::{Class, unwire, wire as wire_id};
use crate::stack;
use game::Game;
use game::inventory::{Inventory, Slot};
use game::menu::{Container, SlotRef};
use glam::IVec3;
use protocol::game::inventory::*;
use protocol::game::player::ClientboundSetHeldSlot;
use protocol::game::types::ItemStack;
use protocol::{ByteReader, CodecError, Component, ConnectionHandle, FriendlyByteBuf};
use sim::menu::MenuKey;
use sim::uses::Menu;
use world::BlockId;

/// 背包自己原版就有的格子：0～35，36～39 脚腿胸头，40 副手。后面接着模组加的。
const OWN: usize = 41;
/// 模组加的格子在包里从几号起，原版用不到这一段。
const EXTRA: usize = 64;
/// 模组加的格子最多发几个，多出来的联机时看不到。
pub const MAX_EXTRA: usize = 64;

/// 容器的这一格是背包自己的第几格。模组加的不算：它一律走 `set_player_inventory`，翻没翻到那一面客户端自己知道。
fn own_of(r: SlotRef) -> Option<usize> {
    match r {
        SlotRef::Inv(i) => Some(i),
        SlotRef::Armor(i) => Some(36 + i),
        SlotRef::Offhand => Some(40),
        _ => None,
    }
}

fn own(inv: &Inventory, k: usize) -> Slot {
    match k {
        0..36 => inv.items[k].clone(),
        36..40 => inv.armor[k - 36].clone(),
        40 => inv.offhand.clone(),
        _ => inv.extra.slots[k - OWN].clone(),
    }
}

fn to_wire(k: usize) -> i32 {
    (if k < OWN { k } else { k - OWN + EXTRA }) as i32
}

/// `set_player_inventory` 的编号指着背包哪一格；不认识的是 None。
pub fn own_slot(inv: &mut Inventory, slot: i32) -> Option<&mut Slot> {
    let k = usize::try_from(slot).ok()?;
    match k {
        0..36 => Some(&mut inv.items[k]),
        36..40 => Some(&mut inv.armor[k - 36]),
        40 => Some(&mut inv.offhand),
        _ => inv.extra.slots.get_mut(k.checked_sub(EXTRA)?),
    }
}

fn wire(s: &Slot) -> ItemStack {
    s.as_ref().map_or(ItemStack::EMPTY, stack::write)
}

// ---------------------------------------------------------------- 打开时带的数据

/// 打开的是哪一种容器、在哪、有哪些格子，写进 `advanced_open_screen`。机器有哪些格子要看世界里的方块实体，
/// 客户端不一定有，所以一起发。不是容器的（告示牌、电脑……）返回 None。
pub fn write_menu(menu: &Menu, state: BlockId, slots: &[SlotRef]) -> Option<Vec<u8>> {
    let (kind, second, key) = match *menu {
        Menu::Chest(_, b) => (0, b, 0),
        Menu::Ender(_) => (1, None, 0),
        Menu::Furnace(_) => (2, None, 0),
        Menu::Craft(_) => (3, None, 0),
        Menu::Cutter(_) => (4, None, 0),
        Menu::Hopper(_) => (5, None, 0),
        Menu::Dispenser(_) => (6, None, 0),
        Menu::Crafter(_) => (7, None, 0),
        Menu::Anvil(_) => (8, None, 0),
        Menu::Device(_) => (9, None, 0),
        Menu::Mod(_, key) => (10, None, key.index()),
        Menu::Entity(_, key) => (11, None, key.index()),
        Menu::Block(_, key, _) => (12, None, key.index()),
        _ => return None,
    };
    let mut o = FriendlyByteBuf::new();
    o.write_byte(kind);
    o.write_var_int(state as i32);
    // 随身界面的位置是 `i32::MIN`，方块位置的压缩写法放不下
    let put = |o: &mut FriendlyByteBuf, p: IVec3| p.to_array().into_iter().for_each(|n| o.write_int(n));
    // 对着生物的写它的网络编号
    put(&mut o, if let Menu::Entity(id, _) = *menu { IVec3::new(wire_id(Class::Mob, id), 0, 0) } else { menu.pos() });
    o.write_bool(second.is_some());
    if let Some(p) = second {
        put(&mut o, p);
    }
    o.write_var_int(key as i32);
    o.write_var_int(slots.len() as i32);
    for &r in slots {
        let (kind, k) = match r {
            SlotRef::Inv(i) => (0, i),
            SlotRef::Armor(i) => (1, i),
            SlotRef::Offhand => (2, 0),
            SlotRef::Craft(i) => (3, i),
            SlotRef::Result => (4, 0),
            SlotRef::Box(i) => (5, i),
            SlotRef::Show => (6, 0),
            SlotRef::Extra(i) => (7, i),
            // 只有界面用，容器里没有
            SlotRef::Grid(_) | SlotRef::Bin => return None,
        };
        o.write_byte(kind);
        o.write_var_int(k as i32);
    }
    Some(o.into_vec())
}

/// 读回来，不对的都是错误：格子的编号收的一方要拿来当下标。
pub fn read_menu(data: &[u8]) -> Result<(Menu, BlockId, Vec<SlotRef>), CodecError> {
    let mut i = ByteReader::new(data);
    let kind = i.read_byte()?;
    let state = i.read_var_int()? as BlockId;
    if state as usize >= world::blocks::reg().states.len() {
        return Err(CodecError::new("打开的容器不是认识的方块"));
    }
    let get = |i: &mut ByteReader| Ok::<_, CodecError>(IVec3::new(i.read_int()?, i.read_int()?, i.read_int()?));
    let p = get(&mut i)?;
    let second = if i.read_bool()? { Some(get(&mut i)?) } else { None };
    let key = u16::try_from(i.read_var_int()?).map_err(|_| CodecError::new("模组菜单的编号超出范围"))?;
    let menu = match kind {
        0 => Menu::Chest(p, second),
        1 => Menu::Ender(p),
        2 => Menu::Furnace(p),
        3 => Menu::Craft(p),
        4 => Menu::Cutter(p),
        5 => Menu::Hopper(p),
        6 => Menu::Dispenser(p),
        7 => Menu::Crafter(p),
        8 => Menu::Anvil(p),
        9 => Menu::Device(p),
        10 => Menu::Mod(p, MenuKey::from_index(key)),
        11 => match unwire(p.x) {
            (Class::Mob, id) => Menu::Entity(id, MenuKey::from_index(key)),
            _ => return Err(CodecError::new("打开的容器对着的不是生物")),
        },
        12 => Menu::Block(p, MenuKey::from_index(key), state),
        n => return Err(CodecError::new(format!("没有第 {n} 种容器"))),
    };
    let n = i.read_count_max(MAX_CONTAINER_SLOTS)?;
    let mut slots = Vec::with_capacity(n);
    for _ in 0..n {
        let kind = i.read_byte()?;
        let k = usize::try_from(i.read_var_int()?).unwrap_or(usize::MAX);
        let (r, most) = match kind {
            0 => (SlotRef::Inv(k), 36),
            1 => (SlotRef::Armor(k), 4),
            2 => (SlotRef::Offhand, 1),
            3 => (SlotRef::Craft(k), 9),
            4 => (SlotRef::Result, 1),
            5 => (SlotRef::Box(k), MAX_CONTAINER_SLOTS),
            6 => (SlotRef::Show, 1),
            7 => (SlotRef::Extra(k), MAX_EXTRA),
            n => return Err(CodecError::new(format!("没有第 {n} 种格子"))),
        };
        if k >= most {
            return Err(CodecError::new("容器的格子编号超出范围"));
        }
        slots.push(r);
    }
    Ok((menu, state, slots))
}

// ---------------------------------------------------------------- 比出变化

/// 他那边的背包和容器是什么样。
pub struct Seen {
    id: i32,
    /// 每发一次容器内容加一（`incrementStateId`）。
    state_id: i32,
    /// 容器有哪些格子。
    layout: Vec<SlotRef>,
    /// 和 `layout` 一一对应；属于背包的不看这里，看 `own`。
    slots: Vec<Slot>,
    carried: Slot,
    data: [u16; 4],
    own: Vec<Slot>,
    /// 整包也会写客户端饰品格，独立的背包更新送到后才能取消补发。
    pending_extra: u64,
    selected: usize,
    /// 模组加的格子藏不藏起来，最多 [`MAX_EXTRA`] 个。
    hidden: Vec<bool>,
    /// 对着生物的菜单多发的数据，和 `id` 是同一个容器的；还没发过是 None。
    payload: Option<Vec<u8>>,
    /// 不管变没变都整份重发。
    full: bool,
    /// 两刻之间办过他的动作，马上就比，不等这一刻走完。
    touched: bool,
}

impl Default for Seen {
    fn default() -> Self {
        Self {
            id: 0,
            state_id: 0,
            layout: Vec::new(),
            slots: Vec::new(),
            carried: None,
            data: [0; 4],
            own: vec![None; OWN],
            pending_extra: 0,
            selected: 0,
            hidden: Vec::new(),
            payload: None,
            full: true,
            touched: false,
        }
    }
}

// 一次整包和补发的一格各不超过 8 MiB。队列积压时先不展开新的物品，下一刻从差异继续。
pub(super) const BUSY: usize = 16 << 20;

impl Seen {
    pub fn state_id(&self) -> i32 {
        self.state_id
    }

    /// 办了他的一个动作。
    pub fn touch(&mut self) {
        self.touched = true;
    }

    /// 下次整份重发（`sendAllDataToRemote`）：他那边和这边对不上了。
    pub fn resend(&mut self) {
        self.full = true;
    }

    /// 他自己关掉了，不用再告诉他。
    pub fn closed(&mut self) {
        (self.id, self.full) = (0, true);
    }

    /// 他自己换的快捷栏格子，不发回去。
    pub fn selected(&mut self, slot: usize) {
        self.selected = slot;
    }

    fn next(&mut self) -> i32 {
        self.state_id = (self.state_id + 1) & 32767;
        self.state_id
    }

    /// 轮到这个人（`Game::as_player`）时调。`ticked` = 刚走完一刻。
    pub fn send(&mut self, game: &Game, to: &ConnectionHandle, ticked: bool) {
        // 单人每帧都来问，没走一刻也没办过动作就不用逐格比
        if !std::mem::take(&mut self.touched) && !ticked {
            return;
        }
        let (c, inv) = (&game.menu, &game.inv);
        if to.queued_bytes() >= BUSY {
            return;
        }
        // 发不出去的已经断了，下一刻会收到他离开的事件；下同
        if self.id != c.id && c.id == 0 {
            let _ = to.send(ClientboundContainerClose { container_id: self.id });
        }
        if self.id != c.id || self.layout != c.slots {
            if let Some(data) = c.menu.and_then(|m| write_menu(&m, c.state, &c.slots)) {
                let _ = to.send(ClientboundAdvancedOpenScreen { container_id: c.id, title: title(c), data: data.into() });
            }
            (self.id, self.full) = (c.id, true);
            self.payload = None;
            self.layout.clone_from(&c.slots);
        }
        if self.full {
            self.whole(c, inv, to);
        } else {
            self.changes(c, inv, to);
        }
        let own_count = OWN + inv.extra.slots.len().min(MAX_EXTRA);
        self.own.resize(own_count, None);
        for k in 0..own_count {
            let now = own(inv, k);
            let bit = if k >= OWN { 1u64 << (k - OWN) } else { 0 };
            if self.own[k] != now || self.pending_extra & bit != 0 {
                if to.queued_bytes() >= BUSY {
                    break;
                }
                let _ = to.send(ClientboundSetPlayerInventory { slot: to_wire(k), contents: wire(&now) });
                self.own[k] = now;
                self.pending_extra &= !bit;
            }
        }
        for (k, value) in c.data.into_iter().enumerate().filter(|_| c.id != 0) {
            if self.full || self.data[k] != value {
                let _ = to.send(ClientboundContainerSetData { container_id: c.id, id: k as i16, value: value as i16 });
            }
        }
        self.data = c.data;
        if matches!(c.menu, Some(Menu::Entity(..) | Menu::Block(..))) && self.payload.as_ref() != Some(&c.payload) {
            crate::payloads::send_menu_extra(to, c.id, c.payload.clone());
            self.payload = Some(c.payload.clone());
        }
        let hidden = &inv.extra.hidden[..inv.extra.hidden.len().min(MAX_EXTRA)];
        // 一开始两边都是全露着
        self.hidden.resize(hidden.len(), false);
        if self.hidden != hidden {
            self.hidden = hidden.to_vec();
            crate::payloads::send_hidden(to, self.hidden.clone());
        }
        if self.selected != inv.selected {
            self.selected = inv.selected;
            let _ = to.send(ClientboundSetHeldSlot { slot: inv.selected as i32 });
        }
        self.full = false;
    }

    fn whole(&mut self, c: &Container, inv: &Inventory, to: &ConnectionHandle) {
        self.slots.clear();
        self.carried = inv.carried.clone();
        let carried_item = wire(&self.carried);
        // 先给包头和每格的空物品各留够地方。装不下的格子随后单独发。
        let mut left = ((8usize << 20) - 32 - c.slots.len()).saturating_sub(stack::bound(&carried_item));
        let mut items = Vec::with_capacity(c.slots.len());
        let mut later = None;
        for (i, &r) in c.slots.iter().enumerate() {
            // 第一格放不下的随整包补发。后面先留空，不展开，下一刻按实际内容补。
            let deferred = later.is_some();
            let mut now = if deferred { None } else { c.get(inv, r) };
            let item = wire(&now);
            let extra = stack::bound(&item) - 1;
            if extra <= left {
                left -= extra;
                items.push(item);
            } else {
                items.push(ItemStack::EMPTY);
                later = Some((i, item));
            }
            if let Some(k) = own_of(r) {
                self.own[k] = now.take();
            } else if let SlotRef::Extra(k) = r && k < MAX_EXTRA && self.own.get(OWN + k) != Some(&now) {
                self.pending_extra |= 1u64 << k;
            }
            self.slots.push(if matches!(r, SlotRef::Extra(_)) { None } else { now });
        }
        let state_id = self.next();
        let _ = to.send(ClientboundContainerSetContent { container_id: c.id, state_id, items, carried_item });
        if let Some((i, item_stack)) = later {
            let state_id = self.next();
            let _ = to.send(ClientboundContainerSetSlot { container_id: c.id, state_id, slot: i as i16, item_stack });
        }
    }

    fn changes(&mut self, c: &Container, inv: &Inventory, to: &ConnectionHandle) {
        for (i, &r) in c.slots.iter().enumerate().filter(|(_, r)| !matches!(r, SlotRef::Extra(_))) {
            let now = c.get(inv, r);
            let was = match own_of(r) {
                Some(k) => &mut self.own[k],
                None => &mut self.slots[i],
            };
            if *was != now {
                if to.queued_bytes() >= BUSY {
                    return;
                }
                let item_stack = wire(&now);
                *was = now;
                let state_id = self.next();
                let _ = to.send(ClientboundContainerSetSlot { container_id: c.id, state_id, slot: i as i16, item_stack });
            }
        }
        if self.carried != inv.carried {
            self.carried = inv.carried.clone();
            let _ = to.send(ClientboundSetCursorItem { contents: wire(&self.carried) });
        }
    }
}

/// 容器自己起的名字，或者打开它的模组指令给的标题；都没有的发空的，客户端照方块的名字写。
fn title(c: &Container) -> Component {
    match &c.label {
        _ if !c.title.is_empty() => Component::literal(c.title.as_str().to_owned()),
        Some(t) => crate::chat::component(t),
        None => Component::literal(""),
    }
}
