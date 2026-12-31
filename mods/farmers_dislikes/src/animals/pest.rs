//! 来捣乱的：老鼠翻箱子、啃庄稼；麻雀啄熟麦子；狐狸踩蛋；猫捉老鼠和麻雀。还有赶麻雀的稻草人。

use super::*;
use modapi::{Act, Attribute, AttributeSupplier, BlockCtx, Cause, EntityClass, EntityTypeBuilder, Hit, HoverText, InteractionResult, ItemBehaviour, ItemProps, ItemUse, MobCategory, Sounds, Spec, Voice, Wild};

/// 稻草人管多远。
const SCARE: f64 = 64.0;

fn stops(m: &Mob) -> bool {
    m.goal.is_none()
}

impl Farm {
    /// 狐狸夜里抓麻雀，猫抓老鼠和麻雀：挑好对手，打是引擎那套。
    pub(super) fn hunt(&mut self, h: &mut Herd, env: &Env, m: &mut Mob, step: u16) {
        let prey = match m.kind {
            Kind::Cat => [rat(), sparrow()],
            Kind::Fox if env.night() && !m.has(flag::TAME) => [sparrow(), sparrow()],
            _ => return,
        };
        if m.baby() || m.target != 0 || m.full != 0 || h.int(20) >= step as u32 {
            return;
        }
        let found = h.closest(m.pos, 14.0, |o, _| prey.contains(&o.kind)).map(|o| o.id);
        match found {
            Some(id) => (m.target, m.grudge) = (id, 300),
            None if m.kind == Kind::Cat => m.full = 200, // 附近没有，过会儿再看
            None => {}
        }
    }

    pub(super) fn rat(&mut self, h: &mut Herd, env: &Env, m: &mut Mob, step: u16) {
        // 躲猫、躲人
        let foe = h.rival(m).unwrap_or(*env);
        let mut from = (foe.prey && foe.pos.distance_squared(m.pos) < 64.0).then_some((foe.pos, 1.55));
        if from.is_none() && (h.tick_count() + m.id as u64) % 4 < step as u64 {
            from = h.closest(m.pos, 6.0, |o, _| o.kind == Kind::Cat).map(|o| (o.pos, 1.5));
        }
        if m.scare > 0 || from.is_some() {
            quit(h, m);
            m.act = Act::Flee;
            if stops(m) {
                h.wander(m, 12, from.map_or(1.5, |f| f.1), from.map(|f| f.0));
                m.set(flag::RUN, true);
            }
            return;
        }
        if m.act == Act::Flee && stops(m) {
            m.act = Act::Idle;
        }
        if care(m).spot.is_none() && self.nibble(h, m, step, &rat_food, (20, 20), 1.25, 1.2) != Nibble::None {
            return;
        }
        if self.forage(h, m, step) {
            return;
        }
        if stops(m) && (m.wet || h.int(120) < step as u32) {
            m.act = Act::Stroll;
            h.wander(m, 10, 1.0, None);
        }
        h.gaze(env, m, step);
    }

