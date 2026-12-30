//! 一个玩家伤到别的玩家：近战、模组的枪和飞行物都走这里（openspec 变更 guns-hit-players）。

use glam::DVec3;
use sim::blocking::Hit;
use sim::level::View;
use sim::hooks::Players;
use sim::level::Level;
use sim::mob::Mobs;
use sim::damage_type::{By, indirect_magic};
use sim::place::Edits;
use sim::player::{GameMode, Player};
use sim::thrown::{Touch, Touched};
use sim::vitals::Cause;

use crate::Someone;

/// 出手的人和他能打到的别人。
pub struct Rivals<'a> {
    /// 出手的人：实体编号、名字。
    pub me: u32,
    pub name: &'a str,
    /// 近身打的话，手里的武器。
    pub weapon: sim::item::Slot,
    pub others: &'a mut [Someone],
}

impl Rivals<'_> {
    /// 打中一下。`from` = 从哪打来的。返回伤到没有。
    #[allow(clippy::too_many_arguments)]
    pub fn hurt(&mut self, id: u32, v: &dyn View, lv: &Level, mobs: &mut Mobs, from: DVec3, damage: f32, knock: f64) -> bool {
        let Some(o) = self.others.iter_mut().find(|o| o.present && o.id == id) else { return false };
        let hit = Hit::new(Cause::PlayerAttack, damage).from(from).with(self.weapon.clone(), &o.player);
        hurt(&mut o.player, id, (self.me, self.name), hit, v, lv, mobs, from, knock)
    }
}

impl Players for Rivals<'_> {
    fn each<'s>(&'s self, f: &mut dyn FnMut(u32, &'s Player)) {
        all(self.others).for_each(|(id, p)| f(id, p));
    }
    fn shoot(&mut self, by: u32, id: u32, edits: &Edits, mobs: &mut Mobs, from: DVec3, damage: f32) -> bool {
        let Some(o) = self.others.iter_mut().find(|o| o.present && o.id == id) else { return false };
        shoot(&mut o.player, id, (by, self.name), edits, mobs, from, damage)
    }
}

/// 一局里所有的人。
pub struct Everyone<'a> {
    /// 正轮到的人在场的话：编号、名字、身子。
    pub me: Option<(u32, &'a str, &'a mut Player)>,
    pub others: &'a mut [Someone],
}

impl Players for Everyone<'_> {
    fn each<'s>(&'s self, f: &mut dyn FnMut(u32, &'s Player)) {
        if let Some((id, _, p)) = self.me.as_ref().filter(|m| target(&*m.2)) {
            f(*id, p);
        }
        all(self.others).for_each(|(id, p)| f(id, p));
    }
    fn shoot(&mut self, by: u32, id: u32, edits: &Edits, mobs: &mut Mobs, from: DVec3, damage: f32) -> bool {
        // 已经走了的没有名字
        let mine = self.me.as_ref().filter(|m| m.0 == by).map(|m| m.1.to_string());
        let name = mine.or_else(|| self.others.iter().find(|o| o.present && o.id == by).map(|o| o.me.name.clone())).unwrap_or_default();
        let body = match &mut self.me {
            Some((me, _, p)) if *me == id => &mut **p,
            _ => match self.others.iter_mut().find(|o| o.present && o.id == id) {
                Some(o) => &mut o.player,
                None => return false,
            },
        };
        shoot(body, id, (by, &name), edits, mobs, from, damage)
    }
}

/// 打得到吗：活着、不旁观。
fn target(p: &Player) -> bool {
    p.alive() && p.mode != GameMode::Spectator
}

/// `others` 里打得到的。
fn all(others: &[Someone]) -> impl Iterator<Item = (u32, &Player)> {
    others.iter().filter(|o| o.present && target(&o.player)).map(|o| (o.id, &o.player))
}

/// 玩家 `by`（编号、名字）打中 `id` 一下。规则 `pvp` 关着、对方创造时伤不到（`ServerPlayer.canHarmPlayer`）。
#[allow(clippy::too_many_arguments)]
fn hurt(p: &mut Player, id: u32, (by, name): (u32, &str), hit: Hit, v: &dyn View, lv: &Level, mobs: &mut Mobs, from: DVec3, knock: f64) -> bool {
    if !lv.game_rules.on(sim::gamerules::Rule::PVP) || !p.hurt_by(v, hit).hit {
        return false;
    }
    crate::tick::knock_back(p, from, knock);
    // 两边的狗各帮各的主人
    if by != id {
        mobs.quarrel(by, id);
        mobs.quarrel(id, by);
    }
    blame(p, name);
    true
}

