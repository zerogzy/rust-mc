//! 场景测试：自己的移动在客户端算，经连接报给服务端（openspec 变更 prediction-move，`specs/player-movement/spec.md`）。
//! 只看服务端怎么检查的在 `crates/game/tests/scenario/player_movement.rs`。

use crate::replica::position::Position;
use crate::testkit::Flat;
use game::{Game, NoHost};
use glam::DVec3;
use protocol::game::player::{Input, ServerboundWalk};
use protocol::{ClientConnection, ClientEvent, GameProfile, Received, ServerEvent};
use server::level_server::{EmbeddedHooks, Server};
use sim::player::{GameMode, Keys, Options, Player};
use world::STONE;

pub(crate) struct Pair {
    g: Game,
    server: Server,
    /// 服务端的世界，客户端的拿来对着算（方块一样）。
    w: Flat,
    pub(crate) conn: ClientConnection,
    me: Player,
    position: Position,
    /// 收到几次 `player_position`。
    corrected: usize,
    pub(crate) lost: bool,
}

impl Pair {
    pub(crate) fn new(pos: DVec3, w: Flat) -> Pair {
        let mut g = Game::new(pos, GameMode::Survival);
        g.player.on_ground = true;
        g.spawned = true;
        g.walks = Some(Default::default());
        let (server, conn) = Server::embedded(GameProfile::offline("Player")).expect("内嵌的服务端应建得起来");
        let mut s = Pair { g, server, w, conn, me: Player::new(DVec3::ZERO, GameMode::Survival), position: Position::default(), corrected: 0, lost: false };
        s.serve();
        assert_eq!((s.me.pos, s.corrected), (pos, 1), "进来先放到服务端说的地方");
        s.me.on_ground = true;
        s
    }

    /// 服务端一刻，发来的客户端照做。
    pub(crate) fn serve(&mut self) {
        self.conn.tick(&mut ());
        for e in self.server.receive(&mut self.g, &mut EmbeddedHooks) {
            if let ServerEvent::Packet { connection, packet } = e {
                self.server.walked(&mut self.g, &connection, &packet);
            }
        }
        self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        self.server.send(&mut self.g);
        self.server.send_positions(&mut self.g);
        self.conn.tick(&mut ());
        let mut got: (Vec<Received>, bool) = Default::default();
        self.conn.process(&mut got, |got, e| match e {
            ClientEvent::Packet(p) => got.0.push(p),
            ClientEvent::Bundle(all) => got.0.extend(all),
            ClientEvent::Disconnected { .. } => got.1 = true,
            _ => {}
        });
        self.lost |= got.1;
        for p in &got.0 {
            self.position.packet(p);
        }
        for accept in self.position.place(&mut self.me) {
            self.conn.send(accept).expect("回执发得出去");
            self.corrected += 1;
        }
    }

