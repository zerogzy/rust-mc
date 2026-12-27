//! 一个人收得到哪些实体、隔几刻收一次位置（openspec 变更 interest-management）。照 26.3 `ChunkMap.TrackedEntity.updatePlayer`
//! 和 `EntityType` 的 `clientTrackingRange`、`updateInterval`。

use super::chunk;
use super::flight::Flight;
use glam::DVec3;
use sim::mob::Kind;

/// 跟踪范围，单位是区块。
pub const PLAYER: i32 = 32;
pub const DROP: i32 = 6;
pub const SHOT: i32 = 4;
/// 隔几刻发一次位置。掉落物和飞着的客户端自己算，见 [`super::flight`]。
pub const MOB_EVERY: u32 = 3;
pub const PLAYER_EVERY: u32 = 2;
/// 给 `Track::follow`：每刻都发。
pub(super) const EACH: (u32, bool) = (1, false);

/// 生物的范围。没有原版对应的照大多数动物。
pub fn mob(kind: Kind) -> i32 {
    match kind {
        Kind::Fox | Kind::Cat | Kind::Bee => 8,
        _ => 10,
    }
}

struct Near<'a> {
    at: DVec3,
    /// `entity-broadcast-range-percentage`。
    percent: i32,
    chunk: &'a chunk::Seen,
    flight: &'a Flight,
}

/// 不限（单人）时什么都看得见、每刻都发。
pub struct Interest<'a>(Option<Near<'a>>);

impl<'a> Interest<'a> {
    /// `percent` 是 None 就不限。`at` = 收的人在哪。
    pub(super) fn new(percent: Option<i32>, at: DVec3, chunk: &'a chunk::Seen, flight: &'a Flight) -> Self {
        Self(percent.map(|percent| Near { at, percent, chunk, flight }))
    }

    /// 掉落物和飞着的让客户端自己走时，对不对得上看这里；不限的每刻都发，是 None。
    pub(super) fn flight(&self) -> Option<&'a Flight> {
        self.0.as_ref().map(|n| n.flight)
    }

    /// 在 `pos` 的、跟踪范围是 `range` 个区块的实体发不发给他。高度不算。
    pub(super) fn sees(&self, range: i32, pos: DVec3) -> bool {
        let Some(n) = &self.0 else { return true };
        let Some(view) = n.chunk.radius() else { return false };
        let reach = (range * 16 * n.percent / 100).min(view * 16) as f64;
        let column = ((pos.x.floor() as i32) >> 4, (pos.z.floor() as i32) >> 4);
        (pos - n.at).with_y(0.0).length_squared() <= reach * reach && n.chunk.sender.sent(column)
    }

    /// 这一列他那边有没有。
    pub(super) fn has_column(&self, column: (i32, i32)) -> bool {
        self.0.as_ref().is_none_or(|n| n.chunk.sender.sent(column))
    }

    pub(super) fn every(&self, ticks: u32) -> u32 {
        if self.0.is_some() { ticks } else { 1 }
    }
}