/// 死了的话，被谁打死的接在冒号后面；名字前面的 @ 表示是玩家，不是生物种类。
pub(crate) fn blame(p: &mut Player, name: &str) {
    if let Some(key) = p.vitals.dead.as_mut().filter(|k| !k.contains(':') && !name.is_empty()) {
        key.push_str(":@");
        key.push_str(name);
    }
}

/// 玩家 `by` 的箭射中了玩家 `id`（也可能是他自己）。
pub(crate) fn arrow(g: &mut crate::Game, w: &impl crate::access::EditWorld, (damage, from): (f32, DVec3), id: u32, dart: &sim::mob::Dart, back: sim::mob::Rebound) {
    let (by, name) = (dart.owner, g.name_of(dart.owner).to_string());
    let p = if id == g.id { Some(&mut g.player) } else { g.others.iter_mut().find(|o| o.present && o.id == id).map(|o| &mut o.player) };
    if let Some(p) = p {
        let burning = p.vitals.fire;
        if dart.on_fire {
            p.ignite(sim::mob::Dart::BURN);
        }
        if hurt(p, id, (by, &name), Hit::new(Cause::PlayerArrow, damage).from(back.at()), &crate::access::Sight(w), &g.lv, &mut g.mobs, from, 0.4) {
            if let Some(e) = back.effect() {
                p.add_effect(e);
            }
            crate::aftermath::shot(g, &crate::access::Sight(w), id, Cause::PlayerArrow, dart);
            g.lv.events.push(g.mobs.arrow_lands(back.at()));
        } else {
            p.vitals.fire = burning;
            // `AbstractArrow.onHitEntity`：没打伤，射的人的狗也去咬
            if by != id {
                g.mobs.quarrel(by, id);
            }
            g.lv.events.extend(g.mobs.arrow_bounces(back));
        }
    }
}

/// 药水、药水云对一个玩家做的事（`sim::Level::touch`）。
pub(crate) fn touch(g: &mut crate::Game, w: &dyn View, t: Touched) {
    let (name, kind) = (g.name_of(t.by).to_string(), g.mobs.get(t.by).map(|m| m.kind));
    let p = if t.who == g.id { g.present.then_some(&mut g.player) } else { g.others.iter_mut().find(|o| o.present && o.id == t.who).map(|o| &mut o.player) };
    let Some(p) = p.filter(|p| p.alive() && p.mode != GameMode::Spectator) else { return };
    let (lv, mobs) = (&g.lv, &mut g.mobs);
    match t.what {
        Touch::Effect(e) => p.add_effect(e),
        Touch::Instant { effect, amplifier, scale } => p.apply_instant_with(effect, amplifier, scale, |p, damage| {
            if sim::mob::is_player(t.by) {
                hurt(p, t.who, (t.by, &name), Hit::new(indirect_magic(By::Player), damage), w, lv, mobs, t.from, 0.4);
            } else if p.hurt_in(w, indirect_magic(kind.map_or(By::Nobody, By::Mob)), damage) {
                crate::tick::knock_back(p, t.from, 0.4);
                if kind.is_some() {
                    mobs.quarrel(t.who, t.by);
                } else if let Some(dead) = &mut p.vitals.dead {
                    // 没有凶手的说是那瓶药水、那朵云（`DamageSource.getLocalizedDeathMessage`）
                    dead.push_str(if t.bottle { ":minecraft:splash_potion" } else { ":minecraft:area_effect_cloud" });
                }
            }
        }),
        Touch::Water => p.extinguish_fire(),
    }
}

/// 中弹：不管刚才有没有挨过打，挨完无敌时间照旧（`HurtingItem.hurtEntity`）。
fn shoot(p: &mut Player, id: u32, by: (u32, &str), edits: &Edits, mobs: &mut Mobs, from: DVec3, damage: f32) -> bool {
    let old = std::mem::take(&mut p.vitals.cooldown);
    let hit = hurt(p, id, by, Hit::new(Cause::PlayerAttack, damage).from(from), edits, &*edits.lv, mobs, from, 0.4);
    p.vitals.cooldown = old;
    hit
}
