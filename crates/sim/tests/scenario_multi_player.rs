//! 场景测试：multi-player（openspec 变更 multi-player-sim，specs/multi-player/spec.md）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装本文件的 `rmc_test_m`。
//!
//! 写法：
//! - 甲、乙是两个玩家，编号不固定：和次序有关的场景把"甲是 0 号、乙是 1 号"和反过来各跑一遍（[`BOTH`]）；
//! - 生物的场景用 `modtest::Flat`（y < 64 是石头，不会自己放动物；`grass` 为真时会放），直接调 `Mobs::tick_all`；
//! - 方块的场景用本文件的 [`Field`]，直接调 `Level::tick_all`、`Edits::explode`；
//! - 模组的 Goal 用 `modtest::testai` 的 `stalker` 和本文件的 [`TEST_M`]（一种只带跟食物 Goal 的生物）；
//!   野狼、野猪是 [`TEST_M`] 用 `modtest::testwild` 注册的（引擎自己没有会主动打人的、成群还手的动物）。

use glam::{DVec3, IVec3};
use modtest::testai::{self, STALKER};
use modtest::{Flat, RulesDir, block, stack, testwild};
use sim::Aabb;
use sim::behavior::BlockCtx;
use sim::hooks::{MobDrops, ModDef, Prio, Registrar};
use sim::item::Stack;
use sim::item_behavior::ItemBehaviour;
use sim::level::{Body, Event, Level, View};
use sim::mob::ai::EntityRef;
use sim::mob::types::{Attribute, AttributeSupplier, EntityClass, EntityTypeBuilder, Goal, MobCategory};
use sim::mob::{Env, Kind, Mob, Mobs, Out, PLAYER, Tie, Used, flag, is_player, player_id};
use sim::place::Edits;
use sim::thrown::ThrownHit;
use world::blocks::ItemProps;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 测试模组 ----------------

/// 只带跟食物 Goal 的生物 `rmc_test_m:follower`，吃小麦；会主动打人的野狼，挨了打还手的野猪；一砸就溅开的瓶子。
static TEST_M: ModDef = ModDef { id: "rmc_test_m", deps: &[], init: init_m };
const FOLLOWER: &str = "rmc_test_m:follower";
const WOLF: &str = "rmc_test_m:wolf";
const BOAR: &str = "rmc_test_m:boar";

fn init_m(r: &mut Registrar) {
    let class = EntityClass::animal().goal(1, Goal::Tempt { speed: 1.0, items: &["minecraft:wheat"], can_scare: false }).food(&["minecraft:wheat"]).should_drop_loot(false);
    let key = r.entity_type("follower", EntityTypeBuilder::of(class, MobCategory::Creature));
    r.entity_attributes(key, AttributeSupplier::animal().add(Attribute::MovementSpeed, 0.25));
    testwild::wolf(r);
    testwild::boar(r);
    r.item_with("bottle", ItemProps::of(), Bottle);
}

/// 砸到东西就溅开，说出正砸在谁身上。
struct Bottle;

impl ItemBehaviour for Bottle {
    fn on_projectile_hit(&self, c: &mut BlockCtx, hit: &ThrownHit) {
        c.edits().lv.splash(hit.pos, 0, Vec::new(), hit.entity);
    }
}

/// 记下生物掉落事件的种类和 `near` 在哪。
static DROPS_M: ModDef = ModDef { id: "rmc_test_m_drops", deps: &[], init: init_drops };

thread_local! {
    static DROPS: RefCell<Vec<(Kind, Option<DVec3>)>> = const { RefCell::new(Vec::new()) };
}

fn init_drops(r: &mut Registrar) {
    r.on::<MobDrops>(Prio::Normal, |ev, _| {
        DROPS.with(|l| l.borrow_mut().push((ev.kind, ev.near.map(|w| w.pos))));
        // 看手里东西的掉落：拿铁剑打死的多掉两根骨头
        if ev.near.is_some_and(|w| w.held == Some("iron_sword")) {
            ev.drops.extend(Stack::named("bone", 2));
        }
    });
}

/// 每个测试先调：装测试用的注册表（一个进程只装一次）。
fn setup() {
    modtest::install_test_mods_with(&[&testai::MOD, &TEST_M]);
}

// ---------------- 辅助：生物 ----------------

/// (甲的编号, 乙的编号) 的两种排法。
const BOTH: [(u16, u16); 2] = [(0, 1), (1, 0)];

fn at(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, 64.0, z)
}

/// n 号玩家站在 pos：生存模式，空手，白天。
fn person(n: u16, pos: DVec3) -> Env {
    Env {
        who: player_id(n),
        pos,
        eye: pos + DVec3::Y * 1.62,
        bbox: Aabb::at_feet(pos, 0.6, 1.8),
        seen: true,
        prey: true,
        sneaking: false,
        held: None,
        off: None,
        worn: [None; 4],
        look: DVec3::Z,
        aim: None,
        day: 6000.0,
        radius: 8,
        rain: false,
        thunder: false,
        clock: 6000,
        time: 0,
    }
}

