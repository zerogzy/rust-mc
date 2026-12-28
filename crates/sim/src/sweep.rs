//! 每刻把各个玩家周围的列走一遍：随机刻、降水（openspec 变更 parallel-tick D2～D4）。
//!
//! 人多时一刻有几万列，绝大多数什么也不会发生，时间全花在等内存上。所以分两步：
//!
//! 1. **看**：几条线程各看一批列，只读世界，挑出可能有事的。
//! 2. **做**：可能有事的在一条线程上照固定的先后一列一列做，和从头到尾只有一条线程时是同一段代码。
//!
//! 每列的随机数由这一趟的起点和列的坐标现算（[`column_dice`]），和别的列先做后做、有几条线程都没有关系。
//! 看的那一步说"没事"的列，要是它或者它旁边在这一趟里先被改过，照样做一遍（[`Edits::sweep`]）。于是结果和
//! 每一列都老老实实做一遍完全相同，看的那一步只是省时间。

use crate::level::Level;
use crate::place::Edits;
use glam::IVec3;
use std::collections::BTreeSet;
use std::sync::Arc;

/// 列的坐标。
pub type Column = (i32, i32);

/// 先找好几列再看。哈希表一次一次等内存，几十次一起查就不用排队（openspec 变更 crowd-tick）。
const AHEAD: usize = 64;

