//! 场景测试：延迟补偿（openspec 变更 lag-compensation，`specs/lag-compensation/spec.md`，一个场景一个测试）。
//! 枪的那一条在 `crates/game/tests/scenario/game_mods.rs`。
//!
//! 攻击从真的连接上走。牛每一刻在哪由测试摆：走完一刻就把它放到要的地方，再发给客户端。

use crate::scenario_block_prediction::{Duo, Stored};
use ::game::{NoHost, Someone};
use glam::{DVec3, IVec3};
use net::Scheme;
use protocol::game::player::{ServerboundAttack, ServerboundAttackTime};
use server::sync::entity::{Class, wire};
use sim::commands::Me;
use sim::mob::Kind;
use sim::player::{GameMode, Player};
use std::sync::Arc;
use world::{AIR, STONE};

/// 够得着的地方、够不着的地方：玩家前面几格。
const NEAR: f64 = 1.6;
const FAR: f64 = 12.0;

struct Hunt {
    d: Duo,
    cow: u32,
    full: f32,
}

impl Hunt {
    /// 玩家面前清出一条道，牛在 `at` 格远处。
    fn new(scheme: Scheme, at: f64) -> Self {
        let mut d = Duo::new(scheme, GameMode::Survival, "stick");
        let feet = d.p.pos.floor().as_ivec3();
        let clear: Vec<_> = (-4..=4).flat_map(|x| (-3..=14).flat_map(move |z| (0..5).map(move |y| ((feet + IVec3::new(x, y, z)).to_array(), AIR)))).collect();
        d.s.store.set_blocks(&clear);
        let cow = d.s.game.mobs.spawn(Kind::Cow, d.p.pos + DVec3::Z * at, false, false);
        let full = d.s.game.mobs.list[0].health;
        Self { d, cow, full }
    }

    fn now(&self) -> u32 {
        self.d.s.game.mobs.tick_count() as u32
    }

    /// 服务端走 `n` 刻，牛都在 `at` 格远处。
    fn walk(&mut self, at: f64, n: u32) {
        for _ in 0..n {
            let s = &mut self.d.s;
            let before = s.game.mobs.tick_count();
            s.game.tick_all(&mut Stored(&mut s.store), &mut [] as &mut [(u32, NoHost)]);
            assert_eq!(s.game.mobs.tick_count(), before + 1, "前提：生物走了一刻");
            let i = s.game.mobs.find(self.cow).expect("前提：牛还在");
            let m = &mut s.game.mobs.list[i];
            (m.pos, m.vel) =(self.d.p.pos + DVec3::Z * at, DVec3::ZERO);
            s.server.send(&mut s.game);
        }
    }

    /// 攻击，说画面上是第几刻（None = 不说）；返回牛掉了多少血。
    fn hit(&mut self, seen: Option<u32>) -> f32 {
        if let Some(tick) = seen {
            self.d.send(Arc::new(ServerboundAttackTime { tick, partial: 0 }));
        }
        self.d.send(Arc::new(ServerboundAttack { entity_id: wire(Class::Mob, self.cow) }));
        self.serve()
    }

    fn serve(&mut self) -> f32 {
        self.d.arrive();
        let s = &mut self.d.s;
        s.server.requests(&mut s.game, &mut Stored(&mut s.store));
        self.full - s.game.mobs.list[s.game.mobs.find(self.cow).unwrap()].health
    }
}

// ---------------- 近战按玩家看到的那一刻判定 ----------------

// lag-compensation / 近战按玩家看到的那一刻判定 / 跑远了的生物
#[test]
fn 跑远了的生物() {
    for scheme in [Scheme::Quic, Scheme::Ws] {
        let mut h = Hunt::new(scheme, NEAR);
        h.walk(NEAR, 4);
        // 客户端收到这一刻，准星对着牛点下去
        h.d.hear();
        let seen = &mut h.d.s.clients[0].replica.entities;
        seen.settle(true);
        let cow = seen.mob(h.cow).expect("客户端应看得到牛").clone();
        h.d.hand.seen = seen.shown(1.0);
        assert_eq!(h.d.hand.seen, h.d.s.game.mobs.tick_count() as f64, "副本应知道画面是第几刻");
        assert!((cow.pos.z - h.d.p.pos.z - NEAR).abs() < 0.01, "前提：画面上牛在面前");
        h.d.mobs.list.push(cow);
        h.d.p.x_rot = 25.0;
        h.d.click_attack();
        // 路上这两刻它跑远了
        h.walk(FAR, 2);
        let lost = h.serve();
        assert!(lost > 0.0, "{scheme:?}：应打中");
        let s = &h.d.s.game;
        let m = &s.mobs.list[s.mobs.find(h.cow).unwrap()];
        assert_eq!(m.pos.z, h.d.p.pos.z + FAR, "它留在现在的位置上");
        assert!(m.vel.z > 0.0, "应被击退：{:?}", m.vel);
    }
}

