//! mod-entity-brain 能力在 sim 层的场景测试（openspec 变更 vanilla-extra-villagers，规格 `specs/mod-entity-brain/spec.md`）。
//!
//! 不在这里的：「随生物存档」的存了再读、旧存档的生物、认不得的在 `crates/client/src/scenario_mod_entity_brain.rs`；「活动和作息」的两个场景要读官方
//! jar，在 `mod_entity_brain_jar.rs`（归本机跑）。
//!
//! 约定：
//! - 用 `modtest::Game`（y < 64 是石头，其余空气）和测试模组 `rmc_test_ai` 里有 `Brain` 的生物（`modtest::testbrain`，
//!   它们各有什么行为、记什么，见那里的文件头）；
//! - 走一刻是世界和生物各走一刻（[`step`]）：行为按世界的游戏刻计时。生物交出来的方块改动（开门、关门）`Game` 不执行，
//!   [`step`] 像 `game` crate 那样替它写进世界；
//! - `Brain` 在生物的第一刻才建，[`spawn`] 放下以后先走两刻，等它落地；
//! - 期望值一律来自规格。

use glam::{DVec3, IVec3};
use modtest::testbrain::{A, ACTOR, ActorData, B, GO_ALL, GO_DICE, GO_FIRST, GO_GATE, GO_GROUP, GO_ORDER, GO_REFRESH, GO_TIMED, HURT_B, MARK, PLODDER, THINKER, UNUSED};
use modtest::{Game, RulesDir, testai};
use sim::mob::ai::EntityRef;
use sim::mob::brain_ai::memory::{CANT_REACH_WALK_TARGET_SINCE, DOORS_TO_CLOSE, HURT_BY, HURT_BY_ENTITY, LOOK_TARGET, NEAREST_PLAYERS, NEAREST_VISIBLE_PLAYER, PATH, WALK_TARGET};
use sim::mob::brain_ai::{Brain, GlobalPos, PositionTracker, SavedMemory, WalkTarget};
use sim::mob::{Kind, Mob, PLAYER};
use sim::place::Edits;
use sim::vitals::Cause;
use std::sync::Once;
use world::STONE;

// ---------------- 辅助（mod_entity_brain_jar、mod_entity_ai_doors 也用） ----------------

/// 给出官方 jar 的路径。作息整个进程只读一次，所以这几个文件里建一局之前都先给；没有 jar 时（CI 上）作息一直是闲着，
/// 不影响不看作息的场景。
fn official() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| modjar::set_official(assets::find_jar(None)));
}

/// 装着 `rmc_test_ai` 建一局，玩家在旁边 12 格，不挡路。规则目录随返回值一起活着。
pub(crate) fn game() -> (Game, RulesDir) {
    official();
    let rules = RulesDir::new();
    let mut g = Game::new(&[&testai::MOD], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = DVec3::new(3.5, 64.0, 12.5);
    g.player.old_pos = g.player.pos;
    (g, rules)
}

/// 世界和生物各走一刻，再把生物交出来的方块改动写进世界。
pub(crate) fn step(g: &mut Game) {
    g.tick(1);
    g.mob_ticks(1);
    let edits = std::mem::take(&mut g.mobs.out.edits);
    if edits.is_empty() {
        return;
    }
    let mut e = Edits::new(&g.world, &mut g.lv);
    for f in edits {
        f(&mut e);
    }
    e.flush();
    let l = e.finish();
    drop(e);
    for (p, b) in l {
        g.world.set(IVec3::from(p), b);
    }
}

pub(crate) fn steps(g: &mut Game, n: u32) {
    for _ in 0..n {
        step(g);
    }
}

/// 放一只成体，不走刻。
pub(crate) fn put_mob(g: &mut Game, name: &str, pos: DVec3) -> u32 {
    let kind = Kind::named(name).unwrap_or_else(|| panic!("前提：应有生物 {name}"));
    g.mobs.spawn(kind, pos, false, false)
}

/// 走到刚放下的生物都有了 `Brain`、落了地：头一刻身子还没往下压，不算站在地上，那时去哪都找不了路（原版也一样，
/// `GroundPathNavigation.canUpdatePath`），记下的目标当场就清掉。
pub(crate) fn land(g: &mut Game) {
    steps(g, 2);
    assert!(g.mobs.list.iter().all(|m| m.on_ground), "前提：走过两刻应都落了地");
}

/// 放一只成体，走到它落地，让它有 `Brain`。
fn spawn(g: &mut Game, name: &str, pos: DVec3) -> u32 {
    let id = put_mob(g, name, pos);
    land(g);
    assert!(mob(g, id).brain().is_some(), "前提：落地以后的 {name} 应有 Brain");
    id
}

pub(crate) fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("前提：生物 {id} 应还在"))
}

