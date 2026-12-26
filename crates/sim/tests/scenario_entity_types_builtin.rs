//! 场景测试：entity-types 的需求「不注册实体类型时原有生物不变」（openspec 变更 mod-entities，
//! specs/entity-types/spec.md；design.md D1、D14）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要的是没有任何模组注册实体类型的那种。
//!
//! 这个测试二进制的全局注册表只装模组列表 `[incontrol]`（[`setup`]），不装任何注册实体类型的模组，
//! 也不装 `modtest::TEST_A`、`TEST_B`：所以本文件不用 `modtest::Game`（它会先装那两个测试模组），
//! 世界、`Level`、`Mobs` 自己搭，事件总线用 `build(&[&incontrol::MOD], ..)` 建。
//! 每个测试碰 `Kind` 或注册表之前一律先 [`setup`]（种类总数取决于装进来的模组）。

use glam::{DVec3, IVec3};
use sim::hooks::{Actor, Env, Hooks, build};
use sim::item::Stack;
use sim::level::{Level, View};
use sim::mob::{Kind, Mobs, kind};
use sim::player::{GameMode, Player};
use std::sync::Arc;
use world::climate::Climate;
use world::{AIR, BlockId, STONE};

/// 浮点比较的容差。
const EPS: f64 = 1e-6;

/// 原有 23 种按编号排的存档名（规格「原有 23 种的编号和数值」）。
const NAMES: [&str; 23] = [
    "cow", "pig", "sheep", "chicken", "wolf", "fox", "cat", "deer", "reindeer", "gazelle", "boar", "brownbear", "blackbear", "feralwolf",
    "coyote", "badger", "squirrel", "pheasant", "turkey", "bee", "rat", "sparrow", "scarecrow",
];

// ---------------- 全局注册表 ----------------

/// 装上只有 `[incontrol]` 的全局注册表，一个测试二进制只装一次。
fn setup() {
    static DONE: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    if let Err(e) = DONE.get_or_init(|| modtest::install_mods(&[&incontrol::MOD])) {
        panic!("装不上只有 incontrol 的注册表：{e}");
    }
}

// ---------------- 测试世界 ----------------

/// 测试世界：y < 64 是石头，其余空气（石头上不会自然生成动物）。
struct Stone;

impl View for Stone {
    fn block(&self, p: IVec3) -> BlockId {
        if p.y < 64 { STONE } else { AIR }
    }
    fn roof(&self, _x: i32, _z: i32) -> i32 {
        64
    }
}