    fn tick(&mut self, keys: Keys) {
        self.me.tick(&self.w, keys, &Options::default());
        for c in self.position.commands(&self.me) {
            self.conn.send(c).expect("疾跑发得出去");
        }
        if let Some(w) = self.position.walk(&self.me, keys) {
            self.conn.send(w).expect("位置发得出去");
        }
        self.serve();
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

// player-movement / 服务端转头 / 骑着也转，相对轴按客户端收到时的朝向算
#[test]
fn 骑着也转头() {
    use sim::hooks::command::PermissionLevel;
    let mut s = Pair::new(FEET, Flat::default());
    let cow = s.g.mobs.spawn(sim::mob::Kind::Cow, FEET, false, false);
    s.g.ride = Some(cow);
    s.serve();
    assert_eq!(s.g.ride, Some(cow), "前提：坐稳了");
    let out = s.g.execute("rotate @s ~370 ~110", PermissionLevel::Gamemasters, &mut s.w);
    assert!(out.error.is_none(), "{:?}", out.error);
    (s.me.y_rot, s.me.x_rot) = (30.0, -40.0);
    s.serve();
    assert_eq!(s.g.ride, Some(cow));
    assert_eq!((s.me.y_rot, s.me.x_rot), (400.0, 70.0));
    assert_eq!((s.me.pos, s.corrected), (FEET, 1));
    let report = s.position.walk(&s.me, Keys::default()).expect("转了要报");
    assert_eq!((report.y_rot, report.x_rot), (400.0, 70.0));
    s.conn.send(report).unwrap();
    s.serve();
    assert_eq!((s.g.player.y_rot, s.g.player.x_rot), (400.0, 70.0));
}

// player-movement / 服务端转头 / 相对角相减或相加溢出也不回报无穷
#[test]
fn 相对角溢出不回报无穷() {
    use sim::hooks::command::PermissionLevel;
    for (was, here) in [(-2e38_f32, 0.0), (0.0, 2e38_f32)] {
        let mut s = Pair::new(FEET, Flat::default());
        s.g.player.y_rot = was;
        s.me.y_rot = here;
        let out = s.g.execute("execute rotated 0 0 run rotate @s ~200000000000000000000000000000000000000 15", PermissionLevel::Gamemasters, &mut s.w);
        assert!(out.error.is_none(), "{:?}", out.error);
        let want = if was == 0.0 { 2e38_f32 } else { was };
        assert_eq!(s.g.player.y_rot, want);
        let rotations = &s.g.walks.as_ref().unwrap().rotations;
        assert!(matches!(rotations[..], [(0, sim::commands::Rotation::Angles(t))] if t.0[0] == (true, want - was)));
        s.serve();
        assert!(s.me.y_rot.is_finite());
        assert_eq!(s.me.y_rot, here);
        assert_eq!(s.me.x_rot, 15.0);
        s.tick(Keys::default());
        assert!(!s.lost);
    }
}

// player-movement / 服务端转头 / 转向和传送按命令先后生效
#[test]
fn 转向和传送按命令先后生效() {
    use sim::hooks::command::PermissionLevel;
    let mut s = Pair::new(FEET, Flat::default());
    for cmd in ["rotate @s 10 20", "tp @s 3.5 64 0.5 ~5 ~10", "rotate @s ~20 -15"] {
        let out = s.g.execute(cmd, PermissionLevel::Gamemasters, &mut s.w);
        assert!(out.error.is_none(), "{cmd}：{:?}", out.error);
    }
    s.serve();
    assert_eq!(s.me.pos, FEET + DVec3::X * 3.0);
    assert_eq!((s.me.y_rot, s.me.x_rot), (35.0, -15.0));
    assert_eq!(s.corrected, 2);
    let out = s.g.execute("rotate @s facing 3.5 64 10.5", PermissionLevel::Gamemasters, &mut s.w);
    assert!(out.error.is_none(), "{:?}", out.error);
    s.me.pos.x += 10.0;
    s.serve();
    assert_eq!((s.me.y_rot, s.me.x_rot), (45.0, 0.0));
    assert_eq!(s.corrected, 2);
}

// player-movement / 移动由客户端算 / 走一段两边一样
#[test]
fn 走一段两边一样() {
    let mut s = Pair::new(FEET, Flat::default());
    // 一直往一边转，会绕回起点附近，所以看最远到过哪
    let mut far = 0.0f64;
    for t in 0..100 {
        s.me.y_rot += if t % 10 < 5 { 9.0 } else { 0.0 };
        s.tick(Keys { forward: true, sprint: true, jump: t % 20 < 3, shift: t > 80, ..Default::default() });
        let (a, b) = (&s.me, &s.g.player);
        assert_eq!((a.pos, a.y_rot, a.on_ground, a.sprinting, a.pose), (b.pos, b.y_rot, b.on_ground, b.sprinting, b.pose), "第 {t} 刻");
        far = far.max((s.me.pos - FEET).length());
    }
    assert!(far > 3.0, "前提：走开了，最远 {far}");
    assert_eq!(s.corrected, 1, "拉回过");
}

/// x ≤ 2 是 10 格高的台子。
fn ledge() -> Flat {
    let mut w = Flat::default();
    for x in -3..=2 {
        for z in -3..=3 {
            w.0.insert([x, 73, z], STONE);
        }
    }
    w
}

// player-movement / 移动的后果由服务端算 / 摔下来
#[test]
fn 摔下来() {
    let keys = Keys { forward: true, ..Default::default() };
    let top = DVec3::new(0.5, 74.0, 0.5);
    // 朝 +X
    let turn = -90.0;

    let mut alone = Game::new(top, GameMode::Survival);
    (alone.player.on_ground, alone.spawned, alone.player.y_rot) = (true, true, turn);
    alone.hands_on.keys = keys;
    let (mut w, mut least) = (ledge(), 20.0f32);
    for _ in 0..80 {
        alone.tick_all(&mut w, &mut [] as &mut [(u32, NoHost)]);
        least = least.min(alone.player.vitals.health);
    }
    assert!(least < 20.0 && least > 0.0, "前提：单人摔伤了，剩 {least}");

    let mut s = Pair::new(top, ledge());
    s.me.y_rot = turn;
    let mut hurt = 20.0f32;
    for _ in 0..80 {
        s.tick(keys);
        hurt = hurt.min(s.g.player.vitals.health);
    }
    assert_eq!(hurt, least);
}

// player-movement / 服务端检查移动 / 不是数
#[test]
fn 不是数() {
    let mut s = Pair::new(FEET, Flat::default());
    s.conn.send(ServerboundWalk { teleport: 1, seq: 1, x: f64::NAN, y: 64.0, z: 0.5, y_rot: 0.0, x_rot: 0.0, on_ground: true, horizontal_collision: false, input: Input::EMPTY, crawl: false }).unwrap();
    for _ in 0..3 {
        s.serve();
    }
    assert!(s.lost, "应当断开");
    assert_eq!(s.g.player.pos, FEET);
}
