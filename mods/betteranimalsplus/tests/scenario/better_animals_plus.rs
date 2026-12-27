//! 场景测试：能力 better-animals-plus（openspec 变更 better-animals-plus-mod，specs/better-animals-plus/spec.md）里不要客户端的那些：
//! 类型和数值、自然生成的名单、掉落、配方、蛋、驯服、骑、谁打人。画得对不对在 `crates/client` 的 `scenario_better_animals_plus.rs`。
//!
//! 每个测试先经 [`game`]：装上模组自带的数据和全局注册表，一个进程只装一次，每个测试装的都一样。
//! 数值、名单照搬出来之前引擎里的那份（main `edaa7769` 的 `sim/src/mob/kind.rs`）。

use modapi::{AIR, DVec3, reg};
use modtest::sim::mob::kind::builtin_locals;
use modtest::sim::mob::types::{Band, spawns};
use modtest::sim::mob::{Kind, Used, flag};
use modtest::{Game, RulesDir, modjar};
use modtest::sim::rules::rules;
use std::collections::BTreeSet;
use std::sync::OnceLock;

fn setup() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled(betteranimalsplus::ID, betteranimalsplus::RESOURCES);
        modjar::install(jars).expect("装得上自带的数据");
        modtest::install_test_mods_with(&[&betteranimalsplus::MOD]);
    });
}

fn game() -> Game {
    setup();
    let rules = RulesDir::new();
    let mut g = Game::new(&[&betteranimalsplus::MOD], rules.path()).expect("建得出来");
    g.prey = true;
    g
}

fn kind(name: &str) -> Kind {
    setup();
    Kind::named(&format!("betteranimalsplus:{name}")).unwrap_or_else(|| panic!("没有 {name}"))
}

fn put(g: &mut Game, name: &str, x: f64) -> usize {
    let id = g.mobs.spawn(kind(name), DVec3::new(x, 64.0, 0.5), false, false);
    g.mobs.find(id).expect("刚放的")
}

fn touch(g: &mut Game, i: usize, held: Option<&'static str>) -> Used {
    let env = g.env();
    g.mobs.interact(i, held, &env, &|_| AIR)
}

// better-animals-plus / 十二种动物 / 数值和搬出来之前一样
#[test]
fn numbers() {
    setup();
    // 名字、宽、高、血、速度、伤害、几种花色
    let rows: [(&str, f64, f64, f32, f32, f32, u8); 12] = [
        ("deer", 1.2, 1.6, 15.0, 0.45, 0.0, 4),
        ("reindeer", 1.396, 1.8, 53.0, 0.225, 0.0, 4),
        ("gazelle", 1.0, 1.5, 15.0, 0.45, 0.0, 5),
        ("boar", 0.9, 0.9, 12.0, 0.38, 3.5, 3),
        ("brownbear", 2.0, 2.0, 30.0, 0.3, 6.0, 1),
        ("blackbear", 2.0, 1.5, 30.0, 0.3, 6.0, 2),
        ("feralwolf", 1.35, 1.5, 10.0, 0.3, 5.0, 6),
        ("coyote", 0.8, 0.9, 10.0, 0.3, 5.0, 1),
        ("badger", 0.8, 0.8, 12.0, 0.4, 2.5, 3),
        ("squirrel", 0.5, 0.5, 4.5, 0.5, 0.0, 3),
        ("pheasant", 1.0, 1.0, 4.0, 0.25, 0.0, 2),
        ("turkey", 1.0, 1.0, 6.5, 0.25, 1.0, 4),
    ];
    for (name, w, h, hp, speed, damage, coats) in rows {
        let s = kind(name).spec();
        let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
        assert!(near(s.size[0], w) && near(s.size[1], h), "{name} 的大小是 {:?}", s.size);
        assert_eq!((s.hp, s.speed, s.damage, s.variants), (hp, speed, damage, coats), "{name}");
        assert!(kind(name).wild(), "{name} 走引擎的动物行为");
        assert!(Kind::named(name).is_none(), "短名 {name} 不该查得到");
        assert_eq!(Kind::of_spawn_egg(&format!("betteranimalsplus:{name}_spawn_egg")), Some(kind(name)));
    }
    let names = |l: &[Kind]| l.iter().map(|k| k.spec().name).collect::<Vec<_>>();
    assert_eq!(names(kind("brownbear").spec().prey), ["betteranimalsplus:deer", "pig", "fox", "chicken", "betteranimalsplus:pheasant"]);
}

