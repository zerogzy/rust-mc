//! 场景测试：entity-types（openspec 变更 mod-entities，specs/entity-types/spec.md）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装本文件的 `rmc_test_e`（`scenario_entity_*` 各有一个同 id、内容不同的）。
//!
//! 覆盖需求「实体类里的 Goal」（7 个场景）、「动物的喂食和繁殖」（5 个场景）、「掉落」（3 个场景）。
//!
//! 写法照 design.md D14：
//! - 文件里定义测试模组 `rmc_test_e`（[`TEST_E`]），每个测试先调 [`setup`]，用
//!   `modtest::install_test_mods_with(&[&TEST_E])` 装一次。
//! - [`TEST_E`] 注册两个类型：
//!   - `critter`：分类 `Creature`，`sized(0.4, 0.95)`，不写幼体倍数；属性是动物的默认值、移动速度改成 0.25。
//!     实体类照 design.md D3 的企鹅写：优先级 1 的 `PanicGoal(2.0)`（条件：是幼体）、优先级 2 的 `PanicGoal(1.5)`、
//!     `BreedGoal(0.8)`、`AvoidEntityGoal(minecraft:polar_bear, 6.0, 1.0, 1.2)`、`TemptGoal(1.0, [minecraft:cod])`、
//!     `FollowParentGoal(1.1)`、`RandomStrollGoal(1.0)`、`LookAtPlayerGoal`、`RandomLookAroundGoal`；
//!     食物是 `minecraft:cod`；登记不掉落。Goal、喂食繁殖、「不掉落」「掉落事件照常触发」都用它。
//!   - `loot_bag`：什么 Goal 都不登记，登记要掉落；「要掉落的写警告」用它。
//! - 掉落事件的处理器放在另一个模组 [`DROPS_E`]（`rmc_test_e_drops`），只在「掉落事件照常触发」里和 [`TEST_E`]
//!   一起建事件总线，免得别的测试里也多掉钻石。
//! - 喂食走 `Mobs::interact`，像 client 那样把返回的 `Used::Spend` 记成手里少一个（[`feed`]）。

use glam::DVec3;
use modtest::{Game, RulesDir, stack};
use sim::hooks::{MobDrops, ModDef, Prio, Registrar};
use sim::level::View;
use sim::mob::types::{Attribute, AttributeSupplier, EntityClass, EntityTypeBuilder, Goal, MobCategory, MobView};
use sim::mob::{Act, Kind, Used};
use std::cell::RefCell;

/// 速度倍数的容差。
const EPS: f32 = 1e-6;
/// 碰撞箱尺寸的容差。
const EPS_BOX: f64 = 1e-6;

// ---------------- 测试模组 rmc_test_e ----------------

/// 测试模组 `rmc_test_e`：注册 `critter`、`loot_bag`（见文件头）。
static TEST_E: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_e };

/// 带条件的逃跑的条件：是幼体（design.md D3 的写法）。
fn baby_only(m: &MobView) -> bool {
    m.is_baby()
}

fn init_e(r: &mut Registrar) {
    let class = EntityClass::animal()
        .goal(0, Goal::Float)
        .goal(1, Goal::Panic { speed: 2.0, when: Some(baby_only) })
        .goal(2, Goal::Panic { speed: 1.5, when: None })
        .goal(3, Goal::Breed { speed: 0.8 })
        .goal(4, Goal::AvoidEntity { avoid: "minecraft:polar_bear", max_dist: 6.0, walk: 1.0, sprint: 1.2 })
        .goal(5, Goal::Tempt { speed: 1.0, items: &["minecraft:cod"], can_scare: false })
        .goal(6, Goal::FollowParent { speed: 1.1 })
        .goal(7, Goal::RandomStroll { speed: 1.0 })
        .goal(8, Goal::LookAtPlayer { distance: 6.0 })
        .goal(10, Goal::RandomLookAround)
        .food(&["minecraft:cod"])
        .should_drop_loot(false);
    let critter = r.entity_type("critter", EntityTypeBuilder::of(class, MobCategory::Creature).sized(0.4, 0.95));
    r.entity_attributes(critter, AttributeSupplier::animal().add(Attribute::MovementSpeed, 0.25));

    let bag = r.entity_type("loot_bag", EntityTypeBuilder::of(EntityClass::animal().should_drop_loot(true), MobCategory::Creature));
    r.entity_attributes(bag, AttributeSupplier::animal());
}

