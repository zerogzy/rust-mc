//! 场景测试：村子的夜里（openspec 变更 vanilla-extra-curing，specs/vanilla-extra-village-night/spec.md）：僵尸打村民、
//! 穿过村子、围攻，不读官方 jar 的。用村民测试的 [`Town`]，和平常玩一样走刻。

use crate::vanilla_extra::kind;
use crate::villager::{Flat, Town, at, block, town};
use glam::{DVec3, IVec3};
use modtest::sim;
use sim::gamerules::{Difficulty, Rule};
use sim::mob::ai::EntityRef;
use sim::mob::brain_ai::Activity;
use sim::mob::flag;
use sim::player::GameMode;
use std::collections::BTreeSet;
use world::{BlockId, STONE};

/// 天黑以后；避开 18000 刻（那一刻抽围攻）。
const NIGHT: f64 = 15_000.0;
const NOON: f64 = 6_000.0;
const DAY: f64 = 24_000.0;

// ---------------- 辅助 ----------------

fn center(p: IVec3) -> DVec3 {
    p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

/// 玩家是创造模式：怪物打不着，不会去找他。白天也晒不到太阳。
fn quiet(day: f64) -> Town {
    let mut t = town(Flat::default(), day);
    t.w.shade = true;
    t.g.player.mode = GameMode::Creative;
    t
}

fn spawn(t: &mut Town, name: &str, p: IVec3) -> u32 {
    t.g.mobs.spawn(kind(name), center(p), false, false)
}

fn stand(t: &mut Town, p: IVec3) {
    (t.g.player.pos, t.g.player.old_pos) = (center(p), center(p));
}

/// 让这个兴趣点有人占着。
fn occupy(t: &mut Town, p: IVec3) {
    // 走一刻，放下的方块才登记成兴趣点
    t.tick();
    assert_eq!(t.g.mobs.poi.take(|_| true, |_, q| q == p, p, 1), Some(p), "前提：{p} 占得到");
    t.tick();
    assert!(t.g.mobs.poi.type_at(p).is_some() && t.g.mobs.poi.free_tickets(p) == 0, "前提：{p} 有人占着");
}

/// 按在原地走，直到盯上 `prey`。
fn until_aimed(t: &mut Town, id: u32, prey: u32) {
    let start = t.mob(id).pos;
    // 每两刻五分之一的机会找一次目标：200 刻都没找的机会是 0.8^100，约 2e-10
    for _ in 0..200 {
        t.tick();
        let m = t.g.mobs.get_mut(id).expect("还在");
        (m.pos, m.old) = (start, start);
        if m.target_ref() == Some(EntityRef::Mob(prey)) {
            return;
        }
    }
    panic!("200 刻里应盯上村民，现在盯着 {:?}", t.mob(id).target_ref());
}

// ---------------- 僵尸打村民 ----------------

/// 能力 vanilla-extra-village-night / 需求「僵尸打村民」 / 场景「打村民」
#[test]
fn 打村民() {
    // 走过去打，村民逃
    for name in ["zombie", "husk", "zombie_villager"] {
        let mut t = quiet(NIGHT);
        t.room(at(0, 0), 7);
        let (id, villager) = (spawn(&mut t, name, at(-5, 0)), t.villager(at(5, 0)));
        assert_eq!((t.mob(villager).pos - t.mob(id).pos).length(), 10.0, "前提：10 格外");
        assert_eq!((t.mob(id).target_ref(), t.mob(villager).health), (None, 20.0), "前提：没盯上谁，村民满血");
        until_aimed(&mut t, id, villager);
        let (mut fled, mut hurt) = (false, false);
        for _ in 0..2400 {
            t.tick();
            fled |= t.mob(villager).brain().is_some_and(|b| b.is_active(Activity::PANIC));
            hurt = t.mob(villager).health < 20.0;
            if hurt {
                break;
            }
        }
        assert!(hurt, "{name}：2400 刻里应追上打到村民，它在 {}，村民在 {}", t.mob(id).pos, t.mob(villager).pos);
        assert!(fled, "{name}：村民逃过");
    }

    // 盯上以后放一堵墙；村民站着不动
    let mut t = quiet(NIGHT);
    let (id, villager) = (spawn(&mut t, "zombie", at(-5, 0)), t.villager(at(5, 0)));
    t.g.mobs.get_mut(villager).expect("刚放的").set(flag::NO_AI, true);
    until_aimed(&mut t, id, villager);
    let wall: Vec<_> = (-60..=60).flat_map(|z| (64..68).map(move |y| (IVec3::new(0, y, z), STONE))).collect();
    t.set(&wall);
    // 对照：墙放好以后才来的看不见，不会盯上
    let late = spawn(&mut t, "zombie", at(-7, 3));
    // 要一直看得见的那种目标 60 刻看不见就放（`TargetGoal.unseenMemoryTicks`），这里走一倍
    for n in 1..=120 {
        t.tick();
        assert!(t.mob(id).pos.x < 0.0 && t.mob(late).pos.x < 0.0, "前提：都还在墙这边");
        assert_eq!(t.mob(id).target_ref(), Some(EntityRef::Mob(villager)), "隔着墙第 {n} 刻：还盯着");
        assert_eq!(t.mob(late).target_ref(), None, "隔着墙第 {n} 刻：没见过村民的不盯");
    }
}

// ---------------- 夜里穿过村子 ----------------

/// 正在穿过村子。
fn moving_through(t: &Town, id: u32) -> bool {
    let goals = t.mob(id).goal_selector();
    let g = goals.iter().find(|g| g.name == "MoveThroughVillageGoal").expect("前提：僵尸登记了 MoveThroughVillageGoal");
    g.running
}

/// 村里两张有人占着的床，一只僵尸在村子边上。
fn two_beds(day: f64) -> (Town, u32, [IVec3; 2]) {
    let mut t = quiet(day);
    let beds = [at(2, 8), at(14, 8)];
    for b in beds {
        t.bed(b);
        occupy(&mut t, b);
    }
    let start = at(-14, 8);
    assert!(t.g.mobs.poi.is_village(start) && !t.g.mobs.poi.is_village(start - IVec3::X * 16), "前提：在村子边上");
    let id = spawn(&mut t, "zombie", start);
    // 第一刻才有 Goal
    t.tick();
    assert_eq!(t.mob(id).target_ref(), None, "前提：没有要打的");
    (t, id, beds)
}

/// 能力 vanilla-extra-village-night / 需求「夜里穿过村子」 / 场景「一个一个走过去」
#[test]
fn 一个一个走过去() {
    let (mut t, id, beds) = two_beds(NIGHT);
    let mut near = [f64::INFINITY; 2];
    let mut waited = 0;
    // 停下的时候离床的中心 4 格加身宽 0.6 以内（`canContinueToUse`），一刻走不到半格
    while near.iter().any(|d| *d > 5.0) {
        assert!(waited < 4000, "4000 刻里应到过两张床跟前，最近离它们 {near:?}");
        t.tick();
        waited += 1;
        for (d, b) in near.iter_mut().zip(beds) {
            *d = d.min(t.mob(id).pos.distance(b.as_dvec3() + 0.5));
        }
    }
    // 两张都去过了就不再去：连着 200 刻（能挑 100 次）没动身
    let (mut still, mut waited) = (0, 0);
    while still < 200 {
        assert!(waited < 3000, "去过的床不该再去");
        t.tick();
        waited += 1;
        still = if moving_through(&t, id) { 0 } else { still + 1 };
    }

    // 白天：同样的摆法
    let (mut t, id, _) = two_beds(NOON);
    for n in 0..1000 {
        t.tick();
        assert!(!moving_through(&t, id), "白天第 {n} 刻：没有往床那边走");
    }
}

/// 能力 vanilla-extra-village-night / 需求「夜里穿过村子」 / 场景「走到一半砌了墙」
#[test]
fn 走到一半砌了墙() {
    let (mut t, id, beds) = two_beds(NIGHT);
    let mut waited = 0;
    while !moving_through(&t, id) || t.mob(id).pos.x < -10.0 {
        assert!(waited < 2000, "前提：走起来了，现在在 {}", t.mob(id).pos);
        t.tick();
        waited += 1;
    }
    let p = t.mob(id).pos;
    assert!(beds.iter().all(|b| p.distance(b.as_dvec3() + 0.5) > 7.0), "前提：还没到：{p}");
    // 四面砌死，身子占着的格子空着
    let (lo, hi) = ((p - DVec3::new(0.3, 0.0, 0.3)).floor().as_ivec3(), (p + DVec3::new(0.3, 0.0, 0.3)).floor().as_ivec3());
    let wall: Vec<_> = (lo.x - 1..=hi.x + 1)
        .flat_map(|x| (lo.z - 1..=hi.z + 1).flat_map(move |z| (64..68).map(move |y| IVec3::new(x, y, z))))
        .filter(|q| !((lo.x..=hi.x).contains(&q.x) && (lo.z..=hi.z).contains(&q.z)))
        .map(|q| (q, STONE))
        .collect();
    t.set(&wall);
    // 方块变了最多等 20 刻重新找路；走不到，走到最近的一格就算完，不会一直顶着墙
    let mut stopped = 0;
    for _ in 0..200 {
        t.tick();
        stopped += !moving_through(&t, id) as u32;
    }
    assert!(stopped > 100, "出不去就停，200 刻里只停了 {stopped} 刻");
}

// ---------------- 围攻 ----------------

/// 一共过几夜。每夜十分之一：一次都抽不中的机会是 0.9^140，约 4e-7。
const NIGHTS: u32 = 140;
/// 村子中间那个有人占着的堆肥桶。
const HEART: IVec3 = at(8, 8);

/// 一夜里来的僵尸：第几刻、在哪。
type Night = Vec<(u32, DVec3)>;

/// 一个村子（x、z 都是 -16～31），玩家站在 `player`，过 [`NIGHTS`] 夜，每夜来了哪些僵尸。
fn nights(player: IVec3, difficulty: Difficulty, monsters: bool) -> (Town, Vec<Night>) {
    nights_on(None, player, difficulty, monsters)
}

/// 同上，地面那一层是 `top`。
fn nights_on(top: Option<[BlockId; 4]>, player: IVec3, difficulty: Difficulty, monsters: bool) -> (Town, Vec<Night>) {
    let mut t = quiet(NOON);
    t.w.top = top;
    t.w.surface = true;
    // 近处的地都算见过以后再打开生成，这个距离以内引擎不再往没有群系的世界里补动物
    t.g.sim_radius = 4;
    t.g.lv.difficulty = difficulty;
    stand(&mut t, player);
    t.set(&[(HEART, block("composter"))]);
    occupy(&mut t, HEART);
    let poi = &t.g.mobs.poi;
    assert_eq!([-17, -16, 31, 32].map(|x| poi.is_village(at(x, 8))), [false, true, true, false], "前提：村子的范围");
    t.g.lv.game_rules.set(Rule::SPAWN_MOBS, 1);
    t.g.lv.game_rules.set(Rule::SPAWN_MONSTERS, monsters as i32);
    t.g.lv.game_rules.set(Rule::ADVANCE_TIME, 1);

    let zombie = kind("zombie");
    let mut out = Vec::new();
    for day in 1..=NIGHTS {
        // 过一个白天，上一夜的清掉
        t.g.time.set(day as f64 * DAY + NOON);
        t.tick();
        t.tick();
        t.g.mobs.list.clear();
        t.g.time.set(day as f64 * DAY + 17_998.0);
        let mut seen = BTreeSet::new();
        let mut night = Night::new();
        // 20 只，3 刻一只
        for n in 0..75 {
            t.tick();
            night.extend(t.g.mobs.list.iter().filter(|m| m.kind == zombie && seen.insert(m.id)).map(|m| (n, m.pos)));
        }
        assert!(t.g.time.now() > day as f64 * DAY + 18_070.0, "前提：时间在走，过了 18000 刻");
        out.push(night);
    }
    (t, out)
}

fn came(nights: &[Night]) -> usize {
    nights.iter().filter(|n| !n.is_empty()).count()
}

/// 能力 vanilla-extra-village-night / 需求「围攻」 / 场景「来一次」
#[test]
fn 来一次() {
    let player = at(8, 12);
    let (t, all) = nights(player, Difficulty::Normal, true);
    assert!(t.g.mobs.poi.is_village(player), "前提：玩家在村子里");
    // 抽中的和没抽中的都有：平均 14 夜，标准差 3.5，多于 34 夜的机会 3e-7
    let sieges = came(&all);
    assert!((1..=34).contains(&sieges), "{NIGHTS} 夜里来了 {sieges} 次");
    for (day, night) in all.iter().enumerate().filter(|(_, n)| !n.is_empty()) {
        assert!(night.len() <= 20, "第 {day} 夜：最多 20 只，来了 {}", night.len());
        for (n, p) in night {
            assert_eq!((n - night[0].0) % 3, 0, "第 {day} 夜：3 刻一只：{night:?}");
            assert!(t.g.mobs.poi.is_village(p.floor().as_ivec3()), "第 {day} 夜：{p} 在村子里");
            // 32 格外的一点两个方向各偏最多 8 格；取整以后最近的是 (14, 14)，19.8 格
            let d = (*p - center(player)).with_y(0.0).length();
            assert!(d > 19.7, "第 {day} 夜：{p} 离玩家 {d:.1} 格");
        }
        let ticks: BTreeSet<u32> = night.iter().map(|z| z.0).collect();
        assert_eq!(ticks.len(), night.len(), "第 {day} 夜：一次一只");
    }

    // 玩家在村子外面 22 格，32 格外的那一圈照样够得到村子；140 夜里一定抽中过
    let player = at(53, 8);
    let (t, all) = nights(player, Difficulty::Normal, true);
    assert!(!t.g.mobs.poi.is_village(player), "前提：玩家不在村子里");
    assert_eq!(came(&all), 0, "玩家不在村子里：一只没有");
}

/// 能力 vanilla-extra-village-night / 需求「围攻」正文「和平难度、不许怪物生成时没有」（没有单独的场景）
#[test]
fn 不许有怪物时不来() {
    for (difficulty, monsters) in [(Difficulty::Peaceful, true), (Difficulty::Normal, false)] {
        let (_, all) = nights(at(8, 12), difficulty, monsters);
        assert_eq!(came(&all), 0, "{difficulty:?}，生成怪物 {monsters}：一只没有");
    }
}

/// 能力 vanilla-extra-village-night / 需求「围攻」 / 场景「站不住的地方」
#[test]
fn 站不住的地方() {
    let mut t = quiet(18_000.0);
    // 左边一片石头，右边一片玻璃
    let on = |t: &Town, x0: i32| {
        let view = game::access::Sight(&t.w);
        (0..10).flat_map(|x| (0..10).map(move |z| at(x0 + x, z))).filter(|p| t.g.mobs.check_spawn_rules(&view, kind("zombie"), *p)).count()
    };
    let glass: Vec<_> = (0..10).flat_map(|x| (0..10).map(move |z| (at(40 + x, z) - IVec3::Y, crate::villager::block("glass")))).collect();
    t.set(&glass);
    // 天有多黑是自然生成那一步记的，要开着
    t.g.lv.game_rules.set(Rule::SPAWN_MOBS, 1);
    t.g.lv.game_rules.set(Rule::SPAWN_MONSTERS, 1);
    // 够不够黑要抽签，同一刻里各处抽到的一样，所以多看几刻
    let mut stone = 0;
    for _ in 0..40 {
        t.tick();
        stone += on(&t, 0);
        assert_eq!(on(&t, 40), 0, "玻璃上不来");
    }
    assert!(stone > 0, "前提：够黑，石头上放得下");

    // 真的来一次：四格里只有一格站得住，来的都落在那一格上
    let [glass, leaves, water] = ["glass", "oak_leaves", "water"].map(crate::villager::block);
    let (t, all) = nights_on(Some([STONE, glass, leaves, water]), at(8, 12), Difficulty::Normal, true);
    assert!(came(&all) > 0, "前提：来过");
    for p in all.iter().flatten().map(|z| z.1) {
        assert_eq!(sim::Blocks::block(&t.w, p.x.floor() as i32, 63, p.z.floor() as i32), STONE, "{p} 脚下站得住");
    }
}
