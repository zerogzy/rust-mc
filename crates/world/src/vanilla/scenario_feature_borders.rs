//! 场景测试：vanilla-features「边界上的树不长在邻居的树冠底下」里手造清单的几个场景（openspec 变更 feature-borders）。
//!
//! 清单都是手造的：一棵树 = 4 格树干加两层 5×5 的树叶（中间一列是树干），邻居盖它的那一格用白桦树叶，
//! 好和这棵树自己的橡树树叶分开。各张清单写的格子互不重叠，`write_all` 的"谁留下"不掺进来。

use super::decor::{Entry, Lists, column_writes, write_all};
use crate::vanilla::block_for;
use crate::{AIR, BlockId, Column, LevelHeight, reg};
use glam::IVec3;
use std::collections::HashMap;
use std::sync::Arc;

type Map = HashMap<(i32, i32), Arc<Lists>>;

/// 树所在的步骤，和雪层所在的（更后面的）步骤。
const TREE_STEP: u8 = 9;
const SNOW_STEP: u8 = 10;

struct Blocks {
    log: BlockId,
    leaf: BlockId,
    /// 邻居盖在树干底上方的那一格。
    other: BlockId,
    snow: BlockId,
    /// 贴着东边那一格的藤蔓。
    vine: BlockId,
}

/// 用到的方块；先断言拿到的确实是这几种（`block_for` 找不到时给石头）。
fn blocks() -> Blocks {
    let b = Blocks {
        log: block_for("minecraft:oak_log"),
        leaf: block_for("minecraft:oak_leaves"),
        other: block_for("minecraft:birch_leaves"),
        snow: block_for("minecraft:snow"),
        vine: block_for("minecraft:vine[east=true]"),
    };
    let r = reg();
    let names = [b.log, b.leaf, b.other, b.snow, b.vine].map(|id| r.block(id).name);
    assert_eq!(names, ["oak_log", "oak_leaves", "birch_leaves", "snow", "vine"], "前提：引擎里有这几种方块");
    assert!(r.is(b.vine, "east", "true"), "前提：藤蔓贴着东边");
    for side in ["north", "south", "west", "up"] {
        assert!(!r.is(b.vine, side, "true"), "前提：藤蔓只贴着东边，{side} 不是 true");
    }
    b
}

fn chunk_of(p: IVec3) -> (i32, i32) {
    (p.x >> 4, p.z >> 4)
}

/// 一棵树：树干底在 `base`，树干 4 格高；树干底上方 2、3 格两层 5×5 的树叶。树干这一列再往上（上方 4 格起）是空的。
fn tree(base: IVec3, plant: u16) -> Vec<Entry> {
    let b = blocks();
    let mut out = Vec::new();
    for dy in 0..4 {
        out.push(Entry { pos: base + IVec3::new(0, dy, 0), block: b.log, step: TREE_STEP, plant, blocks: true });
    }
    for dy in 2..4 {
        for dz in -2..=2 {
            for dx in -2..=2 {
                if (dx, dz) != (0, 0) {
                    out.push(Entry { pos: base + IVec3::new(dx, dy, dz), block: b.leaf, step: TREE_STEP, plant, blocks: true });
                }
            }
        }
    }
    out
}

/// 邻居写的一格树叶（不属于哪棵树）。
fn cover(pos: IVec3) -> Entry {
    Entry { pos, block: blocks().other, step: TREE_STEP, plant: 0, blocks: true }
}

/// 区块 `at` 的清单。
fn lists(at: (i32, i32), entries: Vec<Entry>, bases: Vec<IVec3>) -> ((i32, i32), Arc<Lists>) {
    for e in &entries {
        let (x, z) = chunk_of(e.pos);
        assert!((x - at.0).abs() <= 1 && (z - at.1).abs() <= 1, "前提：{:?} 在区块 {at:?} 周围的 3×3 里", e.pos);
    }
    (at, Arc::new(Lists::build(at.0, at.1, entries, bases)))
}

/// 在空的一列上叠出列 `c`。
fn column(map: &Map, c: (i32, i32)) -> Column {
    let mut col = Column::with_height(LevelHeight::new(-64, 384).unwrap());
    let mut writes = column_writes(c, &|x: i32, z: i32| map.get(&(x, z)).cloned());
    write_all(&mut col, &mut writes);
    col
}

/// 世界坐标 `p` 的方块。
fn at(map: &Map, p: IVec3) -> BlockId {
    column(map, chunk_of(p)).get((p.x & 15) as usize, p.y, (p.z & 15) as usize)
}

