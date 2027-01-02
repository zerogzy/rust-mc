//! 进度（openspec 变更 advancements），照原版 26.3 `advancements/{Advancement,AdvancementTree,AdvancementRewards}`、
//! `server/{PlayerAdvancements,ServerAdvancementManager}`。

mod track;
mod trigger;

pub(super) use track::Watch;
pub use trigger::{Done, Frame, Hit, Notes, Trigger};
use trigger::{Criterion, Display, Rewards};

use super::exec::Ctx;
use super::function::TagBook;
use super::item_test::item_bit;
use super::loot::read::{R, id, list, map, need, opt, string};
use super::loot::{Kind, Loot, Made, P, Params};
use super::nbt::Tag;
use super::source::Source;
use super::{Commands, component, utc};
use crate::gamerules::Rule;
use crate::hooks::command::{ChatFormatting, PermissionLevel, Text};
use crate::item::Slot;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

// ---------------- 文件 ----------------

/// `Advancement`
pub(crate) struct Advancement {
    pub id: String,
    parent: Option<String>,
    display: Option<Display>,
    rewards: Rewards,
    pub criteria: BTreeMap<String, Criterion>,
    requirements: Vec<Vec<String>>,
}

/// 达成了的条件：名字 → 什么时候。
type Got = BTreeMap<String, String>;

impl Advancement {
    /// `AdvancementRequirements.test`
    fn done(&self, got: Option<&Got>) -> bool {
        got.is_some_and(|g| self.requirements.iter().all(|any| any.iter().any(|n| g.contains_key(n))))
    }
}

impl P<'_> {
    pub(super) fn advancement(&self, name: &str, t: &Tag) -> R<Advancement> {
        let c = map(t)?;
        let parent = opt(c, "parent", id)?;
        let criteria = map(need(c, "criteria")?)?.iter().map(|(k, t)| Ok((k.clone(), self.criterion(t)?))).collect::<R<BTreeMap<_, _>>>()?;
        if criteria.is_empty() {
            return Err("Advancement criteria cannot be empty".into());
        }
        let requirements = opt(c, "requirements", |t| list(t)?.iter().map(|t| list(t)?.iter().map(string).collect()).collect::<R<Vec<Vec<String>>>>())?;
        // 没写的每条都要达成
        let requirements = requirements.unwrap_or_else(|| criteria.keys().map(|k| vec![k.clone()]).collect());
        let missing: Vec<&str> = criteria.keys().filter(|k| !requirements.iter().flatten().any(|n| n == *k)).map(String::as_str).collect();
        let unknown: Vec<&str> = requirements.iter().flatten().filter(|n| !criteria.contains_key(*n)).map(String::as_str).collect();
        if !(missing.is_empty() && unknown.is_empty()) {
            return Err(format!("Advancement completion requirements did not exactly match specified criteria. Missing: [{}]. Unknown: [{}]", missing.join(", "), unknown.join(", ")));
        }
        Ok(Advancement {
            id: name.to_string(),
            display: opt(c, "display", |t| self.display(t, parent.is_none()))?,
            parent,
            rewards: opt(c, "rewards", |t| self.rewards(t))?.unwrap_or_default(),
            criteria,
            requirements,
        })
    }
}

/// 载入了的全部进度（`ServerAdvancementManager`）。
#[derive(Default)]
pub(crate) struct Book {
    pub all: BTreeMap<String, Arc<Advancement>>,
    /// 在树里的 → 它的子进度（`AdvancementTree`）。
    tree: HashMap<String, Vec<String>>,
}

/// 一个线程读几份：官方 jar 的分给 8 个。
const PART: usize = 256;

