//! 每刻一次：取走各处记下的事，再拿玩家现在的样子和上一刻比（openspec 变更 advancements design.md D1、D2），
//! 照原版 26.3 `ServerPlayer.{tick,doTick,resetFallDistance,onInsideBlock}`、`AbstractContainerMenu.broadcastChanges`。

use super::{Done, Trigger};
use crate::commands::exec::Ctx;
use crate::commands::{ALL_SLOTS, Commands, EntityId, Host};
use crate::item::{Slot, Stack};
use crate::vitals::{Cause, Effect};
use glam::{DVec3, IVec3};
use world::AIR;

/// 上一刻的玩家。刚进世界时物品栏是空的，所以身上有的各触发一次，原版也是。
pub(in crate::commands) struct Watch {
    slots: [Slot; ALL_SLOTS],
    effects: Vec<(Effect, u8)>,
    asleep: bool,
    riding: bool,
    /// 从哪开始摔的。
    falling: Option<DVec3>,
    ticks: u64,
}

impl Default for Watch {
    fn default() -> Self {
        Self { slots: [const { None }; ALL_SLOTS], effects: Vec::new(), asleep: false, riding: false, falling: None, ticks: 0 }
    }
}

/// `Inventory` 的格子数：引擎没有的 `body`、`saddle` 两格总是空的。
const EXTRA_EMPTY: i32 = 2;

/// 玩家挨打只记了是哪种生物：算在最近的那只头上。
fn blame(host: &dyn Host, t: Trigger, d: &mut Done) {
    let Some(hit) = &mut d.hit else { return };
    let Some(kind) = hit.cause.and_then(Cause::mob) else { return };
    if hit.by.is_some() {
        return;
    }
    let at = host.player().pos;
    let near = host.mobs().list.iter().filter(|m| m.kind == kind).min_by(|a, b| a.pos.distance_squared(at).total_cmp(&b.pos.distance_squared(at)));
    let who = near.map(|m| EntityId::Mob(m.id));
    (hit.by, hit.direct) = (who, who);
    if t == Trigger::EntityKilledPlayer {
        d.who.extend(who);
    }
}

impl Commands {
    /// 每刻一次。
    pub(in crate::commands) fn notice(&mut self, host: &mut dyn Host) {
        self.settle(host);
        let mut list = Vec::new();
        self.compare(host, &mut list);
        let mut c = Ctx::new(self, host);
        for (t, d) in list {
            c.fire(t, &d);
        }
        c.flush();
        let on = self.progress.on();
        host.level_mut().notes.on = on;
    }

    /// 处理完各处记下的事。玩家执行命令之前也要：先做的事先算。
    pub(in crate::commands) fn settle(&mut self, host: &mut dyn Host) {
        let mut list = std::mem::take(&mut host.level_mut().notes.list);
        host.with_mobs(&mut |mobs, _| list.append(&mut mobs.out.done));
        let me = self.myself();
        for (t, mut d) in list {
            // 记的时候不知道是谁做的（[`EntityId::DOER`]），现在知道了
            let hit = d.hit.iter_mut().flat_map(|h| [&mut h.by, &mut h.direct]).flatten();
            for e in hit.chain(&mut d.who).filter(|e| **e == EntityId::DOER) {
                *e = me;
            }
            blame(host, t, &mut d);
            let mut c = Ctx::new(self, host);
            if let Some(batch) = d.smelted.take() {
                let ids: Vec<_> = batch.iter().map(|id| id.as_str().to_string()).collect();
                c.learn(&ids);
                for id in ids {
                    d.id = id;
                    c.fire(t, &d);
                }
                continue;
            }
            c.fire(t, &d);
            // `RecipeCraftingHolder.awardUsedRecipes`：合成过的就学会了
            if t == Trigger::RecipeCrafted {
                c.learn(std::slice::from_ref(&d.id));
            }
        }
    }

    /// 从状态看得出来的那几种。
    fn compare(&mut self, host: &dyn Host, out: &mut Vec<(Trigger, Done)>) {
        let on = self.progress.on();
        let seated = self.rides(self.myself()).is_some();
        let mut add = |t: Trigger, d: Done| {
            if on & t.bit() != 0 {
                out.push((t, d));
            }
        };
        let w = &mut self.watch;
        let p = host.player();
        w.ticks += 1;
        add(Trigger::Tick, Done::default());
        if w.ticks % 20 == 0 {
            add(Trigger::Location, Done::default());
        }

        let now: [Slot; ALL_SLOTS] = std::array::from_fn(|i| host.slot(i));
        if now != w.slots {
            let items: Vec<Stack> = now.iter().cloned().flatten().collect();
            let full = items.iter().filter(|s| s.count >= s.max()).count() as i32;
            let used = items.len() as i32;
            let slots = [full, now.len() as i32 - used + EXTRA_EMPTY, used];
            for (new, old) in now.iter().zip(&w.slots).filter(|(a, b)| a != b) {
                if let (Some(n), Some(o)) = (new, old)
                    && n.damage > o.damage
                    && n.same(&Stack { damage: n.damage, ..o.clone() })
                {
                    add(Trigger::ItemDurabilityChanged, Done { item: old.clone(), worn: n.damage as i32, ..Done::default() });
                }
                add(Trigger::InventoryChanged, Done { item: new.clone(), items: items.clone(), slots, ..Done::default() });
            }
            w.slots = now;
        }

        let effects: Vec<(Effect, u8)> = p.vitals.effects.iter().map(|e| (e.0, e.2)).collect();
        if effects != w.effects {
            w.effects = effects;
            add(Trigger::EffectsChanged, Done::default());
        }
        if p.vitals.asleep && !w.asleep {
            add(Trigger::SleptInBed, Done::default());
        }
        let riding = seated || host.riding().is_some();
        if riding && !w.riding {
            add(Trigger::StartedRiding, Done::default());
        }
        (w.asleep, w.riding) = (p.vitals.asleep, riding);

        if p.fall_distance > 0.0 {
            w.falling.get_or_insert(p.pos);
        } else if let Some(from) = w.falling.take()
            && p.alive()
        {
            add(Trigger::FallFromHeight, Done { from, ..Done::default() });
        }

        if p.alive() && on & Trigger::EnterBlock.bit() != 0 {
            let b = p.bbox();
            let [min, max] = [b.min + 1e-5, b.max - 1e-5].map(|v| v.floor().as_ivec3());
            for y in min.y..=max.y {
                for z in min.z..=max.z {
                    for x in min.x..=max.x {
                        let at = IVec3::new(x, y, z);
                        let id = host.view().block(at);
                        if id != AIR {
                            add(Trigger::EnterBlock, Done { block: Some((at, id)), ..Done::default() });
                        }
                    }
                }
            }
        }
    }
}
