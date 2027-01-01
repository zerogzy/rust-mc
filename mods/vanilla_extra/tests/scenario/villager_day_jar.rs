//! 村民照官方 26.3 jar 里的作息表过日子（openspec 变更 vanilla-extra-villager-mob，规格 vanilla-extra-villager 的「一天怎么过」）。
//! 读本机的官方 jar，找不到 jar 就失败。

use crate::vanilla_extra::kind;
use crate::villager::{FIND, Flat, MORNING, Town, at, town};
use modtest::sim::mob::Mob;
use modtest::sim::mob::brain_ai::Activity;

/// 半夜；`villager_schedule` 里 12000 刻起睡觉。
const MIDNIGHT: f64 = 18000.0;

/// 早上放一只有床的村民，拨到半夜，等它自己睡下。
fn asleep() -> (Town, u32) {
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
    let mut t = town(Flat::default(), MORNING);
    t.room(at(0, 0), 7);
    t.bed(at(-4, -3));
    let id = t.villager(at(4, 4));
    for _ in 0..FIND {
        t.tick();
        assert!(!t.mob(id).is_sleeping(), "早上不睡");
    }
    t.g.time.set(MIDNIGHT);
    let n = (0..FIND).find(|_| {
        t.tick();
        t.mob(id).is_sleeping()
    });
    assert!(n.is_some(), "照作息表自己去睡");
    // 床的状态在睡下的这一刻或下一刻写
    t.tick();
    (t, id)
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「睡一夜」：时候到了由作息表换，不是测试定住的
#[test]
fn 照作息表睡一夜() {
    let (mut t, id) = asleep();
    assert!(t.mob(id).brain().expect("有 Brain").is_active(Activity::REST));
    // 第二天早上
    t.g.time.set(24_000.0 + MORNING);
    // 作息表隔 20 刻看一次，`WakeUp` 每刻看一次
    for _ in 0..25 {
        t.tick();
    }
    assert!(!t.mob(id).is_sleeping(), "起来");
    assert!(!t.occupied(at(-4, -3)), "床空出来");
}

/// 能力 vanilla-extra-villager / 需求「一天怎么过」 / 场景「半夜读档」
#[test]
fn 半夜读档() {
    let (mut t, id) = asleep();
    let bed = t.mob(id).sleeping_pos();
    assert_eq!(bed, Some(at(-4, -3)), "前提：睡在自己床上");
    // 和 `server::world` 读档一样：新的一只抄上存着的，放进还没有生物的世界
    let old = t.mob(id);
    let mut m = Mob::default();
    (m.kind, m.pos, m.yaw, m.health, m.flags) = (kind("villager"), old.pos, old.yaw, old.health, old.flags);
    m.load_ext(&old.save_ext(), &t.hooks);
    t.g.mobs.list.clear();
    t.g.mobs.restore(vec![m]);
    let [id] = t.villagers()[..] else { panic!("读出来应还是一只") };
    for n in 0..40 {
        t.tick();
        assert_eq!(t.mob(id).sleeping_pos(), bed, "第 {n} 刻还躺着");
        assert!(t.occupied(at(-4, -3)), "第 {n} 刻床还占着");
    }
}
