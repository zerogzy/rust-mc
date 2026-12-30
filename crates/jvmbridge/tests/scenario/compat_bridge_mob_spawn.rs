//! 场景测试：compat-bridge-mob-spawn（openspec 变更 compat-bridge-4，specs/compat-bridge-mob-spawn/spec.md，design.md D1、D2、D7），
//! 4 个需求 6 个场景，一个场景一个测试。
//!
//! 约定：
//! - 测试模组是 `testmod/rmc_test_mobs`，由桥装上；都用 [`shared`] 的世界，锁拿到测试结束。用到它的：生物 `hopper`、
//!   物品 `hopper_spawn_egg`、`BuildCreativeModeTabContentsEvent` 的监听（每收到一次说一行 `tab <页的 id>`）、
//!   三个 `SoundEvent`（`hopper.say`、`hopper.baby`、`hopper.hurt`）、`RegisterSpawnPlacementsEvent` 登记的谓词
//!   （脚下是草方块且亮度大于 8）、群系修改器类型 `rmc_test_mobs:add_spawn` 和数据包里它的两份 json
//!   （`forest_hoppers.json`、缺 `spawn` 的 `no_spawn.json`）。
//! - 「放出来」：对着方块右键的那一段在 client 里（按 `Kind::of_spawn_egg` 认出手里的蛋放哪种，再调 `Mobs::spawn_egg`），
//!   这里没有 client，走的是这两步本身。
//! - 「谓词」：直接调引擎类型表里登记的生成位置规则（`sim::mob::types::get(kind).placement`），世界是 `modtest::Flat`
//!   （`grass` 为真：y = 63 是草方块）；另用自然生成的入口 `Mobs::spawn_group` 看"谓词返回假的位置不生成"。
//! - 「加进名单」：引擎没有群系，拿五个气候带代替（`world::climate::Band`）。一个带在不在 `#minecraft:is_forest` 里照引擎的
//!   对应算（[`forest_bands`]）：带自己带的标签（`Band::tags`），加上 jar 里群系标签文件 `minecraft:is_forest` 列的那些。
//! - 启动时写的日志在 [`Started::log`] 里。
//! - 期望值来自规格。

use crate::common::*;
use glam::{DVec3, IVec3};
use modtest::Game;
use sim::item::Stack;
use sim::level::{Event as Ev, View};
use sim::mob::kind::builtin_locals;
use sim::mob::types::{self, Band, SpawnCtx, spawns};
use sim::mob::{Kind, Mob};

/// 测试模组的 modId。
const MOD: &str = "rmc_test_mobs";
const HOPPER: &str = "rmc_test_mobs:hopper";
const EGG: &str = "rmc_test_mobs:hopper_spawn_egg";
const SAY: &str = "rmc_test_mobs:hopper.say";
const BABY: &str = "rmc_test_mobs:hopper.baby";
const HURT: &str = "rmc_test_mobs:hopper.hurt";
/// 群系修改器的类型和 json 里写的群系标签。
const MODIFIER: &str = "rmc_test_mobs:add_spawn";
const FOREST: &str = "minecraft:is_forest";

/// 引擎里刷怪蛋物品页的下标（`minecraft:spawn_eggs` 是物品页 9）。
const SPAWN_EGG_TAB: usize = 9;
/// 测试世界的地面：y = 63 是地表方块，生物站在 y = 64。
const GROUND_Y: i32 = 63;
/// 放一群的中心（落脚的格子在它周围 ±5 格以内）。
const CX: i32 = 0;
const CZ: i32 = 0;
/// 自然生成放几群（每群至少 1 只，多放几群让"一只也没有"不靠运气）。
const GROUPS: usize = 10;

// ---------------- 辅助 ----------------

fn hopper(s: &Started) -> Kind {
    Kind::named(HOPPER).unwrap_or_else(|| panic!("类型表里没有 {HOPPER}，启动日志：{:#?}", s.log))
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

fn count_hoppers(s: &Started, g: &Game) -> usize {
    let k = hopper(s);
    g.mobs.list.iter().filter(|m| m.kind == k && m.alive()).count()
}

fn block_name(g: &Game, p: IVec3) -> &'static str {
    world::blocks::reg().block(View::block(&g.world, p)).name
}

/// 落脚那一片（中心 ±5 格）的每一列各调一次 `f(x, z)`。
fn each_column(mut f: impl FnMut(i32, i32)) {
    for x in CX - 5..=CX + 5 {
        for z in CZ - 5..=CZ + 5 {
            f(x, z);
        }
    }
}