/// 这一趟从 `base` 开始时，这一列的随机数从哪开始（[`crate::level::roll`] 的状态，不能是 0）。
pub fn column_dice(base: u64, (x, z): Column) -> u64 {
    // SplitMix64 的收尾：坐标只差一点，出来的也完全不同
    let mut h = base ^ (x as u32 as u64) << 32 ^ z as u32 as u64;
    h = h.wrapping_add(0x9E37_79B9_7F4A_7C15);
    h = (h ^ h >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h = (h ^ h >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    (h ^ h >> 31).max(1)
}

/// 排在第几：(第几个中心, dz, dx)。强制加载的排在所有中心后面：(中心的个数, 第几个, 0)。
type Turn = (u32, i32, i32);

/// 一趟要走哪些列：几个中心周围 `radius` 列的并集，每列一次，先走第一个中心的方块范围，再走第二个里没走过的；
/// 最后是别处强制加载的。
pub(crate) struct Route {
    centers: Vec<Column>,
    radius: i32,
    far: Vec<Column>,
}

impl Route {
    /// `centers` = 各个中心在哪一格。
    pub(crate) fn new(centers: &[IVec3], radius: i32, forced: impl Iterator<Item = Column>) -> Route {
        let mut r = Route { centers: centers.iter().map(|c| (c.x >> 4, c.z >> 4)).collect(), radius, far: Vec::new() };
        r.far = forced.filter(|&k| r.owner(k).is_none()).collect();
        r
    }

    fn covers(&self, c: Column, (x, z): Column) -> bool {
        (c.0 - x).abs() <= self.radius && (c.1 - z).abs() <= self.radius
    }

    /// 第一个够得着这一列的中心。
    fn owner(&self, k: Column) -> Option<usize> {
        self.centers.iter().position(|&c| self.covers(c, k))
    }

    /// 全部要走的分成一行一行，按先后：一个中心的一行，或者一个强制加载的。
    fn rows(&self) -> Vec<(u32, i32)> {
        let lines = (0..self.centers.len() as u32).flat_map(|n| (-self.radius..=self.radius).map(move |dz| (n, dz)));
        lines.chain((0..self.far.len()).map(|i| (self.centers.len() as u32, i as i32))).collect()
    }

    /// 一个中心的一行有几列。
    fn width(&self) -> usize {
        (2 * self.radius + 1).max(1) as usize
    }

    /// 一行里要走的，按先后。
    fn row(&self, (n, dz): (u32, i32)) -> impl Iterator<Item = Turn> {
        let (before, dx) = match self.centers.get(n as usize) {
            Some(c) => {
                let near = |o: &&Column| (o.0 - c.0).abs() <= self.radius * 2 && (o.1 - c.1 - dz).abs() <= self.radius;
                // 只有够得着这一行的才要逐列比，人散开时一个都没有
                let before: Vec<Column> = self.centers[..n as usize].iter().filter(near).copied().collect();
                (before, -self.radius..=self.radius)
            }
            None => (Vec::new(), 0..=0),
        };
        dx.map(move |dx| (n, dz, dx)).filter(move |&t| !before.iter().any(|&o| self.covers(o, self.at(t))))
    }

    fn at(&self, (n, dz, dx): Turn) -> Column {
        match self.centers.get(n as usize) {
            Some(c) => (c.0 + dx, c.1 + dz),
            None => self.far[dz as usize],
        }
    }

    /// 这一列排在第几；这一趟不走它是 None。
    fn turn(&self, k: Column) -> Option<Turn> {
        match self.owner(k) {
            Some(n) => Some((n as u32, k.1 - self.centers[n].1, k.0 - self.centers[n].0)),
            None => self.far.iter().position(|&f| f == k).map(|i| (self.centers.len() as u32, i as i32, 0)),
        }
    }

    #[cfg(test)]
    pub(crate) fn columns(&self) -> Vec<Column> {
        self.rows().into_iter().flat_map(|r| self.row(r)).map(|t| self.at(t)).collect()
    }
}

/// 改了这一格，看过哪几列的结论就不能用了：看的时候最多往旁边看一格。
fn around(p: IVec3) -> impl Iterator<Item = Column> {
    let [x0, x1, z0, z1] = [p.x - 1, p.x + 1, p.z - 1, p.z + 1].map(|v| v >> 4);
    (x0..=x1).flat_map(move |x| (z0..=z1).map(move |z| (x, z)))
}

/// 几条线程、多少列才值得分出去。
#[derive(Clone)]
pub struct Threads {
    pub pools: Arc<jobs::Pools>,
    /// 一趟少于这么多列就在自己这条线程上看：分出去再等回来比看完还慢。
    pub alone: usize,
    /// 一条线程一次看几行（[`Route::rows`]）。
    pub batch: usize,
    /// 少于这么多人，发给他们的东西就在自己这条线程上比。
    pub crowd: usize,
}

impl Threads {
    pub fn new(pools: Arc<jobs::Pools>) -> Threads {
        // 一个人视距 10 是 441 列，一行 21 列
        Threads { pools, alone: 1024, batch: 12, crowd: 8 }
    }
}

/// 一批列看下来的结果。
struct Batch<T> {
    /// 有得走的列和给它找来的东西，照先后。
    found: Vec<(Turn, T)>,
    /// `found` 里可能有事的是第几个。
    busy: Vec<u32>,
}

impl Edits<'_> {
    /// 照 `route` 走一趟。
    ///
    /// - `look(列)`：把要看的找来，每列只找一次。None = 这一列没有要走的，后面都不管它。
    /// - `idle(列, 找来的, 随机数, 细看)`：这一列肯定没事——什么都不改、不出事件、不调处理器。`细看` = 正分给几条线程看，
    ///   多读几格换后面少做一列是划算的；只有一条线程时读两遍不划算，粗看一眼就行。最多往旁边看一格。
    /// - `act(列, 找来的)`：做一列，做的时候 [`Level::random`] 就是这一列的随机数。
    ///
    /// 前两个在别的线程上跑，只能读世界。
    pub(crate) fn sweep<T: Copy + Send>(
        &mut self,
        route: &Route,
        look: impl Fn(Column) -> Option<T> + Sync,
        idle: impl Fn(Column, T, u64, bool) -> bool + Sync,
        mut act: impl FnMut(&mut Self, Column, T),
    ) {
        let base = self.lv.sweep_base();
        let rows = route.rows();
        let judge = |part: &[(u32, i32)], deep: bool| {
            let mut out = Batch { found: Vec::with_capacity(part.len() * route.width()), busy: Vec::new() };
            let mut turns = part.iter().flat_map(|&r| route.row(r)).peekable();
            while turns.peek().is_some() {
                let from = out.found.len();
                out.found.extend(turns.by_ref().take(AHEAD).filter_map(|t| Some((t, look(route.at(t))?))));
                for (i, &(t, l)) in out.found.iter().enumerate().skip(from) {
                    let k = route.at(t);
                    if !idle(k, l, column_dice(base, k), deep) {
                        out.busy.push(i as u32);
                    }
                }
            }
            out
        };
        let mut batches: Vec<Batch<T>> = match &self.lv.threads {
            Some(t) if rows.len() * route.width() >= t.alone => t.pools.fast_map(&rows, t.batch, |part| judge(part, true)),
            _ => vec![judge(&rows, false)],
        };
        // 空的夹在中间，下面就不能按先后折半找
        batches.retain(|b| !b.found.is_empty());
        let find = |t: Turn| -> Option<T> {
            let b = batches.partition_point(|b| b.found.last().is_some_and(|l| l.0 < t));
            let found = &batches.get(b)?.found;
            found.binary_search_by_key(&t, |f| f.0).ok().map(|i| found[i].1)
        };
        let mut busy = batches.iter().flat_map(|b| b.busy.iter().map(|&i| b.found[i as usize])).peekable();
        // 这一刻里先改过的（计划刻和随机刻是同一批改动），看的时候不知道
        let mut again: BTreeSet<Turn> = BTreeSet::new();
        let mut seen = 0;
        let mut last: Option<Turn> = None;
        let keep = *self.lv.dice();
        loop {
            // 绝大多数改动挨在一起，同一列的不用反复找
            let mut same: Option<Column> = None;
            for &p in &self.touched()[seen..] {
                let inside = (1..15).contains(&(p.x & 15)) && (1..15).contains(&(p.z & 15));
                if inside && same == Some((p.x >> 4, p.z >> 4)) {
                    continue;
                }
                same = inside.then_some((p.x >> 4, p.z >> 4));
                again.extend(around(p).filter_map(|k| route.turn(k)).filter(|&t| last.is_none_or(|l| t > l)));
            }
            seen = self.touched().len();
            let (turn, l) = match (busy.peek().map(|b| b.0), again.first().copied()) {
                (Some(b), a) if a.is_none_or(|a| b <= a) => {
                    again.remove(&b);
                    busy.next().expect("刚看过有")
                }
                (_, Some(a)) => {
                    again.remove(&a);
                    let Some(l) = find(a) else { continue };
                    (a, l)
                }
                _ => break,
            };
            last = Some(turn);
            let k = route.at(turn);
            *self.lv.dice() = column_dice(base, k);
            act(self, k, l);
        }
        *self.lv.dice() = keep;
        self.flush();
    }
}

impl Level {
    /// 接下来那一趟（[`Edits::sweep`]）每列的随机数从哪开始：测试照定义自己走一遍时用，会用掉两个随机数，和真的走一趟一样多。
    pub fn sweep_base(&mut self) -> u64 {
        (self.random() as u64) << 32 | self.random() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // crowd-tick / 随机刻的先后不变：几个人的范围叠着、只挨着、离得远，走的列和先后都照定义
    #[test]
    fn columns_follow_the_definition() {
        let radius = 3;
        let at = |x: i32, z: i32| IVec3::new(x * 16 + 5, 64, z * 16 + 9);
        // 叠着、同一列、刚好叠一列（隔 6）、刚好不叠（隔 7）、远处、负的
        let centers = [at(0, 0), at(2, -1), at(2, -1), at(-6, 0), at(0, 7), at(500, -300), at(-3, -4)];
        let mut want: Vec<Column> = Vec::new();
        for c in &centers {
            for dz in -radius..=radius {
                for dx in -radius..=radius {
                    let k = ((c.x >> 4) + dx, (c.z >> 4) + dz);
                    if !want.contains(&k) {
                        want.push(k);
                    }
                }
            }
        }
        // 强制加载的：在范围里的不再走一次
        let route = Route::new(&centers, radius, [(1, 1), (90, 90), (-80, 7)].into_iter());
        want.extend([(90, 90), (-80, 7)]);
        assert_eq!(route.columns(), want);
        // 由列找回先后
        let turns: Vec<Turn> = route.rows().into_iter().flat_map(|r| route.row(r)).collect();
        assert!(turns.is_sorted(), "先后就是大小");
        assert_eq!(want.iter().map(|&k| route.turn(k).unwrap()).collect::<Vec<_>>(), turns);
        assert_eq!(route.turn((60, 60)), None);
    }
}
