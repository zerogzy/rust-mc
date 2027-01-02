//! 命令行出图（不开窗口）：
//! - `--map-bake 纬度,经度 级 宽 高 出图.png`：以出生点为中心，画 宽×高 块。
//! - `--map-world 目录`：整个世界第 9 级的 64×64 块，一块一个 png（mods/real_earth/tools/打包.py 拿去压成 mods/real_earth/data/map/world.bin）。

use crate::bake::{Baker, K, SIZE, TOP_LEVEL, Tile};
use modapi::client::cli::CliHost;
use modapi::generator::Terrain;
use modapi::serde_json;
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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

fn earth(host: &dyn CliHost, lat: f64, lon: f64, scale: f64) -> Result<Arc<Terrain>, String> {
    host.terrain("rmc:earth", &serde_json::json!({ "lat": lat, "lon": lon, "scale": scale })).map_err(|e| format!("建不了真实地球的地形（没装模组 real_earth？）：{e}"))
}

fn baker(host: &dyn CliHost, terrain: &Arc<Terrain>) -> Baker {
    Baker::new(terrain.clone(), host.map_source(terrain), host.block_textures(), Default::default())
}

pub fn map_bake(host: &dyn CliHost, a: &[String]) -> Result<(), String> {
    const USAGE: &str = "用法：--map-bake <纬度,经度 或 flat> <级> <宽> <高> <出图.png>";
    let [place, level, w, h, file] = a else { return Err(USAGE.into()) };
    let number = |s: &String| s.parse::<i32>().map_err(|_| USAGE);
    let (level, w, h) = (number(level)?, number(w)?, number(h)?);
    let terrain = match place.split_once(',') {
        Some((lat, lon)) => earth(host, lat.parse().map_err(|_| USAGE)?, lon.parse().map_err(|_| USAGE)?, 5.0)?,
        None => host.terrain("minecraft:flat", &serde_json::json!({}))?,
    };
    let b = baker(host, &terrain);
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
    host.write_png(file.as_ref(), w as u32 * SIZE as u32, h as u32 * SIZE as u32, &out.into_inner().unwrap())
}

pub fn map_world(host: &dyn CliHost, a: &[String]) -> Result<(), String> {
    let [dir] = a else { return Err("用法：--map-world <目录>".into()) };
    let dir = std::path::Path::new(dir);
    let terrain = earth(host, 0.0, 0.0, WORLD_SCALE)?;
    let b = baker(host, &terrain);
    let keys = (0..64 * 64).map(|i| (i % 64 - 32, i / 64 - 32)).collect();
    let failed = Mutex::new(Ok(()));
    bake_all(&terrain, &b, TOP_LEVEL, keys, |k, t| {
        let r = host.write_png(&dir.join(format!("{}_{}.png", k.0 + 32, k.1 + 32)), SIZE as u32, SIZE as u32, &t.px);
        if r.is_err() {
            *failed.lock().unwrap() = r;
        }
    });
    failed.into_inner().unwrap()
}
