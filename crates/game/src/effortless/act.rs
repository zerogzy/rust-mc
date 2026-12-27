//! 成片放置的动作：查合不合理，算格子，真做，记历史（BuildSession.commit、服务端的撤销重做）。

use glam::{DVec3, IVec3};
use sim::place::Edits;
use sim::player::{GameMode, Player};
use world::blocks::reg;

use super::build::{self, Who};
use super::pattern::{self, Op, Pattern, What};
use super::shape::{self, Features, Hit, Mode};
use super::{Batch, HISTORY, MAX_REACH, MAX_VOLUME, Res, Snapshot, State, Strategy};
use crate::Game;
use crate::access::{EditWorld, Sight, edit};
use crate::inventory::Inventory;

/// 点够了，要做的一批（Context）。
#[derive(Clone, Debug)]
pub struct Build {
    pub state: State,
    pub mode: Mode,
    pub features: Features,
    /// 点过的几下。
    pub hits: Vec<Hit>,
    pub pattern: Pattern,
    /// 剪贴板，粘贴才带。
    pub snapshot: Snapshot,
    /// 随机器的种子：和预览的同一个，做出来的和看到的一样。
    pub seed: i64,
    pub strategy: Strategy,
    /// 工具留几点耐久不用。
    pub reserved: u16,
    pub shift: bool,
}

/// 一批做完了。
#[derive(Clone, Debug)]
pub struct Built {
    pub batch: Batch,
    /// 挖坏了工具。
    pub broke: bool,
}

/// 撤销、重做的结果里客户端用得到的。联机时由服务端发回来（openspec 变更 effortless-net）。
#[derive(Clone, Debug, PartialEq)]
pub struct Reverted {
    pub redo: bool,
    /// None = 没有可撤的。
    pub what: Option<Summary>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub state: State,
    pub affected: usize,
    pub broke: bool,
    /// 最近的一格离眼睛多远；一格也没有的是无穷。
    pub distance: f64,
    /// 见 [`build::sounds`]。
    pub sounds: Vec<(usize, world::BlockId, u32)>,
}

impl Summary {
    pub fn of(b: &Built, p: &Player) -> Self {
        let eye = p.pos + DVec3::Y * p.eye_height_target() as f64;
        let done = &b.batch.done;
        let distance = done.iter().map(|d| eye.distance(d.op.pos.as_dvec3() + 0.5)).fold(f64::INFINITY, f64::min);
        Self { state: b.batch.state, affected: b.batch.affected(), broke: b.broke, distance, sounds: build::sounds(done) }
    }
}

#[derive(Default)]
pub struct History {
    undo: Vec<Batch>,
    redo: Vec<Batch>,
}

/// 对着几下点击要做什么。预览和真做都从这里算格子。
pub struct Plan<'a> {
    pub state: State,
    pub mode: Mode,
    pub features: Features,
    pub hits: &'a [Hit],
    pub pattern: &'a Pattern,
    pub snapshot: &'a Snapshot,
    pub seed: i64,
}

/// 点过的格子的外框。
pub fn bounds(hits: &[Hit]) -> (IVec3, IVec3) {
    build::span(hits.iter().map(|h| h.pos)).unwrap_or_default()
}

impl Plan<'_> {
    /// 体积：点过的格子外框（或者剪贴板）× 图案倍数。
    pub fn volume(&self) -> i64 {
        (self.base() as f64 * self.pattern.multiplier() as f64) as i64
    }

    /// 真要算多少格：没用的转换器不做，也不算倍数。上面那个照原版连它们也乘，次数写 0 的会把体积乘没。
    fn work(&self) -> i64 {
        let times: f64 = self.pattern.transformers.iter().filter(|t| self.pattern.enabled && t.valid()).map(|t| t.multiplier() as f64).product();
        (self.base() as f64 * times) as i64
    }

    fn base(&self) -> i64 {
        if self.state == State::Paste {
            self.snapshot.volume()
        } else if self.hits.is_empty() {
            0
        } else {
            let (lo, hi) = bounds(self.hits);
            let s = hi - lo + 1;
            s.x as i64 * s.y as i64 * s.z as i64
        }
    }

    /// 收集要做的格子（collectInteractions + BatchBuildSession.create）。
    pub fn ops(&self, inv: &Inventory, who: &Who, e: &mut Edits) -> Vec<Op> {
        let Some(h0) = self.hits.first().copied() else { return Vec::new() };
        let at = |pos: IVec3, what: What| Op { pos, face: h0.face, at: h0.point + (pos - h0.pos).as_dvec3(), inside: h0.inside, what };
        let base: Vec<Op> = match self.state {
            State::Idle => Vec::new(),
            State::Paste => self.snapshot.ids.iter().map(|&(rel, id)| at(h0.pos + rel, What::Update(Some(id)))).collect(),
            _ => {
                let pts: Vec<IVec3> = self.hits.iter().map(|h| h.pos).collect();
                let what = match self.state {
                    State::Break | State::Place => What::Update(Some(world::AIR)),
                    State::Interact => What::Interact,
                    _ => What::Copy,
                };
                shape::collect(self.mode, &self.features, &pts).list.into_iter().map(|p| at(p, what)).collect()
            }
        };
        let b = pattern::Build {
            base: &base,
            placing: self.state == State::Place,
            hand: inv.selected_stack().map(|s| s.id),
            seed: self.seed,
            survival: !who.creative,
        };
        let bbox = who.bbox;
        // 点了第一下以后手里可能换成了不是方块的东西：这几格放不出来
        pattern::apply(self.pattern, &b, inv, &mut |item, op| reg().as_block(item).and_then(|_| e.placement_state(item, who.use_at(op), &bbox)))
    }
}

