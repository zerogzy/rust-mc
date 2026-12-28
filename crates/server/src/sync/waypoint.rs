//! 定位栏上的路标（openspec 变更 net-dialogs-camera，design.md D4）。照 `ServerWaypointManager`、`WaypointTransmitter`
//! 的三种连接；挪动写得短是 openspec 变更 net-waypoint-slim。谁收得到谁的在 `game::waypoint`，客户端的那一半在
//! `client/src/replica/waypoint.rs`。

use super::entity::{Class, wire};
use super::interest::Interest;
use game::Game;
use game::waypoint::Signal;
use glam::DVec3;
use protocol::codec::byte_buf_codecs::Either;
use protocol::game::scoreboard::{ClientboundTrackedWaypoint, ClientboundWaypointMoves, WaypointIcon, WaypointMove, WaypointOperation, WaypointStep, WaypointTarget};
use protocol::{ConnectionHandle, Uuid};
use sim::attribute::WAYPOINT_RECEIVE_RANGE;
use sim::commands::EntityId;
use sim::commands::display::FAR;
use std::collections::BTreeMap;
use std::mem::discriminant;
use world::Identifier;

/// 只给方向的，转过这么多弧度才更新（半度）。
const TURN: f32 = 0.008_726_646;

/// 这一刻谁在发信号，按要发出去的样子备好。发给所有人之前算一次（openspec 变更 crowd-tick）。
pub struct Signals(Vec<(Signal, u128, WaypointIcon)>);

impl Signals {
    pub fn new(game: &Game) -> Self {
        let ready = |s: Signal| {
            let (id, icon) = (uuid(&s), icon(&s));
            (s, id, icon)
        };
        Self(game.signals().into_iter().map(ready).collect())
    }
}

/// 发过的一个。
struct Sent {
    slot: u32,
    icon: WaypointIcon,
    /// 客户端手里的就是它，下一次的差从它算。
    target: WaypointTarget,
}

/// 他的定位栏上有哪些，各发过什么。键是客户端认的 UUID。
#[derive(Default)]
pub struct Seen {
    sent: BTreeMap<u128, Sent>,
    /// 第几个编号有没有人用。
    slots: Vec<bool>,
}

impl Seen {
    /// 收的人是 `game.id`。
    pub fn send(&mut self, game: &Game, to: &ConnectionHandle, near: &Interest, signals: &Signals) {
        if signals.0.is_empty() && self.sent.is_empty() {
            return;
        }
        let receive = game.player.attribute_value(WAYPOINT_RECEIVE_RANGE);
        let his = signals.0.iter().filter(|s| game.hears(&s.0, receive));
        let now = his.map(|(s, id, icon)| (*id, icon.clone(), target(s, game.player.pos, near)));
        let (whole, moves) = self.diff(now);
        for p in whole {
            let _ = to.send(p);
        }
        if !moves.is_empty() {
            let _ = to.send(ClientboundWaypointMoves { moves });
        }
    }

    /// 这一刻他收得到的是 `now`：先发哪些整个的，再发哪些挪动。
    pub fn diff(&mut self, now: impl IntoIterator<Item = (u128, WaypointIcon, WaypointTarget)>) -> (Vec<ClientboundTrackedWaypoint>, Vec<WaypointMove>) {
        let (mut whole, mut moves) = (Vec::new(), Vec::new());
        let mut say = |operation, id, icon: &WaypointIcon, target: &WaypointTarget, slot| {
            whole.push(ClientboundTrackedWaypoint { operation, id: Either::Left(Uuid(id)), icon: icon.clone(), target: target.clone(), slot: Some(slot) });
        };
        let mut old = std::mem::take(&mut self.sent);
        // 这一刻腾出来的编号下一刻才给别人，一刻里一个编号只说一个路标
        let mut free = Vec::new();
        for (id, icon, mut target) in now {
            let slot = match old.remove(&id) {
                Some(was) if was.icon == icon && discriminant(&was.target) == discriminant(&target) => {
                    if moved(&was.target, &target) {
                        moves.extend(WaypointStep::between(&was.target, &target).map(|step| WaypointMove { slot: was.slot, step }));
                    } else {
                        // 记着发过的那个：慢慢转的方向攒够了要发
                        target = was.target;
                    }
                    was.slot
                }
                was => {
                    if let Some(was) = &was {
                        say(WaypointOperation::Untrack, id, &was.icon, &WaypointTarget::Empty, was.slot);
                    }
                    let slot = was.map_or_else(|| self.slot(), |w| w.slot);
                    say(WaypointOperation::Track, id, &icon, &target, slot);
                    slot
                }
            };
            free.extend(self.sent.insert(id, Sent { slot, icon, target }).map(|twice| twice.slot));
        }
        for (id, was) in old {
            say(WaypointOperation::Untrack, id, &was.icon, &WaypointTarget::Empty, was.slot);
            free.push(was.slot);
        }
        free.into_iter().for_each(|n| self.slots[n as usize] = false);
        (whole, moves)
    }

    /// 空着的最小的编号，占上。
    fn slot(&mut self) -> u32 {
        let n = self.slots.iter().position(|used| !used).unwrap_or(self.slots.len());
        if n == self.slots.len() {
            self.slots.push(true);
        }
        self.slots[n] = true;
        n as u32
    }
}

fn moved(was: &WaypointTarget, now: &WaypointTarget) -> bool {
    match (was, now) {
        (WaypointTarget::Azimuth(a), WaypointTarget::Azimuth(b)) => (a - b).abs() > TURN,
        _ => was != now,
    }
}

/// 客户端知道它是哪个：和 `add_entity` 里给的一样。生物那里给的是线上编号。
fn uuid(s: &Signal) -> u128 {
    match s.who {
        EntityId::Player(_) => s.uuid.unwrap_or(0),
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
