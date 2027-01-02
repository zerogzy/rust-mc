//! 邻居更新的次序和范围（openspec 变更 vanilla-redstone，design.md D1、D2）。
//!
//! 照抄原版 26.3 `world/level/redstone/{CollectingNeighborUpdater,NeighborUpdater,DefaultRedstoneWireEvaluator}`，
//! 以及 `RedstoneWireBlock`、`RedstoneTorchBlock`、`DiodeBlock`、`ObserverBlock`、`LeverBlock`、`ButtonBlock`、
//! `BasePressurePlateBlock`、`BaseRailBlock`、`PoweredRailBlock`、`TripWireHookBlock`、`LightningRodBlock`、`SculkSensorBlock`
//! 的 `onPlace`、`affectNeighborsAfterRemoval`、`updateNeighbours`。
//! 改动：原版在最外层每通知一次就当场跑完，这里攒到 `Edits::flush` 再跑，次序相同；实验红石（`Orientation`）没有搬。

use crate::behavior::{UPDATE_MOVE_BY_PISTON, UPDATE_NEIGHBORS};
use crate::level::{Kind, kind};
use crate::place::{DOWN, E, Edits, HORIZONTAL, N, S, UP, W, facing_of, num, on, vec, withb};
use glam::IVec3;
use world::blocks::{flag, opposite, reg};
use world::BlockId;

/// `NeighborUpdater.UPDATE_ORDER`。
const ORDER: [usize; 6] = [W, E, DOWN, UP, N, S];
/// `Direction.values()`。
pub(crate) const DIRECTIONS: [usize; 6] = [DOWN, UP, N, S, W, E];
/// 一串更新最多多少个（`max-chained-neighbor-updates` 的默认值），多的跳过。
const CHAIN: u32 = 1_000_000;

/// 轮到的一格。`soft`：方块变了但原版没有发邻居更新（`setBlock` 没带 `UPDATE_NEIGHBORS`），只有靠形状更新起反应的
/// （流体、沙子、树叶……，引擎里和邻居更新走同一条路）要看，红石元件不看。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Turn {
    pub pos: IVec3,
    pub soft: bool,
}

#[derive(Clone, Copy, Debug)]
enum Update {
    One(Turn),
    Around { pos: IVec3, skip: Option<usize>, soft: bool, next: usize },
}

/// 排着的邻居更新：深度优先，处理一格时新排的先做，做完再接着原来的。同一格排几次就做几次，次数也是原版行为的一部分。
#[derive(Default)]
pub(crate) struct Updates {
    /// 最后一个最先做。
    stack: Vec<Update>,
    /// 处理当前这一格时新排的，按排的次序。
    added: Vec<Update>,
    count: u32,
}

impl Updates {
    fn add(&mut self, u: Update) {
        self.count += 1;
        if self.count <= CHAIN {
            self.added.push(u);
        } else if self.count == CHAIN + 1 {
            world::log::warn("连着的邻居更新太多，后面的跳过了");
        }
    }

    /// `Level.neighborChanged`。
    pub fn one(&mut self, pos: IVec3) {
        self.add(Update::One(Turn { pos, soft: false }));
    }

    /// `Level.updateNeighborsAt`。
    pub fn around(&mut self, pos: IVec3) {
        self.add(Update::Around { pos, skip: None, soft: false, next: 0 });
    }

    /// `Level.updateNeighborsAtExceptFromFacing`。
    pub fn around_except(&mut self, pos: IVec3, skip: usize) {
        self.add(Update::Around { pos, skip: Some(skip), soft: false, next: 0 });
    }

    pub fn around_soft(&mut self, pos: IVec3) {
        self.add(Update::Around { pos, skip: None, soft: true, next: 0 });
    }

