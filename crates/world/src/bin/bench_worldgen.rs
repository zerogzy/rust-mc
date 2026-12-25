//! 模组的地物让生成慢多少（openspec 变更 mod-worldgen，design.md D8）：地面 y = 200 的平地上生成 2000 列，
//! 分没有地物、10 种矿、10 种矿加一种自定义地物三种，各跑 5 轮取中位数，打印每列多少微秒。单线程。
//! 用法：`cargo run --release -p world --bin bench_worldgen`；后面加 `-- <官方 jar 的路径>` 是量原版主世界，
//! 再加 `features` 按群系比有没有地物，加 `crowns` 打印远景用的树冠表。

use serde_json::{Value, json};
use std::time::Instant;
use world::climate::Band;
use world::generated::Generated;
use world::terrain_gen::{Stub, Terrain};
use world::worldgen::{Builder, Feature, FeatureLookup, JsonFile, RandomSource, WorldGenLevel};

/// 在地面上立一根 4 格高的石柱。
struct Post;

impl Feature for Post {
    fn place(&self, level: &mut WorldGenLevel, _: &mut RandomSource, o: glam::IVec3) -> bool {
        let y = level.height(o.x, o.z);
        (0..4).all(|k| level.set_block(glam::IVec3::new(o.x, y + k, o.z), world::STONE))
    }
}

fn post(_: &Value, _: &FeatureLookup) -> Result<Box<dyn Feature>, String> {
    Ok(Box::new(Post))
}

fn table(ores: usize, custom: bool) -> Option<std::sync::Arc<world::worldgen::Table>> {
    let file = |id: String, json| JsonFile { at: id.clone(), id, json };
    let square = json!({"type": "minecraft:in_square"});
    let mut placed = Vec::new();
    for i in 0..ores {
        let ore = json!({"type": "minecraft:ore", "size": 9, "discard_chance_on_air_exposure": 0.0, "targets": [
            {"target": {"predicate_type": "minecraft:tag_match", "tag": "minecraft:stone_ore_replaceables"}, "state": "minecraft:gold_block"}]});
        let height = json!({"type": "minecraft:height_range", "height": {"type": "minecraft:trapezoid", "min_inclusive": {"absolute": -24}, "max_inclusive": {"absolute": 63}}});
        placed.push(file(format!("bench:ore{i}"), json!({"feature": ore, "placement": [{"type": "minecraft:count", "count": 10}, square, height]})));
    }
    if custom {
        placed.push(file("bench:post".into(), json!({"feature": {"type": "bench:post"}, "placement": [{"type": "minecraft:count", "count": 2}, square]})));
    }
    let types: [(world::Identifier, world::worldgen::FeatureCodec); 1] = [(world::Identifier::parse("bench:post").unwrap(), post)];
    let mut b = Builder::new(world::reg(), &types, &[], &placed);
    for band in Band::ALL {
        for p in &placed {
            b.add(band, 6, &p.id);
        }
    }
    b.finish()
}

/// 原版主世界，`features` = 放不放地物。
fn normal(jar: &std::path::Path, features: bool) -> Terrain {
    use world::generator::{GeneratorContext, Registry};
    let r = Registry::builtin();
    let mut p = r.preset("minecraft:normal").unwrap().clone();
    p.overworld.settings["features"] = features.into();
    let c = GeneratorContext {
        seed: 12345,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(jar),
        bare: &[],
        generated: &Generated::default(),
        table: None,
        biome_tags: &r.biome_tags,
    };
    r.create(p.id, p.overworld.clone(), &c).expect("建不了原版世界")
}

/// 地表的群系 → 整个区块都是它的区块，最多 `most` 个，离原点近的在前。
fn pure(w: &Terrain, most: usize) -> std::collections::BTreeMap<&'static str, Vec<(i32, i32)>> {
    const SIDE: i32 = 512;
    let all = w.surface_biomes(-SIDE * 32, -SIDE * 32, 64, SIDE as usize, SIDE as usize).unwrap();
    let mut points: Vec<(i32, i32, &'static str)> =
        all.iter().enumerate().map(|(i, b)| ((i as i32 % SIDE - SIDE / 2) * 4, (i as i32 / SIDE - SIDE / 2) * 4, b.name())).collect();
    points.sort_by_key(|&(x, z, _)| x * x + z * z);
    // 细长的群系（河、海滩）很难整个区块都是，试够了就算
    let mut out = std::collections::BTreeMap::<_, (usize, Vec<_>)>::new();
    for (cx, cz, b) in points {
        let (tried, list) = out.entry(b).or_default();
        if list.len() < most && *tried < most * 8 {
            *tried += 1;
            if w.surface_biomes(cx * 16, cz * 16, 4, 4, 4).unwrap().iter().all(|o| o.name() == b) {
                list.push((cx, cz));
            }
        }
    }
    out.into_iter().map(|(b, (_, list))| (b, list)).collect()
}

