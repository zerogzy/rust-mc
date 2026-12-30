//! 场景测试：床有没有人（openspec 变更 village-blocks，`specs/village-blocks/spec.md`）。
//! 退出服务器、世界关闭再打开在 `crates/server/tests/scenario/village_blocks.rs`，别的需求在 `crates/sim/tests/scenario/village_blocks.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 夜里，平地上两张床，甲（0 号位的 `PLAYER`）、乙各站在一张旁边；每个场景两个人各做一遍，走的是不同的路。
//! 只要有一个人醒着就不跳夜，所以躺着的人不会自己到早上。

use game::access::{EditWorld, edit};
use game::{Action, Game, NoHost, Out, Pointed, Someone};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::hooks::command::PermissionLevel;
use sim::level::{Kind, kind};
use sim::mob::PLAYER;
use sim::player::{GameMode, Player};
use sim::vitals::Cause;
use std::collections::HashMap;
use world::{AIR, BlockId, STONE, reg};

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        (0..80).rev().find(|&y| self.block(x, y, z) != AIR).map_or(0, |y| y + 1)
    }
}

/// 第 `i` 张床的床头，床脚在它南边一格（床朝北）。
fn head(i: usize) -> IVec3 {
    IVec3::new(i as i32 * 10, 64, 0)
}

fn foot(i: usize) -> IVec3 {
    head(i) + IVec3::Z
}

/// 站在第 `i` 张床旁边。
fn beside(i: usize) -> DVec3 {
    foot(i).as_dvec3() + DVec3::new(2.0, 0.0, 0.5)
}

struct Rig {
    g: Game,
    w: Flat,
    /// 甲、乙的编号；第 `i` 个人站在第 `i` 张床旁边。
    ids: [u32; 2],
}

impl Rig {
    fn new() -> Self {
        let mut g = Game::new(beside(0), GameMode::Survival);
        g.player.on_ground = true;
        g.spawned = true;
        g.inv = Default::default();
        g.set_me(Me::new("甲", 1));
        let mut b = Someone::new(Me::new("乙", 2), GameMode::Survival);
        b.player = Player::new(beside(1), GameMode::Survival);
        b.player.on_ground = true;
        b.spawned = true;
        let yi = g.join(b);
        g.time.set(15000.0);
        g.lv.day = 15000.0;
        assert!(g.lv.is_night(), "前提：夜里");
        let mut r = Self { g, w: Flat::default(), ids: [PLAYER, yi] };
        (0..2).for_each(|i| r.make_bed(i, false));
        r
    }

    /// 摆一张床，两半的 `occupied` 都是这个值。
    fn make_bed(&mut self, i: usize, occupied: bool) {
        let r = reg();
        let bed = r.default_of("red_bed").expect("应有红床");
        let half = |part| [("facing", "north"), ("part", part), ("occupied", if occupied { "true" } else { "false" })].into_iter().fold(bed, |id, (k, v)| r.with(id, k, v));
        self.w.apply(&[(head(i).to_array(), half("head")), (foot(i).to_array(), half("foot"))]);
        self.assert_bed(i, occupied, "前提：床摆好了");
    }

    fn at(&self, p: IVec3) -> BlockId {
        self.w.block(p.x, p.y, p.z)
    }

    /// 第 `i` 张床的两半都在，`occupied` 都是 `want`。
    #[track_caller]
    fn assert_bed(&self, i: usize, want: bool, what: &str) {
        for (p, part) in [(head(i), "head"), (foot(i), "foot")] {
            let id = self.at(p);
            assert_eq!(reg().get(id, "part"), Some(part), "{what}：{p} 应是床的 {part}");
            assert_eq!(reg().get(id, "occupied"), Some(if want { "true" } else { "false" }), "{what}：{part} 的 occupied");
        }
    }

    /// 换到第 `i` 个人身上做点什么。
    fn on<R>(&mut self, i: usize, f: impl FnOnce(&mut Game, &mut Flat) -> R) -> R {
        let w = &mut self.w;
        self.g.as_player(self.ids[i], |g| f(g, w)).expect("应在场")
    }

    fn ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        }
    }

    fn asleep(&mut self, i: usize) -> bool {
        self.on(i, |g, _| g.sleep.is_some())
    }

    /// 第 `i` 个人空手右键 `p` 的顶面，走一刻。
    fn click(&mut self, i: usize, p: IVec3) {
        let hit = BlockHit { pos: p, normal: IVec3::Y, point: p.as_dvec3() + DVec3::new(0.5, 0.5625, 0.5), inside: false };
        self.on(i, |g, w| g.act(Action::UseItemOn { hit }, w));
        self.ticks(1);
    }

    /// 第 `i` 个人右键自己那张床的床脚睡下。
    fn sleep(&mut self, i: usize) {
        self.assert_bed(i, false, "前提：还没有人");
        self.click(i, foot(i));
        assert!(self.asleep(i), "前提：第 {i} 个人睡下了");
        self.assert_bed(i, true, "睡着时");
        self.ticks(20);
        assert!(self.asleep(i), "前提：第 {i} 个人还睡着");
        self.assert_bed(i, true, "睡了一会儿");
        self.assert_bed(1 - i, false, "旁边那张没人的");
    }

    /// 第 `i` 个人不在床上了，床两半都是没人。
    #[track_caller]
    fn assert_left(&mut self, i: usize, what: &str) {
        assert!(!self.asleep(i), "{what}：第 {i} 个人应醒了");
        self.assert_bed(i, false, what);
    }

    /// 第 `i` 个人收到了几次这条提示。
    fn told(&mut self, i: usize, key: &str) -> usize {
        self.on(i, |g, _| g.out.iter().filter(|o| matches!(o, Out::Say(k, _) if *k == key)).count())
    }
}