    /// 翻箱子、啃庄稼。规则 `mob_griefing` 关着就不做。
    fn forage(&mut self, h: &mut Herd, m: &mut Mob, step: u16) -> bool {
        if !h.griefing() {
            return false;
        }
        let c = care(m);
        c.seek = c.seek.saturating_sub(step);
        let (seek, spot, way) = (c.seek, c.spot, c.way);
        let crop = |id: BlockId| match reg().block(id).name {
            "carrots" | "potatoes" => num(id, "age") >= 7,
            "beetroots" => num(id, "age") >= 3,
            "hay_block" | "melon" | "pumpkin" => true,
            _ => false,
        };
        let good = |s: &Self, h: &Herd, p: IVec3| crop(h.block(p)) || is_store(h.block(p)) && s.stores.contains(&p) && reg().collision(h.block(p + IVec3::Y)).is_empty();
        let Some(p) = spot else {
            if seek > 0 || !self.scan(h) {
                return false;
            }
            let found = nearest(cell(m), 12, -2..=2, &|p| good(self, h, p));
            let chew = h.between(150, 450) as u16;
            let c = care(m);
            (c.seek, c.spot, c.way, c.back, c.chew) = (if found.is_some() { 20 } else { 100 }, found, 0, false, chew);
            return false;
        };
        if !good(self, h, p) || way > 400 {
            quit(h, m);
            care(m).seek = 100;
            return false;
        }
        m.act = Act::Follow;
        let store = is_store(h.block(p));
        if m.pos.distance_squared(p.as_dvec3() + DVec3::new(0.5, if store { 1.0 } else { 0.5 }, 0.5)) > 1.5 {
            care(m).way += step;
            let to = if h.stands(m.kind, p) {
                Some(p)
            } else if store {
                Some(p + IVec3::Y).filter(|q| h.stands(m.kind, *q))
            } else {
                beside(h, m.kind, m.pos, p, true)
            };
            match to {
                Some(q) => h.go(m, foot(q), 1.15, true),
                None => care(m).way = 999,
            }
            return true;
        }
        h.stop(m);
        h.look_at(m, p.as_dvec3() + 0.5, step);
        if !care(m).back && store && !is(h.block(p), "barrel") {
            care(m).back = true;
            h.lid(p, true);
        }
        let c = care(m);
        c.chew = c.chew.saturating_sub(step);
        if c.chew == 0 {
            if store {
                h.edit(move |c| pilfer(c, p));
                self.stores.retain(|s| *s != p);
                tip_near(h, "farmers_dislikes.msg.first_rat_raid", p.as_dvec3(), 32.0);
            } else {
                h.destroy(p);
            }
            munch(h, m);
            quit(h, m);
            care(m).seek = 6000;
        }
        true
    }

    pub(super) fn sparrow(&mut self, h: &mut Herd, env: &Env, m: &mut Mob, step: u16) {
        // 在天上：飞到了就落下来
        if m.has(flag::FLY) {
            if stops(m) {
                match care(m).perch.take() {
                    Some(p) => (m.goal, m.pace) = (Some(p), 1.3),
                    None => land(h, m),
                }
            }
            return;
        }
        let turn = h.tick_count() + m.id as u64;
        // 稻草人、猫、狐狸
        if turn % 20 < step as u64 {
            let near = self.scarers.iter().filter(|p| (**p - m.pos).abs().max_element() < SCARE);
            if let Some(p) = near.min_by(|a, b| a.distance_squared(m.pos).total_cmp(&b.distance_squared(m.pos))).copied() {
                return take_off(h, m, Some(p), 16.0, 1.4);
            }
        }
        let foe = if m.scare > 0 {
            Some(if env.seen { env.pos } else { m.pos + m.vel })
        } else if turn % 4 < step as u64 {
            h.closest(m.pos, 9.0, |o, d| o.kind == Kind::Fox || o.kind == Kind::Cat && d < 49.0).map(|o| o.pos)
        } else {
            None
        };
        if let Some(p) = foe {
            m.scare = 0;
            return take_off(h, m, Some(p), 12.0, 2.2);
        }
        if self.peck_crop(h, env, m, step) {
            return;
        }
        if m.act == Act::Follow {
            m.act = Act::Idle;
        }
        if stops(m) {
            if m.wet || h.int(600) < step as u32 {
                return take_off(h, m, None, 10.0, 1.15);
            }
            if h.int(120) < step as u32 {
                m.act = Act::Stroll;
                h.wander(m, 6, 0.8, None);
            }
        }
        h.gaze(env, m, step);
    }