thread_local! {
    /// 掉落事件处理器收到的：(种类, 收到时列表里有几个)。
    static DROPS_SEEN: RefCell<Vec<(Kind, usize)>> = const { RefCell::new(Vec::new()) };
}

/// 订阅生物掉落事件：记下种类和收到时的列表长度，再往列表里加 1 个钻石。
static DROPS_E: ModDef = ModDef { id: "rmc_test_e_drops", deps: &[], init: init_drops };

fn init_drops(r: &mut Registrar) {
    r.on::<MobDrops>(Prio::Normal, |ev, _| {
        DROPS_SEEN.with(|l| l.borrow_mut().push((ev.kind, ev.drops.len())));
        ev.drops.push(sim::item::Stack::named("diamond", 1).expect("有钻石"));
    });
}

// ---------------- 辅助 ----------------

/// 每个测试先调：装上 `rmc_test_a`、`rmc_test_b`、`rmc_test_e`（一个进程只装一次）。
fn setup() {
    modtest::install_test_mods_with(&[&TEST_E]);
}

fn critter() -> Kind {
    Kind::named("rmc_test_e:critter").expect("按全名查得到 rmc_test_e:critter")
}

/// 只装 [`TEST_E`] 的一局；规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    setup();
    let rules = RulesDir::new();
    let g = Game::new(&[&TEST_E], rules.path()).expect("rmc_test_e 启动成功");
    (g, rules)
}

fn mob(g: &Game, id: u32) -> &sim::mob::Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

