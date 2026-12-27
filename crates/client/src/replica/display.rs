//! 展示实体、后处理效果的副本（openspec 变更 net-display）。发的一半在 `server/src/sync/display.rs`。

use glam::DVec3;
use protocol::Received;
use protocol::game::entity::*;
use protocol::game::misc::ClientboundPostEffects;
use server::sync::display::read;
use server::sync::entity::{Class, unwire};
use sim::commands::Commands;
use sim::commands::entities::Thing;
use std::collections::BTreeMap;

struct Kept {
    ty: u32,
    /// 收到的位置，一批收齐了再放（[`Display::settle`]）。
    pos: DVec3,
    /// 刚出现：不从别处滑过来。
    fresh: bool,
    rides: bool,
    /// 样子跟着在后面的包里。
    thing: Option<Thing>,
}

#[derive(Default)]
pub struct Display {
    things: BTreeMap<u32, Kept>,
    /// 上次放进影子以后变过。
    dirty: bool,
    pub effects: Vec<String>,
}

impl Display {
    /// 按编号排。
    pub fn things(&self) -> impl Iterator<Item = &Thing> {
        self.things.values().filter_map(|k| k.thing.as_ref())
    }

    /// 重新进了世界：影子里上一个世界的也要清掉。
    pub fn reset(&mut self) {
        *self = Self { dirty: true, ..Self::default() };
    }

    /// 一批包收完。`ticked` = 走完了一刻，不是两刻之间补发的。
    pub fn settle(&mut self, ticked: bool) {
        for k in self.things.values_mut() {
            let fresh = std::mem::take(&mut k.fresh);
            let Some(t) = &mut k.thing else { continue };
            if k.pos == t.pos && !ticked {
                continue;
            }
            let slide = if k.rides && !fresh { k.pos - t.pos } else { DVec3::ZERO };
            self.dirty |= (k.pos, slide) != (t.pos, t.slide);
            (t.pos, t.slide) = (k.pos, slide);
        }
    }

    /// 联机：放进影子的引擎，画面照旧从那里读。
    pub fn shadow(&mut self, engine: &mut Commands) {
        if std::mem::take(&mut self.dirty) {
            engine.show_things(self.things().cloned().collect());
        }
    }

    /// 是这一类的包就收下。
    pub fn packet(&mut self, p: &Received) -> bool {
        let mine = |id: i32| if let (Class::Display, k) = unwire(id) { Some(k) } else { None };
        if let Some(p) = p.get::<ClientboundAddEntity>() {
            let Some(k) = mine(p.id) else { return false };
            self.things.insert(k, Kept { ty: p.ty, pos: p.pos.into(), fresh: true, rides: false, thing: None });
        } else if let Some(p) = p.get::<ClientboundSetEntityData>() {
            let Some(k) = mine(p.id) else { return false };
            // 已经没了的：可靠的包按次序到，不会先说状态后说出现
            let Some(kept) = self.things.get_mut(&k) else { return true };
            for v in &p.packed_items {
                // 样子变了，位置和滑多少还是上一次的
                let (at, slide) = kept.thing.as_ref().map_or((kept.pos, DVec3::ZERO), |t| (t.pos, t.slide));
                match read(kept.ty, k, at, v) {
                    Ok((mut t, rides)) => {
                        t.slide = slide;
                        (kept.thing, kept.rides) = (Some(t), rides);
                        self.dirty = true;
                    }
                    Err(e) => eprintln!("展示实体 {k} 的样子读不出来：{e}"),
                }
            }
        } else if let Some(p) = p.get::<ClientboundEntityPositionSync>() {
            let Some(k) = mine(p.id) else { return false };
            if let (Some(kept), Some(at)) = (self.things.get_mut(&k), p.position.end_position()) {
                kept.pos = at.into();
            }
        } else if let Some(p) = p.get::<ClientboundRemoveEntities>() {
            // 一次只会是一类的
            if p.entity_ids.first().and_then(|&id| mine(id)).is_none() {
                return false;
            }
            p.entity_ids.iter().filter_map(|&id| mine(id)).for_each(|k| _ = self.things.remove(&k));
            self.dirty = true;
        } else if let Some(p) = p.get::<ClientboundPostEffects>() {
            self.effects = p.post_effects.iter().map(|e| e.to_string()).collect();
        } else {
            return false;
        }
        true
    }
}
