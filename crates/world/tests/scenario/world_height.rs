//! 场景测试：世界高度（openspec 变更 vanilla-terrain，specs/world-height/spec.md 的「世界高度来自维度类型」
//! 「负高度和别的高度一样用」两条需求，一个场景一个测试）；openspec 变更 vanilla-parity-2 把最低高度以下改成读到空气，
//! 并加了「最低高度以下是虚空」。
//!
//! 「命令按世界高度检查」和「挖穿以后掉下去」在 crates/sim/tests/ 里。维度类型还没有时，高度直接用 [`LevelHeight`]。

use std::sync::Arc;
use world::light::light_column;
use world::mesh::{MODEL_BIT, Neighborhood, mesh_column, mesh_section_of};
use world::terrain_gen::Terrain;
use world::{AIR, BEDROCK, BlockId, Column, DIRT, GRASS, LevelHeight, SAND, STONE, id_of, reg};

// ---------------- 辅助 ----------------

/// 原版世界的高度：最低 −64，高 384。
fn overworld() -> LevelHeight {
    LevelHeight::new(-64, 384).expect("−64、384 是对的高度")
}

/// 一列从 y = −100 到 400（两头都超出原版世界）每一格读到什么，和有哪些区段。
fn snapshot(c: &Column) -> (Vec<BlockId>, Vec<bool>) {
    let blocks = (-100..=400).flat_map(|y| (0..256).map(move |i| (i % 16, y, i / 16))).map(|(x, y, z)| c.get(x, y, z)).collect();
    (blocks, c.sections.iter().map(|s| s.is_some()).collect())
}

/// 连着别的服务器时占位的地形：小地图照样会来问，什么高度的世界都不能出错。
#[test]
fn 占位的地形什么都不给() {
    for h in [overworld(), LevelHeight::new(0, 2048).unwrap()] {
        let t = Terrain::elsewhere(h).unwrap();
        assert_eq!(t.height(), h);
        assert!(t.column(3, -4, 0).is_none());
        assert!(t.grounds(0, 0, 8, 16).is_none());
    }
}

/// 中间是 `center`，周围 8 列是同样高度的空列。
fn alone(center: Column) -> Neighborhood {
    let empty = Arc::new(Column::with_height(center.height));
    let mut n = [0; 3].map(|_| [0; 3].map(|_| empty.clone()));
    n[1][1] = Arc::new(center);
    Neighborhood(n)
}

/// 一句话里单独出现的整数（`2048` 里的 0 不算 0）。
fn numbers(s: &str) -> Vec<i32> {
    s.split(|c: char| !c.is_ascii_digit() && c != '-').filter_map(|t| t.parse().ok()).collect()
}

// ---------------- 世界高度来自维度类型 ----------------

/// world-height / 世界高度来自维度类型 / 原版世界的范围
#[test]
fn overworld_range() {
    let h = overworld();
    assert_eq!(h.min_y(), -64, "最低一格");
    assert_eq!(h.max_y(), 319, "最高一格");
    assert_eq!(h.sections(), 24, "区段数");
    for (y, inside) in [(-65, false), (-64, true), (319, true), (320, false)] {
        assert_eq!(h.contains(y), inside, "y = {y} 在不在范围里");
    }
}

/// world-height / 世界高度来自维度类型 / 现有世界的范围
#[test]
fn existing_worlds_range() {
    for (name, h) in [("真实地球和超平坦的常量", LevelHeight::TALL), ("超平坦的地形", Terrain::flat().height())] {
        assert_eq!(h.min_y(), 0, "{name}：最低一格");
        assert_eq!(h.max_y(), 2047, "{name}：最高一格");
    }
}

