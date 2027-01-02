//! 场景测试：enchantment-loot 的「生物生成时带附魔的装备」（openspec 变更 enchantment-loot）。附魔和附魔提供器从官方 26.3 jar 里读，
//! 找不到 jar 就失败；CI 上由 `tools/ci/get-vanilla-jar.ps1` 下载。
//!
//! 放下来走 `Mobs::finalize_spawn`，和自然生成的一样；随机数的种子固定，每次跑结果一样。

use crate::enchantment_effects_jar::{Ench, carries, text};
use crate::vanilla_extra::kind;
use game::Drops;
use glam::{DVec3, IVec3};
use modapi::{ConversionTracker, Difficulty, EntitySpawnReason as Why, EquipmentSlot};
use modtest::commandhost::CommandGame;
use modtest::{Game, block, sim, stack};
use server::world::save::{self, LevelData, PlayerData, WorldData, testkit};
use sim::enchantment::{ENCHANTMENTS, Enchantments, read};
use sim::enchantment_provider::{MOB_SPAWN_EQUIPMENT, RandomSource};
use sim::gamerules::Rule;
use sim::item::Stack;
use sim::mob::{Mob, Mobs};
use std::path::PathBuf;
use vanilla_extra::skeleton::SkeletonData;
use vanilla_extra::zombie::ZombieData;
use world::{AIR, STONE};

// ---------------- 辅助 ----------------

/// 生物放在这里，在 (0, 0) 区块。
const NEAR: DVec3 = DVec3::new(0.5, 64.0, 2.5);
/// 第 63 天的半夜：累计过了 1512000 刻，区域难度里看时间的那一份满了。
const LATE: i64 = 63 * 24_000 + 18_000;
/// 第一天的半夜。
const FIRST: i64 = 18_000;
/// 区块有人待够这么久，看它的那一份就满了。
const LONG: u64 = 3_600_000;

const ARMOR: [(EquipmentSlot, &str); 4] =
    [(EquipmentSlot::Head, "iron_helmet"), (EquipmentSlot::Chest, "iron_chestplate"), (EquipmentSlot::Legs, "iron_leggings"), (EquipmentSlot::Feet, "iron_boots")];

fn jar() -> PathBuf {
    assets::find_jar(None).expect("这组测试要本机的官方 26.3 jar")
}

/// 装着 `vanilla_extra`、附魔从 jar 里读的一局，不自然生成生物。[`NEAR`] 的区域难度由难度、时刻、区块待了多久定，系数要正好是 `k`。
#[track_caller]
fn field(difficulty: Difficulty, clock: i64, inhabited: u64, k: f32) -> CommandGame {
    let mut c = crate::enchantments::game(Some(&jar()));
    let all = c.commands.enchantments().clone();
    let g = &mut c.host.game;
    g.lv.enchantments = all;
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    (g.lv.difficulty, g.lv.clock, g.lv.day) = (difficulty, clock, clock as f64);
    g.mobs.inhabited.insert((0, 0), inhabited);
    // 走一刻，难度、时刻、附魔才抄到生物那边
    g.mob_ticks(1);
    assert!(g.mobs.enchantments.len() >= 43, "前提：生物那边有附魔的注册表");
    assert!(g.mobs.enchantments.providers.contains_key(MOB_SPAWN_EQUIPMENT), "前提：读到了附魔提供器");
    assert_eq!(g.mobs.difficulty_at(NEAR).special_multiplier(), k, "前提：区域难度的系数");
    c
}

/// 区域难度的系数是 1：困难，时间和区块待的时间都满了。
fn hardest() -> CommandGame {
    field(Difficulty::Hard, LATE, LONG, 1.0)
}

/// 清掉生物和记下的事，连着放几千只也不越积越多。
fn wipe(g: &mut Game) {
    g.mobs.list.clear();
    g.mobs.slain.clear();
    g.mobs.out = Default::default();
}

