//! 场景测试：地狱疣和灵魂沙（openspec 变更 vanilla-extra-brewing，specs/vanilla-extra-brewing/spec.md「地狱疣」「酿造的材料都有」）。
//!
//! 期望值照 26.3 `NetherWartBlock`、`SoulSandBlock`、`Blocks`、`CreativeModeTabs` 和战利品表 `blocks/nether_wart`。
//! 名字以 `jar_` 开头的要官方 jar，找不到就失败。

use crate::potions::{hand, holding, stack, state};
use crate::vanilla_extra::{game, setup};
use game::Action;
use glam::{DVec3, IVec3};
use modtest::sim;
use modtest::{Game, RulesDir};
use sim::collide::BlockHit;
use sim::level::View;
use sim::place::{Edits, UP};
use sim::player::{GameMode, Keys};
use world::blocks::{Support, flag, reg};
use world::{AIR, BlockId};

/// 灵魂沙放在这，地狱疣在它上面。
const SAND: IVec3 = IVec3::new(4, 64, 4);
const WART: IVec3 = IVec3::new(4, 65, 4);

fn wart(age: u8) -> BlockId {
    let s = reg().with(state("nether_wart"), "age", &age.to_string());
    assert_eq!(age_of(s), age, "前提：有第 {age} 段");
    s
}

fn age_of(s: BlockId) -> u8 {
    reg().get(s, "age").expect("地狱疣有 age").parse().expect("是数字")
}

fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    drop(e);
    for (p, s) in l {
        g.world.set(p.into(), s);
    }
    r
}

/// 灵魂沙上有一株第 `age` 段的。
fn planted(age: u8) -> (Game, RulesDir) {
    let (mut g, rules) = game();
    g.world.set(SAND, state("soul_sand"));
    g.world.set(WART, wart(age));
    g.lv.events.clear();
    (g, rules)
}

// ---------------- 地狱疣 ----------------

// vanilla-extra-brewing / 地狱疣 / 种下去；酿造的材料都有 / 灵魂沙上种地狱疣（真的右键）
#[test]
fn grows_only_on_soul_sand() {
    for (ground, takes) in [("soul_sand", true), ("dirt", false), ("farmland", false)] {
        setup();
        let (mut g, mut w) = holding(GameMode::Survival, stack("nether_wart", 3));
        let at = IVec3::new(0, 63, 2);
        w.0.insert(at.to_array(), state(ground));
        let hit = BlockHit { pos: at, normal: IVec3::Y, point: at.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), inside: false };
        g.act(Action::UseItemOn { hit }, &mut w);
        let up = sim::Blocks::block(&w, at.x, at.y + 1, at.z);
        if takes {
            assert_eq!(up, wart(0), "{ground} 上种下第 0 段");
            assert_eq!(hand(&g).count, 2, "用掉一个");
        } else {
            assert_eq!((up, hand(&g).count), (AIR, 3), "{ground} 上种不了");
        }
    }
}

/// 一个区段的地狱疣田，全黑：一层灵魂沙一层第 `age` 段的，2048 株。
fn field_of(age: u8) -> (Game, RulesDir) {
    let (mut g, rules) = game();
    g.fill_section(FIELD, state("soul_sand"));
    for p in plants() {
        g.world.set(p, wart(age));
        g.world.set_light(p, [0, 0]);
    }
    (g, rules)
}

const FIELD: IVec3 = IVec3::new(0, 5, 0);

fn plants() -> impl Iterator<Item = IVec3> {
    (0..2048).map(|i| FIELD * 16 + IVec3::new(i & 15, (i >> 8) * 2 + 1, i >> 4 & 15))
}

fn ages(g: &Game) -> Vec<u8> {
    plants().map(|p| age_of(g.world.block(p))).collect()
}

// vanilla-extra-brewing / 地狱疣 / 长大（黑暗里，平均每 10 次随机刻长一段）
#[test]
fn grows_one_stage_in_ten_random_ticks_in_the_dark() {
    let (mut g, _rules) = field_of(0);
    // 每刻在区段里挑 3 格，一半是地狱疣，十分之一的机会长：2000 刻长的段数是二项分布 (6000, 1/20)，平均 300、
    // 标准差 16.9；种子是定的，界放在 5 个标准差。3000 次摊在 2048 株上，长满了不再长的极少，不影响平均
    g.tick(2000);
    let grown: u32 = ages(&g).into_iter().map(u32::from).sum();
    assert!((216..=384).contains(&grown), "3000 次随机刻应长 300 段左右，长了 {grown}");
}

