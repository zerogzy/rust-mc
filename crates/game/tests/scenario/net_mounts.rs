//! 场景测试：服务端怎么检查骑手报来的坐骑（openspec 变更 net-mounts，`specs/net-mounts/spec.md`）。
//! 经连接、两边一起走的在 `crates/client/src/scenario_net_mounts.rs`。
//! 能骑着走的（驯鹿）是模组的动物，这里直接把人放到一头牛背上：除了猪，骑上去都是一样走。

use crate::player_movement::Walled;
use game::walk::Rein;
use game::{Game, NoHost};
use glam::DVec3;
use sim::mob::Kind;
use sim::player::GameMode;

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

struct Stage {
    g: Game,
    cow: u32,
    pulls: i32,
    seq: i32,
}

impl Stage {
    fn new(riding: bool) -> Stage {
        let mut g = Game::new(FEET, GameMode::Survival);
        (g.player.on_ground, g.spawned) = (true, true);
        g.walks = Some(Default::default());
        let cow = g.mobs.spawn(Kind::Cow, FEET, false, false);
        g.ride = riding.then_some(cow);
        let mut s = Stage { g, cow, pulls: 0, seq: 0 };
        for _ in 0..5 {
            s.tick();
        }
        s
    }

    /// 报坐骑走到了 `x`，走一刻，返回拉回到哪些地方。
    fn to(&mut self, x: f64) -> Vec<DVec3> {
        self.seq += 1;
        let r = Rein { vehicle: self.cow, pulls: self.pulls, seq: self.seq, pos: FEET.with_x(x), yaw: 0.0, on_ground: true };
        self.g.walks.as_mut().unwrap().rein(r);
        self.tick()
    }

    fn tick(&mut self) -> Vec<DVec3> {
        self.g.tick_all(&mut Walled, &mut [] as &mut [(u32, NoHost)]);
        self.g.walks.as_mut().unwrap().pulled.drain(..).map(|p| p.0).collect()
    }

    fn at(&self) -> DVec3 {
        self.g.mobs.get(self.cow).unwrap().pos
    }
}

// net-mounts / 服务端检查坐骑的移动 / 坐骑穿墙
#[test]
fn 坐骑穿墙() {
    let mut s = Stage::new(true);
    assert_eq!(s.to(3.5), [], "走到墙边");
    assert_eq!(s.at(), FEET.with_x(3.5));
    assert_eq!(s.to(7.5), [FEET.with_x(3.5)]);
    assert_eq!(s.at(), FEET.with_x(3.5));
    assert_eq!(s.g.player.pos, s.at() + DVec3::Y, "人还在背上");
    // 拉回之前发的不算，照做以后的才算
    assert_eq!(s.to(2.5), []);
    assert_eq!(s.at(), FEET.with_x(3.5));
    s.pulls = 1;
    assert_eq!(s.to(2.5), []);
    assert_eq!(s.at(), FEET.with_x(2.5));
}

// net-mounts / 服务端检查坐骑的移动 / 坐骑走得太快
#[test]
fn 坐骑走得太快() {
    let mut s = Stage::new(true);
    assert_eq!(s.to(-19.5), [FEET]);
    assert_eq!(s.at(), FEET);
}

// net-mounts / 服务端检查坐骑的移动：晚到的旧包不算
#[test]
fn 坐骑晚到的旧包() {
    let mut s = Stage::new(true);
    s.seq = 10;
    assert_eq!(s.to(1.5), []);
    s.seq = 5;
    assert_eq!(s.to(0.5), []);
    assert_eq!(s.at(), FEET.with_x(1.5));
}

// net-mounts / 服务端检查坐骑的移动 / 没骑着却报
#[test]
fn 没骑着却报() {
    let mut s = Stage::new(false);
    s.g.mobs.freeze = true;
    let (cow, me) = (s.at(), s.g.player.pos);
    assert_eq!(s.to(3.0), []);
    assert_eq!((s.at(), s.g.player.pos), (cow, me));
}

// net-mounts / 服务端检查坐骑的移动：下来以后才到的，再骑上同一只时不算
#[test]
fn 下来以后才到的不算() {
    let mut s = Stage::new(true);
    assert_eq!(s.to(1.5), []);
    s.g.mobs.freeze = true;
    s.g.ride = None;
    assert_eq!(s.to(2.5), []);
    s.g.ride = Some(s.cow);
    assert_eq!(s.tick(), []);
    assert_eq!(s.at(), FEET.with_x(1.5));
}
