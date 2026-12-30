//! 真实地球搬家前后的对照（openspec 变更 earth-mod，任务 3.1）：用本机缓存的地球数据，给几个地方的列、远景、气候算哈希。
//! 缓存里没有的数据会去下载。跑法：`cargo run -p real_earth --example earth_digest`，两次的输出应一样。

use modapi::generator::{DimensionType, GeneratorContext, GeneratorRegistry, LevelStem};
use modapi::serde_json;
use std::time::{Duration, Instant};
use world::STONE;
use world::lod::{LodMesh, TopOverrides, mesh_tile};
use world::terrain_gen::Terrain;

const PLACES: [(&str, f64, f64); 4] = [("杭州", 30.25, 120.15), ("阿尔卑斯", 46.5, 8.0), ("珠峰", 27.96, 86.83), ("桂林", 24.92, 110.52)];
/// 一个地方最多等多久数据。
const LIMIT: Duration = Duration::from_secs(60);

struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Self(0xCBF2_9CE4_8422_2325)
    }

    fn add(&mut self, bytes: impl IntoIterator<Item = u8>) {
        for b in bytes {
            self.0 = (self.0 ^ b as u64).wrapping_mul(0x100_0000_01B3);
        }
    }
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(start.elapsed() < LIMIT, "{what}：等不到数据");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn meshes(h: &mut Hash, list: &[LodMesh]) {
    for m in list {
        h.add(m.origin.iter().flat_map(|v| v.to_le_bytes()));
        h.add(m.mesh.faces.iter().flat_map(|v| v.to_le_bytes()));
        h.add(m.mesh.translucent.iter().flat_map(|v| v.0.to_le_bytes()));
    }
}

fn earth(lat: f64, lon: f64) -> Terrain {
    // 几列记成“不长自然植被的”，这条路也要一样
    let stem = LevelStem { dimension: DimensionType::tall(), generator: real_earth::id(), settings: serde_json::json!({ "lat": lat, "lon": lon, "scale": 5.0 }) };
    let ctx = GeneratorContext { seed: 0, settings: &stem.settings, dimension: &stem.dimension, jar: None, bare: &[(1, 0), (2, 5)], generated: &Default::default(), table: None, biome_tags: &Default::default(), packs: &[] };
    let g = real_earth::planet::factory(&ctx, &GeneratorRegistry::builtin()).expect("设置是对的");
    Terrain::new(real_earth::id(), stem.clone(), g)
}

fn main() {
    for (name, lat, lon) in PLACES {
        let t = earth(lat, lon);
        let mut cols = Hash::new();
        let mut rest = Hash::new();
        for (cx, cz) in (0..36).map(|i| (i % 6 - 2, i / 6 - 2)) {
            for open in [0, u128::MAX] {
                let c = wait(name, || t.column(cx, cz, open));
                let height = c.height;
                cols.add(height.ys().flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4))).flat_map(|(x, y, z)| c.get(x, y, z).to_le_bytes()));
                if open == 0 {
                    let mut c = (*c).clone();
                    let put = t.unearth(&mut c, cx, cz, 0xFF);
                    cols.add(put.to_le_bytes());
                    cols.add(height.ys().take(256).flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4))).flat_map(|(x, y, z)| c.get(x, y, z).to_le_bytes()));
                }
            }
            rest.add(format!("{:?} {:?} {:?}", t.climate(cx, cz), t.nests(cx, cz), wait(name, || t.biomes(cx * 16 + 8, cz * 16 + 8))).bytes());
        }
        // 玩家改过的地表：砍了树、铺了石头
        let cut: TopOverrides = (0..4096).map(|i| ((i % 64 * 7 - 200, i / 64 * 7 - 200), (260, STONE))).collect();
        let mut far = Vec::new();
        for level in 1..=5 {
            let mut h = Hash::new();
            for over in [&TopOverrides::default(), &cut] {
                for (tx, tz) in [(0, 0), (-1, 0), (2, -3)] {
                    let (m, top) = wait(name, || mesh_tile(&t, level, tx, tz, over));
                    h.add(top.to_le_bytes());
                    meshes(&mut h, &m);
                }
            }
            far.push(format!("{:016x}", h.0));
        }
        for step in [16, 256] {
            rest.add(format!("{:?}", wait(name, || t.sketch(-512, -512, step, 32))).bytes());
        }
        let (origin, tints) = world::tint::build(&t, 0.0, 0.0).expect("真实地球有颜色图");
        let mut tint = Hash::new();
        tint.add(origin.iter().flat_map(|v| v.to_le_bytes()));
        tint.add(tints.iter().flatten().flat_map(|v| v.to_le_bytes()));
        println!("{name} 列 {:016x} 气候等 {:016x} 颜色图 {:016x} 远景 {}", cols.0, rest.0, tint.0, far.join(" "));
    }
}