    /// 下一格；没有了返回 None。
    pub fn next(&mut self) -> Option<Turn> {
        self.stack.extend(self.added.drain(..).rev());
        loop {
            match self.stack.last_mut() {
                None => {
                    self.count = 0;
                    return None;
                }
                Some(Update::One(t)) => {
                    let t = *t;
                    self.stack.pop();
                    return Some(t);
                }
                Some(Update::Around { pos, skip, soft, next }) => {
                    let turn = ORDER.get(*next).map(|&d| (d, Turn { pos: *pos + vec(d), soft: *soft }));
                    *next += 1;
                    match turn {
                        None => _ = self.stack.pop(),
                        Some((d, _)) if Some(d) == *skip => {}
                        Some((_, t)) => return Some(t),
                    }
                }
            }
        }
    }
}

/// 一次方块事件（`BlockEventData`）：位置、排的时候是什么方块、参数。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BlockEvent {
    pub pos: IVec3,
    pub block: u16,
    pub what: u8,
}

/// `Sets.newHashSet()`、`Maps.newHashMap()` 装不多于 12 个 `BlockPos` 时遍历的次序：按 `Vec3i.hashCode` 分到 16 个桶里，
/// 同一个桶按放进去的先后。红石线在不同的坐标上通知次序不同，就是从这里来的。
pub(crate) fn hash_order(ps: &mut [IVec3]) {
    debug_assert!(ps.len() <= 12, "超过 12 个会扩容，桶数就不是 16 了");
    ps.sort_by_key(|p| {
        let h = p.y.wrapping_add(p.z.wrapping_mul(31)).wrapping_mul(31).wrapping_add(p.x) as u32;
        (h ^ h >> 16) & 15
    });
}

/// 只看邻居更新、不看形状更新的红石元件。
fn hears_updates_only(k: Kind) -> bool {
    use Kind::*;
    matches!(
        k,
        Wire | Torch | WallTorch | Repeater | Comparator | Lamp | Bulb | Door | Trapdoor | Gate | Dispenser | Dropper | Crafter | Hopper | Piston | PoweredRail | Tnt | Note | Bell | BigDripleaf
    )
}

fn sloped(id: BlockId) -> bool {
    reg().get(id, "shape").is_some_and(|s| s.starts_with("ascending"))
}

/// 拉杆、按钮、绊线钩、避雷针贴着哪一格（朝外的反方向）。
fn attached_to(id: BlockId) -> usize {
    match reg().get(id, "face") {
        Some("floor") => DOWN,
        Some("ceiling") => UP,
        _ => opposite(facing_of(id)),
    }
}

