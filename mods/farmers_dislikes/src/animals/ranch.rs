//! 牛猪羊鸡：饿、拉、找吃的、下蛋、喂养、挤奶、繁殖、多掉少掉。

use super::*;
use crate::{cage, feed};
use modapi::{AIR, Act, Cause, EntityInteract, MobDrops, Prio};

const TRUFFLE: u16 = 36000;
const TRUFFLE_ODDS: f32 = 0.12;

/// 吃哪种槽里的饲料。
fn fodder(k: Kind) -> &'static str {
    match k {
        Kind::Pig => "pig",
        Kind::Chicken => "chicken",
        _ => "hay",
    }
}

fn eatable(id: BlockId, want: &str) -> bool {
    want == "hay" && is(id, "hay_block") || feed::is_trough(id) && reg().is(id, "feed_type", want) && num(id, "level") > 0
}

impl Farm {
    /// 随口叫一声，和引擎自带的动物一样勤。
    pub(super) fn idle_cry(&mut self, h: &mut Herd, env: &Env, m: &Mob, step: u16) {
        if env.flat2(m.pos) < 1024.0 && h.int(1000) < 2 * step as u32 {
            h.ambient(m);
        }
    }

    /// 饿、掉膘、拉、拱松露。只有养熟的成年才算。
    pub(super) fn needs(&mut self, h: &mut Herd, m: &mut Mob, step: u16) {
        let kind = m.kind;
        if !kept(m) {
            if trusted(m) {
                care(m).food = full(kind);
            }
            return;
        }
        let c = care(m);
        c.milk = c.milk.saturating_sub(step);
        c.truffle = c.truffle.saturating_sub(step);
        c.hunger = c.hunger.saturating_sub(step);
        let mut drop = false;
        if c.hunger == 0 {
            c.hunger = cage::HUNGER as u16;
            let was = c.food;
            c.food = c.food.saturating_sub(portion(kind));
            if kind != Kind::Chicken {
                c.body = match c.food {
                    8.. => (c.body + 1).min(3),
                    0..=2 => (c.body - 2).max(-3),
                    3..=4 => (c.body - 1).max(-3),
                    _ => c.body,
                };
            }
            drop = c.food < was;
        }
        let mut starved = false;
        if c.food == 0 {
            c.starve = c.starve.saturating_sub(step);
            starved = c.starve == 0;
        }
        if c.food > 0 || starved {
            c.starve = cage::STARVE as u16;
        }
        if drop {
            dung(h, m);
        }
        if starved {
            h.wound(m, Cause::Starve, 2.0);
        }
        if kind == Kind::Pig && seen(m).truffle == 0 && robust(m) && m.on_ground {
            let soil = ["grass_block", "dirt", "coarse_dirt", "rooted_dirt", "podzol", "mud", "muddy_mangrove_roots"];
            if soil.contains(&reg().block(h.block(cell(m) - IVec3::Y)).name) {
                care(m).truffle = TRUFFLE;
                m.chew = 40;
                let pitch = 0.85 + h.float() * 0.2;
                h.cry(m.pos, "block.rooted_dirt.break", 0.7, pitch);
                if h.float() < TRUFFLE_ODDS {
                    h.drop(m.pos, "farmers_dislikes:truffle", 1);
                    h.puff("composter", m.pos + DVec3::Y * 0.15, DVec3::new(0.35, 0.08, 0.35), 10);
                }
            }
        }
    }

    /// 找东西吃、找窝、啃草。返回 true = 在忙。
    pub(super) fn chores(&mut self, h: &mut Herd, m: &mut Mob, step: u16) -> bool {
        if m.baby() {
            return false;
        }
        let kept = kept(m);
        let kind = m.kind;
        let c = care(m);
        c.seek = c.seek.saturating_sub(step);
        let hungry = kept && c.food < full(kind);
        // 鸡捡种子（野的吃了就认人）、羊捡小麦
        let found = match kind {
            Kind::Chicken if hungry || !kept => self.nibble(h, m, step, &is_seed, (20, 20), 1.0, 1.15),
            Kind::Sheep if hungry => self.nibble(h, m, step, &|n| n == "wheat", (80, 160), 1.5, 1.1),
            _ => Nibble::None,
        };
        match found {
            Nibble::Ate => {
                if kept {
                    nourish(m, portion(kind));
                } else {
                    trust(m);
                }
                m.chew = 40;
                return true;
            }
            Nibble::Busy => return true,
            Nibble::None => {}
        }
        if kept && (hungry || kind == Kind::Sheep && m.has(flag::SHEARED)) {
            if care(m).spot.is_some() {
                if self.dine(h, m, step) {
                    return true;
                }
            } else if care(m).seek == 0 && self.scan(h) {
                let want = fodder(kind);
                let spot = nearest(cell(m), 10, -2..=2, &|p| eatable(h.block(p), want) && beside(h, kind, m.pos, p, false).is_some());
                let c = care(m);
                (c.spot, c.way, c.chew, c.seek) = (spot, 0, 0, if spot.is_some() { 100 } else { 200 });
            }
        } else {
            care(m).spot = None;
        }
        if kind == Kind::Chicken && self.roost(h, m, step) {
            return true;
        }
        // 牛饿了啃草
        if kind == Kind::Cow && kept && m.on_ground {
            let c = care(m);
            if c.food < 5 && c.seek % 100 < step && is(h.block(cell(m) - IVec3::Y), "grass_block") {
                h.stop(m);
                m.eat = 40;
                m.chew = 40;
                return true;
            }
        }
        false
    }

