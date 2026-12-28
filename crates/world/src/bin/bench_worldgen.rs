//! 原版主世界生成要多久。用法：`cargo run --release -p world --bin bench_worldgen -- <官方 jar 的路径>`；
//! 再加 `spread <几个人>` 数散开的人各要多少活，加 `features` 按群系比有没有地物，加 `threads` 按线程数量吞吐，加 `far` 量远景填满，加 `crowns` 打印远景用的树冠表。
//! 模组的地物让生成慢多少在 `mods/real_earth/examples/bench_features.rs`。

use std::time::Instant;
use world::terrain_gen::Terrain;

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
        generated: &Default::default(),
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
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

/// 按线程数量生成的吞吐（openspec 变更 feature-borders，design.md D6）：森林、丛林各一片 32×32 个连着的区块，
/// 每遍新建生成器（缓存是空的），几个线程从同一个计数器领列。每种跑 3 遍取中间的。
fn threads(jar: &std::path::Path) {
    const SIDE: i32 = 32;
    let probe = normal(jar, false);
    for name in ["forest", "jungle"] {
        // 这种群系占八成以上的一片，离原点近的先要
        let mut best = ((0, 0), 0);
        'find: for r in 0..40i32 {
            for (x, z) in (-r..=r).flat_map(|x| (-r..=r).map(move |z| (x, z))).filter(|(x, z)| x.abs().max(z.abs()) == r) {
                let all = probe.surface_biomes(x * SIDE * 16 + 32, z * SIDE * 16 + 32, 64, 8, 8).unwrap();
                let n = all.iter().filter(|b| b.name() == format!("minecraft:{name}")).count();
                if n > best.1 {
                    best = ((x * SIDE, z * SIDE), n);
                }
                if n * 10 >= 64 * 8 {
                    break 'find;
                }
            }
        }
        let ((x0, z0), part) = best;
        println!("{name}：{SIDE}×{SIDE} 个区块，西北角 {x0} {z0}，这种群系占 {:.0}%", part as f64 / 64.0 * 100.0);
        let total = (SIDE * SIDE) as usize;
        for n in [1, 4, 8, 16] {
            let mut rates: Vec<f64> = (0..3).map(|_| {
                let w = normal(jar, true);
                let next = std::sync::atomic::AtomicUsize::new(0);
                let start = Instant::now();
                std::thread::scope(|s| {
                    for _ in 0..n {
                        s.spawn(|| loop {
                            let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if i >= total {
                                break;
                            }
                            drop(std::hint::black_box(w.column(x0 + i as i32 % SIDE, z0 + i as i32 / SIDE, 0)));
                        });
                    }
                });
                total as f64 / start.elapsed().as_secs_f64()
            }).collect();
            rates.sort_by(f64::total_cmp);
            println!("  {n:2} 个线程：每秒 {:.0} 列（最小 {:.0}，最大 {:.0}），合每列 {:.2} ms·线程", rates[1], rates[0], rates[2], n as f64 * 1e3 / rates[1]);
        }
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

/// 远景填满要多久（openspec 变更 far-switch）：照客户端的次序全做一遍，再一级一级单独做，看时间花在哪一级。
/// 视距 16、远景 7 级，和客户端开着远景时一样；不含往显卡传。
fn far(jar: &std::path::Path) {
    use world::lod::{LodStreamer, horizontal_log2, mesh_tile, radius};
    const BASE: f32 = 240.0;
    const LEVELS: u32 = 7;
    const AT: (f64, f64) = (-5120.0, 2496.0);
    let pools = std::sync::Arc::new(jobs::build_pools(&jobs::topology()));
    let mut all: Vec<f64> = (0..3).map(|_| {
        let mut lod = LodStreamer::new(std::sync::Arc::new(normal(jar, true)), BASE, LEVELS, pools.clone());
        let t = Instant::now();
        loop {
            lod.update(AT, (0.0, 0.0));
            lod.events.clear();
            lod.landed(|_| true);
            if lod.settled() {
                break t.elapsed().as_secs_f64();
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }).collect();
    all.sort_by(f64::total_cmp);
    println!("远景 {LEVELS} 级全部填满：{:.2} 秒（最小 {:.2}，最大 {:.2}）", all[1], all[0], all[2]);
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    for level in 1..=LEVELS {
        let w = normal(jar, true);
        let size = 16.0 * (1 << horizontal_log2(level)) as f64;
        let (inner, outer) = (radius(BASE, level - 1) as f64, radius(BASE, level) as f64);
        let tile = |v: f64| (v / size).floor() as i32;
        let around = |c: f64| tile(c - outer)..=tile(c + outer);
        let tiles: Vec<(i32, i32)> = around(AT.1).flat_map(|z| around(AT.0).map(move |x| (x, z))).filter(|&(x, z)| {
            let d = ((x as f64 + 0.5) * size - AT.0).hypot((z as f64 + 0.5) * size - AT.1);
            d >= inner && d < outer
        }).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let t = Instant::now();
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| while let Some(&(x, z)) = tiles.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    drop(std::hint::black_box(mesh_tile(&w, level, x, z, &Default::default())));
                });
            }
        });
        let secs = t.elapsed().as_secs_f64();
        println!("  第 {level} 级：{} 块，{threads} 个线程 {secs:.2} 秒，每块 {:.1} ms·线程", tiles.len(), secs * 1e3 * threads as f64 / tiles.len() as f64);
    }
}