impl Book {
    pub fn load(loot: &Loot, book: &TagBook) -> Self {
        let get = |id: &&str| match loot.get(Kind::Advancement, id, book) {
            Some(Made::Advancement(a)) => Some((id.to_string(), a)),
            _ => None,
        };
        // 官方 jar 有一千八百多份，几个线程分着读
        let ids = loot.ids(Kind::Advancement);
        let all: BTreeMap<String, Arc<Advancement>> = std::thread::scope(|s| {
            let parts: Vec<_> = ids.chunks(PART).map(|part| s.spawn(move || part.iter().filter_map(get).collect::<Vec<_>>())).collect();
            parts.into_iter().flat_map(|p| p.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
        });
        // `AdvancementTree.addAll`：父进度已经在树里的才放得进去
        let mut tree: HashMap<String, Vec<String>> = HashMap::new();
        let mut left: Vec<&Arc<Advancement>> = all.values().collect();
        loop {
            let before = left.len();
            left.retain(|a| {
                if let Some(p) = &a.parent {
                    let Some(children) = tree.get_mut(p) else { return true };
                    children.push(a.id.clone());
                }
                tree.insert(a.id.clone(), Vec::new());
                false
            });
            if left.len() == before {
                break;
            }
        }
        if !left.is_empty() {
            let names: Vec<&str> = left.iter().map(|a| a.id.as_str()).collect();
            world::log::warn(format!("这些进度的父进度不存在：{}", names.join("、")));
        }
        Self { all, tree }
    }

    /// 这个进度和它的祖先（近的在前）、子孙（`AdvancementCommands.getAdvancements`）。
    pub fn line(&self, a: &Arc<Advancement>, parents: bool, children: bool) -> Vec<Arc<Advancement>> {
        let mut out = Vec::new();
        if parents && self.tree.contains_key(&a.id) {
            let mut at = a;
            while let Some(p) = at.parent.as_ref().and_then(|p| self.all.get(p)) {
                out.push(p.clone());
                at = p;
            }
        }
        out.push(a.clone());
        if children {
            self.below(&a.id, &mut out);
        }
        out
    }

    fn below(&self, id: &str, out: &mut Vec<Arc<Advancement>>) {
        for c in self.tree.get(id).into_iter().flatten() {
            out.extend(self.all.get(c).cloned());
            self.below(c, out);
        }
    }
}

// ---------------- 玩家的进度 ----------------

/// 右上角弹出的一条。
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    /// 是哪个进度。
    pub id: String,
    pub icon: Slot,
    pub title: Text,
    pub frame: Frame,
}

struct Listener {
    of: Arc<Advancement>,
    criterion: String,
    /// [`Criterion::mask`]，抄在这里不用跳过去看。
    mask: Option<u64>,
}

impl Listener {
    fn may(&self, d: &Done) -> bool {
        self.mask.is_none_or(|m| d.item.clone().is_some_and(|s| m & item_bit(s.id) != 0))
    }
}

/// 一个玩家的进度（`PlayerAdvancements`）。
#[derive(Default)]
pub(super) struct Progress {
    got: BTreeMap<String, Got>,
    /// 还没达成的条件，按触发器分。
    open: HashMap<Trigger, Vec<Listener>>,
    /// 完成了、还没弹提示的。
    fresh: Vec<String>,
    toasts: Vec<Toast>,
    /// 奖励函数里又完成别的，套了几层。
    depth: u32,
    /// 判断过几次，拿来当随机数的种子。
    rolls: i64,
}

/// 奖励函数最多套几层（design.md D4）。
const MAX_DEPTH: u32 = 64;

impl Progress {
    fn listen(&mut self, a: &Arc<Advancement>) {
        let got = self.got.get(&a.id);
        if a.done(got) {
            return;
        }
        for (name, c) in &a.criteria {
            let list = self.open.entry(c.trigger).or_default();
            // 触发不了的不用记
            if c.trigger != Trigger::Impossible && !got.is_some_and(|g| g.contains_key(name)) && !list.iter().any(|l| Arc::ptr_eq(&l.of, a) && l.criterion == *name) {
                list.push(Listener { of: a.clone(), criterion: name.clone(), mask: c.mask });
            }
        }
    }

    /// `unregisterListeners`：达成了的、整个完成了的不再听。
    fn forget(&mut self, a: &Arc<Advancement>) {
        let got = self.got.get(&a.id);
        let done = a.done(got);
        for (name, c) in &a.criteria {
            if (done || got.is_some_and(|g| g.contains_key(name)))
                && let Some(l) = self.open.get_mut(&c.trigger)
            {
                l.retain(|l| l.of.id != a.id || l.criterion != *name);
            }
        }
    }

    fn on(&self) -> u64 {
        self.open.iter().filter(|(_, l)| !l.is_empty()).fold(0, |on, (t, _)| on | t.bit())
    }
}

/// 选择器、谓词里对一个进度的要求。
#[derive(Clone, Debug)]
pub(crate) enum Want {
    Done(bool),
    /// 各条条件达成没有。
    Each(Vec<(String, bool)>),
}

impl Commands {
    /// 进度是不是这样；没有这个进度、没有这条条件时不是。
    pub(super) fn has_advancement(&self, id: &str, want: &Want) -> bool {
        let Some(a) = self.lib.advancements.all.get(id) else { return false };
        let got = self.progress.got.get(id);
        match want {
            Want::Done(v) => a.done(got) == *v,
            Want::Each(l) => l.iter().all(|(n, v)| a.criteria.contains_key(n) && got.is_some_and(|g| g.contains_key(n)) == *v),
        }
    }

    /// 载入了的进度的名字。
    pub fn advancements(&self) -> Vec<&str> {
        self.lib.advancements.all.keys().map(String::as_str).collect()
    }