    /// 走到饲料旁边，嚼两秒，吃掉。
    fn dine(&mut self, h: &mut Herd, m: &mut Mob, step: u16) -> bool {
        let want = fodder(m.kind);
        let Some(p) = care(m).spot else { return false };
        let id = h.block(p);
        let bale = is(id, "hay_block");
        let side = beside(h, m.kind, m.pos, p, false).filter(|_| eatable(id, want) && care(m).way < 200);
        let Some(side) = side else {
            care(m).spot = None;
            h.stop(m);
            return false;
        };
        m.act = Act::Follow;
        if m.pos.distance_squared(foot(if bale { side } else { p })) > 2.5 {
            let c = care(m);
            (c.way, c.chew) = (c.way + step, 0);
            h.go(m, foot(side), 1.1, true);
            return true;
        }
        h.stop(m);
        if care(m).chew == 0 {
            care(m).chew = 40;
            m.chew = 40;
        }
        let c = care(m);
        c.chew = c.chew.saturating_sub(step);
        let (left, was) = (c.chew, c.food >= full(m.kind));
        h.look_at(m, p.as_dvec3() + DVec3::new(0.5, 0.3, 0.5) - DVec3::Y * m.height() * 0.85, step);
        if left > 0 {
            return true;
        }
        if bale {
            h.destroy(p);
            nourish(m, FULL);
        } else if let Some((q, id)) = feed::serving(&|q| h.block(q), p, want) {
            h.set_block(q, id);
            nourish(m, portion(m.kind));
        }
        if was && m.kind == Kind::Sheep {
            m.set(flag::SHEARED, false);
        }
        munch(h, m);
        care(m).spot = None;
        true
    }

    /// 快下蛋了：找个干草块当窝。
    fn roost(&mut self, h: &mut Herd, m: &mut Mob, step: u16) -> bool {
        let c = care(m);
        if c.egg == 0 || c.egg > 200 || !m.has(flag::KEEP) {
            care(m).perch = None;
            return false;
        }
        let nest = |h: &Herd, p: IVec3| is(h.block(p - IVec3::Y), "hay_block") && free(h.block(p));
        let mut perch = care(m).perch;
        if !perch.is_some_and(|p| nest(h, p.floor().as_ivec3())) && (h.tick_count() + m.id as u64) % 40 < step as u64 && self.scan(h) {
            perch = nearest(cell(m), 8, -2..=2, &|p| nest(h, p)).map(foot);
            care(m).perch = perch;
        }
        let Some(p) = perch else { return false };
        // 走到干草块正上方那格才停：蛋下在脚下那格，停在边上就悬空、摆不下
        if cell(m) != p.floor().as_ivec3() {
            m.act = Act::Follow;
            h.go(m, p, 1.05, true);
        } else {
            h.stop(m);
        }
        true
    }
}

/// 在脚下拉一坨：地方合适就是方块，不合适掉成物品。
fn dung(h: &mut Herd, m: &Mob) {
    let r = reg();
    let c = cell(m);
    let (id, below) = (h.block(c), h.block(c - IVec3::Y));
    let water = r.state(id).water() && r.state(id).fluid_amount() == 8;
    let soft = id == AIR
        || water
        || !is(id, "farmers_dislikes:dung_block") && (free(id) || r.tag(id, "crops") || r.tag(id, "flowers") || r.tag(id, "saplings"))
        || matches!(r.block(id).name, "cobweb" | "torch" | "wall_torch" | "soul_torch" | "soul_wall_torch" | "redstone_torch" | "redstone_wall_torch");
    if soft && (center_up(below) || is(below, "farmland")) {
        h.set_block(c, r.with_bool(r.with_bool(base("farmers_dislikes:dung_block"), "waterlogged", water), "natural", true));
    } else {
        h.drop(m.pos, "farmers_dislikes:dung_block", 1);
    }
}