pub(crate) fn brain(g: &Game, id: u32) -> &Brain {
    mob(g, id).brain().expect("前提：应有 Brain")
}

pub(crate) fn brain_mut(g: &mut Game, id: u32) -> &mut Brain {
    let i = g.mobs.find(id).unwrap_or_else(|| panic!("前提：生物 {id} 应还在"));
    g.mobs.list[i].brain_mut().expect("前提：应有 Brain")
}

/// 记下走向 `to`，走到 `close` 格以内。
pub(crate) fn walk_to(g: &mut Game, id: u32, to: IVec3, close: i32) {
    brain_mut(g, id).set_memory(&WALK_TARGET, WalkTarget::block(to, 1.0, close));
    assert!(brain(g, id).has_memory(&WALK_TARGET), "前提：walk_target 应记得下");
}

/// 生物脚下那一格离 `to` 的曼哈顿距离。
pub(crate) fn far_from(g: &Game, id: u32, to: IVec3) -> i32 {
    let d = (mob(g, id).pos.floor().as_ivec3() - to).abs();
    d.x + d.y + d.z
}

/// 世界现在的游戏刻。
fn now(g: &Game) -> i64 {
    g.lv.time as i64
}

/// `actor` 记下的、`pick` 点头的事：(游戏刻, 什么事)。
fn log(g: &Game, id: u32, pick: impl Fn(&str) -> bool) -> Vec<(i64, String)> {
    let d = mob(g, id).data::<ActorData>().expect("前提：actor 应有字段 ActorData");
    d.log.iter().filter(|(_, what)| pick(what)).cloned().collect()
}

/// 只要名字的 [`log`]。
fn names(g: &Game, id: u32, pick: impl Fn(&str) -> bool) -> Vec<String> {
    log(g, id, pick).into_iter().map(|(_, what)| what).collect()
}

const AT: DVec3 = DVec3::new(0.5, 64.0, 0.5);

// ---------------- 记忆 ----------------

/// 能力 mod-entity-brain / 需求「记忆」 / 场景「到时间忘掉」
#[test]
fn 到时间忘掉() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    brain_mut(&mut g, id).set_memory_with_expiry(&A, 1, 5);
    assert_eq!(brain(&g, id).time_until_expiry(&A), Some(5), "前提：剩余应是 5 刻");
    steps(&mut g, 4);
    assert_eq!(brain(&g, id).memory(&A), Some(&1), "第 4 刻应还在");
    steps(&mut g, 6);
    assert_eq!(brain(&g, id).memory(&A), None, "第 10 刻应没有了");
}

/// 能力 mod-entity-brain / 需求「记忆」 / 场景「没登记的类型」
#[test]
fn 没登记的类型() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    let b = brain_mut(&mut g, id);
    b.set_memory(&B, 2);
    b.set_memory(&UNUSED, 3);
    assert_eq!(b.memory(&B), Some(&2), "前提：行为用到的类型应存得进去");
    assert_eq!(b.memory(&UNUSED), None, "感应器和行为都没用到的类型应查不到");
}

