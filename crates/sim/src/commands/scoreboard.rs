//! 记分板，照原版 26.3 `world/scores/Scoreboard`（vanilla-commands design.md D1，commands-scoreboard D4～D6）。分数属于名字。
//! 队伍在 `team.rs`，自己会变的准则在 `criteria.rs`。改动：统计类准则只记住名字；`list`、`below_name` 两个显示位置只记住。

use super::component::Line;
use super::team::Team;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 分数显示成什么（`network/chat/numbers/NumberFormat`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NumberFormat {
    Blank,
    Fixed(Line),
    /// 样式里只认颜色。
    Styled(Option<u32>),
}

/// `StyledFormat.SIDEBAR_DEFAULT`：红色。
const SIDEBAR_DEFAULT: NumberFormat = NumberFormat::Styled(Some(0xFF5555));

impl NumberFormat {
    fn format(&self, v: i32) -> Line {
        match self {
            NumberFormat::Blank => Line::default(),
            NumberFormat::Fixed(l) => l.clone(),
            NumberFormat::Styled(c) => Line(vec![(v.to_string(), *c)]),
        }
    }
}

/// 一个记分项（`Objective`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Objective {
    pub criteria: String,
    /// 显示的名字。
    pub display: Line,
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
    display: Option<Line>,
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
    pub title: Line,
    /// 从上到下的 (名字, 分数)。
    pub lines: Vec<(Line, Line)>,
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
    pub(crate) fn set_display(&mut self, holder: &str, objective: &str, display: Option<Line>) {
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
            let owner = s.display.clone().unwrap_or_else(|| who.clone().into());
            let shown = self.team_of(who).map_or(owner.clone(), |t| t.1.format(&owner));
            (shown, s.format.as_ref().or(o.format.as_ref()).unwrap_or(&SIDEBAR_DEFAULT).format(s.value))
        });
        Some(Sidebar { title: o.display.clone(), lines: lines.collect() })
    }
}
