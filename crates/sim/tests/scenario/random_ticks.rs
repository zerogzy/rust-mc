//! 等价测试：随机刻拿着整列挑格子（`View::column`），和一格一格问（`View::block`）结果完全一样。
//!
//! - `whole_column_and_cell_by_cell_agree`：同一个世界、同一个种子，一边给整列、一边不给，每刻的改动连先后都一样
//! - `cells_changed_in_this_tick_are_seen`：同一刻里改过的格子又被挑到，看到的是改过的样子（期望值由测试自己算）
//!
//! 世界是测试自己堆的真的 [`Column`]，高度照原版（−64 到 319），不读本机文件。

use glam::IVec3;
use sim::gamerules::Rule;
use sim::level::{Level, View};
use sim::place::Edits;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;
use world::{AIR, BlockId, Column, DIRT, GRASS, LevelHeight, SAND, STONE, reg};

type Change = ([i32; 3], BlockId);

fn id(name: &str) -> BlockId {
    modtest::install_test_mods();
    world::id_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn height() -> LevelHeight {
    LevelHeight::new(-64, 384).unwrap()
}

/// 数字属性；没有这个属性是 None。
fn number(id: BlockId, prop: &str) -> Option<i32> {
    reg().get(id, prop)?.parse().ok()
}

// ---------------- 测试世界 ----------------

/// 按列存的世界，`mask` 是每一列要挑格子的区段。
#[derive(Clone)]
struct Land {
    columns: HashMap<(i32, i32), Arc<Column>>,
    mask: u128,
}

impl Land {
    fn get(&self, p: IVec3) -> BlockId {
        self.columns.get(&(p.x >> 4, p.z >> 4)).map_or(AIR, |c| c.get((p.x & 15) as usize, p.y, (p.z & 15) as usize))
    }

    fn apply(&mut self, list: &[Change]) {
        for &([x, y, z], id) in list {
            if let Some(c) = self.columns.get_mut(&(x >> 4, z >> 4)) {
                Arc::make_mut(c).set((x & 15) as usize, y, (z & 15) as usize, id);
            }
        }
    }

    /// 全部格子里符合条件的有几个。
    fn count(&self, f: impl Fn(i32, BlockId) -> bool) -> usize {
        let ys = || height().ys().flat_map(|y| (0..256usize).map(move |i| (i & 15, y, i >> 4)));
        self.columns.values().map(|c| ys().filter(|&(x, y, z)| f(y, c.get(x, y, z))).count()).sum()
    }

    /// 这一层有几格是 `name`。
    fn named_at(&self, y: i32, name: &str) -> usize {
        self.count(|h, id| h == y && reg().block(id).name == name)
    }
}

/// 看世界的两种办法：`whole` 给整列，否则只能一格一格问。
struct Seen<'a> {
    land: &'a Land,
    whole: bool,
    /// 给出过几次整列。
    given: &'a Cell<usize>,
}

impl View for Seen<'_> {
    fn block(&self, p: IVec3) -> BlockId {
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
    fn growing(&self, _cx: i32, _cz: i32) -> u128 {
        self.land.mask
    }
    fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        if !self.whole {
            return None;
        }
        let c = self.land.columns.get(&(cx, cz)).cloned();
        self.given.set(self.given.get() + c.is_some() as usize);
        c
    }
}

/// 只走一次随机刻：原点周围 1 个区块。返回要写回世界的改动，按先后。
fn tick(land: &Land, whole: bool, lv: &mut Level, given: &Cell<usize>) -> Vec<Change> {
    let view = Seen { land, whole, given };
    let mut e = Edits::new(&view, lv);
    e.random_ticks(&[IVec3::new(0, 64, 0)], 1);
    e.finish()
}

fn level(seed: u64, speed: i32) -> Level {
    let mut lv = Level::new(seed);
    assert!(lv.game_rules.set(Rule::RANDOM_TICK_SPEED, speed));
    lv
}

/// 全是空气（列里是 None）、照样要挑的区段：y 160..176。
const EMPTY: i32 = 160;

