//! 改一个方块要多久：重建一个区段 + 重算一列光照（真实地形）。
use std::time::Instant;
use world::mesh::{Neighborhood, mesh_section_of};
use world::terrain_gen::Terrain;

#[test]
fn edit_cost() {
    let g = |x, z| Terrain::flat().column(x, z, 0).unwrap();
    let n = Neighborhood([-1, 0, 1].map(|z| [-1, 0, 1].map(|x| g(x, z))));
    let t = Instant::now();
    let mut faces = 0;
    for _ in 0..100 {
        for sy in 0..16 {
            if let Some(m) = mesh_section_of(&n, 0, sy, 0, true) {
                faces += m.faces.len();
            }
        }
    }
    let per_section = t.elapsed().as_secs_f64() * 1000.0 / 1600.0;
    let t = Instant::now();
    for _ in 0..10 {
        std::hint::black_box(world::light::light_column(&n));
    }
    let light = t.elapsed().as_secs_f64() * 1000.0 / 10.0;
    println!("一个区段网格化 {per_section:.3} ms（{faces} 面），一列光照 {light:.2} ms");
}

/// 网格那一半一直留着每列的 `Arc`，所以数据那一半每次改动都要复制列的外壳和被改的区段（streamer-split
/// design.md D6）。这里量这一份复制和整个 `set_block` 各要多久。
#[test]
fn edit_copy_cost() {
    use std::sync::Arc;
    use world::stream::Streamer;
    let pools = Arc::new(jobs::build_pools(&jobs::topology()));
    let mut s = Streamer::new(Arc::new(Terrain::flat()), 4, pools);
    let start = Instant::now();
    while !s.settled() {
        s.update((0, 0), (0.0, 0.0));
        s.mesh.events.clear();
        assert!(start.elapsed().as_secs() < 120, "两分钟还没加载完");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let y = s.roof(8, 8) - 1;
    let (glass, n) = (world::id_of("glass").unwrap(), 2000);
    let t = Instant::now();
    for i in 0..n {
        // 同一个区段里换着格子改，每次都真的改了
        let (x, z) = (i % 16, i / 16 % 16);
        s.set_block(x, y + 2, z, if i / 256 % 2 == 0 { glass } else { world::AIR });
        s.mesh.urgent.clear();
        s.mesh.events.clear();
    }
    let edit = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    let col = s.column(0, 0).unwrap();
    let t = Instant::now();
    for _ in 0..n {
        let keep = col.clone();
        let mut c = keep.clone();
        let c = Arc::make_mut(&mut c);
        let i = c.height.index((y + 2) >> 4).unwrap();
        std::hint::black_box(Arc::make_mut(c.sections[i].as_mut().unwrap()));
        std::hint::black_box(&keep);
    }
    let copy = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    println!("改一格 {edit:.1} 微秒，其中复制列的外壳和一个区段 {copy:.2} 微秒");
}

/// 光照照原版规则：火把 14 级往外每格减 1，整格挡光，上半砖挡住从上面来的光，玻璃不挡。
#[test]
fn light_rules() {
    use std::sync::Arc;
    use world::{reg, terrain_gen::SURFACE};
    let mut c = (*Terrain::flat().column(0, 0, 0).unwrap()).clone();
    let id = |n: &str| world::id_of(n).unwrap_or_else(|| panic!("{n}"));
    let y = SURFACE + 1;
    c.set(8, y, 8, id("torch"));
    // (2,2) 上方盖一块上半砖，(4,2) 上方盖玻璃。
    c.set(2, y + 1, 2, id("stone_slab[type=top]"));
    c.set(4, y + 1, 2, id("glass"));
    let g = Terrain::flat().column(1, 1, 0).unwrap();
    let mut n = [-1, 0, 1].map(|_: i32| [-1, 0, 1].map(|_: i32| g.clone()));
    n[1][1] = Arc::new(c);
    let l = world::light::light_column(&Neighborhood(n));
    let at = |x: usize, y: i32, z: usize| l.get(x, y, z);
    assert_eq!(at(8, y, 8) & 15, reg().state(id("torch")).light as u16);
    assert_eq!(at(11, y, 8) & 15, 11);
    assert_eq!(at(8, y - 1, 8) & 15, 0);
    assert_eq!(at(8, y, 8) >> 4 & 15, 15);
    assert_eq!(at(4, y, 2) >> 4 & 15, 15);
    assert_eq!(at(2, y, 2) >> 4 & 15, 14);
    assert!(at(8, y - 1, 8) & world::light::SHADE_BIT != 0);
}
