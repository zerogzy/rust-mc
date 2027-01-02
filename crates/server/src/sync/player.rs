//! 别的玩家的样子（openspec 变更 player-sync）。照 `ServerEntity`、`ServerPlayer.broadcastToPlayer`；
//! 发给本人的血量、模式这些不在这里。位置和朝向同生物一样发，`y_rot` 是看的方向，身体朝哪由他那边算。

use super::{Scene, Viewer};
use super::entity::{Class, Track, remove, wire};
use super::interest::{self, Interest};
use super::inventory::MAX_EXTRA;
use super::item::item_value;
use game::inventory::Inventory;
use game::someone::Person;
use protocol::game::entity::*;
use protocol::game::misc::{ClientboundSwingAnimation, SwingAnimation, SwingAnimationType};
use protocol::game::types::{InteractionHand, ItemStack};
use protocol::{ByteReader, CodecError, ConnectionHandle, FriendlyByteBuf, Uuid};
use sim::item::Slot;
use sim::player::GameMode;
use sim::player::shown::{Items, coast, item};
use std::collections::HashMap;

/// 手里、身上的东西从这个编号起：主手、副手、护甲四格、模组加的格子。在 [`item`] 后面。
const WORN: usize = 16;
/// 手里和身上最多几格。
const WORN_MAX: usize = 6 + MAX_EXTRA;

/// 别人看得见的几格；模组加的格子里关掉显示的当成没有。
pub fn worn(inv: &Inventory) -> Vec<Slot> {
    let mut w = vec![inv.selected_stack(), inv.offhand.clone()];
    w.extend(inv.armor.clone());
    w.extend(inv.extra.slots.iter().zip(&inv.extra.hidden).take(MAX_EXTRA).map(|(s, hidden)| s.clone().filter(|_| !hidden)));
    w
}

/// 副本里的物品栏第 `k` 格换成 `s`，次序同 [`worn`]；没有这一格就不动。
pub fn wear(inv: &mut Inventory, k: usize, s: Slot) {
    match k {
        0 => inv.items[inv.selected] = s,
        1 => inv.offhand = s,
        2..6 => inv.armor[k - 2] = s,
        _ => {
            if let Some(slot) = inv.extra.slots.get_mut(k - 6) {
                *slot = s;
            }
        }
    }
}

/// 一项状态读出来是什么。
pub enum Value {
    Item(usize, i32),
    /// 还是线上的样子，客户端照自己的表读。
    Worn(usize, Option<ItemStack>),
}

fn put_int(id: usize, n: i32) -> DataValue {
    let mut o = FriendlyByteBuf::new();
    o.write_var_int(n);
    DataValue { id: id as u8, serializer: 0, value: o.into_vec().into() }
}

fn put_worn(k: usize, s: &Slot) -> DataValue {
    let value = s.as_ref().map(|s| crate::stack::encode(&crate::stack::write(s))).unwrap_or_default();
    item_value((WORN + k) as u8, 1, value)
}

pub fn read(v: &DataValue) -> Result<Value, CodecError> {
    let id = v.id as usize;
    if id < item::COUNT {
        let mut i = ByteReader::new(&v.value);
        let n = i.read_var_int()?;
        if v.serializer != 0 || i.remaining() != 0 {
            return Err(CodecError::new("玩家整数状态的编码不对"));
        }
        return Ok(Value::Item(id, n));
    }
    match id.checked_sub(WORN) {
        Some(k) if k < WORN_MAX => Ok(Value::Worn(k, if v.value.is_empty() { None } else { Some(super::item::read_stack(v)?) })),
        _ => Err(CodecError(format!("玩家没有第 {id} 项状态"))),
    }
}

struct Entry {
    /// 编号会给下一个进来的人用，换了人要重新发。
    uuid: Uuid,
    /// 本轮刚发过生成包，可能复用了刚离线的人的编号。
    added: bool,
    at: Track,
    items: Items,
    worn: Vec<Slot>,
    swings: u32,
    stamp: u32,
}

#[derive(Default)]
pub struct Seen {
    people: HashMap<i32, Entry>,
    /// 刚看得见的，还没给他们身上的附件。
    arrived: Vec<u32>,
    stamp: u32,
}

