//! 命令行出图（不开窗口）：
//! - `--map-bake 纬度,经度 级 宽 高 出图.png`：以出生点为中心，画 宽×高 块。
//! - `--map-world 目录`：整个世界第 9 级的 64×64 块，一块一个 png（tools/地图/打包.py 拿去压成 mods/real_earth/data/map/world.bin）。

use super::bake::{Baker, K, SIZE, TOP_LEVEL, Textures, Tile};
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use world::terrain_gen::Terrain;

/// 打包的世界图：第 9 级正好 64×64 块铺满整个世界时，一格是多少米。
pub const WORLD_SCALE: f64 = 2.0 * 20_037_508.342_789_244 / (64.0 * 256.0 * 512.0);

fn bake_all(terrain: &Terrain, b: &Baker, level: i32, keys: Vec<(i32, i32)>, done: impl Fn((i32, i32), Tile) + Sync) {
    let left = Mutex::new(keys);
    let start = Instant::now();
    let spent = AtomicUsize::new(0);
    loop {
        let todo = std::mem::take(&mut *left.lock().unwrap());
        if todo.is_empty() {
            break;
        }
        let n = todo.len();
        todo.into_par_iter().for_each(|k| {
            let t = Instant::now();
            match b.tile(level, k.0, k.1) {
                Some(tile) => {
                    spent.fetch_add(t.elapsed().as_micros() as usize, Ordering::Relaxed);
                    done(k, tile)
                }
                None => left.lock().unwrap().push(k),
            }
        });
        let rest = left.lock().unwrap().len();
        let pending = terrain.loading().map_or(0, |l| l.pending);
        println!("{:.0} 秒：这轮 {n}，剩 {rest}，还有 {pending} 个文件没下完", start.elapsed().as_secs_f32());
        if rest > 0 {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    println!("算图一共用了 {:.1} 秒（单线程累计）", spent.load(Ordering::Relaxed) as f64 / 1e6);
}

/// 命令行里有上面两个参数就出图，返回 true。
pub fn run(load: impl FnOnce() -> Textures) -> bool {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let earth = |lat: f64, lon: f64, scale: f64| {
        let settings = serde_json::json!({ "lat": lat, "lon": lon, "scale": scale });
        let made = crate::save::GeneratorData::of_preset("rmc:earth", Some(&settings)).and_then(|g| g.terrain(0, &[], &Default::default(), &[], crate::paths::jar().as_deref()));
        made.unwrap_or_else(|e| {
            eprintln!("建不了真实地球的地形（没装模组 real_earth？）：{e}");
            std::process::exit(1)
        })
    };
    match a.first().map(|s| s.as_str()) {
        Some("--map-bake") => {
            let terrain = match a[1].split_once(',') {
                Some((lat, lon)) => earth(lat.parse().unwrap(), lon.parse().unwrap(), 5.0),
                None => Arc::new(Terrain::flat()),
            };
            let [level, w, h] = [2, 3, 4].map(|i| a[i].parse::<i32>().unwrap());
            let b = Baker::new(terrain.clone(), &crate::hooks::shared(), load(),Default::default());
            let g = loop {
                if let Some(g) = terrain.grounds(0, 0, 1, 1) {
                    break g[0];
                }
                std::thread::sleep(Duration::from_millis(200));
            };
            let v = (-K * (g.top - 63) as f64 / (SIZE as f64 * (level as f64).exp2())).floor() as i32;
            let (u0, v0) = (-w / 2, v - h / 2);
            let out = Mutex::new(vec![0u8; (w * h) as usize * SIZE * SIZE * 4]);
            let row = w as usize * SIZE * 4;
            let keys = (0..w * h).map(|i| (u0 + i % w, v0 + i / w)).collect();
            bake_all(&terrain, &b, level, keys, |k, t| {
                let mut o = out.lock().unwrap();
                for y in 0..SIZE {
                    let at = ((k.1 - v0) as usize * SIZE + y) * row + (k.0 - u0) as usize * SIZE * 4;
                    o[at..at + SIZE * 4].copy_from_slice(&t.px[y * SIZE * 4..][..SIZE * 4]);
                }
            });
            assets::write_png(a[5].as_ref(), w as u32 * SIZE as u32, h as u32 * SIZE as u32, &out.lock().unwrap()).unwrap();
            true
        }
        Some("--map-world") => {
            let terrain = earth(0.0, 0.0, WORLD_SCALE);
            let b = Baker::new(terrain.clone(), &crate::hooks::shared(), load(),Default::default());
            let dir = std::path::PathBuf::from(&a[1]);
            let keys = (0..64 * 64).map(|i| (i % 64 - 32, i / 64 - 32)).collect();
            bake_all(&terrain, &b, TOP_LEVEL, keys, |k, t| assets::write_png(&dir.join(format!("{}_{}.png", k.0 + 32, k.1 + 32)), 256, 256, &t.px).unwrap());
            true
        }
        _ => false,
    }
}
