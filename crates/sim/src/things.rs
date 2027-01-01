//! 摆着不会自己走的东西：展示框（ItemFrame）、盔甲架（ArmorStand）。
//!
//! 原版它们是实体，每个每刻都跑一遍；这里就是 Level 里的两个数组：展示框隔 10 刻看一眼墙还在不在，盔甲架只有悬空时才算下落。

use crate::armor::{Equippable, SLOTS};
use crate::collide::{Aabb, Blocks, Ctx, collect, collide_with_shapes};
use crate::item::{Slot, Stack};
use crate::level::{Event, Kind, Level, kind};
use crate::place::{Edits, dir_of, vec};
use glam::{DVec3, IVec3};
use world::blocks::{flag, reg};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// 占着哪一格、朝哪（背后那格是墙）。
    pub pos: IVec3,
    pub dir: usize,
    pub glow: bool,
    pub item: Slot,
    /// 转了几个 45°。
    pub rot: u8,
}

impl Frame {
    pub fn map(&self) -> Option<u32> {
        self.item.as_ref().filter(|s| s.tag != 0 && crate::map::is_map(s)).map(|s| crate::rules::map_id(s.tag))
    }

    pub fn bbox(&self) -> Aabb {
        let half = if self.map().is_some() { 0.5 } else { 0.375 };
        let n = vec(self.dir).as_dvec3();
        let c = self.pos.as_dvec3() + 0.5 - n * 0.46875;
        let h = DVec3::splat(half) * (DVec3::ONE - n.abs()) + n.abs() * 0.03125;
        Aabb::new(c - h, c + h)
    }

    fn sound(&self, what: &str) -> String {
        format!("entity.{}item_frame.{what}", if self.glow { "glow_" } else { "" })
    }
}

/// 盔甲架能放东西的地方：胸口（鞘翅、别的胸甲）、头上（南瓜头、头颅、头盔）、腿（护腿）。
pub const CHEST: usize = 0;
pub const HEAD: usize = 1;
pub const LEGS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    pub pos: DVec3,
    pub old: DVec3,
    pub vel: DVec3,
    pub yaw: f32,
    pub gear: [Slot; 3],
    /// 上次被打是什么时候（连着打两下才拆）。
    pub hit: u64,
    pub on_ground: bool,
    /// 见 [`crate::object`]，新建时写 0。
    pub key: u32,
}

impl Stand {
    pub fn bbox(&self) -> Aabb {
        Aabb::at_feet(self.pos, 0.5, 1.975)
    }
}

/// 能戴在头上的。
pub(crate) fn headgear(n: &str) -> bool {
    n == "carved_pumpkin" || n.ends_with("_head") || n.ends_with("_skull")
}

fn gear_slot(s: &Stack) -> Option<usize> {
    let n = s.name();
    if n == "elytra" {
        return Some(CHEST);
    }
    if headgear(n) {
        return Some(HEAD);
    }
    // 这里的盔甲架没有脚那格，靴子放不上
    crate::armor::armor(s.id).and_then(|a| [None, Some(LEGS), Some(CHEST), Some(HEAD)][a.slot])
}

/// 准星能指着的。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Frame(usize),
    Stand(usize),
}

impl Level {
    /// 发射器往 `cell` 里头一个穿得上的盔甲架上穿一件（`ArmorStand.canUseSlot`：没有胳膊，手里不收）。
    pub(crate) fn dress_stand(&mut self, cell: &Aabb, e: &Equippable, s: Stack) -> bool {
        let Some(k) = [("legs", LEGS), ("chest", CHEST), ("head", HEAD)].iter().find(|(n, _)| *n == SLOTS[e.slot]).map(|x| x.1) else { return false };
        if !e.can_be_equipped_by("minecraft:armor_stand", &self.entity_tags) {
            return false;
        }
        let Some(stand) = self.stands.iter_mut().find(|o| o.gear[k].is_none() && o.bbox().intersects(cell)) else { return false };
        stand.gear[k] = Some(s);
        let pos = stand.pos;
        self.play_sound(pos, &e.sound, "neutral", 1.0, 1.0);
        true
    }

