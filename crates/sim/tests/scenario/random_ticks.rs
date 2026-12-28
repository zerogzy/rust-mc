//! 等价测试：随机刻先看一位（`View::growing_cells`）、不会变的格子直接跳过，和一格一格问（`View::block`）结果完全一样。
//!
//! - `cell_bits_and_cell_by_cell_agree`：同一个世界、同一个种子，一边给每格一位的那份、一边不给，每刻的改动连先后都一样
//! - `cells_changed_in_this_tick_are_seen`：同一刻里改过的格子又被挑到，看到的是改过的样子：原来不会变、现在会变的，
//!   和原来会变、现在不会变的都有（期望值由测试自己算）
//!
//! 两条都数了查方块的次数，证明真的跳过了。世界是测试自己堆的真的 [`Column`]，高度照原版（−64 到 319），不读本机文件。

use glam::IVec3;
use sim::gamerules::Rule;
use sim::level::{Level, View, roll};
use sim::place::Edits;
use sim::sweep::column_dice;
use std::collections::{BTreeSet, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use world::blocks::flag;
use world::growing::Growing;
use world::{AIR, BlockId, Column, DIRT, GRASS, LevelHeight, SAND, STONE, reg};

pub(super) type Change = ([i32; 3], BlockId);

pub(super) fn id(name: &str) -> BlockId {
    modtest::install_test_mods();
    world::id_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

pub(super) fn height() -> LevelHeight {
    LevelHeight::new(-64, 384).unwrap()
}

/// 数字属性；没有这个属性是 None。
pub(super) fn number(id: BlockId, prop: &str) -> Option<i32> {
    reg().get(id, prop)?.parse().ok()
}

// ---------------- 测试世界 ----------------

fn ticks(id: BlockId) -> bool {
    reg().state(id).flag(flag::RANDOM_TICK)
}

/// 按列存的世界。
#[derive(Clone)]
pub(super) struct Land {
    pub(super) columns: HashMap<(i32, i32), Column>,
    /// 每一列哪些格子会随机变化，给快的那一边。
    pub(super) cells: HashMap<(i32, i32), Growing>,
    /// 每一列哪些区段里有，测试自己逐格看出来的，给慢的那一边。
    masks: HashMap<(i32, i32), u128>,
}

impl Land {
    pub(super) fn new(columns: HashMap<(i32, i32), Column>) -> Land {
        let keys: Vec<(i32, i32)> = columns.keys().copied().collect();
        let mut land = Land { columns, cells: HashMap::new(), masks: HashMap::new() };
        keys.into_iter().for_each(|k| land.look(k));
        land
    }

    /// 这一列变了，重新看哪些格子会变。
    fn look(&mut self, key: (i32, i32)) {
        let c = &self.columns[&key];
        let mask = c.sections.iter().enumerate().fold(0u128, |m, (i, s)| m | (s.as_ref().is_some_and(|s| s.iter().any(|&b| ticks(b))) as u128) << i);
        let cells = Growing::of(c);
        assert_eq!(cells.mask, mask, "列 {key:?} 哪些区段里有会随机变化的方块");
        self.cells.insert(key, cells);
        self.masks.insert(key, mask);
    }

    pub(super) fn get(&self, p: IVec3) -> BlockId {
        self.columns.get(&(p.x >> 4, p.z >> 4)).map_or(AIR, |c| c.get((p.x & 15) as usize, p.y, (p.z & 15) as usize))
    }

    pub(super) fn apply(&mut self, list: &[Change]) {
        let mut changed = BTreeSet::new();
        for &([x, y, z], id) in list {
            let key = (x >> 4, z >> 4);
            if let Some(c) = self.columns.get_mut(&key) {
                c.set((x & 15) as usize, y, (z & 15) as usize, id);
                changed.insert(key);
            }
        }
        changed.into_iter().for_each(|k| self.look(k));
    }

    /// 全部格子里符合条件的有几个。
    pub(super) fn count(&self, f: impl Fn(i32, BlockId) -> bool) -> usize {
        let ys = || height().ys().flat_map(|y| (0..256usize).map(move |i| (i & 15, y, i >> 4)));
        self.columns.values().map(|c| ys().filter(|&(x, y, z)| f(y, c.get(x, y, z))).count()).sum()
    }

    /// 这一层有几格是 `name`。
    fn named_at(&self, y: i32, name: &str) -> usize {
        self.count(|h, id| h == y && reg().block(id).name == name)
    }
}

/// 被问了几次。
#[derive(Default)]
struct Asked {
    /// 给出过几次每格一位的那份。
    given: AtomicUsize,
    /// 查过几次方块。
    blocks: AtomicUsize,
}

/// 看世界的两种办法：`bits` 给每格一位的那份，否则只能一格一格问。
struct Seen<'a> {
    land: &'a Land,
    bits: bool,
    asked: &'a Asked,
}

impl View for Seen<'_> {
    fn block(&self, p: IVec3) -> BlockId {
        self.asked.blocks.fetch_add(1, Relaxed);
        self.land.get(p)
    }
    /// 到处都亮：草能蔓延、庄稼能长、冰雪能化。
    fn light(&self, _p: IVec3) -> [u8; 2] {
        [15, 14]
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        self.land.columns.contains_key(&(cx, cz))
    }
    fn height(&self) -> LevelHeight {
        height()
    }
    /// 没加载的列也说有：要靠 `loaded` 跳过。
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        self.land.masks.get(&(cx, cz)).copied().unwrap_or(1)
    }
    fn growing_cells(&self, cx: i32, cz: i32) -> Option<&Growing> {
        let c = self.land.cells.get(&(cx, cz)).filter(|_| self.bits)?;
        self.asked.given.fetch_add(1, Relaxed);
        Some(c)
    }
}