/// 能力 mod-entity-brain / 需求「记忆」 / 场景「空的列表」
#[test]
fn 空的列表() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, THINKER, AT);
    let b = brain_mut(&mut g, id);
    b.set_memory(&DOORS_TO_CLOSE, vec![GlobalPos([9, 64, 9])]);
    assert!(b.has_memory(&DOORS_TO_CLOSE), "前提：有一项的列表应记得下");
    b.set_memory(&DOORS_TO_CLOSE, Vec::new());
    assert!(!b.has_memory(&DOORS_TO_CLOSE) && b.memory(&DOORS_TO_CLOSE).is_none(), "写进空的列表以后应等于没有");
}

/// 能力 mod-entity-brain / 需求「走向目标和看着目标」 / 场景「头转过去」
#[test]
fn 头转过去() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, THINKER, AT);
    let i = g.mobs.find(id).expect("前提：生物应还在");
    let m = &mut g.mobs.list[i];
    // 东边是 −90 度
    (m.yaw, m.yaw_o, m.head, m.head_o) = (-30.0, -30.0, -30.0, -30.0);
    brain_mut(&mut g, id).set_memory(&LOOK_TARGET, PositionTracker::block(IVec3::new(10, 65, 0)));
    steps(&mut g, 20);
    let head = mob(&g, id).head;
    assert!((head + 90.0).abs() < 1.0, "头应转向正东（−90 度），实际 {head}");
}

/// 能力 mod-entity-brain / 需求「记忆」 / 场景「记着的生物没了」
#[test]
fn 记着的生物没了() {
    let (mut g, _r) = game();
    let other = put_mob(&mut g, PLODDER, DVec3::new(4.5, 64.0, 0.5));
    // 三只的感应器错开更新：清掉它不能靠哪个感应器刚好在这一刻更新
    let who = [-6.5, -3.5, 0.5].map(|x| put_mob(&mut g, THINKER, DVec3::new(x, 64.0, 0.5)));
    step(&mut g);
    for id in who {
        brain_mut(&mut g, id).set_memory(&HURT_BY_ENTITY, EntityRef::Mob(other));
    }
    step(&mut g);
    for id in who {
        assert_eq!(brain(&g, id).memory(&HURT_BY_ENTITY), Some(&EntityRef::Mob(other)), "前提：另一只还在的时候应一直记着");
    }
    g.mobs.list.retain(|m| m.id != other);
    step(&mut g);
    assert!(g.mobs.get(other).is_none(), "前提：另一只应已不在世界里");
    for id in who {
        assert_eq!(brain(&g, id).memory(&HURT_BY_ENTITY), None, "记着的生物移除以后走 1 刻，应没有这条记忆");
    }
}

/// 能力 mod-entity-brain / 需求「记忆」 / 场景「编号给了别人」
#[test]
fn 编号给了别人() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, THINKER, DVec3::new(0.5, 64.0, 0.5));
    brain_mut(&mut g, id).set_memory(&HURT_BY_ENTITY, EntityRef::Human(PLAYER));
    step(&mut g);
    assert_eq!(brain(&g, id).memory(&HURT_BY_ENTITY), Some(&EntityRef::Human(PLAYER)), "前提：玩家在的时候应一直记着");
    // 玩家走了，生物一刻没走，下一个人用同一个编号进来
    g.mobs.forget(PLAYER);
    step(&mut g);
    assert_eq!(brain(&g, id).memory(&HURT_BY_ENTITY), None, "记的是走了的那个人，不应算到用同一个编号的人头上");
}

/// 能力 mod-entity-brain / 需求「随生物存档」 / 场景「记着的位置坏了」
#[test]
fn 记着的位置坏了() {
    let broken = serde_json::json!({ "dimension": "minecraft:overworld", "pos": [0, i32::MAX, 0] });
    assert_eq!(GlobalPos::load(&broken), None, "世界外面的位置应当作读不出来");
    let good = serde_json::json!({ "dimension": "minecraft:overworld", "pos": [-30_000_000, -64, 30_000_000] });
    assert_eq!(GlobalPos::load(&good), Some(GlobalPos([-30_000_000, -64, 30_000_000])), "世界边上的位置应读得出来");
}

