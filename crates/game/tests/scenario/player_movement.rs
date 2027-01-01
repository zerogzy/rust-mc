//! 场景测试：移动由客户端算的玩家，服务端这边怎么走、怎么拉回（openspec 变更 prediction-move，
//! `specs/player-movement/spec.md`）。两端一起的在 `crates/client/src/scenario_player_movement.rs`。

use game::access::EditWorld;
use game::walk::{Place, Report};
use game::{Game, NoHost};
use glam::DVec3;
use sim::Blocks;
use sim::commands::Turn;
use sim::gamerules::Rule;
use sim::player::GameMode;
use world::{AIR, BlockId, STONE};

/// y < 64 是石头；x = 5 是一堵 3 格高的墙。
pub(crate) struct Walled;

impl Blocks for Walled {
    fn block(&self, x: i32, y: i32, _: i32) -> BlockId {
        if y < 64 || x == 5 && y < 67 { STONE } else { AIR }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Walled {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
    fn roof(&self, _: i32, _: i32) -> i32 {
        64
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

struct Stage {
    g: Game,
    /// 客户端照做过的最后一次传送。
    teleport: i32,
    seq: i32,
}

impl Stage {
    /// 生存模式，落了脚，进来时的第一次传送已经照做。
    fn new() -> Stage {
        let mut g = Game::new(FEET, GameMode::Survival);
        g.player.on_ground = true;
        g.spawned = true;
        g.walks = Some(Default::default());
        let mut s = Stage { g, teleport: 0, seq: 0 };
        let out = s.tick();
        assert!(matches!(out[..], [Place { pos, turn: Turn([(false, _), (false, _)]), .. }] if pos == FEET), "进来先告诉他在哪：{out:?}");
        s
    }

    /// 走一刻；传送照做。
    fn tick(&mut self) -> Vec<Place> {
        self.g.tick_all(&mut Walled, &mut [] as &mut [(u32, NoHost)]);
        let out = std::mem::take(&mut self.g.walks.as_mut().unwrap().out);
        for c in &out {
            self.teleport = c.id;
        }
        out
    }

    fn step(&mut self, pos: DVec3) -> Report {
        self.seq += 1;
        Report { teleport: Some(self.teleport), seq: Some(self.seq), pos: Some(pos), turn: Some([0.0; 2]), on_ground: true, horizontal_collision: false }
    }

    fn send(&mut self, r: Report) {
        self.g.walks.as_mut().unwrap().report(r);
    }
}

fn along(x: f64) -> DVec3 {
    FEET.with_x(x)
}

// player-movement / 移动由客户端算 / 丢了一些
#[test]
fn 丢了一些() {
    let mut s = Stage::new();
    for t in 1..=60 {
        let r = s.step(FEET - DVec3::X * 0.28 * t as f64);
        if t % 3 == 0 {
            s.send(r);
        }
        assert_eq!(s.tick(), [], "第 {t} 刻拉回了");
    }
    assert_eq!(s.g.player.pos, FEET - DVec3::X * 0.28 * 60.0);
}

// player-movement / 移动由客户端算 / 晚到的旧包
#[test]
fn 晚到的旧包() {
    let mut s = Stage::new();
    let steps: Vec<Report> = (1..=5).map(|t| s.step(along(0.5 + 0.2 * t as f64))).collect();
    for i in [0, 1, 2, 4] {
        s.send(steps[i].clone());
    }
    assert_eq!(s.tick(), []);
    s.send(steps[3].clone());
    assert_eq!(s.tick(), []);
    assert_eq!(Some(s.g.player.pos), steps[4].pos);
}

// thrown-potions / 扔药水 / 跑着扔（扔的时候加上的 `getKnownMovement`：最近报的那一步。`ServerGamePacketListenerImpl` 的
// `handleMovePlayer` 每收一步就换，`handleClientTickEnd` 在客户端一刻没动时清零；网络一抖，服务端一刻里会收到两步或者一步没有）
#[test]
fn 报来的步子算走多快() {
    let mut s = Stage::new();
    let known = |s: &Stage| s.g.player.known_movement();
    assert_eq!(known(&s), DVec3::ZERO, "还没走过");
    // 每一刻收到哪几步（往西走多少），走完以后算他一刻走多少
    let table: [(&[f64], f64); 8] =
        [(&[0.25], 0.25), (&[0.25, 0.125], 0.125), (&[], 0.125), (&[0.25], 0.25), (&[], 0.25), (&[], 0.0), (&[], 0.0), (&[0.125], 0.125)];
    let mut at = FEET;
    for (t, (steps, want)) in table.into_iter().enumerate() {
        for d in steps {
            at.x -= d;
            let r = s.step(at);
            s.send(r);
        }
        assert_eq!(s.tick(), [], "前提：第 {t} 刻没有拉回");
        assert_eq!(s.g.player.pos, at, "前提：第 {t} 刻走到了");
        assert_eq!(known(&s), DVec3::NEG_X * want, "第 {t} 刻，收到 {steps:?}");
    }
}

// player-movement / 服务端检查移动 / 穿墙
#[test]
fn 穿墙() {
    let mut s = Stage::new();
    let r = s.step(along(4.6));
    s.send(r);
    assert_eq!(s.tick(), [], "走到墙边");
    let r = s.step(along(6.5));
    s.send(r);
    let out = s.tick();
    assert!(matches!(out[..], [Place { pos, turn: Turn::KEEP, .. }] if pos == along(4.6)), "{out:?}");
    assert_eq!(s.g.player.pos, along(4.6));
    // 照做以后接着走得动
    let r = s.step(along(4.0));
    s.send(r);
    assert_eq!(s.tick(), []);
    assert_eq!(s.g.player.pos, along(4.0));
}

// player-movement / 服务端检查移动 / 走得太快
#[test]
fn 走得太快() {
    let mut s = Stage::new();
    let far = along(-19.5);
    let r = s.step(far);
    s.send(r);
    let out = s.tick();
    assert!(matches!(out[..], [Place { pos, .. }] if pos == FEET), "{out:?}");
    assert_eq!(s.g.player.pos, FEET);

    s.g.lv.game_rules.set(Rule::PLAYER_MOVEMENT_CHECK, 0);
    let r = s.step(far);
    s.send(r);
    assert_eq!(s.tick(), []);
    assert_eq!(s.g.player.pos, far);
}

// player-movement / 服务端挪他 / 传送
#[test]
fn 传送() {
    let mut s = Stage::new();
    let late = s.step(along(0.7));
    let there = along(-49.5);
    s.g.player.pos = there;
    s.send(late);
    let out = s.tick();
    // 没说朝向，保持他自己的（`ServerPlayer.teleportTo` 的 `Relative.ROTATION`）
    assert!(matches!(out[..], [Place { pos, turn: Turn::KEEP, .. }] if pos == there), "{out:?}");
    assert_eq!(s.g.player.pos, there, "传送之前的一步不算");
    let r = s.step(there + DVec3::Z * 0.2);
    s.send(r);
    assert_eq!(s.tick(), []);
    assert_eq!(s.g.player.pos, there + DVec3::Z * 0.2);
}

// player-movement / 服务端挪他 / 传送时说了朝向
#[test]
fn 传送时说了朝向() {
    let mut s = Stage::new();
    let there = along(-49.5);
    // 说的正好是服务端以为的朝向，也要说：他可能已经转了
    let was = [s.g.player.y_rot, s.g.player.x_rot];
    for turn in [was, [90.0, 10.0]] {
        s.g.player.pos = there;
        (s.g.player.y_rot, s.g.player.x_rot) = (turn[0], turn[1]);
        s.g.moved(Turn::to(turn));
        let out = s.tick();
        assert!(matches!(out[..], [Place { pos, turn: t, .. }] if pos == there && t == Turn::to(turn)), "{turn:?}：{out:?}");
    }
    // 服务端转了他，再不说朝向地传送：转的不能丢
    s.g.player.y_rot = -30.0;
    s.g.moved(Turn::KEEP);
    let out = s.tick();
    assert!(matches!(out[..], [Place { turn, .. }] if turn == Turn([(false, -30.0), (true, 0.0)])), "{out:?}");
}

// player-movement / 服务端挪他 / 传送时说了朝向：重生的朝向和服务端以为的一样也说绝对的
#[test]
fn 重生时朝向总要说() {
    let mut s = Stage::new();
    // 等落脚的地方，和真的服务器一样
    s.g.waits = true;
    assert_eq!([s.g.player.y_rot, s.g.player.x_rot], [0.0; 2], "前提：重生以后也是这个朝向");
    s.g.player.vitals.health = 0.0;
    s.tick();
    s.g.respawn();
    let said: Vec<Place> = (0..5).flat_map(|_| s.tick()).collect();
    let last = said.last().expect("重生以后告诉他在哪");
    assert_eq!(last.turn, Turn::to([s.g.player.y_rot, s.g.player.x_rot]), "{said:?}");
}

// player-movement / 服务端挪他 / 传送时写了相对的朝向：客户端报的偏航不收回 ±180 以内，服务端收；俯仰两边都截住
#[test]
fn 相对的朝向过了界也还是相对的() {
    use sim::hooks::command::PermissionLevel;
    // (他报的朝向, tp 写的, 该怎么说)
    for (was, tail, want) in [
        ([200.0, 0.0], "~ ~", [(true, 0.0), (true, 0.0)]),
        ([-740.0, 0.0], "~10 ~", [(true, 10.0), (true, 0.0)]),
        ([0.0, 80.0], "~ ~30", [(true, 0.0), (true, 30.0)]),
    ] {
        let mut s = Stage::new();
        let r = Report { turn: Some(was), ..s.step(FEET) };
        s.send(r);
        assert_eq!(s.tick(), []);
        assert_eq!([s.g.player.y_rot, s.g.player.x_rot], was, "前提：服务端照他报的");
        let out = s.g.execute(&format!("tp @s -20.5 64.0 0.5 {tail}"), PermissionLevel::Gamemasters, &mut Walled);
        let said = s.tick();
        let [Place { turn: Turn(turn), .. }] = said[..] else { panic!("{tail}：{:?} {said:?}", out.error) };
        for (axis, (t, w)) in turn.into_iter().zip(want).enumerate() {
            assert!(t.0 == w.0 && (t.1 - w.1).abs() < 1e-3, "{was:?} {tail} 第 {axis} 个：{turn:?}");
        }
    }
}

// player-movement / 服务端挪他 / 相对俯仰跨过半圈只折回差值
#[test]
fn 相对俯仰跨过半圈() {
    use sim::hooks::command::PermissionLevel;
    for sign in [1.0, -1.0] {
        let mut s = Stage::new();
        let r = Report { turn: Some([0.0, sign * 80.0]), ..s.step(FEET) };
        s.send(r);
        assert_eq!(s.tick(), []);
        assert_eq!(s.g.player.x_rot, sign * 80.0);
        let cmd = format!("tp @s -20.5 64 0.5 ~ ~{}", sign * 110.0);
        let out = s.g.execute(&cmd, PermissionLevel::Gamemasters, &mut Walled);
        assert!(out.error.is_none(), "{:?}", out.error);
        assert_eq!(s.g.player.x_rot, sign * 90.0);
        let said = s.tick();
        assert!(matches!(said[..], [Place { turn: Turn([(true, 0.0), (true, x)]), .. }] if x == sign * 110.0), "{said:?}");
    }
}

// player-movement / 服务端挪他 / 传送时说了朝向：模组的传送
#[test]
fn 模组传送写的朝向当场就说() {
    let mut s = Stage::new();
    let was = [s.g.player.y_rot, s.g.player.x_rot];
    for (rot, want) in [(Some(was), Turn::to(was)), (Some([75.0, 5.0]), Turn::to([75.0, 5.0])), (None, Turn::KEEP)] {
        s.g.lv.asks.push(sim::hooks::Cmd::Teleport { pos: along(-49.5), rot });
        let said = s.tick();
        assert!(matches!(said[..], [Place { turn, .. }] if turn == want), "{rot:?}：{said:?}");
    }
}

const SKY: DVec3 = DVec3::new(-20.5, 100.0, 0.5);

/// 不许飞的服务器上，被命令传送到半空的 `SKY`，客户端照做了，在那里停了一刻。
fn aloft() -> Stage {
    let mut s = Stage::new();
    s.g.walks.as_mut().unwrap().no_flight = true;
    s.put(SKY);
    s.tick();
    s.hang(1);
    s
}

impl Stage {
    /// 照 `/tp`。
    fn put(&mut self, at: DVec3) {
        self.g.player.pos = at;
        self.g.moved(Turn::KEEP);
    }

    /// 客户端报着原位停在空中，走 `n` 刻；返回第几刻该踢了。
    fn hang(&mut self, n: usize) -> Option<usize> {
        (1..=n).find(|_| {
            let r = Report { on_ground: false, ..self.step(self.g.player.pos) };
            self.send(r);
            self.tick();
            self.kicked()
        })
    }

    fn kicked(&self) -> bool {
        self.g.walks.as_ref().unwrap().floated_too_long()
    }
}

// server-limits / 浮空太久踢出 / 传送以后重新数
#[test]
fn 传送以后重新数浮空() {
    // 到别处、到原地都重新数；传送的那一刻算第一刻
    for to in [SKY + DVec3::Z * 9.0, SKY] {
        let mut s = aloft();
        for _ in 0..3 {
            assert_eq!(s.hang(70), None, "到 {to}");
            s.put(to);
            let out = s.tick();
            assert!(matches!(out[..], [Place { pos, turn: Turn::KEEP, .. }] if pos == to), "到 {to}：{out:?}");
        }
        assert_eq!(s.hang(100), Some(80), "到 {to}：不再传送就照样踢");
    }
}

// server-limits / 浮空太久踢出 / 传送以后重新数
#[test]
fn 客户端一直没照做传送() {
    // 原版也接着数：`clientIsFloating` 要等他报了新位置才变
    let mut s = aloft();
    s.put(SKY + DVec3::Z * 9.0);
    let n = (1..=100).find(|_| {
        s.tick();
        s.kicked()
    });
    assert_eq!(n, Some(81));
}