/// 这些格子落在哪几个区块里（排好序）。
fn chunks(entries: &[Entry]) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = entries.iter().map(|e| chunk_of(e.pos)).collect();
    out.sort();
    out.dedup();
    out
}

/// 每一格都是清单写的方块。
fn assert_whole(map: &Map, entries: &[Entry], why: &str) {
    for e in entries {
        assert_eq!(at(map, e.pos), e.block, "{why}：{:?} 该在", e.pos);
    }
}

/// 每一格都是空气。
fn assert_gone(map: &Map, entries: &[Entry], why: &str) {
    for e in entries {
        assert_eq!(at(map, e.pos), AIR, "{why}：{:?} 不该有", e.pos);
    }
}

/// 区块 (0,0) 的清单里一棵树干底在 `base` 的树，区块 `by` 的清单只有 `over` 一格。
fn covered(base: IVec3, by: (i32, i32), over: Entry) -> (Map, Vec<Entry>) {
    assert_eq!(chunk_of(base), (0, 0), "前提：树干底在区块 (0,0) 里");
    let t = tree(base, 1);
    (Map::from([lists((0, 0), t.clone(), vec![base]), lists(by, vec![over], vec![])]), t)
}

/// 场景「被前面邻居的树冠盖住的整棵不写」：西边的邻居照规格；北、西北、东北三个排在前面的邻居同样。
#[test]
fn covered_by_earlier_neighbor_is_dropped_whole() {
    let other = blocks().other;
    // 树干底、盖它的邻居、这棵树落在哪几个区块
    let cases = [
        (IVec3::new(1, 70, 5), (-1, 0), vec![(-1, 0), (0, 0)]),
        (IVec3::new(5, 70, 1), (0, -1), vec![(0, -1), (0, 0)]),
        (IVec3::new(1, 70, 1), (-1, -1), vec![(-1, -1), (-1, 0), (0, -1), (0, 0)]),
        (IVec3::new(14, 70, 1), (1, -1), vec![(0, -1), (0, 0), (1, -1), (1, 0)]),
    ];
    for (base, by, reach) in cases {
        let over = base + IVec3::new(0, 4, 0);
        let (map, t) = covered(base, by, cover(over));
        assert_eq!(chunks(&t), reach, "前提：树干底 {base:?} 的树伸进了邻居");
        assert!(t.iter().all(|e| e.pos != over), "前提：邻居的树叶不和这棵树的格子重叠");
        assert_gone(&map, &t, &format!("被 {by:?} 的树冠盖住"));
        assert_eq!(at(&map, over), other, "{by:?} 写的那片树叶在");

        // 对照：邻居的清单是空的，树整棵都在
        let alone = Map::from([lists((0, 0), t.clone(), vec![base]), lists(by, vec![], vec![])]);
        assert_whole(&alone, &t, &format!("{by:?} 没有盖住它"));
    }
}

/// 场景「后面邻居的树冠不算」：东边的邻居照规格；南、西南、东南三个排在后面的邻居同样。
#[test]
fn later_neighbor_does_not_count() {
    let other = blocks().other;
    let cases = [
        (IVec3::new(14, 70, 5), (1, 0)),
        (IVec3::new(5, 70, 14), (0, 1)),
        (IVec3::new(1, 70, 14), (-1, 1)),
        (IVec3::new(14, 70, 14), (1, 1)),
    ];
    for (base, by) in cases {
        let over = base + IVec3::new(0, 4, 0);
        let (map, t) = covered(base, by, cover(over));
        let reach = chunks(&t);
        assert!(reach.contains(&by) && reach.contains(&(0, 0)), "前提：树干底 {base:?} 的树有格子落在 (0,0) 和 {by:?}，实际 {reach:?}");
        assert_whole(&map, &t, &format!("{by:?} 排在后面，它的树冠不算"));
        assert_eq!(at(&map, over), other, "{by:?} 写的那片树叶在");
    }
}

