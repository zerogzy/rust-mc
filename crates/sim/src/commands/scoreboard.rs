//! 记分板，照原版 26.3 `world/scores/Scoreboard`（vanilla-commands design.md D1，commands-scoreboard D4～D6）。分数属于名字。
//! 队伍在 `team.rs`，自己会变的准则在 `criteria.rs`。改动：统计类准则只记住名字；`list`、`below_name` 两个显示位置只记住。

use super::team::Team;
use crate::text::Text;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// 分数显示成什么（`network/chat/numbers/NumberFormat`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberFormat {
    Blank,
    Fixed(Text),
    /// 样式里只认颜色。
    Styled(Option<u32>),
}

/// `StyledFormat.SIDEBAR_DEFAULT`：红色。
const SIDEBAR_DEFAULT: NumberFormat = NumberFormat::Styled(Some(0xFF5555));

impl NumberFormat {
    fn format(&self, v: i32) -> Text {
        match self {
            NumberFormat::Blank => Text::default(),
            NumberFormat::Fixed(l) => l.clone(),
            NumberFormat::Styled(c) => Text::from(v).tinted(*c),
        }
    }
}

/// 一个记分项（`Objective`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Objective {
    pub criteria: String,
    /// 显示的名字。
    pub display: Text,
    #[serde(default)]
    pub auto_update: bool,
    /// `integer`、`hearts`
    #[serde(default)]
    pub render: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<NumberFormat>,
}

impl Objective {
    /// `ObjectiveCriteria.isReadOnly`：命令改不了的。
    pub fn read_only(&self) -> bool {
        matches!(self.criteria.as_str(), "health" | "food" | "air" | "armor" | "xp" | "level")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Score {
    value: i32,
    /// `trigger` 的分数锁着，`players enable` 才开。
    #[serde(default)]
    open: bool,
    /// 显示的名字，没有就是记分板里的名字。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display: Option<Text>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    format: Option<NumberFormat>,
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

/// 侧边栏上要画的（`Hud.displayScoreboardSidebar`）。
#[derive(Clone, Debug, PartialEq)]
pub struct Sidebar {
    pub title: Text,
    /// 从上到下的 (名字, 分数)。
    pub lines: Vec<(Text, Text)>,
}

/// 记分项里给玩家看的部分。
#[derive(Clone, Debug, PartialEq)]
pub struct ObjectiveShown {
    pub display: Text,
    pub render: String,
    pub format: Option<NumberFormat>,
}

/// 分数里给玩家看的部分。
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreShown {
    pub value: i32,
    pub display: Option<Text>,
    pub format: Option<NumberFormat>,
}

/// 玩家手里的记分板要改的一处（openspec 变更 net-scoreboard）。`to` 是 None 是去掉，`new` 是他那边原来没有。
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Objective { name: String, to: Option<ObjectiveShown>, new: bool },
    /// 哪个位置显示哪个记分项。
    Slot(String, Option<String>),
    Score { holder: String, objective: String, to: Option<ScoreShown> },
    /// 不带成员。
    Team { name: String, to: Option<Team>, new: bool },
    Members { team: String, join: bool, who: Vec<String> },
}

/// 侧边栏最多几行。
const MAX_LINES: usize = 15;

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
        self.scores.entry(holder.to_string()).or_default().entry(objective.to_string()).or_default()
    }

    /// `getOrCreatePlayerScore`
    pub(crate) fn get_or_create(&mut self, holder: &str, objective: &str) -> i32 {
        self.entry(holder, objective).value
    }

    /// 分数显示的名字；None 是清掉。
    pub(crate) fn set_display(&mut self, holder: &str, objective: &str, display: Option<Text>) {
        self.entry(holder, objective).display = display;
    }

