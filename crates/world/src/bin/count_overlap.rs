//! 数区块边界上的树：各区块各自装饰、叠的时候把被前面邻居的树冠盖住的整棵去掉（openspec 变更 feature-borders）以后，
//! 去掉了多少、留下的里还有没有长在邻居树冠底下的。只数，不改世界。
//!
//! `cargo run --release -p world --bin count_overlap -- <官方 jar 的路径>`
//!
//! 口径：
//! - 一棵树 = 装饰时一次放置的树、倒木、巨型蘑菇（`Region::plants`），树干底那一格最后是它自己写的才算。
//!   "高的" = 它写的原木上下跨 3 格以上（和 terrain-flight-frames 那次数的"树"差不多是同一批）。
//! - 只数树干底在 32×32 个区块以内的。
//! - "去掉了" 看游戏生成的列，只认别的清单解释不了的格子（见 `count` 里的说明）；写了和没写的证据都有或都没有的算"看不出"，不进后面几栏。
//!   "照规则该去掉" 是这里照 design.md D3 另算的一遍，两边对不上的单列出来。
//! - 上方 = 树干底这一列、比树干底高、48 格以内；只看挡 `OCEAN_FLOOR` 高度图的方块。

use levelgen::feature::{BlockPos, Change, Decorator, FeatureChunk, FeatureData, Region};
use levelgen::{BiomeKey, ChunkGenerator, MultiNoiseBiomeSource, WorldgenData};
use std::collections::HashMap;
use std::sync::Arc;
use world::terrain_gen::Terrain;
use world::vanilla::block_for;
use world::{Column, reg};

const SEEDS: [i64; 3] = [12345, 0, 2024];
const BIOMES: [&str; 3] = ["forest", "jungle", "taiga"];
/// 一片的边长（区块）。
const SIDE: i32 = 32;
/// 清单次序排在一个区块前面的四个邻居，和排在后面的四个。
const BEFORE: [(i32, i32); 4] = [(-1, -1), (0, -1), (1, -1), (-1, 0)];
const AFTER: [(i32, i32); 4] = [(1, 0), (-1, 1), (0, 1), (1, 1)];

type Chunk = (i32, i32);

/// 一个区块装饰出来的清单。
struct Listing {
    changes: Vec<Change>,
    plants: Vec<BlockPos>,
    /// 每一列（世界 x、z）挡高度图的格子：(y, 哪棵树写的)，从低到高。
    cover: HashMap<(i32, i32), Vec<(i32, u16)>>,
}

impl Listing {
    fn change(&self, x: i32, y: i32, z: i32) -> Option<&Change> {
        self.changes.binary_search_by_key(&(x, z, y), |c| (c.pos.x, c.pos.z, c.pos.y)).ok().map(|i| &self.changes[i])
    }
}