// better-animals-plus / 自然生成 / 五个气候带的名单
#[test]
fn spawn_lists() {
    setup();
    let t = spawns().expect("模组加了生成项");
    let want: [(Band, &[(&str, u32)]); 5] = [
        (Band::Cold, &[("reindeer", 10), ("feralwolf", 4), ("blackbear", 2)]),
        (Band::Dry, &[("coyote", 5), ("gazelle", 5)]),
        (Band::Cool, &[("deer", 16), ("brownbear", 7), ("blackbear", 5), ("feralwolf", 7), ("squirrel", 8), ("badger", 7), ("pheasant", 8)]),
        (Band::Temperate, &[("pheasant", 12), ("squirrel", 8), ("badger", 7), ("turkey", 11), ("deer", 16), ("boar", 9), ("blackbear", 4), ("brownbear", 4), ("feralwolf", 4), ("coyote", 3)]),
        (Band::Hot, &[("gazelle", 14), ("boar", 9), ("pheasant", 8), ("badger", 4), ("coyote", 4)]),
    ];
    for (band, own) in want {
        let all: Vec<(Kind, u32)> = builtin_locals(band).iter().copied().chain(own.iter().map(|&(n, w)| (kind(n), w))).collect();
        assert_eq!(t.list(band), all, "{band:?}：原有的后面接上模组的");
    }
    assert_eq!(t.herd(kind("feralwolf")), Some([1, 6]));
    assert_eq!(t.herd(kind("deer")), Some([1, 4]));
}

/// 杀 60 只这种花色的，掉过的东西的名字。
fn dropped(name: &str, variant: u8) -> BTreeSet<&'static str> {
    let mut g = game();
    let mut all = BTreeSet::new();
    for _ in 0..60 {
        let i = put(&mut g, name, 5.5);
        g.mobs.list[i].variant = variant;
        let id = g.mobs.list[i].id;
        all.extend(g.kill(id, true).iter().map(|s| s.name()));
    }
    all
}