    /// 准星指着哪个：返回它和距离。
    pub fn pick_thing(&self, from: DVec3, dir: DVec3, range: f64) -> Option<(Target, f64)> {
        let to = from + dir * range;
        let near = |p: DVec3| p.distance_squared(from) < (range + 2.0) * (range + 2.0);
        let frames = self.frames.iter().enumerate().filter(|(_, f)| near(f.pos.as_dvec3())).filter_map(|(i, f)| Some((Target::Frame(i), f.bbox().ray(from, to)?)));
        let stands = self.stands.iter().enumerate().filter(|(_, s)| near(s.pos)).filter_map(|(i, s)| Some((Target::Stand(i), s.bbox().ray(from, to)?)));
        frames.chain(stands).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(t, k)| (t, k * range))
    }

    /// 这一格朝 dir 的展示框给比较器的信号（ItemFrame.getAnalogOutput）。
    pub(crate) fn frame_signal(&self, p: IVec3, dir: usize) -> u8 {
        self.frames.iter().find(|f| f.pos == p && f.dir == dir && f.item.is_some()).map_or(0, |f| f.rot + 1)
    }
}

impl Edits<'_> {
    /// HangingEntity.survives：背后是实心的（中继器、比较器也行）。
    fn holds(&self, p: IVec3, dir: usize) -> bool {
        let back = self.get(p - vec(dir));
        reg().state(back).flag(flag::BLOCKS_MOTION) || dir / 2 != 1 && matches!(kind(back), Kind::Repeater | Kind::Comparator)
    }

    /// 放一个展示框。
    pub fn hang(&mut self, p: IVec3, dir: usize, glow: bool) -> bool {
        let f = Frame { pos: p, dir, glow, item: None, rot: 0 };
        let mut boxes = Vec::new();
        collect(self, &f.bbox().deflate(1e-4), Ctx::default(), &mut boxes);
        if !self.holds(p, dir) || !boxes.is_empty() || self.lv.frames.iter().any(|o| o.pos == p && o.dir == dir) {
            return false;
        }
        self.lv.frames.push(f.clone());
        self.lv.sound(p, f.sound("place"), 1.0, 1.0);
        true
    }

    /// ItemFrame.interact：放东西进去、转一格。返回有没有反应；放进去了要扣手里的。
    pub fn use_frame(&mut self, i: usize, held: Slot) -> (bool, bool) {
        let f = self.lv.frames[i].clone();
        match (&f.item, held) {
            (None, None) => (false, false),
            (None, Some(s)) => {
                let now = Frame { item: s.with(1), rot: 0, ..f.clone() };
                self.lv.frames[i] = now;
                self.lv.sound(f.pos, f.sound("add_item"), 1.0, 1.0);
                self.analog_changed(f.pos);
                (true, true)
            }
            (Some(_), _) => {
                self.lv.frames[i].rot = (f.rot + 1) % 8;
                self.lv.sound(f.pos, f.sound("rotate_item"), 1.0, 1.0);
                self.analog_changed(f.pos);
                (true, false)
            }
        }
    }

    /// 打一下：先掉里面的东西，空的才掉框。keep = 创造模式，不掉东西。
    pub fn hit_frame(&mut self, i: usize, keep: bool) {
        let f = self.lv.frames[i].clone();
        if let Some(s) = f.item.clone() {
            (self.lv.frames[i].item, self.lv.frames[i].rot) = (None, 0);
            self.lv.sound(f.pos, f.sound("remove_item"), 1.0, 1.0);
            if !keep {
                self.spill(&f, s);
            }
            self.analog_changed(f.pos);
        } else {
            self.break_frame(i, !keep);
        }
    }

    fn spill(&mut self, f: &Frame, s: Stack) {
        // ItemFrame.dropItem：entity_drops 关着时框和框里的东西都不掉
        if !self.lv.game_rules.on(crate::gamerules::Rule::ENTITY_DROPS) {
            return;
        }
        let n = vec(f.dir).as_dvec3();
        self.lv.events.push(Event::Throw { pos: f.pos.as_dvec3() + DVec3::new(0.5, 0.4, 0.5) - n * 0.3, vel: n * 0.1 + DVec3::Y * 0.1, stack: s });
    }

    fn break_frame(&mut self, i: usize, drop: bool) {
        let f = self.lv.frames.swap_remove(i);
        self.lv.sound(f.pos, f.sound("break"), 1.0, 1.0);
        // ItemFrame.dropItem：规则 `entity_drops` 关着时框和里面的东西都不掉
        if drop && self.lv.game_rules.on(crate::gamerules::Rule::ENTITY_DROPS) {
            let own = Stack::named(if f.glow { "glow_item_frame" } else { "item_frame" }, 1);
            for s in [own, f.item.clone()].into_iter().flatten() {
                self.spill(&f, s);
            }
        }
        self.analog_changed(f.pos);
    }

    /// ArmorStandItem.useOn：放得下才放，朝着人、每 45° 一档。
    pub fn put_stand(&mut self, p: IVec3, yaw: f32) -> bool {
        let pos = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let s = Stand { pos, old: pos, vel: DVec3::ZERO, yaw: ((yaw - 180.0 + 22.5).rem_euclid(360.0) / 45.0).floor() * 45.0, gear: [const { None }; 3], hit: 0, on_ground: false, key: 0 };
        let b = s.bbox();
        if !crate::collide::no_collision(self, &b.deflate(1e-4), Ctx::default()) || self.lv.stands.iter().any(|o| o.bbox().intersects(&b)) || self.lv.bodies.iter().any(|o| o.bbox.intersects(&b)) {
            return false;
        }
        self.lv.stands.push(s);
        self.lv.sound(p, "entity.armor_stand.place", 0.75, 0.8);
        true
    }

    /// ArmorStand.interactAt：拿着能穿的就换上去，空手就取下来。返回 None = 没反应，Some(手里变成什么)。
    pub fn use_stand(&mut self, i: usize, held: Slot, point: DVec3) -> Option<Slot> {
        let s = &mut self.lv.stands[i];
        let y = point.y - s.pos.y;
        let k = match &held {
            Some(h) => gear_slot(h)?,
            // ArmorStand.getClickedSlot：胸 0.9..1.6、腿 0.4..1.2、头 1.6 以上
            None if (0.9..1.6).contains(&y) && s.gear[CHEST].is_some() => CHEST,
            None if (0.4..1.2).contains(&y) && s.gear[LEGS].is_some() => LEGS,
            None if y >= 1.6 && s.gear[HEAD].is_some() => HEAD,
            None => return None,
        };
        let was = s.gear[k].clone();
        if held.is_none() && was.is_none() || held.as_ref().is_some_and(|h| h.count > 1) && was.is_some() {
            return None;
        }
        s.gear[k] = held.as_ref().and_then(|h| h.with(1));
        let at = s.pos;
        self.lv.events.push(Event::Sound { pos: at, name: match &held {
                Some(h) if h.name() == "elytra" => "item.armor.equip_elytra",
                Some(h) => crate::armor::armor(h.id).and_then(|a| a.equip_sound).unwrap_or("item.armor.equip_generic"),
                None => "item.armor.equip_generic",
            }
            .into(), volume: 1.0, pitch: 1.0 });
        Some(match held.and_then(|h| h.with(h.count - 1)) {
            Some(rest) => Some(rest),
            None => was,
        })
    }

    /// 打盔甲架：5 刻里打两下（创造一下）就拆。
    pub fn hit_stand(&mut self, i: usize, creative: bool) {
        let now = self.lv.time;
        let s = self.lv.stands[i].clone();
        if !creative && (s.hit == 0 || now.saturating_sub(s.hit) > 5) {
            self.lv.stands[i].hit = now.max(1);
            self.lv.events.push(Event::Sound { pos: s.pos, name: "entity.armor_stand.hit".into(), volume: 0.3, pitch: 1.0 });
            return;
        }
        self.break_stand(i, !creative);
    }

    fn break_stand(&mut self, i: usize, own: bool) {
        let s = self.lv.stands.swap_remove(i);
        self.lv.events.push(Event::Sound { pos: s.pos, name: "entity.armor_stand.break".into(), volume: 1.0, pitch: 1.0 });
        if let Some(id) = reg().item("oak_planks") {
            self.lv.events.push(Event::Bits { id, pos: s.pos + DVec3::Y * 1.3, count: 10 });
        }
        let own = own.then(|| Stack::named("armor_stand", 1)).flatten();
        // ArmorStand.brokenByPlayer / brokenByAnything 用 Block.popResource：看规则 `block_drops`
        let drops = self.lv.game_rules.on(crate::gamerules::Rule::BLOCK_DROPS);
        for x in own.into_iter().chain(s.gear.into_iter().flatten()).filter(|_| drops) {
            self.lv.events.push(Event::Throw { pos: s.pos + DVec3::Y, vel: DVec3::Y * 0.1, stack: x });
        }
    }

    /// 炸到的全掉下来。
    pub(crate) fn blast_things(&mut self, c: DVec3, r: f64) {
        for i in (0..self.lv.frames.len()).rev() {
            if self.lv.frames[i].bbox().center().distance(c) < r && self.loaded_at(self.lv.frames[i].pos) {
                self.break_frame(i, true);
            }
        }
        for i in (0..self.lv.stands.len()).rev() {
            if self.lv.stands[i].bbox().center().distance(c) < r && self.loaded_at(self.lv.stands[i].pos.floor().as_ivec3()) {
                self.break_stand(i, true);
            }
        }
    }

    pub(crate) fn tick_things(&mut self) {
        if self.lv.time % 10 == 0 {
            for i in (0..self.lv.frames.len()).rev() {
                let f = self.lv.frames[i].clone();
                let Some(back) = f.pos.checked_sub(vec(f.dir)) else { continue };
                if self.height.contains(f.pos.y) && self.height.contains(back.y) && self.loaded_at(f.pos) && self.loaded_at(back) && !self.holds(f.pos, f.dir) {
                    self.break_frame(i, true);
                }
            }
        }
        let time = self.lv.time;
        let mut boxes = Vec::new();
        for i in (0..self.lv.stands.len()).rev() {
            let mut s = self.lv.stands[i].clone();
            s.old = s.pos;
            let (cx, cz) = (s.pos.x.floor() as i32, s.pos.z.floor() as i32);
            if !self.column_loaded(cx, cz) {
                continue;
            }
            if s.pos.y < self.height.void() {
                self.lv.stands.swap_remove(i);
                continue;
            }
            if !s.on_ground || (time + i as u64) % 10 == 0 {
                s.vel.y -= 0.08;
                let b = s.bbox();
                let reach = b.expand_towards(s.vel);
                collect(self, &reach, Ctx::default(), &mut boxes);
                self.lv.border.bounds().walls(s.pos, &reach, &mut boxes);
                let m = collide_with_shapes(s.vel, &b, &boxes);
                s.on_ground = s.vel.y < 0.0 && m.y != s.vel.y;
                s.pos += m;
                s.vel = if s.on_ground { DVec3::ZERO } else { DVec3::new(m.x * 0.91, m.y * 0.98, m.z * 0.91) };
            }
            self.lv.stands[i] = s;
        }
    }
}

