//! 客户端手里的背包和开着的容器：只由收到的包更新（openspec 变更 net-inventory D3）。照 26.3 `ClientPacketListener`。
//! 服务端的那一半在 `server/src/sync/inventory.rs`。

use super::items::Items as Stacks;
use crate::game::Game;
use crate::inventory::{Inventory, Slot};
use ::game::Action;
use ::game::menu::{Container, SlotRef, UiAct, UiOut};
use protocol::game::block::{ClientboundOpenPage, ClientboundOpenSignEditor, PageKind, SignTextSlot};
use protocol::game::inventory::*;
use protocol::game::player::ClientboundSetHeldSlot;
use protocol::game::types::ItemStack;
use protocol::{Component, Received};
use server::sync::inventory::{own_slot, read_menu};
use sim::hooks::{ExtraSlots, SlotTable};
use sim::uses::Menu;

/// 服务端让打开、关掉界面。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Open,
    Close,
}

pub struct Items {
    pub inv: Inventory,
    /// 开着的容器；`id` 是 0 就是自己的物品栏。
    pub menu: Container,
    /// 比打开界面的包先到的 `rmc:menu_extra`：两种消息走不同的通道，谁先到不一定。等那个编号的容器打开。
    early: Option<(i32, Vec<u8>)>,
    /// 最近一份容器内容的编号，点击时带回去。
    pub state_id: i32,
    /// 还没交给界面的，按收到的先后。
    pub screens: Vec<Screen>,
    /// 服务端让打开的、不是容器的界面，等 `App` 取走（openspec 变更 net-screens D1）。
    pub pages: Vec<Menu>,
    /// 服务端办完动作，要界面一侧做的，等 `App` 取走。
    pub outs: Vec<UiOut>,
}

impl Default for Items {
    fn default() -> Self {
        let table = SlotTable::of(&crate::hooks::shared());
        Self { menu: Container::own(false, &table), early: None, inv: Inventory { extra: ExtraSlots::new(table), ..Default::default() }, state_id: 0, screens: Vec::new(), pages: Vec::new(), outs: Vec::new() }
    }
}

impl Items {
    /// 测试用：背包里有这张表的格子（平时照启动时那份总线）。
    #[cfg(test)]
    pub fn install_slots(&mut self, table: &std::sync::Arc<SlotTable>) {
        self.inv.extra.install(table);
        self.menu = Container::own(false, table);
    }

    /// 自己往前走一刻：图标的弹跳。
    pub fn tick(&mut self) {
        self.inv.tick();
    }

    /// 自己发出去的动作里不等服务端就该变的：关掉界面、换快捷栏格子（`LocalPlayer.closeContainer`、
    /// `MultiPlayerGameMode.ensureHasSentCarriedItem`）。
    pub fn sent(&mut self, a: &Action) {
        match *a {
            Action::ContainerClose { .. } => self.close(),
            Action::SetCarriedItem { slot: slot @ 0..9 } => self.inv.selected = slot as usize,
            // 格子跟着多了、少了，服务端随后整份重发
            Action::Ui(UiAct::View { creative, worn }) if self.menu.id == 0 => self.menu.turn(creative, worn),
            _ => {}
        }
    }

    /// 是这一类的包就办，返回 true。物品交给 `stacks` 读，读不懂的当空格子。
    pub fn packet(&mut self, p: &Received, stacks: &mut Stacks) -> bool {
        let mut read = |i: &ItemStack| stacks.read(i).inspect_err(|e| eprintln!("读不懂服务端发来的物品：{}", e.0)).unwrap_or_default();
        if let Some(p) = p.get::<ClientboundAdvancedOpenScreen>() {
            self.open(p);
        } else if let Some(p) = p.get::<ClientboundOpenSignEditor>() {
            self.pages.push(Menu::Sign(p.pos.into(), p.slot == SignTextSlot::Back));
        } else if let Some(p) = p.get::<ClientboundOpenPage>() {
            let PageKind::Config = p.page;
            self.pages.push(Menu::Config(p.pos.into()));
        } else if p.get::<ClientboundContainerClose>().is_some() {
            // 照原版不看编号
            self.close();
            self.screens.push(Screen::Close);
        } else if let Some(p) = p.get::<ClientboundContainerSetContent>() {
            if p.container_id == self.menu.id {
                self.state_id = p.state_id;
                for (k, i) in p.items.iter().enumerate() {
                    let s = read(i);
                    if let Some(&r) = self.menu.slots.get(k) {
                        self.put(r, s);
                    }
                }
                self.inv.carried = read(&p.carried_item);
            }
        } else if let Some(p) = p.get::<ClientboundContainerSetSlot>() {
            if p.container_id == self.menu.id
                && let Some(&r) = usize::try_from(p.slot).ok().and_then(|k| self.menu.slots.get(k))
            {
                self.state_id = p.state_id;
                let s = read(&p.item_stack);
                if p.container_id == 0 {
                    self.pop(r, s.clone());
                }
                self.put(r, s);
            }
        } else if let Some(p) = p.get::<ClientboundContainerSetData>() {
            if p.container_id == self.menu.id
                && let Some(v) = usize::try_from(p.id).ok().and_then(|k| self.menu.data.get_mut(k))
            {
                *v = p.value as u16;
            }
        } else if let Some(p) = p.get::<ClientboundSetCursorItem>() {
            self.inv.carried = read(&p.contents);
        } else if let Some(p) = p.get::<ClientboundSetPlayerInventory>() {
            let s = read(&p.contents);
            if let Some(slot) = own_slot(&mut self.inv, p.slot) {
                *slot = s;
            }
        } else if let Some(p) = p.get::<ClientboundSetHeldSlot>() {
            if let Some(k) = usize::try_from(p.slot).ok().filter(|k| *k < 9) {
                self.inv.selected = k;
            }
        } else {
            return false;
        }
        true
    }