// better-animals-plus / 掉落 / 皮毛照花色
#[test]
fn drops_follow_the_coat() {
    let set = |l: &[&'static str]| l.iter().copied().collect::<BTreeSet<_>>();
    assert_eq!(dropped("feralwolf", 1), set(&["betteranimalsplus:wolf_pelt_snowy"]));
    assert_eq!(dropped("feralwolf", 5), set(&["betteranimalsplus:wolf_pelt_red"]));
    assert!(dropped("blackbear", 0).contains("betteranimalsplus:bear_skin_black"));
    assert!(dropped("blackbear", 1).contains("betteranimalsplus:bear_skin_kermode"));
    assert_eq!(dropped("deer", 0), set(&["betteranimalsplus:venison_raw", "betteranimalsplus:antler"]));
    assert!(dropped("boar", 0).contains("porkchop"));
}

// better-animals-plus / 物品和配方 / 皮毛做皮革、烤肉
#[test]
fn recipes() {
    setup();
    let item = |n: &str| reg().item(n).unwrap_or_else(|| panic!("没有 {n}"));
    let (leather, pelt) = (item("leather"), item("betteranimalsplus:wolf_pelt_timber"));
    assert!(rules().book.iter().any(|r| r.out.id == leather && r.key.iter().any(|k| k.contains(&pelt))), "狼皮应能做皮革");
    for (raw, done) in [("venison_raw", "venison_cooked"), ("pheasant_raw", "pheasant_cooked"), ("turkey_raw", "turkey_cooked"), ("turkey_leg_raw", "turkey_leg_cooked")] {
        let [raw, done] = [raw, done].map(|n| item(&format!("betteranimalsplus:{n}")));
        assert_eq!(rules().cook_in("furnace", raw).map(|r| r.0.id), Some(done));
    }
}

// better-animals-plus / 物品和配方 / 蛋扔出去能孵
#[test]
fn eggs_hatch() {
    let mut g = game();
    let eye = DVec3::new(0.5, 65.5, 0.5);
    for _ in 0..100 {
        assert!(g.mobs.throw_egg("betteranimalsplus:turkey_egg", eye, DVec3::new(0.3, -1.0, 0.0)), "火鸡蛋扔得出去");
        g.mob_ticks(5);
    }
    let born: Vec<_> = g.mobs.list.iter().map(|m| (m.kind, m.baby())).collect();
    assert!(!born.is_empty(), "扔 100 个总该孵出几只");
    assert!(born.iter().all(|b| *b == (kind("turkey"), true)), "孵出来的是小火鸡：{born:?}");
}

/// 一只 `name` 在 3 格外，过 200 刻咬了玩家几下。
fn bites(name: &str, clock: i64) -> usize {
    let mut g = game();
    g.lv.clock = clock;
    let _ = put(&mut g, name, 3.5);
    g.mob_ticks(200);
    g.struck.len()
}

// better-animals-plus / 行为 / 谁不用招惹就打人
#[test]
fn who_attacks() {
    assert!(bites("feralwolf", 6000) > 0, "野狼白天也打人");
    assert_eq!(bites("coyote", 6000), 0, "郊狼白天不打人");
    assert!(bites("coyote", 15000) > 0, "郊狼夜里打人");
    for name in ["boar", "badger", "brownbear", "turkey", "deer"] {
        assert_eq!(bites(name, 15000), 0, "{name} 没招惹不打人");
    }
}

// better-animals-plus / 行为 / 郊狼夜里露出凶相
#[test]
fn coyote_prowls_at_night() {
    let mut g = game();
    let i = put(&mut g, "coyote", 9.5);
    g.mob_ticks(5);
    assert!(!g.mobs.list[i].has(flag::PROWL), "白天没有");
    g.lv.clock = 15000;
    g.mob_ticks(5);
    assert!(g.mobs.list[i].has(flag::PROWL), "夜里有");
    g.mobs.list[i].flags |= flag::TAME;
    g.mob_ticks(5);
    assert!(!g.mobs.list[i].has(flag::PROWL), "驯服了的夜里也没有");
}

// better-animals-plus / 行为 / 熊护崽
#[test]
fn bears_guard_their_cubs() {
    let mut g = game();
    put(&mut g, "brownbear", 4.5);
    g.mob_ticks(100);
    assert!(g.struck.is_empty(), "没有小熊时不打人");
    g.mobs.spawn(kind("brownbear"), DVec3::new(5.5, 64.0, 3.5), true, false);
    g.mob_ticks(200);
    assert!(!g.struck.is_empty(), "人在小熊旁边就打");
}

// better-animals-plus / 行为 / 骨头驯野狼
#[test]
fn bones_tame_feral_wolves() {
    let mut g = game();
    let i = put(&mut g, "feralwolf", 2.5);
    for _ in 0..200 {
        if g.mobs.list[i].has(flag::TAME) {
            break;
        }
        assert_eq!(touch(&mut g, i, Some("bone")), Used::Spend);
    }
    assert!(g.mobs.list[i].has(flag::TAME));
    assert_eq!((g.mobs.list[i].health, g.mobs.list[i].max_hp()), (30.0, 30.0));
}

// better-animals-plus / 行为 / 驯鹿不用鞍就能骑
#[test]
fn reindeer_ride_without_saddle() {
    let mut g = game();
    let i = put(&mut g, "reindeer", 2.5);
    let id = g.mobs.list[i].id;
    g.mobs.list[i].health = 40.0;
    assert_eq!(touch(&mut g, i, Some("wheat")), Used::Spend, "喂小麦");
    assert_eq!(g.mobs.list[i].health, 42.0, "小麦回 2 点血");
    assert_eq!(touch(&mut g, i, None), Used::Ride(id));
    let d = put(&mut g, "deer", 3.5);
    assert!(!matches!(touch(&mut g, d, None), Used::Ride(_)), "鹿不能骑");
}