/// 只走一次随机刻：原点周围 1 个区块。返回要写回世界的改动，按先后。
fn tick(land: &Land, bits: bool, lv: &mut Level, asked: &Asked) -> Vec<Change> {
    let view = Seen { land, bits, asked };
    let mut e = Edits::new(&view, lv);
    e.random_ticks(&[IVec3::new(0, 64, 0)], 1);
    e.finish()
}

pub(super) fn level(seed: u64, speed: i32) -> Level {
    let mut lv = Level::new(seed);
    assert!(lv.game_rules.set(Rule::RANDOM_TICK_SPEED, speed));
    lv
}

/// 四列（x、z 各 −16..16），从最低一段到最高一段放着各种会随机变化的方块，中间隔着没有的段。
pub(super) fn varied() -> Land {
    let [leaves, wet, wheat, snow, ice, cactus, lava, planks] =
        ["oak_leaves[distance=7,persistent=false]", "farmland[moisture=7]", "wheat", "snow", "ice", "cactus", "lava", "oak_planks"].map(id);
    let mut columns = HashMap::new();
    for (cx, cz) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
        let mut c = Column::with_height(height());
        for i in 0..256usize {
            let (lx, lz) = (i & 15, i >> 4);
            let (x, z) = (cx * 16 + lx as i32, cz * 16 + lz as i32);
            let grassy = if (x + z) & 3 == 0 { GRASS } else { DIRT };
            // 最低一段：泥土上零星有草
            (-64..-59).for_each(|y| c.set(lx, y, lz, DIRT));
            c.set(lx, -59, lz, grassy);
            // y 小于 0：要掉的树叶
            c.set(lx, -8, lz, leaves);
            // 草长在一段的最上面一层，头顶那格在另一段；有坑，草往下蔓延
            (12..15).for_each(|y| c.set(lx, y, lz, DIRT));
            if x & 7 != 0 {
                c.set(lx, 15, lz, grassy);
            }
            // 没有水的耕地，一半种着小麦
            c.set(lx, 39, lz, DIRT);
            c.set(lx, 40, lz, wet);
            if (x + z) & 1 == 0 {
                c.set(lx, 41, lz, wheat);
            }
            // 雪、冰
            c.set(lx, 64, lz, STONE);
            c.set(lx, 65, lz, snow);
            c.set(lx, 70, lz, ice);
            // 仙人掌
            c.set(lx, 83, lz, SAND);
            if x & 3 == 1 && z & 3 == 1 {
                c.set(lx, 84, lz, cactus);
            }
            // 岩浆上方隔两格有木板：会着火
            c.set(lx, 99, lz, STONE);
            c.set(lx, 100, lz, lava);
            if (x + z) & 1 == 0 {
                c.set(lx, 103, lz, planks);
            }
            // 世界最高一层
            c.set(lx, 318, lz, DIRT);
            c.set(lx, 319, lz, grassy);
        }
        columns.insert((cx, cz), c);
    }
    let h = height();
    let land = Land::new(columns);
    let mask = [-64, -16, 0, 32, 64, 80, 96, 304].iter().fold(0, |m, &y| m | h.mask(y, y));
    assert!(land.masks.values().all(|&m| m == mask), "前提：这几段里有会随机变化的方块，别的段没有");
    land
}

