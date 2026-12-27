//! 定位栏上的路标（openspec 变更 net-dialogs-camera，design.md D4）。照 `ServerWaypointManager`、`WaypointTransmitter`
//! 的三种连接。谁收得到谁的在 `game::waypoint`，客户端的那一半在 `client/src/replica/waypoint.rs`。

use super::entity::{Class, wire};
use super::interest::Interest;
use game::Game;
use game::waypoint::Signal;
use glam::DVec3;
use protocol::codec::byte_buf_codecs::Either;
use protocol::game::scoreboard::{ClientboundTrackedWaypoint, WaypointIcon, WaypointOperation, WaypointTarget};
use protocol::{ConnectionHandle, Uuid};
use sim::commands::EntityId;
use sim::commands::display::FAR;
use std::collections::BTreeMap;
use std::mem::discriminant;
use world::Identifier;

/// 只给方向的，转过这么多弧度才更新（半度）。
const TURN: f32 = 0.008_726_646;

/// 他的定位栏上有哪些，各发过什么。
#[derive(Default)]
pub struct Seen(BTreeMap<u128, (WaypointIcon, WaypointTarget)>);

impl Seen {
    /// 收的人是 `game.id`。
    pub fn send(&mut self, game: &Game, to: &ConnectionHandle, near: &Interest) {
        let signals = game.signals();
        if signals.is_empty() && self.0.is_empty() {
            return;
        }
        let say = |operation, id: u128, icon: &WaypointIcon, target: &WaypointTarget| {
            let _ = to.send(ClientboundTrackedWaypoint { operation, id: Either::Left(Uuid(id)), icon: icon.clone(), target: target.clone() });
        };
        let drop = |id, icon: &WaypointIcon| say(WaypointOperation::Untrack, id, icon, &WaypointTarget::Empty);
        let mut old = std::mem::take(&mut self.0);
        for s in signals {
            let (id, icon, mut target) = (uuid(game, s.who), icon(&s), target(&s, game.player.pos, near));
            match old.remove(&id) {
                Some((i, was)) if i == icon && discriminant(&was) == discriminant(&target) => {
                    if moved(&was, &target) {
                        say(WaypointOperation::Update, id, &icon, &target);
                    } else {
                        // 记着发过的那个：慢慢转的方向攒够了要发
                        target = was;
                    }
                }
                was => {
                    if let Some((i, _)) = was {
                        drop(id, &i);
                    }
                    say(WaypointOperation::Track, id, &icon, &target);
                }
            }
            self.0.insert(id, (icon, target));
        }
        old.iter().for_each(|(id, (icon, _))| drop(*id, icon));
    }
}

fn moved(was: &WaypointTarget, now: &WaypointTarget) -> bool {
    match (was, now) {
        (WaypointTarget::Azimuth(a), WaypointTarget::Azimuth(b)) => (a - b).abs() > TURN,
        _ => was != now,
    }
}

/// 客户端知道它是哪个：和 `add_entity` 里给的一样。生物那里给的是线上编号。
fn uuid(game: &Game, who: EntityId) -> u128 {
    match who {
        EntityId::Player(n) => game.people().find(|p| p.id == n).map_or(0, |p| p.me.id()),
        EntityId::Mob(n) => wire(Class::Mob, n) as u128,
        EntityId::Item(_) | EntityId::Thing(_) => unreachable!("只有活物发信号"),
    }
}

fn icon(s: &Signal) -> WaypointIcon {
    let style = Identifier::try_parse(&s.style).unwrap_or_else(|| Identifier::of(world::id::MINECRAFT, "default").expect("合法的名字"));
    WaypointIcon { style, color: Some(s.color as i32) }
}

fn target(s: &Signal, me: DVec3, near: &Interest) -> WaypointTarget {
    let at = s.pos.floor().as_ivec3();
    if near.has_column((at.x >> 4, at.z >> 4)) {
        WaypointTarget::Position(at.to_array())
    } else if s.pos.distance(me) <= FAR {
        WaypointTarget::Chunk([at.x >> 4, at.z >> 4])
    } else {
        // (自己 − 对方) 顺时针转 90 度的方向，就是朝着它的偏航
        let d = me - s.pos;
        WaypointTarget::Azimuth(d.x.atan2(-d.z) as f32)
    }
}