/// 创造模式：看得见，打不着。
fn creative(e: Env) -> Env {
    Env { prey: false, ..e }
}

/// 按编号排好的一组玩家（0 号在前）。
fn group(a: Env, b: Env) -> [Env; 2] {
    if a.who > b.who { [a, b] } else { [b, a] }
}

fn kind(name: &str) -> Kind {
    Kind::named(name).unwrap_or_else(|| panic!("按全名查得到 {name}"))
}

fn mob(m: &Mobs, id: u32) -> &Mob {
    m.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

fn index(m: &Mobs, id: u32) -> usize {
    m.find(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

/// 草地：会自己放动物。
fn meadow() -> Flat {
    let mut w = Flat::default();
    w.grass = true;
    w
}

/// 水平距离。
fn flat(a: DVec3, b: DVec3) -> f64 {
    (a.x - b.x).hypot(a.z - b.z)
}

/// 走一刻，返回这一刻做了什么。
fn step(m: &mut Mobs, w: &Flat, players: &[Env]) -> Out {
    m.tick_all(w, players);
    let out = std::mem::take(&mut m.out);
    for &(p, b) in &out.blocks {
        w.set(p.into(), b);
    }
    out
}

/// 这一刻打中的都是哪几个玩家。
fn struck(out: &Out) -> impl Iterator<Item = u32> + '_ {
    out.hits.iter().map(|h| h.3)
}

/// 点一下动物；手里拿着的写在 `env.held`。
fn click(m: &mut Mobs, w: &Flat, id: u32, env: &Env) -> Used {
    let i = index(m, id);
    m.interact(i, env.held, env, &|p| View::block(w, p))
}

/// 一头牛。
fn a_cow(m: &mut Mobs, pos: DVec3) -> u32 {
    m.spawn(Kind::Cow, pos, false, false)
}

// ---------------- 辅助：方块 ----------------

/// 测试世界：y < 64 是石头，其余空气。
#[derive(Default)]
struct Field {
    over: HashMap<IVec3, BlockId>,
    /// 哪些区块的第 4 个区段（y 64..80）走随机刻。
    grow: HashSet<(i32, i32)>,
}

impl View for Field {
    fn block(&self, p: IVec3) -> BlockId {
        self.over.get(&p).copied().unwrap_or(if p.y < 64 { STONE } else { AIR })
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        if self.grow.contains(&(cx, cz)) { 1 << 4 } else { 0 }
    }
    fn roof(&self, _x: i32, _z: i32) -> i32 {
        64
    }
}

impl Field {
    /// 一整个区块的小麦（刚种下，地是湿的）。
    fn wheat(&mut self, (cx, cz): (i32, i32)) {
        let land = reg().with(block("farmland"), "moisture", "7");
        let crop = reg().with(block("wheat"), "age", "0");
        for x in 0..16 {
            for z in 0..16 {
                let p = IVec3::new(cx * 16 + x, 64, cz * 16 + z);
                self.over.insert(p, crop);
                self.over.insert(p - IVec3::Y, land);
            }
        }
        self.grow.insert((cx, cz));
    }

    /// 这个区块里 256 棵小麦各长到几龄；不是小麦了就 panic。
    fn ages(&self, (cx, cz): (i32, i32)) -> Vec<u32> {
        let mut out = Vec::new();
        for x in 0..16 {
            for z in 0..16 {
                let b = self.block(IVec3::new(cx * 16 + x, 64, cz * 16 + z));
                assert_eq!(reg().block(b).name, "wheat", "前提：地里还是小麦");
                out.push(reg().get(b, "age").expect("小麦有 age").parse().expect("age 是数"));
            }
        }
        out
    }

    fn write(&mut self, l: &[([i32; 3], BlockId)]) {
        self.over.extend(l.iter().map(|&(p, b)| (IVec3::from(p), b)));
    }

    fn tick(&mut self, lv: &mut Level, centers: &[IVec3], radius: i32) -> Vec<([i32; 3], BlockId)> {
        let l = lv.tick_all(&*self, centers, radius);
        self.write(&l);
        l
    }

    fn edit(&mut self, lv: &mut Level, f: impl FnOnce(&mut Edits)) {
        let l = {
            let mut e = Edits::new(&*self, lv);
            f(&mut e);
            e.flush();
            e.finish()
        };
        self.write(&l);
    }
}

/// 站在 pos 的 n 号玩家的身子。
fn body(n: u16, pos: DVec3) -> Body {
    Body { id: player_id(n), bbox: Aabb::at_feet(pos, 0.6, 1.8), eye: 1.62, living: true, shift: false, on_ground: true, kind: None, free: 0 }
}

/// 按编号排好的两个身子（0 号在前）。
fn bodies(a: Body, b: Body) -> Vec<Body> {
    if a.id > b.id { vec![a, b] } else { vec![b, a] }
}

/// 编号是 id 的身子排第几。
fn slot(lv: &Level, id: u32) -> usize {
    lv.bodies.iter().position(|b| b.id == id).expect("这个玩家在场")
}

// ---------------- 玩家的实体编号 ----------------

// multi-player / 玩家的实体编号 / 编号分得开
#[test]
fn 编号分得开() {
    setup();
    let ids = [0, 1, 100].map(player_id);
    assert_eq!(ids[0], PLAYER, "0 号的是 PLAYER");
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 3, "三个编号应互不相同：{ids:?}");
    assert!(ids.iter().all(|&i| is_player(i)), "都应是玩家：{ids:?}");
    let mut m = Mobs::new(1);
    let cow = m.spawn(Kind::Cow, at(0.5, 0.5), false, false);
    assert!(m.get(cow).is_some(), "前提：牛放下了");
    assert!(!is_player(cow), "牛的编号 {cow} 不应是玩家");
}

// ---------------- 生物按各玩家走刻 ----------------

/// 比较用：(编号, 种类, 位置, 血量, 目标)。
fn snapshot(m: &Mobs) -> Vec<(u32, Kind, DVec3, f32, u32)> {
    m.list.iter().map(|m| (m.id, m.kind, m.pos, m.health, m.target)).collect()
}

// multi-player / 生物按各玩家走刻 / 一个玩家时和原来一样
#[test]
fn 一个玩家时和原来一样() {
    setup();
    let make = || {
        let mut m = Mobs::new(20_261_226);
        let boar = m.spawn(kind(BOAR), at(5.5, 0.5), false, false);
        (meadow(), m, boar)
    };
    let ((wa, mut a, boar), (wb, mut b, _)) = (make(), make());
    let (mut fought, mut hits) = (false, 0);
    for t in 0..600 {
        // 慢慢走开，一路有新的区块
        let e = person(0, at(0.5 + t as f64 * 0.02, 0.5));
        if t == 50 {
            for (m, w) in [(&mut a, &wa), (&mut b, &wb)] {
                let i = index(m, boar);
                assert!(m.hurt(w, i, 1.0, PLAYER, Some(e.pos), 0.4), "前提：打中了野猪");
            }
        }
        a.tick(&wa, &e);
        let x = std::mem::take(&mut a.out);
        for &(p, id) in &x.blocks {
            wa.set(p.into(), id);
        }
        let y = step(&mut b, &wb, &[e]);
        assert_eq!(snapshot(&a), snapshot(&b), "第 {t} 刻两边的动物应逐只相同");
        assert_eq!((&x.hits, &x.push, &x.blocks), (&y.hits, &y.push, &y.blocks), "第 {t} 刻做的事应相同");
        fought |= a.list.iter().any(|m| m.target == PLAYER);
        hits += x.hits.len();
    }
    assert!(a.list.len() > 5, "前提：自然放出了动物，只有 {} 只", a.list.len());
    assert!(fought && hits > 0, "前提：野猪追着玩家打过");
}

/// 相距 1000 格的两个玩家（创造模式，免得牛躲人），各自旁边一头没养过的牛，走了 100 刻。
/// 返回 (世界, 生物, 两个玩家, 两头牛)。
fn far_apart() -> (Flat, Mobs, [Env; 2], [u32; 2]) {
    setup();
    let w = meadow();
    let mut m = Mobs::new(42);
    let players = [creative(person(0, at(0.5, 0.5))), creative(person(1, at(1000.5, 0.5)))];
    let cows = players.map(|p| {
        let id = m.spawn(Kind::Cow, p.pos + DVec3::X * 3.0, false, false);
        let i = index(&m, id);
        assert!(!m.list[i].has(flag::KEEP), "前提：没养过，走远了会收走");
        // 生过小牛的冷却，每走一刻少 1：看得出走了几刻
        m.list[i].age = 6000;
        id
    });
    for _ in 0..100 {
        step(&mut m, &w, &players);
    }
    (w, m, players, cows)
}

// multi-player / 生物按各玩家走刻 / 两个离得远的玩家
#[test]
fn 两个离得远的玩家() {
    let (_w, m, players, cows) = far_apart();
    for (p, cow) in players.iter().zip(cows) {
        let c = m.get(cow).unwrap_or_else(|| panic!("{} 旁边的牛应还在", p.pos));
        assert!(flat(c.pos, p.pos) < 32.0, "前提：牛没走出每刻都想的距离，在 {}", c.pos);
        assert_eq!(c.age, 5900, "{} 旁边的牛应走了 100 刻", p.pos);
        let placed = m.list.iter().filter(|o| !cows.contains(&o.id) && flat(o.pos, p.pos) < 168.0).count();
        assert!(placed > 0, "{} 周围应放过动物", p.pos);
    }
}

// multi-player / 生物按各玩家走刻 / 走开一个
#[test]
fn 走开一个() {
    let (w, mut m, players, cows) = far_apart();
    assert!(cows.iter().all(|&c| m.get(c).is_some()), "前提：两头都在");
    for _ in 0..5 {
        step(&mut m, &w, &players[..1]);
    }
    assert!(m.get(cows[1]).is_none(), "第二个玩家旁边的牛应收走了");
    assert!(m.get(cows[0]).is_some(), "第一个玩家旁边的牛应还在");
    // 需求正文：一个玩家都没有时什么都不走
    let (before, age) = (snapshot(&m), mob(&m, cows[0]).age);
    for _ in 0..5 {
        let out = step(&mut m, &w, &[]);
        assert!(out.events.is_empty() && out.hits.is_empty() && out.blocks.is_empty(), "没有玩家时不应做任何事");
    }
    assert_eq!((snapshot(&m), mob(&m, cows[0]).age), (before, age), "没有玩家时什么都不走");
}

// ---------------- 动物理该理的那个玩家 ----------------

// multi-player / 动物理该理的那个玩家 / 跟拿着吃的那个人走
#[test]
fn 跟拿着吃的那个人走() {
    setup();
    for (ja, yi) in BOTH {
        let (w, mut m) = (Flat::default(), Mobs::new(3));
        let cow = a_cow(&mut m, at(0.5, 0.5));
        let a = person(ja, at(3.5, 0.5));
        let b = Env { held: Some("wheat"), ..person(yi, at(-6.5, 0.5)) };
        let from = mob(&m, cow).pos;
        assert_eq!((flat(from, a.pos), flat(from, b.pos)), (3.0, 7.0), "前提：甲 3 格、乙 7 格");
        for _ in 0..200 {
            step(&mut m, &w, &group(a, b));
        }
        let d = flat(mob(&m, cow).pos, b.pos);
        assert!(d < 4.0, "甲是 {ja} 号：牛应走到乙跟前，离乙还有 {d} 格");
    }
}

/// 一只野狼在 (0.5, 0.5)，和这些玩家走 n 刻：每一刻的目标、打中的玩家。
fn wolf_with(players: &[Env], n: u32) -> (HashSet<u32>, Vec<u32>) {
    let (w, mut m) = (Flat::default(), Mobs::new(5));
    let wolf = m.spawn(kind(WOLF), at(0.5, 0.5), false, false);
    let (mut targets, mut hits) = (HashSet::new(), Vec::new());
    for _ in 0..n {
        let out = step(&mut m, &w, players);
        hits.extend(struck(&out));
        targets.insert(mob(&m, wolf).target);
    }
    targets.remove(&0);
    (targets, hits)
}

// multi-player / 动物理该理的那个玩家 / 旁边是创造模式的
#[test]
fn 旁边是创造模式的() {
    setup();
    for (ja, yi) in BOTH {
        let a = creative(person(ja, at(4.5, 0.5)));
        let b = person(yi, at(-6.5, 0.5));
        assert_eq!(wolf_with(&[b], 200).0, HashSet::from([b.who]), "前提：只有乙时野狼看得见他、会打他");
        assert_eq!(wolf_with(&[a], 200), (HashSet::new(), Vec::new()), "前提：只有甲时不打");
        let (targets, hits) = wolf_with(&group(a, b), 200);
        assert_eq!(targets, HashSet::from([b.who]), "甲是 {ja} 号：野狼的目标应变成乙，没有别人");
        assert!(!hits.is_empty(), "应打中过");
        assert!(hits.iter().all(|&h| h == b.who), "打中的记录应都写乙的编号：{hits:?}");
    }
}

/// 乙打了一头野猪：甲离它 2 格，乙 8 格。返回 (世界, 生物, 甲, 乙, 野猪)。
fn hit_boar(ja: u16, yi: u16) -> (Flat, Mobs, Env, Env, u32) {
    setup();
    let (w, mut m) = (Flat::default(), Mobs::new(9));
    let boar = m.spawn(kind(BOAR), at(0.5, 0.5), false, false);
    let (a, b) = (person(ja, at(2.5, 0.5)), person(yi, at(-7.5, 0.5)));
    for _ in 0..5 {
        step(&mut m, &w, &group(a, b));
    }
    assert_eq!(mob(&m, boar).target, 0, "前提：没挨打时野猪不打人");
    let i = index(&m, boar);
    assert!(m.hurt(&w, i, 1.0, b.who, Some(b.pos), 0.4), "前提：乙打中了");
    let p = mob(&m, boar).pos;
    assert!(flat(p, a.pos) < flat(p, b.pos), "前提：甲更近");
    (w, m, a, b, boar)
}

// multi-player / 动物理该理的那个玩家 / 还手找打它的人
#[test]
fn 还手找打它的人() {
    for (ja, yi) in BOTH {
        let (w, mut m, a, b, boar) = hit_boar(ja, yi);
        let mut hits = Vec::new();
        for t in 0..100 {
            let out = step(&mut m, &w, &group(a, b));
            hits.extend(struck(&out));
            assert_eq!(mob(&m, boar).target, b.who, "甲是 {ja} 号，第 {t} 刻：目标应是乙");
        }
        let d = flat(mob(&m, boar).pos, b.pos);
        assert!(d < 3.0, "野猪应追到乙跟前，离乙还有 {d} 格");
        assert!(!hits.is_empty() && hits.iter().all(|&h| h == b.who), "只应打中乙：{hits:?}");
    }
}

// multi-player / 动物理该理的那个玩家 / 目标不在了
#[test]
fn 目标不在了() {
    for (ja, yi) in BOTH {
        let (w, mut m, a, b, boar) = hit_boar(ja, yi);
        let mut hit = false;
        for _ in 0..200 {
            if !hit {
                hit = struck(&step(&mut m, &w, &group(a, b))).any(|h| h == b.who);
            }
        }
        assert!(hit && mob(&m, boar).target == b.who, "前提：野猪正在打乙");
        // 甲就站在乙原来的地方：要是把仇记到他头上，马上打得着
        let a = Env { who: a.who, ..person(ja, b.pos) };
        for t in 0..100 {
            let out = step(&mut m, &w, &[a]);
            assert_eq!(mob(&m, boar).target, 0, "甲是 {ja} 号，乙走后第 {t} 刻：目标应清掉");
            assert!(out.hits.is_empty(), "甲不应挨打：{:?}", out.hits);
        }
    }
}

// ---------------- 牵绳认人 ----------------

// multi-player / 牵绳认人 / 两个人各牵一头
#[test]
fn 两个人各牵一头() {
    setup();
    for (ja, yi) in BOTH {
        let (w, mut m) = (Flat::default(), Mobs::new(11));
        let walk = |n: u16, dir: f64, t: u32| person(n, at(0.5 + dir * (1.0 + t as f64 * 0.15), 0.5));
        let cows = [a_cow(&mut m, at(-0.5, 2.5)), a_cow(&mut m, at(1.5, 2.5))];
        // 甲往西、乙往东；各牵离自己远的那头，免得牛本来就在那边
        let owners = [(yi, 1.0), (ja, -1.0)];
        for (&cow, &(n, dir)) in cows.iter().zip(&owners) {
            let e = Env { held: Some("lead"), ..walk(n, dir, 0) };
            assert_eq!(click(&mut m, &w, cow, &e), Used::Spend, "前提：牵上了");
        }
        for t in 0..280 {
            let t = t.min(200);
            step(&mut m, &w, &group(walk(ja, -1.0, t), walk(yi, 1.0, t)));
        }
        for (&cow, &(n, dir)) in cows.iter().zip(&owners) {
            let (c, p) = (mob(&m, cow), walk(n, dir, 200));
            assert_eq!(c.leash, Some(Tie::Hand(p.who)), "{n} 号的牛应还牵在他手里");
            assert!(flat(c.pos, p.pos) < 7.0, "{n} 号的牛应跟着他：人在 {}，牛在 {}", p.pos, c.pos);
        }
    }
}

// multi-player / 牵绳认人 / 别人牵着的
#[test]
fn 别人牵着的() {
    setup();
    for (ja, yi) in BOTH {
        let (w, mut m) = (Flat::default(), Mobs::new(13));
        let post = IVec3::new(2, 64, 3);
        w.set(post, block("oak_fence"));
        let cow = a_cow(&mut m, at(0.5, 2.5));
        let (a, b) = (person(ja, at(-1.5, 0.5)), person(yi, at(2.5, 0.5)));
        let lead = |e: Env| Env { held: Some("lead"), ..e };
        assert_eq!(click(&mut m, &w, cow, &lead(a)), Used::Spend, "前提：甲牵上了");
        let held = Some(Tie::Hand(a.who));
        let dropped = |o: &Out| o.events.iter().any(|e| matches!(e, Event::Throw { stack, .. } if stack.name() == "lead"));

        step(&mut m, &w, &group(a, b));
        click(&mut m, &w, cow, &b);
        assert_eq!(mob(&m, cow).leash, held, "乙空手点：还是甲牵着");
        let used = click(&mut m, &w, cow, &lead(b));
        assert_ne!(used, Used::Spend, "乙的拴绳不应用掉");
        assert_eq!(mob(&m, cow).leash, held, "乙拿拴绳点：还是甲牵着");
        assert!(!m.tie(post, b.who), "乙没牵着东西，点栅栏拴不上");
        assert_eq!(mob(&m, cow).leash, held, "乙点栅栏：还是甲牵着");
        assert!(!dropped(&step(&mut m, &w, &group(a, b))), "没有拴绳掉在地上");
        assert_eq!(mob(&m, cow).leash, held, "走一刻以后还是甲牵着");
        // 对照：同一根栅栏，甲自己点就拴得上
        assert!(m.tie(post, a.who), "对照：甲点栅栏拴得上");
        assert_eq!(mob(&m, cow).leash, Some(Tie::Post(post)));
    }
}

// ---------------- 掉落照打死它的那个玩家算 ----------------

// multi-player / 掉落照打死它的那个玩家算 / 拿刀的是另一个人
#[test]
fn 拿刀的是另一个人() {
    setup();
    let rules = RulesDir::new();
    let hooks = Arc::new(sim::hooks::build(&[&testai::MOD, &TEST_M, &DROPS_M], &sim::hooks::Env { rules_dir: rules.path().to_path_buf() }).expect("事件总线建得起来"));
    for (ja, yi) in BOTH {
        let (a, b) = (person(ja, at(-3.5, 0.5)), Env { held: Some("iron_sword"), ..person(yi, at(4.5, 2.5)) });
        // 同一个种子，只有动手的人不同：(事件里的 near, 掉了什么)
        let kill = |by: u32| {
            DROPS.with(|l| l.borrow_mut().clear());
            let (w, mut m) = (Flat::default(), Mobs::new(17));
            m.set_hooks(hooks.clone());
            let cow = a_cow(&mut m, at(0.5, 0.5));
            step(&mut m, &w, &group(a, b));
            let i = index(&m, cow);
            assert!(m.hurt(&w, i, 999.0, by, None, 0.0) && !m.list[i].alive(), "前提：打死了");
            let mut drops: HashMap<&'static str, u32> = HashMap::new();
            for e in &m.out.events {
                if let Event::Throw { stack, .. } = e {
                    *drops.entry(stack.name()).or_default() += stack.count as u32;
                }
            }
            let seen = DROPS.with(|l| l.borrow().clone());
            assert_eq!(seen.len(), 1, "掉落事件触发一次");
            assert_eq!(seen[0].0, Kind::Cow);
            (seen[0].1, drops)
        };
        let (near_b, mut drops_b) = kill(b.who);
        let (near_a, drops_a) = kill(a.who);
        assert_eq!(near_b, Some(b.pos), "乙打死的，near 应是乙的位置");
        assert_eq!(near_a, Some(a.pos), "甲打死的，near 应是甲的位置");
        assert!(drops_a.contains_key("beef"), "前提：牛有东西掉：{drops_a:?}");
        // 多的两根骨头只该算给拿剑的乙
        assert_eq!((drops_b.remove("bone"), drops_a.get("bone")), (Some(2), None), "骨头只该乙有：甲 {drops_a:?}");
        // 去掉多的那几份以后应一模一样
        assert_eq!(drops_b, drops_a, "乙打死的应只比甲打死的多骨头");
    }
}

// ---------------- 模组的 Goal 看得到每个玩家 ----------------

// multi-player / 模组的 Goal 看得到每个玩家 / 模组生物找目标
#[test]
fn 模组生物找目标() {
    setup();
    assert_eq!(EntityRef::Player, EntityRef::Human(PLAYER), "EntityRef::Player 是 0 号");
    for (ja, yi) in BOTH {
        let a = creative(person(ja, at(4.5, 0.5)));
        let b = person(yi, at(-7.5, 0.5));
        let run = |players: &[Env], n: u32| {
            let (w, mut m) = (Flat::default(), Mobs::new(19));
            let id = m.spawn(kind(STALKER), at(0.5, 0.5), false, false);
            let (mut target, mut hits) = (None, Vec::new());
            for _ in 0..n {
                hits.extend(struck(&step(&mut m, &w, players)));
                target = target.or(mob(&m, id).target_ref());
            }
            (target, mob(&m, id).target_ref(), hits)
        };
        assert_eq!(run(&[a], 60), (None, None, Vec::new()), "前提：只有创造模式的甲时没有目标");
        let (first, last, hits) = run(&group(a, b), 200);
        assert_eq!((first, last), (Some(EntityRef::Human(b.who)), Some(EntityRef::Human(b.who))), "甲是 {ja} 号：目标应是乙");
        assert!(!hits.is_empty() && hits.iter().all(|&h| h == b.who), "打中的应都是乙：{hits:?}");
    }
}

// multi-player / 模组的 Goal 看得到每个玩家 / 模组生物跟食物
#[test]
fn 模组生物跟食物() {
    setup();
    for (ja, yi) in BOTH {
        let (w, mut m) = (Flat::default(), Mobs::new(23));
        let id = m.spawn(kind(FOLLOWER), at(0.5, 0.5), false, false);
        let a = person(ja, at(3.5, 0.5));
        let b = person(yi, at(-6.5, 0.5));
        let from = mob(&m, id).pos;
        for _ in 0..40 {
            step(&mut m, &w, &group(a, b));
        }
        assert_eq!(mob(&m, id).pos, from, "前提：没人拿食物时它不动");
        let b = Env { held: Some("wheat"), ..b };
        for _ in 0..200 {
            step(&mut m, &w, &group(a, b));
        }
        let d = flat(mob(&m, id).pos, b.pos);
        assert!(d < 3.0, "甲是 {ja} 号：应走到乙跟前，离乙还有 {d} 格");
    }
}

// ---------------- 区块刻走各玩家周围的并集 ----------------

/// 区块中间的一格。
fn center((cx, cz): (i32, i32)) -> IVec3 {
    IVec3::new(cx * 16 + 8, 64, cz * 16 + 8)
}

// multi-player / 区块刻走各玩家周围的并集 / 两处都长
#[test]
fn 两处都长() {
    setup();
    // 相距 63 个区块 = 1008 格
    let fields = [(0, 0), (63, 0)];
    let make = || {
        let mut f = Field::default();
        fields.iter().for_each(|&c| f.wheat(c));
        (f, Level::new(29))
    };
    // 对照：只有第一个中心时，第一处长、第二处一棵也不长
    let (mut f, mut lv) = make();
    for _ in 0..3000 {
        f.tick(&mut lv, &[center(fields[0])], 1);
    }
    assert!(f.ages(fields[0]).iter().any(|&a| a > 0), "前提：小麦在这个世界里会长");
    assert!(f.ages(fields[1]).iter().all(|&a| a == 0), "前提：没有中心的那处不长");

    let (mut f, mut lv) = make();
    let centers = fields.map(center);
    let mut ripe = [false; 2];
    for t in 0..100_000 {
        f.tick(&mut lv, &centers, 1);
        if t % 100 == 0 {
            ripe = fields.map(|c| f.ages(c).contains(&7));
        }
        if ripe == [true; 2] {
            break;
        }
    }
    assert_eq!(ripe, [true; 2], "两处都应有长熟的小麦");
}

// multi-player / 区块刻走各玩家周围的并集 / 重叠的不走两遍
#[test]
fn 重叠的不走两遍() {
    setup();
    let run = |centers: &[IVec3]| {
        let (mut f, mut lv) = (Field::default(), Level::new(31));
        [(0, 0), (1, 0), (-2, 2)].into_iter().for_each(|c| f.wheat(c));
        let mut log = Vec::new();
        for _ in 0..2000 {
            log.push(f.tick(&mut lv, centers, 2));
        }
        log
    };
    let one = run(&[IVec3::new(3, 64, 3)]);
    let two = run(&[IVec3::new(3, 64, 3), IVec3::new(12, 64, 9)]);
    assert!(one.iter().map(Vec::len).sum::<usize>() > 50, "前提：2000 刻里有不少方块改动");
    for (t, (a, b)) in one.iter().zip(&two).enumerate() {
        assert_eq!(a, b, "第 {t} 刻的方块改动应相同");
    }
}

// ---------------- 世界里的东西认得是哪个玩家 ----------------

// multi-player / 世界里的东西认得是哪个玩家 / 一个在墙后
#[test]
fn 一个在墙后() {
    setup();
    for (ja, yi) in BOTH {
        let (mut f, mut lv) = (Field::default(), Level::new(37));
        // 乙在 3 格厚的石墙后面
        for x in -6..=-4 {
            for y in 64..=72 {
                for z in -8..=8 {
                    f.over.insert(IVec3::new(x, y, z), STONE);
                }
            }
        }
        let (a, b) = (body(ja, at(3.5, 0.5)), body(yi, at(-7.5, 0.5)));
        lv.bodies = bodies(a, b);
        f.edit(&mut lv, |e| e.explode(DVec3::new(0.5, 65.0, 0.5), 4.0));
        let seen: Vec<&Vec<f32>> = lv.events.iter().filter_map(|e| if let Event::Explode { seen, .. } = e { Some(seen) } else { None }).collect();
        assert_eq!(seen.len(), 1, "爆炸一次");
        assert_eq!(seen[0].len(), 2, "每个玩家各一项");
        let (sa, sb) = (seen[0][slot(&lv, a.id)], seen[0][slot(&lv, b.id)]);
        assert!(sa > 0.9, "甲是 {ja} 号：甲露出的应大于 0.9，实际 {sa}");
        assert_eq!(sb, 0.0, "甲是 {ja} 号：乙应一点没露");
    }
}

// multi-player / 世界里的东西认得是哪个玩家 / 铁砧砸到第二个人
#[test]
fn 铁砧砸到第二个人() {
    setup();
    for (ja, yi) in BOTH {
        let (mut f, mut lv) = (Field::default(), Level::new(41));
        let (a, b) = (body(ja, at(0.5, 0.5)), body(yi, at(8.5, 8.5)));
        lv.bodies = bodies(a, b);
        // 乙脚下是 y = 64，铁砧在 5 格高的地方
        f.edit(&mut lv, |e| e.set(IVec3::new(8, 69, 8), block("anvil")));
        let mut squashed = Vec::new();
        for _ in 0..60 {
            f.tick(&mut lv, &[IVec3::new(0, 64, 0)], 1);
            for e in std::mem::take(&mut lv.events) {
                if let Event::Squash { body, damage } = e {
                    squashed.push((lv.bodies[body].id, damage));
                }
            }
        }
        assert!(lv.falling.is_empty() && f.block(IVec3::new(8, 69, 8)) == AIR, "前提：铁砧落地了");
        // 5 格：每格 2 点，头一格不算
        assert_eq!(squashed, [(b.id, 8.0)], "甲是 {ja} 号：应只有一条，写的是乙");
    }
}

// multi-player / 世界里的东西认得是哪个玩家 / 第二个人的烟花
#[test]
fn 第二个人的烟花() {
    setup();
    for (ja, yi) in BOTH {
        let (mut f, mut lv) = (Field::default(), Level::new(43));
        let a = at(0.5, 0.5);
        let b = |t: u32| at(3.5 + t as f64 * 0.5, 0.5);
        lv.launch(b(0), None, &stack("firework_rocket", 1), player_id(yi));
        // 最短也飞 10 刻
        for t in 1..=10 {
            lv.bodies = bodies(body(ja, a), body(yi, b(t)));
            f.tick(&mut lv, &[IVec3::new(0, 64, 0)], 1);
            assert_eq!(lv.rockets.len(), 1, "前提：第 {t} 刻烟花还在");
            let p = lv.rockets[0].pos;
            assert!(lv.bodies[slot(&lv, player_id(yi))].bbox.inflate(DVec3::splat(0.1)).intersects_segment(p, p + DVec3::Y * 0.01), "甲是 {ja} 号，第 {t} 刻：烟花应在乙身上，乙在 {}，烟花在 {p}", b(t));
        }
        let p = lv.rockets[0].pos;
        assert!(flat(p, a) > 7.0, "不应跟着甲，烟花在 {p}");
    }
}

/// 扔一瓶，一直走到碎：(第几刻碎的, 正砸在谁身上)。
fn throw(who: &[Body], pos: DVec3, vel: DVec3, by: u32) -> (u32, Option<u32>) {
    let (mut f, mut lv) = (Field::default(), Level::new(47));
    lv.bodies = who.to_vec();
    lv.throw_item(pos, vel, stack("rmc_test_m:bottle", 1), 0.05, by);
    for t in 1..=60 {
        f.tick(&mut lv, &[IVec3::new(0, 64, 0)], 1);
        for e in std::mem::take(&mut lv.events) {
            if let Event::Splash { direct, .. } = e {
                return (t, direct);
            }
        }
    }
    panic!("60 刻还没碎");
}

// multi-player / 世界里的东西认得是哪个玩家 / 正文：扔出去的瓶子前 4 刻只放过扔它的人（没有单独的场景）
#[test]
fn 瓶子只放过扔它的人() {
    setup();
    for (ja, yi) in BOTH {
        // 瓶子从乙身后出手，第 1 刻进到乙身子里，第 3 刻到甲身上
        let (a, b) = (body(ja, at(2.0, 0.5)), body(yi, at(0.5, 0.5)));
        let all = bodies(a, b);
        let behind = at(0.0, 0.5) + DVec3::Y * 1.5;
        assert!(behind.x < b.bbox.min.x, "前提：从乙的身子外面出发");
        assert_eq!(throw(&all, behind, DVec3::X * 0.7, b.id), (3, Some(a.id)), "乙是 {yi} 号：乙扔的应越过乙、砸中甲");
        // 不是乙扔的就不放过乙
        assert_eq!(throw(&all, behind, DVec3::X * 0.7, a.id), (1, Some(b.id)), "甲扔的不放过乙");
        assert_eq!(throw(&all, behind, DVec3::X * 0.7, 0), (1, Some(b.id)), "不是人扔的谁都不放过");
        // 从谁的身子里面出发就穿过谁，不管是谁扔的（`AABB.clip` 只认进去的那一面）
        let inside = at(0.5, 0.5) + DVec3::Y * 1.5;
        assert_eq!(throw(&all, inside, DVec3::X * 0.7, 0), (2, Some(a.id)), "从乙身子里出发的穿过乙、砸中甲");
    }
}

// multi-player / 世界里的东西认得是哪个玩家 / 正文：放过扔它的人正好 4 刻
#[test]
fn 瓶子前四刻放过扔它的人() {
    setup();
    for (ja, yi) in BOTH {
        // 甲在后面，碰不着
        let (a, b) = (body(ja, at(0.5, 0.5)), body(yi, at(8.5, 0.5)));
        // 往乙身上扔：速度 0.7、阻力 0.99，走 3、4、5 刻是 2.06、2.73、3.40 格；乙的盒子从 x = 8.2 起，第 4、5 刻放宽 0.1、0.15
        let toward = |x: f64, by: u32| throw(&bodies(a, b), at(x, 0.5) + DVec3::Y * 1.6, DVec3::X * 0.7, by);
        assert_eq!(toward(5.7, 0), (4, Some(b.id)), "前提：这样扔第 4 刻进到乙身子里");
        assert_eq!(toward(5.7, b.id).1, None, "第 4 刻还放过乙，之后从里面穿出去，落在地上");
        assert_eq!(toward(5.0, 0), (5, Some(b.id)), "前提：这样扔第 5 刻进到乙身子里");
        assert_eq!(toward(5.0, b.id), (5, Some(b.id)), "第 5 刻不放过了，砸到乙自己");
    }
}
