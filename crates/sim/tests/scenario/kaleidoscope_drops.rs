//! 场景测试：kaleidoscope-drops（openspec 变更 mod-event-bus，specs/kaleidoscope-drops/spec.md）。
//!
//! 照 design.md D11、D13：瞬间熔炼和草帽是框架内的遗留处理器，`build` 总在所有模组之前注册，
//! 所以这里用 `build(&[], ..)`（空模组列表）建事件总线再 `set_hooks`。挖方块走 `Edits::dig` 的真实入口，
//! 掉落从 `lv.events` 里的 `Event::Pop` 收。处理器从 `Actor` 读效果等级（D8）和头盔格（下标 3）。

use glam::{DVec3, IVec3};
use sim::hooks::{Actor, Env, Hooks, build};
use sim::item::{Slot, Stack};
use sim::level::{Event, Level, View};
use sim::place::Edits;
use sim::player::{GameMode, Player};
use sim::vitals::Effect;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use world::blocks::Registry;
use world::{AIR, BlockId, STONE};

// ---------------- 测试世界 ----------------

/// 地面是什么。
#[derive(Clone, Copy, PartialEq)]
enum Ground {
    /// y < 64 是石头。
    Stone,
    /// y < 63 是泥土，y = 63 是草方块。
    Grass,
}

/// 测试世界：地面加上改过的格子，其余空气。
struct Map {
    ground: Ground,
    over: RefCell<HashMap<IVec3, BlockId>>,
}

impl Map {
    fn stone() -> Self {
        Self { ground: Ground::Stone, over: RefCell::default() }
    }
    fn grass() -> Self {
        Self { ground: Ground::Grass, over: RefCell::default() }
    }
    fn put(&self, p: IVec3, b: BlockId) {
        self.over.borrow_mut().insert(p, b);
    }
    fn write(&self, l: Vec<([i32; 3], BlockId)>) {
        self.over.borrow_mut().extend(l.into_iter().map(|(p, b)| (IVec3::from(p), b)));
    }
    fn name(&self, p: IVec3) -> &'static str {
        reg().block(self.block(p)).name
    }
}

impl View for Map {
    fn block(&self, p: IVec3) -> BlockId {
        if let Some(&b) = self.over.borrow().get(&p) {
            return b;
        }
        match self.ground {
            Ground::Stone if p.y < 64 => STONE,
            Ground::Grass if p.y < 63 => id("dirt"),
            Ground::Grass if p.y == 63 => id("grass_block"),
            _ => AIR,
        }
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        // 地面上面一格，改过的格子更高就取它上面一格。测试里只挖地面以上的方块。
        let over = self.over.borrow();
        let top = over.iter().filter(|(p, b)| p.x == x && p.z == z && **b != AIR).map(|(p, _)| p.y + 1).max();
        top.map_or(64, |t| t.max(64))
    }
}

/// 取注册表。同一个程序里别的测试要装测试模组，所以这里也先装好再取；事件总线照旧是空模组列表建的。
fn reg() -> &'static Registry {
    modtest::install_test_mods();
    world::blocks::reg()
}

fn id(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn state(full: &str) -> BlockId {
    reg().parse(full).unwrap_or_else(|| panic!("没有方块状态 {full}"))
}

fn stack(name: &str, n: u8) -> Stack {
    modtest::install_test_mods();
    Stack::named(name, n).unwrap_or_else(|| panic!("没有物品 {name}"))
}

/// 只有框架内遗留处理器（瞬间熔炼、草帽）的事件总线。
fn legacy_hooks() -> Arc<Hooks> {
    modtest::install_test_mods();
    Arc::new(build(&[], &Env::default()).expect("空模组列表应通过启动检查"))
}

fn level(seed: u64, hooks: &Arc<Hooks>) -> Level {
    let mut lv = Level::new(seed);
    lv.set_hooks(hooks.clone());
    lv
}

/// 玩家挖掉一格（走 `Edits::dig`），改动写回世界。
fn dig(map: &Map, lv: &mut Level, p: IVec3, who: &Actor) -> bool {
    let mut e = Edits::new(map, lv);
    let r = e.dig(p, who);
    e.flush();
    let l = e.finish();
    drop(e);
    map.write(l);
    r
}

/// 方块掉出来的东西：名字 → 总个数。
fn pops(events: &[Event]) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    for e in events {
        if let Event::Pop { stack, .. } = e {
            *m.entry(stack.name()).or_insert(0) += stack.count as u32;
        }
    }
    m
}

fn survival() -> Player {
    Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Survival)
}

fn creative() -> Player {
    Player::new(DVec3::new(0.5, 65.0, 0.5), GameMode::Creative)
}

/// 带瞬间熔炼（等级 amp，从 0 数）的生存模式玩家。
fn smelter(amp: u8) -> Player {
    let mut p = survival();
    p.affect(Effect::InstantSmelting, 6000, amp);
    p
}

