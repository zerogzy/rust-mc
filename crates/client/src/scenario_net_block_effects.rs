//! 场景测试：别人动手的碎屑和裂纹，客户端这一半（openspec 变更 net-block-effects，`specs/net-effects/spec.md`）。
//! 服务端发什么、发给谁在 `crates/server/tests/scenario/net_block_effects.rs`。

use crate::camera::Controller;
use crate::entities::Kind;
use crate::interact::EditWorld;
use crate::options::Act;
use crate::replica::Replica;
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use protocol::game::misc::ClientboundBlockDestruction;
use sim::player::GameMode;
use world::blocks::reg;

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Stage {
    fn new() -> Self {
        let mut c = Controller::new(FEET, GameMode::Survival);
        c.game.time.set(6000.0);
        let mut s = Self { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) };
        s.c.news();
        s
    }

    /// 走一整帧，正好一刻。
    fn frame(&mut self) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
    }

    /// 服务端说编号 `id` 的人挖 `pos` 到了第 `progress` 阶段，客户端收下。
    fn dug(&mut self, id: i32, pos: IVec3, progress: u8) {
        self.c.local.server.players[0].connection.send(ClientboundBlockDestruction { id, pos: pos.to_array(), progress }).unwrap_or_else(|e| panic!("包应发得出去：{e:?}"));
        crate::replica::deliver(&mut self.c.local.connection, &mut self.c.replica);
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }

    /// 刚走完的这一刻新出来的碎屑。
    fn crumbs(&self) -> usize {
        self.fx.world.particles.iter().filter(|p| p.kind == Kind::Block && p.age == 0).count()
    }
}

fn seen(r: &Replica, own: Option<(IVec3, u32)>) -> Vec<(IVec3, u32)> {
    r.cracks.list(own, FEET, gfx::terrain::MAX_CRACKS)
}

// net-effects / 挖掘中的碎屑和敲击声 / 自己不响两遍
#[test]
fn 自己挖的碎屑每刻一个() {
    let mut s = Stage::new();
    // 站在石头前面，准星指着它
    let wall = IVec3::new(0, 65, 2);
    s.w.apply(&[(wall.to_array(), reg().default_of("stone").expect("应有石头"))]);
    (s.c.game.player.y_rot, s.c.game.player.x_rot) = (0.0, 0.0);
    s.frame();
    assert_eq!(s.crumbs(), 0, "前提：还没有碎屑");
    s.c.act(Act::Attack, true);
    s.frame();
    let first = s.crumbs();
    for n in 1..=8 {
        s.frame();
        assert_eq!(s.crumbs(), 1, "第 {n} 刻出来一个，不是两个");
    }
    assert!((1..=2).contains(&first), "开始那一刻：开始一个，当刻就接着挖的再加一个，是 {first}");
}

// net-effects / 别人挖的裂纹 / 看别人挖；两个人各挖一格（客户端这一半）
#[test]
fn 几个人的裂纹都在() {
    let mut s = Stage::new();
    let (a, b) = (IVec3::new(2, 64, 0), IVec3::new(4, 64, 0));
    s.dug(11, a, 3);
    s.dug(12, b, 5);
    assert_eq!(seen(&s.c.replica, None), [(a, 3), (b, 5)]);
    s.dug(11, a, 4);
    assert_eq!(seen(&s.c.replica, None), [(a, 4), (b, 5)], "照新的阶段");
    // 自己的排第一；同一格画阶段最大的
    assert_eq!(seen(&s.c.replica, Some((b, 2))), [(b, 5), (a, 4)]);
    s.dug(11, a, 255);
    assert_eq!(seen(&s.c.replica, None), [(b, 5)], "停手后没有了");
    s.dug(12, IVec3::new(40, 64, 0), 5);
    assert_eq!(seen(&s.c.replica, None), [], "离镜头 32 格外的不画");
}

// net-effects / 别人挖的裂纹：多过能画的，先画近的
#[test]
fn 画不下时先画近的() {
    let mut s = Stage::new();
    for i in 0..12 {
        s.dug(100 + i, IVec3::new(13 - i, 64, 0), 1);
    }
    let own = (IVec3::new(20, 64, 0), 0);
    let mut want = vec![own];
    want.extend((2..9).map(|x| (IVec3::new(x, 64, 0), 1)));
    assert_eq!(seen(&s.c.replica, Some(own)), want);
}

// net-effects / 别人挖的裂纹 / 很久没有更新
#[test]
fn 很久没有更新的去掉() {
    let mut s = Stage::new();
    let at = IVec3::new(2, 64, 0);
    s.dug(11, at, 5);
    for _ in 0..400 {
        s.c.replica.tick();
    }
    assert_eq!(seen(&s.c.replica, None), [(at, 5)], "400 刻还在");
    for _ in 0..20 {
        s.c.replica.tick();
    }
    assert_eq!(seen(&s.c.replica, None), [], "420 刻没有了");
}
