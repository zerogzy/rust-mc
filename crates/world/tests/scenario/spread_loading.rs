//! 场景测试：很多人散在各处时地形不反复重算（openspec 变更 spread-load，`specs/spread-loading/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。数的是算了几次，不是时间，机器忙不忙结果都一样。
//! `jar_` 开头的读本机的官方 jar。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use world::Column;
use world::chunks::{Center, Change, ChunkStore};
use world::generator::{ChunkGenerator, DimensionType, GeneratorContext, LevelStem, Registry, Work};
use world::terrain_gen::{Ground, Terrain};

type At = (i32, i32);

const VIEW: i32 = 2;

fn pools() -> Arc<jobs::Pools> {
    Arc::new(jobs::build_pools(&jobs::topology()))
}

/// 散开的 `n` 处，相邻两处隔 75 列（1200 格）。
fn apart(n: i32) -> Vec<At> {
    (0..n).map(|i| (i % 6 * 75, i / 6 * 75)).collect()
}

/// 围着 `at` 更新到要生成的列都到齐，返回一共给出了几列。
fn load(s: &mut ChunkStore, at: &[At]) -> usize {
    let centers: Vec<Center> = at.iter().map(|&col| Center { col, speed: (0.0, 0.0) }).collect();
    let r = VIEW + 2;
    let near = || (-r..=r).flat_map(|z| (-r..=r).map(move |x| (x, z))).filter(|(x, z)| x * x + z * z <= r * r);
    let (mut columns, start) = (0, Instant::now());
    loop {
        s.update_all(&centers);
        columns += s.out.drain(..).filter(|c| matches!(c, Change::Load(..))).count();
        if at.iter().all(|c| near().all(|(x, z)| s.column(c.0 + x, c.1 + z).is_some())) {
            return columns;
        }
        assert!(start.elapsed() < Duration::from_secs(120), "等 {} 处都加载完，超时", at.len());
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn vanilla() -> Terrain {
    let jar = assets::find_jar(None).expect("找不到官方 26.3 jar");
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").unwrap().clone();
    let c = GeneratorContext {
        seed: 12345,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(&jar),
        bare: &[],
        generated: &Default::default(),
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    r.create(p.id, p.overworld.clone(), &c).unwrap()
}

fn made(work: &[Work], name: &str) -> f64 {
    work.iter().find(|w| w.name == name).unwrap_or_else(|| panic!("没有 {name}")).made as f64
}

// spread-loading / 散开的人不让地形反复重算 / 二十四个人各在一处
#[test]
fn jar_work_per_column_stays_flat() {
    let count = |n: i32| {
        let terrain = Arc::new(vanilla());
        let mut s = ChunkStore::new(terrain.clone(), VIEW, pools());
        let columns = load(&mut s, &apart(n));
        (columns, terrain.work())
    };
    let ((few, one), (many, all)) = (count(2), count(24));
    assert_eq!((few, many), (2 * 49, 24 * 49), "前提：每处 49 列，互不重叠");
    for name in ["terrain", "biomes", "lists"] {
        let (a, b) = (made(&one, name) / few as f64, made(&all, name) / many as f64);
        assert!(b <= a * 1.15, "每给出一列要算的 {name}：两处 {a:.2} 个，二十四处 {b:.2} 个");
    }
}

/// 记下生成器被告知在几处加载。
struct Told(Arc<Mutex<Vec<(usize, i32)>>>);

impl ChunkGenerator for Told {
    fn column(&self, _: i32, _: i32, _: u128) -> Option<Arc<Column>> {
        None
    }
    fn grounds(&self, _: i32, _: i32, _: i32, _: usize) -> Option<Vec<Ground>> {
        None
    }
    fn crowd(&self, places: usize, radius: i32) {
        self.0.lock().unwrap().push((places, radius));
    }
}

// spread-loading / 留多少跟着人散在几处 / 聚在一起的算一处
#[test]
fn people_together_count_as_one_place() {
    let told = Arc::new(Mutex::new(Vec::new()));
    let flat = Terrain::flat();
    let stem = LevelStem { dimension: DimensionType::tall(), generator: flat.stem().generator, settings: Default::default() };
    let mut s = ChunkStore::new(Arc::new(Terrain::new(flat.preset(), stem, Box::new(Told(told.clone())))), VIEW, pools());
    let mut at = |list: &[At]| {
        s.update_all(&list.iter().map(|&col| Center { col, speed: (0.0, 0.0) }).collect::<Vec<_>>());
        std::mem::take(&mut *told.lock().unwrap())
    };
    assert_eq!(at(&[(0, 0)]), [(1, 4)]);
    assert!(at(&[(0, 0), (1, 1), (2, 3)]).is_empty(), "都在一处，不用再说");
    assert_eq!(at(&[(0, 0), (1, 1), (100, 0)]), [(2, 4)]);
    assert!(at(&[(1, 0), (1, 1), (101, 0)]).is_empty(), "走一步没换地方，不用再说");
    assert_eq!(at(&[(1, 0)]), [(1, 4)], "人走了要缩回去");
}
