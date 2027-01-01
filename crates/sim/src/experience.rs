//! 玩家的经验（openspec 变更 commands-experience），照抄原版 26.3 `Player.giveExperiencePoints`、`giveExperienceLevels`、
//! `getXpNeededForNextLevel`，`ServerPlayer.setExperiencePoints`、`setExperienceLevels`、`transferInventoryXpAndScore`。
//! 改动：没有 `XpSeed`（附魔台不做）。

use crate::player::Player;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Xp {
    pub level: i32,
    /// 这一级的进度，0 到 1。
    pub progress: f32,
    pub total: i32,
    pub score: i32,
    /// 上次放升级声是玩家的第几刻（`lastLevelUpTime`）。
    #[serde(skip)]
    ding: u32,
}

impl Xp {
    /// 从 `level` 级升一级要多少点。
    pub fn needed(&self) -> i32 {
        match self.level {
            l if l >= 30 => 112i32.wrapping_add((l - 30).wrapping_mul(9)),
            l if l >= 15 => 37 + (l - 15) * 5,
            l => 7 + l * 2,
        }
    }

    /// 这一级里有多少点（`ExperienceCommand.Type.POINTS` 的读数）。
    pub fn points(&self) -> i32 {
        (self.progress * self.needed() as f32).floor() as i32
    }

    /// 从没有过经验。
    pub fn is_empty(&self) -> bool {
        (self.level, self.progress, self.total, self.score) == (0, 0.0, 0, 0)
    }

    /// 搬给重生后的新身体：刻数从头数，上次的升级声不算。
    pub fn for_new_body(self) -> Self {
        Self { ding: 0, ..self }
    }
}

/// 给（负数是扣）经验点或者等级。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gain {
    Points(i32),
    Levels(i32),
}

/// 每次给之前问一声给多少，None 是不给（NeoForge `PlayerXpEvent.XpChange`、`LevelChange` 触发的地方）。
pub type Ask<'a> = &'a mut dyn FnMut(&Player, Gain) -> Option<i32>;

impl Player {
    pub fn give_xp(&mut self, n: i32) {
        self.gain(Gain::Points(n));
    }

    pub fn give_xp_levels(&mut self, n: i32) {
        self.gain(Gain::Levels(n));
    }

    /// 不问模组，直接给。
    pub fn gain(&mut self, g: Gain) {
        self.gain_asking(g, &mut |_, (Gain::Points(n) | Gain::Levels(n))| Some(n));
    }

    pub fn gain_asking(&mut self, g: Gain, ask: Ask) {
        match g {
            Gain::Points(_) => self.add_points(g, ask),
            Gain::Levels(_) => self.add_levels(g, ask),
        }
    }

    fn add_points(&mut self, g: Gain, ask: Ask) {
        let Some(n) = ask(self, g) else { return };
        let x = &mut self.xp;
        x.score = x.score.wrapping_add(n);
        x.progress += n as f32 / x.needed() as f32;
        x.total = x.total.wrapping_add(n).max(0);
        while self.xp.progress < 0.0 {
            let left = self.xp.progress * self.xp.needed() as f32;
            let had = self.xp.level > 0;
            self.add_levels(Gain::Levels(-1), ask);
            self.xp.progress = if had { 1.0 + left / self.xp.needed() as f32 } else { 0.0 };
        }
        while self.xp.progress >= 1.0 {
            self.xp.progress = (self.xp.progress - 1.0) * self.xp.needed() as f32;
            self.add_levels(Gain::Levels(1), ask);
            self.xp.progress /= self.xp.needed() as f32;
        }
    }

    fn add_levels(&mut self, g: Gain, ask: Ask) {
        let Some(n) = ask(self, g) else { return };
        let x = &mut self.xp;
        x.level = x.level.saturating_add(n);
        if x.level < 0 {
            (x.level, x.progress, x.total) = (0, 0.0, 0);
        }
        if n > 0 && x.level % 5 == 0 && (x.ding as f32) < self.tick_count as f32 - 100.0 {
            x.ding = self.tick_count;
            let v = if x.level > 30 { 1.0 } else { x.level as f32 / 30.0 };
            self.sound("entity.player.levelup", v * 0.75, 1.0, 0.0);
        }
    }

    /// 设这一级里的点数；够升级的不收，返回 false（`ExperienceCommand.Type.POINTS`）。
    pub fn set_xp(&mut self, n: i32) -> bool {
        let need = self.xp.needed();
        if n >= need {
            return false;
        }
        let need = need as f32;
        self.xp.progress = (n as f32 / need).clamp(0.0, (need - 1.0) / need);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needed_per_level() {
        let at = |level| Xp { level, ..Default::default() }.needed();
        assert_eq!([0, 1, 14, 15, 16, 29, 30, 31].map(at), [7, 9, 35, 37, 42, 107, 112, 121]);
    }
}