/// 玩家拿主手的东西右键编号 `id` 的生物（`Mobs::interact`）；像 client 那样，`Used::Spend` 时手里少一个。
fn feed(g: &mut Game, id: u32) -> Used {
    let env = g.env();
    let i = g.mobs.find(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"));
    let held = g.held.clone().map(|s| s.name());
    let world = &g.world;
    let used = g.mobs.interact(i, held, &env, &|p| View::block(world, p));
    if used == Used::Spend {
        if let Some(s) = &mut g.held {
            s.count -= 1;
            if s.count == 0 {
                g.held = None;
            }
        }
    }
    used
}

/// 玩家打编号 `id` 的生物一下（伤害 1，不会死）。
fn hit(g: &mut Game, id: u32) {
    let i = g.mobs.find(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"));
    let from = g.player.pos;
    g.mobs.hurt(&g.world, i, 1.0, sim::mob::PLAYER, Some(from), 0.4);
    let m = mob(g, id);
    assert!(m.alive(), "打一下不应打死");
    assert!(m.health < m.max_hp(), "前提：确实挨了打（血 {}，满血 {}）", m.health, m.max_hp());
}

fn held_count(g: &Game, name: &str) -> u8 {
    match g.held.clone() {
        Some(s) => {
            assert_eq!(s.name(), name, "手里应是 {name}");
            s.count
        }
        None => 0,
    }
}

fn count_kind(g: &Game, k: Kind) -> usize {
    g.mobs.list.iter().filter(|m| m.kind == k && m.alive()).count()
}

/// 用 `mods` 建一次事件总线（启动），返回启动期间写的警告。
fn startup_warnings(mods: &[&ModDef]) -> Vec<String> {
    setup();
    let rules = RulesDir::new();
    let cap = world::log::Capture::start();
    let r = sim::hooks::build(mods, &sim::hooks::Env { rules_dir: rules.path().to_path_buf() });
    assert!(r.is_ok(), "启动应成功：{:?}", r.err());
    cap.lines()
}

// ---------------- 实体类里的 Goal ----------------

// entity-types / 实体类里的 Goal / 受惊按登记的速度逃
#[test]
fn panic_speed() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(critter(), DVec3::new(4.5, 64.0, 0.5), false, false);
    assert!(!mob(&g, id).baby(), "前提：放的是成体");
    hit(&mut g, id);
    g.mob_ticks(1);
    let m = mob(&g, id);
    assert_eq!(m.doing(), Act::Flee, "挨打后过 1 刻应在逃跑");
    assert!((m.pace() - 1.5).abs() < EPS, "逃跑的速度倍数应是 1.5，实际 {}", m.pace());
}

// entity-types / 实体类里的 Goal / 带条件的逃跑优先
#[test]
fn panic_conditional_first() {
    let (mut g, _rules) = game();
    let baby = g.mobs.spawn(critter(), DVec3::new(4.5, 64.0, 0.5), true, false);
    let adult = g.mobs.spawn(critter(), DVec3::new(-4.5, 64.0, 0.5), false, false);
    assert!(mob(&g, baby).baby(), "前提：幼体");
    assert!(!mob(&g, adult).baby(), "前提：成体");
    hit(&mut g, baby);
    hit(&mut g, adult);
    g.mob_ticks(1);
    let (b, a) = (mob(&g, baby), mob(&g, adult));
    assert_eq!(b.doing(), Act::Flee, "幼体应在逃跑");
    assert_eq!(a.doing(), Act::Flee, "成体应在逃跑");
    assert!((b.pace() - 2.0).abs() < EPS, "幼体逃跑的速度倍数应是 2.0，实际 {}", b.pace());
    assert!((a.pace() - 1.5).abs() < EPS, "成体逃跑的速度倍数应是 1.5，实际 {}", a.pace());
}

/// 一只成体放在离玩家 6 格的平地上，玩家主手拿 `item`，走 200 刻。返回 (进入过跟随, 跟随时见过的速度倍数, 最后离玩家多远)。
fn tempt_run(item: &str) -> (bool, Vec<f32>, f64) {
    let (mut g, _rules) = game();
    g.held = Some(stack(item, 1));
    let start = DVec3::new(6.5, 64.0, 0.5);
    assert!((start.distance(g.player.pos) - 6.0).abs() < 1e-9, "前提：离玩家 6 格");
    let id = g.mobs.spawn(critter(), start, false, false);
    assert!(!mob(&g, id).baby(), "前提：放的是成体");
    let mut followed = false;
    let mut paces = Vec::new();
    for _ in 0..200 {
        g.mob_ticks(1);
        let m = mob(&g, id);
        if m.doing() == Act::Follow {
            followed = true;
            paces.push(m.pace());
        }
    }
    let dist = mob(&g, id).pos.distance(g.player.pos);
    (followed, paces, dist)
}

// entity-types / 实体类里的 Goal / 跟着拿食物的玩家
#[test]
fn tempt_follows_food() {
    let (followed, paces, dist) = tempt_run("cod");
    assert!(followed, "200 刻里应进入过跟随");
    for p in &paces {
        assert!((p - 1.0).abs() < EPS, "跟随时的速度倍数应是 1.0，见到 {p}");
    }
    assert!(dist < 3.5, "最后应离玩家不到 3.5 格，实际 {dist}");
}

// entity-types / 实体类里的 Goal / 手里不是那种物品就不跟
#[test]
fn tempt_ignores_other_item() {
    let (followed, _, _) = tempt_run("stick");
    assert!(!followed, "玩家拿木棍时 200 刻里不应进入过跟随");
}

// entity-types / 实体类里的 Goal / 幼体跟成体
#[test]
fn baby_follows_parent() {
    let (mut g, _rules) = game();
    assert!(g.held.is_none(), "前提：玩家手里没有东西");
    let adult_pos = DVec3::new(10.5, 64.0, 10.5);
    let baby_pos = DVec3::new(18.5, 64.0, 10.5);
    let adult = g.mobs.spawn(critter(), adult_pos, false, false);
    let baby = g.mobs.spawn(critter(), baby_pos, true, false);
    assert!(!mob(&g, adult).baby() && mob(&g, baby).baby(), "前提：一只成体一只幼体");
    assert!((mob(&g, adult).pos.distance(mob(&g, baby).pos) - 8.0).abs() < 1e-9, "前提：相距 8 格");
    g.mob_ticks(20);
    let b = mob(&g, baby);
    assert_eq!(b.doing(), Act::Follow, "过 20 刻幼体应在跟随");
    assert!((b.pace() - 1.1).abs() < EPS, "跟随的速度倍数应是 1.1，实际 {}", b.pace());
}

// entity-types / 实体类里的 Goal / 走向配偶的速度
#[test]
fn mate_speed() {
    let (mut g, _rules) = game();
    let a = g.mobs.spawn(critter(), DVec3::new(5.5, 64.0, 5.5), false, false);
    let b = g.mobs.spawn(critter(), DVec3::new(11.5, 64.0, 5.5), false, false);
    assert!((mob(&g, a).pos.distance(mob(&g, b).pos) - 6.0).abs() < 1e-9, "前提：相距 6 格");
    for id in [a, b] {
        g.held = Some(stack("cod", 1));
        feed(&mut g, id);
        assert!(mob(&g, id).love > 0, "前提：喂过以后在求偶");
    }
    g.held = None;
    g.mob_ticks(1);
    for id in [a, b] {
        let m = mob(&g, id);
        assert_eq!(m.doing(), Act::Mate, "编号 {id} 应在求偶");
        assert!((m.pace() - 0.8).abs() < EPS, "编号 {id} 走向配偶的速度倍数应是 0.8，实际 {}", m.pace());
    }
}

// entity-types / 实体类里的 Goal / 换算不了的写警告
#[test]
fn unknown_goal_warns() {
    let lines = startup_warnings(&[&TEST_E]);
    assert!(
        lines.iter().any(|l| l.contains("rmc_test_e:critter") && l.contains("AvoidEntityGoal")),
        "应有一条警告同时含 rmc_test_e:critter 和 AvoidEntityGoal：{lines:?}"
    );
}

// ---------------- 动物的喂食和繁殖 ----------------

// entity-types / 动物的喂食和繁殖 / 喂食进入求偶
#[test]
fn feed_enters_love() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(critter(), DVec3::new(2.5, 64.0, 0.5), false, false);
    assert!(!mob(&g, id).baby(), "前提：成体");
    g.held = Some(stack("cod", 2));
    feed(&mut g, id);
    assert_eq!(held_count(&g, "cod"), 1, "手里应剩 1 个鳕鱼");
    assert_eq!(mob(&g, id).love, 600, "求偶时间应是 600 刻");
}