impl Edits<'_> {
    /// 处理一格邻居更新。
    pub(crate) fn turn(&mut self, t: Turn) {
        if t.soft && hears_updates_only(kind(self.get(t.pos))) {
            return;
        }
        self.neighbor_changed(t.pos);
        // PistonHeadBlock.neighborChanged：转给底座
        let id = self.get(t.pos);
        if !t.soft && kind(id) == Kind::PistonHead {
            self.lv.updates.one(t.pos + vec(opposite(facing_of(id))));
        }
    }

    fn around_all(&mut self, p: IVec3, ds: &[usize]) {
        for &d in ds {
            self.lv.updates.around(p + vec(d));
        }
    }

    /// `DiodeBlock.updateNeighborsInFront`、`ObserverBlock.updateNeighborsInFront`。
    pub(crate) fn notify_front(&mut self, p: IVec3, id: BlockId) {
        let f = facing_of(id);
        let q = p + vec(opposite(f));
        self.lv.updates.one(q);
        self.lv.updates.around_except(q, f);
    }

    /// 自己周围，再加贴着的那一格周围。
    fn notify_with(&mut self, p: IVec3, d: usize) {
        self.lv.updates.around(p);
        self.lv.updates.around(p + vec(d));
    }

    /// `RedstoneWireBlock.updateNeighborsOfNeighboringWires`。
    fn notify_corners(&mut self, p: IVec3) {
        for d in HORIZONTAL {
            self.corner(p + vec(d));
        }
        for d in HORIZONTAL {
            let q = p + vec(d);
            let up = reg().state(self.get(q)).flag(flag::CONDUCTOR);
            self.corner(q + vec(if up { UP } else { DOWN }));
        }
    }

    fn corner(&mut self, p: IVec3) {
        if kind(self.get(p)) == Kind::Wire {
            self.lv.updates.around(p);
            self.around_all(p, &DIRECTIONS);
        }
    }

    /// `DefaultRedstoneWireEvaluator.updatePowerStrength`。`id` 是这一格原来的线（刚拆掉时那一格已经不是它了）。
    pub(crate) fn wire_strength(&mut self, p: IVec3, id: BlockId, placing: bool) {
        let want = self.wire_target(p);
        if num(id, "power") == want as u32 {
            return;
        }
        if self.get(p) == id {
            let powered = crate::place::with(id, "power", &want.to_string());
            self.put(p, powered);
            if placing {
                // 放下当场带电相当于内层 setBlock(…, 2)，不继承放置的标志和深度。
                self.shape_phases(p, id, powered, crate::behavior::UPDATE_CLIENTS, crate::behavior::UPDATE_LIMIT - 1);
            } else {
                // 平时只有功率变化，照旧只通知侦测器。
                for d in crate::place::UPDATE_ORDER {
                    let q = p + vec(d);
                    let n = self.get(q);
                    self.observe(q, n, opposite(d));
                }
            }
        }
        let mut all = [p; 7];
        for (i, d) in DIRECTIONS.into_iter().enumerate() {
            all[i + 1] = p + vec(d);
        }
        hash_order(&mut all);
        for q in all {
            self.lv.updates.around(q);
        }
    }

    /// `calculateTargetStrength`、`getIncomingWireSignal`。
    fn wire_target(&mut self, p: IVec3) -> u8 {
        self.lv.wires_off = true;
        let direct = self.signal(p);
        self.lv.wires_off = false;
        if direct == 15 {
            return 15;
        }
        let conducts = |q: IVec3| reg().state(self.get(q)).flag(flag::CONDUCTOR);
        let wire = |q: IVec3| {
            let n = self.get(q);
            if kind(n) == Kind::Wire { num(n, "power") as u8 } else { 0 }
        };
        let roof = conducts(p + vec(UP));
        let mut best = 0;
        for d in HORIZONTAL {
            let q = p + vec(d);
            best = best.max(wire(q));
            if !conducts(q) {
                best = best.max(wire(q + vec(DOWN)));
            } else if !roof {
                best = best.max(wire(q + vec(UP)));
            }
        }
        direct.max(best.saturating_sub(1))
    }

    /// 写进一格以后、通知六个邻居以前：原来的方块 `affectNeighborsAfterRemoval`，新方块 `onPlace`。
    pub(crate) fn notify_before(&mut self, p: IVec3, was: BlockId, id: BlockId) {
        let r = reg();
        if !r.same_block(was, id) {
            let pushed = self.set_flags & UPDATE_MOVE_BY_PISTON != 0;
            self.notify_removed(p, was, pushed);
        }
        match kind(id) {
            Kind::Wire if !r.same_block(was, id) => {
                self.wire_strength(p, id, true);
                self.around_all(p, &[UP, DOWN]);
                self.notify_corners(p);
            }
            Kind::Torch | Kind::WallTorch => self.around_all(p, &DIRECTIONS),
            Kind::Repeater | Kind::Comparator => self.notify_front(p, id),
            // 亮着放下来的侦测器（活塞推到位）没有排着的刻，灭掉
            Kind::Observer if !r.same_block(was, id) && on(id, "powered") && !self.lv.scheduled(p) => {
                let off = withb(id, "powered", false);
                self.put(p, off);
                self.notify_front(p, off);
            }
            // `ComposterBlock.onPlace`：装满了，过一秒熟
            Kind::Composter if num(id, "level") == 7 => self.lv.schedule(p, 20, 0, false),
            k if !covered(k) => self.notify_through(p, id),
            _ => {}
        }
    }

    pub(crate) fn notify_removed(&mut self, p: IVec3, was: BlockId, pushed: bool) {
        match kind(was) {
            Kind::Observer => {
                if on(was, "powered") && self.lv.scheduled(p) {
                    self.notify_front(p, was);
                }
            }
            Kind::Rod if on(was, "powered") => self.around_all(p, &[attached_to(was)]),
            Kind::Sculk | Kind::Calibrated if reg().is(was, "sculk_sensor_phase", "active") => self.notify_with(p, DOWN),
            _ if pushed => {}
            Kind::Wire => {
                self.around_all(p, &DIRECTIONS);
                self.wire_strength(p, was, false);
                self.notify_corners(p);
            }
            Kind::Torch | Kind::WallTorch => self.around_all(p, &DIRECTIONS),
            Kind::Repeater | Kind::Comparator => self.notify_front(p, was),
            Kind::Lever | Kind::Button | Kind::Hook if on(was, "powered") => self.notify_with(p, attached_to(was)),
            Kind::Plate if on(was, "powered") => self.notify_with(p, DOWN),
            Kind::Weighted if num(was, "power") > 0 => self.notify_with(p, DOWN),
            Kind::DetectorRail | Kind::PoweredRail => {
                if sloped(was) {
                    self.lv.updates.around(p + vec(UP));
                }
                self.notify_with(p, DOWN);
            }
            Kind::TrappedChest => self.notify_with(p, DOWN),
            k if !covered(k) => self.notify_through(p, was),
            _ => {}
        }
    }

    /// 通知六个邻居以后：同一个方块换了状态时，它自己的代码接着叫的 `updateNeighbours`。
    pub(crate) fn notify_after(&mut self, p: IVec3, was: BlockId, id: BlockId) {
        if !reg().same_block(was, id) {
            return;
        }
        let flipped = on(was, "powered") != on(id, "powered");
        match kind(id) {
            Kind::Lever | Kind::Button if flipped => self.notify_with(p, attached_to(id)),
            Kind::Hook if flipped || on(was, "attached") != on(id, "attached") => self.notify_with(p, attached_to(id)),
            Kind::Plate | Kind::Weighted => self.notify_with(p, DOWN),
            Kind::DetectorRail if flipped => self.notify_with(p, DOWN),
            Kind::PoweredRail if flipped => {
                self.lv.updates.around(p + vec(DOWN));
                if sloped(id) {
                    self.lv.updates.around(p + vec(UP));
                }
            }
            Kind::Rod if flipped => self.around_all(p, &[attached_to(id)]),
            Kind::Sculk | Kind::Calibrated if reg().get(was, "sculk_sensor_phase") != reg().get(id, "sculk_sensor_phase") => {
                if !reg().is(id, "sculk_sensor_phase", "inactive") {
                    self.notify_with(p, DOWN);
                }
            }
            _ => {}
        }
    }

    /// 老模块和模组的信号源没有逐个对照：强充能会透过实心方块传一格，那几格也通知到。
    fn notify_through(&mut self, p: IVec3, id: BlockId) {
        if !reg().state(id).flag(flag::SIGNAL_SOURCE) {
            return;
        }
        for d in ORDER {
            let q = p + vec(d);
            if reg().state(self.get(q)).flag(flag::CONDUCTOR) {
                self.lv.updates.around(q);
            }
        }
    }

    /// `ServerLevel.runBlockEvents`：活塞在这里动。没加载的留到下一刻。
    pub(crate) fn run_block_events(&mut self) {
        let mut later = Vec::new();
        while let Some(ev) = self.lv.block_events.pop_front() {
            if !self.loaded_at(ev.pos) {
                later.push(ev);
                continue;
            }
            let id = self.get(ev.pos);
            if reg().state(id).block == ev.block && kind(id) == Kind::Piston {
                self.piston_event(ev.pos, id, ev.what);
                self.flush();
            }
        }
        self.lv.block_events.extend(later);
    }

    /// `setBlock(p, id, flags)`。
    pub(crate) fn set_with(&mut self, p: IVec3, id: BlockId, flags: u32) {
        use crate::behavior::UPDATE_KNOWN_SHAPE;
        let keep = std::mem::replace(&mut self.set_flags, flags & !UPDATE_KNOWN_SHAPE);
        if flags & UPDATE_KNOWN_SHAPE == 0 {
            self.set(p, id);
        } else if self.height.contains(p.y) && self.get(p) != id {
            let was = self.get(p);
            self.changed(p, was, id);
        }
        self.set_flags = keep;
    }

    /// `setBlock(p, id, 2)`：形状更新照发，不发邻居更新。
    pub(crate) fn set_quietly(&mut self, p: IVec3, id: BlockId) {
        self.set_with(p, id, crate::behavior::UPDATE_ALL & !UPDATE_NEIGHBORS);
    }
}

