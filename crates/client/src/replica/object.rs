//! 展示框、盔甲架、落沙、TNT 这些的副本（openspec 变更 world-objects-sync）。发的一半在 `server/src/sync/object.rs`。

use super::entity::Glide;
use glam::DVec3;
use protocol::game::entity::*;
use protocol::{CodecError, Received};
use server::sync::entity::{Class, unwire};
use server::sync::flight::{self, Fly, Motion};
use server::sync::object::{ALL, ANGLE, GEAR, MOTION, Thing, read, read_angle};
use sim::border::Bounds;
use sim::collide::Blocks;
use sim::level::Level;
use sim::object::Ident;
use std::collections::BTreeMap;

struct Kept {
    ty: u32,
    /// 收到的位置，一批收齐了再放（[`Objects::settle`]）。
    pos: DVec3,
    /// 刚出现：不从别处滑过来。
    fresh: bool,
    /// 收到了位置还没放。
    news: bool,
    glide: Glide,
    /// 出现以后走过几刻，数到 [`FLASH`] 为止。
    age: u8,
    /// 状态跟着在后面的包里。
    thing: Option<Thing>,
}

/// 一道闪电亮几刻。再闪一次换了种子，是新的一个。
const FLASH: u8 = 2;

#[test]
fn 经验球两刻之间到包不能提前再飞一步() {
    let mut objects = Objects::default();
    let pos = DVec3::Y * 64.0;
    objects.of.insert(1, Kept {
        ty: 9, pos, fresh: true, news: false, glide: Glide::default(), age: 0,
        thing: Some(Thing::Orb(sim::orb::Orb::new(pos, DVec3::Y, 1))),
    });
    objects.settle(false);
    assert!(objects.of[&1].fresh);
    objects.settle(true);
    assert!(!objects.of[&1].fresh);
    let o = objects.of.get_mut(&1).unwrap();
    o.news = true;
    o.pos = pos + DVec3::Y;
    objects.settle(false);
    assert!(objects.of[&1].news);
    assert_eq!(objects.orb(1).unwrap().pos, pos + DVec3::Y);
    objects.settle(true);
    assert!(!objects.of[&1].news);
    let Some(Thing::Orb(orb)) = &mut objects.of.get_mut(&1).unwrap().thing else { panic!() };
    orb.following = Some(42);
    objects.forget_player(41);
    assert_eq!(objects.orb(1).unwrap().following, Some(42));
    objects.forget_player(42);
    assert_eq!(objects.orb(1).unwrap().following, None);
}

#[derive(Default)]
pub struct Objects {
    of: BTreeMap<u32, Kept>,
    /// 本批收包时见过的球和捡走它的玩家。移除包只删世界里的球。
    pub takes: Vec<(sim::orb::Orb, u32)>,
}

impl Objects {
    pub fn orb(&self, key: u32) -> Option<&sim::orb::Orb> {
        match self.of.get(&key)?.thing.as_ref()? {
            Thing::Orb(o) => Some(o),
            _ => None,
        }
    }

    pub fn len(&self) -> usize {
        self.of.len()
    }

    pub fn is_empty(&self) -> bool {
        self.of.is_empty()
    }

    /// 编号和样子，按编号排。
    pub fn iter(&self) -> impl Iterator<Item = (u32, &Thing)> {
        self.of.iter().filter_map(|(k, o)| Some((*k, o.thing.as_ref()?)))
    }