/// 点了方块的哪一面就挂在哪一面。
pub fn frame_spot(pos: IVec3, normal: IVec3) -> (IVec3, usize) {
    (pos + normal, dir_of(normal))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::View;

    #[test]
    fn 展示框的支撑坐标越界时跳过检查() {
        let mut lv = Level::new(1);
        lv.time = 10;
        lv.frames.push(Frame { pos: IVec3::new(i32::MIN, 64, 0), dir: 0, glow: false, item: None, rot: 0 });
        Edits::new(&|_: IVec3| world::AIR, &mut lv).tick_things();
        assert_eq!(lv.frames.len(), 1);
    }

    #[test]
    fn frames_and_stands() {
        let stone = reg().default_of("stone").unwrap();
        let w = move |p: IVec3| if p.y < 64 || p.z < 0 && p.y < 70 { stone } else { world::AIR };
        let mut lv = Level::new(1);
        let at = IVec3::new(0, 66, 0);
        let mut e = Edits::new(&w, &mut lv);
        // 南面的墙：朝 +Z
        assert!(e.hang(at, 4, false) && !e.hang(at, 4, true) && !e.hang(at, 0, false));
        assert_eq!(e.use_frame(0, Stack::named("compass", 3)), (true, true));
        assert_eq!(e.use_frame(0, None), (true, false));
        assert_eq!(e.lv.frame_signal(at, 4), 2);
        assert!(e.put_stand(IVec3::new(3, 64, 3), 10.0) && !e.put_stand(IVec3::new(3, 64, 3), 10.0));
        let top = DVec3::new(3.5, 65.7, 3.5);
        assert_eq!(e.use_stand(0, Stack::named("elytra", 1), top), Some(None));
        // 空手：按点的高度取（ArmorStand.getClickedSlot），头那么高点不到胸口
        assert_eq!(e.use_stand(0, None, top), None);
        let chest = DVec3::new(3.5, 65.2, 3.5);
        assert_eq!(e.use_stand(0, None, chest).flatten().map(|s| s.name()), Some("elytra"));
        assert_eq!(e.use_stand(0, Stack::named("stone", 1), top), None);
        let (t, d) = e.lv.pick_thing(DVec3::new(0.5, 66.5, 3.0), DVec3::NEG_Z, 4.5).unwrap();
        assert!(t == Target::Frame(0) && (d - 2.9375).abs() < 0.01, "{d}");
        e.hit_frame(0, false);
        assert!(e.lv.frames.len() == 1 && e.lv.frames[0].item.is_none());
        e.hit_stand(0, false);
        assert_eq!(e.lv.stands.len(), 1);
        e.hit_stand(0, false);
        assert_eq!(e.lv.stands.len(), 0);
        drop(e);
        // 墙没了，框自己掉
        let air = move |p: IVec3| if p.y < 64 { stone } else { world::AIR };
        for _ in 0..12 {
            lv.tick(&air as &dyn View, IVec3::new(0, 64, 0), 2);
        }
        assert!(lv.frames.is_empty());
    }
}