fn n(m: &BTreeMap<&'static str, u32>, k: &str) -> u32 {
    m.get(k).copied().unwrap_or(0)
}

/// 在石头世界里挖掉一格 `block`，返回掉出来的东西。
fn dig_one(lv: &mut Level, map: &Map, p: IVec3, block: &str, who: &Actor) -> BTreeMap<&'static str, u32> {
    map.put(p, id(block));
    lv.events.clear();
    assert!(dig(map, lv, p, who), "{block} 应被挖掉");
    assert_eq!(map.name(p), "air", "{block} 挖掉后那一格应是空气");
    pops(&lv.events)
}

// ---------------- 瞬间熔炼 ----------------

// kaleidoscope-drops / 瞬间熔炼 / 铁矿变铁锭
#[test]
fn smelt_iron_ore_to_ingot() {
    let h = legacy_hooks();
    let mut lv = level(1, &h);
    let map = Map::stone();
    let pl = smelter(0);
    let who = Actor::new(&pl, Some(stack("stone_pickaxe", 1)));
    let got = dig_one(&mut lv, &map, IVec3::new(0, 64, 0), "iron_ore", &who);
    assert_eq!(n(&got, "iron_ingot"), 1, "应掉出 1 个铁锭：{got:?}");
    assert_eq!(n(&got, "raw_iron"), 0, "不应有粗铁：{got:?}");
}

// kaleidoscope-drops / 瞬间熔炼 / 只换前 a+1 个
#[test]
fn smelt_only_first_a_plus_1() {
    let h = legacy_hooks();
    let mut lv = level(1, &h);
    let map = Map::stone();
    let pl = smelter(0);
    let who = Actor::new(&pl, Some(stack("stone_pickaxe", 1)));
    // 铜矿石本来掉 2～5 个粗铜，k 用"铜锭数 + 粗铜数"推出；挖几块覆盖不同的 k。
    for x in 0..40 {
        let got = dig_one(&mut lv, &map, IVec3::new(x, 64, 0), "copper_ore", &who);
        let k = n(&got, "copper_ingot") + n(&got, "raw_copper");
        assert!(k >= 2, "第 {x} 块：铜矿石本来应掉至少 2 个粗铜：{got:?}");
        assert_eq!(n(&got, "copper_ingot"), 1, "第 {x} 块（k={k}）应掉出 1 个铜锭：{got:?}");
        assert_eq!(n(&got, "raw_copper"), k - 1, "第 {x} 块（k={k}）应掉出 k-1 个粗铜：{got:?}");
    }
}

// kaleidoscope-drops / 瞬间熔炼 / 等级越高换得越多
#[test]
fn smelt_higher_level_more() {
    let h = legacy_hooks();
    let mut lv = level(1, &h);
    let map = Map::stone();
    let pl = smelter(2);
    let who = Actor::new(&pl, Some(stack("stone_pickaxe", 1)));
    let mut seen = 0;
    for x in 0..60 {
        let got = dig_one(&mut lv, &map, IVec3::new(x, 64, 0), "copper_ore", &who);
        let k = n(&got, "copper_ingot") + n(&got, "raw_copper");
        if k < 3 {
            continue;
        }
        seen += 1;
        assert_eq!(n(&got, "copper_ingot"), 3, "第 {x} 块（k={k}）应掉出 3 个铜锭：{got:?}");
        assert_eq!(n(&got, "raw_copper"), k - 3, "第 {x} 块（k={k}）应掉出 k-3 个粗铜：{got:?}");
    }
    assert!(seen > 0, "60 块铜矿石里应遇到过 k ≥ 3 的情况");
}

// kaleidoscope-drops / 瞬间熔炼 / 不是矿不换
#[test]
fn smelt_not_ore_unchanged() {
    let h = legacy_hooks();
    let mut lv = level(1, &h);
    let map = Map::stone();
    let pl = smelter(0);
    let who = Actor::new(&pl, None);
    let got = dig_one(&mut lv, &map, IVec3::new(0, 64, 0), "sand", &who);
    assert_eq!(n(&got, "sand"), 1, "应掉出 1 个沙子：{got:?}");
    assert_eq!(n(&got, "glass"), 0, "不应是玻璃：{got:?}");
}

// kaleidoscope-drops / 瞬间熔炼 / 没有效果不换
#[test]
fn smelt_no_effect_unchanged() {
    let h = legacy_hooks();
    let mut lv = level(1, &h);
    let map = Map::stone();
    let pl = survival();
    let who = Actor::new(&pl, Some(stack("stone_pickaxe", 1)));
    let got = dig_one(&mut lv, &map, IVec3::new(0, 64, 0), "iron_ore", &who);
    assert_eq!(n(&got, "raw_iron"), 1, "应掉出 1 个粗铁：{got:?}");
    assert_eq!(n(&got, "iron_ingot"), 0, "不应有铁锭：{got:?}");
}

// ---------------- 草帽割草 ----------------

