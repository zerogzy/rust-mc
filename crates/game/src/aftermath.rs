//! 附魔打中以后的事落在玩家身上（openspec 变更 enchantment-effects design.md D4）：着火、药水效果、荆棘的伤害、装备掉耐久。
//! 算哪些事在 sim/src/enchantment_helper.rs，落在生物身上的是 `Mobs::suffer`。

use crate::inventory::Inventory;
use sim::damage_type::By;
use sim::enchantment::{Being, Target};
use sim::enchantment_helper::{After, Held, Owner, Source, post_attack};
use sim::gamerules::Rule;
use sim::level::{Event, Level, View};
use sim::mob::{Mob, Mobs, monster::EquipmentSlot};
use sim::player::{GameMode, Player};
use sim::particle::ParticleCmd;
use sim::vitals::Cause;
use world::Identifier;

pub(crate) fn owner(id: u32, p: &Player) -> Owner {
    Owner { by: By::Player, id, pos: p.pos }
}

fn mob_owner(m: &Mob) -> Owner {
    Owner { by: By::Mob(m.kind), id: m.id, pos: m.pos }
}

/// 玩家往前是哪边（击退、横扫照他的朝向推）。
pub(crate) fn ahead(p: &Player) -> glam::DVec3 {
    let a = (p.y_rot as f64).to_radians();
    glam::DVec3::new(-a.sin(), 0.0, a.cos())
}

/// 附魔多加了伤害时冒的粒子（`Player.magicCrit`）。原版跟着实体放 3 刻，这里一次放完。
pub(crate) fn magic_crit(at: &sim::Aabb) -> Event {
    let (size, particle) = (at.max - at.min, Identifier::parse("minecraft:enchanted_hit").expect("写死的名字"));
    Event::Particles(ParticleCmd { particle, color: None, scale: 1.0, thing: None, pos: at.min + size * 0.5, count: 24, dist: size / 6.0, speed: 0.5 })
}

/// 一件事落在 `p` 身上。
pub(crate) fn suffer(p: &mut Player, inv: &mut Inventory, v: &dyn View, after: &After, owner: &Owner) {
    match *after {
        After::Ignite(ticks) => p.ignite(ticks),
        After::Give(e) => p.add_effect(e),
        After::Hurt { damage, ty } => {
            let (cause, from) = owner.cause(ty);
            // 受伤冷却里补差额的不推（`hurtServer` 的 `tookFullDamage`）
            let full = p.vitals.cooldown <= 10 || cause.bypasses_cooldown();
            if p.hurt_in(v, cause, damage)
                && let Some(from) = from.filter(|_| full)
            {
                crate::tick::knock_back(p, from, 0.4);
            }
        }
        // hurtAndBreak：创造的不掉
        After::Wear(..) if p.mode == GameMode::Creative => {}
        After::Wear(slot, n) => {
            let slot = match slot {
                EquipmentSlot::MainHand => inv.hand(false),
                EquipmentSlot::OffHand => inv.hand(true),
                s => &mut inv.armor[s as usize - EquipmentSlot::Feet as usize],
            };
            if let Some(s) = slot.filter(|s| s.durability() > 0) {
                *slot = p.wear(s, n);
                if slot.is_none() {
                    p.sound("entity.item.break", 1.0, 1.0, 0.0);
                }
            }
        }
    }
}

/// 玩家 `me` 打伤了第 `id` 只生物以后。`worn`、`this` 是它挨打时的样子，`weapon` 只有在主手起作用的。
#[allow(clippy::too_many_arguments)]
pub(crate) fn struck_mob(me: u32, p: &mut Player, inv: &mut Inventory, v: &dyn View, mobs: &mut Mobs, id: u32, worn: &[Held], weapon: &[Held]) {
    let Some(m) = mobs.get(id).filter(|_| !worn.is_empty() || !weapon.is_empty()) else { return };
    let (this, src) = (Being::mob(m), Source::melee(Cause::PlayerAttack, Being::player(p)));
    let (theirs, mine) = (mob_owner(m), owner(me, p));
    for f in post_attack(worn, weapon, this, &src, &mut || p.vitals.rand()) {
        let by = if f.owner == Target::Victim { &theirs } else { &mine };
        if lands_on_victim(&f) { mobs.suffer(v, id, &f.after, by) } else { suffer(p, inv, v, &f.after, by) }
    }
}

/// 掉耐久落在附魔的主人那边，别的落在 `who` 那边。
pub(crate) fn lands_on_victim(f: &sim::enchantment_helper::Follow) -> bool {
    (if matches!(f.after, After::Wear(..)) { f.owner } else { f.who }) == Target::Victim
}

/// 挨打的玩家身上起作用的附魔。打死了的东西已经掉了（`ServerPlayer.die`），除非不掉落。
pub(crate) fn worn(p: &Player, lv: &Level) -> Vec<Held> {
    if p.alive() || lv.game_rules.on(Rule::KEEP_INVENTORY) { p.vitals.worn.list.clone() } else { Vec::new() }
}

/// 玩家 `p` 被 `mob` 那只近身打伤了以后。
pub(crate) fn bitten(me: u32, lv: &Level, p: &mut Player, inv: &mut Inventory, v: &dyn View, mobs: &mut Mobs, mob: u32) {
    let Some(m) = mobs.get(mob) else { return };
    let weapon = mobs.weapon(m, true);
    let worn = worn(p, lv);
    if worn.is_empty() && weapon.is_empty() {
        return;
    }
    let (src, theirs, mine) = (Source::melee(Cause::Mob(m.kind), Being::mob(m)), mob_owner(m), owner(me, p));
    let this = Being::player(p);
    for f in post_attack(&worn, &weapon, this, &src, &mut || p.vitals.rand()) {
        let by = if f.owner == Target::Victim { &mine } else { &theirs };
        if lands_on_victim(&f) { suffer(p, inv, v, &f.after, by) } else { mobs.suffer(v, mob, &f.after, by) }
    }
}
