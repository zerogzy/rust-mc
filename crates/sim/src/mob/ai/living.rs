// 照抄原版 26.3 net/minecraft/world/entity/LivingEntity.java（startSleeping、stopSleeping、setPosToBed、checkBedExists）、
// net/minecraft/world/level/block/{AbstractBedBlock,StrawBedBlock}.java（getSleepHeight、onStopSleeping）、
// net/minecraft/world/entity/Mob.java（aiStep 里捡东西的那一段）
// 改动：写成 `GoalCtx`、`Mobs` 的方法；地上的东西由拿着整局游戏的一方每刻抄来，捡走多少交回去

//! 躺床上睡觉、捡地上的东西、看兴趣点（openspec 变更 vanilla-extra-villager-mob，design.md D7、D8）。

use super::Flags;
use super::ctx::{Dyn, GoalCtx};
use crate::Aabb;
use crate::collide;
use crate::item::Stack;
use crate::level::{Event, View};
use crate::mob::poi::PoiManager;
use crate::mob::{Land, Mob, Mobs, flag, types};
use crate::particle::ParticleCmd;
use crate::place::facing_of;
use glam::{DVec3, IVec3};
use world::blocks::reg;
use world::{BlockId, Identifier};

/// 地上的一件东西（`ItemEntity`），`Mobs::tick_all` 之前抄来的。
#[derive(Clone, Debug)]
pub struct GroundItem {
    pub id: u32,
    pub pos: DVec3,
    /// 被捡走的已经从 `count` 里扣掉。
    pub stack: Stack,
    pub pickup_delay: u32,
}

impl GroundItem {
    fn bbox(&self) -> Aabb {
        Aabb::at_feet(self.pos, 0.25, 0.25)
    }
}

fn is_bed(id: BlockId) -> bool {
    crate::level::kind(id) == crate::level::Kind::Bed
}

/// `getSleepHeight`：躺在这张床上离这一格的底多高；不是床、草床缺了床尾时是 None。
fn sleep_height(block: &dyn Fn(IVec3) -> BlockId, p: IVec3) -> Option<f64> {
    let id = block(p);
    if !is_bed(id) {
        return None;
    }
    let r = reg();
    let mut on = id;
    if r.block(id).name == "straw_bed" && r.get(id, "part") == Some("head") {
        on = block(p - crate::place::vec(facing_of(id)));
        if r.block(on).name != "straw_bed" || r.get(on, "part") != Some("foot") {
            return None;
        }
    }
    let top = r.collision(on).iter().map(|b| b[4]).fold(0.0f32, f32::max);
    (top > 0.0).then_some(top as f64)
}

impl Mob {
    /// `isSleeping`：正躺在床上。
    pub fn is_sleeping(&self) -> bool {
        self.has(flag::IN_BED)
    }

    /// `getSleepingPos`：躺在哪张床上（床头那一格）；副本上不知道，看它自己站的那一格。
    pub fn sleeping_pos(&self) -> Option<IVec3> {
        self.is_sleeping().then(|| self.ext.as_ref().and_then(|e| e.sleeping).unwrap_or_else(|| self.pos.floor().as_ivec3()))
    }
}

