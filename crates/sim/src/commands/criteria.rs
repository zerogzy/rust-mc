//! 自己会变的记分准则（openspec 变更 commands-scoreboard design.md D4），照原版 26.3 `ServerPlayer.doTick`、`die`、
//! `awardKillScore`。改动：统计类准则没有。

use super::entity::{self, EntityId};
use super::{Commands, Host};

/// 上一次写进记分板的值；读档、刚进世界时都是没有。
#[derive(Default)]
pub(super) struct Seen {
    /// 血加伤害吸收。
    health: Option<f32>,
    /// 饥饿、氧气、护甲、经验、等级。
    rest: [Option<i32>; 5],
    dead: bool,
    /// 刚读过档，还没过一刻。
    loaded: bool,
}

impl Seen {
    pub fn loaded() -> Self {
        Self { loaded: true, ..Self::default() }
    }
}

const REST: [&str; 5] = ["food", "air", "armor", "xp", "level"];

impl Commands {
    /// 每刻一次：玩家的值变了才写；死亡、击杀的次数加上。
    pub(super) fn track(&mut self, host: &mut dyn Host) {
        let me = self.me.clone();
        let who = if self.who == 0 { crate::mob::PLAYER } else { self.who };
        let mut slain = Vec::new();
        host.with_mobs(&mut |mobs, _| {
            mobs.slain.retain(|s| {
                if s.0 == who {
                    slain.push(s.1);
                }
                s.0 != who
            })
        });
        let xp = [host.player().xp.total, host.player().xp.level];
        let v = &host.player().vitals;
        let (health, dead) = (v.health + v.absorption, v.dead.is_some());
        let rest = [v.food, v.air, v.guard_now().armor.floor() as i32, xp[0], xp[1]];
        if std::mem::replace(&mut self.seen.health, Some(health)) != Some(health) {
            self.score_all(host, "health", &me.name, |_| health.ceil() as i32);
        }
        for (i, name) in REST.into_iter().enumerate() {
            if self.seen.rest[i].replace(rest[i]) != Some(rest[i]) {
                self.score_all(host, name, &me.name, |_| rest[i]);
            }
        }
        // 躺着存的档读回来，不再算一次
        if dead && !self.seen.dead && !std::mem::take(&mut self.seen.loaded) {
            self.score_all(host, "deathCount", &me.name, |v| v.wrapping_add(1));
        }
        (self.seen.dead, self.seen.loaded) = (dead, false);
        for id in slain {
            self.killed(host, EntityId::Mob(id));
        }
    }

    /// 玩家打死了 `victim`（`ServerPlayer.awardKillScore`；单人时不会是玩家，`playerKillCount` 不动）。
    fn killed(&mut self, host: &mut dyn Host, victim: EntityId) {
        let me = self.me.clone();
        let one = |v: i32| v.wrapping_add(1);
        self.score_all(host, "totalKillCount", &me.name, one);
        let color = |t: Option<(&String, &super::team::Team)>| t.and_then(|t| t.1.color.clone());
        if let Some(c) = color(self.team_of(victim)) {
            self.score_all(host, &format!("teamkill.{c}"), &me.name, one);
        }
        if let Some(c) = color(self.team_of(EntityId::Player)) {
            let criteria = format!("killedByTeam.{c}");
            if self.scoreboard.objectives().any(|o| o.1.criteria == criteria) {
                let name = self.scoreboard_name(host, victim);
                self.score_all(host, &criteria,&name, one);
            }
        }
    }

    /// `Scoreboard.forAllObjectives`：这种准则的记分项都改。
    fn score_all(&mut self, host: &dyn Host, criteria: &str, holder: &str, f: impl Fn(i32) -> i32) {
        let names: Vec<String> = self.scoreboard.objectives().filter(|o| o.1.criteria == criteria).map(|o| o.0.clone()).collect();
        for o in names {
            let v = f(self.scoreboard.get_or_create(holder, &o));
            self.write_score(host, holder, &o, v);
        }
    }

    /// 命令改分数：只读的不动。
    pub(super) fn set_score(&mut self, host: &dyn Host, holder: &str, objective: &str, v: i32) {
        if self.scoreboard.objective(objective).is_some_and(|o| !o.read_only()) {
            self.write_score(host, holder, objective, v);
        }
    }

    /// `ScoreAccess.set`：`displayautoupdate` 开着的，实体的显示名跟着换。
    fn write_score(&mut self, host: &dyn Host, holder: &str, objective: &str, v: i32) {
        self.scoreboard.set(holder, objective, v);
        if !self.scoreboard.objective(objective).is_some_and(|o| o.auto_update) {
            return;
        }
        let who = if holder == self.me.name { Some(EntityId::Player) } else { super::entities::parse_uuid(holder).and_then(|u| self.by_uuid(u)) };
        // 只是名字的没有显示名，不换
        if let Some(id) = who {
            let name = entity::plain_name(self, host, id).into();
            let shown = self.team_of(id).map(|t| t.1.format(&name)).unwrap_or(name);
            self.scoreboard.set_display(holder, objective, Some(shown));
        }
    }
}