// entity-types / 动物的喂食和繁殖 / 不是食物
#[test]
fn feed_not_food() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(critter(), DVec3::new(2.5, 64.0, 0.5), false, false);
    assert!(!mob(&g, id).baby(), "前提：成体");
    g.held = Some(stack("stick", 2));
    feed(&mut g, id);
    assert_eq!(held_count(&g, "stick"), 2, "手里还应是 2 个木棍");
    assert_eq!(mob(&g, id).love, 0, "不应进入求偶");
}

// entity-types / 动物的喂食和繁殖 / 繁殖出幼体
#[test]
fn breed_makes_baby() {
    let (mut g, _rules) = game();
    let k = critter();
    let a = g.mobs.spawn(k, DVec3::new(4.5, 64.0, 4.5), false, false);
    let b = g.mobs.spawn(k, DVec3::new(6.5, 64.0, 4.5), false, false);
    assert!((mob(&g, a).pos.distance(mob(&g, b).pos) - 2.0).abs() < 1e-9, "前提：相距 2 格");
    assert_eq!(count_kind(&g, k), 2, "前提：开始时有 2 只");
    for id in [a, b] {
        g.held = Some(stack("cod", 1));
        feed(&mut g, id);
        assert_eq!(held_count(&g, "cod"), 0, "喂掉 1 个鳕鱼");
        assert!(mob(&g, id).love > 0, "前提：喂过以后在求偶");
    }
    g.mob_ticks(200);
    assert_eq!(count_kind(&g, k), 3, "应有 3 只这种生物");
    let young: Vec<&sim::mob::Mob> = g.mobs.list.iter().filter(|m| m.kind == k && m.alive() && m.id != a && m.id != b).collect();
    assert_eq!(young.len(), 1, "应有 1 只新的");
    assert!(young[0].baby(), "新的那只应是幼体");
    for id in [a, b] {
        let m = mob(&g, id);
        assert_eq!(m.love, 0, "编号 {id} 不应还在求偶");
        assert!(m.age > 0, "编号 {id} 应还不能再求偶（刚生过），age = {}", m.age);
    }
    // 再喂一次也进不了求偶
    for id in [a, b] {
        g.held = Some(stack("cod", 1));
        feed(&mut g, id);
        assert_eq!(mob(&g, id).love, 0, "编号 {id} 刚生过，再喂也不应进入求偶");
    }
}

