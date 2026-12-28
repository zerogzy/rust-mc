//! 定位栏上的路标的副本（openspec 变更 net-dialogs-camera，design.md D4）。照 `ClientWaypointManager`、`TrackedWaypoint`。
//! 画在 `gui/bars.rs`，服务端的那一半在 `server/src/sync/waypoint.rs`。

use super::Replica;
use glam::{DVec3, IVec3};
use protocol::codec::byte_buf_codecs::Either;
use protocol::game::scoreboard::{ClientboundTrackedWaypoint, ClientboundWaypointMoves, WaypointOperation, WaypointTarget};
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
        if let Some(p) = p.get::<ClientboundWaypointMoves>() {
            for m in &p.moves {
                // 手里没有的、种类对不上的不理，和 `Update` 一样
                if let Some(w) = self.list.iter_mut().find(|w| w.slot == Some(m.slot)) {
                    m.step.apply(&mut w.target);
                }
            }
            return true;
        }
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

/// 场景测试：路标的移动写得短（openspec 变更 net-waypoint-slim，`specs/net-view/spec.md`）。两端都在这里，包经过真的编码和解码。
#[cfg(test)]
mod tests {
    use super::*;
    use protocol::game::scoreboard::{WaypointIcon, WaypointMove, WaypointStep};
    use protocol::{AnyPacket, ConnectionProtocol, PacketFlow, ProtocolInfo, Protocols};
    use server::sync::waypoint::Seen;
    use std::collections::BTreeMap;
    use std::sync::Arc;

    type Mark = (u128, WaypointIcon, WaypointTarget);

    fn table() -> Arc<ProtocolInfo> {
        Protocols::game(Arc::default()).unwrap().get(ConnectionProtocol::Play, PacketFlow::Clientbound).bind(None)
    }

    fn icon(color: i32) -> WaypointIcon {
        WaypointIcon { style: world::Identifier::parse("minecraft:default").unwrap(), color: Some(color) }
    }

    /// 服务端走一刻，客户端收下；返回每个包多长。
    fn tick(info: &ProtocolInfo, server: &mut Seen, client: &mut Waypoints, now: &[Mark]) -> Vec<usize> {
        let (whole, moves) = server.diff(now.iter().cloned());
        let mut packets: Vec<AnyPacket> = whole.into_iter().map(|p| Arc::new(p) as AnyPacket).collect();
        if !moves.is_empty() {
            packets.push(Arc::new(ClientboundWaypointMoves { moves }));
        }
        let one = |p: AnyPacket| {
            let bytes = info.encode(&*p).unwrap();
            assert!(client.packet(&info.decode(&bytes).unwrap()));
            bytes.len()
        };
        packets.into_iter().map(one).collect()
    }

    /// 变更以前的 `Seen::send`，照抄：一个路标一个包，每次都写整个。
    #[derive(Default)]
    struct Before(BTreeMap<u128, (WaypointIcon, WaypointTarget)>);

    impl Before {
        fn diff(&mut self, now: &[Mark]) -> Vec<ClientboundTrackedWaypoint> {
            let mut out = Vec::new();
            let mut say = |operation, id: u128, icon: &WaypointIcon, target: &WaypointTarget| {
                out.push(ClientboundTrackedWaypoint { operation, id: Either::Left(Uuid(id)), icon: icon.clone(), target: target.clone(), slot: None });
            };
            let mut old = std::mem::take(&mut self.0);
            for (id, icon, target) in now.iter().cloned() {
                let mut target = target;
                match old.remove(&id) {
                    Some((i, was)) if i == icon && discriminant(&was) == discriminant(&target) => {
                        let moved = match (&was, &target) {
                            (WaypointTarget::Azimuth(a), WaypointTarget::Azimuth(b)) => (a - b).abs() > 0.008_726_646,
                            _ => was != target,
                        };
                        if moved {
                            say(WaypointOperation::Update, id, &icon, &target);
                        } else {
                            target = was;
                        }
                    }
                    was => {
                        if let Some((i, _)) = was {
                            say(WaypointOperation::Untrack, id, &i, &WaypointTarget::Empty);
                        }
                        say(WaypointOperation::Track, id, &icon, &target);
                    }
                }
                self.0.insert(id, (icon, target));
            }
            old.iter().for_each(|(id, (icon, _))| say(WaypointOperation::Untrack, *id, icon, &WaypointTarget::Empty));
            out
        }
    }

    /// 手里的路标，不看编号。
    fn held(w: &Waypoints) -> Vec<(Either<Uuid, String>, WaypointIcon, WaypointTarget)> {
        w.iter().map(|w| (w.id.clone(), w.icon.clone(), w.target.clone())).collect()
    }