/// world-height / 世界高度来自维度类型 / 不对的高度
#[test]
fn bad_heights_are_errors() {
    for (min_y, height, bad) in [(-60, 384, -60), (0, 40, 40), (0, 0, 0), (0, 4096, 4096)] {
        let e = LevelHeight::new(min_y, height).expect_err(&format!("min_y {min_y}、height {height} 要报错"));
        assert!(numbers(&e).contains(&bad), "min_y {min_y}、height {height} 的报错里没有 {bad}：{e}");
    }
}

// ---------------- 负高度和别的高度一样用 ----------------

/// world-height / 负高度和别的高度一样用 / 列里读写负高度
#[test]
fn column_reads_and_writes_negative_heights() {
    const X: usize = 3;
    const Z: usize = 12;
    let mut c = Column::with_height(overworld());
    // 上下的格子先放上沙子：变成空气也看得出来
    for y in [-63, -2, 1, 318] {
        c.set(X, y, Z, SAND);
        assert_eq!(c.get(X, y, Z), SAND, "垫的沙子没放上，y = {y}");
    }
    let (before, _) = snapshot(&c);

    let placed = [(-64, STONE), (-1, DIRT), (0, GRASS), (319, BEDROCK)];
    for (y, id) in placed {
        c.set(X, y, Z, id);
    }

    for (y, id) in placed {
        assert_eq!(c.get(X, y, Z), id, "y = {y} 读回来不是设的方块");
    }
    // 除了这四格，整列（含上下的格子）都和原来一样
    let (after, _) = snapshot(&c);
    let changed: Vec<i32> = (0..before.len()).filter(|&i| before[i] != after[i]).map(|i| i as i32 / 256 - 100).collect();
    assert_eq!(changed, placed.map(|p| p.0), "变了的格子的 y");
}

/// world-height / 负高度和别的高度一样用 / 范围外改不了
#[test]
fn out_of_range_cannot_be_changed() {
    let mut c = Column::with_height(overworld());
    for y in [-64, 319] {
        c.set(5, y, 5, DIRT);
    }
    let before = snapshot(&c);
    for y in [-65, 320] {
        c.set(5, y, 5, STONE);
        assert!(snapshot(&c) == before, "设 y = {y} 以后列变了");
    }
    assert_eq!(c.get(5, -65, 5), AIR, "最低高度以下读到空气");
    assert_eq!(c.get(5, 320, 5), AIR, "最高高度以上读到空气");
}

/// world-height / 负高度和别的高度一样用 / 负高度的光
#[test]
fn light_at_negative_height() {
    let torch = id_of("torch").expect("没有火把");
    assert_eq!(reg().state(torch).light, 14, "要一个亮度 14 的光源");

    // y = −32 到 −1 全是石头，里面挖一个两格的洞，一格放火把
    let mut c = Column::with_height(overworld());
    for y in -32..0 {
        for i in 0..256 {
            c.set(i % 16, y, i / 16, STONE);
        }
    }
    c.set(8, -20, 8, torch);
    c.set(9, -20, 8, AIR);

    let l = light_column(&alone(c));
    let block = |x, y, z| l.get(x, y, z) & 15;
    let sky = |x, y, z| l.get(x, y, z) >> 4 & 15;
    assert_eq!(block(8, -20, 8), 14, "光源那格的方块光");
    assert_eq!(block(9, -20, 8), 13, "旁边一格的方块光");
    assert_eq!(sky(8, -20, 8), 0, "光源那格的天空光");
    assert_eq!(sky(9, -20, 8), 0, "旁边一格的天空光");
    // 对照：石头上面是露天的，洞里的 0 不是因为整列都没有天空光
    assert_eq!(sky(8, 0, 8), 15, "石头上面一格的天空光");
}