// entity-types / 动物的喂食和繁殖 / 喂幼体长得快
#[test]
fn feed_baby_grows() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(critter(), DVec3::new(2.5, 64.0, 0.5), true, false);
    assert_eq!(mob(&g, id).age, -24000, "前提：刚出生的幼体离长大 24000 刻");
    g.held = Some(stack("cod", 2));
    feed(&mut g, id);
    assert_eq!(mob(&g, id).age, -21600, "应离长大还有 21600 刻");
    assert_eq!(held_count(&g, "cod"), 1, "手里的鳕鱼应少 1 个");
}

// entity-types / 动物的喂食和繁殖 / 幼体的碰撞箱
#[test]
fn baby_hitbox() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(critter(), DVec3::new(2.5, 64.0, 0.5), true, false);
    let m = mob(&g, id);
    assert!(m.baby(), "前提：幼体");
    assert!((m.width() - 0.2).abs() < EPS_BOX, "宽应是 0.2，实际 {}", m.width());
    assert!((m.height() - 0.475).abs() < EPS_BOX, "高应是 0.475，实际 {}", m.height());
}

// ---------------- 掉落 ----------------

// entity-types / 掉落 / 不掉落
#[test]
fn no_loot() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(critter(), DVec3::new(2.5, 64.0, 0.5), false, false);
    assert!(!mob(&g, id).baby(), "前提：成体");
    let got = g.kill(id, true);
    assert!(g.mobs.get(id).map_or(true, |m| !m.alive()), "前提：确实死了");
    assert!(got.is_empty(), "不应掉出任何物品：{:?}", got.iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>());
    assert!(g.drops().is_empty(), "世界里也不应有掉落物：{:?}", g.drops().iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>());
}

// entity-types / 掉落 / 掉落事件照常触发
#[test]
fn loot_event_still_fires() {
    setup();
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_E, &DROPS_E], rules.path()).expect("rmc_test_e 和掉落处理器启动成功");
    DROPS_SEEN.with(|l| l.borrow_mut().clear());
    let k = critter();
    let id = g.mobs.spawn(k, DVec3::new(2.5, 64.0, 0.5), false, false);
    assert!(!mob(&g, id).baby(), "前提：成体");
    let got = g.kill(id, true);
    let seen = DROPS_SEEN.with(|l| l.borrow().clone());
    assert_eq!(seen.len(), 1, "处理器应收到 1 次：{seen:?}");
    assert_eq!(seen[0].0, k, "收到的种类应是 rmc_test_e:critter");
    assert_eq!(seen[0].1, 0, "收到时列表应是空的");
    let mut all: Vec<(&str, u8)> = got.iter().map(|s| (s.name(), s.count)).collect();
    all.extend(g.drops().iter().map(|s| (s.name(), s.count)));
    assert_eq!(all, vec![("diamond", 1)], "应掉出 1 个钻石");
}

// entity-types / 掉落 / 要掉落的写警告
#[test]
fn drop_loot_warns() {
    let lines = startup_warnings(&[&TEST_E]);
    assert!(
        lines.iter().any(|l| l.contains("rmc_test_e:loot_bag") && l.contains("战利品表")),
        "应有一条警告同时含 rmc_test_e:loot_bag 和「战利品表」：{lines:?}"
    );
}
