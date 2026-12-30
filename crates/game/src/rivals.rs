//! 一个玩家伤到别的玩家：近战、模组的枪和飞行物都走这里（openspec 变更 guns-hit-players）。

use glam::DVec3;
use sim::level::View;
use sim::hooks::Players;
use sim::level::Level;
use sim::mob::Mobs;
use sim::place::Edits;
use sim::player::{GameMode, Player};
use sim::vitals::Cause;

use crate::Someone;

/// 出手的人和他能打到的别人。
pub struct Rivals<'a> {
    /// 出手的人：实体编号、名字。
    pub me: u32,
    pub name: &'a str,
    pub others: &'a mut [Someone],
}

impl Rivals<'_> {
    /// 打中一下。`from` = 从哪打来的。返回伤到没有。
    #[allow(clippy::too_many_arguments)]
    pub fn hurt(&mut self, id: u32, v: &dyn View, lv: &Level, mobs: &mut Mobs, from: DVec3, damage: f32, knock: f64) -> bool {
        let Some(o) = self.others.iter_mut().find(|o| o.present && o.id == id) else { return false };
        hurt(&mut o.player, id, (self.me, self.name), Cause::PlayerAttack, v, lv, mobs, from, damage, knock)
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
fn hurt(p: &mut Player, id: u32, (by, name): (u32, &str), cause: Cause, v: &dyn View, lv: &Level, mobs: &mut Mobs, from: DVec3, damage: f32, knock: f64) -> bool {
    if !lv.game_rules.on(sim::gamerules::Rule::PVP) || !p.hurt_in(v, cause, damage) {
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
pub(crate) fn arrow(g: &mut crate::Game, w: &impl crate::access::EditWorld, (damage, from): (f32, DVec3), id: u32, dart: &sim::mob::Dart) {
    let (by, name) = (dart.owner, name_of(g, dart.owner));
    let p = if id == g.id { Some(&mut g.player) } else { g.others.iter_mut().find(|o| o.present && o.id == id).map(|o| &mut o.player) };
    if let Some(p) = p {
        let burning = p.vitals.fire;
        if dart.on_fire {
            p.ignite(sim::mob::Dart::BURN);
        }
        if hurt(p, id, (by, &name), Cause::PlayerArrow, &crate::access::Sight(w), &g.lv, &mut g.mobs, from, damage, 0.4) {
            crate::aftermath::shot(g, &crate::access::Sight(w), id, Cause::PlayerArrow, dart);
        } else {
            p.vitals.fire = burning;
        }
    }
}

/// 玩家的名字；已经走了的是空的。
pub(crate) fn name_of(g: &crate::Game, id: u32) -> String {
    if id == g.id { g.cmd.me.name.clone() } else { g.others.iter().find(|o| o.present && o.id == id).map(|o| o.me.name.clone()).unwrap_or_default() }
}

/// 中弹：不管刚才有没有挨过打，挨完无敌时间照旧（`HurtingItem.hurtEntity`）。
fn shoot(p: &mut Player, id: u32, by: (u32, &str), edits: &Edits, mobs: &mut Mobs, from: DVec3, damage: f32) -> bool {
    let old = std::mem::take(&mut p.vitals.cooldown);
    let hit = hurt(p, id, by, Cause::PlayerAttack, edits, &*edits.lv, mobs, from, damage, 0.4);
    p.vitals.cooldown = old;
    hit
}