// ---------------- 感应器 ----------------

/// 能力 mod-entity-brain / 需求「感应器」 / 场景「按间隔更新」
#[test]
fn 按间隔更新() {
    let (mut g, _r) = game();
    let who = [-6.5, -3.5, 0.5, 3.5, 6.5].map(|x| put_mob(&mut g, ACTOR, DVec3::new(x, 64.0, 0.5)));
    let start = now(&g);
    steps(&mut g, 200);
    assert_eq!(now(&g), start + 200, "前提：世界应正好走了 200 刻");
    let mut first = Vec::new();
    for id in who {
        let at: Vec<i64> = log(&g, id, |w| w == "pulse").into_iter().map(|(t, _)| t).collect();
        assert_eq!(at.len(), 10, "200 刻里应更新 10 次，实际在 {at:?}");
        assert!(at.windows(2).all(|w| w[1] - w[0] == 20), "相邻两次都应隔 20 刻，实际在 {at:?}");
        first.push(at[0]);
    }
    assert!(first.iter().any(|t| *t != first[0]), "几只的第一次应随机错开，实际都在 {first:?}");
}

/// 能力 mod-entity-brain / 需求「感应器」 / 场景「隐身的玩家」
#[test]
fn 隐身的玩家() {
    let (mut g, _r) = game();
    let who = EntityRef::Human(PLAYER);
    let id = spawn(&mut g, THINKER, AT);
    steps(&mut g, 20);
    assert_eq!(brain(&g, id).memory(&NEAREST_VISIBLE_PLAYER), Some(&who), "前提：没隐身时看得见");
    // `Game` 只走生物，没有人替它抄谁隐身了
    g.mobs.invisible_players = vec![PLAYER];
    steps(&mut g, 20);
    assert_eq!(brain(&g, id).memory(&NEAREST_VISIBLE_PLAYER), None, "隐身以后 12 格外应看不见");
    assert_eq!(brain(&g, id).memory(&NEAREST_PLAYERS), Some(&vec![who]), "附近有谁不看隐身");
}

/// 能力 mod-entity-brain / 需求「感应器」 / 场景「先挨打后摔伤」
#[test]
fn 先挨打后摔伤() {
    let (mut g, _r) = game();
    let other = put_mob(&mut g, PLODDER, DVec3::new(4.5, 64.0, 0.5));
    let id = spawn(&mut g, THINKER, AT);
    let hurt = |g: &mut Game, damage, cause, by| {
        let i = g.mobs.find(id).expect("前提：生物应还在");
        // 两次要在同一刻里，中间不能有感应器更新：不等无敌时间过去
        g.mobs.list[i].invul = 0;
        assert!(g.mobs.hurt_from(&g.world, i, damage, cause, by, None, 0.0), "前提：应受了伤");
    };
    let bite = Cause::Mob(mob(&g, other).kind);
    // 只有别的生物打的：记得是谁
    hurt(&mut g, 1.0, bite, other);
    steps(&mut g, 20);
    assert_eq!(brain(&g, id).memory(&HURT_BY_ENTITY), Some(&EntityRef::Mob(other)), "前提：只挨打时应记下是谁打的");
    // 先忘掉上一次再清：还记着的时候，感应器每 20 刻又写回来
    steps(&mut g, 41);
    assert_eq!(brain(&g, id).memory(&HURT_BY), None, "前提：过了 40 刻应忘掉上一次");
    brain_mut(&mut g, id).erase_memory(&HURT_BY_ENTITY);

    hurt(&mut g, 1.0, bite, other);
    hurt(&mut g, 2.0, Cause::Fall, 0);
    steps(&mut g, 20);
    assert_eq!(brain(&g, id).memory(&HURT_BY), Some(&Cause::Fall), "应是后一次的原因");
    assert_eq!(brain(&g, id).memory(&HURT_BY_ENTITY), None, "后一次不是谁打的");
}

