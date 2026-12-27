//! 牧羊：牧羊杖收拢羊群，牧羊犬赶羊、护羊。

use super::*;
use modapi::{Act, BlockCtx, HoverText, InteractionResult, ItemBehaviour, ItemProps, ItemUse, Text};

/// 羊往哪躲：背着 from，又往羊群中间靠。
fn steer(p: DVec3, from: DVec3, center: DVec3) -> Option<(DVec3, f32)> {
    let unit = |v: DVec3| v.with_y(0.0).normalize_or_zero();
    let d = unit(unit(p - from) * 0.85 + unit(center - p) * 0.65);
    (d != DVec3::ZERO).then(|| (p + d * 4.0, 1.3))
}

fn within(a: DVec3, b: DVec3, flat: f64, up: f64) -> bool {
    let d = (a - b).abs();
    d.x < flat && d.y < up && d.z < flat
}

fn flat(a: DVec3, b: DVec3) -> f64 {
    (a - b).with_y(0.0).length()
}

fn wolf() -> Text {
    Text::translatable("entity.minecraft.wolf", &[])
}

/// 右键牧羊杖：附近自己的狗开始 / 停止牧羊。
pub fn whistle(h: &mut Herd, env: &Env) {
    let near = |m: &Mob| m.alive() && within(m.pos, env.pos, 32.5, 13.0);
    let dogs: Vec<usize> = (0..h.list().len()).filter(|&i| h.list()[i].kind == Kind::Wolf && h.owned_by(&h.list()[i], env.who) && near(&h.list()[i])).collect();
    if dogs.is_empty() {
        return h.tell(env.who, tips::say("farmers_dislikes.msg.herding_no_dogs", &[]));
    }
    let busy = dogs.iter().any(|&i| seen(&h.list()[i]).herding);
    if !busy && !h.list().iter().any(|m| m.kind == Kind::Sheep && near(m)) {
        return h.tell(env.who, tips::say("farmers_dislikes.msg.herding_no_sheep", &[]));
    }
    for &i in &dogs {
        let m = &mut h.list_mut()[i];
        let c = care(m);
        (c.herding, c.way, c.chew, c.seek, c.back) = (!busy, 0, 0, 0, false);
        if busy {
            (m.goal, m.act) = (None, Act::Idle);
        } else {
            m.set(flag::SIT, false);
        }
    }
    let key = if busy { "farmers_dislikes.msg.herding_nearby_off" } else { "farmers_dislikes.msg.herding_nearby_on" };
    h.tell(env.who, tips::say(key, &[&dogs.len().to_string()]));
    h.cry(env.pos, "block.note_block.flute", 0.9, if busy { 0.8 } else { 1.2 });
}

/// 拿着牧羊杖：身边的羊群收拢。
pub fn tighten(h: &mut Herd, env: &Env) {
    let flock: Vec<usize> = (0..h.list().len()).filter(|&i| h.list()[i].kind == Kind::Sheep && h.list()[i].alive() && within(h.list()[i].pos, env.pos, 16.5, 8.5)).collect();
    if flock.len() < 2 {
        return;
    }
    let n = flock.len() as f64;
    let center = flock.iter().map(|&i| h.list()[i].pos).sum::<DVec3>() / n;
    let radius = 1.5 + n.sqrt() * 0.35;
    for &i in &flock {
        let m = &mut h.list_mut()[i];
        if m.pos.distance_squared(env.pos) <= 20.25 {
            m.order = steer(m.pos, env.pos, center);
        } else if flat(m.pos, center) > radius {
            let a = (m.id as usize % flock.len()) as f64 * std::f64::consts::TAU / n;
            m.order = Some((center + DVec3::new(a.cos(), 0.0, a.sin()) * radius * 0.6, 1.15));
        }
    }
}

