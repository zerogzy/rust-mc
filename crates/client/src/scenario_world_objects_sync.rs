//! 场景测试：展示框、盔甲架、落沙、TNT、闪电、倒下的树、活塞推着的方块由包更新
//! （openspec 变更 world-objects-sync，`specs/world-objects-sync/spec.md`，一个场景一个测试）。
//! 走 `Controller::frame`，每刻把 `Game` 里真的和副本放出来的影子比。点展示框的在 `scenario_block_prediction.rs`。

use crate::camera::Controller;
use crate::testkit::Flat;
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::item::Stack;
use sim::level::{Level, Moving};
use sim::player::GameMode;
use world::blocks::reg;

struct Stage {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
}

impl Stage {
    fn new() -> Self {
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
        c.game.time.set(6000.0);
        Self { c, w: Flat::default(), fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) }
    }

    fn lv(&mut self) -> &mut Level {
        &mut self.c.game.lv
    }

    fn tick(&mut self) {
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
        assert!(self.c.replica.unknown.is_empty(), "有没人认的包：{:?}", self.c.replica.unknown);
    }

    /// 副本放进一个空的 `Level`，和联机时一样。
    fn shadow(&self) -> Level {
        let mut lv = Level::new(0);
        self.c.replica.objects.shadow(&mut lv);
        lv
    }

    fn act(&mut self, f: impl FnOnce(&mut sim::place::Edits)) {
        crate::interact::edit(&mut self.w, &mut self.c.game.lv, f);
    }

    /// 两边看得见的都一样。副本按编号排，所以先排好再比。
    fn same(&self, when: &str) {
        let (real, copy) = (&self.c.game.lv, self.shadow());
        let near = |a: DVec3, b: DVec3| a.distance(b) < 1e-6;
        fn by<T: Clone>(l: &[T], key: impl Fn(&T) -> [i64; 4]) -> Vec<T> {
            let mut l = l.to_vec();
            l.sort_by_key(key);
            l
        }
        assert_eq!(by(&copy.frames, |f| [f.pos.x as i64, f.pos.y as i64, f.pos.z as i64, f.dir as i64]), by(&real.frames, |f| [f.pos.x as i64, f.pos.y as i64, f.pos.z as i64, f.dir as i64]), "{when}：展示框");
        macro_rules! moving {
            ($list:ident, $what:literal, $x:ident => $see:expr) => {
                let (a, b) = (by(&copy.$list, |t| [t.key as i64, 0, 0, 0]), by(&real.$list, |t| [t.key as i64, 0, 0, 0]));
                assert_eq!(a.iter().map(|$x| $see).collect::<Vec<_>>(), b.iter().map(|$x| $see).collect::<Vec<_>>(), "{when}：{}", $what);
                for (a, b) in a.iter().zip(&b) {
                    assert!(near(a.pos, b.pos) && near(a.old, b.old), "{when}：{} 在 {} → {}，应是 {} → {}", $what, a.old, a.pos, b.old, b.pos);
                }
            };
        }
        moving!(stands, "盔甲架", s => (s.key, s.yaw, s.gear.clone()));
        moving!(falling, "落沙", f => (f.key, f.id));
        moving!(tnt, "TNT", t => (t.key, t.fuse, t.barrel));
        moving!(thrown, "扔出去的", t => (t.key, t.item.clone(), t.life));
        let bolts = |l: &Level| by(&l.bolts, |b| [b.seed as i64, 0, 0, 0]).iter().map(|b| (b.seed, b.pos)).collect::<Vec<_>>();
        assert_eq!(bolts(&copy), bolts(real), "{when}：闪电");
        assert_eq!(copy.timber.len(), real.timber.len(), "{when}：倒下的树");
        for (a, b) in copy.timber.iter().zip(&real.timber) {
            assert_eq!((a.angle, a.angle_o, a.dir, a.branches, a.origin, a.hinge, &a.cells), (b.angle, b.angle_o, b.dir, b.branches, b.origin, b.hinge, &b.cells), "{when}：倒下的树");
            assert!(near(a.pos, b.pos) && near(a.old, b.old), "{when}：倒下的树的位置");
        }
        // `born`、`ticked` 只有推活塞的那边用，不发
        let moving = |l: &Level| {
            let mut v: Vec<_> = l.moving.iter().map(|(p, m)| (p.to_array(), Moving { born: 0, ticked: 0, ..*m })).collect();
            v.sort_by_key(|m| m.0);
            v
        };
        assert_eq!(moving(&copy), moving(real), "{when}：活塞推着的");
    }
}