// ---------------- 行为 ----------------

/// 能力 mod-entity-brain / 需求「行为」 / 场景「跑到一半重新建」
#[test]
fn 跑到一半重新建() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    brain_mut(&mut g, id).set_memory(&GO_TIMED, true);
    steps(&mut g, 5);
    assert_eq!(names(&g, id, |w| w == "timed.start" || w == "timed.stop"), ["timed.start"], "前提：应正在跑");
    let b = brain_mut(&mut g, id);
    b.set_memory(&A, 7);
    b.set_memory(&GO_REFRESH, true);
    step(&mut g);
    let at = |what: &str| log(&g, id, |w| w == what).into_iter().map(|(t, _)| t).collect::<Vec<_>>();
    assert_eq!(at("refresh"), [now(&g)], "前提：这一刻应重新建过");
    assert_eq!(at("timed.stop"), [now(&g)], "正在跑的应在同一刻停");
    assert_eq!(brain(&g, id).memory(&A), Some(&7), "能存的记忆应还在");
    // 新的那个照样走：不能存的 GO_TIMED 没了，不再开始
    steps(&mut g, 20);
    assert_eq!(names(&g, id, |w| w == "timed.start").len(), 1, "没有了条件，不应再开始");
    assert!(log(&g, id, |w| w == "pulse").last().is_some_and(|p| p.0 > at_refresh(&g, id)), "新的感应器应在走");
}

fn at_refresh(g: &Game, id: u32) -> i64 {
    log(g, id, |w| w == "refresh")[0].0
}

/// 能力 mod-entity-brain / 需求「随生物存档」 / 场景「第一刻之前写记忆」
#[test]
fn 第一刻之前写记忆() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    brain_mut(&mut g, id).set_memory(&A, 7);
    let i = g.mobs.find(id).expect("前提：生物应还在");
    // 抄一只和存了再读一样：记忆打成包，Brain 等着重新建
    g.mobs.list[i] = g.mobs.list[i].clone();
    assert!(mob(&g, id).brain().is_none(), "前提：还没有重新建");
    assert!(g.mobs.hurt_from(&g.world, i, 1.0, Cause::Generic, 0, None, 0.0), "前提：应受了伤");
    assert_eq!(mob(&g, id).brain().and_then(|b| b.memory(&B)), Some(&HURT_B), "前提：挨打时应写了一条");
    step(&mut g);
    assert_eq!((brain(&g, id).memory(&A), brain(&g, id).memory(&B)), (Some(&7), Some(&HURT_B)), "两条都应在");
}

/// 能力 mod-entity-brain / 需求「行为」 / 场景「记忆条件不满足」
#[test]
fn 记忆条件不满足() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    let b = brain_mut(&mut g, id);
    b.set_memory(&A, 1);
    b.set_memory(&B, 1);
    steps(&mut g, 10);
    assert!(brain(&g, id).has_memory(&A) && brain(&g, id).has_memory(&B), "前提：两条记忆都应还在");
    assert_eq!(names(&g, id, |w| w.starts_with("cond")), Vec::<String>::new(), "B 有的时候不应开始");
    brain_mut(&mut g, id).erase_memory(&B);
    step(&mut g);
    assert_eq!(log(&g, id, |w| w.starts_with("cond")), [(now(&g), "cond.start".to_string())], "去掉 B 以后下一刻应开始");
}