/// 四列（x、z 各 −16..16），从最低一段到最高一段放着各种会随机变化的方块。
fn varied() -> Land {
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
        columns.insert((cx, cz), Arc::new(c));
    }
    let h = height();
    let mask = [-64, -16, 0, 32, 64, 80, 96, EMPTY, 304].iter().fold(0, |m, &y| m | h.mask(y, y));
    let c = &columns[&(0, 0)];
    assert!(c.sections[h.index(EMPTY >> 4).unwrap()].is_none(), "前提：有一段是全空的，照样要挑");
    Land { columns, mask }
}

// ---------------- 两种办法逐刻比 ----------------

/// 两边各跑 `ticks` 刻，逐刻比。返回开始和最后的世界、耕地一刻里干了两级以上的有几次。
fn compare(seed: u64, speed: i32, ticks: usize) -> (Land, Land, usize) {
    let start = varied();
    let (mut a, mut b) = (start.clone(), start.clone());
    let (mut la, mut lb) = (level(seed, speed), level(seed, speed));
    let (given, none) = (Cell::new(0), Cell::new(0));
    let mut twice = 0;
    for t in 0..ticks {
        let what = format!("种子 {seed}、每段 {speed} 格、第 {t} 刻");
        let whole = tick(&a, true, &mut la, &given);
        let cells = tick(&b, false, &mut lb, &none);
        if let Some(i) = (0..whole.len().max(cells.len())).find(|&i| whole.get(i) != cells.get(i)) {
            panic!("{what}：第 {i} 处改动不一样，给整列 {:?}，一格一格问 {:?}（一共 {}、{} 处）", whole.get(i), cells.get(i), whole.len(), cells.len());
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
        twice += whole.iter().filter(dried).count();
        a.apply(&whole);
        b.apply(&cells);
    }
    assert_eq!(given.get(), ticks * a.columns.len(), "每刻每个加载了的列只拿一次整列");
    assert_eq!(none.get(), 0);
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
fn whole_column_and_cell_by_cell_agree() {
    // 平常的速度：一刻里基本不会挑到同一格
    let (before, after, _) = compare(1, 3, 300);
    assert!(after.named_at(-59, "grass_block") > before.named_at(-59, "grass_block"), "前提：草真的长开了");

    // 每段每刻挑很多格：刚改过的又被挑到
    for (seed, speed, ticks) in [(2, 512, 40), (3, 8192, 3)] {
        let (before, after, twice) = compare(seed, speed, ticks);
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

/// 一片甘蔗：每挑到一次，顶上那节加一岁，满 15 岁往上长一节，最多三节，全程不用随机数。
/// 挑哪些格子由种子定，所以每一处改动测试都能自己算出来。
#[test]
fn cells_changed_in_this_tick_are_seen() {
    const SEED: u64 = 11;
    // 平均每格挑到 12 次：有的不止 16 次，长出来的那一节（列里原来是空气）也会被挑到
    const SPEED: i32 = 4096 * 12;
    const BASE: i32 = -32;
    let (cane, water) = (id("sugar_cane"), id("water"));
    let aged: Vec<BlockId> = (0..16).map(|n| id(&format!("sugar_cane[age={n}]"))).collect();
    assert_eq!(aged[0], cane, "前提：默认是 0 岁");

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
    }
    let planted = model.clone();
    let land = Land { columns: HashMap::from([((0, 0), Arc::new(c))]), mask: height().mask(BASE, BASE) };

    // 照同样的随机数自己走一遍
    let mut dice = Level::new(SEED);
    let mut order: Vec<[i32; 3]> = Vec::new();
    let (mut again, mut fresh) = (0, 0);
    for _ in 0..SPEED {
        let r = dice.random();
        let p = [(r & 15) as i32, BASE + (r >> 4 & 15) as i32, (r >> 8 & 15) as i32];
        let Some(&age) = model.get(&p) else { continue };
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
    assert!(again > 1000 && fresh > 0, "前提：改过的格子又被挑到 {again} 次，这一刻才长出来的被挑到 {fresh} 次");
    let want: Vec<Change> = order.iter().map(|p| (*p, aged[model[p]])).collect();
    let next = dice.random();

    for whole in [true, false] {
        let mut lv = level(SEED, SPEED);
        let given = Cell::new(0);
        let got = tick(&land, whole, &mut lv, &given);
        assert_eq!(given.get(), whole as usize);
        assert_eq!(got, want, "给整列 = {whole}");
        assert_eq!(lv.random(), next, "给整列 = {whole}：用掉的随机数");
    }
}
