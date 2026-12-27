//! 一个玩家伤到别的玩家：近战、枪、飞行物都走这里（openspec 变更 guns-hit-players）。

use glam::DVec3;
use sim::level::Level;
use sim::mob::Mobs;
use sim::player::{GameMode, Player};
use sim::vitals::Cause;

use crate::Someone;
use crate::access::{EditWorld, Sight};

/// 出手的人和他能打到的别人。
pub struct Rivals<'a> {
    /// 出手的人：实体编号、名字。
    pub me: u32,
    pub name: &'a str,
    pub others: &'a mut [Someone],
}

impl Rivals<'_> {
    /// 在场、活着、不旁观的。
    pub fn all(&self) -> impl Iterator<Item = (u32, &Player)> {
        all(self.others)
    }

    pub fn get(&self, id: u32) -> Option<&Player> {
        self.all().find(|p| p.0 == id).map(|p| p.1)
    }

    /// 打中一下。`from` = 从哪打来的。返回伤到没有：规则 `pvp` 关着、对方创造时伤不到（`ServerPlayer.canHarmPlayer`）。
    #[allow(clippy::too_many_arguments)]
    pub fn hurt(&mut self, id: u32, w: &impl EditWorld, lv: &Level, mobs: &mut Mobs, from: DVec3, damage: f32, knock: f64) -> bool {
        let Some(o) = self.others.iter_mut().find(|o| o.present && o.id == id) else { return false };
        let v = &mut o.player;
        if !lv.game_rules.on(sim::gamerules::Rule::PVP) || !v.hurt_in(&Sight(w), Cause::PlayerAttack, damage) {
            return false;
        }
        crate::tick::knock_back(v, from, knock);
        // 两边的狗各帮各的主人
        mobs.quarrel(self.me, id);
        mobs.quarrel(id, self.me);
        // 被谁打死的接在冒号后面；名字前面的 @ 表示是玩家，不是生物种类
        if let Some(key) = v.vitals.dead.as_mut().filter(|k| !k.contains(':')) {
            key.push_str(":@");
            key.push_str(self.name);
        }
        true
    }

    /// 中弹：不管刚才有没有挨过打，挨完无敌时间照旧（`HurtingItem.hurtEntity`）。
    pub fn shoot(&mut self, id: u32, w: &impl EditWorld, lv: &Level, mobs: &mut Mobs, from: DVec3, damage: f32) -> bool {
        let Some(k) = self.others.iter().position(|o| o.present && o.id == id) else { return false };
        let old = std::mem::take(&mut self.others[k].player.vitals.cooldown);
        let hit = self.hurt(id, w, lv, mobs, from, damage, 0.4);
        self.others[k].player.vitals.cooldown = old;
        hit
    }
}

/// `others` 里打得到的：在场、活着、不旁观的。
pub fn all(others: &[Someone]) -> impl Iterator<Item = (u32, &Player)> {
    others.iter().filter(|o| o.present && o.player.alive() && o.player.mode != GameMode::Spectator).map(|o| (o.id, &o.player))
}