/// 能力 mod-entity-brain / 需求「行为」 / 场景「时长到了」
#[test]
fn 时长到了() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    brain_mut(&mut g, id).set_memory(&GO_TIMED, true);
    step(&mut g);
    let start = now(&g);
    assert_eq!(log(&g, id, |w| w == "timed.start"), [(start, "timed.start".to_string())], "前提：应在这一刻开始");
    // 去掉开关，停了以后不再开始第二遍
    brain_mut(&mut g, id).erase_memory(&GO_TIMED);
    steps(&mut g, 80);
    let ran: Vec<i64> = log(&g, id, |w| w == "timed.tick").into_iter().map(|(t, _)| t - start).filter(|t| *t > 0).collect();
    assert_eq!(ran, (1..=60).collect::<Vec<i64>>(), "应一直跑到第 60 刻，第 61 刻不再跑");
    assert_eq!(log(&g, id, |w| w == "timed.stop"), [(start + 61, "timed.stop".to_string())], "应在第 61 刻停");
}

/// 能力 mod-entity-brain / 需求「行为」 / 场景「前面的先改了记忆」
#[test]
fn 前面的先改了记忆() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    brain_mut(&mut g, id).set_memory(&GO_ORDER, true);
    step(&mut g);
    let alone = now(&g);
    assert_eq!(log(&g, id, |w| w == "first" || w == "second"), [(alone, "second".to_string())], "前提：前一个不开始的时候，后一个应能开始");
    assert!(!brain(&g, id).has_memory(&MARK), "前提：这一刻开始之前没有 MARK，两个行为的记忆条件都满足");
    brain_mut(&mut g, id).set_memory(&GO_FIRST, true);
    step(&mut g);
    assert!(brain(&g, id).has_memory(&MARK), "前提：优先级 0 的行为应写了 MARK");
    assert_eq!(log(&g, id, |w| w == "first" || w == "second")[1..], [(now(&g), "first".to_string())], "同一刻里应只有优先级 0 的开始");
}

// ---------------- 一组行为 ----------------

/// 能力 mod-entity-brain / 需求「一组行为」 / 场景「只跑一个」
#[test]
fn 只跑一个() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    brain_mut(&mut g, id).set_memory(&GO_GROUP, true);
    steps(&mut g, 10);
    let group = |w: &str| ["g1.", "g2.", "g3."].iter().any(|p| w.starts_with(p));
    assert_eq!(names(&g, id, group), ["g2.start"], "应只有第二个开始了，而且还在跑");
}

/// 能力 mod-entity-brain / 需求「一组行为」 / 场景「全部试一遍」
#[test]
fn 全部试一遍() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    brain_mut(&mut g, id).set_memory(&GO_ALL, true);
    steps(&mut g, 10);
    let group = |w: &str| ["a1.", "a2.", "a3."].iter().any(|p| w.starts_with(p));
    assert_eq!(names(&g, id, group), ["a1.start", "a3.start"], "第一、第三个应都开始了，而且都还在跑");
}

/// 能力 mod-entity-brain / 需求「一组行为」 / 场景「按权重」
#[test]
fn 按权重() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    brain_mut(&mut g, id).set_memory(&GO_DICE, true);
    // 里面两个都是一刻做完的，每刻试一次
    steps(&mut g, 1000);
    let count = |name: &str| names(&g, id, |w| w == name).len();
    let (nine, one) = (count("nine"), count("one"));
    assert_eq!(nine + one, 1000, "前提：1000 刻应正好试了 1000 次，每次只开始一个");
    assert!((850..=950).contains(&nine), "权重 9 的应开始 850 到 950 次，实际 {nine}");
}