/// 每个群系的树冠盖住多少、多高、什么树叶最多，打印成 `world/src/vanilla/far.rs` 里那张表的样子
/// （openspec 变更 terrain-features，design.md D7）。
fn crowns(jar: &std::path::Path) {
    let w = normal(jar, true);
    let biomes: Vec<_> = pure(&w, 32).into_iter().collect();
    // 只数个数，不计时，八个线程分着算
    let next = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::Mutex::new(std::collections::BTreeMap::new());
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| {
                while let Some((biome, chunks)) = biomes.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let (mut n, mut covered, mut height) = (0, 0, 0);
                    let mut leaves = std::collections::HashMap::<_, i32>::new();
                    for &(cx, cz) in chunks {
                        let mut ground = w.grounds(cx * 16, cz * 16, 1, 16).unwrap();
                        let crowns = w.cover(cx * 16, cz * 16, 1, 16, &mut ground, &Default::default()).unwrap();
                        for (g, c) in ground.iter().zip(&crowns) {
                            n += 1;
                            if !c.is_none() {
                                covered += 1;
                                height += c.hi - g.top.max(g.water);
                                *leaves.entry(world::name_of(c.leaf)).or_default() += 1;
                            }
                        }
                    }
                    done.lock().unwrap().insert(*biome, (chunks.len(), n, covered, height, leaves));
                }
            });
        }
    });
    for (biome, (chunks, n, covered, height, leaves)) in done.into_inner().unwrap() {
        let share = covered as f32 / n.max(1) as f32;
        // 同一种树叶的各种状态合起来数
        let mut kinds = std::collections::BTreeMap::<&str, i32>::new();
        for (l, n) in &leaves {
            *kinds.entry(l.split('[').next().unwrap().trim_start_matches("minecraft:")).or_default() += n;
        }
        match kinds.iter().max_by_key(|(_, n)| **n) {
            Some((leaf, _)) if share >= 0.01 => println!("    (\"{}\", {share:.2}, {:.1}, \"{leaf}\"),", biome.trim_start_matches("minecraft:"), height as f32 / covered as f32),
            _ => println!("    // {biome}：{} 个区块，盖住 {share:.3}", chunks),
        }
    }
}

/// 按群系分开，有没有地物时一列各要多久（terrain-features 任务 4.3）。每处 8×8 个连着的区块，包括周围一圈的清单和地形。
fn features(jar: &std::path::Path) {
    let places = pure(&normal(jar, false), 3);
    for name in ["plains", "forest", "dark_forest", "taiga", "jungle", "bamboo_jungle", "swamp", "desert", "warm_ocean", "snowy_plains"] {
        let Some(at) = places.get(format!("minecraft:{name}").as_str()) else { continue };
        let ms = [false, true].map(|on| {
            let mut t: Vec<f64> = at.iter().map(|&(cx, cz)| {
                let w = normal(jar, on);
                let start = Instant::now();
                (0..64).for_each(|i| drop(std::hint::black_box(w.column(cx + i % 8, cz + i / 8, 0))));
                start.elapsed().as_secs_f64() * 1e3 / 64.0
            }).collect();
            t.sort_by(f64::total_cmp);
            t[t.len() / 2]
        });
        println!("{name}：没有地物每列 {:.2} ms，有地物 {:.2} ms", ms[0], ms[1]);
    }
}

/// 原版主世界：建一次生成器、一列、远景的一块各要多久（openspec 变更 vanilla-terrain，任务 6.2）。
fn vanilla(jar: &std::path::Path) {
    let new = || normal(jar, true);
    let ms = |f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        t.elapsed().as_secs_f64() * 1e3
    };
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        (v[v.len() / 2], v[0], v[v.len() - 1])
    };
    println!("第一次建生成器（含读 jar） {:.0} ms，再建一次 {:.0} ms", ms(&mut || drop(new())), ms(&mut || drop(new())));
    let (m, a, b) = median((0..5).map(|k| {
        let w = new();
        // 每轮换一处，连着的 16×16 列
        ms(&mut || (0..256).for_each(|i| drop(std::hint::black_box(w.column(k * 500 + i % 16, i / 16, 0))))) / 256.0
    }).collect());
    println!("每列 {m:.2} ms（最小 {a:.2}，最大 {b:.2}；五处地方，差别含地形不同）");
    let w = new();
    for step in [4, 8, 16, 32, 64] {
        let (m, a, b) = median((0..5).map(|k| ms(&mut || drop(std::hint::black_box(w.grounds(k * 5000, 0, step, 34))))).collect());
        println!("远景一块 34×34 点、每点 {step} 格：{m:.1} ms（最小 {a:.1}，最大 {b:.1}）");
    }
    for step in [1, 2, 4, 16] {
        let (m, a, b) = median((0..5).map(|k| {
            let mut g = w.grounds(k * 5000, 9000, step, 34).unwrap();
            ms(&mut || drop(std::hint::black_box(w.cover(k * 5000, 9000, step, 34, &mut g, &Default::default()))))
        }).collect());
        println!("上面的树和雪，每点 {step} 格：{m:.1} ms（最小 {a:.1}，最大 {b:.1}）");
    }
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(jar) = args.first() {
        let jar = jar.as_ref();
        return match args.get(1).and_then(|a| a.to_str()) {
            None => vanilla(jar),
            Some("crowns") => crowns(jar),
            Some("features") => features(jar),
            Some(other) => panic!("不认识的参数 {other}：只有 crowns、features"),
        };
    }
    const N: i32 = 2000;
    for (name, ores, custom) in [("没有地物", 0, false), ("10 种矿", 10, false), ("10 种矿加自定义地物", 10, true)] {
        let mut t: Vec<f64> = (0..5)
            .map(|_| {
                let w = Terrain::stub(Stub::flat(200, world::STONE, "Cfb"), table(ores, custom), &Generated::default());
                w.column(-9, -9, 0);
                let start = Instant::now();
                for i in 0..N {
                    std::hint::black_box(w.column(i % 50, i / 50, 0));
                }
                start.elapsed().as_secs_f64() * 1e6 / N as f64
            })
            .collect();
        t.sort_by(f64::total_cmp);
        println!("{name}：每列 {:.1} 微秒（最小 {:.1}，最大 {:.1}）", t[2], t[0], t[4]);
    }
}