impl Mobs {
    /// `LivingEntity.stopSleeping`：站到床边，面朝床，床不再有人躺。没在睡时什么也不做。
    pub(in crate::mob) fn stop_sleeping(&mut self, v: &dyn View, m: &mut Mob) {
        let Some(bed) = m.sleeping_pos() else { return };
        m.set(flag::IN_BED, false);
        // 赶它的那一下到这里就算完了，不然下一次躺下又被赶起来
        (m.ext_mut().sleeping, m.ext_mut().kicked) = (None, false);
        // `Villager.stopSleeping`；没有登记这条记忆的不记
        if let Some(b) = m.brain_mut() {
            b.set_memory(&crate::mob::brain_ai::memory::LAST_WOKEN, self.game_time);
        }
        let id = v.block(bed);
        if !is_bed(id) {
            return;
        }
        let free = reg().with_bool(id, "occupied", false);
        if reg().block(id).name == "straw_bed" {
            // 草床只能睡一次（`destroyOnLeave`）
            self.out.edits.push(Box::new(move |e| {
                e.destroy(bed, free, None, false);
            }));
        } else {
            self.mark_bed(bed, id, false);
        }
        let land = Dyn(v);
        let (w, h) = (m.width(), m.height());
        let fits = |p: DVec3| collide::no_collision(&Land(&land), &Aabb::at_feet(p, w, h), Default::default());
        let out = crate::uses::bed_exit(&|p| v.block(p), bed, m.yaw, &fits).unwrap_or(bed.as_dvec3() + DVec3::new(0.5, 1.1, 0.5));
        let d = bed.as_dvec3() + DVec3::new(0.5, 0.0, 0.5) - out;
        m.pos = out;
        m.yaw = crate::mob::wrap((d.z.atan2(d.x).to_degrees() - 90.0) as f32);
        m.pitch = 0.0;
    }

    /// 把 `bed` 标成有人、没人。躺下和起来都从这里排，同一刻里躺下又挨打，先后才不会反过来。
    /// 写的时候再看一眼：这期间床可能拆了、炸了，不是原来那张（`id`，有没有人不论）就不写。
    fn mark_bed(&mut self, bed: IVec3, id: BlockId, occupied: bool) {
        self.out.edits.push(Box::new(move |e| {
            if reg().with_bool(e.get(bed), "occupied", occupied) == reg().with_bool(id, "occupied", occupied) {
                e.set(bed, reg().with_bool(id, "occupied", occupied));
            }
        }));
    }

    /// `AbstractBedBlock.kickVillagerOutOfBed`：`bed` 这一格里躺着的那只起来，没有返回 false。
    /// （不同：原版只认村民，这里谁会躺床都行；会躺床的只有村民。起来的是下一刻，不是当场。）
    pub fn kick_out_of_bed(&mut self, bed: IVec3) -> bool {
        let (lo, hi) = (bed.as_dvec3(), bed.as_dvec3() + DVec3::ONE);
        let on_it = |m: &&mut Mob| {
            let b = m.bbox();
            m.is_sleeping() && b.min.cmplt(hi).all() && b.max.cmpgt(lo).all()
        };
        let Some(m) = self.list.iter_mut().find(on_it) else { return false };
        m.ext_mut().kicked = true;
        true
    }

    /// 躺着的床没了就起来（`LivingEntity.tick`）。
    pub(super) fn check_bed(&mut self, v: &dyn View, m: &mut Mob) {
        if let Some(bed) = m.sleeping_pos()
            && (std::mem::take(&mut m.ext_mut().kicked) || sleep_height(&|p| v.block(p), bed).is_none())
        {
            self.stop_sleeping(v, m);
        }
    }

    /// 有没有哪一只会捡地上的东西；没有就不用抄。
    pub fn wants_ground_items(&self) -> bool {
        self.list.iter().any(|m| types::get(m.kind).is_some_and(|t| t.builder.class.pick_up_item.is_some()))
    }

    /// `Mob.aiStep` 里捡东西的那一段：身边（横着多 1 格）捡得起来、想要的，一件件交给 `pickUpItem`。
    pub(super) fn pick_up_loot(&mut self, w: &Land<Dyn>, env: &crate::mob::Env, m: &mut Mob) {
        let Some(class) = types::get(m.kind).map(|t| &t.builder.class) else { return };
        let Some(pick) = class.pick_up_item else { return };
        if self.ground.is_empty() || !self.world.griefing || !m.alive() {
            return;
        }
        let mut reach = m.bbox();
        (reach.min, reach.max) = (reach.min - DVec3::new(1.0, 0.0, 1.0), reach.max + DVec3::new(1.0, 0.0, 1.0));
        for k in 0..self.ground.len() {
            if !self.ground[k].bbox().intersects(&reach) {
                continue;
            }
            let it = &self.ground[k];
            if it.stack.count == 0 || it.pickup_delay > 0 {
                continue;
            }
            let it = it.clone();
            let mut c = GoalCtx { mobs: self, w: Land(w.0), env, m, disabled: Flags::NONE };
            if !c.wants_to_pick_up(&it.stack) {
                continue;
            }
            let count = it.stack.count;
            let taken = pick(&mut c, it.stack).min(count);
            if taken > 0 {
                self.ground[k].stack.count -= taken;
                self.out.picked.push((it.id, taken));
                // `ClientPacketListener.handleTakeItemEntity`
                let pitch = (self.f() - self.f()) * 1.4 + 2.0;
                self.out.cry(it.pos, "minecraft:entity.item.pickup", 0.2, pitch);
            }
        }
    }
}