    /// 固定的随机数（xorshift），每次跑都一样。
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 16) % n
        }

        fn coordinate(&mut self) -> i32 {
            match self.roll(8) {
                0 => i32::MIN,
                1 => i32::MAX,
                _ => self.roll(4000) as i32 - 2000,
            }
        }

        fn target(&mut self) -> WaypointTarget {
            match self.roll(4) {
                0 => WaypointTarget::Chunk([self.coordinate(), self.coordinate()]),
                1 => WaypointTarget::Azimuth(self.roll(6000) as f32 / 1000.0 - 3.0),
                _ => WaypointTarget::Position([self.coordinate(), self.coordinate(), self.coordinate()]),
            }
        }
    }

    // net-view / 路标的移动写得短 / 和发整个路标时一样
    #[test]
    fn 和发整个路标时一样() {
        let (info, mut dice) = (table(), Dice(0x9E37_79B9_7F4A_7C15));
        let (mut server, mut client) = (Seen::default(), Waypoints::default());
        let (mut before, mut old) = (Before::default(), Waypoints::default());
        let mut now: Vec<Mark> = Vec::new();
        // 出现、消失、换图标、挪一格、换个地方、转一点点、不动
        let mut happened = [0; 7];
        for t in 0..4000 {
            if now.len() < 40 && dice.roll(3) == 0 {
                now.push((t, icon(dice.roll(3) as i32), dice.target()));
                happened[0] += 1;
            }
            if !now.is_empty() && dice.roll(4) == 0 {
                now.remove(dice.roll(now.len() as u64) as usize);
                happened[1] += 1;
            }
            for (_, icon, target) in &mut now {
                let what = dice.roll(20);
                let slot = match (what, &mut *target) {
                    (0, _) => {
                        icon.color = Some(dice.roll(3) as i32);
                        2
                    }
                    (1, _) => {
                        *target = dice.target();
                        4
                    }
                    (2..8, WaypointTarget::Position(p)) => {
                        p.iter_mut().for_each(|p| *p = p.wrapping_add(dice.roll(3) as i32 - 1));
                        3
                    }
                    (2..8, WaypointTarget::Chunk(p)) => {
                        p.iter_mut().for_each(|p| *p = p.wrapping_add(dice.roll(3) as i32 - 1));
                        3
                    }
                    (2..14, WaypointTarget::Azimuth(a)) => {
                        *a += dice.roll(10) as f32 / 1000.0;
                        5
                    }
                    _ => 6,
                };
                happened[slot] += 1;
            }
            tick(&info, &mut server, &mut client, &now);
            before.diff(&now).iter().for_each(|p| old.apply(p));
            assert_eq!(held(&client), held(&old), "第 {t} 刻");
        }
        assert!(happened.iter().all(|n| *n > 200), "前提：每一种都常常发生，{happened:?}");
    }

    // net-view / 路标的移动写得短 / 走一格有多长
    #[test]
    fn 走一格有多长() {
        let info = table();
        let (mut server, mut client) = (Seen::default(), Waypoints::default());
        let (mut before, mut old) = (Before::default(), Waypoints::default());
        let id = |n: u128| 0x1234_5678_9abc_4def_8123_4567_0000_0000 + n;
        let mut now: Vec<Mark> = (0..99).map(|n| (id(n), icon(0xff_8800), WaypointTarget::Position([n as i32, 70, -300]))).collect();
        assert_eq!(tick(&info, &mut server, &mut client, &now).len(), 99, "前提：都是新的");
        before.diff(&now).iter().for_each(|p| old.apply(p));
        for (_, _, target) in now.iter_mut().step_by(4).take(24) {
            let WaypointTarget::Position(p) = target else { unreachable!() };
            (p[0], p[1]) = (p[0] + 1, p[1] - 1);
        }
        let sizes = tick(&info, &mut server, &mut client, &now);
        let whole: Vec<usize> = before.diff(&now).iter().map(|p| info.encode(p).unwrap().len()).collect();
        assert_eq!(whole.len(), 24);
        assert!(whole.iter().sum::<usize>() > 1000, "{whole:?}");
        assert_eq!(sizes.len(), 1);
        assert!(sizes[0] <= 52, "{sizes:?}");
    }

    // net-view / 路标的移动写得短 / 编号腾出来再用
    #[test]
    fn 编号腾出来再用() {
        let info = table();
        let (mut server, mut client) = (Seen::default(), Waypoints::default());
        let mark = |id, x| (id, icon(0), WaypointTarget::Position([x, 0, 0]));
        let slots = |c: &Waypoints| c.iter().map(|w| w.slot).collect::<Vec<_>>();
        for now in [&[mark(1, 0), mark(2, 100), mark(3, 200)][..], &[mark(2, 100), mark(3, 200)]] {
            tick(&info, &mut server, &mut client, now);
        }
        assert_eq!(slots(&client), [Some(1), Some(2)]);
        tick(&info, &mut server, &mut client, &[mark(2, 100), mark(3, 200), mark(4, 300)]);
        assert_eq!(slots(&client), [Some(1), Some(2), Some(0)], "用腾出来的");
        tick(&info, &mut server, &mut client, &[mark(2, 100), mark(3, 200), mark(4, 301)]);
        assert_eq!(held(&client), [mark(2, 100), mark(3, 200), mark(4, 301)].map(|(id, i, t)| (Either::Left(Uuid(id)), i, t)));
    }

    // net-view / 路标的移动写得短 / 对不上的不理
    #[test]
    fn 对不上的不理() {
        let info = table();
        let (mut server, mut client) = (Seen::default(), Waypoints::default());
        tick(&info, &mut server, &mut client, &[(1, icon(0), WaypointTarget::Position([5, 6, 7]))]);
        let was = held(&client);
        let mut say = |slot, step| {
            let bytes = info.encode(&ClientboundWaypointMoves { moves: vec![WaypointMove { slot, step }] }).unwrap();
            assert!(client.packet(&info.decode(&bytes).unwrap()));
            held(&client)
        };
        assert_eq!(say(1, WaypointStep::Position([1, 0, 0])), was, "没有这个编号");
        assert_eq!(say(0, WaypointStep::Chunk([1, 0])), was, "种类对不上");
        assert_ne!(say(0, WaypointStep::Position([1, 0, 0])), was, "前提：对得上的会挪");
    }
}