    /// 回到自己的物品栏。合成格跟着容器走，关掉时服务端已经退回去了；自己的那 4 格随后会整份发来。
    fn close(&mut self) {
        self.menu = Container::own(false, self.inv.extra.table());
        self.inv.craft = Default::default();
    }

    /// 收到容器 `id` 的菜单多发的数据。不是开着的那个的先留一份：可能是还没打开的，也可能是已经关掉的，后来的会盖掉它。
    pub fn menu_extra(&mut self, id: i32, data: Vec<u8>) {
        if id == self.menu.id {
            self.menu.payload = data;
        } else {
            self.early = Some((id, data));
        }
    }

    fn open(&mut self, p: &ClientboundAdvancedOpenScreen) {
        let (menu, state, slots) = match read_menu(&p.data) {
            Ok(r) => r,
            Err(e) => return eprintln!("打不开服务端给的界面：{}", e.0),
        };
        let extra = self.inv.extra.slots.len();
        if let Some(r) = slots.iter().find(|r| matches!(r, SlotRef::Extra(k) if *k >= extra)) {
            return eprintln!("打不开服务端给的界面：没有 {r:?} 这一格");
        }
        // 编号没变 = 开着的机器换了几个格子，界面不用重开
        if self.menu.id != p.container_id {
            self.menu = Container::block(p.container_id, menu, state, &crate::hooks::shared());
            if let Some((_, data)) = self.early.take_if(|e| e.0 == p.container_id) {
                self.menu.payload = data;
            }
            self.screens.push(Screen::Open);
        }
        let boxes = slots.iter().filter_map(|r| if let SlotRef::Box(k) = r { Some(k + 1) } else { None }).max().unwrap_or(0);
        self.menu.bag.resize(boxes, None);
        self.menu.slots = slots;
        match &p.title {
            Component::Literal(s) if s.is_empty() => {}
            Component::Literal(s) => self.menu.title = sim::item::Name::new(s),
            t => self.menu.label = Some(server::chat::text(t)),
        }
    }

    fn put(&mut self, r: SlotRef, s: Slot) {
        match r {
            SlotRef::Inv(i) => self.inv.items[i] = s,
            SlotRef::Armor(i) => self.inv.armor[i] = s,
            SlotRef::Offhand => self.inv.offhand = s,
            SlotRef::Extra(i) => {
                if let Some(slot) = self.inv.extra.slots.get_mut(i) {
                    *slot = s;
                }
            }
            SlotRef::Craft(i) => self.inv.craft[i] = s,
            SlotRef::Box(i) => {
                if let Some(b) = self.menu.bag.get_mut(i) {
                    *b = s;
                }
            }
            SlotRef::Result | SlotRef::Show => self.menu.result = s,
            SlotRef::Grid(_) | SlotRef::Bin => {}
        }
    }

    /// 照 `handleContainerSetSlot`：快捷栏里原来是空的、或者变多了，图标弹一下。
    fn pop(&mut self, r: SlotRef, s: Slot) {
        if let (SlotRef::Inv(i @ 0..9), Some(s)) = (r, s)
            && self.inv.items[i].clone().is_none_or(|was| was.count < s.count)
        {
            self.inv.pop[i] = 5;
        }
    }

    /// 连着别人的服务器时，收完包调：写进影子 `Game`，界面照旧读它（openspec 变更 remote-world）。
    pub fn shadow(&self, game: &mut Game, stacks: &Stacks) {
        // 照服务端的编号放，物品里记的就是它
        if game.lv.packs != stacks.packs {
            game.lv.packs.clone_from(&stacks.packs);
        }
        let (inv, to) = (&self.inv, &mut game.inv);
        (to.items, to.armor, to.offhand, to.carried, to.craft, to.pop) = (inv.items.clone(), inv.armor.clone(), inv.offhand.clone(), inv.carried.clone(), inv.craft.clone(), inv.pop);
        to.extra.install(inv.extra.table());
        to.extra.slots.clone_from(&inv.extra.slots);
        to.extra.hidden.clone_from(&inv.extra.hidden);
        to.selected = inv.selected;
        if game.menu.id != self.menu.id {
            game.menu = self.menu.clone();
        } else {
            let (from, to) = (&self.menu, &mut game.menu);
            to.bag.clone_from(&from.bag);
            (to.data, to.result) = (from.data, from.result.clone());
            to.payload.clone_from(&from.payload);
            if from.id != 0 {
                to.slots.clone_from(&from.slots);
            } else if (to.creative, to.worn) != (from.creative, from.worn) {
                to.turn(from.creative, from.worn);
            }
        }
        game.menu.remote = true;
    }
}