impl Seen {
    /// 上次取走以后刚看得见、现在还看得见的人。
    pub fn take_arrived(&mut self) -> Vec<u32> {
        let mut list = std::mem::take(&mut self.arrived);
        list.retain(|id| self.tracks(*id));
        list
    }

    /// 他那边有没有这个人。
    pub fn tracks(&self, id: u32) -> bool {
        self.people.contains_key(&wire(Class::Player, id))
    }

    pub(super) fn added(&self, id: u32) -> bool {
        self.people.get(&wire(Class::Player, id)).is_some_and(|e| e.added)
    }

    pub fn tick(&mut self) {
        for e in self.people.values_mut() {
            coast(&mut e.items);
            e.at.since += 1;
        }
    }

    /// 旁观的人只有旁观的看得见。
    pub fn send(&mut self, scene: &Scene, viewer: Viewer, to: &ConnectionHandle, near: &Interest) {
        self.stamp = self.stamp.wrapping_add(1);
        let stamp = self.stamp;
        let spectating = viewer.player.mode == GameMode::Spectator;
        let seen: Vec<&Person> = scene
            .people
            .iter()
            .filter(|p| p.id != viewer.id && (spectating || p.player.mode != GameMode::Spectator) && near.sees(interest::PLAYER, p.player.pos))
            .collect();
        for p in &seen {
            if let Some(e) = self.people.get_mut(&wire(Class::Player, p.id))
                && e.uuid.0 == p.me.id()
            {
                e.stamp = stamp;
                e.added = false;
            }
        }
        // 走了的先去掉：新来的可能用他的编号
        remove(self.people.extract_if(|_, e| e.stamp != stamp).map(|(id, _)| id).collect(), to);
        for p in &seen {
            self.person(p, near.every(interest::PLAYER_EVERY), to);
        }
    }

    fn person(&mut self, p: &Person, every: u32, to: &ConnectionHandle) {
        let id = wire(Class::Player, p.id);
        let b = p.player;
        // 玩家的头总是朝看的方向，不另发
        let turn = [b.y_rot, b.x_rot];
        let stamp = self.stamp;
        let e = self.people.entry(id).or_insert_with(|| {
            let uuid = Uuid(p.me.id());
            self.arrived.retain(|id| *id != p.id);
            self.arrived.push(p.id);
            let _ = to.send(ClientboundAddEntity {
                id,
                uuid,
                ty: 0,
                pos: b.pos.to_array(),
                movement: [0.0; 3],
                x_rot: b.x_rot,
                y_rot: b.y_rot,
                y_head_rot: b.y_head_rot,
                data: b.on_ground as i32,
            });
            Entry { uuid, added: true, at: Track::new(b.pos, turn, b.on_ground), items: Items::default(), worn: Vec::new(), swings: p.swings.0, stamp }
        });
        let (items, worn) = (b.shown(), worn(p.inv));
        let mut changed: Vec<DataValue> = items.iter().zip(&e.items).enumerate().filter(|(_, (a, b))| a != b).map(|(k, (a, _))| put_int(k, *a)).collect();
        e.worn.resize(worn.len(), None);
        let mut bytes = changed.len() * 16;
        for (k, (a, old)) in worn.iter().zip(&mut e.worn).enumerate() {
            if a == old {
                continue;
            }
            if to.queued_bytes() >= super::inventory::BUSY {
                break;
            }
            let value = put_worn(k, a);
            let size = 12 + value.value.len();
            if bytes + size > (8 << 20) - 32 {
                let _ = to.send(ClientboundSetEntityData { id, packed_items: std::mem::take(&mut changed) });
                bytes = 0;
            }
            bytes += size;
            changed.push(value);
            *old = a.clone();
        }
        e.items = items;
        e.at.glide(id, b.pos, turn, b.on_ground, (every, !changed.is_empty()), to);
        if !changed.is_empty() {
            let _ = to.send(ClientboundSetEntityData { id, packed_items: changed });
        }
        if e.swings != p.swings.0 {
            e.swings = p.swings.0;
            let animation = SwingAnimation { ty: SwingAnimationType::Whack, duration: p.swings.1 as i32 };
            let hand = if p.swings.2 { InteractionHand::OffHand } else { InteractionHand::MainHand };
            let _ = to.send(ClientboundSwingAnimation { entity_id: id, hand, animation });
        }
    }
}
