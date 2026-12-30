//! 场景测试：waddles（openspec 变更 mod-entities，specs/waddles/spec.md），sim 侧，不读 jar。
//!
//! 覆盖需求「实体类型和属性」（3 个场景）、「Goal 清单」（7 个场景）、「喂食和繁殖」（4 个场景）、
//! 「掉落」（2 个场景）、「刷怪蛋」里的"在刷怪蛋物品页里"（1 个场景），共 17 个。
//!
//! 写法照 design.md D14：
//! - 每个测试先调 [`setup`]，用 `modtest::install_test_mods_with(&[&waddles::MOD])` 装一次
//!   （同时装 `rmc_test_a`、`rmc_test_b`，它们不注册生物）。
//! - 建局用 `modtest::Game::new(&[&waddles::MOD], rules)`。
//! - 喂食走 `Mobs::interact`，像 client 那样把返回的 `Used::Spend` 记成手里少一个（[`feed`]）。
//! - 启动警告用 `world::log::Capture` 包住一次 `sim::hooks::build(&[&waddles::MOD], ..)` 抓。

use modapi::DVec3;
use modtest::sim;
use modtest::{Game, RulesDir, stack};
use sim::level::View;
use sim::mob::{Act, Kind, Used};

/// 速度倍数的容差。
const EPS: f32 = 1e-6;
/// 尺寸、速度属性的容差。
const EPS_F64: f64 = 1e-6;

/// 企鹅的种类名。
const PENGUIN: &str = "waddles:adelie_penguin";
/// 企鹅刷怪蛋的物品名。
const EGG: &str = "waddles:adelie_penguin_spawn_egg";
/// 引擎里刷怪蛋物品页的下标（design.md D6：`minecraft:spawn_eggs` 是物品页 9）。
const SPAWN_EGG_TAB: usize = 9;

// ---------------- 辅助 ----------------

/// 每个测试先调：装上 `rmc_test_a`、`rmc_test_b`、`waddles`（一个进程只装一次）。
fn setup() {
    modtest::install_test_mods_with(&[&waddles::MOD]);
}

fn penguin() -> Kind {
    Kind::named(PENGUIN).expect("按全名查得到 waddles:adelie_penguin")
}

/// 只装 `waddles` 的一局；规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    setup();
    let rules = RulesDir::new();
    let g = Game::new(&[&waddles::MOD], rules.path()).expect("waddles 启动成功");
    (g, rules)
}

fn mob(g: &Game, id: u32) -> &sim::mob::Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

