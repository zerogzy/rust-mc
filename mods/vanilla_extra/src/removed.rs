//! 带着它的被杀时起作用的效果（openspec 变更 vanilla-extra-thrown-potions）。
//!
//! 照抄原版 26.3 net/minecraft/world/effect/{WeavingMobEffect,OozingMobEffect,WindChargedMobEffect}.java
//! 改动：附近的史莱姆照上一刻的名单数，加上这一刻要放出来的。

use modapi::dir::{DOWN, UP, vec};
use modapi::{BlockCtx, Cmd, DVec3, IVec3, Identifier, Mob, MobEffect, MobSnap, Removed, Rule, Support, kind_of, reg};
use std::sync::Arc;

pub struct Weaving;

impl MobEffect for Weaving {
    /// `WebBlock.entityInside`
    fn cobweb_speed(&self) -> Option<DVec3> {
        Some(DVec3::new(0.5, 0.25, 0.5))
    }

    fn on_mob_removed(&self, c: &mut BlockCtx, mob: &Removed, _: u8) {
        if !mob.player && !c.edits().lv.game_rules.on(Rule::MOB_GRIEFING) {
            return;
        }
        let Some(web) = reg().default_of("cobweb") else { return };
        let count = 2 + c.random(2) as usize;
        let mut list: Vec<IVec3> = Vec::new();
        // `BlockPos.randomInCube(random, 15, pos, 1)`
        for _ in 0..15 {
            let p = mob.pos.floor().as_ivec3() + IVec3::new(c.random(3), c.random(3), c.random(3)) - 1;
            if !list.contains(&p) && c.can_be_replaced(p) && c.view().is_face_sturdy(p + vec(DOWN), UP, Support::Full) {
                list.push(p);
                if list.len() >= count {
                    break;
                }
            }
        }
        for p in list {
            c.set(p, web);
            c.edits().lv.level_event(3018, p, 0);
        }
    }
}

pub struct Oozing;

impl MobEffect for Oozing {
    fn on_mob_removed(&self, c: &mut BlockCtx, mob: &Removed, _: u8) {
        let Some(kind) = Identifier::of("minecraft", "slime").ok().and_then(kind_of) else { return };
        let lv = &c.edits().lv;
        let most = lv.game_rules.get(Rule::MAX_ENTITY_CRAMMING);
        let area = mob.bbox.inflate(DVec3::splat(2.0));
        let near = lv.mobs_in(kind, &area, mob.id) as i32;
        let count = if most < 1 { 2 } else { (most - near).clamp(0, 2) };
        for _ in 0..count {
            let pos = mob.pos + DVec3::Y * 0.5;
            let mut m = Mob::create(kind);
            crate::slime::set_size(&mut m, 2);
            m.snap_to(pos, c.random_float() * 360.0);
            c.cmd(Cmd::AddMob { mob: MobSnap(Arc::new(m)), pos });
        }
    }
}

pub struct WindCharged;

impl MobEffect for WindCharged {
    fn on_mob_removed(&self, c: &mut BlockCtx, mob: &Removed, _: u8) {
        let power = 3.0 + c.random_float() * 2.0;
        let middle = mob.pos + DVec3::Y * ((mob.bbox.max.y - mob.bbox.min.y) / 2.0);
        c.edits().wind_burst(middle, power, mob.id, "entity.breeze.wind_burst");
    }
}