/// 在这一片放 [`GROUPS`] 群 hopper（自然生成的入口），返回一共生成了几只。
fn spawn_groups(s: &Started, g: &mut Game) -> usize {
    let (env, k) = (g.env(), hopper(s));
    let before = count_hoppers(s, g);
    for _ in 0..GROUPS {
        g.mobs.spawn_group(&g.world, k, CX, CZ, &env);
    }
    count_hoppers(s, g) - before
}

/// 哪些气候带在 `#minecraft:is_forest` 里，照引擎的群系对应：带自己带的标签里有它，或者 jar 的群系标签文件
/// `data/minecraft/tags/worldgen/biome/is_forest.json` 列了这个带带的标签（只展开这一层）。
fn forest_bands() -> Vec<Band> {
    let mut names = vec![FOREST.to_string()];
    for f in modjar::get().data_files("tags/worldgen/biome") {
        if format!("{}:{}", f.namespace, f.path) != FOREST {
            continue;
        }
        let json: serde_json::Value = serde_json::from_slice(modjar::strip_bom(&f.bytes)).unwrap_or_else(|e| panic!("群系标签 {FOREST}（{}）读不了：{e}", f.jar));
        let values = json.get("values").and_then(|v| v.as_array()).into_iter().flatten();
        names.extend(values.filter_map(|v| v.as_str().or_else(|| v.get("id").and_then(|i| i.as_str()))).filter_map(|v| v.strip_prefix('#')).map(str::to_string));
    }
    Band::ALL.into_iter().filter(|b| b.tags().iter().any(|t| names.iter().any(|n| n == t))).collect()
}

/// 这个带的自然生成名单里 hopper 的各项权重。
fn listed(s: &Started, b: Band) -> Vec<u32> {
    let k = hopper(s);
    let list = spawns().map_or(builtin_locals(b), |t| t.list(b));
    list.iter().filter(|x| x.0 == k).map(|x| x.1).collect()
}

/// `mark` 之后放过的声音名：`lv.events` 里的 `Sound` 加 `mobs.out.events` 里的 `Cry`（生物的叫声走后一个）。
fn sounds_since(g: &Game, (lv_from, mob_from): (usize, usize)) -> Vec<String> {
    let mut out: Vec<String> = g.sounds().into_iter().skip(lv_from).map(|(n, _)| n).collect();
    out.extend(g.mobs.out.events.iter().skip(mob_from).filter_map(|e| if let Ev::Cry { name, .. } = e { Some(name.to_string()) } else { None }));
    out
}

// ---------------- 刷怪蛋和物品页 ----------------

// compat-bridge-mob-spawn / 刷怪蛋和物品页 / 放出来
#[test]
fn spawn_egg_places_hopper() {
    let (s, _lock) = shared(MOD);
    let k = hopper(s);
    let mut g = game(s);
    g.held = Some(Stack::named(EGG, 1).unwrap_or_else(|| panic!("注册表里没有物品 {EGG}，启动日志：{:#?}", s.log)));
    // 手里的蛋放哪种：引擎认它是 hopper 的刷怪蛋
    assert_eq!(Kind::of_spawn_egg(g.held.clone().expect("刚拿的").name()), Some(k), "{EGG} 应是 {HOPPER} 的刷怪蛋");
    assert!(types::get(k).expect("hopper 在类型表里").eggs.iter().any(|e| e.as_str() == EGG), "类型表里 hopper 的刷怪蛋应有 {EGG}");

    // 对着地面 (3, 63, 2) 的顶面右键：放在它上面那一格
    let ground = IVec3::new(3, GROUND_Y, 2);
    assert_eq!(block_name(&g, ground), "stone", "前提：点的是地面");
    assert_eq!(count_hoppers(s, &g), 0, "前提：开始时没有 hopper");
    let id = g.spawn_egg(k, ground.as_dvec3() + DVec3::new(0.5, 1.0, 0.5)).expect("刷怪蛋放一只不应被取消");
    let m = mob(&g, id);
    assert_eq!(m.kind, k, "放出来的应是 {HOPPER}");
    assert!(m.alive() && !m.baby(), "放出来的是活的成年的");
    assert_eq!(m.pos.floor().as_ivec3(), ground + IVec3::Y, "应在点的那一格上面");
    assert_eq!(count_hoppers(s, &g), 1, "世界里多了一只 hopper");
}

