//! 结构的耗时：`cargo run -p structure --release --example bench_structure`。
//! 要本机的官方 jar 和 Katter's Structures（找法见 tests/common/mod.rs）。单线程，每项几轮取中位数。

#[path = "../tests/common/mod.rs"]
mod common;

use common::*;
use std::hint::black_box;
use std::time::Instant;
use structure::{Beardifier, ChunkGeneratorStructureState, ChunkPos, StructureStart};

/// 跑 `rounds` 轮，打印每个 `unit` 的中位数。
fn measure<T>(name: &str, rounds: usize, per: usize, unit: &str, mut f: impl FnMut() -> T) {
    let mut times: Vec<f64> = (0..rounds)
        .map(|_| {
            let t = Instant::now();
            black_box(f());
            t.elapsed().as_secs_f64() * 1e6 / per as f64
        })
        .collect();
    times.sort_by(f64::total_cmp);
    println!("{name:<32}{:>12.2} µs/{unit}（最快 {:.2}，{rounds} 轮）", times[rounds / 2], times[0]);
}

fn main() {
    let templates = |data: &structure::StructureData| data.template_ids().iter().filter(|id| data.template(id).is_some()).count();
    measure("加载全部数据（不含模板）", 5, 1, "次", jar_data);
    let mut fresh: Vec<_> = (0..3).map(|_| jar_data()).collect();
    let count = fresh[0].template_ids().len();
    measure("读模板", 3, count, "个", || {
        let data = fresh.pop().unwrap();
        assert_eq!(templates(&data), count);
    });

    let data = jar_data();
    let world = TestWorld::new(data.blocks(), 1);
    let terrain = TestTerrain::Hills;
    let generate = |id: &str, i: i32| data.structure(id).unwrap().generate(&data, &terrain, 1, ChunkPos::new(i * 7, i * -5), &|_| true);
    for id in ["minecraft:village_plains", "minecraft:trial_chambers", "minecraft:ancient_city", "minecraft:bastion_remnant"] {
        let starts: Vec<StructureStart> = (0..20).filter_map(|i| generate(id, i)).collect();
        let pieces: usize = starts.iter().map(|s| s.pieces.len()).sum();
        println!("{id}：{} 个，平均 {} 片", starts.len(), pieces / starts.len().max(1));
        measure("  拼一个", 7, 20, "个", || (0..20).filter_map(|i| generate(id, i)).count());
        let blocks = || starts.iter().take(5).map(|s| s.pieces.iter().map(|p| p.parts(&data, &world, s.reference_pos(), None).len()).sum::<usize>()).sum::<usize>();
        measure("  取全部方块", 5, 5, "个", blocks);
    }

    let state = ChunkGeneratorStructureState::new(&data, &terrain, 1);
    let sets = data.structure_set_ids();
    let rings = Instant::now();
    let found = sets.iter().filter_map(|s| state.ring_positions(s)).count();
    println!("{found} 个同心环第一次算 {:.1} ms", rings.elapsed().as_secs_f64() * 1e3);
    let chunks = 1000;
    measure("一个区块判断全部结构集", 7, chunks, "区块", || {
        (0..chunks as i32).map(|i| sets.iter().filter(|s| state.is_structure_chunk(s, ChunkPos::new(i % 40, i / 40))).count()).sum::<usize>()
    });

    let village = (0..20).find_map(|i| generate("minecraft:village_plains", i)).unwrap();
    let make = || Beardifier::for_structures_in_chunk(&[&village], village.chunk);
    measure("村庄区块的密度：收集", 7, 1000, "区块", || (0..1000).map(|_| make().affected_box().is_some() as usize).sum::<usize>());
    let b = make();
    let (x0, z0) = (village.chunk.x << 4, village.chunk.z << 4);
    // 原版按 4×8×4 的格子取样再插值：每个区块 5×49×5 个点
    measure("村庄区块的密度：取样", 7, 10, "区块", || {
        (0..10).map(|_| (0..5 * 49 * 5).map(|i| b.sample(x0 + i % 5 * 4, i / 25 * 8 - 64, z0 + i / 5 % 5 * 4)).sum::<f32>()).sum::<f32>()
    });
}