/// 羊吃草比原版勤（大的一百刻一回，小的十刻）。
pub fn munch_grass(h: &mut Herd, m: &mut Mob, step: u16) -> bool {
    if m.kind != Kind::Sheep || m.goal.is_some() || m.wet || h.int(if m.baby() { 10 } else { 100 }) >= step as u32 {
        return false;
    }
    let c = cell(m);
    let grass = is(h.block(c), "short_grass") || is(h.block(c - IVec3::Y), "grass_block");
    if grass {
        m.eat = 40;
    }
    grass
}

pub fn grazed(m: &mut Mob) -> bool {
    match m.kind {
        Kind::Cow => nourish(m, 1),
        Kind::Sheep => {
            // 自己吃饱了毛才长得出来
            if !(kept(m) && seen(m).food < FULL) {
                m.set(flag::SHEARED, false);
            }
            nourish(m, 1);
            if m.baby() {
                m.age = (m.age + 400).min(0);
            }
        }
        _ => return false,
    }
    true
}

/// 牛被惹火了：先瞪一秒，再追着顶。返回 true = 在忙这个。
pub fn rage(h: &mut Herd, env: &Env, m: &mut Mob, step: u16) -> bool {
    if m.kind != Kind::Cow || m.target != env.who {
        return false;
    }
    let away = env.pos.distance(m.pos);
    if trusted(m) || m.baby() || !h.can_hit(env) || away > 24.0 || m.grudge == 0 {
        m.target = 0;
        h.stop(m);
        return false;
    }
    (m.act, m.eat) = (Act::Fight, 0);
    h.look_at(m, env.pos, step);
    let c = care(m);
    if c.warn > 0 {
        c.warn = c.warn.saturating_sub(step as u8);
        h.stop(m);
        return true;
    }
    c.roar = c.roar.saturating_sub(step as u8);
    if c.roar == 0 {
        c.roar = 40;
        let pitch = 1.45 + h.float() * 0.2;
        h.cry(m.pos, "entity.cow.ambient", 1.0, pitch);
    }
    if away > m.width() * 2.0 + 0.6 {
        h.go(m, env.pos, (0.34 / m.kind.spec().speed).clamp(0.8, 2.0), true);
        m.set(flag::RUN, true);
    } else {
        h.stop(m);
        if m.cooldown == 0 {
            m.cooldown = 20;
            h.hit_player(m, 5.0, env.who);
        }
    }
    true
}

/// 到时候了：把蛋下在脚下。没地方就过一会再试。
pub fn lay(h: &mut Herd, m: &mut Mob) {
    if m.baby() || !m.has(flag::KEEP) {
        return;
    }
    let next = |h: &mut Herd| 18000 + h.int(18001) as u16;
    if care(m).egg == 0 {
        care(m).egg = next(h);
    }
    let c = care(m);
    c.egg -= 1;
    if c.egg > 0 {
        return;
    }
    c.egg = 20;
    let p = cell(m);
    let Some(new) = blocks::lay(&|q| h.block(q), p) else { return };
    h.set_block(p, new);
    let pitch = 0.95 + h.float() * 0.1;
    h.cry(m.pos, "entity.chicken.egg", 1.0, pitch);
    care(m).egg = next(h);
}

/// 小的一生下来就认人；猪一窝 3～5 只。
pub fn born(h: &mut Herd, m: &mut Mob, mate: usize, child: u32) {
    let Some(i) = h.find(child) else { return };
    if !farm(h.list()[i].kind) {
        return;
    }
    trust(&mut h.list_mut()[i]);
    if h.list()[i].kind != Kind::Pig {
        return;
    }
    let cub = h.list()[i].clone();
    for o in [&mut h.list_mut()[mate], m] {
        let c = care(o);
        c.food = c.food.saturating_sub(4);
    }
    for _ in 1..h.between(3, 5) {
        let d = DVec3::new(h.float() as f64 - 0.5, 0.0, h.float() as f64 - 0.5) * 0.8;
        let mut m = cub.clone();
        m.pos = cub.pos + d;
        h.add(m);
    }
}