// vanilla-extra-brewing / 地狱疣 / 长大（到第 3 段就不再变）
#[test]
fn stops_at_the_third_stage() {
    let (mut g, _rules) = field_of(2);
    // 每刻挑 4096 格，平均每株一次
    assert!(g.lv.game_rules.set(sim::gamerules::Rule::RANDOM_TICK_SPEED, 4096));
    g.tick(5);
    let now = ages(&g);
    assert!(now.contains(&2) && now.contains(&3), "前提：正在长");
    // 300 刻里一株一次也没长的机会是 e^-30，2048 株都算上也不到 10^-9
    g.tick(295);
    assert!(ages(&g).iter().all(|&a| a == 3), "都到第 3 段，不再变");
}

// vanilla-extra-brewing / 地狱疣（需求正文：骨粉不起作用）
#[test]
fn bone_meal_does_nothing() {
    let (mut g, _rules) = planted(0);
    for _ in 0..50 {
        assert!(!edit(&mut g, |e| e.bone_meal(WART, UP)), "骨粉不该用掉");
    }
    assert_eq!(g.world.block(WART), wart(0));
}

// vanilla-extra-brewing / 地狱疣（需求正文：下面的灵魂沙没了就掉）
#[test]
fn jar_falls_off_without_soul_sand() {
    jar();
    let (mut g, _rules) = planted(1);
    assert!(g.dig(SAND));
    g.tick(2);
    assert_eq!(g.world.block(WART), AIR);
    let mut drops: Vec<_> = g.drops().iter().map(|s| (s.name(), s.count)).collect();
    drops.sort();
    assert_eq!(drops, [("nether_wart", 1), ("soul_sand", 1)]);
}

fn jar() {
    assert!(assets::find_jar(None).is_some(), "这组测试要本机的官方 26.3 jar");
}

/// 挖 `n` 株第 `age` 段的，每株掉几个。
fn harvest(age: u8, n: u32) -> Vec<u32> {
    jar();
    let (mut g, _rules) = planted(age);
    (0..n)
        .map(|_| {
            g.world.set(WART, wart(age));
            g.lv.events.clear();
            assert!(g.dig(WART));
            let drops = g.drops();
            assert!(drops.iter().all(|s| s.name() == "nether_wart"), "只掉地狱疣：{drops:?}");
            drops.iter().map(|s| u32::from(s.count)).sum()
        })
        .collect()
}

// vanilla-extra-brewing / 地狱疣 / 收获
#[test]
fn jar_harvest() {
    assert_eq!(harvest(2, 200), [1; 200], "没长好掉一个");
    let ripe = harvest(3, 200);
    let seen = |n: u32| ripe.iter().filter(|&&k| k == n).count();
    assert_eq!(seen(2) + seen(3) + seen(4), 200, "每株 2 到 4 个：{ripe:?}");
    assert!([2, 3, 4].iter().all(|&n| seen(n) > 0), "三种都有：{ripe:?}");
    // 2、3、4 各三分之一：和的标准差是 √(200 × 2/3) ≈ 11.5，界放在 5 个标准差
    let sum: u32 = ripe.iter().sum();
    assert!((542..=658).contains(&sum), "平均约 3 个，200 株掉了 {sum}");
}

// vanilla-extra-brewing / 地狱疣（26.3 `NetherWartBlock.SHAPES`：高 5、8、11、14，没有碰撞）
#[test]
fn shapes() {
    setup();
    for age in 0..4 {
        let s = reg().state(wart(age));
        let outline = &reg().shapes[s.outline as usize];
        assert_eq!(outline.as_slice(), [[0.0, 0.0, 0.0, 1.0, (5.0 + 3.0 * f32::from(age)) / 16.0, 1.0]], "第 {age} 段");
        assert!(reg().shapes[s.collision as usize].is_empty(), "第 {age} 段没有碰撞");
    }
}

// ---------------- 灵魂沙 ----------------

// vanilla-extra-brewing / 酿造的材料都有（需求正文：碰撞高 14/16，六面都撑得住东西；26.3 `SoulSandBlock`、`Blocks.SOUL_SAND`）
#[test]
fn soul_sand_block() {
    setup();
    let id = state("soul_sand");
    let (s, b) = (reg().state(id), reg().block(id));
    assert_eq!(reg().shapes[s.collision as usize].as_slice(), [[0.0, 0.0, 0.0, 1.0, 14.0 / 16.0, 1.0]]);
    assert_eq!(reg().shapes[s.outline as usize].as_slice(), [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]], "轮廓是整格");
    for d in 0..6 {
        for k in [Support::Full, Support::Center, Support::Rigid] {
            assert!(s.sturdy(d, k), "第 {d} 面撑得住");
        }
    }
    assert!(s.flag(flag::CONDUCTOR) && s.flag(flag::SHADE), "导红石信号、画阴影");
    assert!(s.flag(flag::SUFFOCATING) && s.flag(flag::BLOCKS_MOTION), "闷人、挡水");
    assert_eq!((b.hardness, b.resistance, b.speed), (0.5, 0.5, 0.4));
}