// compat-bridge-mob-spawn / 刷怪蛋和物品页 / 物品页
#[test]
fn egg_in_spawn_egg_tab() {
    let (s, _lock) = shared(MOD);
    let reg = world::blocks::reg();
    let names: Vec<&str> = reg.tabs[SPAWN_EGG_TAB].iter().map(|&i| reg.items[i as usize].name).collect();
    assert!(names.iter().any(|n| n.ends_with("_spawn_egg") && !n.starts_with(MOD)), "前提：这一页是刷怪蛋页（里面有原有的刷怪蛋）：{names:?}");
    assert_eq!(names.iter().filter(|&&n| n == EGG).count(), 1, "刷怪蛋那一页里应有 {EGG}：{names:?}");
    // 需求正文：事件对刷怪蛋那一页发一次，别的页不发
    let tabs: Vec<String> = said(&s.log).into_iter().filter(|l| l.starts_with("tab ")).collect();
    assert_eq!(tabs, ["tab minecraft:spawn_eggs"], "BuildCreativeModeTabContentsEvent 应只对刷怪蛋那一页发一次");
    // 别的页里没有它
    for (i, tab) in reg.tabs.iter().enumerate() {
        if i != SPAWN_EGG_TAB {
            assert!(!tab.iter().any(|&k| reg.items[k as usize].name == EGG), "第 {i} 页里不该有 {EGG}");
        }
    }
}

// ---------------- 声音 ----------------

// compat-bridge-mob-spawn / 声音 / 叫声的名字
#[test]
fn sound_names() {
    let (s, _lock) = shared(MOD);
    let k = hopper(s);
    let sounds = types::get(k).expect("hopper 在类型表里").builder.class.sounds;
    assert_eq!(sounds.ambient, SAY, "平时的叫声");
    assert_eq!(sounds.baby_ambient, BABY, "幼年的叫声");
    assert_eq!(sounds.hurt, HURT, "受伤的叫声");
    // hopper 没重写 getDeathSound
    assert_eq!(sounds.death, "", "没重写 getDeathSound，死的时候不出声");

    // 挨打时放的就是这个名字
    let mut g = game(s);
    let id = g.mobs.spawn(k, DVec3::new(2.5, 64.0, 0.5), false, false);
    let at = (g.sounds().len(), g.mobs.out.events.len());
    let i = g.mobs.find(id).expect("找得到 hopper");
    let from = g.player.pos;
    g.mobs.hurt(&g.world, i, 1.0, sim::mob::PLAYER, Some(from), 0.4);
    let m = mob(&g, id);
    assert!(m.alive() && m.health < m.max_hp(), "前提：挨了打、没死（血 {}）", m.health);
    let heard = sounds_since(&g, at);
    assert_eq!(heard.iter().filter(|n| *n == HURT).count(), 1, "挨打时应放恰好一次 {HURT}：{heard:?}");
}

// ---------------- 生成规则 ----------------

// compat-bridge-mob-spawn / 生成规则 / 谓词
#[test]
fn spawn_predicate() {
    let (s, _lock) = shared(MOD);
    let k = hopper(s);
    let rule = types::get(k).expect("hopper 在类型表里").placement.expect("RegisterSpawnPlacementsEvent 登记的规则应成为引擎里这个类型的生成规则");
    let mut g = game(s);
    g.world.grass = true;
    let (bright, dim, stony) = (IVec3::new(2, GROUND_Y + 1, 2), IVec3::new(4, GROUND_Y + 1, 2), IVec3::new(6, GROUND_Y + 1, 2));
    g.world.set_light(dim, [4, 0]);
    g.world.set(stony - IVec3::Y, world::blocks::reg().default_of("stone").expect("有石头"));
    // 前提：三个位置脚下的方块和亮度是场景写的样子
    for (p, below, light) in [(bright, "grass_block", 15), (dim, "grass_block", 4), (stony, "stone", 15)] {
        let c = SpawnCtx::new(k, p, &g.world);
        assert_eq!(world::blocks::reg().block(c.below).name, below, "前提：{p} 脚下是 {below}");
        assert_eq!(c.light, light, "前提：{p} 的亮度是 {light}");
    }
    assert!(rule(&SpawnCtx::new(k, bright, &g.world)), "脚下草方块、亮度 15：谓词应是真");
    assert!(!rule(&SpawnCtx::new(k, dim, &g.world)), "脚下草方块、亮度 4：谓词应是假");
    assert!(!rule(&SpawnCtx::new(k, stony, &g.world)), "脚下石头、亮度 15：谓词应是假");

    // 需求正文：引擎自然生成选位置时调谓词，谓词返回假的位置不生成
    let mut g = game(s);
    g.world.grass = true;
    each_column(|x, z| {
        assert_eq!(block_name(&g, IVec3::new(x, GROUND_Y, z)), "grass_block", "前提：({x}, {z}) 的地表是草方块");
        assert_eq!(View::light(&g.world, IVec3::new(x, GROUND_Y + 1, z)), [15, 0], "前提：({x}, {z}) 落脚格是亮的");
    });
    let n = spawn_groups(s, &mut g);
    assert!(n >= 1, "亮处的草方块上放 {GROUPS} 群应生成得出 hopper，实际 {n} 只");

    let mut g = game(s);
    g.world.grass = true;
    each_column(|x, z| g.world.set_light(IVec3::new(x, GROUND_Y + 1, z), [4, 0]));
    each_column(|x, z| {
        assert_eq!(block_name(&g, IVec3::new(x, GROUND_Y, z)), "grass_block", "前提：({x}, {z}) 的地表是草方块");
        assert_eq!(View::light(&g.world, IVec3::new(x, GROUND_Y + 1, z)), [4, 0], "前提：({x}, {z}) 落脚格亮度是 4");
    });
    let n = spawn_groups(s, &mut g);
    assert_eq!(n, 0, "落脚格亮度都是 4 时一只 hopper 也不应生成，实际 {n} 只");
}

