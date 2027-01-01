//! 蜜蜂和蜂巢（Bee、BeehiveBlockEntity）。
//!
//! 蜜蜂出来找花 → 在花上转 20 多秒采到粉 → 带粉飞过庄稼时催熟 → 回巢酿蜜，满 5 格能剪蜜脾、装瓶。
//! 夜里和下雨天待在巢里。惹了就一起来蜇，蜇完自己活不久。
//! 蜂巢不单独存成方块实体：Mobs.hives 记着每个巢里有几只、什么时候出来，离得远的不算。

use super::animal::Moment;
use super::{Act, Env, Kind, Land, Mob, Mobs, flag, flat2, nearest, turn};
use crate::collide::{self, Blocks, Ctx};
use crate::commands::nbt::{Compound, Tag};
use crate::level::{self, View};
use crate::place::{facing_of, num, vec, with};
use crate::vitals::Cause;
use glam::{DVec3, IVec3};
use world::blocks::reg;

/// 一个巢住几只。
pub const ROOM: usize = 3;
/// 去多远以内找巢、离巢多远就往回飞。
const SEARCH: f64 = 20.0;
const ROAM: f64 = 22.0;
/// 出来这么多刻还没采到就回去。
const HOMESICK: u16 = 3600;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bee {
    pub hive: Option<IVec3>,
    pub flower: Option<IVec3>,
    /// 在花上转了多少刻。
    pub sip: u16,
    /// 过多久再找花、过多久才肯回巢。
    rest: u16,
    out: u16,
    /// 出来多久了还没采到。
    idle: u16,
    /// 这趟催熟了几棵。
    crops: u8,
    /// 飞了多久还没到。
    lost: u16,
    /// 蜇完多久了。
    sting: u16,
}

/// 巢里的一只。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Guest {
    pub ticks: u32,
    /// 至少待多久。
    pub min: u32,
    pub nectar: bool,
    pub age: i32,
    pub health: f32,
    pub flower: Option<IVec3>,
}

