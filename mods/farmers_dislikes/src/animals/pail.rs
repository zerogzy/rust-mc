//! 挤奶，和放在牛肚子下面的奶桶。

use super::*;
use crate::bucket;
use modapi::{AIR, Attribute, AttributeSupplier, Cause, EntityClass, EntityTypeBuilder, MobCategory, Sounds, Spec, Wild};

/// 挤完一轮要等多久、一轮几份。
const MILKING: u16 = 24000;
pub const ROUND: u8 = 3;
const SPILL: f32 = 0.15;

/// 桶里几份奶，踢翻了多少刻（0 = 没翻）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pail {
    pub milk: u8,
    pub spilt: u16,
}

static PAIL: OnceLock<AttachKey<Pail>> = OnceLock::new();

pub fn read(m: &Mob) -> Pail {
    PAIL.get().map(|&k| m.get_data(k)).unwrap_or_default()
}

fn write(m: &mut Mob) -> &mut Pail {
    m.data_of(*PAIL.get().expect("附件在启动时登记"))
}

fn put(h: &mut Herd, pos: DVec3, p: Pail) {
    let id = h.spawn(super::pail(), pos, false, false);
    if let Some(i) = h.find(id) {
        let m = &mut h.list_mut()[i];
        m.set(flag::KEEP, true);
        *write(m) = p;
    }
}

pub fn tick(m: &mut Mob) {
    if read(m).spilt > 0 {
        let p = write(m);
        p.spilt = p.spilt.saturating_add(1);
    }
}

fn under(h: &Herd, cow: &Mob) -> Option<usize> {
    let b = cow.bbox().inflate(DVec3::splat(0.15));
    h.list().iter().position(|p| p.kind == super::pail() && p.alive() && p.bbox().intersects(&b))
}

/// 右键桶：空手潜行拿走，瓶子装奶、倒奶。
pub fn click(h: &mut Herd, i: usize, held: &str, env: &Env) -> Used {
    let m = &mut h.list_mut()[i];
    let (pos, p) = (m.pos, read(m));
    match held {
        "" if env.sneaking => {
            m.death = 20;
            h.cry(pos, "block.lantern.break", 0.5, 1.3);
            Used::Give(bucket::name("milk", p.milk as u32))
        }
        "glass_bottle" if p.milk > 0 => {
            write(m).milk -= 1;
            h.cry(pos, "item.bottle.fill", 0.7, 1.0);
            Used::Trade("farmers_dislikes:milk_bottle")
        }
        "farmers_dislikes:milk_bottle" if p.spilt == 0 && p.milk < 3 => {
            write(m).milk += 1;
            h.cry(pos, "item.bottle.empty", 0.7, 1.0);
            Used::Trade("glass_bottle")
        }
        _ => Used::Pass,
    }
}