/// 场景「离边界远的不算」：区块内 x = 8 时树在，x = 7 时没有；北边看 z；斜对角的两条都要。
#[test]
fn far_from_border_does_not_count() {
    let other = blocks().other;
    // 树干底的区块内 x、z，盖它的邻居，该不该去掉
    let cases = [
        (8, 5, (-1, 0), false),
        (7, 5, (-1, 0), true),
        (5, 8, (0, -1), false),
        (5, 7, (0, -1), true),
        (7, 7, (-1, -1), true),
        (8, 7, (-1, -1), false),
        (7, 8, (-1, -1), false),
        (8, 7, (1, -1), true),
        (7, 7, (1, -1), false),
        (8, 8, (1, -1), false),
    ];
    for (x, z, by, dropped) in cases {
        let base = IVec3::new(x, 70, z);
        let over = base + IVec3::new(0, 4, 0);
        let (map, t) = covered(base, by, cover(over));
        assert_eq!(chunks(&t), vec![(0, 0)], "前提：这棵树整棵在 (0,0) 里");
        let why = format!("树干底在区块内 ({x}, {z})，{by:?} 在它上方写了树叶");
        if dropped {
            assert_gone(&map, &t, &why);
        } else {
            assert_whole(&map, &t, &why);
        }
        assert_eq!(at(&map, over), other, "{why}：那片树叶在");
    }
}

/// 「不低于树干底的地方」：比树干底低的不算，正好在树干底那一格的算，高出很多的也算。
#[test]
fn cover_below_base_does_not_count() {
    let other = blocks().other;
    let base = IVec3::new(1, 70, 5);

    let below = base - IVec3::Y;
    let (map, t) = covered(base, (-1, 0), cover(below));
    assert_whole(&map, &t, "邻居的树叶在树干底下面一格");
    assert_eq!(at(&map, below), other);

    // 正好写在树干底那一格：树去掉以后，这一格是邻居的树叶
    let (map, t) = covered(base, (-1, 0), cover(base));
    for e in &t {
        let want = if e.pos == base { other } else { AIR };
        assert_eq!(at(&map, e.pos), want, "邻居的树叶和树干底一样高：{:?}", e.pos);
    }

    let high = base + IVec3::new(0, 40, 0);
    let (map, t) = covered(base, (-1, 0), cover(high));
    assert_gone(&map, &t, "邻居的树叶在树干底上方 40 格");
    assert_eq!(at(&map, high), other);
}

/// 「挡 `OCEAN_FLOOR` 高度图的方块」：邻居在树干底上方写的是不挡高度图的方块时不算。
#[test]
fn cover_that_does_not_block_does_not_count() {
    let b = blocks();
    let base = IVec3::new(1, 70, 5);
    let over = base + IVec3::new(0, 4, 0);
    let soft = Entry { pos: over, block: b.snow, step: SNOW_STEP, plant: 0, blocks: false };
    let (map, t) = covered(base, (-1, 0), soft);
    assert_whole(&map, &t, "邻居写的不挡高度图");
    assert_eq!(at(&map, over), b.snow);

    // 对照：同一格换成挡高度图的
    let (map, t) = covered(base, (-1, 0), Entry { blocks: true, ..soft });
    assert_gone(&map, &t, "邻居写的挡高度图");
}

/// 「只看邻居装饰出来的清单，不看邻居的树有没有被去掉」：盖住 (0,0) 那棵树的树叶属于 (−1,0) 的一棵树，
/// 这棵树自己被 (−1,−1) 盖住去掉了，(0,0) 的树照样去掉。
#[test]
fn cover_counts_even_if_its_own_tree_is_dropped() {
    let other = blocks().other;
    let leaf = blocks().leaf;
    let base = IVec3::new(1, 70, 5);
    let t = tree(base, 1);
    // (−1,0) 的树：树干底在区块内 (10, 1)，离北边界 1 格；另有一片树叶伸到 (0,0) 那棵树的树干底上方 4 格
    // （手造的，真的树伸不了这么远）
    let west_base = IVec3::new(-6, 70, 1);
    let far_leaf = Entry { pos: base + IVec3::new(0, 4, 0), block: leaf, step: TREE_STEP, plant: 1, blocks: true };
    let mut west = tree(west_base, 1);
    west.push(far_leaf);
    let west_over = west_base + IVec3::new(0, 4, 0);
    assert_eq!(chunks(&t), vec![(-1, 0), (0, 0)], "前提：(0,0) 的树落在这两个区块");
    assert_eq!(chunks(&west), vec![(-1, -1), (-1, 0), (0, 0)], "前提：(−1,0) 的树落在这三个区块");
    for e in &west {
        assert!(t.iter().all(|o| o.pos != e.pos) && e.pos != west_over, "前提：几张清单写的格子不重叠，{:?}", e.pos);
    }

    // 先看没有 (−1,−1) 时：(−1,0) 的树在，(0,0) 的树被它盖住
    let two = Map::from([lists((0, 0), t.clone(), vec![base]), lists((-1, 0), west.clone(), vec![west_base])]);
    assert_whole(&two, &west, "前提：没有 (−1,−1) 时 (−1,0) 的树在");
    assert_gone(&two, &t, "被 (−1,0) 的树盖住");

    let three = Map::from([
        lists((0, 0), t.clone(), vec![base]),
        lists((-1, 0), west.clone(), vec![west_base]),
        lists((-1, -1), vec![cover(west_over)], vec![]),
    ]);
    assert_gone(&three, &west, "(−1,0) 的树被 (−1,−1) 盖住");
    assert_eq!(at(&three, west_over), other, "(−1,−1) 写的那片树叶在");
    assert_gone(&three, &t, "(−1,0) 的清单在它上方写了树叶，那棵树去没去掉都算");
}