/// 草帽多掉的三样。矮草、高草原版都不掉这三样，所以掉出来的就是多掉的。
const CROPS: [&str; 3] = ["canola_seeds", "sweet_potato", "grilling_onion"];

/// 头盔格戴着 `hat`（None 是没戴）的玩家。
fn wearing<'a>(pl: &'a Player, hat: Option<&str>) -> Actor<'a> {
    let mut a = Actor::new(pl, None);
    let head: Slot = hat.map(|h| stack(h, 1));
    a.armor[3] = head;
    a
}

/// 在草地世界（草方块上面）按顺序挖掉 `count` 丛草，返回每一丛掉出来的东西。
/// `tall` 为真时挖的是高草（下半 y=64、上半 y=65，挖下半）。
fn dig_grass(lv: &mut Level, who: &Actor, count: i32, tall: bool) -> Vec<BTreeMap<&'static str, u32>> {
    let map = Map::grass();
    let mut out = Vec::new();
    for i in 0..count {
        let p = IVec3::new(i % 40, 64, i / 40);
        if tall {
            map.put(p, state("tall_grass[half=lower]"));
            map.put(p + IVec3::Y, state("tall_grass[half=upper]"));
        } else {
            map.put(p, id("short_grass"));
        }
        lv.events.clear();
        assert!(dig(&map, lv, p, who), "第 {i} 丛草应被挖掉");
        assert_eq!(map.name(p), "air", "第 {i} 丛草挖掉后那一格应是空气");
        out.push(pops(&lv.events));
    }
    out
}

/// 三样作物各自多掉了几次（每丛里这样东西的个数加起来）。
fn extra(drops: &[BTreeMap<&'static str, u32>]) -> [u32; 3] {
    CROPS.map(|c| drops.iter().map(|m| n(m, c)).sum())
}

// kaleidoscope-drops / 草帽割草 / 戴草帽挖很多次
#[test]
fn hat_many_digs() {
    // 规格里草帽是 straw_hat 或 straw_hat_flower，两种各挖 800 丛。
    for hat in ["straw_hat", "straw_hat_flower"] {
        let h = legacy_hooks();
        let mut lv = level(12345, &h);
        let pl = survival();
        let who = wearing(&pl, Some(hat));
        let drops = dig_grass(&mut lv, &who, 800, false);
        for (i, m) in drops.iter().enumerate() {
            for c in CROPS {
                assert!(n(m, c) <= 1, "{hat} 第 {i} 丛：{c} 每丛最多多掉 1 个：{m:?}");
            }
        }
        let e = extra(&drops);
        for (c, k) in CROPS.iter().zip(e) {
            assert!((50..=150).contains(&k), "{hat}：{c} 多掉了 {k} 次，应在 50 到 150 之间（全部 {e:?}）");
        }
    }
}

/// 种子 7 的世界里，戴草帽的玩家按顺序挖 100 丛矮草。
fn dig_100_seed_7() -> Vec<BTreeMap<&'static str, u32>> {
    let h = legacy_hooks();
    let mut lv = level(7, &h);
    let pl = survival();
    let who = wearing(&pl, Some("straw_hat"));
    dig_grass(&mut lv, &who, 100, false)
}

// kaleidoscope-drops / 草帽割草 / 同种子结果一样
#[test]
fn hat_same_seed_same_result() {
    let a = dig_100_seed_7();
    let b = dig_100_seed_7();
    assert_eq!(a, b, "两边每一丛掉出来的东西应完全一样");
    // 排除"根本没多掉"而碰巧一样
    assert!(extra(&a).iter().sum::<u32>() > 0, "100 丛里应多掉过东西");
}

// kaleidoscope-drops / 草帽割草 / 没戴草帽
#[test]
fn hat_not_worn() {
    let h = legacy_hooks();
    let mut lv = level(12345, &h);
    let pl = survival();
    let who = wearing(&pl, None);
    let drops = dig_grass(&mut lv, &who, 800, false);
    assert_eq!(extra(&drops), [0, 0, 0], "油菜籽、红薯、洋葱一个也不应多掉");
}

// kaleidoscope-drops / 草帽割草 / 创造模式
#[test]
fn hat_creative() {
    let h = legacy_hooks();
    let mut lv = level(12345, &h);
    let pl = creative();
    let who = wearing(&pl, Some("straw_hat"));
    let drops = dig_grass(&mut lv, &who, 800, false);
    assert_eq!(extra(&drops), [0, 0, 0], "油菜籽、红薯、洋葱一个也不应多掉");
}

// kaleidoscope-drops / 草帽割草 / 不是矮草
#[test]
fn hat_tall_grass() {
    let h = legacy_hooks();
    let mut lv = level(12345, &h);
    let pl = survival();
    let who = wearing(&pl, Some("straw_hat"));
    let drops = dig_grass(&mut lv, &who, 800, true);
    assert_eq!(extra(&drops), [0, 0, 0], "油菜籽、红薯、洋葱一个也不应多掉");
}