/// 对牛：放桶、拿桶、装瓶、挤奶。
pub fn milk(h: &mut Herd, i: usize, held: &'static str, env: &Env) -> Option<Used> {
    let m = &h.list()[i];
    let (pos, below, ground) = (m.pos, under(h, m), m.on_ground);
    let room = matches!(bucket::contents(held), Some(("empty", _) | ("milk", 1 | 2)));
    if env.sneaking && room {
        if below.is_some() || !ground {
            return Some(Used::Done);
        }
        put(h, pos, Pail { milk: bucket::contents(held).map_or(0, |b| b.1 as u8), spilt: 0 });
        h.cry(pos, "block.lantern.place", 0.7, 1.3);
        return Some(Used::Spend);
    }
    if (env.sneaking && held.is_empty() || matches!(held, "glass_bottle" | "farmers_dislikes:milk_bottle"))
        && let Some(k) = below
    {
        match click(h, k, held, env) {
            Used::Pass => {}
            u => return Some(u),
        }
    }
    if !held.is_empty() && held != "bucket" {
        return None;
    }
    // 从这儿往下都算“在挤奶”
    let fair = h.can_hit(env);
    let m = &mut h.list_mut()[i];
    if !kept(m) {
        if fair {
            (m.target, m.grudge) = (env.who, 420);
            m.set(flag::KEEP, true);
            let c = care(m);
            (c.warn, c.roar) = (20, 0);
            h.cry(pos, "entity.cow.hurt", 0.4, 1.0);
            h.tell(env.who, tips::say("farmers_dislikes.msg.cow_milk_wild_warning", &[]));
        }
        return Some(Used::Done);
    }
    let c = seen(m);
    let problem = if c.food < FULL {
        Some("farmers_dislikes.msg.cow_milk_needs_feeding")
    } else if c.milk > 0 {
        Some("farmers_dislikes.msg.cow_milk_cooldown")
    } else if !held.is_empty() {
        Some("farmers_dislikes.msg.cow_milk_place_bucket")
    } else {
        None
    };
    if let Some(key) = problem {
        h.tell(env.who, tips::say(key, &[]));
        return Some(Used::Done);
    }
    // 桶：牛肚子下面的，或者摆在地上正好在牛底下的
    let (b, at) = (m.bbox(), cell(m));
    let inside = |p: &IVec3| {
        let q = p.as_dvec3() + 0.5;
        q.x > b.min.x && q.x < b.max.x && q.z > b.min.z && q.z < b.max.z
    };
    let block = (-1..=1).flat_map(|x| (-1..=1).map(move |z| at + IVec3::new(x, 0, z))).filter(inside).find_map(|p| match bucket::placed(h.block(p)) {
        Some((what, n)) if n == 0 || what == "milk" && n < 3 => Some((p, n as u8)),
        _ => None,
    });
    let pail = below.filter(|&k| {
        let p = read(&h.list()[k]);
        p.spilt == 0 && p.milk < 3
    });
    let have = match (pail, block) {
        (Some(k), _) => {
            let p = write(&mut h.list_mut()[k]);
            p.milk += 1;
            p.milk
        }
        (None, Some((_, n))) if below.is_none() => n + 1,
        _ => {
            h.tell(env.who, tips::say("farmers_dislikes.msg.cow_milk_needs_bucket", &[]));
            return Some(Used::Done);
        }
    };
    let m = &mut h.list_mut()[i];
    let c = care(m);
    c.taken += 1;
    if c.taken >= ROUND {
        (c.taken, c.milk) = (0, MILKING);
    }
    let left = milk_left(m);
    if h.float() < SPILL {
        match (pail, block) {
            (Some(k), _) => *write(&mut h.list_mut()[k]) = Pail { milk: 0, spilt: 1 },
            (_, Some((p, _))) => {
                h.set_block(p, AIR);
                put(h, foot(p), Pail { milk: 0, spilt: 1 });
            }
            _ => {}
        }
        if pos.distance_squared(env.pos) <= 9.0 && env.prey {
            let cow = h.list()[i].clone();
            h.hit_player(&cow, 2.0, env.who);
        }
        let m = &mut h.list_mut()[i];
        let d = (m.pos - env.pos).with_y(0.0).try_normalize().unwrap_or(DVec3::X);
        m.order = Some((m.pos + d * 4.0, 1.25));
        (m.vel.x, m.vel.z) = (d.x * 0.22, d.z * 0.22);
        if m.on_ground {
            (m.vel.y, m.on_ground) = (0.42, false);
        }
        h.cry(pos, "entity.cow.hurt", 0.4, 1.0);
        h.tell(env.who, tips::say("farmers_dislikes.msg.cow_milk_spilled", &[]));
        return Some(Used::Done);
    }
    if pail.is_none()
        && let Some((p, _)) = block
    {
        h.set_block(p, bucket::placed_id("milk", have as u32));
    }
    h.cry(pos, "entity.cow.milk", 0.7, 1.0);
    let done = if left == 0 {
        tips::say("farmers_dislikes.msg.cow_milk_round_finished", &[])
    } else {
        tips::say("farmers_dislikes.msg.cow_milk_serving", &[&have.to_string(), "3", &left.to_string()])
    };
    h.tell(env.who, done);
    Some(Used::Done)
}

/// 打掉桶：连奶一起掉出来。
fn struck(h: &mut Herd, m: &mut Mob, _: u32, cause: Cause) {
    m.death = 20;
    if cause != Cause::Void {
        h.drop(m.pos + DVec3::Y * 0.1, bucket::name("milk", read(m).milk as u32), 1);
    }
}

pub fn register(r: &mut Registrar) {
    let ty = AttachmentType::builder(Pail::default).serialize().sync(
        |p, out| {
            out.push(p.milk);
            out.extend(p.spilt.to_le_bytes());
        },
        |b| match b {
            &[milk, a, z] => Some(Pail { milk, spilt: u16::from_le_bytes([a, z]) }),
            _ => None,
        },
    );
    let _ = PAIL.set(r.attachment("pail", ty.build()));
}

pub fn entity(r: &mut Registrar) -> EntityKey {
    let wild = Wild { spec: Spec { safe_fall: f32::MAX, herd: [1, 1], voice: super::pest::voice(0.0), ..Spec::WILD }, struck: Some(struck), pushable: false, ..Wild::DEFAULT };
    let class = EntityClass::animal().should_drop_loot(false).sounds(Sounds { ambient: "", baby_ambient: "", hurt: "", death: "" }).wild(wild);
    let key = r.entity_type("milk_pail", EntityTypeBuilder::of(class, MobCategory::Misc).sized(0.5, 0.5));
    r.entity_attributes(key, AttributeSupplier::animal().add(Attribute::MaxHealth, 1.0).add(Attribute::MovementSpeed, 0.0));
    key
}