/// world-height / 负高度和别的高度一样用 / 负高度的网格
#[test]
fn mesh_at_negative_height() {
    let mut c = Column::with_height(overworld());
    c.set(7, -60, 7, STONE);
    let n = alone(c);

    let meshes = mesh_column(&n, 2, -3, true);
    assert_eq!(meshes.len(), 1, "只有一个区段有网格");
    let m = &meshes[0];
    assert_eq!(m.pos.map(|v| v * 16), [32, -64, -48], "网格原点");
    assert_eq!(m.faces.len(), 6, "一块石头六个面");

    // 改方块时只重建一个区段走的那条路，用的也是世界的区段 y
    let one = mesh_section_of(&n, 2, -4, -3, true).expect("区段 −4 要有网格");
    assert_eq!(one.pos[1] * 16, -64, "单独重建的网格原点的 y");
    assert_eq!(one.faces, m.faces, "单独重建的和整列的一样");
}

// ---------------- 最低高度以下是虚空 ----------------

/// 超平坦世界的一列，没有动过。
fn flat_column(cx: i32, cz: i32) -> Arc<Column> {
    Terrain::flat().column(cx, cz, 0).expect("超平坦不用等数据")
}

/// 没有动过的超平坦地形：(0, 0) 那一列和周围 8 列。
fn flat_around() -> Neighborhood {
    Neighborhood([-1, 0, 1].map(|cz| [-1, 0, 1].map(|cx| flat_column(cx, cz))))
}

/// world-height / 最低高度以下是虚空 / 超平坦的最底下
#[test]
fn flat_bottom_is_bedrock_over_void() {
    let c = flat_column(0, 0);
    for i in 0..256 {
        let (x, z) = (i % 16, i / 16);
        assert_eq!(c.get(x, 0, z), BEDROCK, "({x}, 0, {z}) 是基岩");
        assert_eq!(c.get(x, -1, z), AIR, "({x}, -1, {z}) 是空气");
    }
}

/// world-height / 最低高度以下是虚空 / 朝下的面
#[test]
fn bottom_faces_are_drawn() {
    let meshes = mesh_column(&flat_around(), 0, 0, true);
    let m = meshes.iter().find(|m| m.pos == [0, 0, 0]).expect("最底下的区段要有网格");

    // word0：x、y、z 各 4 位，然后 宽 − 1、高 − 1 各 4 位，朝向 3 位（3 = −Y）。相邻的面会合并，所以数盖住的格数
    let down: Vec<u32> = m.faces.iter().map(|f| *f as u32).filter(|w0| w0 & MODEL_BIT == 0 && w0 >> 20 & 7 == 3).collect();
    assert!(down.iter().all(|w0| w0 >> 4 & 15 == 0), "朝下的面都在 y = 0");
    let cells: u32 = down.iter().map(|w0| ((w0 >> 12 & 15) + 1) * ((w0 >> 16 & 15) + 1)).sum();
    assert_eq!(cells, 256, "y = 0 朝下的面盖满整列");
}

/// world-height / 最低高度以下是虚空 / 洞下面的光
#[test]
fn light_below_a_shaft() {
    const X: usize = 8;
    const Z: usize = 8;
    let mut n = flat_around();
    let mut c = Column::clone(n.center());
    let (top, _) = c.top(X, Z);
    let bottom = c.height.min_y();
    assert!(top > bottom, "前提：地面在最低一层上面");
    for y in bottom..=top {
        c.set(X, y, Z, AIR);
    }
    assert!(c.height.ys().all(|y| c.get(X, y, Z) == AIR), "前提：竖井从上到下是通的");
    n.0[1][1] = Arc::new(c);

    let l = light_column(&n);
    let sky = |x, y, z| l.get(x, y, z) >> 4 & 15;
    assert_eq!(sky(X, bottom, Z), 15, "井底那格的天空光");
    assert_eq!(sky(X, bottom - 10, Z), 15, "井底往下 10 格的天空光");
    for (x, z) in (0..256).map(|i| (i % 16, i / 16)).filter(|&p| p != (X, Z)) {
        for y in [bottom - 1, bottom - 10] {
            assert_eq!(sky(x, y, z), 0, "({x}, {y}, {z}) 上面没有挖过，天空光");
        }
    }
}
