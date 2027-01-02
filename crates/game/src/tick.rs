//! 权威状态的一刻：生物、世界、玩家的身体、掉落物碰到的机器。各步的先后由 `camera::Controller::frame` 排。

use glam::{DVec3, IVec3};
use sim::blocking::Hit;
use sim::collide::Blocks;
use sim::entity_inside::{Cauldron, in_cauldron};
use sim::player::{GameMode, Keys, Options};

use crate::{Game, Out};
use sim::commands::{Done, EntityId};
use crate::access::EditWorld;

/// 没有人、没有强制加载的区块的世界，过几刻实体和方块实体就不走了（26.3 `ServerLevel.EMPTY_TIME_NO_TICK`）。
const EMPTY_TIME: u32 = 300;

/// 延迟写入的方块在卸载后也能读到，碰撞和收取前还要看实体中心所在的列。
fn loaded(w: &impl Blocks, pos: DVec3) -> bool {
    w.column_loaded(pos.x.floor() as i32, pos.z.floor() as i32)
}

/// 玩家会撞上的世界：方块，加上活塞正在推的方块。
struct Solid<'a, W> {
    w: &'a W,
    moving: &'a world::fast::Map<glam::IVec3, sim::level::Moving>,
}

impl<W: Blocks> Blocks for Solid<'_, W> {
    fn block(&self, x: i32, y: i32, z: i32) -> world::BlockId {
        self.w.block(x, y, z)
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.w.column_loaded(x, z)
    }
    fn height(&self) -> world::LevelHeight {
        self.w.height()
    }
    fn ceiling(&self, x: i32, z: i32) -> Option<i32> {
        self.w.ceiling(x, z)
    }
    fn extra(&self, region: &sim::Aabb, out: &mut Vec<sim::Aabb>) {
        for (&p, m) in self.moving {
            out.extend(sim::piston::moving_boxes(p, m).filter(|b| b.intersects(region)));
        }
    }
}

/// 在场的每个人的身体，正换在上面的在前。
pub(crate) fn people<'a>(present: bool, me: &'a mut sim::player::Player, others: &'a mut [crate::Someone]) -> impl Iterator<Item = &'a mut sim::player::Player> {
    present.then_some(me).into_iter().chain(others.iter_mut().filter(|o| o.present).map(|o| &mut o.player))
}

/// 一只生物在 `Level::bodies` 里的样子。
fn mob_body(m: &sim::mob::Mob) -> sim::level::Body {
    sim::level::Body { id: m.id, bbox: m.bbox(), eye: m.eye_height() as f64, living: m.alive(), shift: false, on_ground: m.on_ground, kind: Some(m.kind), free: m.dispenser_slots() }
}

/// 玩家的装备格，按 `sim::armor::SLOTS` 的编号；马铠、鞍这些玩家没有的格子是 None。
fn gear_slot(inv: &mut crate::inventory::Inventory, slot: usize) -> Option<&mut sim::item::Slot> {
    match slot {
        0 => Some(&mut inv.items[inv.selected]),
        1 => Some(&mut inv.offhand),
        2..=5 => Some(&mut inv.armor[slot - 2]),
        _ => None,
    }
}

/// 玩家空着哪几格，见 `Body::free`。
fn free_slots(inv: &crate::inventory::Inventory) -> u8 {
    let [feet, legs, chest, head] = &inv.armor;
    let gear = [&inv.items[inv.selected], &inv.offhand, feet, legs, chest, head];
    gear.iter().enumerate().filter(|(_, s)| s.is_none()).fold(0, |n, (i, _)| n | 1 << i)
}

/// LivingEntity.knockback：从 `from` 那边打来，力度 `power`；击退抗性（护甲材料）按比例减，减完没了就不动。
pub(crate) fn knock_back(p: &mut sim::player::Player, from: DVec3, power: f64) {
    push_back(p, p.pos - from, power);
}

/// 同 [`knock_back`]，说明往哪边推。
pub(crate) fn push_back(p: &mut sim::player::Player, dir: DVec3, power: f64) {
    let k = power * (1.0 - p.vitals.guard_now().knockback as f64);
    if k > 0.0 {
        // 正在脚下的往随便哪边（`LivingEntity.knockback`）
        let any = p.vitals.rand() as f64 * std::f64::consts::TAU;
        let d = dir.with_y(0.0).try_normalize().unwrap_or(DVec3::new(any.cos(), 0.0, any.sin())) * k;
        let v = p.delta;
        p.knocked(DVec3::new(v.x / 2.0 + d.x, if p.on_ground { (v.y / 2.0 + k).min(0.4) } else { v.y }, v.z / 2.0 + d.z));
    }
}

impl Game {
    /// 正轮到的这个人在生物眼里的样子。
    pub fn mob_env(&self) -> sim::mob::Env {
        self.env_of(self.id, &self.player, &self.inv)
    }

    /// 生物要理的人，0 号位的在前：不旁观的；全都旁观时是所有人（和单人旁观一样）。
    pub fn mob_envs(&self) -> Vec<sim::mob::Env> {
        let all = || self.present.then_some((self.id, &self.player, &self.inv)).into_iter().chain(self.others.iter().filter(|o| o.present).map(|o| (o.id, &o.player, &o.inv)));
        let only_watching = all().all(|p| p.1.mode == GameMode::Spectator);
        all().filter(|p| only_watching || p.1.mode != GameMode::Spectator).map(|(id, p, inv)| self.env_of(id, p, inv)).collect()
    }

    /// 旁观者各在哪。
    fn watchers(&self) -> Vec<DVec3> {
        self.ids().into_iter().filter_map(|id| self.body_of(id)).filter(|p| p.mode == GameMode::Spectator).map(|p| p.pos).collect()
    }

