//! 权威状态的一刻：生物、世界、玩家的身体、掉落物碰到的机器。各步的先后由 `camera::Controller::frame` 排。

use glam::{DVec3, IVec3};
use sim::collide::Blocks;
use sim::player::{GameMode, Keys, Options};

use crate::{Game, Out};
use crate::access::EditWorld;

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

/// LivingEntity.knockback：从 `from` 那边打来，力度 `power`；击退抗性（护甲材料）按比例减，减完没了就不动。
pub(crate) fn knock_back(p: &mut sim::player::Player, from: DVec3, power: f64) {
    let k = power * (1.0 - p.vitals.guard_now().knockback as f64);
    if k > 0.0 {
        let d = (p.pos - from).with_y(0.0).normalize_or_zero() * k;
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
            off: inv.offhand.map(|s| s.name()),
            worn: inv.armor.map(|s| s.map(|s| s.name())),
            staff: here && [inv.selected_stack(), inv.offhand].iter().flatten().any(|s| s.name() == "shepherd_staff"),
            day: day.rem_euclid(24000.0),
            radius: self.sim_radius,
            rain: self.lv.weather.is_raining(),
            thunder: self.lv.weather.is_thundering(),
            clock: day.floor() as i64,
        }
    }

    /// 屠宰工艺：身上带着尸体（CarcassItem.inventoryTick）每件每刻千分之一沾血——穿着屠夫靴 / 围裙就磨它们，没穿就上血迹 / 血溅；
    /// 身上带着口罩、手套、靴子、围裙就去掉对应的效果；血迹、血溅往下滴血。
    pub fn butcher_tick(&mut self) {
        use sim::vitals::Effect as E;
        let (p, inv) = (&mut self.player, &mut self.inv);
        if !p.alive() {
            return;
        }
        let creative = p.mode == GameMode::Creative;
        let carried: Vec<&'static str> = inv.items.iter().chain(&inv.armor).chain([&inv.offhand]).flatten().map(|s| s.name()).collect();
        for _ in carried.iter().filter(|n| n.ends_with("_carcass")) {
            if p.vitals.rand() * 1000.0 >= 1.0 {
                continue;
            }
            for (k, gear, e) in [(0, "boots", E::BloodTrail), (1, "apron", E::BloodSplatter)] {
                match inv.armor[k] {
                    Some(s) if s.name() == gear => {
                        if !creative {
                            inv.armor[k] = s.wear(1);
                        }
                    }
                    _ => p.affect(e, 3600, 0),
                }
            }
        }
        for (gear, e) in [("mask", E::PungentReek), ("gloves", E::DirtyHands), ("boots", E::BloodTrail), ("apron", E::BloodSplatter)] {
            if carried.contains(&gear) && p.vitals.has(e) {
                p.vitals.effects.retain(|x| x.0 != e);
            }
        }
        if p.vitals.has(E::BloodTrail) {
            self.lv.puff("falling_lava", p.pos - DVec3::Y * 0.25, DVec3::new(0.25, 0.5, 0.25), 3);
        }
        if p.vitals.has(E::BloodSplatter) && p.vitals.rand() < 0.2 {
            self.lv.puff("falling_lava", p.pos + DVec3::Y, DVec3::new(0.5, 0.5, 0.25), 1);
        }
    }

    /// 隔一阵看一眼动物会在意的：地上能吃的、附近的箱子和鸡笼；准星指着的花还有没有蜜。
    fn survey(&mut self, w: &impl EditWorld, aim: Option<IVec3>) {
        use sim::level::{Kind, kind};
        if self.ticks % 10 == 0 {
            let food = self.drops.list.iter().filter(|i| i.picked.is_none() && sim::mob::farm::wanted(i.stack.name()));
            self.mobs.crumbs.clear();
            self.mobs.crumbs.extend(food.map(|i| (i.pos, i.stack.name())));
        }
        if self.ticks % 100 == 0 {
            let at: Vec<DVec3> = self.mob_envs().iter().map(|e| e.pos).collect();
            let m = &mut self.mobs;
            [&mut m.homes, &mut m.stores, &mut m.cages].into_iter().for_each(|l| l.clear());
            for (&p, be) in self.lv.entities.iter().filter(|(p, _)| at.iter().any(|q| p.as_dvec3().distance_squared(*q) < 9216.0)) {
                let id = w.block(p.x, p.y, p.z);
                match kind(id) {
                    Kind::Chest | Kind::TrappedChest | Kind::Barrel => {
                        m.homes.push(p);
                        if sim::place::Edits::tempting(be).is_some() {
                            m.stores.push(p);
                        }
                    }
                    Kind::Cage if world::blocks::reg().is(id, "occupied", "true") => m.cages.push(p),
                    _ => {}
                }
            }
        }
        let aims = aim.into_iter().chain(self.others.iter().filter(|o| o.present).filter_map(|o| o.hands_on.aim));
        for p in aims.collect::<Vec<_>>() {
            self.nectar(w, p);
        }
    }

    /// 准星指着的花还有蜜：冒点亮光。
    fn nectar(&mut self, w: &impl EditWorld, p: IVec3) {
        if self.ticks % 20 == 0
            && let id = w.block(p.x, p.y, p.z)
            && world::blocks::reg().tag(id, "flowers")
            && self.mobs.nectar(id, p)
            && self.drops.rng.f() < 0.25
        {
            let n = 1 + (self.drops.rng.f() * 2.0) as u32;
            self.lv.puff("wax_on", p.as_dvec3() + DVec3::new(0.5, 0.73, 0.5), DVec3::new(0.14, 0.11, 0.14), n);
        }
    }

    /// 放出来的鸡、孵出来的小鸡、要说的话：从事件里挑出来。
    fn hear(&mut self, w: &mut impl EditWorld) {
        use sim::level::Event as E;
        // 生物、爆炸这些事件交出的命令
        crate::bus::drain(&mut self.player, &mut self.inv, w, &mut self.lv, &mut self.hands_on.note);
        for e in std::mem::take(&mut self.lv.events) {
            match e {
                E::Hen { pos, food, health } => self.mobs.add_hen(pos, false, food, health),
                E::Chick { pos } => self.mobs.add_hen(pos, true, 0, 0.0),
                E::Note { key, args } => self.out.push(Out::Note(key, args)),
                E::Tip { key, pos } => {
                    if pos.is_none_or(|(p, r)| (p.as_dvec3() + 0.5).distance(self.player.pos) <= r) && self.told.insert(key.into()) {
                        self.out.push(Out::Tip(key));
                    }
                    // 写明了在哪发生的，走近的人都看得到
                    let Some((p, r)) = pos else { continue };
                    for o in self.others.iter_mut().filter(|o| o.present && (p.as_dvec3() + 0.5).distance(o.player.pos) <= r) {
                        if o.told.insert(key.into()) {
                            o.out.push(Out::Tip(key));
                        }
                    }
                }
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
                E::Tip { key, pos: None } => {
                    if self.told.insert(key.into()) {
                        self.out.push(Out::Tip(key));
                    }
                }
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

    /// 身上的口袋电脑走一刻（PocketComputerItem.inventoryTick），样子记进 `looks`。
    fn pockets(&mut self) {
        let mut looks = Vec::new();
        for s in self.inv.items.iter_mut().chain(self.inv.armor.iter_mut()).chain([&mut self.inv.offhand]).flatten() {
            if s.name() == "system_pocket_computer" {
                self.lv.cc_pocket(s, self.player.pos);
                if let (Some(id), _) = sim::tech::cc::item_state(s) {
                    let (on, blink) = self.lv.cc_pocket_state(s);
                    looks.push((id, if blink { 2 } else { on as u8 }));
                }
            }
        }
        self.looks = (!looks.is_empty() || self.lv.cc.is_some()).then_some(looks);
    }

    /// 动物走一刻，把它们做的事接过来。
    fn mob_tick(&mut self, w: &mut impl EditWorld, aim: Option<IVec3>) {
        self.survey(&*w, aim);
        let (env, envs) = (self.mob_env(), self.mob_envs());
        // 这一刻的规则和难度抄给生物和玩家（commands-rules D1）
        self.lv.brief_mobs(&mut self.mobs);
        self.brief_all();
        // 处理器交出的生物拿走、放回（mod-interaction-events D11），在生物更新之前
        self.mobs.run_level_cmds(&mut self.lv);
        self.mobs.run_effect_cmds(&crate::access::Sight(&*w), &env, &mut self.lv);
        self.mobs.watchers = self.watchers();
        self.mobs.tick_all(&crate::access::Sight(&*w), &envs);
        // 沉浸工程：动物碰到带电的裸线
        if !self.lv.wirenet.is_empty() {
            for i in 0..self.mobs.list.len() {
                let m = &self.mobs.list[i];
                if !m.alive() || !self.lv.wirenet.touches(&m.bbox()) {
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
        for i in 0..self.mobs.list.len() {
            let m = &self.mobs.list[i];
            if !m.alive() {
                continue;
            }
            let body = m.bbox();
            let shocked = shocks.iter().any(|a| a.intersects(&body));
            if touches_razor(&*w, &body) {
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
        for i in 0..self.mobs.list.len() {
            let m = &self.mobs.list[i];
            if !m.alive() || !touches_machine(&*w, &m.bbox()) {
                continue;
            }
            let body = m.bbox();
            if let Some((c, d)) = crate::access::edit(w, &mut self.lv, |e| e.mb_hurt(&body)) {
                self.mobs.hurt_from(&crate::access::Sight(&*w), i, d, c, 0, None, 0.0);
            }
        }
        let out = std::mem::take(&mut self.mobs.out);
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
        // 动物吃掉地上的、老鼠翻箱子、狐狸踩蛋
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
        if !(out.pilfer.is_empty() && out.crush.is_empty()) {
            crate::access::edit(w, &mut self.lv, |e| {
                out.pilfer.into_iter().for_each(|p| e.pilfer(p));
                out.crush.into_iter().for_each(|p| e.crush_egg(p));
            });
        }
        for (kind, damage, from, who) in out.hits {
            let p = if who == self.id { Some(&mut self.player) } else { self.others.iter_mut().find(|o| o.id == who).map(|o| &mut o.player) };
            let Some(p) = p else { continue };
            if p.hurt_in(&crate::access::Sight(&*w), sim::vitals::Cause::Mob(kind), damage) {
                // Bee.doHurtTarget：中毒多久看难度（普通 10 秒、困难 18 秒，简单不中毒）
                let poison = self.lv.difficulty.bee_poison();
                if kind == sim::mob::Kind::Bee && poison > 0 {
                    p.affect(sim::vitals::Effect::Poison, poison, 0);
                }
                knock_back(p, from, 0.4);
            }
        }
        let pushed = |who: u32| out.push.iter().filter(|p| p.0 == who).map(|p| p.1).sum::<DVec3>().clamp_length_max(0.2);
        if self.ride.is_none() && self.seat.is_none() && !self.player.flying {
            self.player.delta += pushed(self.id);
        }
        for o in self.others.iter_mut().filter(|o| o.ride.is_none() && o.seat.is_none() && !o.player.flying) {
            o.player.delta += pushed(o.id);
        }
    }

    /// 世界自己走一刻，发生的事留在 `lv.events` 里等 [`Game::settle`]。`aim` = 准星指着哪一格。
    /// 返回身上的口袋电脑现在的样子（编号 → 1 开着、2 光标在闪；没有电脑是 None）。
    pub fn world_tick(&mut self, w: &mut impl EditWorld, shift: bool, aim: Option<IVec3>) -> Option<Vec<(u32, u8)>> {
        self.lv.begin_tick();
        self.schedule_tick(w);
        let day = self.time.now();
        self.mob_tick(w, aim);
        sim::food::kc::drive_mills(&mut self.mobs, &mut self.lv, &|q| w.block(q.x, q.y, q.z));
        use sim::level::{Body, Loose};
        for id in self.others.iter().filter(|o| o.present).map(|o| o.id).collect::<Vec<_>>() {
            self.as_player(id, |g| g.pockets());
        }
        let lv = &mut self.lv;
        lv.day = day.rem_euclid(24000.0);
        lv.clock = day.floor() as i64;
        lv.bodies.clear();
        // 先是不旁观的玩家；事件里的下标按 [`players_in`] 分开
        let body = |id: u32, p: &sim::player::Player, shift: bool| (p.mode != GameMode::Spectator).then(|| Body { id, bbox: p.bbox(), living: true, shift, on_ground: p.on_ground, hen: false });
        if self.present {
            lv.bodies.extend(body(self.id, &self.player, shift));
        }
        lv.bodies.extend(self.others.iter().filter(|o| o.present).filter_map(|o| body(o.id, &o.player, o.hands_on.keys.shift)));
        if !lv.bodies.is_empty() {
            // 动物排在玩家后面：踩压力板、被活塞推
            lv.bodies.extend(self.mobs.list.iter().map(|m| Body { id: m.id, bbox: m.bbox(), living: m.alive(), shift: false, on_ground: m.on_ground, hen: m.kind == sim::mob::Kind::Chicken }));
        }
        let items = &mut self.drops.list;
        lv.loose.clear();
        lv.loose.extend(items.iter().map(|i| Loose { pos: i.pos, stack: i.picked.is_none().then_some(i.stack) }));
        self.pockets();
        let looks = self.looks.take();
        let centers: Vec<IVec3> = self.ids().iter().filter_map(|&id| self.body_of(id)).map(|p| p.pos.floor().as_ivec3()).collect();
        let (lv, items) = (&mut self.lv, &mut self.drops.list);
        let list = lv.tick_world(&crate::access::Sight(&*w), &centers, self.sim_radius);
        crate::cc_jobs::run(lv, &self.player, &self.cmd.me.name, &self.mobs);
        if !list.is_empty() {
            w.apply(&list);
        }
        let mut k = 0;
        items.retain_mut(|i| {
            let l = lv.loose[k];
            k += 1;
            if i.picked.is_some() {
                return true;
            }
            i.pos = l.pos;
            match l.stack {
                Some(s) => {
                    i.stack = s;
                    // 岩浆和火里烧掉
                    let hot = w.block(i.pos.x.floor() as i32, i.pos.y.floor() as i32, i.pos.z.floor() as i32);
                    let burn = world::blocks::reg().state(hot).lava() || matches!(world::blocks::reg().block(hot).name, "fire" | "soul_fire");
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
                    self.mobs.hurt_from(&crate::access::Sight(&*w), body - n, 5.0, Cause::Lightning, 0, None, 0.0);
                }
                E::Crush { body, damage } | E::Burst { body, damage } | E::Slice { body, damage } | E::Flare { body, damage } | E::Harm { body, damage, .. } if body >= n && body - n < self.mobs.list.len() => {
                    // 原因和玩家那边一样（`fx.rs`）
                    let cause = match *e {
                        E::Crush { .. } => Cause::Anvil,
                        E::Burst { .. } => Cause::Firework,
                        E::Slice { .. } => Cause::Fan,
                        E::Harm { cause, .. } => cause,
                        _ => Cause::Flarestack,
                    };
                    self.mobs.hurt_from(&crate::access::Sight(&*w), body - n, damage, cause, 0, None, 0.0);
                }
                E::Explode { pos, power, .. } => {
                    for i in 0..self.mobs.list.len() {
                        let d = self.mobs.list[i].pos.distance(pos) / (power as f64 * 2.0);
                        if d <= 1.0 {
                            let k = 1.0 - d;
                            let push = k * (1.0 - self.mobs.list[i].attribute_value(sim::attribute::EXPLOSION_KNOCKBACK_RESISTANCE));
                            self.mobs.hurt_from(&crate::access::Sight(&*w), i, ((k * k + k) / 2.0 * 7.0 * power as f64 * 2.0 + 1.0) as f32, Cause::Explosion, 0, Some(pos), push);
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
        self.lv.events.append(&mut self.mobs.out.events);
        self.hear(w);
        looks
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
        self.magnet_items();
        let items = &mut self.drops.list;
        let mut i = 0;
        while i < items.len() {
            if items[i].picked.is_some() || items[i].stack.count == 0 {
                i += 1;
                continue;
            }
            let bb = items[i].bbox().deflate(1.0e-5);
            let (lo, hi) = (bb.min.floor().as_ivec3(), bb.max.floor().as_ivec3());
            'cells: for x in lo.x..=hi.x {
                for y in lo.y..=hi.y {
                    for z in lo.z..=hi.z {
                        if !is_machine(w.block(x, y, z)) {
                            continue;
                        }
                        let p = IVec3::new(x, y, z);
                        // 同一格里的别的掉落物（getEntitiesOfClass(ItemEntity, 这一格)）
                        let cell = sim::collide::Aabb::new(p.as_dvec3(), p.as_dvec3() + 1.0);
                        let mut idx = vec![i];
                        idx.extend((0..items.len()).filter(|&j| j != i && items[j].picked.is_none() && items[j].stack.count > 0 && items[j].bbox().intersects(&cell)));
                        let mut stacks: Vec<_> = idx.iter().map(|&j| items[j].stack).collect();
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
    fn magnet_items(&mut self) {
        let magnets = std::mem::take(&mut self.lv.magnets);
        for m in &magnets {
            for it in self.drops.list.iter_mut() {
                // MAGNET_SOURCE_PREDICATE：没在拾取冷却、刚吸到跟前的 40 刻里不吸、已经被别的磁铁吸着的不吸、传送带上的不吸
                if it.stack.count == 0 || it.picked.is_some() || it.pickup_delay > 0 || !it.bbox().intersects(&m.area) {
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
                    stack: Some(it.stack),
                    age: it.age,
                    pickup_delay: it.pickup_delay,
                    no_magnet: it.no_magnet,
                    split: &mut it.split,
                    chute: it.chute,
                };
                for x in lo.x..=hi.x {
                    for y in lo.y..=hi.y {
                        for z in lo.z..=hi.z {
                            e.conveyor_collide(IVec3::new(x, y, z), &mut body);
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
        if self.sleep.is_some() && self.player.vitals.hurt_time == 10 {
            self.wake(w);
        }
        if let Some((at, d)) = self.player.landed.take() {
            // 踩坏耕地；摔进森罗的垃圾桶就坐在里面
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
            let worn = self.inv.wings().is_some_and(|w| {
                *w = w.and_then(|s| s.wear(1));
                w.is_some_and(|s| s.broken())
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
        for s in [self.inv.selected_stack(), self.inv.offhand].into_iter().chain(self.inv.extra.slots.iter().copied()).flatten().filter(|s| s.name() == "filled_map") {
            if let Some(m) = self.lv.maps.get_mut((s.tag as usize).wrapping_sub(1)) {
                m.update(&crate::access::Sight(w), self.player.pos);
            }
        }
    }
}

/// `lv.bodies` 开头有几个是玩家：事件里的下标小于它的是玩家，其余减去它是第几只动物。没人在场也没排过时当有一个
/// （0 号一直指 0 号位的人）。
pub(crate) fn players_in(lv: &sim::level::Level) -> usize {
    lv.bodies.iter().take_while(|b| b.is_player()).count().max(1)
}

fn is_machine(id: world::BlockId) -> bool {
    sim::level::kind(id) == sim::level::Kind::IeMultiblock
}

/// 碰箱压到沉浸工程多方块没有（先粗筛，再开编辑）。
/// 身子碰到刀片刺网的格子没有（RazorWireBlockEntity.onEntityCollision）。
fn touches_razor(w: &impl sim::collide::Blocks, bb: &sim::collide::Aabb) -> bool {
    let b = bb.deflate(1.0e-5);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| sim::tech::tk(w.block(x, y, z)) == sim::tech::Tk::RazorWire)))
}

fn touches_machine(w: &impl sim::collide::Blocks, bb: &sim::collide::Aabb) -> bool {
    let b = bb.deflate(1.0e-5);
    let (lo, hi) = (b.min.floor().as_ivec3(), b.max.floor().as_ivec3());
    (lo.x..=hi.x).any(|x| (lo.y..=hi.y).any(|y| (lo.z..=hi.z).any(|z| is_machine(w.block(x, y, z)))))
}