// ---------------- 两种办法逐刻比 ----------------

/// 两边各跑 `times` 刻，逐刻比。返回开始和最后的世界、耕地一刻里干了两级以上的有几次。
fn compare(seed: u64, speed: i32, times: usize) -> (Land, Land, usize) {
    let start = varied();
    let (mut a, mut b) = (start.clone(), start.clone());
    let (mut la, mut lb) = (level(seed, speed), level(seed, speed));
    let (fast, slow) = (Asked::default(), Asked::default());
    let mut twice = 0;
    for t in 0..times {
        let what = format!("种子 {seed}、每段 {speed} 格、第 {t} 刻");
        let bits = tick(&a, true, &mut la, &fast);
        let cells = tick(&b, false, &mut lb, &slow);
        if let Some(i) = (0..bits.len().max(cells.len())).find(|&i| bits.get(i) != cells.get(i)) {
            panic!("{what}：第 {i} 处改动不一样，先看一位 {:?}，一格一格问 {:?}（一共 {}、{} 处）", bits.get(i), cells.get(i), bits.len(), cells.len());
        }
        // 掉出来的东西、声音；随机数也要用掉一样多
        assert!(format!("{:?}", la.events) == format!("{:?}", lb.events), "{what}：两边出的事件不一样");
        assert_eq!(la.random(), lb.random(), "{what}：两边用掉的随机数不一样多");
        la.events.clear();
        lb.events.clear();

        // 耕地每挑到一次最多干一级：一刻里干了两级以上，就是这一刻改过以后又挑到了
        let dried = |&&(p, id): &&Change| {
            let was = number(a.get(IVec3::from(p)), "moisture");
            matches!((was, number(id, "moisture")), (Some(m), Some(n)) if m - n >= 2)
        };
        twice += bits.iter().filter(dried).count();
        a.apply(&bits);
        b.apply(&cells);
    }
    assert_eq!(fast.given.load(Relaxed), times * a.columns.len(), "每刻每个加载了的列只拿一次每格一位的那份");
    assert_eq!(slow.given.load(Relaxed), 0);
    // 别的都一样，只有跳过的那些不用查方块
    let (few, many) = (fast.blocks.load(Relaxed), slow.blocks.load(Relaxed));
    assert!(few < many, "种子 {seed}：先看一位的查了 {few} 次方块，一格一格问的查了 {many} 次，没有跳过");
    for (key, c) in &a.columns {
        for y in height().ys() {
            for i in 0..256usize {
                let (x, z) = (i & 15, i >> 4);
                assert_eq!(c.get(x, y, z), b.columns[key].get(x, y, z), "种子 {seed}：最后的世界，列 {key:?} 的 ({x}, {y}, {z})");
            }
        }
    }
    (start, a, twice)
}

#[test]
fn cell_bits_and_cell_by_cell_agree() {
    // 平常的速度：一刻里基本不会挑到同一格
    let (before, after, _) = compare(1, 3, 300);
    assert!(after.named_at(-59, "grass_block") > before.named_at(-59, "grass_block"), "前提：草真的长开了");

    // 每段每刻挑很多格：刚改过的又被挑到
    for (seed, speed, times) in [(2, 512, 40), (3, 8192, 3)] {
        let (before, after, twice) = compare(seed, speed, times);
        let what = format!("前提（种子 {seed}）");
        assert!(twice > 0, "{what}：同一刻里改过的耕地又被挑到");
        for y in [-59, 14, 319] {
            assert!(after.named_at(y, "grass_block") > before.named_at(y, "grass_block"), "{what}：y = {y} 的草长开了");
        }
        for (y, name) in [(-8, "oak_leaves"), (65, "snow"), (70, "ice")] {
            assert!(after.named_at(y, name) < before.named_at(y, name), "{what}：y = {y} 的 {name} 少了");
        }
        for (y, name) in [(41, "wheat"), (84, "cactus")] {
            let grown = after.count(|h, id| h == y && reg().block(id).name == name && number(id, "age") > Some(0));
            assert!(grown > 0, "{what}：{name} 长了");
        }
        assert!(after.count(|_, id| reg().block(id).name == "fire") > 0, "{what}：岩浆点着了火");
    }
}