impl GoalCtx<'_> {
    // ---- 兴趣点 ----

    /// `ServerLevel.getPoiManager`
    pub fn poi(&self) -> &PoiManager {
        &self.mobs.poi
    }

    pub fn poi_mut(&mut self) -> &mut PoiManager {
        &mut self.mobs.poi
    }

    // ---- 睡觉 ----

    /// `startSleeping`：躺到这张床上；不是床时返回 false。
    pub fn start_sleeping(&mut self, bed: IVec3) -> bool {
        let Some(height) = sleep_height(&|p| self.block(p), bed) else { return false };
        let id = self.block(bed);
        self.mobs.mark_bed(bed, id, true);
        let m = &mut *self.m;
        m.on = 0;
        m.pos = bed.as_dvec3() + DVec3::new(0.5, height + 0.125, 0.5);
        m.vel = DVec3::ZERO;
        m.stop();
        m.set(flag::IN_BED, true);
        m.ext_mut().sleeping = Some(bed);
        true
    }

    /// 见 [`Mobs::stop_sleeping`]。
    pub fn stop_sleeping(&mut self) {
        self.mobs.stop_sleeping(self.w.0.0, self.m);
    }

    // ---- 地上的东西 ----

    /// `wantsToPickUp`
    pub fn wants_to_pick_up(&self, stack: &Stack) -> bool {
        types::get(self.m.kind).and_then(|t| t.builder.class.wants_to_pick_up).is_some_and(|f| f(self, stack))
    }

    /// 地上的这一件；捡完了、没了是 None。
    pub fn ground_item(&self, id: u32) -> Option<GroundItem> {
        self.mobs.ground.iter().find(|i| i.id == id && i.stack.count > 0).cloned()
    }

    /// 碰箱横着多 `h`、竖着多 `v` 格里的东西，由近到远。
    pub fn ground_items(&self, h: f64, v: f64) -> Vec<GroundItem> {
        let mut b = self.m.bbox();
        (b.min, b.max) = (b.min - DVec3::new(h, v, h), b.max + DVec3::new(h, v, h));
        let mut near: Vec<_> = self.mobs.ground.iter().filter(|i| i.stack.count > 0 && i.bbox().intersects(&b)).cloned().collect();
        near.sort_by(|a, b| a.pos.distance_squared(self.m.pos).total_cmp(&b.pos.distance_squared(self.m.pos)));
        near
    }

    /// 从眼睛看不看得见这一点（`hasLineOfSight`）。
    pub fn sees_point(&self, to: DVec3) -> bool {
        self.mobs.sees(&self.w, self.m, to)
    }

    /// `BehaviorUtils.throwItem(body, item, targetPos, (0.3, 0.3, 0.3), 0.3)`：朝那边扔出去，落在地上（扔药水那样的用 `throw_item`）。
    pub fn throw_item_to(&mut self, stack: Stack, to: DVec3) {
        let pos = self.m.pos + DVec3::Y * (self.m.eye_height() - 0.3);
        let vel = (to - self.m.pos).normalize_or_zero() * 0.3;
        self.mobs.out.events.push(Event::Throw { pos, vel, stack });
    }

    // ---- 粒子 ----

    /// `addParticlesAroundSelf`：身边随机撒 5 个。
    pub fn particles_around(&mut self, id: &'static str) {
        self.mobs.particles_around(self.m, id);
    }
}