/// 放一只企鹅，断言成体/幼体和要的一样。
fn spawn_penguin(g: &mut Game, pos: DVec3, baby: bool) -> u32 {
    let id = g.mobs.spawn(penguin(), pos, baby, false);
    let m = mob(g, id);
    assert_eq!(m.kind, penguin(), "前提：放出来的是企鹅");
    assert_eq!(m.baby(), baby, "前提：放的是{}", if baby { "幼体" } else { "成体" });
    id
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

fn count_penguins(g: &Game) -> usize {
    let k = penguin();
    g.mobs.list.iter().filter(|m| m.kind == k && m.alive()).count()
}

/// 生存模式玩家主手拿 2 个 `item`，右键一只成体企鹅；返回 (手里剩几个, 企鹅的求偶时间)。
fn feed_two(item: &str) -> (u8, i32) {
    let (mut g, _rules) = game();
    g.player.mode = sim::player::GameMode::Survival;
    let id = spawn_penguin(&mut g, DVec3::new(2.5, 64.0, 0.5), false);
    g.held = Some(stack(item, 2));
    feed(&mut g, id);
    let love = mob(&g, id).love as i32;
    (held_count(&g, item), love)
}

/// 一只成体企鹅放在离玩家 6 格的平地上，玩家主手拿 `item`，走 300 刻。
/// 返回 (进入过跟随, 跟随时见过的速度倍数, 最后离玩家多远)。
fn tempt_run(item: &str) -> (bool, Vec<f32>, f64) {
    let (mut g, _rules) = game();
    g.held = Some(stack(item, 1));
    let start = DVec3::new(6.5, 64.0, 0.5);
    assert!((start.distance(g.player.pos) - 6.0).abs() < 1e-9, "前提：离玩家 6 格");
    let id = spawn_penguin(&mut g, start, false);
    let mut followed = false;
    let mut paces = Vec::new();
    for _ in 0..300 {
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

/// 断言一次引诱跑下来：进入过跟随、跟随时速度倍数 1.0、最后离玩家不到 3.5 格。
fn assert_tempted(item: &str) {
    let (followed, paces, dist) = tempt_run(item);
    assert!(followed, "拿 {item} 时 300 刻里应进入过跟随");
    for p in &paces {
        assert!((p - 1.0).abs() < EPS, "拿 {item} 时跟随的速度倍数应是 1.0，见到 {p}");
    }
    assert!(dist < 3.5, "拿 {item} 时最后应离玩家不到 3.5 格，实际 {dist}");
}

/// 杀死一只企鹅（玩家杀的），断言什么都没掉。
fn assert_kill_drops_nothing(baby: bool) {
    let (mut g, _rules) = game();
    let id = spawn_penguin(&mut g, DVec3::new(2.5, 64.0, 0.5), baby);
    let got = g.kill(id, true);
    assert!(g.mobs.get(id).map_or(true, |m| !m.alive()), "前提：确实死了");
    assert!(got.is_empty(), "不应掉出任何物品：{:?}", got.iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>());
    assert!(g.drops().is_empty(), "世界里也不应有掉落物：{:?}", g.drops().iter().map(|s| (s.name(), s.count)).collect::<Vec<_>>());
}

// ---------------- 实体类型和属性 ----------------

// waddles / 实体类型和属性 / 类型的尺寸
#[test]
fn type_size() {
    setup();
    let s = penguin().spec();
    assert!((s.size[0] as f64 - 0.4).abs() < EPS_F64, "宽应是 0.4，实际 {}", s.size[0]);
    assert!((s.size[1] as f64 - 0.95).abs() < EPS_F64, "高应是 0.95，实际 {}", s.size[1]);
    assert_eq!(s.name, PENGUIN, "存档名应是 waddles:adelie_penguin");
}

// waddles / 实体类型和属性 / 血量和速度
#[test]
fn health_and_speed() {
    let (mut g, _rules) = game();
    let id = spawn_penguin(&mut g, DVec3::new(2.5, 64.0, 0.5), false);
    let m = mob(&g, id);
    assert!((m.health as f64 - 8.0).abs() < EPS_F64, "血量应是 8，实际 {}", m.health);
    assert!((m.max_hp() as f64 - 8.0).abs() < EPS_F64, "血量上限应是 8，实际 {}", m.max_hp());
    let speed = penguin().spec().speed;
    assert!((speed as f64 - 0.16).abs() < EPS_F64, "种类的速度应是 0.16，实际 {speed}");
}

// waddles / 实体类型和属性 / 幼体的尺寸
#[test]
fn baby_size() {
    let (mut g, _rules) = game();
    let id = spawn_penguin(&mut g, DVec3::new(2.5, 64.0, 0.5), true);
    let m = mob(&g, id);
    assert!((m.width() as f64 - 0.2).abs() < EPS_F64, "幼体宽应是 0.2，实际 {}", m.width());
    assert!((m.height() as f64 - 0.475).abs() < EPS_F64, "幼体高应是 0.475，实际 {}", m.height());
}

// ---------------- Goal 清单 ----------------

// waddles / Goal 清单 / 成体受惊
#[test]
fn adult_panic() {
    let (mut g, _rules) = game();
    let id = spawn_penguin(&mut g, DVec3::new(4.5, 64.0, 0.5), false);
    hit(&mut g, id);
    g.mob_ticks(1);
    let m = mob(&g, id);
    assert_eq!(m.doing(), Act::Flee, "挨打后过 1 刻应在逃跑");
    assert!((m.pace() - 1.5).abs() < EPS, "成体逃跑的速度倍数应是 1.5，实际 {}", m.pace());
}

// waddles / Goal 清单 / 幼体受惊
#[test]
fn baby_panic() {
    let (mut g, _rules) = game();
    let id = spawn_penguin(&mut g, DVec3::new(4.5, 64.0, 0.5), true);
    hit(&mut g, id);
    g.mob_ticks(1);
    let m = mob(&g, id);
    assert_eq!(m.doing(), Act::Flee, "挨打后过 1 刻应在逃跑");
    assert!((m.pace() - 2.0).abs() < EPS, "幼体逃跑的速度倍数应是 2.0，实际 {}", m.pace());
}

// waddles / Goal 清单 / 鳕鱼和鲑鱼引得动
#[test]
fn tempt_cod_and_salmon() {
    assert_tempted("cod");
    assert_tempted("salmon");
}

// waddles / Goal 清单 / 别的东西引不动
#[test]
fn tempt_ignores_cooked_cod() {
    let (followed, _, _) = tempt_run("cooked_cod");
    assert!(!followed, "玩家拿熟鳕鱼时 300 刻里不应进入过跟随");
}

// waddles / Goal 清单 / 幼体跟成体
#[test]
fn baby_follows_adult() {
    let (mut g, _rules) = game();
    assert!(g.held.is_none(), "前提：玩家手里没有东西");
    let adult = spawn_penguin(&mut g, DVec3::new(10.5, 64.0, 10.5), false);
    let baby = spawn_penguin(&mut g, DVec3::new(18.5, 64.0, 10.5), true);
    assert!((mob(&g, adult).pos.distance(mob(&g, baby).pos) - 8.0).abs() < 1e-9, "前提：相距 8 格");
    g.mob_ticks(20);
    let b = mob(&g, baby);
    assert_eq!(b.doing(), Act::Follow, "过 20 刻幼体应在跟随");
    assert!((b.pace() - 1.1).abs() < EPS, "跟随的速度倍数应是 1.1，实际 {}", b.pace());
}

// waddles / Goal 清单 / 走向配偶
#[test]
fn mate_speed() {
    let (mut g, _rules) = game();
    let a = spawn_penguin(&mut g, DVec3::new(5.5, 64.0, 5.5), false);
    let b = spawn_penguin(&mut g, DVec3::new(11.5, 64.0, 5.5), false);
    assert!((mob(&g, a).pos.distance(mob(&g, b).pos) - 6.0).abs() < 1e-9, "前提：相距 6 格");
    for id in [a, b] {
        g.held = Some(stack("cod", 1));
        feed(&mut g, id);
        assert!(mob(&g, id).love > 0, "前提：喂过以后编号 {id} 在求偶");
    }
    g.held = None;
    g.mob_ticks(1);
    for id in [a, b] {
        let m = mob(&g, id);
        assert_eq!(m.doing(), Act::Mate, "编号 {id} 应在走向配偶");
        assert!((m.pace() - 0.8).abs() < EPS, "编号 {id} 走向配偶的速度倍数应是 0.8，实际 {}", m.pace());
    }
}

// waddles / Goal 清单 / 北极熊那一条写警告
#[test]
fn polar_bear_goal_warns() {
    setup();
    let rules = RulesDir::new();
    let cap = world::log::Capture::start();
    let r = sim::hooks::build(&[&waddles::MOD], &sim::hooks::Env { rules_dir: rules.path().to_path_buf() });
    let lines = cap.lines();
    assert!(r.is_ok(), "启动应成功：{:?}", r.err());
    assert!(
        lines.iter().any(|l| l.contains(PENGUIN) && l.contains("AvoidEntityGoal")),
        "应有一条警告同时含 waddles:adelie_penguin 和 AvoidEntityGoal：{lines:?}"
    );
}

// ---------------- 喂食和繁殖 ----------------

// waddles / 喂食和繁殖 / 喂鳕鱼进入求偶
#[test]
fn feed_cod_enters_love() {
    let (left, love) = feed_two("cod");
    assert_eq!(left, 1, "手里应剩 1 个鳕鱼");
    assert_eq!(love, 600, "求偶时间应是 600 刻");
}

// waddles / 喂食和繁殖 / 喂鲑鱼也行
#[test]
fn feed_salmon_enters_love() {
    let (left, love) = feed_two("salmon");
    assert_eq!(left, 1, "手里应剩 1 个鲑鱼");
    assert_eq!(love, 600, "求偶时间应是 600 刻");
}

// waddles / 喂食和繁殖 / 熟鳕鱼不行
#[test]
fn feed_cooked_cod_rejected() {
    let (left, love) = feed_two("cooked_cod");
    assert_eq!(left, 2, "手里还应是 2 个熟鳕鱼");
    assert_eq!(love, 0, "不应进入求偶");
}

// waddles / 喂食和繁殖 / 生出小企鹅
#[test]
fn breed_makes_baby_penguin() {
    let (mut g, _rules) = game();
    let a = spawn_penguin(&mut g, DVec3::new(4.5, 64.0, 4.5), false);
    let b = spawn_penguin(&mut g, DVec3::new(6.5, 64.0, 4.5), false);
    assert!((mob(&g, a).pos.distance(mob(&g, b).pos) - 2.0).abs() < 1e-9, "前提：相距 2 格");
    assert_eq!(count_penguins(&g), 2, "前提：开始时有 2 只企鹅");
    for id in [a, b] {
        g.held = Some(stack("cod", 1));
        feed(&mut g, id);
        assert_eq!(held_count(&g, "cod"), 0, "喂掉 1 个鳕鱼");
        assert!(mob(&g, id).love > 0, "前提：喂过以后编号 {id} 在求偶");
    }
    g.mob_ticks(200);
    assert_eq!(count_penguins(&g), 3, "世界里应有 3 只企鹅");
    let alive: Vec<&sim::mob::Mob> = g.mobs.list.iter().filter(|m| m.alive()).collect();
    assert_eq!(alive.len(), 3, "世界里应只有这 3 只生物：{:?}", alive.iter().map(|m| m.kind.spec().name).collect::<Vec<_>>());
    let young: Vec<&sim::mob::Mob> = alive.iter().copied().filter(|m| m.id != a && m.id != b).collect();
    assert_eq!(young.len(), 1, "应有 1 只新的");
    assert_eq!(young[0].kind, penguin(), "新的那只应是 waddles:adelie_penguin");
    assert!(young[0].baby(), "新的那只应是幼体");
}

// ---------------- 刷怪蛋 ----------------

// waddles / 刷怪蛋 / 在刷怪蛋物品页里
#[test]
fn egg_in_spawn_egg_tab() {
    setup();
    let reg = modapi::reg();
    let tab = &reg.tabs[SPAWN_EGG_TAB];
    let names: Vec<&str> = tab.iter().map(|&i| reg.items[i as usize].name).collect();
    let at = names.iter().position(|&n| n == EGG).unwrap_or_else(|| panic!("刷怪蛋物品页里应有 {EGG}：{names:?}"));
    let originals: Vec<usize> =
        names.iter().enumerate().filter(|(_, n)| n.ends_with("_spawn_egg") && !n.starts_with("waddles:")).map(|(i, _)| i).collect();
    assert!(!originals.is_empty(), "前提：页里有原有的刷怪蛋：{names:?}");
    let last = *originals.last().expect("非空");
    assert!(at > last, "{EGG} 应排在原有的刷怪蛋后面（它在第 {at} 个，原有的最后一个在第 {last} 个）：{names:?}");
}

// ---------------- 掉落 ----------------

// waddles / 掉落 / 死了什么都不掉
#[test]
fn adult_drops_nothing() {
    assert_kill_drops_nothing(false);
}

// waddles / 掉落 / 幼体也不掉
#[test]
fn baby_drops_nothing() {
    assert_kill_drops_nothing(true);
}