    /// 啄熟了的小麦：掉一段，偶尔变成别的苗。
    fn peck_crop(&mut self, h: &mut Herd, env: &Env, m: &mut Mob, step: u16) -> bool {
        if !h.griefing() {
            return false;
        }
        let c = care(m);
        c.seek = c.seek.saturating_sub(step);
        let (seek, spot, way) = (c.seek, c.spot, c.way);
        let ripe = |h: &Herd, p: IVec3| is(h.block(p), "wheat") && num(h.block(p), "age") >= 7 && is(h.block(p - IVec3::Y), "farmland");
        if env.night() {
            unpeck(m);
            return false;
        }
        let Some(p) = spot else {
            if seek > 0 || !self.scan(h) {
                return false;
            }
            let found = nearest(cell(m), 12, -4..=2, &|p| ripe(h, p));
            let chew = h.between(20, 60) as u16;
            let c = care(m);
            (c.spot, c.seek, c.way, c.chew) = (found, if found.is_some() { 100 } else { 40 }, 0, chew);
            return false;
        };
        if !ripe(h, p) || way >= 200 {
            unpeck(m);
            return false;
        }
        m.act = Act::Follow;
        care(m).way += step;
        let at = p.as_dvec3() + 0.5;
        let far = m.pos.distance_squared(at);
        if !m.on_ground || far > 2.25 {
            if !(m.on_ground && far > 16.0 && fly_to(h, m, foot(p), 1.2)) {
                h.go(m, foot(p), 1.2, true);
            }
            return true;
        }
        h.stop(m);
        h.look_at(m, at - DVec3::Y * 0.4, step);
        if m.peck == 0 {
            m.peck = 60;
        }
        let c = care(m);
        c.chew = c.chew.saturating_sub(step);
        if c.chew > 0 {
            return true;
        }
        if h.float() < 0.05 {
            let stem = if h.int(2) == 0 { "pumpkin_stem" } else { "melon_stem" };
            h.set_block(p, base(stem));
            h.puff("happy", p.as_dvec3() + DVec3::new(0.5, 0.7, 0.5), DVec3::new(0.25, 0.2, 0.25), 7);
            h.cry(at, "block.note_block.chime", 0.5, 1.6);
        } else {
            let id = h.block(p);
            h.set_block(p, set_num(id, "age", num(id, "age") - 1));
        }
        tip_near(h, "farmers_dislikes.msg.first_sparrow_damage", p.as_dvec3(), 64.0);
        h.cry(m.pos, "entity.generic.eat", 0.6, 1.3);
        unpeck(m);
        care(m).seek = 100;
        true
    }

    /// 狐狸找地上的蛋踩。
    pub(super) fn raid_eggs(&mut self, h: &mut Herd, m: &mut Mob, step: u16) -> bool {
        if !h.griefing() {
            return false;
        }
        let egg = |h: &Herd, p: IVec3| is(h.block(p), blocks::EGG);
        let Some(p) = care(m).spot else {
            if (h.tick_count() + m.id as u64) % 40 < step as u64 && self.scan(h) {
                let spot = nearest(cell(m), 8, -3..=3, &|p| egg(h, p));
                let c = care(m);
                (c.spot, c.way) = (spot, 0);
            }
            return false;
        };
        let c = care(m);
        c.way += step;
        if c.way > 200 || !egg(h, p) {
            c.spot = None;
            return false;
        }
        m.act = Act::Follow;
        if m.pos.distance_squared(foot(p)) > 2.25 {
            h.go(m, foot(p), 1.2, true);
        } else {
            h.edit(move |c| blocks::crush(c, p));
            care(m).spot = None;
            h.stop(m);
        }
        true
    }
}

/// 老鼠放下手头的事；箱子盖合上。
fn quit(h: &mut Herd, m: &mut Mob) {
    let c = care(m);
    if let Some(p) = c.spot.take()
        && std::mem::take(&mut c.back)
    {
        h.lid(p, false);
    }
}

/// 老鼠翻完了：一格东西没了，偶尔留下点别的。
fn pilfer(c: &mut BlockCtx, p: IVec3) {
    if !is_store(c.get(p)) {
        return;
    }
    let full: Vec<usize> = c.items(p).iter().enumerate().filter(|(_, s)| s.as_ref().is_some_and(|s| rat_food(s.name()))).map(|(i, _)| i).collect();
    if full.is_empty() {
        return;
    }
    let i = full[c.random(full.len() as i32) as usize];
    // 0.05% 钻石，85% 什么都没有，11% 铁粒，4% 金粒
    let (a, b) = (c.random_float(), c.random_float());
    let (gift, bits, pitch) = if a < 0.0005 {
        (one("diamond"), 8, 1.8)
    } else if b < 0.85 {
        (None, 0, 0.0)
    } else if b < 0.96 {
        (Stack::named("iron_nugget", 1 + c.random(3) as u8), 3, 1.35)
    } else {
        (Stack::named("gold_nugget", 1 + c.random(2) as u8), 5, 1.35)
    };
    // 一整叠都没了
    c.set_item(p, i, gift.clone());
    if gift.is_some() {
        c.puff("happy", p.as_dvec3() + DVec3::new(0.5, 1.1, 0.5), DVec3::new(0.25, 0.15, 0.25), bits);
        c.sound_at(p.as_dvec3() + 0.5, "block.note_block.chime", 0.35, pitch);
    }
    c.inventory_changed(p);
}