/// 能力 mod-entity-brain / 需求「一组行为」 / 场景「停下时清记忆」
#[test]
fn 停下时清记忆() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, ACTOR, AT);
    let b = brain_mut(&mut g, id);
    b.set_memory(&A, 1);
    b.set_memory(&B, 1);
    b.set_memory(&GO_GATE, true);
    step(&mut g);
    assert_eq!(names(&g, id, |w| w.starts_with("inner")), ["inner.start"], "前提：里面的行为应开始了");
    // 去掉开关，停了以后不再开始第二遍
    brain_mut(&mut g, id).erase_memory(&GO_GATE);
    let mut left = 20;
    while names(&g, id, |w| w == "inner.stop").is_empty() {
        assert!(brain(&g, id).has_memory(&A), "里面的行为还在跑时 A 应还在");
        assert!(left > 0, "前提：里面的行为应在 20 刻里停下");
        left -= 1;
        step(&mut g);
    }
    assert!(!brain(&g, id).has_memory(&A), "里面的行为都停了，A 应没有了");
    assert!(brain(&g, id).has_memory(&B), "没登记要清的 B 应还在");
}

// ---------------- 走向目标和看着目标 ----------------

/// 能力 mod-entity-brain / 需求「走向目标和看着目标」 / 场景「走到了」
#[test]
fn 走到了() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, THINKER, AT);
    let to = IVec3::new(10, 64, 0);
    assert_eq!(far_from(&g, id, to), 10, "前提：目标应在 10 格外");
    walk_to(&mut g, id, to, 1);
    let mut left = 200;
    while brain(&g, id).has_memory(&WALK_TARGET) {
        assert!(left > 0, "200 刻里应走到、清掉 walk_target，现在离目标 {} 格", far_from(&g, id, to));
        left -= 1;
        step(&mut g);
    }
    assert!(far_from(&g, id, to) <= 1, "清掉 walk_target 时离目标的曼哈顿距离应不超过 1，实际 {}", far_from(&g, id, to));
}

/// 能力 mod-entity-brain / 需求「走向目标和看着目标」 / 场景「够不着」
#[test]
fn 够不着() {
    let (mut g, _r) = game();
    let to = IVec3::new(10, 64, 0);
    // 里面 3×3、高 3 格，四面墙加屋顶
    for x in -2i32..=2 {
        for z in -2i32..=2 {
            for y in 0..=3 {
                if x.abs() == 2 || z.abs() == 2 || y == 3 {
                    g.world.set(to + IVec3::new(x, y, z), STONE);
                }
            }
        }
    }
    let id = spawn(&mut g, THINKER, AT);
    assert!(!brain(&g, id).has_memory(&CANT_REACH_WALK_TARGET_SINCE), "前提：还没有去过哪里");
    walk_to(&mut g, id, to, 1);
    let start = now(&g);
    let mut left = 40;
    while !brain(&g, id).has_memory(&CANT_REACH_WALK_TARGET_SINCE) {
        assert!(left > 0, "应记下 cant_reach_walk_target_since");
        left -= 1;
        step(&mut g);
    }
    let since = *brain(&g, id).memory(&CANT_REACH_WALK_TARGET_SINCE).expect("刚查过有");
    assert!((start + 1..=now(&g)).contains(&since), "记下的应是发现够不着的那一刻，实际 {since}");
}

/// 能力 mod-entity-brain / 需求「走向目标和看着目标」 / 场景「走不动了」
#[test]
fn 走不动了() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, THINKER, AT);
    walk_to(&mut g, id, IVec3::new(10, 64, 0), 1);
    let mut stopped = None;
    for t in 1..=120 {
        step(&mut g);
        if !brain(&g, id).has_memory(&WALK_TARGET) {
            stopped = Some(t);
            break;
        }
        let i = g.mobs.find(id).expect("前提：生物应还在");
        g.mobs.list[i].pos = AT;
        // 往下的速度留着：清掉了就不压着地，不算站在地上，原版也不看走没走动
        g.mobs.list[i].vel = DVec3::Y * g.mobs.list[i].vel.y;
    }
    assert!(stopped.is_some_and(|t| t > 100), "应在第 101 到 120 刻停下，实际 {stopped:?}");
}