// ---------------- 同一刻改过的格子 ----------------

/// 一片甘蔗：每挑到一次，顶上那节加一岁，满 15 岁往上长一节，最多三节。同一段里高一些的地方有一层冰，挑到就化成水，
/// 水不会再变。全程不用随机数，挑哪些格子由种子定，所以每一处改动、每一次跳过测试都能自己算出来。
#[test]
fn cells_changed_in_this_tick_are_seen() {
    const SEED: u64 = 11;
    // 平均每格挑到 12 次：有的不止 16 次，长出来的那一节（这一刻开始时是空气）也会被挑到
    const SPEED: i32 = 4096 * 12;
    const BASE: i32 = -32;
    const ICE: i32 = BASE + 8;
    let (cane, water, ice) = (id("sugar_cane"), id("water"), id("ice"));
    let aged: Vec<BlockId> = (0..16).map(|n| id(&format!("sugar_cane[age={n}]"))).collect();
    assert_eq!(aged[0], cane, "前提：默认是 0 岁");
    assert!(aged.iter().all(|&b| ticks(b)) && ticks(ice) && !ticks(water), "前提：甘蔗、冰会随机变化，水不会");

    let mut c = Column::with_height(height());
    // 每格 → 几岁
    let mut model: HashMap<[i32; 3], usize> = HashMap::new();
    for i in 0..256usize {
        let (x, z) = (i & 15, i >> 4);
        // 沙子旁边都有水，甘蔗站得住
        c.set(x, BASE, z, if x % 3 == 0 { water } else { SAND });
        if x % 3 != 0 {
            c.set(x, BASE + 1, z, cane);
            model.insert([x as i32, BASE + 1, z as i32], 0);
        }
        c.set(x, ICE, z, ice);
    }
    let planted = model.clone();
    let land = Land::new(HashMap::from([((0, 0), c)]));
    assert_eq!(land.masks[&(0, 0)], height().mask(BASE, BASE), "前提：只有这一段要挑");

    // 照同样的随机数自己走一遍
    let mut after = Level::new(SEED);
    let mut dice = column_dice(after.sweep_base(), (0, 0));
    let mut order: Vec<[i32; 3]> = Vec::new();
    let (mut again, mut fresh, mut stopped, mut skipped) = (0, 0, 0, 0);
    for _ in 0..SPEED {
        let r = roll(&mut dice);
        let p = [(r & 15) as i32, BASE + (r >> 4 & 15) as i32, (r >> 8 & 15) as i32];
        if p[1] == ICE {
            // 第一次化成水，以后再挑到什么也不做
            if order.contains(&p) { stopped += 1 } else { order.push(p) }
            continue;
        }
        let Some(&age) = model.get(&p) else {
            // 这一刻开始时不会变、到现在也没改过
            skipped += 1;
            continue;
        };
        again += order.contains(&p) as usize;
        fresh += !planted.contains_key(&p) as usize;
        let up = [p[0], p[1] + 1, p[2]];
        // 底下一节在 BASE + 1，第三节不再长
        if model.contains_key(&up) || p[1] >= BASE + 3 {
            continue;
        }
        if age == 15 {
            model.insert(up, 0);
            order.push(up);
        }
        model.insert(p, (age + 1) % 16);
        if !order.contains(&p) {
            order.push(p);
        }
    }
    assert!(again > 1000 && fresh > 0, "前提：改过的甘蔗又被挑到 {again} 次，这一刻才长出来的被挑到 {fresh} 次");
    assert!(stopped > 1000, "前提：这一刻里化成水的又被挑到 {stopped} 次");
    let want: Vec<Change> = order.iter().map(|p| (*p, if p[1] == ICE { water } else { aged[model[p]] })).collect();
    let next = after.random();

    let blocks = [true, false].map(|bits| {
        let mut lv = level(SEED, SPEED);
        let asked = Asked::default();
        let got = tick(&land, bits, &mut lv, &asked);
        assert_eq!(asked.given.load(Relaxed), bits as usize);
        assert_eq!(got, want, "先看一位 = {bits}");
        assert_eq!(lv.random(), next, "先看一位 = {bits}：用掉的随机数");
        asked.blocks.load(Relaxed)
    });
    // 该跳过的一格不落地跳过了：两边只差这些格子各查一次方块
    assert_eq!(blocks[1] - blocks[0], skipped, "先看一位的查了 {} 次方块，一格一格问的查了 {} 次", blocks[0], blocks[1]);
}