// vanilla-extra-brewing / 酿造的材料都有（挡水：26.3 `FlowingFluid.getNewLiquid`，两边是水源、底下实心的空位变成水源）
#[test]
fn water_above_soul_sand_makes_a_source() {
    let (mut g, _rules) = game();
    // 石头地面里挖三格的沟，中间那格的底是灵魂沙
    let [left, mid, right] = [4, 5, 6].map(|x| IVec3::new(x, 63, 10));
    g.world.set(mid - IVec3::Y, state("soul_sand"));
    g.world.set(mid, AIR);
    for p in [left, right] {
        edit(&mut g, |e| e.set(p, state("water")));
    }
    g.tick(100);
    let look = |p: IVec3| (reg().block(g.world.block(p)).name, reg().get(g.world.block(p), "level"));
    assert_eq!([left, mid, right].map(look), [("water", Some("0")); 3]);
}

// vanilla-extra-brewing / 酿造的材料都有 / 埋在灵魂沙里
#[test]
fn buried_in_soul_sand() {
    // 身子和头这两层 3 × 3 全是 `block`，40 刻里每刻末尾的血
    let health = |block: &str, layers: std::ops::RangeInclusive<i32>| -> Vec<f32> {
        let (mut g, mut w) = holding(GameMode::Survival, stack("nether_wart", 1));
        for (x, y, z) in (-1..=1).flat_map(|x| layers.clone().flat_map(move |y| (-1..=1).map(move |z| (x, y, z)))) {
            w.0.insert([x, y, z], state(block));
        }
        (0..40)
            .map(|_| {
                g.tick_all(&mut w, &mut [] as &mut [(u32, game::NoHost)]);
                g.player.vitals.health
            })
            .collect()
    };
    let buried = health("soul_sand", 64..=65);
    assert_eq!(buried[0], 19.0, "头一刻就掉 1 点");
    assert!(buried[39] < 19.0, "一直掉：{buried:?}");
    assert_eq!(buried, health("sand", 64..=65), "和埋在沙子里一样");
    // 对照：只是站在上面
    assert_eq!(health("soul_sand", 63..=63), [20.0; 40]);
}

// vanilla-extra-brewing / 酿造的材料都有（需求正文：走上去慢、陷下去 2/16）
#[test]
fn soul_sand_slows_walking() {
    let run = |ground: &str| {
        let (mut g, _rules) = game();
        for x in -2..=2 {
            for z in -2..=40 {
                g.world.set(IVec3::new(x, 63, z), state(ground));
            }
        }
        g.player.y_rot = 0.0;
        g.walk(Keys::default(), 10);
        let y = g.player.pos.y;
        g.walk(Keys { forward: true, ..Keys::default() }, 40);
        let z = g.player.pos.z;
        g.walk(Keys { forward: true, ..Keys::default() }, 1);
        (y, g.player.pos.z - z)
    };
    let ((stone_y, stone), (sand_y, sand)) = (run("stone"), run("soul_sand"));
    assert_eq!((stone_y, sand_y), (64.0, 63.875));
    // 26.3 `Entity.move` 末尾水平速度乘 0.4，下一刻再乘摩擦 0.6 × 0.91 = 0.546、加上走路的加速度 a：
    // 走稳以后每刻走 a ÷ (1 − 0.546)，灵魂沙上走 a ÷ (1 − 0.4 × 0.546)
    let want = (1.0 - 0.546) / (1.0 - 0.4 * 0.546);
    assert!((sand / stone - want).abs() < 0.001, "应是石头上的 {want}，是 {}", sand / stone);
}

// vanilla-extra-brewing / 酿造的材料都有（自然方块页有灵魂沙和地狱疣，次序照 `CreativeModeTabs`）
#[test]
fn natural_blocks_page() {
    setup();
    // 自然方块是第 2 页，原材料是第 8 页
    let page = |n: usize| -> Vec<&str> { reg().tabs[n].iter().map(|&k| reg().items[k as usize].name).filter(|n| ["soul_sand", "nether_wart"].contains(n)).collect() };
    assert_eq!(page(2), ["soul_sand", "nether_wart"]);
    let all: Vec<&str> = reg().tabs[2].iter().map(|&k| reg().items[k as usize].name).collect();
    let wart = all.iter().position(|&n| n == "nether_wart").unwrap();
    assert_eq!(all.get(wart + 1), Some(&"lily_pad"), "地狱疣紧接着睡莲");
    assert_eq!(page(8), ["nether_wart"]);
}