//! 一只动物这会儿想干什么。按优先级从上往下试，第一个成立的就做：
//! 坐着 / 睡着 → 受惊逃 → 躲人 → 打架 → 求偶 → 跟着吃的 → 跟父母 / 主人 → 吃草 → 随便走走 → 东张西望。

use super::ai::ctx::Dyn;
use super::animal::{Herd, Moment};
use super::kind::Hostile;
use super::{Act, Env, Event, Kind, Land, Mob, Mobs, flag, path, turn, types, wrap};
use crate::collide::{self, Blocks};
use crate::commands::Trigger;
use crate::level::View;
use crate::vitals::Cause;
use glam::{DVec3, IVec3};
use world::blocks::reg;

/// 喂狼用的骨头也会引它看过来。
pub(super) fn tempting(m: &Mob, env: &Env) -> bool {
    env.seen
        && env.held.is_some_and(|h| m.kind.spec().food.contains(&h) || m.kind == Kind::Pig && h == "carrot_on_a_stick")
}

impl Mobs {
    /// 长大、求偶冷却和几个倒计时。原有种类和模组类型都走这里。
    #[inline]
    pub(super) fn mature(&mut self, m: &mut Mob, step: u16) {
        let s = step as i32;
        // 长大、求偶冷却
        if m.age < 0 {
            m.age = (m.age + s).min(0);
        } else if m.age > 0 {
            m.age = (m.age - s).max(0);
        }
        if m.love > 0 {
            m.love = m.love.saturating_sub(step);
            if m.love / 10 != (m.love + step) / 10 {
                self.out.puff("heart", m, 1);
            }
        }
        m.full = m.full.saturating_sub(step);
        m.scare = m.scare.saturating_sub(step);
        m.grudge = m.grudge.saturating_sub(step);
        m.attacked = m.attacked.saturating_sub(step);
        if m.attacked == 0 {
            m.attacker = 0;
        }
    }

    /// 随口叫一声（平均 80 刻多一点才可能）。原有种类和模组类型都走这里。
    #[inline]
    pub(super) fn ambient(&mut self, m: &mut Mob, step: u16, d2: f64) {
        if d2 < 1024.0 && self.n(1000) < 2 * step as u32 && !m.has(flag::SLEEP) {
            self.say(m);
        }
    }

    /// 叫一声，照它现在的样子挑哪种。
    pub(super) fn say(&mut self, m: &Mob) {
        if let Some(f) = types::get(m.kind).and_then(|t| t.builder.class.ambient_sound) {
            let name = f(m, &mut |n| self.n(n.max(1) as u32) as i32);
            let (volume, pitch) = (m.voice().volume, self.voice_pitch(m));
            return self.out.cry(m.pos, name, volume, pitch);
        }
        let v = &m.voice();
        let tame = m.has(flag::TAME);
        // 空着的那几种和平常一样
        let name = if m.target != 0 && !v.angry.is_empty() {
            v.angry
        } else if tame && m.health < 20.0 && !v.whine.is_empty() {
            v.whine
        } else if tame && !v.tame.is_empty() {
            v.tame
        } else if m.baby() && !v.baby_idle.is_empty() {
            v.baby_idle
        } else {
            v.idle
        };
        let pitch = self.voice_pitch(m);
        self.out.cry(m.pos, name, v.volume, pitch);
    }