fn unpeck(m: &mut Mob) {
    care(m).spot = None;
    m.peck = 0;
}

/// 飞起来：先到半空，再落到那边的地上。from = 要躲开的。
fn take_off(h: &mut Herd, m: &mut Mob, from: Option<DVec3>, range: f64, pace: f32) {
    unpeck(m);
    for _ in 0..6 {
        let a = match from {
            Some(p) => (m.pos.z - p.z).atan2(m.pos.x - p.x) + (h.float() as f64 - 0.5) * 1.6,
            None => h.float() as f64 * std::f64::consts::TAU,
        };
        let d = range * (0.6 + h.float() as f64 * 0.4);
        if fly_to(h, m, m.pos + DVec3::new(a.cos(), 0.0, a.sin()) * d, pace) {
            return;
        }
    }
}

fn fly_to(h: &mut Herd, m: &mut Mob, to: DVec3, pace: f32) -> bool {
    let c = to.with_y(m.pos.y).floor().as_ivec3();
    if !h.view().loaded(c.x >> 4, c.z >> 4) {
        return false;
    }
    let Some(ground) = (-10..=8).rev().map(|k| c + IVec3::Y * k).find(|p| h.stands(m.kind, *p)) else { return false };
    let up = (m.pos.distance(to) * 0.3).clamp(1.5, 4.5);
    let mid = ((m.pos + foot(ground)) * 0.5).with_y(m.pos.y.max(ground.y as f64) + up);
    if !h.clear(m.pos + DVec3::Y * 0.4, mid) || !h.clear(mid, foot(ground) + DVec3::Y * 0.3) {
        return false;
    }
    h.stop(m);
    (m.goal, m.pace) = (Some(mid), pace.clamp(0.9, 2.4));
    care(m).perch = Some(foot(ground) + DVec3::Y * 0.05);
    m.vel.y = m.vel.y.max(0.25);
    m.set(flag::FLY, true);
    true
}

/// 没有要去的地方了：脚下不远就站住，高就往下飞。
fn land(h: &mut Herd, m: &mut Mob) {
    let c = cell(m);
    match (0..12).find(|k| !reg().collision(h.block(c - IVec3::Y * (1 + k))).is_empty()) {
        Some(k) if k > 1 => (m.goal, m.pace) = (Some(foot(c - IVec3::Y * k)), 1.0),
        Some(_) => m.set(flag::FLY, false),
        None => {
            let a = h.float() as f64 * std::f64::consts::TAU;
            (m.goal, m.pace) = (Some(m.pos + DVec3::new(a.cos() * 8.0, -3.0, a.sin() * 8.0)), 1.15);
        }
    }
}

/// 打稻草人：半秒内连打两下才散架（`ArmorStand`），创造模式一下就散、不掉东西。
fn struck(h: &mut Herd, m: &mut Mob, by: u32, cause: Cause) {
    if cause == Cause::Void {
        m.death = 20;
        return;
    }
    let now = h.tick_count();
    let creative = match h.player(by) {
        None => false,
        Some(e) if !e.prey => true,
        Some(_) => {
            let c = care(m);
            if c.struck == 0 || now.saturating_sub(c.struck) > 5 {
                c.struck = now.max(1);
                return h.cry(m.pos, "entity.armor_stand.hit", 0.3, 1.0);
            }
            false
        }
    };
    (m.death, m.health) = (20, 0.0);
    h.cry(m.pos, "entity.armor_stand.break", 1.0, 1.0);
    h.bits("hay_block", m.pos + DVec3::Y * 1.3, 10);
    if !creative {
        h.drop(m.pos + DVec3::Y, "farmers_dislikes:scarecrow", 1);
    }
}

