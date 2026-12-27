//! 延迟补偿：生物前几刻的碰撞箱，按玩家画面上的那一刻取（openspec 变更 lag-compensation；原版没有）。

use glam::DVec3;
use sim::Aabb;
use sim::mob::Mobs;
use std::collections::{HashMap, VecDeque};
use std::time::Duration;

/// 留多少刻。
const KEEP: usize = 20;
const TICK_MS: f64 = 50.0;
/// 线路以外画面还晚几刻：在两刻之间插值最多一刻，收到以后等客户端自己走到下一刻最多一刻。
const SHOWN_LATE: f64 = 2.0;
/// 最多倒回几刻（250 毫秒）。
const LIMIT: f64 = 5.0;

/// 编号 → 碰撞箱，按编号排。
type Boxes = Vec<(u32, Aabb)>;

#[derive(Default)]
pub struct Past {
    /// (`Mobs::tick_count`, 走完那一刻的样子)，新的在后面。
    ticks: VecDeque<(u64, Boxes)>,
    /// 联机的玩家最多倒回几刻。不在里面的（单人）不倒回。
    late: HashMap<u32, f64>,
}

impl Past {
    /// 走完一刻记一次。
    pub fn record(&mut self, mobs: &Mobs) {
        let now = mobs.tick_count();
        // 整群换掉了，编号从头数
        if self.ticks.back().is_some_and(|t| t.0 > now) {
            self.ticks.clear();
        }
        let mut list = match self.ticks.back() {
            // 世界停着
            Some(t) if t.0 == now => self.ticks.pop_back(),
            _ if self.ticks.len() >= KEEP => self.ticks.pop_front(),
            _ => None,
        }
        .map_or_else(Vec::new, |t| t.1);
        list.clear();
        list.extend(mobs.list.iter().filter(|m| m.alive()).map(|m| (m.id, m.bbox())));
        list.sort_unstable_by_key(|m| m.0);
        self.ticks.push_back((now, list));
    }

    /// 联机的玩家各自的往返时间；没列出来的不倒回。
    pub fn set_rtt(&mut self, players: impl Iterator<Item = (u32, Duration)>) {
        self.late.clear();
        self.late.extend(players.map(|(who, rtt)| (who, (rtt.as_secs_f64() * 1000.0 / TICK_MS + SHOWN_LATE).min(LIMIT))));
    }

    /// 玩家 `who` 说画面上是第 `seen` 刻（带小数，0 = 没说）时各只生物在哪。太早的按上限算；None = 按现在的算。
    pub fn seen_by(&self, who: u32, seen: f64) -> Option<Then<'_>> {
        let late = *self.late.get(&who)?;
        let now = self.ticks.back()?.0 as f64;
        // 不是数的也过不去
        if !(seen > 0.0 && seen < now) {
            return None;
        }
        let at = seen.max(now - late);
        let i = self.ticks.iter().rposition(|t| t.0 as f64 <= at).unwrap_or(0);
        let from = &self.ticks[i];
        let to = self.ticks.get(i + 1).unwrap_or(from);
        let k = if to.0 > from.0 { ((at - from.0 as f64) / (to.0 - from.0) as f64).clamp(0.0, 1.0) } else { 0.0 };
        Some(Then { from: &from.1, to: &to.1, k })
    }
}

/// 过去的某一刻。
pub struct Then<'a> {
    from: &'a Boxes,
    to: &'a Boxes,
    k: f64,
}

impl Then<'_> {
    /// 那时还没有它时是 None。
    pub fn of(&self, id: u32) -> Option<Aabb> {
        let find = |list: &Boxes| list.binary_search_by_key(&id, |m| m.0).ok().map(|i| list[i].1);
        match (find(self.from), find(self.to)) {
            (Some(a), Some(b)) => {
                let mix = |a: DVec3, b: DVec3| a.lerp(b, self.k);
                Some(Aabb { min: mix(a.min, b.min), max: mix(a.max, b.max) })
            }
            (a, b) => a.or(b),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::mob::Kind;

    const WHO: u32 = 7;

    fn cow(mobs: &mut Mobs, x: f64) -> u32 {
        mobs.spawn(Kind::Cow, DVec3::new(x, 64.0, 0.0), false, false)
    }

    /// 第 1～`n` 刻，那只牛第 t 刻在 x = t。刻号由测试直接写进记录里：没有玩家时生物不走刻。
    fn walked(n: u64) -> (Past, u32) {
        let mut mobs = Mobs::new(1);
        let id = cow(&mut mobs, 0.0);
        let mut past = Past::default();
        for t in 1..=n {
            mobs.list[0].pos.x = t as f64;
            past.ticks.push_back((t, vec![(id, mobs.list[0].bbox())]));
        }
        (past, id)
    }

    fn x(past: &Past, id: u32, seen: f64) -> Option<f64> {
        past.seen_by(WHO, seen).map(|t| t.of(id).unwrap().center().x)
    }

    #[test]
    fn 插值和上限() {
        let (mut past, id) = walked(20);
        past.set_rtt([(WHO, Duration::from_millis(100))].into_iter());
        let near = |a: Option<f64>, b: f64| assert!((a.unwrap() - b).abs() < 1e-9, "{a:?} 应是 {b}");
        near(x(&past, id, 18.25), 18.25);
        // 100 毫秒 = 2 刻，加画面的 2 刻
        near(x(&past, id, 3.0), 16.0);
        past.set_rtt([(WHO, Duration::from_secs(9))].into_iter());
        near(x(&past, id, 3.0), 15.0);
        past.set_rtt([(WHO, Duration::ZERO)].into_iter());
        near(x(&past, id, 3.0), 18.0);
    }

    #[test]
    fn 按现在算的() {
        let (mut past, id) = walked(20);
        assert_eq!(x(&past, id, 18.0), None, "单人");
        past.set_rtt([(WHO, Duration::from_millis(100))].into_iter());
        for seen in [0.0, -1.0, 20.0, 1e9, f64::NAN, f64::INFINITY] {
            assert_eq!(x(&past, id, seen), None, "{seen}");
        }
        assert!(past.seen_by(WHO, 18.0).unwrap().of(id + 1).is_none());
    }

    #[test]
    fn 停着的时候不多记_换了一群从头记() {
        let mut mobs = Mobs::new(1);
        cow(&mut mobs, 0.0);
        let (mut past, _) = walked(30);
        past.record(&mobs);
        past.record(&mobs);
        assert_eq!(past.ticks.iter().map(|t| t.0).collect::<Vec<_>>(), [mobs.tick_count()]);
    }
}