// lag-compensation / 近战按玩家看到的那一刻判定 / 跑远了的生物：位置隔三刻才发一次（interest-management），画面再晚两刻
#[test]
fn 隔几刻才发一次位置() {
    let mut h = Hunt::new(Scheme::Quic, NEAR);
    h.d.s.server.broadcast = Some(100);
    // 每刻远一点点，看得出画面上是哪一刻的
    let at = |t: u32| NEAR + t as f64 * 0.01;
    let mut seen = 0.0;
    for t in 1..=9 {
        h.walk(at(t), 1);
        h.d.hear();
        let copy = &mut h.d.s.clients[0].replica.entities;
        copy.settle(true);
        let z = copy.mob(h.cow).expect("客户端应看得到牛").pos.z - h.d.p.pos.z;
        seen = copy.shown(1.0);
        if t > 6 {
            // 网络上的位置取整到 1/4096 格（openspec 变更 net-vanilla-precision）；一刻挪 0.01 格，认得出是哪一刻
            assert!((z - at(t - 2)).abs() <= 1.0 / 8192.0 + 1e-6, "前提：第 {t} 刻画面上是两刻以前的，现在是 {z}");
            assert_eq!(seen, (h.now() - 2) as f64, "说的时刻要和画面对得上");
        }
    }
    h.walk(FAR, 2);
    assert!(h.hit(Some(seen as u32)) > 0.0, "按画面上那一刻够得着，应打中");
}

// lag-compensation / 近战按玩家看到的那一刻判定 / 那一刻够不着
#[test]
fn 那一刻够不着() {
    let mut h = Hunt::new(Scheme::Quic, FAR);
    h.walk(FAR, 4);
    let seen = h.now();
    h.walk(NEAR, 2);
    assert_eq!(h.hit(Some(seen)), 0.0);
    assert!(h.hit(None) > 0.0, "对照：现在够得着");
}

// lag-compensation / 近战按玩家看到的那一刻判定 / 那一刻隔着墙
#[test]
fn 那一刻隔着墙() {
    let mut h = Hunt::new(Scheme::Quic, 3.0);
    let feet = h.d.p.pos.floor().as_ivec3();
    let wall: Vec<_> = (-4..=4).flat_map(|x| (-1..5).map(move |y| ((feet + IVec3::new(x, y, 1)).to_array(), STONE))).collect();
    h.d.s.store.set_blocks(&wall);
    h.walk(3.0, 4);
    let seen = h.now();
    // 走到玩家背后那一侧
    h.walk(-NEAR, 2);
    assert_eq!(h.hit(Some(seen)), 0.0);
    assert!(h.hit(None) > 0.0, "对照：现在没有墙挡着");
}

// lag-compensation / 近战按玩家看到的那一刻判定 / 没说时刻
#[test]
fn 没说时刻() {
    let mut h = Hunt::new(Scheme::Quic, NEAR);
    h.walk(NEAR, 4);
    let seen = h.now();
    h.walk(FAR, 2);
    assert_eq!(h.hit(None), 0.0);
    assert!(h.hit(Some(seen)) > 0.0, "对照：说了就打中");
    // 说过的只管紧跟着的那一次
    let left = h.d.s.game.mobs.list[0].health;
    h.walk(NEAR, 20);
    h.walk(FAR, 1);
    h.hit(None);
    assert_eq!(h.d.s.game.mobs.list[0].health, left);
}

// ---------------- 倒回有上限 ----------------

// lag-compensation / 倒回有上限 / 谎报很早的时刻
#[test]
fn 谎报很早的时刻() {
    let mut h = Hunt::new(Scheme::Quic, NEAR);
    h.walk(NEAR, 20);
    // 本机的往返延迟几乎是 0，上限是 2 刻多一点
    h.walk(FAR, 5);
    let rtt = h.d.s.server.players[0].connection.transport().stats().rtt;
    assert!(rtt.is_some_and(|t| t.as_millis() < 100), "前提：延迟很低：{rtt:?}");
    let seen = h.now() - 20;
    assert_eq!(h.hit(Some(seen)), 0.0);
}

// lag-compensation / 倒回有上限 / 说的是以后
#[test]
fn 说的是以后() {
    let mut h = Hunt::new(Scheme::Quic, FAR);
    h.walk(FAR, 4);
    h.walk(NEAR, 1);
    let later = h.now() + 100;
    assert!(h.hit(Some(later)) > 0.0);
    // 没断开：还收得到（断开了 `hear` 会失败）
    h.d.hear();
}

// ---------------- 即时命中的枪同样倒回 ----------------

// lag-compensation / 即时命中的枪同样倒回 / 打玩家不倒回
#[test]
fn 打玩家不倒回() {
    let mut h = Hunt::new(Scheme::Quic, FAR);
    let mut other = Someone::new(Me::new("乙", 2), GameMode::Survival);
    other.player = Player::new(h.d.p.pos + DVec3::Z * NEAR, GameMode::Survival);
    (other.player.on_ground, other.spawned) = (true, true);
    let id = h.d.s.game.join(other);
    let place = |h: &mut Hunt, at: f64| {
        h.d.s.game.as_player(id, |g| g.player.pos = h.d.p.pos + DVec3::Z * at).unwrap();
    };
    for _ in 0..4 {
        place(&mut h, NEAR);
        h.walk(FAR, 1);
    }
    let seen = h.now();
    h.walk(FAR, 1);
    let attack = |h: &mut Hunt, at: f64| {
        place(h, at);
        let before = h.d.s.game.body_of(id).unwrap().vitals.health;
        h.d.send(Arc::new(ServerboundAttackTime { tick: seen, partial: 0 }));
        h.d.send(Arc::new(ServerboundAttack { entity_id: wire(Class::Player, id) }));
        h.serve();
        before - h.d.s.game.body_of(id).unwrap().vitals.health
    };
    assert_eq!(attack(&mut h, FAR), 0.0);
    assert!(attack(&mut h, NEAR) > 0.0, "对照：现在够得着就打中");
}