    /// 一刻的包收完、[`Self::settle`] 之前：没收到新位置的落沙、TNT、瓶子自己走一刻，和服务端算的一样
    /// （openspec 变更 net-entity-pace）。
    pub fn fly<'a>(&mut self, w: &impl Blocks, border: &Bounds, players: impl Fn() -> &'a [sim::orb::Near]) {
        let mut scratch = sim::orb::ReplayScratch::default();
        for o in self.of.values_mut().filter(|o| !o.fresh) {
            if let Some(Thing::Orb(orb)) = &mut o.thing {
                orb.age = orb.age.saturating_add(1);
                if o.glide.on && !o.news {
                    orb.replay(w, border, players(), &mut scratch);
                    o.glide.went = true;
                }
            } else if o.glide.on && !o.news && let Some(t) = &mut o.thing {
                t.replay(w, border);
                o.glide.went = true;
            }
        }
    }

    /// 一批包收完。`ticked` = 走完了一刻，不是两刻之间补发的。
    pub fn settle(&mut self, ticked: bool) {
        for o in self.of.values_mut() {
            let (to, fresh, news) = (o.pos, o.fresh, o.news);
            // 两刻之间先摆好球，下一次 fly 仍要知道本刻已经收到位置。
            if ticked || o.ty != 9 {
                (o.fresh, o.news) = (false, false);
            }
            let glide = Some(&mut o.glide).filter(|g| g.on && !fresh && !news);
            let step = |pos: &mut DVec3, old: &mut DVec3| {
                if let Some(g) = glide {
                    g.rest(ticked, *pos, old);
                    return;
                }
                if fresh {
                    *old = to;
                } else if ticked {
                    *old = *pos;
                }
                *pos = to;
            };
            match &mut o.thing {
                Some(Thing::Stand(s)) => step(&mut s.pos, &mut s.old),
                Some(Thing::Orb(orb)) => step(&mut orb.pos, &mut orb.old),
                Some(Thing::Falling(f)) => step(&mut f.pos, &mut f.old),
                Some(Thing::Tnt(t)) => step(&mut t.pos, &mut t.old),
                Some(Thing::Thrown(t)) => step(&mut t.pos, &mut t.old),
                Some(Thing::Timber(t)) => step(&mut t.pos, &mut t.old),
                // 走一刻；刚说过半径的这一刻不走。散没散由服务端说
                Some(Thing::Cloud(c)) if ticked && !fresh && !news => _ = c.grow_old(),
                // 不会动的，或者位置写在状态里
                Some(Thing::Frame(_) | Thing::Bolt(_) | Thing::Moving(..) | Thing::Cloud(_)) | None => {}
            }
        }
    }

    /// 走完一刻、包收完以后：这一刻有没有闪电照亮天空（`LightningBolt.tick` 的 `setSkyFlashTime`）。
    pub fn flash(&mut self) -> bool {
        let mut lit = false;
        for o in self.of.values_mut().filter(|o| matches!(o.thing, Some(Thing::Bolt(_))) && o.age < FLASH) {
            o.age += 1;
            lit = true;
        }
        lit
    }

    /// 一刻开头，在收这一刻的包之前：这一刻没再歪的树，画的时候不能又歪一遍。
    pub fn tick(&mut self) {
        for o in self.of.values_mut() {
            if let Some(Thing::Timber(t)) = &mut o.thing {
                t.angle_o = t.angle;
            }
        }
    }

    /// 是这一类的编号才认；`remove_entities` 一次只会是一类的。
    pub fn packet(&mut self, p: &Received) -> bool {
        let mine = |id: i32| if let (Class::Object, k) = unwire(id) { Some(k) } else { None };
        if let Some(p) = p.get::<ClientboundAddEntity>() {
            let Some(k) = mine(p.id) else { return false };
            self.of.insert(k, Kept { ty: p.ty, pos: p.pos.into(), fresh: true, news: false, glide: Glide::default(), age: 0, thing: None });
        } else if let Some(p) = p.get::<ClientboundTakeItemEntity>() {
            let Some(k) = mine(p.item_id) else { return false };
            if let (Class::Player, by) = unwire(p.player_id)
                && let Some(Thing::Orb(orb)) = self.of.get(&k).and_then(|o| o.thing.as_ref())
            {
                self.takes.push((orb.clone(), by));
            }
        } else if let Some(p) = p.get::<ClientboundSetEntityData>() {
            let Some(k) = mine(p.id) else { return false };
            for v in &p.packed_items {
                if let Err(e) = self.data(k, v) {
                    eprintln!("物件 {k} 的状态读不出来：{e}");
                }
            }
        } else if let Some(p) = p.get::<ClientboundEntityPositionSync>() {
            let Some(k) = mine(p.id) else { return false };
            if let (Some(o), Some(at)) = (self.of.get_mut(&k), p.position.end_position()) {
                if o.ty != 9 || server::sync::object::valid_orb_pos(at.into()) {
                    (o.pos, o.news) = (at.into(), true);
                }
            }
        } else if let Some(p) = p.get::<ClientboundRemoveEntities>() {
            for &wire in &p.entity_ids {
                if let (Class::Player, id) = unwire(wire) {
                    self.forget_player(id);
                }
            }
            if p.entity_ids.first().and_then(|&id| mine(id)).is_none() {
                return false;
            }
            p.entity_ids.iter().filter_map(|&id| mine(id)).for_each(|k| _ = self.of.remove(&k));
        } else {
            return false;
        }
        true
    }

    fn forget_player(&mut self, id: u32) {
        for o in self.of.values_mut() {
            if let Some(Thing::Orb(orb)) = &mut o.thing && orb.following == Some(id) {
                orb.following = None;
            }
        }
    }

    fn data(&mut self, k: u32, v: &DataValue) -> Result<(), CodecError> {
        // 已经没了的：可靠的包按次序到，不会先说状态后说出现
        let Some(o) = self.of.get_mut(&k) else { return Ok(()) };
        if v.serializer == DataValue::LARGE_ITEM && !(v.id == ALL && matches!(o.ty, 0 | 1 | 4 | 8) || o.ty == 1 && (GEAR..GEAR + 3).contains(&v.id)) {
            return Err(CodecError::new("这个实体状态不能带大物品"));
        }
        if v.id == ANGLE {
            if let Some(Thing::Timber(t)) = &mut o.thing {
                (t.angle_o, t.angle) = (t.angle, read_angle(v)?);
            }
            return Ok(());
        }
        if v.id == MOTION {
            let (vel, count) = if o.ty == 9 { flight::read_orb(v)? } else { flight::read(v)? };
            if let Some(t) = &mut o.thing {
                // 位置在另一个包里，一批收齐了再放
                t.set_motion(Motion { vel, count, ..t.motion() });
                if matches!(t, Thing::Orb(_)) {
                    // 只发速度时，位置用本地走到的这一刻，不能退回上次的位置。
                    if !o.news {
                        o.pos = t.pos();
                    }
                    o.news = true;
                }
                o.glide.on = true;
            }
            return Ok(());
        }
        if let Some(slot) = v.id.checked_sub(GEAR) {
            if let Some(Thing::Stand(s)) = &mut o.thing
                && let Some(dst) = s.gear.get_mut(slot as usize)
            {
                *dst = server::stack::read(&server::sync::item::read_stack(v)?)?;
            }
            return Ok(());
        }
        let mut now = read(o.ty, k, o.pos, v, server::stack::read)?;
        // 样子变了，位置还是上一次的那两个，速度也是
        match (&mut now, &o.thing) {
            (Thing::Stand(a), Some(Thing::Stand(b))) => (a.pos, a.old) = (b.pos, b.old),
            (Thing::Falling(a), Some(Thing::Falling(b))) => (a.pos, a.old, a.vel) = (b.pos, b.old, b.vel),
            (Thing::Tnt(a), Some(Thing::Tnt(b))) => (a.pos, a.old, a.vel) = (b.pos, b.old, b.vel),
            (Thing::Thrown(a), Some(Thing::Thrown(b))) => (a.pos, a.old, a.vel) = (b.pos, b.old, b.vel),
            (Thing::Orb(a), Some(Thing::Orb(b))) => {
                let (value, following) = (a.value, a.following);
                a.clone_from(b);
                (a.value, a.following) = (value, following);
            }
            _ => {}
        }
        o.news |= matches!(now, Thing::Cloud(_));
        o.thing = Some(now);
        Ok(())
    }

    /// 联机：放进影子的 `Level`，画面、准星照旧从那里读。
    pub fn shadow(&self, lv: &mut Level) {
        lv.frames.clear();
        lv.stands.clear();
        lv.falling.clear();
        lv.tnt.clear();
        lv.thrown.clear();
        lv.clouds.clear();
        lv.orbs.clear();
        lv.bolts.clear();
        lv.timber.clear();
        lv.moving.clear();
        lv.objects.clear();
        for (k, t) in self.iter() {
            match t {
                Thing::Frame(f) => {
                    lv.objects.set(Ident::Frame(f.pos, f.dir), k);
                    lv.frames.push(f.clone());
                }
                Thing::Stand(s) => lv.stands.push(s.clone()),
                Thing::Falling(f) => lv.falling.push(f.clone()),
                Thing::Tnt(t) => lv.tnt.push(t.clone()),
                Thing::Thrown(t) => lv.thrown.push(t.clone()),
                Thing::Cloud(c) => lv.clouds.push(c.clone()),
                Thing::Orb(o) => lv.orbs.push(o.clone()),
                Thing::Bolt(b) => lv.bolts.push(b.clone()),
                Thing::Timber(t) => lv.timber.push(t.clone()),
                Thing::Moving(p, m) => _ = lv.moving.insert(*p, *m),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::game::types::{ITEM_STACK, ItemStack, MAX_DATA};
    use protocol::{FriendlyByteBuf, StreamCodec};

    const KEY: u32 = 1;

    fn 盔甲架() -> (Objects, DataValue) {
        let mut objects = Objects::default();
        objects.of.insert(KEY, Kept { ty: 1, pos: DVec3::ZERO, fresh: true, news: false, glide: Glide::default(), age: 0, thing: None });
        let mut value = FriendlyByteBuf::new();
        value.write_float(30.0);
        for _ in 0..3 {
            ITEM_STACK.encode(&mut value, &ItemStack::EMPTY).expect("空装备格应能编码");
        }
        let all = DataValue { id: ALL, serializer: 0, value: value.into_vec().into() };
        objects.data(KEY, &all).expect("完整的盔甲架状态应能读入");
        assert!(matches!(objects.iter().next(), Some((KEY, Thing::Stand(s))) if s.yaw == 30.0 && s.gear.iter().all(Option::is_none)));
        (objects, all)
    }

    #[test]
    fn 盔甲架拒绝不存在的装备格带大物品() {
        let (mut objects, _) = 盔甲架();
        let mut gear = DataValue { id: GEAR, serializer: DataValue::LARGE_ITEM, value: vec![0; MAX_DATA + 1].into() };
        for field in GEAR + 3..=GEAR + 5 {
            gear.id = field;
            assert!(objects.data(KEY, &gear).is_err(), "不存在的装备字段 {field} 应拒绝大物品数据");
        }
    }

    #[test]
    fn 盔甲架拒绝完整状态后的填充字节() {
        let (mut objects, mut all) = 盔甲架();
        let mut padded = all.value.to_vec();
        padded.push(0);
        all.value = padded.into();
        assert!(objects.data(KEY, &all).is_err(), "完整状态后的填充字节应报错");
    }
}