/// 原版主世界，和游戏里一样建。
fn normal(jar: &std::path::Path, seed: i64) -> Terrain {
    use world::generator::{GeneratorContext, Registry};
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").unwrap().clone();
    let c = GeneratorContext {
        seed: seed as u64 as _,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(jar),
        bare: &[],
        generated: &Default::default(),
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    r.create(p.id, p.overworld.clone(), &c).expect("建不了原版世界")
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
    println!(
        "种子 | 群系（占这片的几成） | 中心区块 | 树（其中高的） | 去掉了（高的） | 照规则该去掉 | 两边对不上，看不出在不在的 |留下的里上方有前面邻居的 | 留下的里上方有后面邻居的（高的） | 去掉的里挡它的树自己也被去掉的 |留下的高树被截掉的原木格 / 涉及的树 | 去掉的离区块边界 0..7 格各几棵"
    );
    let jobs: Vec<(i64, &str)> = SEEDS.iter().flat_map(|&s| BIOMES.map(|b| (s, b))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                while let Some(&(seed, biome)) = jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let settings = data.noise_settings("overworld").unwrap().without_caves().unwrap();
                    let g = ChunkGenerator::new(&data, settings, MultiNoiseBiomeSource::overworld(), seed).unwrap();
                    println!("{}", count(&decorator, &g, &normal(&jar, seed), seed, biome));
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

fn count(decorator: &Decorator, g: &ChunkGenerator, game: &Terrain, seed: i64, name: &str) -> String {
    let ((x0, z0), part) = find(g, BiomeKey::of(&format!("minecraft:{name}")));
    let inside = |(cx, cz): Chunk| (x0..x0 + SIDE).contains(&cx) && (z0..z0 + SIDE).contains(&cz);
    let square = |out: i32| (z0 - out..z0 + SIDE + out).flat_map(move |z| (x0 - out..x0 + SIDE + out).map(move |x| (x, z)));
    // 清单要到片外两圈：片里的树要看邻居的清单，邻居的树去没去掉又要看它的邻居的
    let bare: HashMap<Chunk, _> = square(3).map(|(x, z)| ((x, z), (Arc::new(FeatureChunk::new(decorator.data(), &g.generate(x, z)).unwrap()), g.chunk_biomes(x, z)))).collect();
    let mut lists: HashMap<Chunk, Listing> = HashMap::new();
    for (cx, cz) in square(2) {
        let at = |i: usize| &bare[&(cx + i as i32 % 3 - 1, cz + i as i32 / 3 - 1)];
        let biome = |x: i32, y: i32, z: i32| {
            let (x, z) = (x.clamp(cx * 4 - 4, cx * 4 + 7), z.clamp(cz * 4 - 4, cz * 4 + 7));
            at((((x >> 2) - cx + 1) + ((z >> 2) - cz + 1) * 3) as usize).1.get(x, y, z)
        };
        let mut region = Region::new(decorator.data(), std::array::from_fn(|i| at(i).0.clone()), seed, 63, &biome);
        decorator.decorate(&mut region, cx, cz, (0..9).flat_map(|i| at(i).1.distinct()));
        let changes = region.changes_by_step();
        let mut cover: HashMap<(i32, i32), Vec<(i32, u16)>> = HashMap::new();
        for c in changes.iter().filter(|c| decorator.data().blocks_motion(c.state)) {
            cover.entry((c.pos.x, c.pos.z)).or_default().push((c.pos.y, c.plant));
        }
        lists.insert((cx, cz), Listing { changes, plants: region.plants().to_vec(), cover });
    }

    // 照 design.md D3 另算一遍：哪些树该去掉
    let dropped = |a: Chunk, k: usize| -> bool {
        let p = lists[&a].plants[k];
        if (p.x >> 4, p.z >> 4) != a {
            return false;
        }
        let (x, z) = (p.x & 15, p.z & 15);
        BEFORE.iter().any(|&(dx, dz)| {
            let near = (dx != -1 || x < 8) && (dx != 1 || x >= 8) && (dz != -1 || z < 8);
            near && lists.get(&(a.0 + dx, a.1 + dz)).is_some_and(|b| b.cover.get(&(p.x, p.z)).is_some_and(|c| c.iter().any(|&(y, _)| y >= p.y)))
        })
    };

    // 多取一圈：片边上的树有原木伸到片外
    let columns: HashMap<Chunk, Arc<Column>> = square(1).map(|c| (c, game.column(c.0, c.1, 0).unwrap())).collect();
    let made = |p: BlockPos| columns[&(p.x >> 4, p.z >> 4)].get((p.x & 15) as usize, p.y, (p.z & 15) as usize);
    let is = |c: &Change| made(c.pos) == block_for(&c.state.full_name());
    let log = |c: &Change| reg().tag(block_for(&c.state.full_name()), "logs");

    let edge = |p: BlockPos| [p.x & 15, 15 - (p.x & 15), p.z & 15, 15 - (p.z & 15)].into_iter().min().unwrap() as usize;
    let (mut n, mut n_tall, mut gone, mut gone_tall, mut should, mut differ) = (0, 0, 0, 0, 0, 0);
    let (mut under_before, mut under_after, mut under_after_tall, mut nothing_above, mut cut, mut cut_trees) = (0, 0, 0, 0, 0, 0);
    let mut near = [0; 8];
    let mut unclear = 0;
    for a in square(1) {
        let list = &lists[&a];
        for (k, &p) in list.plants.iter().enumerate() {
            let id = k as u16 + 1;
            if !inside((p.x >> 4, p.z >> 4)) || !list.change(p.x, p.y, p.z).is_some_and(|c| c.plant == id) {
                continue;
            }
            let logs: Vec<&Change> = list.changes.iter().filter(|c| c.plant == id && log(c)).collect();
            let tall = logs.iter().map(|c| c.pos.y).max().zip(logs.iter().map(|c| c.pos.y).min()).is_some_and(|(hi, lo)| hi - lo >= 2);
            // 在不在看整棵，只认别的清单解释不了的格子：
            // 写了 = 有一格在游戏生成的列里是它写的方块，而别的清单没在这一格写同样的方块；
            // 没写 = 有一格不是它写的方块，而别的清单没在这一格写过东西。
            // 只看树干底不行：邻居的树正好在那一格写了同一种原木的、树叶被别的树盖掉的，都会看错
            let own: Vec<&Change> = list.changes.iter().filter(|c| c.plant == id).collect();
            let others = |c: &Change, same: bool| {
                (0..9).map(|i| (c.pos.x.div_euclid(16) + i % 3 - 1, c.pos.z.div_euclid(16) + i / 3 - 1)).filter(|&b| b != a).any(|b| {
                    lists.get(&b).and_then(|l| l.change(c.pos.x, c.pos.y, c.pos.z)).is_some_and(|o| !same || o.state.full_name() == c.state.full_name())
                })
            };
            let written = own.iter().any(|c| is(c) && !others(c, true));
            let missing = own.iter().any(|c| !is(c) && !others(c, false));
            let rule = dropped(a, k);
            n += 1;
            n_tall += tall as usize;
            should += rule as usize;
            if written == missing {
                unclear += 1;
                continue;
            }
            let here = written;
            differ += (rule == here) as usize;
            // 这一列上方 48 格以内，邻居的清单里没被去掉的树（或不是树）写的挡高度图的格子
            let above = |from: &[(i32, i32)]| {
                from.iter().any(|&(dx, dz)| {
                    let b = (a.0 + dx, a.1 + dz);
                    lists[&b].cover.get(&(p.x, p.z)).is_some_and(|c| c.iter().any(|&(y, plant)| y > p.y && y < p.y + 48 && (plant == 0 || !dropped(b, plant as usize - 1))))
                })
            };
            if here {
                under_before += above(&BEFORE) as usize;
                let after = above(&AFTER);
                under_after += after as usize;
                under_after_tall += (after && tall) as usize;
                if tall {
                    let lost = logs.iter().filter(|c| !is(c)).count();
                    cut += lost;
                    cut_trees += (lost > 0) as usize;
                }
            } else {
                gone += 1;
                gone_tall += tall as usize;
                near[edge(p)] += 1;
                // 挡它的东西（前面邻居的清单在这一列、不低于树干底的格子）还在不在：全是也被去掉的树写的，就是连带多去掉的
                let still = BEFORE.iter().any(|&(dx, dz)| {
                    let b = (a.0 + dx, a.1 + dz);
                    lists[&b].cover.get(&(p.x, p.z)).is_some_and(|c| c.iter().any(|&(y, plant)| y >= p.y && (plant == 0 || !dropped(b, plant as usize - 1))))
                });
                nothing_above += !still as usize;
            }
        }
    }
    format!(
        "{seed} | {name}（{:.0}%） | {} {} | {n}（{n_tall}） | {gone}（{gone_tall}） | {should} | {differ}，{unclear} |{under_before} | {under_after}（{under_after_tall}） | {nothing_above} | {cut} / {cut_trees} | {near:?}",
        part * 100.0,
        x0 + SIDE / 2,
        z0 + SIDE / 2
    )
}