    fn env_of(&self, who: u32, p: &sim::player::Player, inv: &crate::inventory::Inventory) -> sim::mob::Env {
        let day = self.time.now();
        let here = p.alive() && p.mode != GameMode::Spectator;
        sim::mob::Env {
            who,
            pos: p.pos,
            eye: p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0),
            bbox: p.bbox(),
            seen: here,
            prey: here && p.mode == GameMode::Survival,
            sneaking: p.crouching,
            held: inv.selected_stack().map(|s| s.name()),
            off: inv.offhand.clone().map(|s| s.name()),
            worn: inv.armor.clone().map(|s| s.map(|s| s.name())),
            look: p.look_vector().as_dvec3(),
            aim: p.aim.filter(|_| here),
            day: day.rem_euclid(24000.0),
            radius: self.sim_radius,
            rain: self.lv.weather.is_raining(),
            thunder: self.lv.weather.is_thundering(),
            clock: day.floor() as i64,
            time: self.lv.time,
        }
    }

    /// 要说的话：从事件里挑出来。
    fn hear(&mut self, w: &mut impl EditWorld) {
        use sim::level::Event as E;
        // 生物、爆炸这些事件交出的命令
        crate::bus::drain(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        for e in std::mem::take(&mut self.lv.events) {
            match e {
                E::Note { key, args } => self.out.push(Out::Note(key, args)),
                e => self.lv.events.push(e),
            }
        }
    }

    /// 有几个玩家时，一个人那几步做完就把他引起的命令和提示收掉，免得算到别人头上。只有一个人时不用，照原来等世界那一步。
    pub(crate) fn own_events(&mut self, w: &mut impl EditWorld) {
        if self.others.is_empty() {
            return;
        }
        use sim::level::Event as E;
        crate::bus::drain(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        for e in std::mem::take(&mut self.lv.events) {
            match e {
                E::Note { key, args } => self.out.push(Out::Note(key, args)),
                e => self.lv.events.push(e),
            }
        }
        self.settle_own(w);
        self.answer(w);
    }

    /// 规则和难度抄给每个人，记下不旁观的人各在哪（`Level::brief`）。
    fn brief_all(&mut self) {
        self.lv.brief(&mut self.player);
        for o in &mut self.others {
            self.lv.brief(&mut o.player);
        }
        if !self.others.is_empty() || !self.present {
            let all = self.others.iter().map(|o| (o.present, &o.player)).chain([(self.present, &self.player)]);
            self.lv.players = Some(all.filter(|(here, p)| *here && p.mode != GameMode::Spectator).map(|(_, p)| p.pos).collect());
        }
    }

    /// 动物走一刻，把它们做的事接过来。
    fn mob_tick(&mut self, w: &mut impl EditWorld, shift: bool) {
        let (env, envs) = (self.mob_env(), self.mob_envs());
        // 这一刻的规则和难度抄给生物和玩家（commands-rules D1）
        self.lv.brief_mobs(&mut self.mobs);
        self.lend_gear();
        let unseen = |p: &sim::player::Player| p.vitals.effects.iter().any(|e| e.0 == sim::vitals::Effect::Invisibility);
        self.mobs.invisible_players = self.ids().into_iter().filter(|&id| self.body_of(id).is_some_and(unseen)).collect();
        self.brief_all();
        // 处理器交出的生物拿走、放回（mod-interaction-events D11），在生物更新之前
        self.mobs.run_level_cmds(&mut self.lv);
        self.mobs.run_effect_cmds(&crate::access::Sight(&*w), &env, &mut self.lv);
        self.mobs.watchers = self.watchers();
        self.mobs.set_spawn_point(self.world_spawn);
        if self.mobs.has_exts() {
            let items: Vec<_> = self.drops.list.iter().filter(|i| i.picked.is_none() && w.column_loaded(i.pos.x.floor() as i32, i.pos.z.floor() as i32)).map(|i| (i.pos, i.stack.clone())).collect();
            self.mobs.survey(&self.lv, &items, &envs);
        }
        // 会捡东西的看得到地上的（vanilla-extra-villager-mob design.md D8）
        self.mobs.ground.clear();
        if self.mobs.wants_ground_items() {
            let lying = self.drops.list.iter().filter(|i| i.picked.is_none() && i.stack.count > 0 && w.column_loaded(i.pos.x.floor() as i32, i.pos.z.floor() as i32));
            self.mobs.ground.extend(lying.map(|i| sim::mob::ai::GroundItem { id: i.id, pos: i.pos, stack: i.stack.clone(), pickup_delay: i.pickup_delay }));
        }
        if envs.is_empty() && !self.lv.forceloads.is_empty() {
            self.mobs.tick_forced(&crate::access::Sight(&*w), &env);
        } else {
            self.mobs.tick_all(&crate::access::Sight(&*w), &envs);
        }
        let traps = std::time::Instant::now();
        // 沉浸工程：动物碰到带电的裸线
        if !self.lv.wirenet.is_empty() {
            for i in 0..self.mobs.list.len() {
                let m = &self.mobs.list[i];
                if !m.alive() || !loaded(w, m.pos) || !self.lv.wirenet.touches(&m.bbox()) {
                    continue;
                }
                let (body, pos) = (m.bbox(), m.pos);
                let (yaw, pitch) = (m.yaw.to_radians() as f64, m.pitch.to_radians() as f64);
                let look = glam::DVec3::new(-yaw.sin() * pitch.cos(), 0.0, yaw.cos() * pitch.cos());
                for d in crate::access::edit(w, &mut self.lv, |e| e.ie_shock(body)) {
                    // 无敌时间里没扣血也照样被推开（原版 knockbackNoSource 不看 hurt 的结果）
                    if !self.mobs.hurt_from(&crate::access::Sight(&*w), i, d, sim::vitals::Cause::WireShock, 0, Some(pos + look), d as f64 / 10.0) {
                        let m = &mut self.mobs.list[i];
                        let (v, k) = (m.vel, d as f64 / 10.0);
                        m.vel = glam::DVec3::new(v.x / 2.0 - look.x * k, if m.on_ground { (v.y / 2.0 + k).min(0.4) } else { v.y }, v.z / 2.0 - look.z * k);
                    }
                }
            }
        }
        // 沉浸工程：通了电的刀片刺网（insertEnergy）电那一片里的活物；动物碰到刺网（onEntityCollision）水平速度 /5、扎一下
        let shocks = std::mem::take(&mut self.lv.razor_shocks);
        if !shocks.is_empty() {
            for p in people(self.present, &mut self.player, &mut self.others) {
                if p.alive() && p.mortal() && shocks.iter().any(|a| a.intersects(&p.bbox())) {
                    p.hurt_in(&crate::access::Sight(&*w), sim::vitals::Cause::RazorShock, sim::tech::razor::SHOCK);
                }
            }
        }
        // 每只身子碰到的方块都要看，生物多时几条线程一起看；下面都不挪生物，看一遍就够
        let look = |mobs: &[sim::mob::Mob]| mobs.iter().map(|m| loaded(&*w, m.pos).then(|| touches(&*w, &m.bbox()))).collect::<Vec<_>>();
        let touched = match &self.lv.threads {
            Some(t) if self.mobs.list.len() >= MANY => t.pools.tick_map(&self.mobs.list, 32, look).concat(),
            _ => look(&self.mobs.list),
        };
        for i in 0..touched.len() {
            let Some((razor, _)) = touched[i] else { continue };
            let m = &self.mobs.list[i];
            if !m.alive() {
                continue;
            }
            let body = m.bbox();
            let shocked = shocks.iter().any(|a| a.intersects(&body));
            if razor {
                let m = &mut self.mobs.list[i];
                m.vel.x /= 5.0;
                m.vel.z /= 5.0;
                self.mobs.hurt_from(&crate::access::Sight(&*w), i, sim::tech::razor::damage(0), sim::vitals::Cause::RazorWire, 0, None, 0.0);
            }
            if shocked {
                self.mobs.hurt_from(&crate::access::Sight(&*w), i, sim::tech::razor::SHOCK, sim::vitals::Cause::RazorShock, 0, None, 0.0);
            }
        }
        // 沉浸工程：动物掉进粉碎机
        for i in 0..touched.len() {
            let m = &self.mobs.list[i];
            if !m.alive() || !matches!(touched[i], Some((_, true))) {
                continue;
            }
            let body = m.bbox();
            if let Some((c, d)) = crate::access::edit(w, &mut self.lv, |e| e.mb_hurt(&body)) {
                self.mobs.hurt_from(&crate::access::Sight(&*w), i, d, c, 0, None, 0.0);
            }
        }
        self.mobs.laps.push("mobs: wires, wire mesh, crushers", traps.elapsed());
        let mut out = std::mem::take(&mut self.mobs.out);
        self.lv.events.extend(out.events);
        for (t, d) in out.done {
            self.lv.notes.add(t, || d);
        }
        if !out.blocks.is_empty() {
            crate::access::edit(w, &mut self.lv, |e| {
                for (p, id) in out.blocks {
                    e.set(p.into(), id);
                }
            });
        }
        // 生物捡走的
        for (id, n) in out.picked {
            if let Some(i) = self.drops.list.iter().position(|i| i.id == id) {
                match self.drops.list[i].stack.with(self.drops.list[i].stack.count.saturating_sub(n)) {
                    Some(s) => self.drops.list[i].stack = s,
                    None => {
                        self.drops.list.remove(i);
                    }
                }
            }
        }
        // 动物吃掉地上的
        for (p, name) in out.eaten {
            let items = &mut self.drops.list;
            let near = (0..items.len()).filter(|&i| items[i].picked.is_none() && items[i].stack.name() == name).min_by(|&a, &b| items[a].pos.distance_squared(p).total_cmp(&items[b].pos.distance_squared(p)));
            if let Some(i) = near.filter(|&i| items[i].pos.distance_squared(p) < 4.0) {
                match items[i].stack.with(items[i].stack.count - 1) {
                    Some(s) => items[i].stack = s,
                    None => {
                        items.remove(i);
                    }
                }
            }
        }
        if !out.edits.is_empty() {
            // 名单还是上一刻的：换成现在的，后面量谁露出几成、说第几个，才和 `mobs.list` 对得上，刚放出来的也数得到
            self.list_bodies(shift);
            crate::access::edit(w, &mut self.lv, |e| out.edits.into_iter().for_each(|f| f(e)));
        }
        for (from, to) in out.converted {
            self.with_engine(w, |engine, host| engine.converted(host, from, to));
        }
        if !out.achieved.is_empty() {
            // 已经记下的先算完，换了人就算到别人头上了
            self.settle_own(w);
            for (who, t, mobs) in out.achieved {
                self.as_player(who, |g| {
                    g.lv.notes.add(t, || Done { who: mobs.into_iter().map(EntityId::Mob).collect(), ..Done::default() });
                    g.settle_own(w);
                });
            }
        }
        self.roll_offers(out.offers, w);
        // 模组的动物让玩家做的事
        for (who, c) in out.asks {
            self.as_player(who, |g| {
                crate::bus::apply(vec![c], &mut g.player, &mut g.inv, w, &mut g.lv, &mut g.hands_on.note);
                g.answer(w);
            });
        }
        // Bee.doHurtTarget：中毒多久看难度（普通 10 秒、困难 18 秒，简单不中毒）
        let poison = self.lv.difficulty.bee_poison();
        for (n, (kind, damage, from, who)) in out.hits.into_iter().enumerate() {
            let by = out.hit_by.iter().find(|b| b.0 == n).copied();
            let weapon = by.and_then(|b| self.mobs.get(b.1)).and_then(|m| m.item_by_slot(sim::mob::monster::EquipmentSlot::MainHand));
            let Some(p) = self.body_of_mut(who) else { continue };
            let hit = Hit::new(sim::vitals::Cause::Mob(kind), damage).from(from).with(weapon, p);
            if p.hurt_by(&crate::access::Sight(&*w), hit).hit {
                if kind == sim::mob::Kind::Bee && poison > 0 {
                    p.affect(sim::vitals::Effect::Poison, poison, 0);
                }
                out.hit_effects.iter().filter(|e| e.0 == n).for_each(|e| p.add_effect(e.1));
                out.ignite.iter().filter(|e| e.0 == n).for_each(|e| p.ignite(e.1));
                knock_back(p, from, 0.4);
                for l in out.hit_lifts.iter().filter(|l| l.0 == n) {
                    p.throw_up(l.1);
                }
                self.lv.events.extend(out.hit_sounds.extract_if(.., |e| e.0 == n).map(|e| e.1));
                if let Some((_, mob, _)) = by {
                    self.mobs.landed(who, mob);
                }
                // EnchantmentHelper.doPostAttackEffects：荆棘、生物手里的火焰附加
                if let Some((_, mob, true)) = by {
                    self.as_player(who, |g| crate::aftermath::bitten(who, &g.lv, &mut g.player, &mut g.inv, &crate::access::Sight(&*w), &mut g.mobs, mob));
                }
            }
        }
        for (n, (cause, damage, from, who)) in out.shot.into_iter().enumerate() {
            let dart = out.shot_by.iter().find(|b| b.0 == n).map(|b| b.1.clone());
            let back = out.shot_back.iter().find(|b| b.0 == n).map(|b| b.1.clone());
            let Some(p) = self.body_of_mut(who) else { continue };
            let burning = p.vitals.fire;
            if dart.clone().is_some_and(|d| d.on_fire) {
                p.ignite(sim::mob::Dart::BURN);
            }
            if p.hurt_by(&crate::access::Sight(&*w), Hit::new(cause, damage).from(back.clone().map_or(from, |b| b.at()))).hit {
                out.shot_effects.iter().filter(|e| e.0 == n).for_each(|e| p.add_effect(e.1));
                // 没有射的人（发射器），凶手是那支箭自己（`AbstractArrow.onHitEntity`）
                if cause == sim::damage_type::arrow()
                    && let Some(dead) = &mut p.vitals.dead
                {
                    dead.push_str(":minecraft:arrow");
                }
                knock_back(p, from, 0.4);
                if let Some(d) = dart {
                    crate::aftermath::shot(self, &crate::access::Sight(&*w), who, cause, &d);
                    // 发射器射的没有凶手
                    if d.owner != 0 {
                        self.mobs.quarrel(who, d.owner);
                    }
                }
                self.lv.events.extend(back.map(|b| self.mobs.arrow_lands(b.at())));
            } else {
                p.vitals.fire = burning;
                self.lv.events.extend(back.and_then(|b| self.mobs.arrow_bounces(b)));
            }
        }
        for (damage, from, who, dart, back) in out.duel {
            crate::rivals::arrow(self, w, (damage, from), who, &dart, back);
        }
        for (who, after, owner) in out.back {
            self.as_player(who, |g| crate::aftermath::suffer(&mut g.player, &mut g.inv, &crate::access::Sight(&*w), &after, &owner));
        }
        let pushed = |who: u32| out.push.iter().filter(|p| p.0 == who).map(|p| p.1).sum::<DVec3>().clamp_length_max(0.2);
        if self.ride.is_none() && self.seat.is_none() && !self.player.flying {
            self.player.delta += pushed(self.id);
        }
        for o in self.others.iter_mut().filter(|o| o.ride.is_none() && o.seat.is_none() && !o.player.flying) {
            o.player.delta += pushed(o.id);
        }
    }

    /// 药水云是谁的：扔的人在时记下他的 UUID，读档回来的照 UUID 找到他的编号。
    fn own_clouds(&mut self) {
        if self.lv.clouds.is_empty() {
            return;
        }
        let mut clouds = std::mem::take(&mut self.lv.clouds);
        for c in &mut clouds {
            let of = |id: u32| if id == self.id { Some(self.cmd.me.uuid) } else { self.others.iter().find(|o| o.id == id).map(|o| o.me.uuid) };
            if c.owner.is_none() && sim::mob::is_player(c.by) {
                c.owner = of(c.by);
            } else if c.by == 0 && let Some(owner) = c.owner {
                let me = (self.present && self.cmd.me.uuid == owner).then_some(self.id);
                c.by = me.or_else(|| self.others.iter().find(|o| o.present && o.me.uuid == owner).map(|o| o.id)).unwrap_or(0);
            }
        }
        self.lv.clouds = clouds;
    }

    /// 世界里现在有哪些人和生物，排进 `lv.bodies`。`shift` 是 0 号位的人潜行没有。
    fn list_bodies(&mut self, shift: bool) {
        let list = &mut self.lv.bodies;
        list.clear();
        let dead = &mut self.lv.dead_orb_targets;
        dead.clear();
        // 先是不旁观、死了没过 20 刻的玩家（`tickDeath` 那时拿走身体）；事件里的下标按 [`players_in`] 分开
        let mut body = |id: u32, p: &sim::player::Player, inv: &crate::inventory::Inventory, shift: bool| {
            if p.mode != GameMode::Spectator && p.vitals.death_time >= 20 {
                dead.push(sim::orb::Near { id, pos: p.pos, eye: p.eye_height_target() as f64, alive: false });
            }
            (p.mode != GameMode::Spectator && p.vitals.death_time < 20).then(|| sim::level::Body { id, bbox: p.bbox(), eye: p.eye_height_target() as f64, living: p.alive() && p.vitals.health > 0.0, shift, on_ground: p.on_ground, kind: None, free: free_slots(inv) })
        };
        if self.present {
            list.extend(body(self.id, &self.player, &self.inv, shift));
        }
        list.extend(self.others.iter().filter(|o| o.present).filter_map(|o| body(o.id, &o.player, &o.inv, o.hands_on.keys.shift)));
        // 动物排在玩家后面：踩压力板、被活塞推、被药水溅到。在场的都在旁观、一个人也没有时照样算
        list.extend(self.mobs.list.iter().map(mob_body));
    }

    /// 发射器这一刻给谁穿了什么（`EquipmentDispenseItemBehavior`）。那一格在同一刻里被别的东西占了、人不在了，就掉在发射器前面。
    fn wear_dispensed(&mut self) {
        use sim::level::Event as E;
        if !self.lv.events.iter().any(|e| matches!(e, E::Equip { .. })) {
            return;
        }
        let (worn, rest) = std::mem::take(&mut self.lv.events).into_iter().partition(|e| matches!(e, E::Equip { .. }));
        self.lv.events = rest;
        for e in Vec::into_iter(worn) {
            let E::Equip { who, slot, stack, at } = e else { continue };
            let done = if sim::mob::is_player(who) { self.dress(who, slot, &stack) } else { self.dress_mob(who, slot, &stack) };
            if !done {
                self.lv.events.push(E::Pop { pos: at, stack });
            }
        }
    }

    fn dress(&mut self, who: u32, slot: usize, stack: &sim::item::Stack) -> bool {
        let put = |g: &mut Self| {
            let Some(place) = gear_slot(&mut g.inv, slot).filter(|s| s.is_none() && g.player.alive()) else { return false };
            *place = Some(stack.clone());
            // 护甲、副手的盾牌换上时 `Gear::tick` 会响，别的（头颅、鞘翅）在这里响
            if slot != 1 && sim::armor::armor(stack.id).is_none() && let Some(e) = sim::armor::Equippable::of(stack) {
                g.player.sound(e.sound.trim_start_matches("minecraft:"), 1.0, 1.0, 0.0);
            }
            true
        };
        self.as_player(who, put).unwrap_or(false)
    }

    fn dress_mob(&mut self, who: u32, slot: usize, stack: &sim::item::Stack) -> bool {
        let Some(m) = self.mobs.get_mut(who) else { return false };
        if !m.wear_dispensed(slot, stack.clone()) {
            return false;
        }
        // `Pig.getEquipSound`：鞍用猪自己的
        let saddle = slot == sim::armor::SADDLE && m.kind == sim::mob::Kind::Pig;
        let source = if sim::mob::monster(m.kind) { "hostile" } else { "neutral" };
        let name = if saddle { Some("minecraft:entity.pig.saddle".to_string()) } else { sim::armor::Equippable::of(stack).map(|e| e.sound) };
        if let Some(name) = name {
            self.lv.play_sound(m.pos, &name, source, 1.0, 1.0);
        }
        true
    }

    /// 世界自己走一刻，发生的事留在 `lv.events` 里等 [`Game::settle`]。
    pub fn world_tick(&mut self, w: &mut impl EditWorld, shift: bool) {
        self.level_step(w, shift, true);
    }

    /// 有加载票就重新计时，冻结时也一样（`ServerLevel.tick`）。
    pub(crate) fn reset_empty_if_active(&mut self) {
        if self.crowd() > 0 || !self.lv.forced.is_empty() || !self.lv.forceloads.is_empty() {
            self.empty = 0;
        }
    }

    /// 正轮到的世界走一刻。`main` = 是主世界：时间和排期函数只有它推进（`ServerLevel.tickTime`）。
    /// 返回实体那一半走了没有：没有人、没有强制加载的区块，过了 [`EMPTY_TIME`] 刻就停下（`ServerLevel.tick` 的 `emptyTime`）。
    pub(crate) fn level_step(&mut self, w: &mut impl EditWorld, shift: bool, main: bool) -> bool {
        if main {
            self.lv.begin_tick();
            self.schedule_tick(w);
        } else {
            self.lv.begin_beside();
        }
        self.reset_empty_if_active();
        self.empty = self.empty.saturating_add(1);
        let awake = self.empty < EMPTY_TIME;
        let day = self.time.now();
        if awake {
            self.mob_tick(w, shift);
        } else {
            // 处理器拿走、放回的生物不等它醒
            let env = self.mob_env();
            self.lv.brief_mobs(&mut self.mobs);
            self.mobs.run_level_cmds(&mut self.lv);
            self.mobs.run_effect_cmds(&crate::access::Sight(&*w), &env, &mut self.lv);
        }
        self.own_clouds();
        // `LivingEntity.tickDeath`：死了 20 刻，拿走身体，效果这时才起作用
        let old = self.present.then_some((self.id, &mut self.player));
        for (id, p) in old.into_iter().chain(self.others.iter_mut().filter(|o| o.present).map(|o| (o.id, &mut o.player))) {
            if p.vitals.death_time >= 20 {
                self.lv.removed.extend(p.leave_body(id));
            }
        }
        self.list_bodies(shift);
        use sim::level::Loose;
        let lv = &mut self.lv;
        lv.day = day.rem_euclid(24000.0);
        lv.clock = day.floor() as i64;
        let items = &mut self.drops.list;
        lv.loose.clear();
        // 保留原下标，卸载列只占位，既不让漏斗收取也不参与写回。
        lv.loose.extend(items.iter().map(|i| Loose { pos: i.pos, stack: (i.picked.is_none() && loaded(w, i.pos)).then(|| i.stack.clone()) }));
        let centers: Vec<IVec3> = self.ids().iter().filter_map(|&id| self.body_of(id)).map(|p| p.pos.floor().as_ivec3()).collect();
        let list = self.lv.tick_blocks(&crate::access::Sight(&*w), &centers, self.sim_radius, awake);
        let writing = std::time::Instant::now();
        if !list.is_empty() {
            w.apply(&list);
        }
        // 这一刻刚留下的也记上是谁的，存档、他走了都来得及
        self.own_clouds();
        self.lv.laps.push("write changes back", writing.elapsed());
        let (lv, items) = (&mut self.lv, &mut self.drops.list);
        let mut k = 0;
        items.retain_mut(|i| {
            let l = lv.loose[k].clone();
            k += 1;
            if i.picked.is_some() || !loaded(w, i.pos) {
                return true;
            }
            i.pos = l.pos;
            match l.stack {
                Some(s) => {
                    i.stack = s.clone();
                    if !awake {
                        return true;
                    }
                    // 岩浆（炼药锅里的也算）和火里烧掉
                    let c = i.pos.floor().as_ivec3();
                    if !w.column_loaded(c.x, c.z) {
                        return true;
                    }
                    let hot = w.block(c.x, c.y, c.z);
                    let burn = world::blocks::reg().state(hot).lava()
                        || matches!(world::blocks::reg().block(hot).name, "fire" | "soul_fire")
                        || in_cauldron(hot, c, &i.bbox()) == Some(Cauldron::Lava);
                    !burn || s.name().starts_with("netherite") || s.name() == "ancient_debris"
                }
                None => false,
            }
        });
        // 处理器的命令、延后到时间的命令（mod-effects-particles D6、D8）：在下面算爆炸伤生物之前执行，命令引起的爆炸才算得到
        self.lv.events.append(&mut self.mobs.out.events);
        crate::bus::drain(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        let due = self.lv.release_later();
        if !due.is_empty() {
            crate::bus::apply(due, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        }
        self.answer(w);
        self.wear_dispensed();
        let n = players_in(&self.lv);
        for e in &self.lv.events {
            use sim::level::Event as E;
            use sim::vitals::Cause;
            match *e {
                E::Push { body, delta, launch } if body >= n => {
                    if let Some(m) = self.mobs.list.get_mut(body - n) {
                        m.pos += delta;
                        m.on_ground = false;
                        if let Some(d) = launch {
                            m.vel[d as usize / 2] = if d % 2 == 0 { 1.0 } else { -1.0 };
                        }
                    }
                }
                E::Zap { body } if body >= n && body - n < self.mobs.list.len() => {
                    self.mobs.thunder_hit(body - n);
                    self.mobs.hurt_from(&crate::access::Sight(&*w), body - n, 5.0, Cause::Lightning, 0, None, 0.0);
                }
                E::Crush { body, damage } | E::Burst { body, damage, .. } | E::Flare { body, damage } | E::Harm { body, damage, .. } if body >= n && body - n < self.mobs.list.len() => {
                    // 原因和玩家那边一样（`fx.rs`）
                    let cause = match *e {
                        E::Crush { .. } => Cause::Anvil,
                        E::Burst { .. } => Cause::Firework,
                        E::Harm { cause, .. } => cause,
                        _ => Cause::Flarestack,
                    };
                    self.mobs.hurt_from(&crate::access::Sight(&*w), body - n, damage, cause, 0, None, 0.0);
                }
                E::WindBurst { pos, power, ref seen, by } => {
                    for (i, m) in self.mobs.list.iter_mut().enumerate().filter(|(_, m)| m.id != by && loaded(w, m.pos)) {
                        // 这一刻刚生出来、还没量过的当成全露着
                        let seen = seen.get(n + i).copied().unwrap_or(1.0);
                        if let Some(v) = sim::wind::push(pos, power, m.pos, m.eye_height() as f64, seen, m.attribute_value(sim::attribute::EXPLOSION_KNOCKBACK_RESISTANCE)) {
                            m.vel += v;
                        }
                    }
                }
                E::Explode { pos, power, ref seen, by, .. } => {
                    for i in 0..self.mobs.list.len() {
                        let d = self.mobs.list[i].pos.distance(pos) / (power as f64 * 2.0);
                        // seen 的下标不能压缩。遮挡率为零也有最低伤害，所以卸载列在这里也要跳过。
                        if d <= 1.0 && loaded(w, self.mobs.list[i].pos) {
                            // 后面躲着的少受伤（`ServerExplosion.getSeenPercent`）；这一刻刚生出来、还没量过的当成全露着
                            let k = (1.0 - d) * seen.get(n + i).copied().unwrap_or(1.0) as f64;
                            let push = k * (1.0 - self.mobs.list[i].attribute_value(sim::attribute::EXPLOSION_KNOCKBACK_RESISTANCE));
                            self.mobs.hurt_from(&crate::access::Sight(&*w), i, ((k * k + k) / 2.0 * 7.0 * power as f64 * 2.0 + 1.0) as f32, Cause::Explosion, by, Some(pos), push);
                        }
                    }
                }
                _ => {}
            }
        }
        let angry: Vec<IVec3> = self.lv.events.iter().filter_map(|e| if let sim::level::Event::Rouse { pos } = e { Some(*pos) } else { None }).collect();
        for p in angry {
            // 离得最近的那个人
            let far = |e: &sim::mob::Env| e.pos.distance_squared(p.as_dvec3());
            let Some(env) = self.mob_envs().into_iter().min_by(|a, b| far(a).total_cmp(&far(b))) else { continue };
            self.mobs.rouse(&crate::access::Sight(&*w), &env, p);
        }
        self.lend_hives();
        self.lv.events.append(&mut self.mobs.out.events);
        self.hear(w);
        awake
    }

    /// 每个人的装备抄给生物。
    fn lend_gear(&mut self) {
        self.mobs.gear = self.ids().into_iter().filter_map(|id| Some((id, self.body_of(id)?.vitals.worn.gear().clone()))).collect();
    }

    fn lend_hives(&mut self) {
        let near: Vec<_> = self.mob_envs().iter().map(|e| e.pos).collect();
        self.mobs.lend_hives(&mut self.lv, &near);
    }

    /// 冻结着的一刻（`/tick freeze`）：生物不动，人照样换装备、搬蜂巢，记的账当刻两边对上，这时存盘蜜蜂才不多不少。
    /// 存盘之前也调：刚放下蜂巢、没等到下一刻就退出的，蜜蜂已经住进去了。
    pub fn lend_to_mobs(&mut self) {
        self.lend_gear();
        self.mobs.take_hives(&mut self.lv);
        self.lend_hives();
    }

    /// 淋着雨没有。
    pub fn rain_on(&mut self, w: &impl EditWorld) {
        self.player.rained = self.lv.weather.is_raining() && {
            let b = self.player.bbox();
            let (x, z) = (self.player.pos.x.floor() as i32, self.player.pos.z.floor() as i32);
            let (roof, c) = (w.roof(x, z), w.climate(x, z));
            [b.min.y, b.max.y].iter().any(|y| sim::weather::rained(&self.lv.weather, c, roof, y.floor() as i32))
        };
    }

    /// 掉在沉浸工程机器上的物品（MultiblockPartBlock.entityInside → onEntityCollision）：冲压机、粉碎机、锯木机、灌装机收进去。
    pub fn machine_items(&mut self, w: &mut impl EditWorld) {
        self.belt_items(w);
        self.magnet_items(w);
        let items = &mut self.drops.list;
        let mut i = 0;
        while i < items.len() {
            if items[i].picked.is_some() || items[i].stack.count == 0 || !loaded(w, items[i].pos) {
                i += 1;
                continue;
            }
            let bb = items[i].bbox().deflate(1.0e-5);
            let (lo, hi) = (bb.min.floor().as_ivec3(), bb.max.floor().as_ivec3());
            'cells: for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        if !w.column_loaded(x, z) || !is_machine(w.block(x, y, z)) {
                            continue;
                        }
                        let p = IVec3::new(x, y, z);
                        // 同一格里的别的掉落物（getEntitiesOfClass(ItemEntity, 这一格)）
                        let cell = sim::collide::Aabb::new(p.as_dvec3(), p.as_dvec3() + 1.0);
                        let mut idx = vec![i];
                        idx.extend((0..items.len()).filter(|&j| {
                            j != i && items[j].picked.is_none() && items[j].stack.count > 0 && items[j].bbox().intersects(&cell) && loaded(w, items[j].pos)
                        }));
                        let mut stacks: Vec<_> = idx.iter().map(|&j| items[j].stack.clone()).collect();
                        if crate::access::edit(w, &mut self.lv, |e| e.mb_collide_items(p, &mut stacks, &bb)) {
                            for (&j, s) in idx.iter().zip(&stacks) {
                                items[j].stack.count = s.count;
                            }
                            break 'cells;
                        }
                    }
                }
            }
            i += 1;
        }
        items.retain(|it| it.stack.count > 0);
    }

    /// 电磁铁（ElectromagnetBlockEntity.tickServer → performMagnetAttraction）：这一刻吸的磁铁把范围里的掉落物往跟前拉。
    fn magnet_items(&mut self, w: &impl Blocks) {
        let magnets = std::mem::take(&mut self.lv.magnets);
        for m in &magnets {
            for it in self.drops.list.iter_mut() {
                // MAGNET_SOURCE_PREDICATE：没在拾取冷却、刚吸到跟前的 40 刻里不吸、已经被别的磁铁吸着的不吸、传送带上的不吸
                if it.stack.count == 0 || it.picked.is_some() || it.pickup_delay > 0 || !it.bbox().intersects(&m.area) || !loaded(w, it.pos) {
                    continue;
                }
                if it.magnet.1 > 0 && it.tick_count.wrapping_sub(it.magnet.1) < sim::tech::magnet::COOLDOWN {
                    continue;
                }
                if it.magnet.0.is_some_and(|k| k != m.key) || it.no_magnet {
                    continue;
                }
                if let Some(v) = sim::tech::magnet::pull(m, it.pos) {
                    if it.magnet.0.is_none() {
                        let vol = 0.125 + self.drops.rng.d() as f32 * 0.25;
                        self.lv.sound_at(it.pos, "immersiveengineering:electromagnet", vol, 1.0);
                        it.magnet.0 = Some(m.key);
                    }
                    it.delta = v;
                }
                if it.pos.distance_squared(m.source) <= 1.0 {
                    it.magnet.1 = it.tick_count;
                }
            }
        }
    }

    /// 掉落物压着传送带（ItemEntity.tick → move → checkInsideBlocks → ConveyorBlock.entityInside），改完速度再乘这一刻的摩擦。
    fn belt_items(&mut self, w: &mut impl EditWorld) {
        let items = &mut self.drops.list;
        if !items.iter().any(|it| it.on_belt.is_some()) {
            return;
        }
        crate::access::edit(w, &mut self.lv, |e| {
            for it in items.iter_mut() {
                if !e.loaded_at(it.pos.floor().as_ivec3()) {
                    continue;
                }
                let Some(f) = it.on_belt.take() else { continue };
                let bb = it.bbox().deflate(1.0e-5);
                let (lo, hi) = (bb.min.floor().as_ivec3(), bb.max.floor().as_ivec3());
                let mut body = sim::tech::conveyor::Body {
                    id: it.id,
                    pos: it.pos,
                    old_y: it.old_y,
                    delta: it.delta,
                    width: 0.25,
                    height: 0.25,
                    player: false,
                    living: false,
                    shift: false,
                    flying: false,
                    on_ground: it.on_ground,
                    fall: it.fall,
                    tick_count: it.tick_count,
                    stack: Some(it.stack.clone()),
                    age: it.age,
                    pickup_delay: it.pickup_delay,
                    no_magnet: it.no_magnet,
                    split: &mut it.split,
                    chute: it.chute,
                };
                for x in lo.x..=hi.x {
                    for y in lo.y..=hi.y {
                        for z in lo.z..=hi.z {
                            let p = IVec3::new(x, y, z);
                            if e.loaded_at(p) {
                                e.conveyor_collide(p, &mut body);
                            }
                        }
                    }
                }
                it.delta = body.delta;
                it.on_ground = body.on_ground;
                it.fall = body.fall;
                it.age = body.age;
                it.pickup_delay = body.pickup_delay;
                it.no_magnet = body.no_magnet;
                it.chute = body.chute;
                if body.pos != it.pos {
                    it.pos = body.pos;
                }
                it.stack.count = body.stack.map_or(0, |s| s.count);
                it.delta.x *= f;
                it.delta.y *= 0.98;
                it.delta.z *= f;
                if it.on_ground && it.delta.y < 0.0 {
                    it.delta.y *= -0.5;
                }
            }
        });
    }

    /// 玩家的身体走一刻：睡觉、移动、碰到的机器、落地、鞘翅磨损。`aim` = 准星指着哪一格。返回（移动前在哪，移动前在不在地上）。
    pub fn body_tick(&mut self, w: &mut impl EditWorld, keys: Keys, opts: &Options, alive: bool, aim: Option<IVec3>) -> (DVec3, bool) {
        self.sleep_tick(w);
        // 走路、坐着、睡着、死了、自己在客户端走的都算（Player.tick）
        self.player.cooldowns.tick();
        self.lv.brief(&mut self.player);
        self.player.install_ext(&self.lv.hooks);
        self.inv.extra.install(&sim::hooks::SlotTable::of(&self.lv.hooks));
        // 自己在客户端走路的人（prediction-move）
        let mut walk = self.walks.take();
        let remote = walk.is_some();
        let check = self.walk_check();
        if let Some(k) = walk.as_mut().filter(|_| self.spawned) {
            k.begin(&self.player, self.ride.is_some() || self.seat.is_some());
        }
        let before = self.player.pos;
        let ground = self.player.on_ground;
        self.player.elytra = self.inv.wings().is_some();
        self.player.boost = self.lv.rockets.iter().filter(|r| r.rider == self.id).count() as u32;
        let perch = self.perch(w, keys.shift);
        if let Some(k) = walk.as_mut().filter(|_| self.spawned) {
            k.watch(&self.player, self.cmd.engine.watching().is_some());
        }
        {
            let solid = Solid { w: &*w, moving: &self.lv.moving };
            // 坐着的人屁股比脚高 0.6（Avatar.DEFAULT_VEHICLE_ATTACHMENT）
            let chair = self.seat.map(|s| s.at - DVec3::Y * 0.6);
            let seat = self.ride.and_then(|id| self.mobs.get(id)).filter(|m| m.alive()).map(|m| m.pos + DVec3::Y * m.kind.seat());
            if let Some(seat) = seat.or(chair).or(perch).filter(|_| alive) {
                self.player.ride(&solid, seat);
            } else if self.sleep.is_none() {
                self.ride = None;
                let keys = if alive { keys } else { Keys::default() };
                self.player.aim = aim;
                match &mut walk {
                    Some(k) => k.step(&mut self.player, &solid, keys, check),
                    None => self.player.tick(&solid, keys, opts),
                }
            } else {
                (self.player.old_pos, self.player.delta) = (before, DVec3::ZERO);
            }
            if let Some(k) = walk.as_mut().filter(|_| self.spawned) {
                k.end(&mut self.player);
            }
            self.walks = walk;
            self.player.live(&solid);
        }
        // 身上的效果交出的命令（mod-effects-particles D2）
        if !self.player.fx_cmds.is_empty() {
            let cmds = std::mem::take(&mut self.player.fx_cmds);
            crate::bus::apply(cmds, &mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        }
        // 沉浸工程：碰到带电的裸线（创造不电）
        if alive && self.player.mortal() && self.lv.wirenet.touches(&self.player.bbox()) {
            let body = self.player.bbox();
            for d in crate::access::edit(w, &mut self.lv, |e| e.ie_shock(body)) {
                self.player.hurt_in(&crate::access::Sight(&*w), sim::vitals::Cause::WireShock, d);
                // ApiUtils.knockbackNoSource：朝看的反方向推，力度 = 伤害 / 10
                let p = &mut self.player;
                let look = p.look_vector().as_dvec3().with_y(0.0).normalize_or_zero() * (d as f64 / 10.0);
                let v = p.delta;
                p.knocked(glam::DVec3::new(v.x / 2.0 - look.x, if p.on_ground { (v.y / 2.0 + d as f64 / 10.0).min(0.4) } else { v.y }, v.z / 2.0 - look.z));
            }
        }
        // 沉浸工程：站在传送带上被带着走（ConveyorBlock.entityInside）；摩擦在下一刻 travel 里乘，这里先按脚下的摩擦折一下
        if alive && !remote && self.sleep.is_none() && self.ride.is_none() && self.seat.is_none() && crate::drops::on_belt(&*w, &self.player.bbox()) {
            let p = &mut self.player;
            let bb = p.bbox().deflate(1.0e-5);
            let (lo, hi) = (bb.min.floor().as_ivec3(), bb.max.floor().as_ivec3());
            let mut split = std::mem::take(&mut self.belt_split);
            let mut body = sim::tech::conveyor::Body {
                id: 0xF_FFFF,
                pos: p.pos,
                old_y: p.old_pos.y,
                delta: p.delta,
                width: 0.6,
                height: p.bbox().max.y - p.bbox().min.y,
                player: true,
                living: true,
                shift: p.crouching,
                flying: p.flying,
                on_ground: p.on_ground,
                fall: p.fall_distance as f32,
                tick_count: p.tick_count,
                stack: None,
                age: 0,
                pickup_delay: 0,
                no_magnet: false,
                split: &mut split,
                chute: self.belt_chute,
            };
            crate::access::edit(w, &mut self.lv, |e| {
                for x in lo.x..=hi.x {
                    for y in lo.y..=hi.y {
                        for z in lo.z..=hi.z {
                            e.conveyor_collide(IVec3::new(x, y, z), &mut body);
                        }
                    }
                }
            });
            if body.delta != p.delta || body.pos != p.pos {
                let below = (body.pos - DVec3::Y * 0.5).floor().as_ivec3();
                let f = if body.on_ground { world::blocks::reg().block(w.block(below.x, below.y, below.z)).friction as f64 * 0.91 } else { 0.91 };
                p.delta = DVec3::new(body.delta.x * f, body.delta.y, body.delta.z * f);
                p.pos = body.pos;
                p.on_ground = body.on_ground;
                p.fall_distance = body.fall as f64;
            }
            self.belt_chute = body.chute;
            self.belt_split = split;
        }
        // 沉浸工程：掉进转着的粉碎机（创造不伤）
        if alive && self.player.mortal() && touches_machine(&*w, &self.player.bbox()) {
            let body = self.player.bbox();
            if let Some((c, d)) = crate::access::edit(w, &mut self.lv, |e| e.mb_hurt(&body)) {
                self.player.hurt_in(&crate::access::Sight(&*w), c, d);
            }
        }
        // 挨了打、死了、成了旁观者都不再躺着（`hurtServer`、`die`、`LivingEntity.tick` 看的 `canInteractWithLevel`）
        let roused = std::mem::take(&mut self.player.vitals.roused);
        if roused || !self.player.alive() || self.player.mode == GameMode::Spectator {
            self.wake(w);
        }
        // 烧着站进炼药锅：锅少一级，他不能动的那一格不少（`mayInteract`）；客户端不猜（`level instanceof ServerLevel`）
        if let Some(p) = self.player.vitals.doused.take().filter(|&p| !self.lv.client_side && self.lv.border.bounds().has_block(p) && !self.hands_on.guarded(p)) {
            crate::access::edit(w, &mut self.lv, |e| e.douse_in_cauldron(p));
        }
        if let Some((at, d)) = self.player.landed.take() {
            // 踩坏耕地；有的模组方块摔进去就坐在里面
            let sit = crate::access::edit(w, &mut self.lv, |e| e.fall_on(at, d));
            if let Some(sim::uses::Did::Sit { pos, at, yaw }) = sit
                && self.seat.is_none()
                && self.ride.is_none()
            {
                self.seat = Some(crate::body::Seat { pos, at, yaw, entity: None });
            }
        }
        // 飞一秒磨损一点
        if self.player.gliding > 0 && self.player.gliding % 20 == 0 && self.player.mortal() {
            let me = &mut self.player;
            let worn = self.inv.wings().is_some_and(|w| {
                *w = w.clone().and_then(|s| me.wear(s, 1));
                w.clone().is_some_and(|s| s.broken())
            });
            if worn {
                self.player.sound("entity.item.break", 0.8, 1.0, 0.2);
            }
        }
        (before, ground)
    }

    /// 手里、身上的地图接着画。
    pub fn tick_maps(&mut self, w: &impl EditWorld) {
        for s in self.inv.items.iter_mut().chain([&mut self.inv.offhand, &mut self.inv.carried]).chain(&mut self.inv.extra.slots) {
            self.lv.settle_map(s);
        }
        for s in [self.inv.selected_stack(), self.inv.offhand.clone()].into_iter().chain(self.inv.extra.slots.iter().cloned()).flatten().filter(sim::map::is_map) {
            if let Some(m) = self.lv.maps.get_mut((s.tag as usize).wrapping_sub(1)).filter(|m| !m.locked) {
                let (sight, entities) = (crate::access::Sight(w), &self.lv.entities);
                // 不用世界时间：冻结时它不走，加速时一刻走几下，总有几列轮不到
                m.at_tick(self.ticks);
                m.update(&sight, self.player.pos);
                m.check_banners(&sight, self.player.pos, |p| sim::map::MapBanner::from_world(p, w.block(p.x, p.y, p.z), entities.get(&p)));
            }
        }
    }
}

