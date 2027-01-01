//! 探险地图找结构、画水陆轮廓各要多久（openspec 变更 vanilla-extra-maps，design.md D6）。
//!
//! 游戏里一次处理是「找结构」加「轮廓」，都在一刻里算完。每一行都从新建的世界开始，什么都没算过，是最慢的情形。
//! 「一圈都没有」让找到的都不算数，所以每一格的起点都要算；圈数从小往上加，超过 [`BUDGET`] 就不再加。
//!
//! `cargo run --release -p bench_hooks --example exploration_map`，要本机的官方 26.3 jar。

use std::path::Path;
use std::time::Instant;
use world::generator::{GeneratorContext, installed};
use world::terrain_gen::Terrain;

const VILLAGE: &str = "minecraft:village_plains";
/// 一次找超过这么多秒，就不再加圈数。
const BUDGET: f64 = 5.0;
/// 从哪几个地方找。
const FROM: [(i32, i32); 5] = [(0, 0), (6000, 0), (0, 6000), (-6000, 0), (0, -6000)];

fn terrain(jar: &Path) -> Terrain {
    let r = installed();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let generated = Default::default();
    let ctx = GeneratorContext {
        seed: 12345,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(jar),
        packs: &[],
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
    };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

/// 花的毫秒数。
fn time<T>(f: impl FnOnce() -> T) -> (f64, T) {
    let t = Instant::now();
    let out = f();
    (t.elapsed().as_secs_f64() * 1e3, out)
}

fn main() {
    let jar = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar");
    modjar::set_official(Some(jar.clone()));
    modtest::install_test_mods_with(&[&vanilla_extra::MOD]);

    let t = terrain(&jar);
    let g = t.generator();
    let (first, found) = time(|| g.locate_unclaimed_structure(&["minecraft:buried_treasure"], [0, 64, 0], 50, &|_, _| true));
    assert!(found.is_none(), "没启用的结构不该找得到");
    println!("结构没启用，50 圈：{first:.3} ms");

    for (x, z) in FROM {
        let t = terrain(&jar);
        let g = t.generator();
        let (search, found) = time(|| g.locate_unclaimed_structure(&[VILLAGE], [x, 64, z], 50, &|_, _| true));
        let f = found.expect("附近有平原村庄");
        let away = (((f.pos[0] - x) as f64).powi(2) + ((f.pos[2] - z) as f64).powi(2)).sqrt();
        // 默认比例的一张图，照 `Map::new` 对齐
        let corner = [f.pos[0], f.pos[2]].map(|v| (v + 64).div_euclid(512) * 512 - 64);
        let layer = || g.biome_layer(corner[0], 63, corner[1], 4, 128).expect("原版世界有群系");
        let (cold, a) = time(layer);
        let (again, b) = time(layer);
        assert_eq!(a, b);
        println!("从 ({x}, {z})：找到 {away:.0} 格外的，找 {search:.1} ms，轮廓 {cold:.1} ms（再算一次 {again:.1} ms）");
    }

    for radius in [5, 10, 20, 50, 100] {
        let t = terrain(&jar);
        let (ms, found) = time(|| t.generator().locate_unclaimed_structure(&[VILLAGE], [0, 64, 0], radius, &|_, _| false));
        assert!(found.is_none(), "都认不下就是找不到");
        println!("一圈都没有，{radius} 圈：{ms:.0} ms");
        if ms > BUDGET * 1e3 {
            println!("超过 {BUDGET} 秒，不再加圈数");
            break;
        }
    }
}
