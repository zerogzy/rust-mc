//! 数据包和模组 jar 里的结构：读要多久、有多少起点、一列多花多少、哪些东西没放
//! （openspec 变更 terrain-structures，任务 8.2）。
//!
//! 用法：`cargo run --release -p world --bin bench_structures -- <官方 jar> <数据包、模组 jar 或 +官方结构集>…`
//! （比如 `+minecraft:villages`，同模组的 `enable_structure_sets`）。
//! 只给官方 jar 时量的是没有结构集的一列（和 `bench_worldgen` 的数字比）。

use std::path::PathBuf;
use std::time::Instant;
use world::terrain_gen::Terrain;

const SEED: i64 = 12345;
/// 数起点的一片：区块 0..SIDE。
const SIDE: i32 = 64;

fn normal(jar: &std::path::Path, packs: &[PathBuf]) -> Terrain {
    use world::generator::{GeneratorContext, Registry};
    let mut r = Registry::builtin();
    let set = |p: &PathBuf| p.to_str().and_then(|s| s.strip_prefix('+')).map(|s| world::Identifier::parse(s).expect("结构集的名字不对"));
    packs.iter().filter_map(set).for_each(|s| r.enable_structure_set(s));
    let packs: Vec<_> = packs.iter().filter(|p| set(p).is_none()).cloned().map(world::PackAt::Path).collect();
    let p = r.preset("minecraft:normal").unwrap().clone();
    let c = GeneratorContext {
        seed: SEED,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(jar),
        bare: &[],
        generated: &Default::default(),
        table: None,
        biome_tags: &r.biome_tags,
        packs: &packs,
    };
    r.create(p.id, p.overworld.clone(), &c).expect("建不了原版世界")
}

fn ms(f: impl FnOnce()) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64() * 1e3
}

fn main() {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let (jar, packs) = args.split_first().expect("要给官方 jar 的路径，后面跟数据包、模组 jar 或 +官方结构集");
    // 先建一个不带包的：官方 jar 的地形数据读进来，后面量的才只是结构
    let plain = normal(jar, &[]);
    let warnings = world::log::Capture::start();
    let mut with = None;
    println!("带 {} 个包建生成器（含读结构数据）{:.0} ms", packs.len(), ms(|| with = Some(normal(jar, packs))));
    let with = with.unwrap();
    println!("再建一次 {:.0} ms", ms(|| drop(normal(jar, packs))));
    let sets = with.structure_sets();
    println!("启用的结构集 {} 个：{}", sets.len(), sets.join(" "));
    let lines = warnings.lines();
    println!("读的时候的警告 {} 条{}", lines.len(), if lines.len() > 12 { "，前 12 条：" } else { "：" });
    for w in lines.iter().take(12) {
        println!("  {w}");
    }

    // 起点
    let mut starts = Vec::new();
    let took = ms(|| {
        for cz in 0..SIDE {
            for cx in 0..SIDE {
                starts.extend(with.structure_starts(cx, cz));
            }
        }
    });
    println!("区块 0..{SIDE} 一片里起点 {} 个，算了 {took:.0} ms（含第一次读用到的模板）", starts.len());
    let mut by = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    for s in &starts {
        let e = by.entry(&s.structure).or_default();
        e.0 += 1;
        e.1 += s.pieces.len();
    }
    for (id, (n, pieces)) in &by {
        println!("  {id}：{n} 个，共 {pieces} 片");
    }
    // 起点缓存占的内存：每个起点一个头加每一片一份（片里指向模板、接口的小表另算，这里不计）
    let bytes: usize = starts.iter().map(|s| std::mem::size_of_val(&**s) + s.pieces.iter().map(std::mem::size_of_val).sum::<usize>()).sum();
    println!("这些起点在缓存里约 {:.1} KB（{} 个 16×16 区块的片）", bytes as f64 / 1024.0, (SIDE as usize / 16).pow(2));

    // 一列多花多少：同一片 16×16 列，没有包、有包但碰不到结构、起点周围
    let column = |t: &Terrain, x0: i32, z0: i32| {
        ms(|| {
            for i in 0..256 {
                drop(std::hint::black_box(t.column(x0 + i % 16, z0 + i / 16, 0)));
                drop(std::hint::black_box(t.structures(x0 + i % 16, z0 + i / 16)));
            }
        }) / 256.0
    };
    // 离所有起点都远的一片
    let far = (0..SIDE - 16)
        .flat_map(|z| (0..SIDE - 16).map(move |x| (x, z)))
        .find(|&(x, z)| starts.iter().all(|s| s.bounding_box.max.x >> 4 < x - 4 || s.bounding_box.min.x >> 4 > x + 20 || s.bounding_box.max.z >> 4 < z - 4 || s.bounding_box.min.z >> 4 > z + 20));
    if let Some((x, z)) = far {
        println!("碰不到结构的 16×16 列（西北角 {x} {z}）：没有包每列 {:.2} ms，有包每列 {:.2} ms", column(&normal(jar, &[]), x, z), column(&normal(jar, packs), x, z));
    } else {
        println!("这一片里找不到离起点都远的 16×16 列");
    }
    if let Some(s) = starts.first() {
        let (x, z) = (s.chunk.x - 8, s.chunk.z - 8);
        println!("起点 {} 周围 16×16 列（西北角 {x} {z}）：没有包每列 {:.2} ms，有包每列 {:.2} ms", s.structure, column(&normal(jar, &[]), x, z), column(&normal(jar, packs), x, z));
    }
    drop(plain);

    // 把这一片里每个结构盖到的列都生成一遍，数差别和没放的东西
    let t = normal(jar, packs);
    let (mut cells, mut mobs, mut cols) = (0usize, std::collections::BTreeMap::<String, usize>::new(), 0usize);
    let mut seen = std::collections::HashSet::new();
    for s in &starts {
        for cz in s.bounding_box.min.z >> 4..=s.bounding_box.max.z >> 4 {
            for cx in s.bounding_box.min.x >> 4..=s.bounding_box.max.x >> 4 {
                if seen.insert((cx, cz))
                    && let Some(b) = t.structures(cx, cz)
                {
                    cols += 1;
                    cells += b.blocks.len();
                    for m in b.mobs {
                        *mobs.entry(m.id).or_default() += 1;
                    }
                }
            }
        }
    }
    println!("结构盖到的 {} 列里有差别的 {cols} 列，共 {cells} 格", seen.len());
    println!("模板带的实体：{}", mobs.iter().map(|(k, n)| format!("{k}×{n}")).collect::<Vec<_>>().join(" "));
    let skipped = t.structure_skipped();
    println!("没放的东西 {} 种：", skipped.len());
    for (what, n) in skipped {
        println!("  {what}：{n}");
    }
}
