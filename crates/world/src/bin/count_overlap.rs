//! 数相邻区块各自装饰再叠起来（terrain-features design.md D1）以后，树和邻居的树撞上多少。只数，不改世界。
//!
//! `cargo run --release -p world --bin count_overlap -- <官方 jar 的路径>`
//!
//! 口径：
//! - 一棵树 = 同一个区块的清单里 26 邻相连的一团原木，高 3 格以上。同一区块里挨着的两棵、2×2 的大树算一棵；矮的（丛林灌木、倒木）另数。
//! - 只数树干底在 32×32 个区块以内的；树干底 = 这团原木最低一层的第一格。
//! - 叠的次序和谁留下照 D1，两格高的植物整株写那条不管（和树没有关系）。

use levelgen::feature::{Decorator, FeatureChunk, FeatureData, Region};
use levelgen::{BiomeKey, ChunkGenerator, MultiNoiseBiomeSource, WorldgenData};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use world::blocks::flag;
use world::vanilla::block_for;
use world::{AIR, BlockId, reg};

const SEEDS: [i64; 3] = [12345, 0, 2024];
const BIOMES: [&str; 3] = ["forest", "jungle", "taiga"];
/// 一片的边长（区块）。
const SIDE: i32 = 32;

type Pos = (i32, i32, i32);
type Chunk = (i32, i32);

struct Cell {
    pos: Pos,
    block: BlockId,
    step: u8,
}

fn is_log(id: BlockId) -> bool {
    reg().tag(id, "logs")
}

fn is_leaves(id: BlockId) -> bool {
    reg().tag(id, "leaves")
}

fn main() {
    let jar = std::path::PathBuf::from(std::env::args_os().nth(1).expect("用法：count_overlap <官方 jar 的路径>"));
    let features = Arc::new(FeatureData::open(&jar).unwrap());
    let mut all: Vec<BiomeKey> = Vec::new();
    for (_, b) in MultiNoiseBiomeSource::overworld().parameters() {
        if !all.contains(b) {
            all.push(*b);
        }
    }
    let decorator = Decorator::new(features, &all).unwrap();
    let data = WorldgenData::open(&jar).unwrap();
    println!("种子 | 群系（占这片的几成） | 中心区块 | 树 | 矮的 | 被挡的原木格 | 涉及的树 | 其中挡它的是原木/别的 | 树干底上方有邻居树叶原木的树 | 其中自己的树干顶掉了邻居的树叶 | 对照：上方有同一区块别的树的 | 离区块边界 0..7 格各几棵 | 全部树离边界 0..7 格各几棵");
    let jobs: Vec<(i64, &str)> = SEEDS.iter().flat_map(|&s| BIOMES.map(|b| (s, b))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some(&(seed, biome)) = jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
                    let g = ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), seed).unwrap();
                    println!("{}", count(&decorator, &g, seed, biome));
                }
            });
        }
    });
}

/// 这种群系占得最多的一片：八成以上就要，找不到取最多的。返回西北角的区块和占几成。
fn find(g: &ChunkGenerator, biome: BiomeKey) -> (Chunk, f64) {
    let mut best = ((0, 0), 0.0);
    for r in 0..40 {
        for (x, z) in (-r..=r).flat_map(|x| (-r..=r).map(move |z| (x, z))).filter(|(x, z): &(i32, i32)| x.abs().max(z.abs()) == r) {
            let (cx, cz) = (x * 16, z * 16);
            let n = (0..64).filter(|i| g.noise_biome((cx + i % 8 * 4 + 2) * 4, 20, (cz + i / 8 * 4 + 2) * 4) == biome).count();
            let part = n as f64 / 64.0;
            if part > best.1 {
                best = ((cx, cz), part);
            }
            if part >= 0.8 {
                return best;
            }
        }
    }
    best
}

