//! 队伍对生物的作用（openspec 变更 commands-scoreboard design.md D3）：碰撞照 `EntitySelector.pushableBy`，
//! 不打自己人照 `TargetingConditions.test` 里的 `isAlliedTo`。队伍本身在 `commands::scoreboard`，变了以后整张表换掉。

use super::Mobs;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// `Team.CollisionRule`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CollisionRule {
    #[default]
    Always,
    Never,
    PushOtherTeams,
    PushOwnTeam,
}

impl CollisionRule {
    /// 命令和语言键里的名字。
    pub fn name(self) -> &'static str {
        match self {
            CollisionRule::Always => "always",
            CollisionRule::Never => "never",
            CollisionRule::PushOtherTeams => "pushOtherTeams",
            CollisionRule::PushOwnTeam => "pushOwnTeam",
        }
    }
}

/// 生物编号（玩家是 [`super::PLAYER`]）→ (第几个队伍, 碰撞规则)。不在队里的没有。
#[derive(Clone, Debug, Default)]
pub(super) struct Teams(HashMap<u32, (u32, CollisionRule)>);

impl Teams {
    /// 两个是不是同一个队的。
    pub fn allied(&self, a: u32, b: u32) -> bool {
        !self.0.is_empty() && self.0.get(&a).is_some_and(|x| self.0.get(&b).is_some_and(|y| x.0 == y.0))
    }

    /// 两个碰到了推不推开。
    pub fn pushes(&self, a: u32, b: u32) -> bool {
        use CollisionRule::*;
        if self.0.is_empty() {
            return true;
        }
        let rule = |id| self.0.get(&id).map_or(Always, |t| t.1);
        let (x, y) = (rule(a), rule(b));
        if x == Never || y == Never {
            return false;
        }
        if self.allied(a, b) { x != PushOwnTeam && y != PushOwnTeam } else { x != PushOtherTeams && y != PushOtherTeams }
    }
}

impl Mobs {
    /// 换掉整张表。
    pub fn set_teams(&mut self, teams: impl IntoIterator<Item = (u32, (u32, CollisionRule))>) {
        self.teams = Teams(teams.into_iter().collect());
    }
}