impl Mobs {
    /// `AbstractVillager.addParticlesAroundSelf`
    pub(in crate::mob) fn particles_around(&mut self, m: &Mob, id: &'static str) {
        let Ok(particle) = Identifier::parse(id) else { return };
        for _ in 0..5 {
            let mut g = || self.gaussian() * 0.02;
            let dist = DVec3::new(g(), g(), g());
            let mut r = || self.f() as f64;
            // getRandomX(1)、getRandomY() + 1、getRandomZ(1)
            let pos = m.pos + DVec3::new((2.0 * r() - 1.0) * m.width(), r() * m.height() + 1.0, (2.0 * r() - 1.0) * m.width());
            self.out.events.push(Event::Particles(ParticleCmd { particle, color: None, scale: 1.0, thing: None, pos, count: 0, dist, speed: 1.0 }));
        }
    }
}

impl Mobs {
    /// 正态分布的一个数（`RandomSource.nextGaussian`）。
    pub(in crate::mob) fn gaussian(&mut self) -> f64 {
        let (a, b) = (1.0 - self.f() as f64, self.f() as f64);
        (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
    }

    /// 在场玩家的 UUID；不在场的是 None。
    pub fn player_uuid(&self, id: u32) -> Option<[i32; 4]> {
        self.people.iter().find(|p| p.0 == id).map(|p| p.1)
    }

    /// 从 `m` 眼睛的高度放一次它自己的声音，音调照它平常的（`LivingEntity.makeSound`）。
    pub(in crate::mob) fn make_sound(&mut self, m: &Mob, name: &'static str) {
        let (volume, pitch) = (m.voice().volume, self.voice_pitch(m));
        self.out.cry(m.pos, name, volume, pitch);
    }
}

impl GoalCtx<'_> {
    /// 见 [`Mobs::player_uuid`]；不是玩家的也是 None。
    pub fn player_uuid(&self, e: super::ctx::EntityRef) -> Option<[i32; 4]> {
        match e {
            super::ctx::EntityRef::Human(id) => self.mobs.player_uuid(id),
            super::ctx::EntityRef::Mob(_) => None,
        }
    }

    /// `level.getPlayerByUUID(who) != null`
    pub fn is_online(&self, who: [i32; 4]) -> bool {
        self.mobs.people.iter().any(|p| p.1 == who)
    }

    /// `CriteriaTriggers.CURED_ZOMBIE_VILLAGER.trigger(who, 自己, villager)`；`who` 不在场时没有。
    pub fn cured_zombie_villager(&mut self, who: [i32; 4], villager: u32) {
        if let Some(p) = self.mobs.people.iter().find(|p| p.1 == who) {
            self.mobs.out.achieved.push((p.0, crate::commands::Trigger::CuredZombieVillager, vec![self.m.id, villager]));
        }
    }

    /// 这个 UUID 的玩家（`EntityReference.getPlayer`）；不在场是 None。
    pub fn player_by_uuid(&self, who: [i32; 4]) -> Option<super::ctx::EntityRef> {
        self.mobs.people.iter().find(|p| p.1 == who).map(|p| super::ctx::EntityRef::Human(p.0))
    }

    /// `makeSound`
    pub fn make_sound(&mut self, name: &'static str) {
        self.mobs.make_sound(self.m, name);
    }

    /// 给自己加效果（`addEffect`）。
    pub fn add_effect(&mut self, effect: crate::effect::MobEffectInstance) {
        self.mobs.add_effect(self.w.0.0, self.m, effect);
    }

    /// 给别的一只照它的样子找路（`nearbyVillager.getNavigation().createPath`）：`f` 里的 `GoalCtx` 是它的。
    pub fn as_other<T>(&mut self, id: u32, f: impl FnOnce(&mut GoalCtx) -> T) -> Option<T> {
        let i = self.mobs.find(id).filter(|_| id != self.m.id)?;
        let mut o = self.mobs.take_shell(i);
        let r = f(&mut GoalCtx { mobs: self.mobs, w: Land(self.w.0), env: self.env, m: &mut o, disabled: Flags::NONE });
        self.mobs.list[i] = o;
        Some(r)
    }
}