    /// 完成了没有；没有这个进度是 None。
    pub fn advancement_done(&self, id: &str) -> Option<bool> {
        let a = self.lib.advancements.all.get(&super::full_id(id))?;
        Some(a.done(self.progress.got.get(&a.id)))
    }

    /// 达成了哪几条条件。
    pub fn advancement_criteria(&self, id: &str) -> Vec<&str> {
        self.progress.got.get(&super::full_id(id)).into_iter().flat_map(|g| g.keys()).map(String::as_str).collect()
    }

    /// 取走要弹的提示。
    pub fn take_toasts(&mut self) -> Vec<Toast> {
        std::mem::take(&mut self.progress.toasts)
    }

    /// 换了数据包、读了存档：重新算谁在听（`PlayerAdvancements.reload`）。
    pub(super) fn relisten(&mut self) {
        self.listening = self.loads;
        self.progress.open.clear();
        self.progress.fresh.clear();
        for a in self.lib.advancements.all.values() {
            self.progress.listen(a);
        }
    }

    /// `AdvancementProgress.CODEC` 的写法；没有进展的不写。
    pub(super) fn save_progress(&self) -> Option<Value> {
        let one = |(id, got): (&String, &Got)| {
            let done = self.lib.advancements.all.get(id).is_some_and(|a| a.done(Some(got)));
            (id.clone(), json!({ "criteria": got, "done": done }))
        };
        let all: serde_json::Map<String, Value> = self.progress.got.iter().filter(|(_, g)| !g.is_empty()).map(one).collect();
        (!all.is_empty()).then_some(Value::Object(all))
    }

    pub(super) fn restore_progress(&mut self, v: Option<&Value>) {
        self.progress = Progress::default();
        for (id, p) in v.and_then(Value::as_object).into_iter().flatten() {
            let got: Got = p["criteria"].as_object().into_iter().flatten().filter_map(|(n, t)| Some((n.clone(), t.as_str()?.to_string()))).collect();
            self.progress.got.insert(id.clone(), got);
        }
        self.relisten();
    }
}

/// 现在的时刻，照存档里的写法（`yyyy-MM-dd HH:mm:ss Z`）。
fn now() -> String {
    let [y, mo, d, h, mi, s] = utc(std::time::SystemTime::now());
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02} +0000")
}