/// 穿上整套没有附魔的铁甲，主手拿着 `hand`。
fn dress(m: &mut Mob, hand: &str) {
    for (slot, name) in ARMOR {
        m.set_item_slot(slot, Some(stack(name, 1)));
    }
    m.set_item_slot(EquipmentSlot::MainHand, Some(stack(hand, 1)));
}

/// 放一只，`hand` 是 Some 的先 [`dress`]，再照 `why` 生成。别的生物先清掉。
fn spawned<'a>(g: &'a mut Game, name: &str, hand: Option<&str>, why: Why) -> &'a Mob {
    wipe(g);
    let id = g.mobs.spawn(kind(name), NEAR, false, false);
    if let Some(hand) = hand {
        dress(g.mobs.get_mut(id).unwrap(), hand);
    }
    g.mobs.finalize_spawn(id, why, &mut None);
    g.mobs.get(id).unwrap()
}

fn enchanted(s: &Stack) -> bool {
    !read(s, ENCHANTMENTS).is_empty()
}

/// 这件上的附魔都配得上它，等级不超，没有宝藏附魔，互不冲突。
#[track_caller]
fn proper(s: &Stack, all: &Enchantments) {
    let have = read(s, ENCHANTMENTS);
    let item = format!("minecraft:{}", s.name());
    for (i, (id, level)) in have.iter().enumerate() {
        let e = all.get(id).unwrap_or_else(|| panic!("没有登记 {id}"));
        assert!(e.supports(&item), "{id} 附不到 {item} 上");
        assert!((1..=e.max_level).contains(level), "{item} 上的 {id} 是 {level} 级，最高 {}", e.max_level);
        assert!(!all.has_tag("minecraft:treasure", id), "{item} 上有宝藏附魔 {id}");
        for (other, _) in &have[i + 1..] {
            assert!(e.compatible(all.get(other).unwrap_or_else(|| panic!("没有登记 {other}"))), "{item} 上的 {id} 和 {other} 冲突");
        }
    }
}

/// `n` 在 `total` 里占的份在 `want` 上下 `tolerance` 以内。
#[track_caller]
fn share(what: &str, n: usize, total: usize, want: f64, tolerance: f64) {
    let got = n as f64 / total as f64;
    assert!((got - want).abs() <= tolerance, "{what}：{total} 只里 {n} 只，占 {got:.4}，应是 {want} 上下 {tolerance}");
}

// ---------------- 生物生成时带附魔的装备 ----------------

// enchantment-loot / 生物生成时带附魔的装备 / 难度最高时
// 自然生成的很少凑得齐整套铁甲，所以先穿好：`populateDefaultEquipmentSlots` 不换已经穿着的，弓是生成时发的
#[test]
fn 难度最高时() {
    let mut c = hardest();
    let g = &mut c.host.game;
    let all = g.mobs.enchantments.clone();
    assert!(all.tagged("minecraft:treasure").count() > 0, "前提：宝藏附魔的标签读到了");
    let (mut bows, mut armor) = (0, [0; 4]);
    for _ in 0..2000 {
        let m = spawned(g, "skeleton", Some("bow"), Why::Natural);
        let bow = m.item_by_slot(EquipmentSlot::MainHand).expect("拿着弓");
        assert_eq!(bow.name(), "bow", "前提：拿着弓");
        proper(&bow, &all);
        bows += enchanted(&bow) as usize;
        for (n, (slot, name)) in armor.iter_mut().zip(ARMOR) {
            let s = m.item_by_slot(slot).expect("穿着铁甲");
            assert_eq!(s.name(), name, "前提：穿的还是铁甲");
            proper(&s, &all);
            *n += enchanted(&s) as usize;
        }
    }
    share("弓", bows, 2000, 0.25, 0.03);
    for (n, (_, name)) in armor.into_iter().zip(ARMOR) {
        share(name, n, 2000, 0.5, 0.03);
    }
}