impl crate::mob::convert::Interaction<'_> {
    /// 右键的玩家的 UUID。
    pub fn player_uuid(&self) -> Option<[i32; 4]> {
        self.mobs.player_uuid(self.env.who)
    }

    /// 见 [`GoalCtx::make_sound`]。
    pub fn make_sound(&mut self, name: &'static str) {
        let m = self.mobs.list[self.i].clone();
        self.mobs.make_sound(&m, name);
    }
}

impl crate::entity_menu::EntityMenuCtx<'_> {
    /// 世界的游戏刻。
    pub fn game_time(&self) -> i64 {
        self.mobs.game_time
    }

    /// 开着菜单的玩家的 UUID。
    pub fn player_uuid(&self) -> Option<[i32; 4]> {
        self.mobs.player_uuid(self.player)
    }

    /// 见 [`GoalCtx::make_sound`]。
    pub fn make_sound(&mut self, name: &'static str) {
        if let Some(m) = self.mob().cloned() {
            self.mobs.make_sound(&m, name);
        }
    }
}

// ---------------- 村民用的（庄稼、堆肥桶、生孩子） ----------------

impl GoalCtx<'_> {
    /// 登记的类别（`EntityType.getCategory`）；玩家是 `Misc`，不在世界里的是 None。
    pub fn category_of(&self, e: super::ctx::EntityRef) -> Option<types::MobCategory> {
        match e {
            super::ctx::EntityRef::Human(_) => Some(types::MobCategory::Misc),
            super::ctx::EntityRef::Mob(_) => self.kind_of(e).map(crate::mob::biome_spawns::category),
        }
    }

    /// 玩家主手拿着什么（`getMainHandItem`），按名字；不是玩家、空手是 None。
    pub fn player_held(&self, e: super::ctx::EntityRef) -> Option<&'static str> {
        let super::ctx::EntityRef::Human(id) = e else { return None };
        self.mobs.players.iter().find(|p| p.who == id)?.held
    }

    /// `level.destroyBlock(pos, true, this)`：碎掉、掉东西。这一刻走完时才碎。
    pub fn break_block(&mut self, p: IVec3) {
        self.mobs.out.edits.push(Box::new(move |e| {
            let id = e.get(p);
            e.destroy(p, id, None, true);
        }));
    }

    /// `BoneMealItem.growCrop` 加 `levelEvent(1505)`：催一次，出绿点和声音。
    pub fn grow_crop(&mut self, p: IVec3) {
        self.mobs.out.edits.push(Box::new(move |e| {
            if e.bone_meal_on(p) {
                e.boosted(p);
            }
        }));
    }

    /// `ComposterBlock.insertItem` 掷的那一次：`level` 层的堆肥桶里放一个 `item`，返回放完是几层；放不进去是 None。
    pub fn compost(&mut self, level: i32, item: BlockId) -> Option<i32> {
        let chance = crate::rules::rules().compost(item).filter(|_| level < 7)?;
        let up = level == 0 && chance > 0 || self.random_int(100) < chance as i32;
        Some(level + up as i32)
    }

    /// 堆肥桶满了的先倒空（`extractProduce`），再放到 `level` 层；`filled` 时有放东西的声音和粒子（`levelEvent(1500)`）。
    pub fn set_composter(&mut self, p: IVec3, extract: bool, level: i32, filled: bool) {
        self.mobs.out.edits.push(Box::new(move |e| {
            if extract {
                e.extract_compost(p);
            }
            let id = e.get(p);
            let Some(was) = reg().get(id, "level").and_then(|l| l.parse::<i32>().ok()) else { return };
            if was != level {
                e.set(p, reg().with(id, "level", &level.to_string()));
            }
            if filled {
                e.compost_effects(p, level > was);
            }
        }));
    }

    /// 在自己站的地方生一只同种的小的（`addFreshEntity(child)`，年龄 -24000），`set` 改它的字段，返回编号。
    pub fn spawn_offspring(&mut self, set: impl FnOnce(&mut Mob)) -> u32 {
        let mut child = Mob { kind: self.m.kind, pos: self.m.pos, old: self.m.pos, age: -24000, ..Mob::default() };
        child.init_fields();
        set(&mut child);
        self.mobs.add(child)
    }

    /// 改年龄（`setAge`）。
    pub fn set_age(&mut self, age: i32) {
        self.m.age = age;
    }

    /// 刚挨过打、身上还红着（`wasHurtRecently`）。
    pub fn was_hurt_recently(&self) -> bool {
        self.m.hurt > 0
    }
}

