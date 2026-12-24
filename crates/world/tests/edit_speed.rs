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
