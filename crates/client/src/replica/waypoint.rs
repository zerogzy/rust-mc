//! 定位栏上的路标的副本（openspec 变更 net-dialogs-camera，design.md D4）。照 `ClientWaypointManager`、`TrackedWaypoint`。
//! 画在 `gui/bars.rs`，服务端的那一半在 `server/src/sync/waypoint.rs`。

use super::Replica;
use glam::{DVec3, IVec3};
use protocol::codec::byte_buf_codecs::Either;
use protocol::game::scoreboard::{ClientboundTrackedWaypoint, WaypointOperation, WaypointTarget};
use protocol::{Received, Uuid};
use server::sync::entity::who;
use sim::commands::EntityId;
use sim::commands::display::{FAR, bright};
use std::mem::discriminant;

#[derive(Default)]
pub struct Waypoints {
    list: Vec<ClientboundTrackedWaypoint>,
}

impl Waypoints {
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ClientboundTrackedWaypoint> {
        self.list.iter()
    }

    /// 是这一类的包就收下。
    pub fn packet(&mut self, p: &Received) -> bool {
        let Some(p) = p.get::<ClientboundTrackedWaypoint>() else { return false };
        self.apply(p);
        true
    }

    pub fn apply(&mut self, p: &ClientboundTrackedWaypoint) {
        let at = self.list.iter().position(|w| w.id == p.id);
        match (&p.operation, at) {
            (WaypointOperation::Track, Some(i)) => self.list[i] = p.clone(),
            (WaypointOperation::Track, None) => self.list.push(p.clone()),
            (WaypointOperation::Untrack, Some(i)) => _ = self.list.remove(i),
            // 换不了种类，图标也不跟着变（`TrackedWaypoint.update`）
            (WaypointOperation::Update, Some(i)) if discriminant(&self.list[i].target) == discriminant(&p.target) => self.list[i].target = p.target.clone(),
            (WaypointOperation::Update | WaypointOperation::Untrack, _) => {}
        }
    }
}

/// 路标的颜色：没给就按编号的散列算（`LocatorBar.extractRenderState`）。
pub fn color(w: &ClientboundTrackedWaypoint) -> u32 {
    let hash = || match &w.id {
        // `UUID.hashCode`、`String.hashCode`
        Either::Left(u) => [96, 64, 32, 0].iter().fold(0, |h, s| h ^ (u.0 >> s) as u32),
        Either::Right(name) => name.encode_utf16().fold(0u32, |h, c| h.wrapping_mul(31).wrapping_add(c as u32)),
    };
    w.icon.color.map_or_else(|| bright(hash() & 0xFF_FFFF), |c| c as u32 & 0xFF_FFFF)
}

impl Replica {
    /// 路标说的是哪个实体；手里没有这个玩家是 None。
    pub fn marked(&self, id: &Either<Uuid, String>) -> Option<EntityId> {
        let Either::Left(id) = id else { return None };
        // 生物的编号是 `add_entity` 里给的，就是线上编号
        let person = self.entities.people.list().iter().find(|p| p.uuid == *id).map(|p| EntityId::Player(p.id));
        person.or_else(|| who(i32::try_from(id.0).ok()?).filter(|w| matches!(w, EntityId::Mob(_))))
    }

    /// 路标这一帧在哪、多远：(给 `bearing` 的点, 距离)；`eye` 是镜头，`body` 是看的那个实体的脚。什么也不知道的不画。
    pub fn place(&self, w: &ClientboundTrackedWaypoint, eye: DVec3, body: DVec3, pt: f64) -> Option<(DVec3, f64)> {
        // 只认方向的放到很远，`bearing` 就只看地平线
        let horizon = |d: DVec3| eye + d.with_y(0.0).normalize_or_zero() * FAR * 2.0;
        let middle = |[x, z]: [i32; 2], y: f64| DVec3::new((x * 16 + 8) as f64 + 0.5, y.floor() + 0.5, (z * 16 + 8) as f64 + 0.5);
        Some(match w.target {
            WaypointTarget::Empty => return None,
            WaypointTarget::Position(p) => {
                let cell = IVec3::from(p);
                let centre = cell.as_dvec3() + 0.5;
                let near = |g: &super::entity::Gaze| (g.now.floor().as_ivec3() - cell).abs().element_sum() <= 3;
                let at = self.marked(&w.id).and_then(|id| self.entities.gaze(id, pt)).filter(near).map_or(centre, |g| g.eye);
                // 方块位置是投影到画面上的，多远都一样；拉近一点，不让 `bearing` 当成只有方向的
                let d = at - eye;
                (eye + d.clamp_length_max(FAR / 2.0), centre.distance(body))
            }
            WaypointTarget::Chunk(c) => (horizon(middle(c, eye.y) - eye), middle(c, body.y).distance(body)),
            WaypointTarget::Azimuth(a) => {
                let (sin, cos) = (a as f64).sin_cos();
                (horizon(DVec3::new(-sin, 0.0, cos)), f64::INFINITY)
            }
        })
    }
}