// ---------------- 随机刻之前就改过的列 ----------------

// crowd-tick / 随机刻的先后不变：计划刻和随机刻是同一批改动，计划刻刚放下的，随机刻要看得到。
// 列里原来只有一格会变，照原来的样子看几乎每次都挑不中。
#[test]
fn columns_edited_before_the_pass_are_looked_at() {
    let (ice, water) = (id("ice"), id("water"));
    let mut c = Column::with_height(height());
    c.set(0, 0, 0, ice);
    let land = Land::new(HashMap::from([((0, 0), c)]));
    assert_eq!(land.masks[&(0, 0)], height().mask(0, 0), "前提：只有这一段要挑");
    let run = |bits: bool| {
        let (mut lv, asked) = (level(5, 3), Asked::default());
        let view = Seen { land: &land, bits, asked: &asked };
        let mut e = Edits::new(&view, &mut lv);
        // 整段都换成冰
        (0..4096).for_each(|i| e.put(IVec3::new(i & 15, i >> 8, i >> 4 & 15), ice));
        e.random_ticks(&[IVec3::new(0, 64, 0)], 0);
        let list = e.finish();
        (list, lv.random())
    };
    let (fast, slow) = (run(true), run(false));
    let melted = slow.0.iter().filter(|c| c.1 == water).count();
    assert!((1..=3).contains(&melted), "前提：挑到的 3 格冰化了，化了 {melted} 格");
    assert!(fast == slow, "先看一位的没看到这一批里改过的格子");
}

// ---------------- 几个人一起 ----------------

// crowd-tick / 随机刻的先后不变 / 几个人的范围叠着：期望值照定义自己走一遍，不经过 `columns`
#[test]
fn several_players_follow_the_definition() {
    const SEED: u64 = 7;
    const RADIUS: i32 = 2;
    let (ice, water) = (id("ice"), id("water"));
    let centers = [(0, 0), (2, -1), (40, -30)];
    // 先走第一个人的方块范围，再走第二个里没走过的
    let mut order: Vec<(i32, i32)> = Vec::new();
    for (cx, cz) in centers {
        for dz in -RADIUS..=RADIUS {
            for dx in -RADIUS..=RADIUS {
                if !order.contains(&(cx + dx, cz + dz)) {
                    order.push((cx + dx, cz + dz));
                }
            }
        }
    }
    assert_eq!(order.len(), 25 + 13 + 25, "前提：前两个人叠着 12 列，第三个在远处");
    // 每列两段，各有一层冰：一段挑 3 格，多半一格也挑不中
    let layers = [-24, 70];
    let columns = order.iter().map(|&k| {
        let mut c = Column::with_height(height());
        layers.iter().for_each(|&y| (0..256usize).for_each(|i| c.set(i & 15, y, i >> 4, ice)));
        (k, c)
    });
    let land = Land::new(columns.collect());

    let mut after = Level::new(SEED);
    let base = after.sweep_base();
    let (mut want, mut quiet): (Vec<Change>, usize) = (Vec::new(), 0);
    for &(x, z) in &order {
        let was = want.len();
        let mut dice = column_dice(base, (x, z));
        for y in layers {
            for _ in 0..3 {
                let r = roll(&mut dice) as i32;
                let p = [x * 16 + (r & 15), (y & !15) + (r >> 4 & 15), z * 16 + (r >> 8 & 15)];
                if p[1] == y && !want.iter().any(|w| w.0 == p) {
                    want.push((p, water));
                }
            }
        }
        quiet += (want.len() == was) as usize;
    }
    assert!(want.len() > 5 && quiet > 20, "前提：化了 {} 格，{quiet} 列一格也没挑中", want.len());
    let next = after.random();

    let at: Vec<IVec3> = centers.iter().map(|&(x, z)| IVec3::new(x * 16 + 5, 64, z * 16 + 9)).collect();
    for bits in [true, false] {
        let (mut lv, asked) = (level(SEED, 3), Asked::default());
        let view = Seen { land: &land, bits, asked: &asked };
        let mut e = Edits::new(&view, &mut lv);
        e.random_ticks(&at, RADIUS);
        assert_eq!(e.finish(), want, "先看一位 = {bits}");
        assert_eq!(lv.random(), next, "先看一位 = {bits}：用掉的随机数");
    }
}
