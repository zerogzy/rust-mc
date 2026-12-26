//! 记分板，照原版 26.3 `world/scores/Scoreboard`（design.md D1）。分数属于名字。
//! 队伍在 `team.rs`。改动：准则只有 `dummy`、`trigger` 有用，别的记住名字，分数不会自己变；显示位置只记住。

use super::team::Team;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 一个记分项（`Objective`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Objective {
    pub criteria: String,
    /// 显示的名字。
    pub display: String,
    #[serde(default)]
    pub auto_update: bool,
    /// `integer`、`hearts`
    #[serde(default)]
    pub render: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Score {
    value: i32,
    /// `trigger` 的分数锁着，`players enable` 才开。
    #[serde(default)]
    open: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scoreboard {
    objectives: BTreeMap<String, Objective>,
    /// 名字 → 记分项 → 分数。
    scores: BTreeMap<String, BTreeMap<String, Score>>,
    /// 显示位置 → 记分项。
    pub(crate) slots: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) teams: BTreeMap<String, Team>,
}

impl Scoreboard {
    pub fn objective(&self, name: &str) -> Option<&Objective> {
        self.objectives.get(name)
    }
    pub(crate) fn objective_mut(&mut self, name: &str) -> Option<&mut Objective> {
        self.objectives.get_mut(name)
    }
    pub fn objectives(&self) -> impl Iterator<Item = (&String, &Objective)> {
        self.objectives.iter()
    }

    /// 已经有这个名字时返回假。
    pub(crate) fn add_objective(&mut self, name: &str, o: Objective) -> bool {
        if self.objectives.contains_key(name) {
            return false;
        }
        self.objectives.insert(name.to_string(), o);
        true
    }

    pub(crate) fn remove_objective(&mut self, name: &str) {
        self.objectives.remove(name);
        self.slots.retain(|_, o| o != name);
        for s in self.scores.values_mut() {
            s.remove(name);
        }
        self.scores.retain(|_, s| !s.is_empty());
    }

    /// 分数；没有记过是 None。
    pub fn get(&self, holder: &str, objective: &str) -> Option<i32> {
        self.scores.get(holder)?.get(objective).map(|s| s.value)
    }

    /// 没有这个记分项时什么也不做。
    pub fn set(&mut self, holder: &str, objective: &str, value: i32) {
        if self.objectives.contains_key(objective) {
            self.entry(holder, objective).value = value;
        }
    }

    fn entry(&mut self, holder: &str, objective: &str) -> &mut Score {
        self.scores.entry(holder.to_string()).or_default().entry(objective.to_string()).or_insert(Score { value: 0, open: false })
    }

    /// `getOrCreatePlayerScore`
    pub(crate) fn get_or_create(&mut self, holder: &str, objective: &str) -> i32 {
        self.entry(holder, objective).value
    }

    /// 开着返回假，开了返回真。
    pub(crate) fn unlock(&mut self, holder: &str, objective: &str) -> bool {
        !std::mem::replace(&mut self.entry(holder, objective).open, true)
    }

    /// 锁上开着的分数；没有分数、本来就锁着是假。
    pub(crate) fn lock(&mut self, holder: &str, objective: &str) -> bool {
        self.scores.get_mut(holder).and_then(|s| s.get_mut(objective)).is_some_and(|s| std::mem::replace(&mut s.open, false))
    }

    /// 去掉分数；`objective` 是 None 时去掉全部。
    pub(crate) fn reset(&mut self, holder: &str, objective: Option<&str>) {
        if let (Some(o), Some(s)) = (objective, self.scores.get_mut(holder)) {
            s.remove(o);
            if !s.is_empty() {
                return;
            }
        }
        self.scores.remove(holder);
    }

    /// 有分数的全部名字。
    pub fn holders(&self) -> impl Iterator<Item = &String> {
        self.scores.keys()
    }

    /// 一个名字的全部 (记分项, 分数)。
    pub fn scores_of(&self, holder: &str) -> Vec<(&str, i32)> {
        self.scores.get(holder).map_or_else(Vec::new, |s| s.iter().map(|(o, v)| (o.as_str(), v.value)).collect())
    }

    /// 换名字：生物的编号读档后变了；返回 None 的去掉。
    pub(crate) fn rename(&mut self, f: impl Fn(&str) -> Option<String>) {
        self.scores = std::mem::take(&mut self.scores).into_iter().filter_map(|(k, v)| Some((f(&k)?, v))).collect();
    }
}