/// 在 x = 8 放一堵石墙，拦在去 (14, 64, 0) 的路上。
fn wall(g: &mut Game) {
    let mut e = Edits::new(&g.world, &mut g.lv);
    for z in -2..=2 {
        for y in 64..=65 {
            e.set(IVec3::new(8, y, z), STONE);
        }
    }
    e.flush();
    let l = e.finish();
    drop(e);
    for (p, b) in l {
        g.world.set(IVec3::from(p), b);
    }
}

/// 能力 mod-entity-brain / 需求「走向目标和看着目标」 / 场景「路上放了方块」
#[test]
fn 路上放了方块() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, THINKER, AT);
    let to = IVec3::new(14, 64, 0);
    walk_to(&mut g, id, to, 1);
    steps(&mut g, 5);
    let blocked = |g: &Game| brain(g, id).memory(&PATH).is_some_and(|p| p.nodes().iter().any(|n| n.x == 8 && n.z.abs() <= 2));
    assert!(blocked(&g), "前提：原来的路应从墙的位置过去");
    wall(&mut g);
    steps(&mut g, 30);
    assert!(mob(&g, id).pos.x < 7.0, "前提：还没走到墙跟前，实际在 {}", mob(&g, id).pos);
    assert!(brain(&g, id).has_memory(&PATH) && !blocked(&g), "路应换成绕过墙的");
    steps(&mut g, 200);
    assert!(far_from(&g, id, to) <= 1, "应走到目标，现在在 {}", mob(&g, id).pos);
}

/// 能力 mod-entity-brain / 需求「走向目标和看着目标」 / 场景「停着时放了方块」
#[test]
fn 停着时放了方块() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, THINKER, AT);
    let to = IVec3::new(14, 64, 0);
    walk_to(&mut g, id, to, 1);
    steps(&mut g, 5);
    let blocked = |g: &Game| brain(g, id).memory(&PATH).is_some_and(|p| p.nodes().iter().any(|n| n.x == 8 && n.z.abs() <= 2));
    assert!(blocked(&g), "前提：原来的路应从墙的位置过去");
    // 没有玩家的那几刻也是这样：生物一刻不走，世界照样在变
    g.mobs.freeze = true;
    step(&mut g);
    wall(&mut g);
    steps(&mut g, 3);
    g.mobs.freeze = false;
    steps(&mut g, 30);
    assert!(mob(&g, id).pos.x < 7.0, "前提：还没走到墙跟前，实际在 {}", mob(&g, id).pos);
    assert!(brain(&g, id).has_memory(&PATH) && !blocked(&g), "路应换成绕过墙的");
}

/// 能力 mod-entity-brain / 需求「走向目标和看着目标」 / 场景「走远时放了方块」
#[test]
fn 走远时放了方块() {
    let (mut g, _r) = game();
    let id = spawn(&mut g, THINKER, AT);
    let to = IVec3::new(14, 64, 0);
    walk_to(&mut g, id, to, 1);
    steps(&mut g, 5);
    let blocked = |g: &Game| brain(g, id).memory(&PATH).is_some_and(|p| p.nodes().iter().any(|n| n.x == 8 && n.z.abs() <= 2));
    assert!(blocked(&g), "前提：原来的路应从墙的位置过去");
    let near = g.player.pos;
    let stand = |g: &mut Game, p: DVec3| (g.player.pos, g.player.old_pos) = (p, p);
    // 走刻的半径是 4 个区块：超过 64 格冻住，超过 104 格整只卸掉，取中间的
    stand(&mut g, near + DVec3::X * 80.0);
    step(&mut g);
    let frozen = mob(&g, id).pos;
    wall(&mut g);
    steps(&mut g, 3);
    assert_eq!(mob(&g, id).pos, frozen, "前提：玩家走远了它不动");
    stand(&mut g, near);
    steps(&mut g, 30);
    assert!(mob(&g, id).pos.x < 7.0, "前提：还没走到墙跟前，实际在 {}", mob(&g, id).pos);
    assert!(brain(&g, id).has_memory(&PATH) && !blocked(&g), "路应换成绕过墙的");
}