fn block(name: &str) -> u32 {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

/// 一面石墙前面挂一个展示框，旁边站一个盔甲架。
fn furnish(s: &mut Stage) -> IVec3 {
    let p = IVec3::new(4, 65, 4);
    s.w.0.insert((p + IVec3::Z).to_array(), world::STONE);
    s.act(|e| {
        assert!(e.hang(p, 5, false), "前提：挂得上");
        assert!(e.put_stand(IVec3::new(8, 64, 4), 45.0), "前提：站得下");
    });
    p
}

// world-objects-sync / 物件由包更新 / 放上和拿掉
#[test]
fn 放上和拿掉() {
    let mut s = Stage::new();
    furnish(&mut s);
    // 盔甲架先落稳
    for t in 0..5 {
        s.tick();
        s.same(&format!("第 {t} 刻"));
    }
    assert_eq!((s.shadow().frames.len(), s.shadow().stands.len()), (1, 1));
    s.lv().frames.clear();
    s.lv().stands.clear();
    s.tick();
    assert!(s.c.replica.objects.is_empty(), "拿掉以后副本里不该还有");
}

// world-objects-sync / 物件由包更新 / 展示框里换东西
#[test]
fn 展示框里换东西() {
    let mut s = Stage::new();
    furnish(&mut s);
    s.tick();
    let sword = Stack::named("diamond_sword", 1).map(|x| Stack { damage: 7, ..x }.with_title(sim::item::Name::new("斩铁")));
    s.act(|e| assert!(e.use_frame(0, sword.clone()).0, "前提：放得进去"));
    s.tick();
    s.same("放进去以后");
    s.act(|e| _ = (e.use_frame(0, None), e.use_frame(0, None)));
    s.tick();
    s.same("转了以后");
    let f = s.shadow().frames[0].clone();
    assert_eq!((f.item, f.rot), (sword, 2));
}

// world-objects-sync / 物件由包更新 / 动着的
#[test]
fn 动着的() {
    let mut s = Stage::new();
    let at = |x: f64, y: f64| DVec3::new(x, y, 6.5);
    let sand = block("sand");
    s.lv().falling.push(sim::level::Falling { pos: at(3.5, 80.0), old: at(3.5, 80.0), vel: DVec3::ZERO, id: sand, time: 0, fall: 0.0, key: 0 });
    s.lv().tnt.push(sim::level::Tnt { pos: at(30.5, 70.0), old: at(30.5, 70.0), vel: DVec3::new(0.02, 0.2, 0.0), fuse: 30, barrel: false, key: 0, by: 0 });
    let bottle = Stack::named("glass_bottle", 1).expect("前提：有玻璃瓶");
    s.lv().throw_item(at(12.5, 75.0), DVec3::new(0.3, 0.4, 0.0), bottle, 0.03, 0);
    s.lv().strike_as(IVec3::new(-20, 64, 6), true);
    let mut most = 0;
    for t in 0..80 {
        s.tick();
        s.same(&format!("第 {t} 刻"));
        most = most.max(s.c.replica.objects.len());
    }
    assert_eq!(most, 4, "前提：四样同时在过");
    assert!(s.c.replica.objects.is_empty(), "都没了以后副本里不该还有");
}

// world-objects-sync / 物件由包更新 / 活塞推方块
#[test]
fn 活塞推方块() {
    let mut s = Stage::new();
    let p = IVec3::new(5, 64, 5);
    let piston = reg().with_bool(reg().with(block("piston"), "facing", "east"), "extended", false);
    s.act(|e| {
        e.set(p, piston);
        e.set(p + IVec3::X, world::STONE);
        e.set(p - IVec3::X, block("redstone_block"));
    });
    let mut most = 0;
    for t in 0..10 {
        s.tick();
        s.same(&format!("第 {t} 刻"));
        most = most.max(s.c.replica.objects.len());
    }
    assert_eq!(most, 2, "推着的石头和活塞头");
    assert_eq!(s.w.block(p.x + 2, p.y, p.z), world::STONE, "前提：推过去了");
    assert!(s.c.replica.objects.is_empty(), "推完就没有");
}

// world-objects-sync / 物件由包更新 / 倒下的树
#[test]
fn 倒下的树() {
    let mut s = Stage::new();
    let cells: Vec<_> = (0..12).map(|y| (IVec3::new(0, y, 0), block("oak_log"))).chain((0..200).map(|i| (IVec3::new(i % 7 - 3, 12 + i / 49, i / 7 % 7 - 3), block("oak_leaves")))).collect();
    let (pos, origin) = (DVec3::new(6.5, 64.0, 6.5), IVec3::new(6, 64, 6));
    s.lv().timber.push(sim::timber::Timber::replica(1, pos, DVec3::X, 0.0, std::sync::Arc::new(cells), 12, origin, DVec3::new(0.5, 0.0, 0.5)));
    s.tick();
    s.same("刚倒");
    // 不经 `tick_timber`（它要真的枝干方块）：自己按每刻的角度挪
    for t in 1..=5 {
        let a = t as f64 * 0.02;
        s.lv().timber[0].angle = a;
        s.c.replica.tick();
        let c = &mut s.c;
        c.local.sync(&mut c.game, &mut c.replica);
        assert_eq!(s.shadow().timber[0].angle, a, "第 {t} 次");
        assert_eq!(s.shadow().timber[0].cells, s.c.game.lv.timber[0].cells);
    }
}

// experience-orbs / 经验球的样子和声音 / 图标和颜色
#[test]
fn 经验球的图标和颜色() {
    for (value, icon) in [(1, 0), (3, 1), (7, 2), (17, 3), (2477, 10)] {
        assert_eq!(crate::things::orb_icon(value), icon, "{value} 点经验球的贴图格");
    }
    assert_eq!(crate::things::orb_color(0.0), [127, 255, 3, 128], "第 0 刻的红、绿、蓝和透明度");
}

// experience-orbs / 经验球的样子和声音 / 捡走
#[test]
fn 捡走一个经验球时响一声并飞向玩家() {
    let mut s = Stage::new();
    let away = s.c.game.player.pos;
    let spawn = away + DVec3::new(10.0, 0.25, 0.0);
    let xp_before = s.c.game.player.xp.total;
    let mut orb = sim::orb::Orb::new(spawn, DVec3::ZERO, 7);
    orb.count = 3;
    s.lv().add_orb(orb);
    let key = s.lv().orbs[0].key;

    let check_orb = |s: &Stage, count| {
        let [real] = s.c.game.lv.orbs.as_slice() else { panic!("世界里应恰有一叠经验球") };
        assert_eq!((real.key, real.value, real.count), (key, 7, count));
        let shadow = s.shadow();
        let [seen] = shadow.orbs.as_slice() else { panic!("影子里应恰有一叠经验球") };
        // 数量只在真实世界里记，影子用编号、点数和位置核对。
        assert_eq!((seen.key, seen.value), (key, 7));
        assert!(seen.pos.distance(real.pos) < 1e-6, "球的位置应同步：{} 与 {}", seen.pos, real.pos);
    };
    let orb_sounds = |s: &Stage| {
        s.fx.sounds.played.iter().filter(|(_, event, _, _)| event.contains("entity.experience_orb.")).cloned().collect::<Vec<_>>()
    };
    let target = |s: &Stage| {
        let player = &s.c.game.player;
        player.pos + DVec3::Y * (f64::from(player.eye_height) / 2.0)
    };

    // 先在 10 格外走一刻，让客户端认出球，再靠近拾取。
    s.tick();
    check_orb(&s, 3);
    assert_eq!(s.c.game.player.xp.total, xp_before);
    assert!(s.fx.orb_copies.is_empty(), "还没拾取时没有飞行副本");
    assert!(orb_sounds(&s).is_empty(), "还没拾取时没有经验球声音");
    let known_pos = s.shadow().orbs[0].pos;

    s.c.game.teleport(spawn.x - 0.5, Some(away.y), spawn.z);
    s.tick();
    check_orb(&s, 2);
    assert_eq!(s.c.game.player.xp.total, xp_before + 7, "一次拾取只给一份经验");
    let sounds = orb_sounds(&s);
    let [(category, event, volume, pitch)] = sounds.as_slice() else { panic!("拾取应恰响一声：{sounds:?}") };
    assert_eq!(*category, 7, "玩家声音类别");
    assert_eq!(event.strip_prefix("minecraft:").unwrap_or(event), "entity.experience_orb.pickup");
    assert!((*volume - 0.1).abs() < 1e-6, "拾取音量应为 0.1，实际为 {volume}");
    assert!((0.55..=1.25).contains(pitch), "拾取音高应在 0.55 到 1.25 之间，实际为 {pitch}");

    let [copy] = s.fx.orb_copies.as_slice() else { panic!("拾取时应恰有一个飞向玩家的副本") };
    assert_eq!(copy.by, s.c.game.id, "副本应飞向拾取者");
    let start = copy.pos(target(&s), 0.0);
    // 静止生成的球经过两刻，第二刻的下落和吸引合计位移不到 1/8 格。
    assert!(start.distance(known_pos) < 0.125, "副本应从已知球的位置附近出发：{start} 与 {known_pos}");
    for (age, samples) in [
        (0, [(0.5, 1.0 / 36.0), (1.0, 1.0 / 9.0)]),
        (1, [(0.0, 1.0 / 9.0), (1.0, 4.0 / 9.0)]),
        (2, [(0.0, 4.0 / 9.0), (1.0, 1.0)]),
    ] {
        if age > 0 {
            s.tick();
        }
        let [copy] = s.fx.orb_copies.as_slice() else { panic!("拾取后第 {age} 刻应恰有一个副本") };
        for (pt, fraction) in samples {
            let end = target(&s);
            let expected = start + (end - start) * fraction;
            let actual = copy.pos(end, pt);
            assert!(actual.distance(expected) < 1e-6, "第 {age} 刻加 {pt}：副本在 {actual}，应在 {expected}");
        }
        if age == 0 {
            // 冷却结束前退回 10 格外，余下两份留在原处。
            s.c.game.teleport(away.x, Some(away.y), away.z);
        }
    }

    s.tick();
    assert!(s.fx.orb_copies.is_empty(), "经过 3 刻后飞行副本应移除");
    check_orb(&s, 2);
    assert_eq!(s.c.game.player.xp.total, xp_before + 7, "退开后经验不再增加");
    assert_eq!(orb_sounds(&s), sounds, "飞行和移除期间没有再响拾取声");
}