    /// 原有种类想一次。env = 它理的那个玩家，step = 离上次想隔了几刻。
    pub(super) fn think(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, step: u16) {
        let spec = m.kind.spec();
        let d2 = env.flat2(m.pos);
        self.mature(m, step);
        if m.has(flag::NO_AI) {
            return self.ambient(m, step, d2);
        }
        if m.kind == Kind::Bee {
            return self.buzz(w, env, m, step);
        }
        if self.step_in(w.0, Moment::Start, env, m, step) || !m.alive() {
            return;
        }
        m.set(flag::STAND, false);
        // 有没有对手、坐没坐着都要看：驯服了马上就不凶
        if spec.hostile == Hostile::Night {
            m.set(flag::PROWL, !m.has(flag::TAME) && env.night());
        }
        self.ambient(m, step, d2);
        if !m.kind.is_builtin()
            && let Some(brain) = types::get(m.kind).and_then(|t| t.builder.class.wild).and_then(|w| w.brain)
        {
            let view = Dyn(w.0);
            return brain(&mut Herd::new(self, &view), env, m, step);
        }
        if m.has(flag::SIT) {
            if m.kind == Kind::Cat && m.goal.is_none() && self.n(2000) < step as u32 {
                let lie = !m.has(flag::LIE);
                m.set(flag::LIE, lie);
            }
            m.target = 0;
            m.stop();
            self.gaze(env, m, step, d2);
            return;
        }
        // 吃草
        if m.eat > 0 {
            m.eat = m.eat.saturating_sub(step as u8);
            if m.eat <= 4 && m.eat + step as u8 > 4 {
                self.graze(w, m);
            }
            if m.scare == 0 {
                return;
            }
            m.eat = 0;
        }
        let (near, away) = (d2 < 24.0 * 24.0 && (env.pos.y - m.pos.y).abs() < 12.0, env.pos.distance(m.pos));
        // 睡觉的狐狸：有人靠近（没潜行）或天黑就醒
        if m.has(flag::SLEEP) {
            if env.night() || m.scare > 0 || self.players.iter().any(|p| p.seen && !p.sneaking && p.pos.distance(m.pos) < 8.0) {
                m.wake();
            } else {
                return;
            }
        }
        if self.step_in(w.0, Moment::Fight, env, m, step) {
            return;
        }
        if m.scare > 0 && spec.chase == 0.0 || m.scare > 0 && (spec.panic > 0.0 || m.baby()) && m.target == 0 {
            m.act = Act::Flee;
            if m.goal.is_none() {
                self.wander(w, m, 8, spec.panic.max(1.2), None);
                m.set(flag::RUN, true);
            }
            return;
        }
        // 模组让它躲着人的：吃的也哄不住
        let lured = near && away < 10.0 && tempting(m, env) && (!env.prey || self.wary(env, m).is_none());
        // 怕的、想打的可以是另一个人
        let rival = self.rival(m);
        let foe = rival.as_ref().unwrap_or(env);
        let far = foe.pos.distance(m.pos);
        let wary = self.wary(foe, m);
        let shy = wary.map(|range| {
            let k = |v: f32| (v / spec.speed).clamp(0.8, 2.0);
            super::kind::Shy { range: if foe.sneaking { range / 0.4 } else { range }, far: k(0.28), near: k(0.34) }
        });
        if let Some(shy) = spec.shy.or(shy)
            && foe.seen
            && foe.prey_like()
            && !m.has(flag::TAME)
            && !lured
            && far < shy.range * if foe.sneaking { 0.4 } else { 1.0 }
            && (foe.pos.y - m.pos.y).abs() < 8.0
        {
            // 已经在跑就接着跑，近了提速
            let pace = if far < 7.0 { shy.near } else { shy.far };
            if m.act == Act::Flee && m.goal.is_some() {
                m.pace = pace;
                return;
            }
            if self.n(3) < step as u32 && (m.kind == Kind::Cat || far < shy.range * 0.6 || self.sees(w, m, foe.eye)) {
                m.act = Act::Flee;
                self.wander(w, m, 14, pace, Some(foe.pos));
                m.set(flag::RUN, true);
                return;
            }
        }
        if self.fight(w, foe, m, step, far) {
            return;
        }
        if m.act == Act::Fight || m.act == Act::Flee && m.goal.is_none() {
            m.act = Act::Idle;
            m.stop();
            m.set(flag::CROUCH, false);
        }
        if m.love > 0 && self.mate(w, m, step) {
            return;
        }
        if self.step_in(w.0, Moment::Herd, env, m, step) {
            return;
        }
        if let Some((p, pace)) = m.order.take() {
            m.act = Act::Follow;
            m.goal = None;
            return self.go(w, m, p, pace, true);
        }
        let mine = self.owned_by(m, env.who);
        if spec.tempt > 0.0 && lured && (mine || !m.has(flag::TAME)) || mine && lured && m.kind != Kind::Cat {
            if !m.has(flag::KEEP) {
                m.set(flag::KEEP, true); // 牵走过的不再自己消失
            }
            m.act = Act::Follow;
            (m.gaze, m.look_left) = (1, 10);
            if away > 2.5 {
                self.go(w, m, env.pos, spec.tempt.max(1.0f32.min(spec.tempt + 0.2)), true);
            } else {
                m.stop();
            }
            self.gaze(env, m, step, d2);
            return;
        }
        if m.baby() && spec.parent > 0.0 && (self.tick + m.id as u64) % 10 < step as u64 {
            let mut best = (256.0, None);
            let list = &self.list;
            self.grid.near(m.pos, 12.0, |j| {
                let o = &list[j];
                let d = o.pos.distance_squared(m.pos);
                if o.kind == m.kind && o.alive() && !o.baby() && d < best.0 {
                    best = (d, Some(o.pos));
                }
            });
            if let (d, Some(p)) = best
                && d > 9.0
            {
                m.act = Act::Follow;
                self.go(w, m, p, spec.parent, false);
                return;
            }
        }
        if self.step_in(w.0, Moment::Idle, env, m, step) {
            return;
        }
        // 跟主人：远于 10 格才动，近于 2 格停；太远直接到身边
        if mine && env.seen {
            let (start, stop) = if m.kind == Kind::Cat { (10.0, 5.0) } else { (8.0, 2.5) };
            if away > start || m.act == Act::Follow && away > stop {
                if away > 16.0 && self.tick % 10 < step as u64 && self.teleport(w, env, m) {
                    return;
                }
                m.act = Act::Follow;
                if (self.tick + m.id as u64) % 10 < step as u64 || m.goal.is_none() {
                    self.go(w, m, env.pos, 1.0, true);
                    m.set(flag::RUN, away > 6.0);
                }
                (m.gaze, m.look_left) = (1, 10);
                self.gaze(env, m, step, d2);
                return;
            }
            if m.act == Act::Follow {
                m.act = Act::Idle;
                m.stop();
            }
        }
        if m.act == Act::Follow && m.goal.is_none() {
            m.act = Act::Idle;
        }
        if m.goal.is_none() && !m.wet {
            // 大的 1000、小的 50，两刻看一次（EatBlockGoal.canUse）
            if spec.graze && self.n(if m.baby() { 50 } else { 1000 }) < step as u32 {
                let c = m.cell();
                let (at, below) = (w.block(c.x, c.y, c.z), w.block(c.x, c.y - 1, c.z));
                if reg().block(at).name == "short_grass" || reg().block(below).name == "grass_block" {
                    m.eat = 40;
                    return;
                }
            }
            // 狐狸白天找地方睡
            if m.kind == Kind::Fox && !env.night() && !env.prey_like_near(away) && self.n(400) < step as u32 {
                m.set(flag::SLEEP, true);
                return;
            }
        }
        // 在水里的赶紧上岸，其余平均 120 刻挪一次
        if m.goal.is_none() && (m.wet || self.n(120) < step as u32) {
            m.act = Act::Stroll;
            self.wander(w, m, 10, spec.stroll, None);
        }
        self.gaze(env, m, step, d2);
    }