impl Ctx<'_> {
    /// `SimpleCriterionTrigger.trigger`：先把对得上的都找出来，再一条条给。
    pub(super) fn fire(&mut self, t: Trigger, d: &Done) {
        // 判断的时候不会有人改这张表
        let Some(list) = self.cmds.progress.open.remove(&t).filter(|l| !l.is_empty()) else { return };
        // 自己的种子，不去动世界的随机数
        self.cmds.progress.rolls += 1;
        let seed = self.cmds.progress.rolls.wrapping_mul(0x9E37_79B9_7F4A_7C15_u64 as i64) | 1;
        let hits: Vec<(Arc<Advancement>, String)> = self.env(Params::default(), seed, None, |e| {
            let hit = |l: &&Listener| l.of.criteria.get(&l.criterion).is_some_and(|c| c.has(e, d));
            list.iter().filter(|l| l.may(d)).filter(hit).map(|l| (l.of.clone(), l.criterion.clone())).collect()
        });
        self.cmds.progress.open.insert(t, list);
        for (a, name) in hits {
            self.award(&a, &name);
        }
    }

    /// `PlayerAdvancements.award`：达成一条；早就达成了是 false。
    pub(super) fn award(&mut self, a: &Arc<Advancement>, criterion: &str) -> bool {
        let p = &mut self.cmds.progress;
        let got = p.got.entry(a.id.clone()).or_default();
        let was = a.done(Some(got));
        if !a.criteria.contains_key(criterion) || got.contains_key(criterion) {
            return false;
        }
        got.insert(criterion.to_string(), now());
        let done = a.done(Some(got));
        p.forget(a);
        if !was && done {
            p.fresh.push(a.id.clone());
            if p.depth >= MAX_DEPTH {
                world::log::warn(format!("进度 {} 的奖励套得太深，没有给", a.id));
                return true;
            }
            p.depth += 1;
            self.reward(a);
            self.cmds.progress.depth -= 1;
            self.announce(a);
        }
        true
    }

    /// `PlayerAdvancements.revoke`
    pub(super) fn revoke(&mut self, a: &Arc<Advancement>, criterion: &str) -> bool {
        let p = &mut self.cmds.progress;
        let taken = a.criteria.contains_key(criterion) && p.got.get_mut(&a.id).is_some_and(|g| g.remove(criterion).is_some());
        if taken {
            p.listen(a);
            // 这一刻后面的事就要听得到
            self.host.level_mut().notes.on |= p.on();
        }
        taken
    }

    /// 给完（`AdvancementCommands.Action.GRANT`）；早就完成了是 false。`show`：弹不弹提示。
    pub(super) fn grant_all(&mut self, a: &Arc<Advancement>, show: bool) -> bool {
        if a.done(self.cmds.progress.got.get(&a.id)) {
            return false;
        }
        let missing: Vec<&String> = a.criteria.keys().filter(|n| !self.cmds.progress.got.get(&a.id).is_some_and(|g| g.contains_key(*n))).collect();
        let before = self.cmds.progress.fresh.len();
        for n in missing {
            self.award(a, n);
        }
        if !show {
            self.cmds.progress.fresh.truncate(before);
        }
        true
    }

    /// 收回全部（`AdvancementCommands.Action.REVOKE`）；没有进展是 false。
    pub(super) fn revoke_all(&mut self, a: &Arc<Advancement>) -> bool {
        let have: Vec<&String> = a.criteria.keys().filter(|n| self.cmds.progress.got.get(&a.id).is_some_and(|g| g.contains_key(*n))).collect();
        have.iter().for_each(|n| _ = self.revoke(a, n));
        !have.is_empty()
    }

    /// `AdvancementRewards.grant`。
    fn reward(&mut self, a: &Arc<Advancement>) {
        let r = &a.rewards;
        let me = self.cmds.myself();
        self.host.gain(crate::experience::Gain::Points(r.experience));
        let book = self.cmds.lib.book.clone();
        for id in &r.loot {
            let Some(t) = book.loot.table(id, &book) else { continue };
            let p = Params { origin: self.host.player().pos, this: Some(me), ..Params::default() };
            for s in self.roll(&t, p, 0) {
                super::cmd::hand_over(self, s);
            }
        }
        self.learn(&r.recipes);
        let f = r.function.as_ref().and_then(|f| self.cmds.lib.find(false, f).ok());
        for f in f.into_iter().flatten() {
            let s = Source::player(self.host, me, PermissionLevel::Gamemasters).with(|s| s.silent = true);
            self.run_function(&f, s);
        }
    }

    /// `ServerRecipeBook.addRecipes`：学会这些配方，没学过的各触发一次。返回新学会的。
    pub(super) fn learn(&mut self, ids: &[String]) -> Vec<String> {
        let book = self.cmds.lib.book.clone();
        let mut new = Vec::new();
        for id in ids {
            if !book.loot.recipes().contains_key(id) || self.cmds.recipes.contains(id) {
                continue;
            }
            Arc::make_mut(&mut self.cmds.recipes).insert(id.clone());
            new.push(id.clone());
            self.fire(Trigger::RecipeUnlocked, &Done { id: id.clone(), ..Done::default() });
        }
        new
    }

    /// 在聊天栏说一声。
    fn announce(&mut self, a: &Arc<Advancement>) {
        let Some(d) = a.display.as_ref().filter(|d| d.announce) else { return };
        if !self.host.level().game_rules.on(Rule::SHOW_ADVANCEMENT_MESSAGES) {
            return;
        }
        let args = vec![self.name(self.cmds.myself()), self.title(a)];
        self.host.broadcast(Text::with(format!("chat.type.advancement.{}", d.frame.name()), args));
    }

    /// `Advancement.name`：有画面的是 `[标题]`，挑战是深紫的，别的是绿的；没有的是 id。
    pub(super) fn title(&mut self, a: &Advancement) -> Text {
        match &a.display {
            Some(d) => self.resolved(&d.title).bracketed().color(if d.frame == Frame::Challenge { ChatFormatting::DarkPurple } else { ChatFormatting::Green }),
            None => (&a.id).into(),
        }
    }

    fn resolved(&mut self, t: &Tag) -> Text {
        let s = Source::server(self.host);
        component::resolve(self, &s, t).unwrap_or_default()
    }

    /// `flushDirty`：上一次以来完成了的弹提示；又收回了的、不在树里的不弹。
    fn flush(&mut self) {
        for id in std::mem::take(&mut self.cmds.progress.fresh) {
            let book = self.cmds.lib.advancements.clone();
            let Some(a) = book.all.get(&id).filter(|a| book.tree.contains_key(&id) && a.done(self.cmds.progress.got.get(&id))) else { continue };
            if let Some(d) = a.display.as_ref().filter(|d| d.toast) {
                let toast = Toast { id: id.clone(), icon: d.icon.clone(), title: self.resolved(&d.title), frame: d.frame };
                self.cmds.progress.toasts.push(toast);
            }
        }
    }
}