// enchantment-loot / 生物生成时带附魔的装备 / 难度低时
// 简单难度再久也到不了 2（`DifficultyInstance`），普通难度第一天是 1.5
#[test]
fn 难度低时() {
    for (difficulty, clock, inhabited) in [(Difficulty::Easy, LATE, LONG), (Difficulty::Normal, FIRST, 0)] {
        let mut c = field(difficulty, clock, inhabited, 0.0);
        let g = &mut c.host.game;
        for (name, hand) in [("skeleton", "bow"), ("zombie", "iron_sword")] {
            for _ in 0..1000 {
                let gear = spawned(g, name, Some(hand), Why::Natural).gear();
                assert_eq!(gear.iter().flatten().count(), 5, "前提：手里和四件盔甲都在");
                assert!(!gear.iter().flatten().any(enchanted), "{difficulty:?} 的 {name} 不该有附魔：{gear:?}");
            }
        }
    }
}

/// 测试存档的目录，用完删。
struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// enchantment-loot / 生物生成时带附魔的装备 / 打死了掉下来
// 存盘走真的存档文件：地上的头盔和还活着的僵尸头上的都看
#[test]
fn 打死了掉下来() {
    const PROTECTION: Ench<'static> = &[("protection", 2)];
    let want = [("minecraft:protection".to_string(), 2)];
    let mut c = hardest();
    c.ok(&format!("item replace entity @s weapon.mainhand with {}", text("iron_helmet", PROTECTION)));
    let helmet = c.host.items[0].clone();
    carries(helmet.clone(), "iron_helmet", PROTECTION);
    let g = &mut c.host.game;
    let zombie = kind("zombie");

    // 掉装备的机会是 8.5%，300 只里总有掉的
    let mut dropped = Vec::new();
    for _ in 0..300 {
        wipe(g);
        let id = g.mobs.spawn(zombie, NEAR, false, false);
        g.mobs.get_mut(id).unwrap().set_item_slot(EquipmentSlot::Head, helmet.clone());
        let drops = g.kill(id, true);
        assert!(!g.mobs.get(id).unwrap().alive(), "前提：打死了");
        dropped.extend(drops.into_iter().filter(|s| s.name() == "iron_helmet"));
    }
    assert!(!dropped.is_empty(), "前提：有掉头盔的");
    for s in &dropped {
        assert_eq!(read(s, ENCHANTMENTS), want, "掉的头盔还是保护 II");
    }

    wipe(g);
    let id = g.mobs.spawn(zombie, NEAR, false, false);
    g.mobs.get_mut(id).unwrap().set_item_slot(EquipmentSlot::Head, helmet.clone());
    let mut drops = Drops::new();
    drops.spawn_item(NEAR, DVec3::ZERO, dropped[0].clone(), 10);
    let world = WorldData::capture("rmc-test", 7, 0.0, PlayerData::capture(&g.player, &Default::default()), &drops, LevelData::default(), &g.mobs);
    let root = Root(testkit::temp_root("enchanted-gear"));
    testkit::write(&root.0, "w", &Default::default(), world).expect("写得成");
    let file = std::fs::read_to_string(testkit::overworld_dir(&root.0, "w").join("level.json")).expect("应有主世界 level.json");
    assert!(file.contains("protection"), "文件里写的是附魔的名字，不是这次运行的编号");

    let l = save::open(&root.0, "w").expect("打得开");
    let world = l.world.as_ref().expect("应有 world.json");
    let mut back = Drops::new();
    world.overworld.restore_drops(&mut back);
    let [item] = &back.list[..] else { panic!("应正好一个掉落物，有 {} 个", back.list.len()) };
    assert_eq!(item.stack, dropped[0], "地上的头盔和存之前一样");
    assert_eq!(read(&item.stack, ENCHANTMENTS), want, "重开以后地上的头盔还是保护 II");
    let mut mobs = Mobs::new(8);
    mobs.set_hooks(g.hooks.clone());
    world.overworld.restore_mobs(&mut mobs);
    let [m] = &mobs.list[..] else { panic!("应正好一只生物，有 {} 只", mobs.list.len()) };
    assert_eq!((m.kind, m.item_by_slot(EquipmentSlot::Head)), (zombie, helmet), "重开以后僵尸头上的也在");
}