// ---------------- 群系修改器 ----------------

// compat-bridge-mob-spawn / 群系修改器 / 加进名单
#[test]
fn modifier_adds_spawn() {
    let (s, _lock) = shared(MOD);
    let k = hopper(s);
    assert_eq!(count_lines(&s.log, &["forest_hoppers"]), 0, "前提：forest_hoppers.json 读的时候没有出错：{:#?}", s.log);
    let forest = forest_bands();
    assert!(
        !forest.is_empty() && forest.len() < Band::ALL.len(),
        "前提：引擎的气候带里要有在 #{FOREST} 里的、也要有不在的，这个场景才看得出来；现在在里面的是 {forest:?}（各带的标签：{:?}）",
        Band::ALL.map(|b| (b, b.tags()))
    );
    let table = spawns().expect("修改器加了生成项，应有自然生成名单");
    for b in Band::ALL {
        let added: Vec<_> = table.added(b).iter().filter(|x| x.ty.kind == k).collect();
        if forest.contains(&b) {
            assert_eq!(listed(s, b), [5], "{b:?} 在 #{FOREST} 里，名单里应多一项 hopper、权重 5：{:?}", table.list(b));
            assert_eq!(added.len(), 1, "{b:?} 追加的生成项里 hopper 应正好一项：{added:?}");
            assert_eq!(added[0].ty.id.as_str(), HOPPER, "生成项的类型全名");
            assert_eq!((added[0].weight, added[0].min_count, added[0].max_count), (5, 1, 3), "{b:?}：权重 5、数量 1 到 3");
            // 原有的各项还在前面
            let base = builtin_locals(b);
            assert_eq!(&table.list(b)[..base.len()], base, "{b:?} 原有的名单不变");
        } else {
            assert!(listed(s, b).is_empty(), "{b:?} 不在 #{FOREST} 里，名单里不该有 hopper：{:?}", table.list(b));
            assert!(added.is_empty(), "{b:?} 不该追加 hopper：{added:?}");
        }
    }
    assert_eq!(table.herd(k), Some([1, 3]), "hopper 一群 1 到 3 只");
}

// compat-bridge-mob-spawn / 群系修改器 / json 缺字段
#[test]
fn modifier_missing_field() {
    let (s, _lock) = shared(MOD);
    // 日志里有一条错误，带类型名；按文件名认出是缺 spawn 的那一份
    assert_eq!(count_lines(&s.log, &["no_spawn", MODIFIER]), 1, "启动日志里应有一条说 no_spawn.json、带 {MODIFIER} 的错误：{:#?}", s.log);
    // 名单没有变化：每个带里 hopper 最多是 forest_hoppers.json 加的那一项，缺字段的这一份什么都没加
    let forest = forest_bands();
    for b in Band::ALL {
        let want: &[u32] = if forest.contains(&b) { &[5] } else { &[] };
        assert_eq!(listed(s, b), want, "{b:?} 的名单里 hopper 的项应只来自 forest_hoppers.json");
        if let Some(t) = spawns() {
            let base = builtin_locals(b);
            assert_eq!(t.list(b).len(), base.len() + want.len(), "{b:?} 的名单除了原有的和 forest_hoppers.json 加的不该有别的：{:?}", t.list(b));
        }
    }
}