// ---------------- 挑落脚点 ----------------

impl GoalCtx<'_> {
    /// `LandRandomPos.getPosAway`：离开 `from` 的方向，左右各 90 度。
    pub fn land_random_pos_away(&mut self, horizontal: i32, vertical: i32, from: DVec3) -> Option<DVec3> {
        self.land_random_pos_with(horizontal, vertical, Some(from), |c, p| c.walk_target_value(p))
    }

    /// `LandRandomPos.getPos(mob, horizontal, vertical, positionWeight)`：照 `weight` 挑最好的。
    pub fn land_random_pos_by(&mut self, horizontal: i32, vertical: i32, weight: impl Fn(&Self, IVec3) -> f32) -> Option<DVec3> {
        self.land_random_pos_with(horizontal, vertical, None, weight)
    }

    /// `PoiManager.getRandom(type, any, ANY, center, radius, random)`
    pub fn random_poi(&mut self, want: impl Fn(crate::mob::poi::PoiKey) -> bool, center: IVec3, radius: i32) -> Option<IVec3> {
        let mut l: Vec<IVec3> = self.poi().in_range(want, center, radius, crate::mob::poi::Occupancy::Any).map(|r| r.pos).collect();
        for i in (2..=l.len()).rev() {
            l.swap(i - 1, self.random_int(i as i32) as usize);
        }
        l.first().copied()
    }

    /// `loadedAndEntityCanStandOn(pos, this)`：这一格的方块顶上是一整面。
    pub fn can_stand_on(&self, p: IVec3) -> bool {
        self.w.0.loaded(p.x >> 4, p.z >> 4) && reg().collision(self.block(p)).iter().any(|b| b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] == 1.0 && b[5] >= 1.0)
    }

    /// 这一格的庄稼（`CropBlock`）熟了没有；不是庄稼是 None。
    pub fn crop_ripe(&self, p: IVec3) -> Option<bool> {
        let id = self.block(p);
        // 瓶子草、下界疣不是 `CropBlock`
        if crate::level::kind(id) != crate::level::Kind::Crop || matches!(reg().block(id).name, "pitcher_crop" | "nether_wart") {
            return None;
        }
        let age = reg().get(id, "age").and_then(|a| a.parse::<u32>().ok())?;
        Some(age >= crate::grow::max_age(id))
    }
}

impl GoalCtx<'_> {
    /// `RandomPos.generateRandomDirectionWithinRadians`：离开 `from` 的方向左右各 90 度，超出范围的是 None。
    pub(super) fn random_direction_away(&mut self, horizontal: i32, vertical: i32, from: DVec3) -> Option<DVec3> {
        use std::f64::consts::{FRAC_PI_2, SQRT_2};
        let (d, h) = (self.m.pos - from, horizontal as f64);
        let a = d.z.atan2(d.x) - FRAC_PI_2 + (2.0 * self.random_float() as f64 - 1.0) * FRAC_PI_2;
        let dist = (self.random_float() as f64).sqrt() * h * SQRT_2;
        let (x, z) = (-dist * a.sin(), dist * a.cos());
        if x.abs() > h || z.abs() > h {
            return None;
        }
        let y = (self.random_int(2 * vertical + 1) - vertical) as f64;
        Some(DVec3::new(x.floor(), y, z.floor()))
    }
}