/// 场景「雪和藤蔓跟着走」：树去掉时，树叶上的雪层、贴着树的藤蔓一起没有，不挨着树的雪层和藤蔓在；
/// 树没被盖住时都在。
#[test]
fn snow_and_vines_follow_the_tree() {
    let b = blocks();
    let base = IVec3::new(1, 70, 5);
    let t = tree(base, 1);
    let snow = |pos: IVec3| Entry { pos, block: b.snow, step: SNOW_STEP, plant: 0, blocks: false };
    let vine = |pos: IVec3| Entry { pos, block: b.vine, step: TREE_STEP, plant: 0, blocks: false };
    // 跟着树的：(0,0) 里树叶顶上的雪层、西边区块里树叶顶上的雪层、树干西侧贴着树干的藤蔓、西边区块里贴着树叶的藤蔓
    let follow = [snow(IVec3::new(2, 74, 5)), snow(IVec3::new(-1, 74, 5)), vine(IVec3::new(0, 70, 5)), vine(IVec3::new(-2, 72, 5))];
    // 不跟着的：地面上的雪层（正下方不在清单里）、贴着的那一格不在清单里的藤蔓
    let free = [snow(IVec3::new(4, 70, 9)), vine(IVec3::new(6, 70, 9))];

    let is_tree = |p: IVec3, block: BlockId| t.iter().any(|e| e.pos == p && e.block == block);
    assert!(is_tree(follow[0].pos - IVec3::Y, b.leaf) && is_tree(follow[1].pos - IVec3::Y, b.leaf), "前提：这两片雪层的正下方是这棵树的树叶");
    assert!(is_tree(follow[2].pos + IVec3::X, b.log), "前提：这条藤蔓的东边是这棵树的树干");
    assert!(is_tree(follow[3].pos + IVec3::X, b.leaf), "前提：这条藤蔓的东边是这棵树的树叶");
    assert_eq!(chunks(&follow), vec![(-1, 0), (0, 0)], "前提：跟着树的东西两个区块里都有");
    let mut all = t.clone();
    all.extend(follow);
    all.extend(free);
    for (i, e) in all.iter().enumerate() {
        assert!(all[..i].iter().all(|o| o.pos != e.pos), "前提：清单里没有重复的格子，{:?}", e.pos);
    }
    for e in &free {
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
            assert!(all.iter().all(|o| o.pos != e.pos + d), "前提：{:?} 六面都不挨着清单里别的格子", e.pos);
        }
    }
    let over = base + IVec3::new(0, 4, 0);
    assert!(all.iter().all(|e| e.pos != over), "前提：邻居的树叶不和这张清单的格子重叠");

    let here = || lists((0, 0), all.clone(), vec![base]);

    // 被西边的邻居盖住
    let map = Map::from([here(), lists((-1, 0), vec![cover(over)], vec![])]);
    assert_gone(&map, &t, "被西边的树冠盖住");
    assert_gone(&map, &follow, "树去掉了，落在它上面的雪层和贴着它的藤蔓");
    assert_whole(&map, &free, "不挨着树的雪层和藤蔓");
    assert_eq!(at(&map, over), b.other, "西边那片树叶在");

    // 对照：没有邻居的清单，或者邻居的清单是空的
    for (map, why) in [(Map::from([here()]), "西边没有清单"), (Map::from([here(), lists((-1, 0), vec![], vec![])]), "西边的清单是空的")] {
        assert_whole(&map, &t, why);
        assert_whole(&map, &follow, why);
        assert_whole(&map, &free, why);
    }
}