    /// 看得见 p 吗。
    pub(super) fn sees(&self, w: &Land<impl View>, m: &Mob, p: DVec3) -> bool {
        collide::raycast(w, m.eye(), p).is_none()
    }

    /// 去 p：直着能走就直走，不行且 must 时才找路。
    pub(super) fn go(&mut self, w: &Land<impl View>, m: &mut Mob, p: DVec3, pace: f32, must: bool) {
        m.pace = pace;
        // 目标没怎么动就不重算
        if m.goal.is_some_and(|g| g.distance_squared(p) < 1.0) {
            return;
        }
        if super::ai::swim::water_bound(m.kind) {
            return self.swim_to(w, m, p);
        }
        let (a, b) = (m.cell(), (p + DVec3::Y * 0.1).floor().as_ivec3());
        // 躲着太阳走的（`GroundPathNavigation.trimPath`）：自己在荫里时，路走到见天的地方为止
        let shade = m.ext.as_ref().is_some_and(|e| e.avoid_sun) && !super::monster::can_see_sky(w.0, (m.pos + DVec3::Y * 0.5).floor().as_ivec3());
        if m.wet || !shade && path::line(w, m.kind, a, b, !super::types::get(m.kind).is_some_and(|t| t.builder.class.sensitive_to_water)).is_some_and(|y| (y - b.y).abs() <= 2) {
            m.path.clear();
            m.goal = Some(p);
        } else if must && self.finder.budget > 60 && ((self.tick + m.id as u64) % 10 == 0 || m.goal.is_none()) {
            let mut path = std::mem::take(&mut m.path);
            let found = self.finder.find(w, m.kind, a, b, &mut path);
            if shade {
                // `path` 倒着放，最后一格先走
                let dark = path.iter().rev().take_while(|p| !super::monster::can_see_sky(w.0, **p)).count();
                path.drain(..path.len() - dark);
            }
            if found && super::climbs_walls(m.kind) {
                // WallClimberNavigation：路走完了直直朝目标去，撞着墙就爬
                m.goal = Some(p);
            } else if found && !path.is_empty() {
                m.goal = Some(path[0].as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
            } else {
                m.goal = None;
            }
            m.path = path;
        } else if !must {
            m.path.clear();
            m.goal = None;
        }
    }

    /// 随便走走；from = 要远离的地方。
    pub(super) fn wander(&mut self, w: &Land<impl View>, m: &mut Mob, range: u32, pace: f32, from: Option<DVec3>) {
        let a = m.cell();
        let base = from.map(|p| (m.pos.z - p.z).atan2(m.pos.x - p.x) as f32);
        for k in 0..if from.is_some() { 6 } else { 4 } {
            let ang = match base {
                // 先往正后方，走不通再偏开
                Some(b) => b + (self.f() - 0.5) * (0.6 + k as f32 * 0.5),
                None => self.f() * std::f32::consts::TAU,
            };
            let d = range as f32 * (0.4 + self.f() * 0.6);
            let b = a + IVec3::new((ang.cos() * d) as i32, 0, (ang.sin() * d) as i32);
            if b == a {
                continue;
            }
            if let Some(y) = path::line(w, m.kind, a, b, m.wet) {
                m.path.clear();
                m.pace = pace;
                m.goal = Some(DVec3::new(b.x as f64 + 0.5, y as f64, b.z as f64 + 0.5));
                return;
            }
        }
        // 困在水里：随便游
        if m.wet {
            let ang = self.f() as f64 * std::f64::consts::TAU;
            m.pace = pace.max(1.0);
            m.goal = Some(m.pos + DVec3::new(ang.cos(), 0.0, ang.sin()) * 8.0);
        }
    }

    /// 头往哪看，身子跟着转。
    pub(super) fn gaze(&mut self, env: &Env, m: &mut Mob, step: u16, d2: f64) {
        if m.look_left == 0 {
            m.gaze = 0;
            let r = self.n(1000);
            if r < 20 * step as u32 && d2 < 36.0 && env.seen {
                (m.gaze, m.look_left) = (1, 40 + self.n(40) as u8);
            } else if r < 40 * step as u32 {
                (m.gaze, m.look, m.look_left) = (2, m.yaw + (self.f() - 0.5) * 180.0, 20 + self.n(20) as u8);
            }
        }
        m.look_left = m.look_left.saturating_sub(step as u8);
        let eye = m.eye();
        let (yaw, pitch) = match m.gaze {
            1 if env.seen => facing(env.eye - eye),
            2 if m.goal.is_none() => (m.look, 0.0),
            _ => (m.yaw, 0.0),
        };
        self.face(m, yaw, pitch, step);
    }

    pub(super) fn face(&mut self, m: &mut Mob, yaw: f32, pitch: f32, step: u16) {
        let k = step as f32;
        // 有路要走才把头收在身体两侧（`LookControl.clampHeadRotationToBody`）；站着的身体跟着头转，见 `Mob::follow_head`
        let want = if m.goal.is_some() { m.yaw + wrap(yaw - m.yaw).clamp(-75.0, 75.0) } else { yaw };
        m.head = turn(m.head, want, 10.0 * k);
        m.pitch += (pitch.clamp(-40.0, 40.0) - m.pitch).clamp(-10.0 * k, 10.0 * k);
    }

    /// 吃脚下的草：羊长毛，小的长得快。
    fn graze(&mut self, w: &Land<impl View>, m: &mut Mob) {
        let c = m.cell();
        let (at, below) = (w.block(c.x, c.y, c.z), w.block(c.x, c.y - 1, c.z));
        // EatBlockGoal：规则 `mob_griefing` 关着时草不变，照样算吃到了
        let griefing = self.world.griefing;
        if reg().block(at).name == "short_grass" {
            if griefing {
                self.out.blocks.push((c.to_array(), world::AIR));
                self.out.events.push(Event::Broke { pos: c, id: at });
            }
        } else if reg().block(below).name == "grass_block" {
            if griefing {
                self.out.blocks.push(([c.x, c.y - 1, c.z], world::DIRT));
                self.out.events.push(Event::Broke { pos: c - IVec3::Y, id: below });
            }
        } else {
            return;
        }
        if self.ask(w.0, |x, h| x.grazed(h, m).then_some(())).is_some() {
            return;
        }
        m.set(flag::SHEARED, false);
        if m.baby() {
            m.age = (m.age + 1200).min(0);
        }
    }

    /// 求偶：找个伴，凑一块 60 刻生一只。
    pub(super) fn mate(&mut self, w: &Land<impl View>, m: &mut Mob, step: u16) -> bool {
        let family = |a: Kind, b: Kind| a == b || a.spec().kin == Some(b) || b.spec().kin == Some(a);
        let mut best = (64.0, None);
        let list = &self.list;
        self.grid.near(m.pos, 8.0, |j| {
            let o = &list[j];
            let d = o.pos.distance_squared(m.pos);
            if family(o.kind, m.kind) && o.love > 0 && o.alive() && d < best.0 {
                best = (d, Some(j));
            }
        });
        let (d, Some(j)) = best else {
            m.mating = 0;
            return false;
        };
        m.act = Act::Mate;
        let p = self.list[j].pos;
        if d > (m.width() + 0.6).powi(2) {
            if m.kind == Kind::Bee {
                (m.goal, m.pace) = (Some(p), 1.0);
            } else {
                // BreedGoal 的速度：原有种类都是 1.0（mod-entities design.md D4）
                self.go(w, m, p, m.kind.spec().mate, true);
            }
        } else {
            m.stop();
        }
        let (yaw, pitch) = facing(p - m.pos);
        self.face(m, yaw, pitch, step);
        if d < 9.0 {
            m.mating = m.mating.saturating_add(step as u8);
            if m.mating >= 60 {
                let o = &mut self.list[j];
                let (kind, pick) = (if m.id % 2 == 0 { m.kind } else { o.kind }, [(m.variant, m.color), (o.variant, o.color)]);
                let tame = m.has(flag::TAME) && o.has(flag::TAME);
                (o.age, o.love, o.mating) = (6000, 0, 0);
                (m.age, m.love, m.mating) = (6000, 0, 0);
                let (a, b) = (self.n(2) as usize, self.n(2) as usize);
                let child = self.spawn(kind, m.pos, true, false);
                self.out.note(Trigger::BredAnimals, &[m.id, self.list[j].id, child], None);
                let b_ = self.list.last_mut().unwrap();
                (b_.variant, b_.color) = (if kind == m.kind { pick[a].0 } else { pick[1].0 }, pick[b].1);
                b_.set(flag::KEEP, true);
                b_.set(flag::TAME, tame);
                if tame {
                    b_.owner = m.owner;
                    b_.health = kind.tame_hp();
                }
                self.tell_exts(w.0, |x, h| x.born(h, m, j, child));
                self.out.puff("heart", m, 7);
                // Animal.finalizeSpawnChildFromBreeding
                if self.world.drops {
                    let value = self.n(7) as i32 + 1;
                    self.out.events.push(Event::Orb { pos: m.pos, value });
                }
            }
        }
        true
    }

    /// 挑对手并打。返回 true = 这一刻在忙这个。
    fn fight(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob, step: u16, away: f64) -> bool {
        let spec = m.kind.spec();
        if spec.chase == 0.0 || m.baby() {
            return false;
        }
        let tame = m.has(flag::TAME);
        if m.target == 0 {
            // 主人的仇家
            if tame
                && m.kind != Kind::Cat
                && let Some(&(_, foe, at)) = self.foes.iter().find(|f| self.owned_by(m, f.0))
            {
                if let Some(o) = self.get(foe)
                    && o.alive()
                    && !o.has(flag::TAME)
                    && o.pos.distance_squared(m.pos) < 256.0
                {
                    (m.target, m.grudge) = (foe, 400);
                } else if self.tick - at <= 100 // 人死了会回来，过后不翻旧账（`LivingEntity.lastHurtByMob` 记 100 刻）
                    && let Some(p) = self.player(foe)
                    && self.can_hit(p)
                    && p.pos.distance_squared(m.pos) < 256.0
                {
                    // 下一刻起照着他走（`focus`）
                    (m.target, m.grudge, m.act) = (foe, 400, Act::Fight);
                    return true;
                }
            }
            // 主动打人的：离近了就打的、夜里才打的、护崽的
            if !tame && self.can_hit(env) && m.target == 0 && self.n(10) < step as u32 {
                let hostile = match spec.hostile {
                    Hostile::Never => false,
                    Hostile::Near => away < 12.0,
                    Hostile::Night => env.night() && away < 12.0,
                    Hostile::Cubs => away < 10.0 && {
                        let (list, mut cub) = (&self.list, false);
                        self.grid.near(m.pos, 12.0, |j| cub |= list[j].kind == m.kind && list[j].baby() && list[j].pos.distance_squared(env.pos) < 64.0);
                        cub
                    },
                };
                if hostile && self.sees(w, m, env.eye) {
                    (m.target, m.grudge) = (env.who, 200);
                }
            }
            // 饿了打猎
            if (!tame || m.kind == Kind::Cat) && m.target == 0 && m.full == 0 && !spec.prey.is_empty() && (m.kind != Kind::Fox || env.night()) && self.n(20) < step as u32 {
                let mut best = (196.0, 0);
                let list = &self.list;
                self.grid.near(m.pos, 14.0, |j| {
                    let o = &list[j];
                    let d = o.pos.distance_squared(m.pos);
                    if o.alive() && d < best.0 && spec.prey.contains(&o.kind) && !o.has(flag::TAME) && !self.teams.allied(m.id, o.id) {
                        best = (d, o.id);
                    }
                });
                if best.1 != 0 {
                    (m.target, m.grudge) = (best.1, 300);
                } else {
                    m.full = 200; // 附近没有，过会儿再看
                }
            }
            if m.target == 0 {
                return false;
            }
            m.act = Act::Fight;
        }
        // 自己人不打（TargetGoal.canContinueToUse）
        if self.teams.allied(m.id, m.target) {
            m.target = 0;
            return false;
        }
        let (pos, width, height) = if m.target == env.who {
            if !self.can_hit(env) || away > 24.0 || m.grudge == 0 {
                m.target = 0;
                return false;
            }
            (env.pos, 0.6, 1.8)
        } else {
            match self.get(m.target).filter(|o| o.alive()) {
                Some(o) if m.grudge > 0 && o.pos.distance_squared(m.pos) < 900.0 => (o.pos, o.width(), o.height()),
                gone => {
                    // 打死了：吃饱了，10 分钟内不再打猎
                    // 原版的狼、狐狸打猎不管饱不饱
                    if gone.is_none() && !matches!(m.kind, Kind::Wolf | Kind::Fox | Kind::Cat) {
                        m.full = 12000;
                        m.health = (m.health + 4.0).min(m.max_hp());
                    }
                    if gone.is_none() {
                        self.tell_exts(w.0, |x, _| x.killed(m));
                    }
                    m.target = 0;
                    return false;
                }
            }
        };
        m.act = Act::Fight;
        let d = pos - m.pos;
        let flat = d.with_y(0.0).length();
        let reach = m.width() * 0.75 + width * 0.5 + 0.55;
        let (yaw, pitch) = facing(d);
        self.face(m, yaw, pitch, step);
        // 扑
        if spec.leaps && m.on_ground && (2.0..4.0).contains(&flat) && d.y.abs() < 2.0 && self.n(5) < step as u32 {
            let v = d.with_y(0.0).normalize_or_zero();
            let (far, up) = if m.kind == Kind::Fox { (0.55, 0.55) } else { (0.4, 0.4) };
            m.vel = m.vel * 0.2 + v * far + DVec3::Y * up;
            m.on_ground = false;
            if m.kind == Kind::Fox {
                m.set(flag::CROUCH, true);
            }
        }
        if m.on_ground && m.kind == Kind::Fox && flat > 4.0 {
            m.set(flag::CROUCH, flat < 7.0);
        }
        // 隔着几格刨土
        if spec.digs && (2.0..10.0).contains(&flat) && m.cooldown == 0 && m.on_ground {
            let c = m.cell();
            let below = w.block(c.x, c.y - 1, c.z);
            if matches!(reg().block(below).name, "grass_block" | "dirt" | "sand" | "gravel" | "coarse_dirt" | "podzol" | "snow_block") {
                let from = m.pos + DVec3::Y * 0.5;
                let aim = pos + DVec3::Y * height * 0.6 - from;
                self.launch(from, (aim + DVec3::Y * flat * 0.15).normalize_or_zero() * 0.9, world::DIRT, m.kind, false);
                m.cooldown = 15;
                self.out.cry(m.pos, "block.gravel.hit", 0.8, 1.0);
            }
        }
        if flat < reach && d.y.abs() < height.max(m.height()) {
            m.stop();
            if m.cooldown == 0 {
                m.cooldown = 20;
                let dmg = m.attribute_or(super::types::Attribute::AttackDamage, spec.damage as f64) as f32;
                if m.target == env.who {
                    self.out.hit(m.kind, m.id, dmg, m.pos, env.who, true);
                    if spec.fickle && self.n(2) == 0 {
                        m.target = 0;
                    }
                } else if let Some(j) = self.find(m.target) {
                    let grounded = self.list[j].on_ground;
                    if self.hurt_from(w.0, j, dmg, Cause::Mob(m.kind), m.id, Some(m.pos), spec.knock) {
                        self.extra_push(m, j, grounded);
                        self.after_bite(w.0, m, j);
                    }
                    self.tell_exts(w.0, |x, h| x.bit(h, m, j));
                }
                if m.kind == Kind::Fox {
                    self.out.cry(m.pos, "entity.fox.bite", 1.0, 1.0);
                }
            }
        } else {
            self.go(w, m, pos, spec.chase, true);
            m.set(flag::RUN, true);
        }
        // 快咬到时立起来吼
        if spec.rears && flat < reach + 1.6 && m.cooldown <= 12 {
            m.set(flag::STAND, true);
            if m.cooldown == 12 || m.stand == 0.0 {
                self.out.cry(m.pos, "entity.polar_bear.warning", 1.0, 1.0);
            }
        }
        true
    }

    /// 宠物跟丢了：传送到主人旁边能站的地方。
    fn teleport(&mut self, w: &Land<impl View>, env: &Env, m: &mut Mob) -> bool {
        let c = env.pos.floor().as_ivec3();
        for _ in 0..10 {
            let (x, z) = (self.between(0, 6) as i32 - 3, self.between(0, 6) as i32 - 3);
            if x.abs() < 2 && z.abs() < 2 {
                continue;
            }
            let p = c + IVec3::new(x, 0, z);
            if path::line(w, m.kind, p, p + IVec3::X, false).is_some() && w.solid(p.x, p.y - 1, p.z) && w.block(p.x, p.y, p.z) == world::AIR {
                m.pos = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                (m.old, m.vel) = (m.pos, DVec3::ZERO);
                m.stop();
                return true;
            }
        }
        false
    }
}

impl Env {
    /// 躲人的会不会躲他（创造模式不躲）。
    fn prey_like(&self) -> bool {
        self.prey
    }
    fn prey_like_near(&self, away: f64) -> bool {
        self.seen && away < 12.0
    }
}

/// 方向 → (朝向, 俯仰) 度。
pub(super) fn facing(d: DVec3) -> (f32, f32) {
    ((-d.x).atan2(d.z).to_degrees() as f32, (-d.y.atan2(d.x.hypot(d.z))).to_degrees() as f32)
}