/// 牧羊犬：绕到最外面那只羊的外侧，把它往中间赶。
pub fn shepherd(h: &mut Herd, env: &Env, m: &mut Mob, step: u16) -> bool {
    if !seen(m).herding || !h.owned_by(m, env.who) || m.target != 0 || !env.seen {
        return false;
    }
    m.act = Act::Follow;
    let astray = flat(m.pos, env.pos) > 48.0;
    let c = care(m);
    c.way = c.way.saturating_add(step);
    c.back |= c.way >= 1200 || astray;
    if c.back {
        if env.pos.distance(m.pos) <= 3.0 {
            care(m).herding = false;
            h.stop(m);
            h.tell(env.who, tips::say_with("farmers_dislikes.msg.herding_returned", vec![wolf()]));
        } else {
            h.go(m, env.pos, 1.25, true);
        }
        return true;
    }
    let sheep = |o: &&Mob| o.kind == Kind::Sheep && o.alive() && within(o.pos, env.pos, 30.5, 8.5);
    let flock: Vec<(u32, DVec3)> = h.list().iter().filter(sheep).map(|o| (o.id, o.pos)).collect();
    if flock.len() < 2 {
        let c = care(m);
        c.seek += step;
        c.back = c.seek >= 80;
        return true;
    }
    care(m).seek = 0;
    let n = flock.len() as f64;
    let center = flock.iter().map(|f| f.1).sum::<DVec3>() / n;
    let far = flock.iter().map(|f| f.1).max_by(|a, b| flat(*a, center).total_cmp(&flat(*b, center))).unwrap_or(center);
    if flat(far, center) <= 1.8 + n.sqrt() * 0.7 {
        h.stop(m);
        let c = care(m);
        c.chew += step;
        c.back = c.chew >= 60;
        return true;
    }
    care(m).chew = 0;
    let out = (far - center).with_y(0.0).normalize_or_zero();
    if flat(m.pos, far + out * 3.5) > 1.5 {
        h.go(m, far + out * 3.5, 1.25, true);
    } else {
        h.go(m, far + out * 1.1, 1.05, true);
    }
    m.set(flag::RUN, true);
    let way = seen(m).way;
    if way % 4 < step {
        for &(id, p) in &flock {
            if p.distance_squared(m.pos) <= 20.25
                && let Some(i) = h.find(id)
            {
                h.list_mut()[i].order = steer(p, m.pos, center);
            }
        }
        if way % 40 < step && h.int(3) == 0 {
            h.cry(m.pos, "entity.wolf.ambient", 0.4, 1.0);
        }
    }
    true
}

/// 羊挨打了：附近在牧羊的狗都扑上去。
pub fn rally(h: &mut Herd, victim: DVec3, foe: u32) {
    for d in h.list_mut() {
        if d.id != foe && d.kind == Kind::Wolf && d.alive() && within(d.pos, victim, 32.5, 13.0) && seen(d).herding {
            (d.target, d.grudge) = (foe, 400);
        }
    }
}

/// 咬了羊的记下来；牧羊犬咬死记着的，算击退了一只。
pub fn bit(h: &mut Herd, m: &mut Mob, i: usize) {
    let o = &h.list()[i];
    let (kind, beaten) = (o.kind, !o.alive() && seen(o).menace > 0);
    if kind == Kind::Sheep {
        care(m).menace = 2400;
    }
    if beaten && m.kind == Kind::Wolf && seen(m).herding {
        m.health = (m.health + 4.0).min(m.max_hp());
        let foe = if kind == Kind::Fox { "entity.minecraft.fox" } else { "entity.minecraft.wolf" };
        let owner: Vec<u32> = h.players().iter().map(|e| e.who).filter(|&w| h.owned_by(m, w)).collect();
        for who in owner {
            h.tell(who, tips::say_with("farmers_dislikes.msg.herding_defeated_predator", vec![wolf(), Text::translatable(foe, &[])]));
        }
    }
}

/// 牧羊杖。
struct Staff;

impl ItemBehaviour for Staff {
    fn use_item(&self, c: &mut BlockCtx, u: &mut ItemUse) -> InteractionResult {
        let Some(&k) = WHISTLES.get() else { return InteractionResult::Pass };
        let (now, pos) = (c.game_time(), u.player().pos);
        let list = c.level_data(k);
        list.retain(|w| now < w.0 + 20);
        // 按住不放不来回切
        if list.iter().any(|w| DVec3::from_array(w.1).distance_squared(pos) < 64.0) {
            return InteractionResult::Consume;
        }
        list.push((now, pos.to_array()));
        InteractionResult::Success
    }

    fn append_hover_text(&self, _: &Stack, t: &mut HoverText) {
        crate::items::lines(t, &["shepherd_staff.held", "shepherd_staff.use", "shepherd_staff.guard"]);
    }
}

pub fn register(r: &mut Registrar, all: &mut Vec<BlockId>) {
    all.push(r.item_with("shepherd_staff", ItemProps::of().durability(256), Staff).item);
}