/// 「一组的树干底在自己区块里」：(0,0) 的清单里树干底落在东边区块 (1,0) 的树不去掉，哪怕排在前面的邻居
/// 在 (0,0) 里区块内坐标和它相同的那一列写了树叶。
#[test]
fn base_outside_own_chunk_is_never_dropped() {
    let other = blocks().other;
    // 西边 (−1,0) 的清单在 (0,0) 里区块内 (1, 5) 的一列写树叶
    let over = IVec3::new(1, 74, 5);
    let west = || lists((-1, 0), vec![cover(over)], vec![]);

    // 树干底在 (1,0) 里，区块内坐标也是 (1, 5)
    let base = IVec3::new(17, 70, 5);
    let t = tree(base, 1);
    assert_ne!(chunk_of(base), (0, 0), "前提：树干底不在清单所属的区块里");
    assert_eq!((base.x & 15, base.z & 15), (over.x & 15, over.z & 15), "前提：树干底和那片树叶的区块内坐标相同");
    assert_eq!(chunk_of(over), (0, 0), "前提：那片树叶在 (0,0) 里");
    assert!(over.y >= base.y, "前提：那片树叶不低于树干底");
    assert_eq!(chunks(&t), vec![(0, 0), (1, 0)], "前提：这棵树落在这两个区块");
    assert!(t.iter().all(|e| e.pos != over), "前提：那片树叶不和这棵树的格子重叠");
    let map = Map::from([lists((0, 0), t.clone(), vec![base]), west()]);
    assert_whole(&map, &t, "树干底不在自己区块里");
    assert_eq!(at(&map, over), other, "西边那片树叶在");

    // 对照：同样的两张清单，树干底换到 (0,0) 里的同一个区块内坐标，那片树叶盖得住它
    let inside = IVec3::new(1, 70, 5);
    let t = tree(inside, 1);
    assert!(t.iter().all(|e| e.pos != over), "前提：那片树叶不和这棵树的格子重叠");
    let map = Map::from([lists((0, 0), t.clone(), vec![inside]), west()]);
    assert_gone(&map, &t, "树干底在自己区块里，被西边的树冠盖住");
    assert_eq!(at(&map, over), other, "西边那片树叶在");
}

/// 场景「树干被前面邻居的花挡住的整棵不写」：邻居在树干那一格写了树顶不掉的方块（野花簇、粉红色花簇、甜浆果丛都不挡高度图）时
/// 整棵没有；写的是树顶得掉的（小花、草）时整棵都在，那一格是树干。
#[test]
fn trunk_blocked_by_an_earlier_neighbor_is_dropped_whole() {
    let base = IVec3::new(1, 70, 5);
    let cases = [
        ("minecraft:wildflowers", true),
        ("minecraft:pink_petals", true),
        ("minecraft:sweet_berry_bush", true),
        ("minecraft:poppy", false),
        ("minecraft:short_grass", false),
        ("minecraft:oak_log", false),
    ];
    for (name, dropped) in cases {
        let block = block_for(name);
        assert_eq!(reg().block_ident(block).as_str(), name, "前提：引擎里有 {name}");
        // 树干底那一格，和树干中间的一格
        for up in [0, 1] {
            let over = base + IVec3::new(0, up, 0);
            let (map, t) = covered(base, (-1, 0), Entry { pos: over, block, step: TREE_STEP, plant: 0, blocks: false });
            let why = format!("西边在树干底上方 {up} 格写了 {name}");
            if dropped {
                let rest: Vec<Entry> = t.iter().copied().filter(|e| e.pos != over).collect();
                assert_gone(&map, &rest, &why);
                assert_eq!(at(&map, over), block, "{why}：它自己在");
            } else {
                let rest: Vec<Entry> = t.iter().copied().filter(|e| e.pos != over).collect();
                assert_whole(&map, &rest, &why);
                assert!(reg().tag(at(&map, over), "minecraft:logs"), "{why}：那一格是树干");
            }
        }
        // 树叶那一格不算
        let leaf = base + IVec3::new(1, 2, 0);
        let (map, t) = covered(base, (-1, 0), Entry { pos: leaf, block, step: TREE_STEP, plant: 0, blocks: false });
        let logs: Vec<Entry> = t.iter().copied().filter(|e| e.block == blocks().log).collect();
        assert_whole(&map, &logs, &format!("西边在树叶那一格写了 {name}"));
    }
}

/// 同上：排在后面的邻居写的花不算，树整棵都在，花让给树干。
#[test]
fn trunk_beats_flowers_of_a_later_neighbor() {
    let flower = block_for("minecraft:wildflowers");
    let base = IVec3::new(14, 70, 5);
    let (map, t) = covered(base, (1, 0), Entry { pos: base, block: flower, step: TREE_STEP, plant: 0, blocks: false });
    assert_whole(&map, &t, "东边在树干底写了野花簇");
}