    /// 分数自己的数字格式；None 是清掉。
    pub(crate) fn set_format(&mut self, holder: &str, objective: &str, format: Option<NumberFormat>) {
        self.entry(holder, objective).format = format;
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

    /// 把玩家手里的那份 `his` 改成和这份一样，每改一处告诉 `out`。只管有显示位置的记分项，别的玩家不知道（`ServerScoreboard`）。
    pub fn update(&self, his: &mut Scoreboard, mut out: impl FnMut(&Change)) {
        let mut say = |his: &mut Scoreboard, c: Change| {
            out(&c);
            his.apply(c);
        };
        let shown: BTreeSet<&String> = self.slots.values().filter(|o| self.objectives.contains_key(*o)).collect();
        let gone: Vec<String> = his.objectives.keys().filter(|o| !shown.contains(o)).cloned().collect();
        for name in gone {
            say(his, Change::Objective { name, to: None, new: false });
        }
        for &name in &shown {
            let o = &self.objectives[name];
            let old = his.objectives.get(name);
            if old.is_none_or(|h| (&h.display, &h.render, &h.format) != (&o.display, &o.render, &o.format)) {
                let new = old.is_none();
                say(his, Change::Objective { name: name.clone(), to: Some(ObjectiveShown { display: o.display.clone(), render: o.render.clone(), format: o.format.clone() }), new });
            }
            let lost: Vec<String> = his.scores.iter().filter(|(who, s)| s.contains_key(name) && self.get(who, name).is_none()).map(|(who, _)| who.clone()).collect();
            for holder in lost {
                say(his, Change::Score { holder, objective: name.clone(), to: None });
            }
            for (who, s) in self.scores.iter().filter_map(|(who, s)| Some((who, s.get(name)?))) {
                let old = his.scores.get(who).and_then(|s| s.get(name));
                if old.is_none_or(|h| (h.value, &h.display, &h.format) != (s.value, &s.display, &s.format)) {
                    let to = ScoreShown { value: s.value, display: s.display.clone(), format: s.format.clone() };
                    say(his, Change::Score { holder: who.clone(), objective: name.clone(), to: Some(to) });
                }
            }
        }
        let empty: Vec<String> = his.slots.keys().filter(|s| !self.slots.contains_key(*s)).cloned().collect();
        for slot in empty {
            say(his, Change::Slot(slot, None));
        }
        for (slot, name) in self.slots.iter().filter(|(_, o)| shown.contains(o)) {
            if his.slots.get(slot) != Some(name) {
                say(his, Change::Slot(slot.clone(), Some(name.clone())));
            }
        }
        self.update_teams(his, say);
    }

    fn update_teams(&self, his: &mut Scoreboard, mut say: impl FnMut(&mut Scoreboard, Change)) {
        let gone: Vec<String> = his.teams.keys().filter(|t| !self.teams.contains_key(*t)).cloned().collect();
        for name in gone {
            say(his, Change::Team { name, to: None, new: false });
        }
        for (name, t) in &self.teams {
            let old = his.teams.get(name);
            if old.is_none_or(|h| !h.looks_like(t)) {
                let new = old.is_none();
                say(his, Change::Team { name: name.clone(), to: Some(t.look()), new });
            }
            let theirs = &his.teams[name].members;
            let left: Vec<String> = theirs.difference(&t.members).cloned().collect();
            let came: Vec<String> = t.members.difference(theirs).cloned().collect();
            for (join, who) in [(false, left), (true, came)] {
                if !who.is_empty() {
                    say(his, Change::Members { team: name.clone(), join, who });
                }
            }
        }
    }

    /// 照服务端说的改一处。说的记分项、队伍这边没有时不理。
    pub fn apply(&mut self, c: Change) {
        match c {
            Change::Objective { name, to: None, .. } => self.remove_objective(&name),
            Change::Objective { name, to: Some(o), .. } => {
                let o = Objective { criteria: String::new(), display: o.display, auto_update: false, render: o.render, format: o.format };
                self.objectives.insert(name, o);
            }
            Change::Slot(slot, None) => _ = self.slots.remove(&slot),
            Change::Slot(slot, Some(name)) => _ = self.slots.insert(slot, name),
            Change::Score { holder, objective, to: None } => self.reset(&holder, Some(&objective)),
            Change::Score { holder, objective, to: Some(s) } => {
                if self.objectives.contains_key(&objective) {
                    *self.entry(&holder, &objective) = Score { value: s.value, open: false, display: s.display, format: s.format };
                }
            }
            Change::Team { name, to: None, .. } => _ = self.teams.remove(&name),
            Change::Team { name, to: Some(t), .. } => {
                let members = self.teams.remove(&name).map_or_else(Default::default, |t| t.members);
                self.teams.insert(name, Team { members, ..t });
            }
            Change::Members { team, join: true, who } => who.iter().for_each(|w| _ = self.join(w, &team)),
            Change::Members { team, join: false, who } => {
                if let Some(t) = self.teams.get_mut(&team) {
                    who.iter().for_each(|w| _ = t.members.remove(w));
                }
            }
        }
    }

    /// `player` 看到的侧边栏；没有设是 None。
    pub fn sidebar(&self, player: &str) -> Option<Sidebar> {
        if self.slots.is_empty() {
            return None;
        }
        // 先看玩家所在队伍的颜色的那一个
        let own = self.team_of(player).and_then(|(_, t)| self.slots.get(&format!("sidebar.team.{}", t.color.as_ref()?)));
        let name = own.or_else(|| self.slots.get("sidebar"))?;
        let o = self.objectives.get(name)?;
        let mut rows: Vec<(&String, &Score)> = self.scores.iter().filter(|(who, _)| !who.starts_with('#')).filter_map(|(who, s)| Some((who, s.get(name)?))).collect();
        // SCORE_DISPLAY_ORDER：从大到小，一样的按名字，不分大小写
        rows.sort_by_cached_key(|(who, s)| (std::cmp::Reverse(s.value), who.to_lowercase()));
        rows.truncate(MAX_LINES);
        let lines = rows.into_iter().map(|(who, s)| {
            let owner = s.display.clone().unwrap_or_else(|| who.into());
            let shown = match self.team_of(who) {
                Some(t) => t.1.format(owner),
                None => owner,
            };
            (shown,s.format.as_ref().or(o.format.as_ref()).unwrap_or(&SIDEBAR_DEFAULT).format(s.value))
        });
        Some(Sidebar { title: o.display.clone(), lines: lines.collect() })
    }
}