// enchantment-loot / 生物生成时带附魔的装备 / 和原版一样的挑法
// 对照数据由 `tools/命令导出/LootDump.java` 从原版导出：物品、系数、种子、附魔（按 id 排）
#[test]
fn 和原版一样的挑法() {
    const ROWS: &str = include_str!("../../../../crates/sim/tests/data/spawn_enchants.tsv");
    let c = crate::enchantments::game(Some(&jar()));
    let all = c.commands.enchantments();
    let provider = all.providers.get(MOB_SPAWN_EQUIPMENT).expect("jar 里有 mob_spawn_equipment");
    let (mut compared, mut wrong, mut missing) = (0, Vec::new(), std::collections::BTreeSet::new());
    for l in ROWS.lines() {
        let [item, k, seed, want] = l.split('\t').collect::<Vec<_>>()[..] else { panic!("这一行不对：{l}") };
        let Some(mut s) = Stack::named(item, 1) else {
            missing.insert(item);
            continue;
        };
        let (k, seed): (f32, i64) = (k.parse().expect("系数"), seed.parse().expect("种子"));
        provider.enchant(&mut s, all, &mut RandomSource::legacy(seed), k);
        let got: Vec<String> = read(&s, ENCHANTMENTS).iter().map(|(id, level)| format!("{id}={level}")).collect();
        let got = if got.is_empty() { "-".to_string() } else { got.join(",") };
        if got != want {
            wrong.push(format!("{item} {k} {seed}\n  原版 {want}\n  这里 {got}"));
        }
        compared += 1;
    }
    // 引擎还没有矛；加了以后这里会失败，把它从这一行去掉、下面改成 1680
    assert_eq!(missing.into_iter().collect::<Vec<_>>(), ["minecraft:iron_spear"], "引擎没有的物品");
    assert_eq!(compared, 1620, "27 种物品、5 个系数、12 个种子，每行都要比到");
    assert!(wrong.is_empty(), "{compared} 行里 {} 行和原版不一样，前 30 行：\n{}", wrong.len(), wrong[..wrong.len().min(30)].join("\n"));
}

/// 系数是 1 时放 200 只穿铁甲拿弓的骷髅，附了的魔（id, 等级）各是哪些。
fn picked(g: &mut Game) -> std::collections::BTreeSet<(String, i32)> {
    (0..200).flat_map(|_| spawned(g, "skeleton", Some("bow"), Why::Natural).gear().into_iter().flatten().flat_map(|s| read(&s, ENCHANTMENTS)).collect::<Vec<_>>()).collect()
}