/// `lv.bodies` 开头有几个是玩家：事件里的下标小于它的是玩家，其余减去它是第几只动物。还没排过时当有一个
/// （0 号一直指 0 号位的人）。
pub(crate) fn players_in(lv: &sim::level::Level) -> usize {
    if lv.bodies.is_empty() { 1 } else { lv.bodies.iter().take_while(|b| b.is_player()).count() }
}

fn is_machine(id: world::BlockId) -> bool {
    sim::level::kind(id) == sim::level::Kind::IeMultiblock
}

/// 这么多只生物起，碰没碰到刺网、机器分给几条线程看。
const MANY: usize = 256;

/// 身子碰到 (刀片刺网, 沉浸工程多方块) 的格子没有。前一个见 RazorWireBlockEntity.onEntityCollision，后一个是先粗筛，再开编辑。
fn touches(w: &impl sim::collide::Blocks, bb: &sim::collide::Aabb) -> (bool, bool) {
    let b = bb.deflate(1.0e-5);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    let cells = (lo.x..=hi.x).flat_map(|x| (lo.y..=hi.y).flat_map(move |y| (lo.z..=hi.z).map(move |z| (x, y, z))));
    cells.fold((false, false), |(razor, machine), (x, y, z)| {
        if !w.column_loaded(x, z) {
            return (razor, machine);
        }
        let id = w.block(x, y, z);
        (razor || sim::tech::tk(id) == sim::tech::Tk::RazorWire, machine || is_machine(id))
    })
}

/// 碰箱压到沉浸工程多方块没有（先粗筛，再开编辑）。
fn touches_machine(w: &impl sim::collide::Blocks, bb: &sim::collide::Aabb) -> bool {
    let b = bb.deflate(1.0e-5);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| is_machine(w.block(x, y, z)))))
}