/// 玩家对农场动物做的事：喂、挤奶、放桶、剪毛、装笼。None = 不归这里管。
pub fn tend(h: &mut Herd, i: usize, held: &'static str, env: &Env) -> Option<Used> {
    let m = &h.list()[i];
    let (kind, pos, baby, kept) = (m.kind, m.pos, m.baby(), kept(m));
    let likes = kind.spec().food.contains(&held);
    if baby {
        if likes {
            h.list_mut()[i].chew = 40;
        }
        return None;
    }
    if kind == Kind::Chicken && held == cage::CAGE && kept {
        let m = &mut h.list_mut()[i];
        m.death = 20;
        let tag = cage::tag(seen(m).food as u16, m.health);
        if let Some(s) = one(cage::CAGE) {
            h.tell(env.who, Cmd::Give(Stack { tag, ..s }));
        }
        return Some(Used::Spend);
    }
    if kind == Kind::Sheep && held == "shears" && trusted(m) && !m.has(flag::SHEARED) {
        return Some(shear(h, i, env));
    }
    if kind == Kind::Cow
        && let Some(u) = pail::milk(h, i, held, env)
    {
        return Some(u);
    }
    if !likes {
        return None;
    }
    if kept && seen(&h.list()[i]).food >= full(kind) {
        if kind == Kind::Chicken {
            h.tell(env.who, tips::say("farmers_dislikes.msg.chicken_breeding_blocked", &[]));
            return Some(Used::Done);
        }
        h.list_mut()[i].chew = 40;
        return None; // 喂饱了的照常求偶
    }
    let m = &mut h.list_mut()[i];
    m.chew = 40;
    if kept {
        nourish(m, portion(kind));
        h.tell(env.who, tips::first("farmers_dislikes.msg.first_breeding_care"));
    } else {
        trust(m);
        (m.target, m.goal) = (0, None);
        h.tell(env.who, tips::first("farmers_dislikes.msg.first_trusted_animal"));
        h.tell(
            env.who,
            tips::first(match kind {
                Kind::Pig => "farmers_dislikes.msg.first_trusted_pig",
                Kind::Cow => "farmers_dislikes.msg.first_trusted_cow",
                Kind::Sheep => "farmers_dislikes.msg.first_trusted_sheep",
                _ => "farmers_dislikes.msg.first_chicken_cage",
            }),
        );
    }
    let pitch = 0.9 + h.float() * 0.2;
    h.cry(pos, "entity.generic.eat", 0.8, pitch);
    Some(Used::Spend)
}

const DYES: [&str; 16] = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];

/// 剪养熟的羊：膘肥体壮多一份羊毛，消瘦少一份。
fn shear(h: &mut Herd, i: usize, env: &Env) -> Used {
    let n = 1 + h.int(3);
    let m = &mut h.list_mut()[i];
    m.set(flag::SHEARED | flag::KEEP, true);
    let n = if robust(m) { n + 1 } else if thin(m) { (n - 1).max(1) } else { n };
    let (pos, wool) = (m.pos, format!("{}_wool", DYES[m.color as usize & 15]));
    h.cry(pos, "entity.sheep.shear", 1.0, 1.0);
    h.drop(pos + DVec3::Y, &wool, n);
    h.tell(env.who, tips::first("farmers_dislikes.msg.first_sheep_wool"));
    Used::Wear
}

pub fn register(r: &mut Registrar) {
    // 笼子里已经有鸡了：不再装
    r.on::<EntityInteract>(Prio::Normal, |ev, _| {
        if ev.target.kind == Kind::Chicken && ev.actor.held.clone().is_some_and(|s| s.name() == cage::CAGE && s.tag != 0) {
            ev.cancel = true;
        }
    });

    // 玩家宰的：膘肥体壮多给，消瘦少给
    r.on::<MobDrops>(Prio::Normal, |ev, _| {
        if !ev.by_player || !farm(ev.kind) {
            return;
        }
        let m = &ev.mob.0;
        let more: &[(&str, i32)] = match (ev.kind, robust(m), thin(m)) {
            (Kind::Cow, true, _) => &[("beef", 2), ("leather", 1), ("bone", 1)],
            (Kind::Pig, true, _) => &[("porkchop", 2)],
            (Kind::Cow, _, true) => &[("beef", -1), ("leather", -1)],
            (Kind::Pig, _, true) => &[("porkchop", -1)],
            _ => return,
        };
        for &(name, k) in more {
            let cooked = format!("cooked_{name}");
            let at = ev.drops.iter().position(|s| s.name() == name || s.name() == cooked);
            match at {
                // 肉至少留一块
                Some(i) if k < 0 && name != "leather" && ev.drops[i].count <= 1 => {}
                Some(i) => match ev.drops[i].with((ev.drops[i].count as i32 + k).max(0) as u8) {
                    Some(s) => ev.drops[i] = s,
                    None => {
                        ev.drops.remove(i);
                    }
                },
                None if k > 0 => ev.drops.extend(Stack::named(name, k as u8)),
                None => {}
            }
        }
    });
}