fn count(decorator: &Decorator, g: &ChunkGenerator, seed: i64, name: &str) -> String {
    let ((x0, z0), part) = find(g, BiomeKey::of(&format!("minecraft:{name}")));
    let inside = |(cx, cz): Chunk| (x0..x0 + SIDE).contains(&cx) && (z0..z0 + SIDE).contains(&cz);
    let square = |out: i32| (z0 - out..z0 + SIDE + out).flat_map(move |z| (x0 - out..x0 + SIDE + out).map(move |x| (x, z)));
    let bare: HashMap<Chunk, _> = square(2).map(|(x, z)| ((x, z), (Arc::new(FeatureChunk::new(decorator.data(), &g.generate(x, z)).unwrap()), g.chunk_biomes(x, z)))).collect();
    let mut cells: Vec<(Chunk, Cell)> = Vec::new();
    for (cx, cz) in square(1) {
        let at = |i: usize| &bare[&(cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1)];
        let biome = |x: i32, y: i32, z: i32| {
            let (x, z) = (x.clamp(cx * 4 - 4, cx * 4 + 7), z.clamp(cz * 4 - 4, cz * 4 + 7));
            at((((x >> 2) - cx + 1) + ((z >> 2) - cz + 1) * 3) as usize).1.get(x, y, z)
        };
        let mut region = Region::new(decorator.data(), std::array::from_fn(|i| at(i).0.clone()), seed, 63, &biome);
        decorator.decorate(&mut region, cx, cz, (0..9).flat_map(|i| at(i).1.distinct()));
        cells.extend(region.changes_by_step().iter().map(|c| ((cx, cz), Cell { pos: (c.pos.x, c.pos.y, c.pos.z), block: block_for(&c.state.full_name()), step: c.step })));
    }

    // 每张清单自己的树：相连的原木
    let mut trees: Vec<(Chunk, Vec<Pos>)> = Vec::new();
    let mut tree_of: HashMap<(Chunk, Pos), usize> = HashMap::new();
    let mut low = 0;
    let mut logs: HashMap<Chunk, HashSet<Pos>> = HashMap::new();
    for (c, cell) in cells.iter().filter(|(_, c)| is_log(c.block)) {
        logs.entry(*c).or_default().insert(cell.pos);
    }
    for (c, mut left) in logs {
        while let Some(&start) = left.iter().next() {
            left.remove(&start);
            let (mut group, mut i) = (vec![start], 0);
            while i < group.len() {
                let (x, y, z) = group[i];
                for k in 0..27 {
                    let q = (x + k % 3 - 1, y + k / 3 % 3 - 1, z + k / 9 - 1);
                    if left.remove(&q) {
                        group.push(q);
                    }
                }
                i += 1;
            }
            group.sort_by_key(|p| (p.1, p.0, p.2));
            let tall = group.last().unwrap().1 - group[0].1 >= 2;
            let here = inside((group[0].0 >> 4, group[0].2 >> 4));
            low += (here && !tall) as usize;
            if tall {
                if here {
                    tree_of.extend(group.iter().map(|&p| ((c, p), trees.len())));
                }
                trees.push((c, group));
            }
        }
    }

    // 照 D1 叠：先按步骤，再按清单所属区块的 (z, x)
    cells.sort_by_key(|(c, cell)| (cell.step, c.1, c.0)); // 稳定排序
    let mut done: HashMap<Pos, (Chunk, BlockId)> = HashMap::new();
    let (mut blocked, mut by_log, mut hit, mut pierced) = (0, 0, HashSet::new(), HashSet::new());
    for (c, cell) in &cells {
        let old = done.get(&cell.pos).copied();
        let soft = |id: BlockId| reg().state(id).flag(flag::REPLACEABLE);
        if let Some((from, old)) = old.filter(|o| o.1 != AIR) {
            let own = is_log(cell.block).then(|| tree_of.get(&(*c, cell.pos))).flatten();
            if soft(cell.block) || !soft(old) && !reg().tag(old, "replaceable_by_trees") {
                if let Some(&t) = own {
                    blocked += 1;
                    by_log += is_log(old) as usize;
                    hit.insert(t);
                }
                continue;
            }
            if let Some(&t) = own.filter(|_| from != *c && is_leaves(old)) {
                pierced.insert(t);
            }
        }
        done.insert(cell.pos, (*c, cell.block));
    }

    let edge = |(x, _, z): Pos| [x & 15, 15 - (x & 15), z & 15, 15 - (z & 15)].into_iter().min().unwrap() as usize;
    let (mut n, mut under, mut both, mut own_under) = (0, 0, 0, 0);
    let (mut near, mut every) = ([0; 8], [0; 8]);
    for (i, (c, group)) in trees.iter().enumerate().filter(|(_, t)| inside((t.1[0].0 >> 4, t.1[0].2 >> 4))) {
        let (x, y, z) = group[0];
        n += 1;
        every[edge(group[0])] += 1;
        let above = |f: &dyn Fn(&(Chunk, BlockId), Pos) -> bool| (y + 1..y + 48).any(|y| done.get(&(x, y, z)).is_some_and(|d| f(d, (x, y, z))));
        if above(&|d, _| d.0 != *c && (is_leaves(d.1) || is_log(d.1))) {
            under += 1;
            near[edge(group[0])] += 1;
            both += pierced.contains(&i) as usize;
        }
        own_under += above(&|d, p| d.0 == *c && is_log(d.1) && tree_of.get(&(*c, p)) != Some(&i)) as usize;
    }
    format!("{seed} | {name}（{:.0}%） | {} {} | {n} | {low} | {blocked} | {} | {by_log}/{} | {under} | {both} | {own_under} | {near:?} | {every:?}", part * 100.0, x0 + SIDE / 2, z0 + SIDE / 2, hit.len(), blocked - by_log)
}