/// 稻草人物品：放在点着的那一面上，脸朝着人。
struct Place;

impl ItemBehaviour for Place {
    fn use_on(&self, c: &mut BlockCtx, u: &mut ItemUse, hit: Hit) -> InteractionResult {
        let empty = |c: &BlockCtx, p: IVec3| reg().collision(c.get(p)).is_empty();
        let p = if empty(c, hit.pos) { hit.pos } else { hit.pos + IVec3::Y };
        if !(0..3).all(|k| empty(c, p + IVec3::Y * k)) {
            return InteractionResult::Fail;
        }
        let (pos, yaw) = (foot(p), u.player().y_rot + 180.0);
        let mut m = Mob::default();
        (m.kind, m.health, m.pos, m.old) = (scarecrow(), 20.0, pos, pos);
        (m.yaw, m.yaw_o, m.head, m.head_o) = (yaw, yaw, yaw, yaw);
        m.set(flag::KEEP, true);
        c.cmd(Cmd::AddMob { mob: MobSnap(std::sync::Arc::new(m)), pos });
        u.consume(1);
        InteractionResult::Success
    }

    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        crate::items::lines(t, &["scarecrow"]);
    }
}

/// 没有脚步声的。
pub const fn voice(volume: f32) -> Voice {
    Voice { step: "", volume, ..Spec::WILD.voice }
}

/// 登记三种和它们的物品：老鼠、麻雀、稻草人。
pub fn register(r: &mut Registrar, all: &mut Vec<BlockId>) -> [EntityKey; 3] {
    let sounds = |ambient, hurt, death| Sounds { ambient, baby_ambient: "", hurt, death };
    let mut kind = |name: &str, size: [f32; 2], [hp, speed]: [f64; 2], sounds: Sounds, category: MobCategory, wild: Wild| {
        let class = EntityClass::animal().should_drop_loot(false).sounds(sounds).wild(wild);
        let key = r.entity_type(name, EntityTypeBuilder::of(class, category).sized(size[0], size[1]));
        r.entity_attributes(key, AttributeSupplier::animal().add(Attribute::MaxHealth, hp).add(Attribute::MovementSpeed, speed));
        key
    };
    let wild = |spec| Wild { spec, ..Wild::DEFAULT };
    let rat = kind(
        "rat",
        [0.55, 0.45],
        [3.0, 0.3],
        sounds("farmers_dislikes:entity.rat.ambient", "farmers_dislikes:entity.rat.hurt", "farmers_dislikes:entity.rat.death"),
        MobCategory::Creature,
        wild(Spec { panic: 1.5, herd: [1, 2], voice: voice(1.0), ..Spec::WILD }),
    );
    let sparrow = kind(
        "sparrow",
        [0.4, 0.55],
        [4.0, 0.28],
        sounds("farmers_dislikes:entity.sparrow.ambient", "farmers_dislikes:entity.sparrow.hurt", "farmers_dislikes:entity.sparrow.death"),
        MobCategory::Creature,
        wild(Spec { stroll: 0.8, panic: 1.4, safe_fall: f32::MAX, herd: [1, 3], voice: voice(1.0), ..Spec::WILD }),
    );
    let crow = Wild { struck: Some(struck), pushable: false, ..wild(Spec { safe_fall: f32::MAX, herd: [1, 1], voice: voice(1.0), ..Spec::WILD }) };
    let crow = kind("scarecrow", [0.8, 2.35], [20.0, 0.0], sounds("", "", ""), MobCategory::Misc, crow);

    all.push(r.item_with("scarecrow", ItemProps::of().stacks_to(16), Place).item);
    for (name, key) in [("rat_spawn_egg", rat), ("sparrow_spawn_egg", sparrow)] {
        let egg = r.spawn_egg_item(name, ItemProps::of(), key);
        r.creative_tab_accept("minecraft:spawn_eggs", egg);
        all.push(egg.item);
    }
    [rat, sparrow, crow]
}
