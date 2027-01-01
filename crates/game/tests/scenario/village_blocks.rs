//! 场景测试：床有没有人，箱子的界面被别的事关掉（openspec 变更 village-blocks，`specs/village-blocks/spec.md`）。
//! 退出服务器、世界关闭再打开在 `crates/server/tests/scenario/village_blocks.rs`，别的需求在 `crates/sim/tests/scenario/village_blocks.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。
//! 夜里，平地上两张床，甲（0 号位的 `PLAYER`）、乙各站在一张旁边；每个场景两个人各做一遍，走的是不同的路。
//! 只要有一个人醒着就不跳夜，所以躺着的人不会自己到早上。

use game::access::{EditWorld, edit};
use game::{Action, Game, NoHost, Out, Pointed, Show, Someone};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::commands::Me;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::hooks::server::VanillaMenu;
use sim::hooks::{Cmd, Env, LivingIncomingDamage, ModDef, Prio, build};
use sim::level::{Kind, kind};
use sim::mob::PLAYER;
use sim::player::{GameMode, Player};
use sim::uses::Menu;
use sim::vitals::Cause;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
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

/// 第 `i` 张床的床头，床脚在它南边一格（床朝北）。平时只摆 0、1 两张；2、3 是它们各自旁边那张，站在 [`beside`] 都够得着。
fn head(i: usize) -> IVec3 {
    IVec3::new([0, 10, 3, 13][i], 64, 0)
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
        self.press(i, p);
        self.ticks(1);
    }

    /// 同 [`Self::click`]，还没走刻。
    fn press(&mut self, i: usize, p: IVec3) {
        let hit = BlockHit { pos: p, normal: IVec3::Y, point: p.as_dvec3() + DVec3::new(0.5, 0.5625, 0.5), inside: false };
        self.on(i, |g, w| g.act(Action::UseItemOn { hit }, w));
    }

    /// 第 `i` 个人站回自己的床边，不动。
    fn step_back(&mut self, i: usize) {
        self.on(i, |g, _| (g.player.pos, g.player.old_pos, g.player.delta) = (beside(i), beside(i), DVec3::ZERO));
    }

    /// 狼咬第 `i` 个人一下：和真的狼一样记进 `Mobs::out`，下一刻走生物时结算，在身体那一步之前。返回咬完这一刻的血量。
    fn bite(&mut self, i: usize, damage: f32) -> f32 {
        let from = head(i).as_dvec3() + DVec3::new(-1.0, 0.0, 0.5);
        self.g.mobs.out.hits.push((sim::mob::Kind::Wolf, damage, from, self.ids[i]));
        self.ticks(1);
        assert!(self.g.mobs.out.hits.is_empty(), "前提：这一口结算了");
        self.on(i, |g, _| g.player.vitals.health)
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

// village-blocks / 床有没有人 / 相对传送从起床处算
#[test]
fn 相对传送从起床处算() {
    for i in 0..2 {
        let mut control = Rig::new();
        control.sleep(i);
        let (pos, yaw) = control.on(i, |g, w| {
            g.wake(w);
            (g.player.pos, g.player.y_rot)
        });
        for (tail, dy, dx) in [("", 0.0, 0.0), (" ~20 ~15", 20.0, 15.0)] {
            let mut r = Rig::new();
            r.sleep(i);
            r.on(i, |g, w| {
                let out = g.execute(&format!("tp @s ~ ~5 ~{tail}"), PermissionLevel::Gamemasters, w);
                assert!(out.error.is_none(), "{:?}", out.error);
                assert_eq!(g.player.pos, pos + DVec3::Y * 5.0);
                assert_eq!((g.player.y_rot - yaw - dy).rem_euclid(360.0), 0.0);
                assert_eq!(g.player.x_rot, dx);
            });
            r.assert_left(i, "相对传送以后");
        }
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

// village-blocks / 床有没有人 / 挨打惊醒
#[test]
fn 挨打惊醒() {
    for i in 0..2 {
        let mut r = Rig::new();
        r.sleep(i);
        let health = r.bite(i, 4.0);
        assert!(health < 20.0 && health > 0.0, "前提：咬疼了、没咬死，血量 {health}");
        r.assert_left(i, "被咬以后");

        // 马上再躺下，还在无敌时间里，又挨一下更轻的
        r.step_back(i);
        r.click(i, foot(i));
        assert!(r.asleep(i), "前提：又睡下了");
        r.assert_bed(i, true, "又睡下以后");
        let (cooldown, last) = r.on(i, |g, _| (g.player.vitals.cooldown, g.player.vitals.last_hurt));
        assert!(cooldown > 11 && last > 1.0, "前提：无敌时间里（还剩 {cooldown} 刻），上一下更重（{last}）");
        let before = r.on(i, |g, _| g.player.vitals.health);
        let after = r.bite(i, 1.0);
        assert!(after >= before, "前提：这一下没扣血，从 {before} 到 {after}");
        r.assert_left(i, "无敌时间里挨打以后");
    }
}

/// [`SHIELD`] 取消过几次伤害。只有「不该醒的伤害」用它。
static BLOCKED: AtomicUsize = AtomicUsize::new(0);

/// 把每次伤害都取消掉的模组。
static SHIELD: ModDef = ModDef {
    id: "rmc_test_shield",
    deps: &[],
    init: |r| {
        r.on::<LivingIncomingDamage>(Prio::Normal, |e, _| {
            BLOCKED.fetch_add(1, Ordering::Relaxed);
            e.cancel = true;
        });
    },
};

// village-blocks / 床有没有人 / 不该醒的伤害（模组把伤害取消了）
#[test]
fn 不该醒的伤害() {
    for i in 0..2 {
        for shielded in [true, false] {
            let mut r = Rig::new();
            if shielded {
                r.g.lv.set_hooks(Arc::new(build(&[&SHIELD], &Env::default()).expect("测试模组应通过启动检查")));
            }
            r.sleep(i);
            let before = BLOCKED.load(Ordering::Relaxed);
            let health = r.bite(i, 4.0);
            let blocked = BLOCKED.load(Ordering::Relaxed) - before;
            if shielded {
                assert_eq!((blocked, health), (1, 20.0), "前提：这一口模组取消了，没掉血");
                r.ticks(5);
                assert!(r.asleep(i), "取消了的伤害不叫醒人");
                r.assert_bed(i, true, "伤害取消以后");
            } else {
                // 对照：没有这个模组，同样一口就醒
                assert!(blocked == 0 && health < 20.0 && health > 0.0, "前提：没有取消，咬疼了，血量 {health}");
                r.assert_left(i, "对照：没有取消的一口");
            }
        }
    }
}

// village-blocks / 床有没有人 / 不该醒的伤害（躺下之前刚挨了一下，同一刻接着躺下）
#[test]
fn 躺下之前挨的打() {
    for i in 0..2 {
        let mut r = Rig::new();
        // 玩家打玩家当场结算，生物咬的要等这一刻躺下以后才结算
        let (other, target) = (1 - i, r.ids[i]);
        r.on(other, |g, w| {
            (g.player.pos, g.player.old_pos) = (beside(i), beside(i));
            g.act(Action::Attack { entity: Pointed::Player(target) }, w);
        });
        let (health, roused) = r.on(i, |g, _| (g.player.vitals.health, g.player.vitals.roused));
        assert!(health < 20.0 && health > 0.0, "前提：打疼了、没打死，血量 {health}");
        assert!(roused && !r.asleep(i), "前提：挨的时候醒着，这一下还没走到身体那一步");
        r.click(i, foot(i));
        assert!(r.asleep(i), "躺下以前挨的打不叫醒人");
        r.assert_bed(i, true, "挨打以后躺下");
        r.ticks(5);
        assert!(r.asleep(i), "过几刻还睡着");
        r.assert_bed(i, true, "过几刻以后");
    }
}

// village-blocks / 床有没有人（正文：睡着时一直是 `true`；到早上那一刻被传送走，下一夜再睡，不会一躺下就被上次的早上叫醒）
#[test]
fn 到早上时被传送走再睡() {
    for i in 0..2 {
        let mut r = Rig::new();
        // 一个人睡就能跳夜
        assert!(r.g.lv.game_rules.set(Rule::PLAYERS_SLEEPING_PERCENTAGE, 1), "前提：规则改了");
        r.sleep(i);
        let called = (0..200).any(|_| {
            r.ticks(1);
            r.on(i, |g, _| g.morning)
        });
        assert!(called && r.asleep(i), "前提：到早上了，人要到下一刻才醒");
        r.on(i, |g, _| g.teleport(100.5, Some(64.0), 100.5));
        r.ticks(1);
        r.assert_left(i, "传送走以后");

        // 下一夜
        r.g.time.set(39000.0);
        r.g.lv.day = 39000.0;
        assert!(r.g.lv.is_night(), "前提：又是夜里");
        r.step_back(i);
        r.click(i, foot(i));
        assert!(r.asleep(i), "头一刻还睡着");
        r.assert_bed(i, true, "再躺下的头一刻");
        r.ticks(5);
        assert!(r.asleep(i), "过几刻还睡着");
        r.assert_bed(i, true, "再躺下几刻以后");
    }
}

// village-blocks / 床有没有人 / 睡着时死了或成了旁观者
#[test]
fn 睡着时死了或成了旁观者() {
    for i in 0..2 {
        let mut r = Rig::new();
        r.sleep(i);
        r.on(i, |g, _| g.player.hurt(Cause::Void, 99.0));
        r.ticks(1);
        assert!(!r.on(i, |g, _| g.player.alive()), "前提：死了，还没点重生");
        r.assert_left(i, "死了以后");

        let mut r = Rig::new();
        r.sleep(i);
        let o = r.on(i, |g, w| g.execute("gamemode spectator", PermissionLevel::Gamemasters, w));
        assert!(o.error.is_none(), "前提：命令成功，报错 {:?}", o.error);
        r.ticks(1);
        assert_eq!(r.on(i, |g, _| g.player.mode), GameMode::Spectator, "前提：成了旁观者");
        r.assert_left(i, "成了旁观者以后");
    }
}

// village-blocks / 床有没有人 / 同一刻点两张床
#[test]
fn 同一刻点两张床() {
    for i in 0..2 {
        let mut r = Rig::new();
        let second = i + 2;
        r.make_bed(second, false);
        r.press(i, foot(i));
        r.press(i, foot(second));
        for n in 0..20 {
            r.ticks(1);
            assert_eq!(r.on(i, |g, _| g.sleep.map(|s| s.0)), Some(head(i)), "第 {n} 刻：躺在头一张上");
            r.assert_bed(i, true, "头一张");
            r.assert_bed(second, false, "第二张");
        }
        r.on(i, |g, w| g.wake(w));
        r.ticks(1);
        r.assert_left(i, "起来以后，头一张");
        r.assert_bed(second, false, "起来以后，第二张");

        // 对照：站在同一个地方只点第二张，睡得下
        r.step_back(i);
        r.click(i, foot(second));
        assert_eq!(r.on(i, |g, _| g.sleep.map(|s| s.0)), Some(head(second)), "对照：第二张也够得着");
    }
}

// village-blocks / 床有没有人 / 从草床上传送走
#[test]
fn 从草床上传送走() {
    for i in 0..2 {
        let mut r = Rig::new();
        let b = reg();
        let straw = b.with(b.default_of("straw_bed").expect("应有草床"), "facing", "north");
        r.w.apply(&[(head(i).to_array(), b.with(straw, "part", "head")), (foot(i).to_array(), b.with(straw, "part", "foot"))]);
        r.click(i, foot(i));
        assert!(r.asleep(i), "前提：在草床上睡下了");
        r.ticks(5);
        assert_eq!([head(i), foot(i)].map(|p| b.block(r.at(p)).name), ["straw_bed"; 2], "前提：睡着时草床还在");
        assert!(r.g.drops.list.is_empty(), "前提：地上没有东西");
        r.on(i, |g, _| g.teleport(100.5, Some(64.0), 100.5));
        r.ticks(2);
        assert!(!r.asleep(i), "传送走应醒了");
        assert_eq!([head(i), foot(i)].map(|p| r.at(p)), [AIR; 2], "草床两半都没了");
        assert!(r.g.drops.list.is_empty(), "没有掉落物：{:?}", r.g.drops.list.iter().map(|d| d.stack.name()).collect::<Vec<_>>());
    }
}

// village-blocks / 床有没有人（正文：受伤惊醒；被别的玩家打）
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

// ---------------- 几个人开同一个箱子 ----------------

/// 走一刻，返回这一刻表现出来的箱子开关声（只留最后的 `open`、`close`）和 `p` 的盖子最后被告知开还是关。
fn lids(r: &mut Rig, p: IVec3) -> (Vec<String>, Option<bool>) {
    let shows = r.g.tick_all(&mut r.w, &mut [] as &mut [(u32, NoHost)]).shows;
    let word = |s: &Show| if let Show::Sound { sound, .. } = s { ["open", "close"].into_iter().find(|w| sound.ends_with(&format!("chest.{w}"))) } else { None };
    let sounds = shows.iter().filter_map(word).map(String::from).collect();
    let lid = shows.iter().filter_map(|s| if let Show::Lid { pos, open } = s { (*pos == p).then_some(*open) } else { None }).last();
    (sounds, lid)
}

/// 第 `i` 个人开着哪个方块的界面。
fn viewing(r: &mut Rig, i: usize) -> Option<Menu> {
    r.on(i, |g, _| g.menu.menu)
}

// village-blocks / 几个人开同一个箱子 / 开着时拆掉半个大箱子
#[test]
fn 开着时拆掉半个大箱子() {
    for i in 0..2 {
        for broken in 0..2 {
            let mut r = Rig::new();
            let b = reg();
            let chest = b.with(b.default_of("chest").expect("应有箱子"), "facing", "north");
            // 朝北的箱子，左半的另一半在东边（ChestBlock.getConnectedDirection）
            let at = foot(i) + IVec3::new(1, 0, 3);
            let halves = [at, at + IVec3::X];
            r.w.apply(&[(halves[0].to_array(), b.with(chest, "type", "left")), (halves[1].to_array(), b.with(chest, "type", "right"))]);
            let left = halves[1 - broken];
            let what = format!("第 {i} 个人，拆第 {broken} 半");

            let big = Menu::Chest(halves[0], Some(halves[1]));
            r.on(i, |g, w| g.open_menu(big, w.block(halves[0].x, halves[0].y, halves[0].z), w));
            assert_eq!(lids(&mut r, left), (vec!["open".to_string()], Some(true)), "前提：{what}：大箱子打开了");
            assert_eq!(viewing(&mut r, i), Some(big), "前提：{what}：开着大箱子的界面");

            edit(&mut r.w, &mut r.g.lv, |e| e.set(halves[broken], AIR));
            assert_eq!(b.get(r.at(left), "type"), Some("single"), "前提：{what}：剩下单个箱子");
            let (_, first) = lids(&mut r, left);
            let (_, second) = lids(&mut r, left);
            assert_eq!(viewing(&mut r, i), None, "{what}：界面关了");
            assert_eq!(second.or(first), Some(false), "{what}：剩下的那半合上盖子");

            r.on(i, |g, w| g.open_menu(Menu::Chest(left, None), w.block(left.x, left.y, left.z), w));
            assert_eq!(lids(&mut r, left), (vec!["open".to_string()], Some(true)), "{what}：再打开，响一次");
            r.on(i, |g, w| {
                let container_id = g.menu.id;
                g.act(Action::ContainerClose { container_id }, w)
            });
            assert_eq!(lids(&mut r, left), (vec!["close".to_string()], Some(false)), "{what}：再关上，响一次");
            assert_eq!(viewing(&mut r, i), None);
        }
    }
}

// village-blocks / 几个人开同一个箱子 / 开着箱子又开别的
#[test]
fn 开着箱子又开别的() {
    let mut r = Rig::new();
    let at = foot(0) + IVec3::new(1, 0, 3);
    let barrel = reg().with(reg().default_of("barrel").expect("应有木桶"), "open", "false");
    r.w.apply(&[(at.to_array(), barrel)]);
    let open = |r: &Rig| reg().get(r.at(at), "open");
    r.on(0, |g, w| g.open_menu(Menu::Chest(at, None), barrel, w));
    r.ticks(2);
    assert_eq!((open(&r), viewing(&mut r, 0)), (Some("true"), Some(Menu::Chest(at, None))), "前提：甲开着木桶");

    // 模组处理器交出的 `Cmd::OpenMenu` 排在这里，轮到甲时执行
    r.g.lv.asks.push(Cmd::OpenMenu { menu: VanillaMenu::EnderChest, title: None });
    r.ticks(1);
    assert!(matches!(viewing(&mut r, 0), Some(Menu::Ender(_))), "前提：甲换成开着末影箱的界面");
    assert_eq!(open(&r), Some("false"), "木桶合上了");
}