/// 通知范围逐个照原版写了的信号源（[`Edits::notify_before`]）。
fn covered(k: Kind) -> bool {
    use Kind::*;
    matches!(
        k,
        Wire | Torch | WallTorch | Repeater | Comparator | Observer | Lever | Button | Plate | Weighted | DetectorRail | PoweredRail | Hook | Rod | Sculk | Calibrated | TrappedChest | RedstoneBlock | Daylight | Target
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(u: &mut Updates, mut on: impl FnMut(&mut Updates, IVec3)) -> Vec<IVec3> {
        let mut seen = Vec::new();
        while let Some(t) = u.next() {
            seen.push(t.pos);
            on(u, t.pos);
        }
        seen
    }

    /// 次序 W E 下 上 N S；处理一格时新排的先做完，再接着原来的；同一格不合并。
    #[test]
    fn updates_run_depth_first() {
        let mut u = Updates::default();
        u.around(IVec3::ZERO);
        u.one(IVec3::new(9, 9, 9));
        let extra = [IVec3::new(5, 0, 0), IVec3::new(6, 0, 0)];
        let got = all(&mut u, |u, p| {
            if p == IVec3::X {
                extra.iter().for_each(|&q| u.one(q));
                u.one(IVec3::NEG_X);
            }
        });
        let want = [IVec3::NEG_X, IVec3::X, extra[0], extra[1], IVec3::NEG_X, IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::new(9, 9, 9)];
        assert_eq!(got, want);
        u.around_except(IVec3::ZERO, W);
        assert_eq!(all(&mut u, |_, _| {}).len(), 5);
    }

    /// 停不下来的一串更新到上限就断。
    #[test]
    fn endless_updates_stop() {
        let mut u = Updates::default();
        u.one(IVec3::ZERO);
        let n = all(&mut u, |u, p| u.one(p)).len();
        assert_eq!(n, CHAIN as usize);
        u.one(IVec3::ZERO);
        assert_eq!(all(&mut u, |_, _| {}).len(), 1, "跑完以后重新数");
    }

    /// 用 JDK 的 `HashSet` 算过的次序：原点的线，桶号是 x、y×31、z×961 折出来的。
    #[test]
    fn hash_order_matches_java() {
        let set = |p: IVec3| {
            let mut v: Vec<IVec3> = std::iter::once(p).chain(DIRECTIONS.map(|d| p + vec(d))).collect();
            hash_order(&mut v);
            v.into_iter().map(|q| q - p).collect::<Vec<_>>()
        };
        assert_eq!(set(IVec3::ZERO), JAVA_AT_ORIGIN.map(IVec3::from));
        assert_eq!(set(IVec3::new(-7, 64, 130)), JAVA_ELSEWHERE.map(IVec3::from));
    }

    const JAVA_AT_ORIGIN: [[i32; 3]; 7] = [[0, 0, 0], [0, 0, -1], [-1, 0, 0], [0, 0, 1], [1, 0, 0], [0, -1, 0], [0, 1, 0]];
    const JAVA_ELSEWHERE: [[i32; 3]; 7] = [[0, 0, 0], [0, 1, 0], [0, 0, -1], [-1, 0, 0], [0, -1, 0], [0, 0, 1], [1, 0, 0]];
}
