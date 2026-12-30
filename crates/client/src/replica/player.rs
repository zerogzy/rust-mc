//! 别的玩家的副本（openspec 变更 player-sync）。照 `RemotePlayer`：位置和状态由包来，动作自己照位置算。
//! 画法拿到的仍是 [`Player`] 和 [`Inventory`]，画面用不到的字段是默认值。

use super::entity::{Beat, Body};
use super::items::Items as Stacks;
use crate::hand::Swing;
use game::inventory::Inventory;
use protocol::game::entity::{ClientboundAddEntity, ClientboundSyncAttachments, DataValue};
use protocol::{CodecError, Uuid};
use server::sync::player::{Value, read, wear};
use sim::hooks::{Attachments, ExtraSlots, Hooks, SlotTable};
use sim::player::shown::{Items, coast};
use sim::player::{GameMode, Player};
use std::sync::Arc;

pub struct Person {
    pub id: u32,
    /// 名字和皮肤在玩家列表里，按它找。
    pub uuid: Uuid,
    pub player: Player,
    /// 只有手里和身上看得见的几格。
    pub inv: Inventory,
    pub swing: Swing,
    items: Items,
    pub(super) body: Body,
}

pub struct People {
    list: Vec<Person>,
    /// 模组加的格子有哪些。
    pub slots: Arc<SlotTable>,
    /// 这个客户端的事件总线，附件照它认。
    pub hooks: Arc<Hooks>,
}

/// 收到的附件写进这个人（NeoForge `AttachmentSync.receiveSyncedDataAttachments`）。
pub(super) fn attach(p: &mut Player, a: &ClientboundSyncAttachments, hooks: &Hooks) {
    if a.fresh {
        p.attachments = Attachments::new();
    }
    for one in &a.attachments {
        p.attachments.receive(hooks, one.id, one.data.as_deref());
    }
}

impl Default for People {
    fn default() -> Self {
        let hooks = crate::hooks::shared();
        Self { list: Vec::new(), slots: SlotTable::of(&hooks), hooks }
    }
}

impl People {
    pub fn list(&self) -> &[Person] {
        &self.list
    }

    pub(super) fn get(&mut self, id: u32) -> Option<&mut Person> {
        self.list.iter_mut().find(|p| p.id == id)
    }

    pub(super) fn tick(&mut self) {
        self.list.iter_mut().for_each(|p| coast(&mut p.items));
    }

    pub(super) fn add(&mut self, id: u32, p: &ClientboundAddEntity, body: Body) {
        self.remove(id);
        let player = Player::new(p.pos.into(), GameMode::Survival);
        self.list.push(Person { id, uuid: p.uuid, player, inv: Inventory { extra: ExtraSlots::new(self.slots.clone()), ..Default::default() }, swing: Swing::default(), items: Items::default(), body });
    }

    pub(super) fn remove(&mut self, id: u32) {
        self.list.retain(|p| p.id != id);
    }

    pub(super) fn attach(&mut self, id: u32, a: &ClientboundSyncAttachments) {
        let hooks = self.hooks.clone();
        if let Some(p) = self.get(id) {
            attach(&mut p.player, a, &hooks);
        }
    }

    pub(super) fn data(&mut self, id: u32, v: &DataValue, stacks: &mut Stacks) -> Result<(), CodecError> {
        let Some(p) = self.get(id) else { return Ok(()) };
        match read(v)? {
            Value::Item(k, n) => p.items[k] = n,
            Value::Worn(k, s) => {
                let s = s.map(|s| stacks.read(&s)).transpose()?.flatten();
                wear(&mut p.inv, k, s);
            }
        }
        Ok(())
    }

    /// 一批包收完。`beat` 见 [`Beat`]。
    pub(super) fn settle(&mut self, beat: Beat) {
        let ticked = beat == Beat::Tick;
        for p in &mut self.list {
            let b = &mut p.body;
            b.settle(beat);
            // 头总是朝着看的方向（`Player::tick` 末尾）
            let turn = [b.turn[0], b.turn[0], b.turn[2]];
            if std::mem::take(&mut b.fresh) {
                p.player.place(&p.items, b.pos, turn, b.on_ground);
            } else if ticked {
                p.player.mark_guarding(p.inv.selected_stack(), p.inv.offhand.clone());
                p.player.follow_shown(&p.items, b.pos, turn, b.on_ground);
            }
            if ticked {
                p.swing.tick();
            }
        }
    }
}