// enchantment-loot / 生物生成时带附魔的装备 / 数据包改了提供器
#[test]
fn 数据包改了提供器() {
    let mut c = hardest();
    assert!(picked(&mut c.host.game).len() > 5, "前提：jar 里的提供器挑得出好几种");
    c.write("data/minecraft/enchantment_provider/mob_spawn_equipment.json", r#"{"type":"minecraft:single","enchantment":"minecraft:unbreaking","level":2}"#);
    c.reopen();
    let all = c.commands.enchantments().clone();
    let g = &mut c.host.game;
    g.lv.enchantments = all;
    g.mob_ticks(1);
    assert_eq!(g.mobs.difficulty_at(NEAR).special_multiplier(), 1.0, "前提：重开以后系数还是 1");
    assert_eq!(picked(g).into_iter().collect::<Vec<_>>(), [("minecraft:unbreaking".to_string(), 2)], "只有数据包里写的耐久 II");
}

// enchantment-loot / 生物生成时带附魔的装备 / 没有打开原版附魔
#[test]
fn 没有打开原版附魔() {
    let mut c = hardest();
    let g = &mut c.host.game;
    assert!(!picked(g).is_empty(), "前提：打开了的会附");
    g.lv.enchantments = Default::default();
    g.mob_ticks(1);
    assert!(g.mobs.enchantments.is_empty(), "前提：生物那边没有附魔的注册表");
    assert_eq!(picked(g).len(), 0);
}

// enchantment-loot / 生物生成时带附魔的装备：会给初始装备附魔的每一种都真的附，装备是生成时自己穿的
// 僵尸一类困难难度 5% 拿武器，其中四分之一附魔，2000 只里约 25 只
#[test]
fn 每一种都会附魔() {
    let mut c = hardest();
    let g = &mut c.host.game;
    for name in ["zombie", "husk", "zombie_villager", "skeleton", "stray", "bogged", "parched"] {
        let (mut hands, mut armor) = (0, 0);
        for _ in 0..2000 {
            let m = spawned(g, name, None, Why::Natural);
            hands += m.item_by_slot(EquipmentSlot::MainHand).is_some_and(|s| enchanted(&s)) as usize;
            armor += ARMOR.iter().any(|(slot, _)| m.item_by_slot(*slot).is_some_and(|s| enchanted(&s))) as usize;
        }
        assert!(hands > 0 && armor > 0, "{name}：2000 只里手里的附了魔的 {hands} 只，盔甲附了魔的 {armor} 只");
    }
}

/// 以 `c` 为底的一格坑：四面石头，里面 `high` 格高的 `fill`。
fn pit(g: &Game, c: IVec3, fill: &str, high: i32) {
    for x in -1..=1 {
        for z in -1..=1 {
            for y in 0..high + 2 {
                let b = if x != 0 || z != 0 { STONE } else if y < high { block(fill) } else { AIR };
                g.world.set(c + IVec3::new(x, y, z), b);
            }
        }
    }
}

// enchantment-loot / 生物生成时带附魔的装备：变过来的（`EntitySpawnReason.CONVERSION`）不添装备，带过来的也不附魔
#[test]
fn 变过来的不添装备也不附魔() {
    let mut c = hardest();
    let g = &mut c.host.game;
    // 僵尸一类的 `finalizeSpawn`
    for name in ["zombie", "husk", "zombie_villager"] {
        for _ in 0..500 {
            let bare = spawned(g, name, None, Why::Conversion).gear();
            assert_eq!(bare, [const { None }; 6], "{name} 不添装备");
            let gear = spawned(g, name, Some("iron_sword"), Why::Conversion).gear();
            assert_eq!(gear.iter().flatten().count(), 5, "前提：带着的都在");
            assert!(!gear.iter().flatten().any(enchanted), "{name} 带过来的不附魔：{gear:?}");
        }
    }

    // 真的变一次：尸壳泡水、骷髅冻着，差一刻就变完
    let soon = ConversionTracker { affliction_time: 0, conversion_time: Some(0) };
    for (from, to, hand, fill, high, at) in [("husk", "zombie", "iron_sword", "water", 3, IVec3::new(8, 64, 8)), ("skeleton", "stray", "bow", "powder_snow", 1, IVec3::new(3, 64, 8))] {
        pit(g, at, fill, high);
        for i in 0..100 {
            wipe(g);
            let id = g.mobs.spawn(kind(from), at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), false, false);
            let m = g.mobs.get_mut(id).unwrap();
            if i % 2 == 0 {
                dress(m, hand);
            }
            if from == "husk" {
                m.data_mut::<ZombieData>().expect("僵尸的字段").drowning = soon;
            } else {
                m.data_mut::<SkeletonData>().expect("骷髅的字段").freezing = soon;
            }
            let before = m.gear();
            g.mob_ticks(1);
            let [m] = &g.mobs.list[..] else { panic!("应正好剩一只，有 {} 只", g.mobs.list.len()) };
            assert_eq!(m.kind, kind(to), "前提：{from} 变成了 {to}");
            assert_eq!(m.gear(), before, "{from} 变成 {to}，装备原样带过去");
        }
    }
}