impl Guest {
    /// 过了一刻。到 int 的上限就停住，存成物品、算年龄时都转成 int。
    fn wait(&mut self) {
        self.ticks = self.ticks.saturating_add(1).min(i32::MAX as u32);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hive {
    pub bees: Vec<Guest>,
}


impl Mob {
    pub fn angry(&self) -> bool {
        self.kind == Kind::Bee && self.target != 0
    }

    /// 蜜蜂：这就回巢，不再找花。
    pub fn go_home(&mut self) {
        (self.bee.idle, self.bee.out, self.bee.lost) = (HOMESICK + 1, 0, 0);
    }
}

fn is_hive(id: world::BlockId) -> bool {
    level::kind(id) == level::Kind::Beehive
}

/// CampfireBlock.isSmokeyPos：下面 5 格里有点着的营火。
pub fn smoky(get: impl Fn(IVec3) -> world::BlockId, p: IVec3) -> bool {
    for k in 1..=5 {
        let id = get(p - IVec3::Y * k);
        if level::kind(id) == level::Kind::Campfire {
            return reg().is(id, "lit", "true");
        }
        if reg().state(id).flag(world::blocks::flag::SOLID_RENDER) {
            return false;
        }
    }
    false
}

/// 物品上的 `minecraft:bees`（`BeehiveBlockEntity.Occupant.CODEC`），只写引擎的蜜蜂有的那几样。
impl Hive {
    pub fn to_tag(&self) -> Tag {
        let one = |g: &Guest| {
            let mut bee = Compound::from([
                ("id".to_string(), Tag::String("minecraft:bee".into())),
                ("Health".into(), Tag::Float(g.health)),
                ("Age".into(), Tag::Int(g.age)),
                ("HasNectar".into(), Tag::Byte(g.nectar as i8)),
            ]);
            if let Some(f) = g.flower {
                bee.insert("flower_pos".into(), Tag::IntArray(f.to_array().to_vec()));
            }
            Tag::Compound(Compound::from([
                ("entity_data".to_string(), Tag::Compound(bee)),
                ("ticks_in_hive".into(), Tag::Int(g.ticks as i32)),
                ("min_ticks_in_hive".into(), Tag::Int(g.min as i32)),
            ]))
        };
        Tag::List(self.bees.iter().map(one).collect())
    }

    /// 读不懂的、不是蜜蜂的跳过；命令写了三只以上的也全住进去（`storeBee` 不看满没满）。没写的照新生的蜜蜂。
    pub fn from_tag(t: &Tag) -> Self {
        let Tag::List(l) = t else { return Self::default() };
        let one = |t: &Tag| {
            let c = t.as_compound()?;
            let bee = c.get("entity_data")?.as_compound()?;
            if crate::commands::full_id(bee.get("id")?.as_str()?) != "minecraft:bee" {
                return None;
            }
            // 原版是 int
            let ticks = |k: &str, or: u32| c.get(k).and_then(Tag::as_f64).map_or(or, |v| (v as u32).min(i32::MAX as u32));
            let flower = match bee.get("flower_pos") {
                Some(Tag::IntArray(p)) if p.len() == 3 => Some(IVec3::new(p[0], p[1], p[2])),
                _ => None,
            };
            Some(Guest {
                ticks: ticks("ticks_in_hive", 0),
                min: ticks("min_ticks_in_hive", 600),
                nectar: bee.get("HasNectar").and_then(Tag::as_f64).is_some_and(|v| v != 0.0),
                age: bee.get("Age").and_then(Tag::as_f64).map_or(0, |v| v as i32),
                // `LivingEntity.setHealth` 夹在 0 和上限之间；无穷大、NaN 写进存档会读不回来
                health: bee.get("Health").and_then(Tag::as_f64).filter(|v| !v.is_nan()).map_or(10.0, |v| v.clamp(0.0, 10.0) as f32),
                flower,
            })
        };
        Self { bees: l.iter().filter_map(one).collect() }
    }
}

impl Mob {
    /// 刺伤了（`Bee.doHurtTarget`）：刺没了，不再追。
    pub(super) fn lose_sting(&mut self) {
        self.set(flag::STUNG, true);
        (self.target, self.goal) = (0, None);
    }
}

impl Mobs {
    /// 把人 `who` 附近的蜂巢里有谁抄给 `Level`：精准采集挖下来的要装进物品（enchantment-loot design.md D6）。
    /// 每刻生物走完以后调。没抄到的照没有精准采集算，蜜蜂出来，不会丢。
    pub fn lend_hives(&self, lv: &mut level::Level, who: &[DVec3]) {
        lv.hives.clear();
        let near = |p: &IVec3| who.iter().any(|w| w.distance_squared(p.as_dvec3()) < 256.0);
        lv.hives.extend(self.hives.iter().filter(|(p, _)| near(p)).map(|(p, h)| (*p, h.clone())));
    }

    /// 上面那一份里被人连蜜蜂搬走的不再记，从物品放下来的住进去。
    pub fn take_hives(&mut self, lv: &mut level::Level) {
        for p in lv.hives_taken.drain(..) {
            self.hives.remove(&p);
        }
        // 原来那个没了、里面的还没放出来的（炸掉的、活塞推走的）留着，一起住，不丢
        for (p, h) in lv.hives_placed.drain(..) {
            self.hives.entry(p).or_default().bees.extend(h.bees);
        }
    }

    /// 放下一个蜂箱：记住它，蜜蜂才找得到。
    pub fn add_hive(&mut self, p: IVec3) {
        self.hives.entry(p).or_default();
    }

    /// 进入范围的区块里天然的蜂巢，头一次见到时住进 2～3 只。
    pub(super) fn settle_nests(&mut self, v: &impl View, c: (i32, i32)) {
        for p in v.nests(c.0, c.1) {
            if !self.hives.contains_key(&p) && is_hive(v.block(p)) {
                let n = self.between(2, 3);
                let bees = (0..n).map(|_| Guest { ticks: self.n(599), min: 600, health: 10.0, ..Guest::default() }).collect();
                self.hives.insert(p, Hive { bees, ..Hive::default() });
            }
        }
    }

    /// 玩家 env 惹了这个巢：里面的全出来，附近的也来。
    pub fn rouse(&mut self, v: &impl View, env: &Env, p: IVec3) {
        let bees = self.hives.get_mut(&p).map_or(Vec::new(), |h| std::mem::take(&mut h.bees));
        for g in bees {
            self.let_out(v, p, g, true);
        }
        if !self.can_hit(env) {
            return;
        }
        let c = p.as_dvec3() + 0.5;
        for m in self.list.iter_mut().filter(|m| m.kind == Kind::Bee) {
            let d = (m.pos - c).abs();
            if d.x < 8.0 && d.y < 6.0 && d.z < 8.0 && !m.has(flag::STUNG) && !m.baby() && m.leash.is_none() {
                (m.target, m.grudge) = (env.who, 400 + (m.id % 8) as u16 * 50);
            }
        }
    }

    /// 从巢里飞出来。alarm = 被赶出来的：花粉还带着，一时不回去。
    fn let_out(&mut self, v: &impl View, p: IVec3, g: Guest, alarm: bool) {
        let id = v.block(p);
        let f = if is_hive(id) { vec(facing_of(id)).as_dvec3() } else { DVec3::ZERO };
        let age = if g.age < 0 { (g.age + g.ticks as i32).min(0) } else { (g.age - g.ticks as i32).max(0) };
        let w = if age < 0 { 0.35 } else { 0.7 };
        let pos = p.as_dvec3() + DVec3::new(0.5, 0.2, 0.5) + f * (0.55 + w / 2.0);
        let yaw = (-f.x).atan2(f.z).to_degrees() as f32;
        let mut m = Mob { kind: Kind::Bee, pos, yaw, health: g.health, age, ..Mob::default() };
        m.bee = Bee { hive: Some(p), flower: g.flower, out: if alarm { 400 } else { 0 }, rest: 20, ..Bee::default() };
        m.set(flag::NECTAR, g.nectar && alarm);
        self.add(m);
        self.out.cry(pos, "block.beehive.exit", 1.0, 1.0);
    }

    pub(super) fn tick_hives(&mut self, w: &Land<impl View>, players: &[Env], radius: f64) {
        if self.hives.is_empty() {
            return;
        }
        let inside = players[0].night() || players[0].rain;
        let mut todo = Vec::new();
        for (&p, h) in &mut self.hives {
            // 方块实体：强制加载的区块里没有人也走
            if !w.height().contains(p.y) || flat2(players, p.as_dvec3()) > radius * radius && !super::kept(&self.forceloads, p.as_dvec3()) || !w.column_loaded(p.x, p.z) {
                continue;
            }
            let mut ready = false;
            for g in &mut h.bees {
                g.wait();
                ready |= g.ticks > g.min;
            }
            // x、z 一正一负时异或是负的，转成 u64 很大，加法会溢出
            if ready && !inside || self.tick.wrapping_add((p.x ^ p.z) as u64) % 10 == 0 {
                todo.push(p);
            }
        }
        todo.sort_by_key(|p| p.to_array());
        for p in todo {
            let id = w.block(p.x, p.y, p.z);
            if !is_hive(id) {
                // 被拆了：算在最近的玩家头上
                let by = nearest(players, p.as_dvec3(), |e| e.prey).unwrap_or(&players[0]);
                self.rouse(w.0, by, p);
                self.hives.remove(&p);
                continue;
            }
            let n = self.hives[&p].bees.len();
            let starved = self.ask(w.0, |x, h| (!x.hive(h, p, id, n)).then_some(())).is_some();
            if !self.hives[&p].bees.is_empty() && self.n(20) == 0 && self.reach2(p.as_dvec3()) < 256.0 {
                self.out.cry(p.as_dvec3() + 0.5, "block.beehive.work", 1.0, 1.0);
            }
            let front = p + vec(facing_of(id));
            if inside || !reg().collision(w.block(front.x, front.y, front.z)).is_empty() {
                continue;
            }
            // 一刻出来一只
            let Some(k) = self.hives[&p].bees.iter().position(|g| g.ticks > g.min) else { continue };
            let g = self.hives.get_mut(&p).unwrap().bees.remove(k);
            let n = num(id, "honey_level");
            if g.nectar && n < 5 && !starved {
                let more = if self.n(100) == 0 { 2 } else { 1 };
                self.out.blocks.push((p.to_array(), with(id, "honey_level", &(n + more).min(5).to_string())));
            }
            self.let_out(w.0, p, g, false);
        }
    }

    /// 回巢。
    fn enter(&mut self, v: &dyn View, p: IVec3, m: &mut Mob) {
        if self.move_in(p, m, if m.has(flag::NECTAR) { 2400 } else { 600 }) {
            self.tell_exts(v, |x, h| x.came_home(h, p, m));
            self.out.cry(p.as_dvec3() + 0.5, "block.beehive.enter", 1.0, 1.0);
            m.death = 20; // 收进巢里，这刻末尾拿掉
        }
    }

    fn move_in(&mut self, p: IVec3, m: &Mob, min: u32) -> bool {
        let Some(h) = self.hives.get_mut(&p).filter(|h| h.bees.len() < ROOM) else { return false };
        h.bees.push(Guest { ticks: 0, min, nectar: m.has(flag::NECTAR), age: m.age, health: m.health, flower: m.bee.flower });
        true
    }

    /// 走远要收掉的蜜蜂送回巢里，免得巢越来越空。
    pub(super) fn send_home(&mut self, m: &Mob) {
        if m.alive()
            && !m.has(flag::STUNG)
            && let Some(p) = m.bee.hive
        {
            self.move_in(p, m, 600);
        }
    }

    /// 想干什么：蜇人 → 逃 → 求偶 → 跟着花 → 回巢 → 采花 → 转悠。
    pub(super) fn buzz(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, step: u16) {
        let nectar = m.has(flag::NECTAR);
        let b = &mut m.bee;
        b.rest = b.rest.saturating_sub(step);
        b.out = b.out.saturating_sub(step);
        b.idle = if nectar { 0 } else { b.idle.saturating_add(step) };
        if m.has(flag::STUNG) {
            m.bee.sting = m.bee.sting.saturating_add(step);
            let left = 1200u32.saturating_sub(m.bee.sting as u32).max(1);
            if m.bee.sting % 5 < step && self.n(left) < 5 {
                self.wound(w.0, m, Cause::Generic, 99.0);
                return;
            }
            m.target = 0;
        }
        if m.target != 0 {
            let foe = if self.teams.allied(m.id, m.target) {
                None
            } else if m.target == env.who {
                (self.can_hit(env) && env.pos.distance(m.pos) < 32.0).then_some((env.pos, 0.6, 1.8))
            } else {
                self.get(m.target).filter(|o| o.alive() && o.pos.distance(m.pos) < 32.0).map(|o| (o.pos, o.width(), o.height()))
            };
            if let Some((pos, width, height)) = foe.filter(|_| m.grudge > 0) {
                (m.act, m.pace) = (Act::Fight, 2.2);
                let at = pos + DVec3::Y * height * 0.6;
                m.goal = Some(at);
                let d = at - m.pos;
                if m.cooldown == 0 && d.with_y(0.0).length() < (width + m.width()) * 0.5 + 0.35 && d.y.abs() < height * 0.7 {
                    m.cooldown = 20;
                    if m.target == env.who {
                        // 打没打伤要等他那边算完（[`Mobs::landed`]）
                        self.out.hit(Kind::Bee, m.id, 2.0, m.pos, env.who, true);
                    } else if let Some(j) = self.find(m.target) {
                        // `Bee.doHurtTarget` 自己写了一份，没有 `causeExtraKnockback`
                        if self.hurt_from(w.0, j, 2.0, Cause::Mob(m.kind), m.id, Some(m.pos), 0.2) {
                            self.after_bite(w.0, m, j);
                            self.out.cry(m.pos, "entity.bee.sting", 1.0, 1.0);
                            m.lose_sting();
                        }
                    }
                }
                return;
            }
            m.target = 0;
            m.stop();
        }
        if m.act == Act::Fight {
            m.act = Act::Idle;
        }
        if m.scare > 0 {
            if m.goal.is_none() {
                self.roam(w, m, 1.8, Some(env.pos));
            }
            return;
        }
        if m.love > 0 && self.mate(w, m, step) || m.act == Act::Follow && m.leash.is_some() && m.goal.is_some() {
            return;
        }
        if env.seen && env.pos.distance(m.pos) < 8.0 && env.held.is_some_and(|h| m.kind.spec().food.contains(&h)) {
            m.set(flag::KEEP, true);
            (m.act, m.pace) = (Act::Follow, 1.2);
            let to = env.eye - DVec3::Y * 0.3;
            m.goal = (to.distance(m.pos) > 2.0).then(|| to + (m.pos - to).normalize_or_zero() * 1.5);
            return;
        }
        let inside = env.night() || env.rain;
        if self.step_in(w.0, Moment::Herd, env, m, step) {
            return;
        }
        // 带着粉飞过庄稼：往下一两格催熟
        if nectar && m.bee.crops < 10 && self.n(30) < step as u32 {
            self.pollinate(w, m);
        }
        if (nectar || inside || m.bee.idle > HOMESICK) && m.bee.out == 0 && !m.has(flag::STUNG) && m.leash.is_none() {
            let near = |p: &IVec3| p.as_dvec3().distance_squared(m.pos);
            let room = |p: &IVec3| self.hives.get(p).is_some_and(|h| h.bees.len() < ROOM);
            if !m.bee.hive.is_some_and(|p| room(&p) && near(&p) < 48.0 * 48.0) {
                // 换一个最近的
                m.bee.hive = self.hives.keys().filter(|p| near(p) < SEARCH * SEARCH && room(p)).min_by(|a, b| near(a).total_cmp(&near(b)).then(a.to_array().cmp(&b.to_array()))).copied();
            }
            if let Some(p) = m.bee.hive {
                let id = w.block(p.x, p.y, p.z);
                let c = p.as_dvec3() + 0.5;
                let door = c + if is_hive(id) { vec(facing_of(id)).as_dvec3() * 0.85 } else { DVec3::ZERO };
                if m.pos.distance_squared(door) < 0.5 || m.pos.distance_squared(c) < 1.2 {
                    self.enter(w.0, p, m);
                    return;
                }
                m.bee.lost = m.bee.lost.saturating_add(step);
                if m.bee.lost < 1200 {
                    self.head_for(w, m, door - DVec3::Y * 0.2, 1.2);
                    return;
                }
                (m.bee.lost, m.bee.hive, m.bee.out) = (0, None, 400);
            }
        }
        if !nectar && !inside && m.bee.rest == 0 && self.forage(w, m, step) {
            return;
        }
        if m.goal.is_none() && self.n(if inside { 60 } else { 12 }) < step as u32 {
            m.act = Act::Stroll;
            self.roam(w, m, 0.8, None);
        }
    }

    /// 现在是哪一刻（存档记花的时候用）。
    pub fn now(&self) -> u64 {
        self.tick
    }

    /// 找花、飞过去、在上面转。返回 true = 在忙。
    fn forage(&mut self, w: &Land<impl View>, m: &mut Mob, step: u16) -> bool {
        // 取出来：下面还要用整个 `Mobs`
        let exts = std::mem::take(&mut self.exts);
        let good = |p: IVec3| blooming(w.block(p.x, p.y, p.z)) && exts.iter().all(|x| x.flower(p));
        if !m.bee.flower.is_some_and(good) {
            (m.bee.flower, m.bee.sip) = (None, 0);
            // 看一圈很费，所有蜜蜂合起来一刻最多看一次
            if self.n(30) < step as u32 && self.sniffed != self.tick {
                self.sniffed = self.tick;
                let c = m.cell();
                let salt = self.n(64) as i32;
                let mut best = (i32::MAX, None);
                for y in -4..=3 {
                    for z in -5..=5 {
                        for x in -5..=5 {
                            let p = IVec3::new(x, y, z);
                            // 差不多远的随便挑一朵
                            let d = p.length_squared() * 2 + (salt ^ (x * 7 + z * 13)) % 16;
                            if d < best.0 && good(c + p) {
                                best = (d, Some(c + p));
                            }
                        }
                    }
                }
                (m.bee.flower, m.bee.lost) = (best.1, 0);
                if best.1.is_none() {
                    m.bee.rest = 100;
                }
            }
        }
        self.exts = exts;
        let Some(p) = m.bee.flower else { return false };
        let top = p.as_dvec3() + DVec3::new(0.5, 0.6, 0.5);
        if m.pos.distance_squared(top) >= 1.0 {
            m.bee.lost += step;
            if m.bee.lost < 600 {
                self.head_for(w, m, top, 1.0);
                return true;
            }
            (m.bee.lost, m.bee.flower, m.bee.rest) = (0, None, 200);
            return false;
        }
        m.bee.sip += step;
        if self.n(50) < step as u32 {
            self.out.cry(m.pos, "entity.bee.pollinate", 1.0, 1.0);
        }
        if m.goal.is_none() || self.n(25) < step as u32 {
            let o = DVec3::new(self.f() as f64 - 0.5, 0.0, self.f() as f64 - 0.5) * 0.66;
            (m.goal, m.pace) = (Some(top + o), 0.35);
        }
        if m.bee.sip > 600 || m.bee.sip > 400 && self.n(20) < step as u32 {
            m.set(flag::NECTAR, true);
            m.bee = Bee { hive: m.bee.hive, rest: 200, ..Bee::default() };
            m.stop();
            self.tell_exts(w.0, |x, h| x.pollinated(h, p));
        }
        true
    }

    /// 飞向 p：挡住了就先飞到旁边高一点的地方绕过去。
    pub(super) fn head_for(&mut self, w: &Land<impl View>, m: &mut Mob, p: DVec3, pace: f32) {
        m.pace = pace;
        if m.goal.is_some() && (self.tick + m.id as u64) % 10 != 0 {
            return;
        }
        let eye = m.pos + DVec3::Y * 0.3;
        let d = p - eye;
        let aim = eye + d.clamp_length_max(10.0);
        if collide::raycast(w, eye, aim).is_none_or(|h| h.distance(aim) < 0.9) {
            m.goal = Some(aim);
        } else if m.goal.is_none() || m.has(flag::BUMP) {
            for _ in 0..6 {
                let o = DVec3::new(self.f() as f64 * 8.0 - 4.0, self.f() as f64 * 4.0 - 0.5, self.f() as f64 * 8.0 - 4.0) + d.normalize_or_zero() * 2.0;
                if collide::raycast(w, eye, eye + o).is_none() {
                    m.goal = Some(eye + o);
                    break;
                }
            }
        }
    }

    /// 转悠：离地几格，别离巢太远。
    fn roam(&mut self, w: &Land<impl View>, m: &mut Mob, pace: f32, from: Option<DVec3>) {
        let home = m.bee.hive.map(|p| p.as_dvec3()).filter(|p| p.distance(m.pos) > ROAM);
        let eye = m.pos + DVec3::Y * 0.3;
        for _ in 0..6 {
            let a = self.f() as f64 * std::f64::consts::TAU;
            let mut o = DVec3::new(a.cos(), 0.0, a.sin()) * (3.0 + self.f() as f64 * 5.0);
            if let Some(p) = from {
                o = (o + (m.pos - p).with_y(0.0).normalize_or_zero() * 6.0).clamp_length_max(8.0);
            } else if let Some(h) = home {
                o = o * 0.4 + (h - m.pos).clamp_length_max(6.0);
            }
            let q = (eye + o).floor().as_ivec3();
            if !w.column_loaded(q.x, q.z) {
                continue;
            }
            // 停在落点的地面上一到四格；下面是空的就往下飞
            let ground = (0..10).map(|k| q.y + 2 - k).find(|&y| {
                let s = reg().state(w.block(q.x, y, q.z));
                s.flag(world::blocks::flag::BLOCKS_MOTION) || s.fluid != 0
            });
            let y = ground.map_or(eye.y - 3.0, |y| y as f64 + 2.0 + self.f() as f64 * 2.5);
            let to = DVec3::new(eye.x + o.x, y, eye.z + o.z);
            if collide::raycast(w, eye, to).is_none() {
                (m.goal, m.pace) = (Some(to), pace);
                return;
            }
        }
    }

    /// Bee.BeeGrowCropGoal。
    fn pollinate(&mut self, w: &Land<impl View>, m: &mut Mob) {
        for k in 1..=2 {
            let p = m.cell() - IVec3::Y * k;
            let id = w.block(p.x, p.y, p.z);
            if !reg().tag(id, "bee_growables") {
                continue;
            }
            let new = if reg().get(id, "berries").is_some() {
                with(id, "berries", "true")
            } else if reg().get(id, "age").is_some() {
                with(id, "age", &(num(id, "age") + 1).to_string())
            } else {
                id
            };
            if new != id {
                self.out.blocks.push((p.to_array(), new));
                self.out.events.push(level::Event::Puff { kind: "happy", pos: p.as_dvec3() + DVec3::new(0.5, 0.4, 0.5), spread: DVec3::splat(0.4), count: 8 });
                m.bee.crops += 1;
            }
        }
    }

    /// 飞一刻。
    pub(super) fn fly(&mut self, w: &Land<impl View>, m: &mut Mob) {
        if m.alive() && (self.tick + m.id as u64) % 2 == 0 {
            self.crowd(m, false);
        }
        let c = m.cell();
        m.wet = reg().state(w.block(c.x, c.y, c.z)).fluid != 0;
        if !m.alive() {
            m.vel.y -= 0.08;
        } else if let Some(goal) = m.goal {
            let d = goal - m.pos;
            let far = d.length();
            if far < 0.25 {
                m.stop();
            } else {
                let want = d / far * (far * 0.35).min(if m.has(flag::FLY) { 0.4 } else { 0.19 } * m.pace as f64);
                m.vel += (want - m.vel) * 0.3;
                if d.with_y(0.0).length() > 0.3 {
                    m.yaw = turn(m.yaw, (-d.x).atan2(d.z).to_degrees() as f32, 18.0);
                }
                if m.has(flag::BUMP) {
                    m.vel.y += 0.06;
                    m.stuck += 1;
                    if m.stuck > 25 {
                        m.stuck = 0;
                        m.stop();
                    }
                } else {
                    m.stuck = m.stuck.saturating_sub(1);
                }
            }
        } else {
            m.vel *= 0.85;
        }
        if m.wet && m.alive() {
            m.vel.y += 0.05;
        }
        (m.head, m.pitch) = (m.yaw, 0.0);
        (m.on_ground, m.fall) = (false, 0.0);
        if m.vel.length_squared() < 1e-7 {
            m.vel = DVec3::ZERO;
            return;
        }
        let b = m.bbox();
        let reach = b.expand_towards(m.vel);
        collide::collect(w, &reach, Ctx::default(), &mut self.boxes);
        self.border.walls(m.pos, &reach, &mut self.boxes);
        let mv = collide::collide_with_shapes(m.vel, &b, &self.boxes);
        m.pos += mv;
        m.set(flag::BUMP, (mv - m.vel).abs().max_element() > 1e-5);
        m.vel = mv;
    }
}

/// BEE_ATTRACTIVE：花（两格高的只认上半截）。
fn blooming(id: world::BlockId) -> bool {
    id != world::AIR && reg().tag(id, "bee_attractive") && reg().get(id, "half") != Some("lower")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bees_on_an_item_stay_in_range() {
        let one = |health: f64, ticks: i64| {
            let bee = Compound::from([("id".to_string(), Tag::String("bee".into())), ("Health".into(), Tag::Double(health))]);
            Tag::Compound(Compound::from([("entity_data".to_string(), Tag::Compound(bee)), ("ticks_in_hive".into(), Tag::Long(ticks))]))
        };
        let hive = Hive::from_tag(&Tag::List(vec![one(1e300, i64::MAX), one(-5.0, -1), one(f64::NAN, 7), one(4.0, 8)]));
        let got: Vec<_> = hive.bees.iter().map(|g| (g.health, g.ticks)).collect();
        assert_eq!(got, [(10.0, i32::MAX as u32), (0.0, 0), (10.0, 7), (4.0, 8)]);
    }

    #[test]
    fn waiting_stops_at_the_int_limit() {
        let mut g = Guest { ticks: i32::MAX as u32 - 1, ..Guest::default() };
        g.wait();
        assert_eq!(g.ticks, i32::MAX as u32);
        g.wait();
        assert_eq!(g.ticks, i32::MAX as u32);
        g.ticks = u32::MAX;
        g.wait();
        assert_eq!(g.ticks, i32::MAX as u32);
    }
}