fn stack(name: &str, n: u8) -> Stack {
    setup();
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 生物那边的"玩家这一刻的样子"。
fn mob_env(pos: DVec3) -> sim::mob::Env {
    sim::mob::Env {
        who: sim::mob::PLAYER,
        pos,
        eye: pos + DVec3::new(0.0, 1.62, 0.0),
        bbox: sim::Aabb::at_feet(pos, 0.6, 1.8),
        seen: true,
        prey: false,
        sneaking: false,
        held: None,
        off: None,
        worn: [None; 4],
        staff: false,
        day: 6000.0,
        radius: 4,
        rain: false,
        thunder: false,
        clock: 6000,
    }
}

/// 模组列表只有 `incontrol` 的事件总线（规则目录用临时的，返回的目录要留着，drop 时删掉）。
fn hooks() -> (modtest::RulesDir, Arc<Hooks>) {
    setup();
    let d = modtest::RulesDir::new();
    let h = Arc::new(build(&[&incontrol::MOD], &Env { rules_dir: d.path().to_path_buf() }).expect("InControl 应通过启动检查"));
    (d, h)
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() < EPS
}

/// 断言一个种类的存档名、宽高、生命，`speed` 给了时也断言速度。
fn check(k: Kind, name: &str, w: f64, h: f64, hp: f32, speed: Option<f32>) {
    let s = k.spec();
    assert_eq!(s.name, name, "编号 {} 的存档名", k.index());
    assert!(approx(s.size[0], w), "{name} 的宽应是 {w}，实际 {}", s.size[0]);
    assert!(approx(s.size[1], h), "{name} 的高应是 {h}，实际 {}", s.size[1]);
    assert!(approx(s.hp as f64, hp as f64), "{name} 的生命应是 {hp}，实际 {}", s.hp);
    if let Some(v) = speed {
        assert!(approx(s.speed as f64, v as f64), "{name} 的速度应是 {v}，实际 {}", s.speed);
    }
}

// ---------------- 场景 ----------------

// entity-types / 不注册实体类型时原有生物不变 / 原有 23 种的编号和数值
#[test]
fn builtin_ids_and_values() {
    setup();
    assert_eq!(Kind::count(), 23, "只装 incontrol 时生物种类一共 23 种");
    let all: Vec<Kind> = Kind::all().collect();
    assert_eq!(all.len(), 23, "Kind::all() 应有 23 种");
    for (i, k) in all.iter().enumerate() {
        assert_eq!(k.index(), i, "Kind::all() 按编号排");
        assert!(k.is_builtin(), "编号 {i} 是原有的种类");
    }
    assert_eq!(kind::ALL.len(), 23);
    assert_eq!(kind::ALL.to_vec(), all, "kind::ALL 和 Kind::all() 一致");

    // 关联常量的编号
    assert_eq!(Kind::Cow.index(), 0);
    assert_eq!(Kind::Chicken.index(), 3);
    assert_eq!(Kind::Scarecrow.index(), 22);
    assert_eq!(all[0], Kind::Cow);
    assert_eq!(all[3], Kind::Chicken);
    assert_eq!(all[22], Kind::Scarecrow);

    check(Kind::Cow, "cow", 0.9, 1.4, 10.0, Some(0.2));
    check(Kind::Chicken, "chicken", 0.4, 0.7, 4.0, Some(0.25));
    check(Kind::Scarecrow, "scarecrow", 0.8, 2.35, 20.0, None);

    let names: Vec<&str> = all.iter().map(|k| k.spec().name).collect();
    assert_eq!(names, NAMES, "按编号排的存档名");
}

// entity-types / 不注册实体类型时原有生物不变 / 按短名查原有的种类
#[test]
fn builtin_lookup_by_short_name() {
    setup();
    let sheep = Kind::named("sheep");
    assert_eq!(sheep, Some(Kind::Sheep), "按 sheep 查到的是羊");
    assert_eq!(sheep.map(Kind::index), Some(2), "羊的编号是 2");
    assert_eq!(Kind::named("minecraft:sheep"), None, "按 minecraft:sheep 查不到");
    assert_eq!(Kind::named("Sheep"), None, "按 Sheep 查不到");
}

// entity-types / 不注册实体类型时原有生物不变 / 自然生成的名单不变
#[test]
fn builtin_cold_spawn_list() {
    setup();
    // 寒冷气候带：温度 0.0（小于 0.15），不随高度变冷
    let cold = Climate { temp: 0.0, rain: true, lapse: 0.0, from: 64 };
    assert!(cold.at(64) < 0.15, "场景本身应是寒冷气候带");
    let got: Vec<(Kind, u32)> = kind::locals(&cold, 64).to_vec();
    let want = vec![(Kind::Reindeer, 10), (Kind::Fox, 4), (Kind::FeralWolf, 4), (Kind::Sheep, 3), (Kind::BlackBear, 2)];
    assert_eq!(got, want, "寒冷带名单：驯鹿 10、狐狸 4、野狼 4、羊 3、黑熊 2，顺序和权重都一样");
}

// entity-types / 不注册实体类型时原有生物不变 / 生物计数的长度
#[test]
fn builtin_census_length() {
    let (_rules, h) = hooks();
    let world = Stone;
    let mut lv = Level::new(1);
    lv.set_hooks(h.clone());
    let mut mobs = Mobs::new(1);
    mobs.set_hooks(h.clone());
    let env = mob_env(DVec3::new(0.5, 64.0, 0.5));
    let pl = Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival);

    let cow_egg = Actor::new(&pl, Some(stack("cow_spawn_egg", 1)));
    for i in 0..2 {
        let pos = DVec3::new(0.5 + i as f64 * 2.0, 64.0, 0.5);
        assert!(mobs.spawn_egg(&world, &env, &cow_egg, Kind::Cow, pos, false).is_some(), "第 {i} 头牛应放出来");
    }
    let chicken_egg = Actor::new(&pl, Some(stack("chicken_spawn_egg", 1)));
    assert!(mobs.spawn_egg(&world, &env, &chicken_egg, Kind::Chicken, DVec3::new(0.5, 64.0, 4.5), false).is_some(), "鸡应放出来");

    // 像 client 那样：生物走一刻，下一刻开始时数一遍
    mobs.tick(&world, &env);
    lv.time += 1;
    mobs.take_census(&mut lv);

    assert_eq!(lv.census.len(), 23, "计数表有 23 项");
    assert_eq!(lv.census[Kind::Cow.index()], 2, "牛那一项是 2");
    assert_eq!(lv.census[Kind::Chicken.index()], 1, "鸡那一项是 1");
    assert_eq!(lv.census.iter().sum::<u32>(), 3, "总数是 3");
}