// village-blocks / 床有没有人 / 躺下和起来
#[test]
fn 躺下和起来() {
    for i in 0..2 {
        let mut r = Rig::new();
        r.sleep(i);
        r.on(i, |g, w| g.wake(w));
        r.ticks(1);
        r.assert_left(i, "起来以后");
        // 空出来了，还能再睡
        r.on(i, |g, _| g.player.pos = beside(i));
        r.sleep(i);
    }
}

// village-blocks / 床有没有人 / 睡着时离开（被传送走：引擎和模组用的 `Game::teleport`）
#[test]
fn 睡着时被传送走() {
    for i in 0..2 {
        let mut r = Rig::new();
        r.sleep(i);
        r.on(i, |g, _| g.teleport(100.5, Some(64.0), 100.5));
        r.ticks(2);
        r.assert_left(i, "传送走以后");
        let at = r.on(i, |g, _| g.player.pos);
        assert!(at.distance(DVec3::new(100.5, 64.0, 100.5)) < 0.5, "人应在传送到的地方，在 {at}");
    }
}

// village-blocks / 床有没有人 / 睡着时离开（被传送走：`tp` 命令）
#[test]
fn 睡着时被命令传送走() {
    for i in 0..2 {
        let mut r = Rig::new();
        r.sleep(i);
        let o = r.on(i, |g, w| g.execute("tp @s 100.5 64 100.5", PermissionLevel::Gamemasters, w));
        assert!(o.error.is_none(), "前提：命令成功，报错 {:?}", o.error);
        r.ticks(2);
        r.assert_left(i, "传送走以后");
        let at = r.on(i, |g, _| g.player.pos);
        assert!(at.distance(DVec3::new(100.5, 64.0, 100.5)) < 0.5, "人应在传送到的地方，在 {at}");
    }
}

// village-blocks / 床有没有人 / 睡着时离开（死后重生：死了过一会儿再点，和同一刻里马上点）
#[test]
fn 睡着时死后重生() {
    for i in 0..2 {
        for wait in [5, 0] {
            let mut r = Rig::new();
            r.sleep(i);
            r.on(i, |g, _| {
                g.player.hurt(Cause::Void, 99.0);
                assert!(!g.player.alive(), "前提：死了");
            });
            r.ticks(wait);
            r.on(i, |g, _| g.respawn());
            r.ticks(2);
            assert!(r.on(i, |g, _| g.player.alive()), "前提：重生了");
            r.assert_left(i, &format!("死了 {wait} 刻再重生以后"));
        }
    }
}

// village-blocks / 床有没有人（正文：受伤惊醒）
#[test]
fn 受伤惊醒() {
    for i in 0..2 {
        let mut r = Rig::new();
        r.sleep(i);
        // 另一个人走过来打一下
        let (other, target) = (1 - i, r.ids[i]);
        r.on(other, |g, w| {
            (g.player.pos, g.player.old_pos) = (beside(i), beside(i));
            g.act(Action::Attack { entity: Pointed::Player(target) }, w);
        });
        let health = r.on(i, |g, _| g.player.vitals.health);
        assert!(health < 20.0 && health > 0.0, "前提：打疼了、没打死，血量 {health}");
        r.ticks(2);
        r.assert_left(i, "受伤以后");
    }
}

// village-blocks / 床有没有人 / 有人的床
#[test]
fn 有人的床() {
    const OCCUPIED: &str = "block.minecraft.bed.occupied";
    for i in 0..2 {
        let mut r = Rig::new();
        r.make_bed(i, true);
        assert!(!r.asleep(0) && !r.asleep(1), "前提：没有玩家躺着");
        r.click(i, foot(i));
        assert!(!r.asleep(i), "睡不下");
        assert_eq!(r.told(i, OCCUPIED), 1, "提示有人");
        assert_eq!(r.told(1 - i, OCCUPIED), 0, "别人收不到");
        r.assert_bed(i, true, "没睡下，床照旧");

        // 对照：换成没人的，站在同一个地方就睡得下
        r.make_bed(i, false);
        r.click(i, foot(i));
        assert!(r.asleep(i), "对照：没人的床睡得下");
        assert_eq!(r.told(i, OCCUPIED), 1, "没有再提示");
    }
}

// village-blocks / 床有没有人 / 睡着时床没了
#[test]
fn 睡着时床没了() {
    for i in 0..2 {
        for broken in [head(i), foot(i)] {
            let mut r = Rig::new();
            r.sleep(i);
            edit(&mut r.w, &mut r.g.lv, |e| e.set(broken, AIR));
            assert_eq!([head(i), foot(i)].map(|p| r.at(p)), [AIR; 2], "前提：拆一半，另一半跟着没");
            r.ticks(2);
            assert!(!r.asleep(i), "床没了应醒");
            r.ticks(20);
            assert_eq!([head(i), foot(i)].map(|p| r.at(p)), [AIR; 2], "没有床被写回来");
            assert!(!r.w.0.iter().any(|(p, &id)| kind(id) == Kind::Bed && p[0] == head(i).x), "旁边也没有多出床");
        }
    }
}