/// 几个人散在各处时，每给出一列，各种中间结果要算几个（openspec 变更 spread-load）。数的是活不是时间，机器忙不忙都一样。
/// 视距 10、两个人隔 1200 格，和 `crowd_bench` 一样；先一起传送过去等到齐，再一起往东走 12 列，每次等到齐再走下一列。
fn spread(jar: &std::path::Path, players: i32) {
    use world::chunks::{Center, Change, ChunkStore};
    let pools = std::sync::Arc::new(jobs::build_pools(&jobs::topology()));
    let terrain = std::sync::Arc::new(normal(jar, true));
    let mut store = ChunkStore::new(terrain.clone(), 10, pools);
    let (mut before, start) = (terrain.work(), Instant::now());
    let mut run = |what: &str, steps: std::ops::Range<i32>| {
        let (mut columns, mut busy, mut slowest, mut calls) = (0, 0.0, 0f64, 0);
        let (mut most, begin) = (0, Instant::now());
        for step in steps {
            if start.elapsed().as_secs() > 60 {
                break;
            }
            let at: Vec<Center> = (0..players).map(|i| Center { col: (i % 10 * 75 + step, i / 10 * 75), speed: (0.0, 0.0) }).collect();
            loop {
                let t = Instant::now();
                store.update_all(&at);
                let ms = t.elapsed().as_secs_f64() * 1e3;
                (busy, slowest, calls) = (busy + ms, slowest.max(ms), calls + 1);
                columns += store.out.drain(..).filter(|c| matches!(c, Change::Load(..))).count();
                let full = |c: &Center| (-12..=12).all(|z: i32| (-12..=12).all(|x: i32| x * x + z * z > 144 || store.column(c.col.0 + x, c.col.1 + z).is_some()));
                if at.iter().all(full) {
                    break;
                }
                if start.elapsed().as_secs() > 60 {
                    println!("  一分钟没到齐，停在这里");
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            most = most.max(terrain.work().iter().map(|w| w.bytes).sum());
        }
        let now = terrain.work();
        println!("{players} 个人{what}：{columns} 列，{:.1} 秒；update_all 平均 {:.2} ms、最慢 {slowest:.2} ms；留着的最多 {:.0} MB", begin.elapsed().as_secs_f64(), busy / calls as f64, most as f64 / 1e6);
        for (w, b) in now.iter().zip(&before) {
            println!("  {:12} 每列算 {:.2} 个，现在留着 {} 个，每个 {:.1} KB", w.name, (w.made - b.made) as f64 / columns.max(1) as f64, w.held, w.bytes as f64 / 1e3 / w.held.max(1) as f64);
        }
        before = now;
    };
    run("传送过去", 0..1);
    run("一起走", 1..13);
}

/// 很多人散在各处、每刻有一个人走到下一列时，主线程上补列、卸列和光照要多久（openspec 变更 spread-load）。平地，不读 jar。
fn moving(players: i32) {
    use world::chunks::{Center, ChunkStore};
    let pools = std::sync::Arc::new(jobs::build_pools(&jobs::topology()));
    let terrain = std::sync::Arc::new(Terrain::flat());
    let mut lights = world::lights::Lights::new(terrain.height(), pools.clone());
    let mut store = ChunkStore::new(terrain, 10, pools);
    let mut at: Vec<(i32, i32)> = (0..players).map(|i| (i % 10 * 75, i / 10 * 75)).collect();
    let mut tick = |at: &[(i32, i32)]| {
        let t = Instant::now();
        store.update_all(&at.iter().map(|&col| Center { col, speed: (0.0, 0.0) }).collect::<Vec<_>>());
        let mid = Instant::now();
        for c in std::mem::take(&mut store.out) {
            lights.apply(&c, &store);
        }
        lights.update_all(at, &store);
        lights.out.clear();
        let done = store.columns().count() >= at.len() * 441 && lights.settled(&store);
        ((mid - t).as_secs_f64() * 1e3, mid.elapsed().as_secs_f64() * 1e3, done)
    };
    while !tick(&at).2 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let (mut stores, mut lit): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    for i in 0..300 {
        let n = at.len();
        at[i % n].0 += 1;
        let (a, b, _) = tick(&at);
        stores.push(a);
        lit.push(b);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for (what, mut v) in [("补列、卸列", stores), ("光照", lit)] {
        v.sort_by(f64::total_cmp);
        println!("{players} 个人，每刻一个人换一列，{what}：中间值 {:.2} ms，九成 {:.2} ms", v[v.len() / 2], v[v.len() * 9 / 10]);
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
            Some("threads") => threads(jar),
            Some("far") => far(jar),
            Some("spread") => spread(jar, args.get(2).and_then(|n| n.to_str()?.parse().ok()).expect("几个人")),
            Some("moving") => moving(args.get(2).and_then(|n| n.to_str()?.parse().ok()).expect("几个人")),
            Some(other) => panic!("不认识的参数 {other}：只有 crowns、features、threads、far、spread、moving"),
        };
    }
    panic!("要给官方 jar 的路径；模组地物的那一项在 `cargo run --release -p real_earth --example bench_features`");
}