impl Build {
    fn plan(&self) -> Plan<'_> {
        Plan { state: self.state, mode: self.mode, features: self.features, hits: &self.hits, pattern: &self.pattern, snapshot: &self.snapshot, seed: self.seed }
    }

    /// 谁来做；None = 不让做：点的下数不对、最后一下离得太远、太大。
    fn who(&self, p: &Player) -> Option<Who> {
        let who = Who::of(p, self.strategy, self.reserved, self.shift);
        let far =|h: &Hit| if h.point.is_finite() { who.eye.distance(h.pos.as_dvec3() + 0.5) } else { f64::INFINITY };
        // 后面几下是视线和平面的交点，比第一下远些；先点的那几下，人可以走开了再点下一下
        let near = far(self.hits.last()?) <= MAX_REACH * 2.0 && self.hits.iter().all(|h| far(h) <= MAX_VOLUME as f64 * 2.0);
        let clicks = if self.state == State::Paste { 1 } else { self.mode.clicks() };
        let sane = self.hits.len() == clicks && near && self.snapshot.ids.len() as i64 <= MAX_VOLUME && self.plan().volume().max(self.plan().work()) <= MAX_VOLUME;
        (p.alive() && !who.spectator && sane).then_some(who)
    }
}

impl Game {
    /// 预演一批：和真做走同一条路，世界、背包、撤销的历史都不动。联机时客户端拿它出提示和声音，复制也靠它。
    pub fn rehearse(&mut self, b: &Build, w: &impl EditWorld) -> Option<Built> {
        let who = b.who(&self.player)?;
        let before = self.lv.events.len();
        let sight = Sight(w);
        let (done, broke) = {
            let mut e = Edits::new(&sight, &mut self.lv);
            let ops = b.plan().ops(&self.inv, &who, &mut e);
            build::run(&ops, &who, &mut self.inv.clone(), &mut e, false)
        };
        self.lv.events.truncate(before);
        Some(Built { batch: Batch { state: b.state, mode: b.mode, done }, broke })
    }

    /// 真做一批。None = 不让做，见 [`Build::who`]。
    pub(crate) fn build(&mut self, b: &Build, w: &mut impl EditWorld) -> Option<Built> {
        let who = b.who(&self.player)?;
        let before = self.lv.events.len();
        let inv = &mut self.inv;
        let (done, broke) = edit(w, &mut self.lv, |e| {
            let ops = b.plan().ops(inv, &who, e);
            build::run(&ops, &who, inv, e, true)
        });
        thin_breaks(&mut self.lv.events, before);
        let batch = Batch { state: b.state, mode: b.mode, done };
        if batch.affected() > 0 && b.state != State::Copy {
            let h = &mut self.builds;
            h.redo.clear();
            h.undo.push(batch.clone());
            if h.undo.len() > HISTORY {
                h.undo.remove(0);
            }
        }
        Some(Built { batch, broke })
    }

    /// 撤销 / 重做：把成功改过的格子改回 before（照样要工具、要物品）。None = 没有可撤的。
    pub(crate) fn build_back(&mut self, redo: bool, strategy: Strategy, reserved: u16, shift: bool, w: &mut impl EditWorld) -> Option<Built> {
        if !self.player.alive() || self.player.mode == GameMode::Spectator {
            return None;
        }
        let h = &mut self.builds;
        let b = if redo { h.redo.pop() } else { h.undo.pop() }?;
        let ops: Vec<Op> = b.done.iter().rev().filter(|d| d.res == Res::Success && matches!(d.op.what, What::Update(_))).map(|d| Op { what: What::Update(Some(d.before)), ..d.op }).collect();
        let who = Who::of(&self.player, strategy, reserved, shift);
        let before = self.lv.events.len();
        let inv = &mut self.inv;
        let (done, broke) = edit(w, &mut self.lv, |e| build::run(&ops, &who, inv, e, true));
        thin_breaks(&mut self.lv.events, before);
        let back = Batch { state: b.state, mode: b.mode, done };
        let h = &mut self.builds;
        if redo { h.undo.push(back.clone()) } else { h.redo.push(back.clone()) }
        Some(Built { batch: back, broke })
    }
}

/// 一批里挖掉的格子：碎屑和破坏声最多留 64 个（均匀挑）。
fn thin_breaks(events: &mut Vec<sim::level::Event>, from: usize) {
    const KEEP: usize = 64;
    let n = events[from..].iter().filter(|e| matches!(e, sim::level::Event::Broke { .. })).count();
    if n <= KEEP {
        return;
    }
    let (mut i, mut k) = (0usize, 0usize);
    events.retain(|e| {
        i += 1;
        if i <= from || !matches!(e, sim::level::Event::Broke { .. }) {
            return true;
        }
        k += 1;
        (k - 1) * KEEP / n != k * KEEP / n
    });
}
