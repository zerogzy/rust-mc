//! `vanilla-saplings` 能力的场景测试（openspec 变更 trees-mod，`specs/vanilla-saplings/spec.md`）。读本机的原版 jar。
//!
//! 这里的世界没有生成器（和超平坦、厚平地一样没有原版地物可摆），所以每个场景都同时守着「超平坦也能长」。

use glam::IVec3;
use modtest::block;
use sim::level::{Level, View};
use sim::place::Edits;
use std::sync::RwLock;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use world::blocks::reg;
use world::vanilla::Plants;
use world::{AIR, BlockId, DIRT, GRASS};

/// 本机的 26.3 客户端 jar，位置照 `assets::find_jar`（sim 的测试没有依赖 assets），只认 26.3。
static PLANTS: LazyLock<Arc<Plants>> = LazyLock::new(|| {
    let dirs = [("USERPROFILE", "horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"), ("APPDATA", ".minecraft/versions/26.3/26.3.jar")];
    let list: Vec<PathBuf> = dirs.iter().filter_map(|(var, file)| Some(PathBuf::from(std::env::var_os(var)?).join(file))).collect();
    let jar = list.iter().find(|p| p.is_file()).cloned();
    Arc::new(Plants::new(Some(jar.unwrap_or_else(|| panic!("找不到官方 26.3 客户端 jar，这组测试必须有它，找过 {list:?}")))))
});

const AT: IVec3 = IVec3::new(0, 10, 0);

/// y = 9 是草地，下面是泥土。
#[derive(Default)]
struct Map(RwLock<HashMap<IVec3, BlockId>>);

impl View for Map {
    fn block(&self, p: IVec3) -> BlockId {
        let ground = match p.y {
            10.. => AIR,
            9 => GRASS,
            _ => DIRT,
        };
        self.0.read().unwrap().get(&p).copied().unwrap_or(ground)
    }
}

struct Sim {
    map: Map,
    lv: Level,
}

impl Sim {
    fn new(plants: Arc<Plants>) -> Self {
        // 先装上测试模组的注册表（同一个程序里别的测试也用它）
        let _ = block("stone");
        let mut lv = Level::new(11);
        lv.plants = plants;
        Self { map: Map::default(), lv }
    }
    fn edit<R>(&mut self, f: impl FnOnce(&mut Edits) -> R) -> R {
        let mut e = Edits::new(&self.map, &mut self.lv);
        let r = f(&mut e);
        e.flush();
        let l = e.finish();
        self.map.0.write().unwrap().extend(l.into_iter().map(|(p, id)| (IVec3::from(p), id)));
        r
    }
    fn set(&mut self, p: IVec3, name: &str) {
        self.edit(|e| e.set(p, block(name)));
    }
    /// 用 `n` 次骨粉，返回用上了几次。
    fn meal(&mut self, n: u32) -> usize {
        (0..n).filter(|_| self.edit(|e| e.bone_meal(AT, 2))).count()
    }
    fn name(&self, p: IVec3) -> &'static str {
        reg().block(self.map.block(p)).name
    }
    fn count(&self, end: &str) -> usize {
        self.map.0.read().unwrap().values().filter(|id| reg().block(**id).name.ends_with(end)).count()
    }
}

fn square() -> [IVec3; 4] {
    [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, z)| AT + IVec3::new(x, 0, z))
}

// vanilla-saplings / 树苗照原版长成树 / 单棵橡树苗
#[test]
fn single_oak() {
    let mut s = Sim::new(PLANTS.clone());
    s.set(AT, "oak_sapling");
    s.meal(40);
    assert_eq!(s.name(AT), "oak_log");
    assert!(s.count("oak_leaves") > 20, "树叶 {}", s.count("oak_leaves"));
    assert_eq!(s.count("_branch"), 0, "不应有圆枝干");
}

// vanilla-saplings / 树苗照原版长成树 / 2×2 云杉
#[test]
fn big_spruce() {
    let mut s = Sim::new(PLANTS.clone());
    square().into_iter().for_each(|p| s.set(p, "spruce_sapling"));
    s.meal(40);
    assert_eq!(square().map(|p| s.name(p)), ["spruce_log"; 4]);
}

// vanilla-saplings / 树苗照原版长成树 / 单棵深色橡树苗
#[test]
fn single_dark_oak() {
    let mut s = Sim::new(PLANTS.clone());
    s.set(AT, "dark_oak_sapling");
    assert_eq!(s.meal(40), 0, "骨粉不应用得上");
    assert_eq!(s.name(AT), "dark_oak_sapling");
    // 凑成 2×2 就能长
    square().into_iter().for_each(|p| s.set(p, "dark_oak_sapling"));
    s.meal(40);
    assert_eq!(square().map(|p| s.name(p)), ["dark_oak_log"; 4]);
}

// vanilla-saplings / 树苗照原版长成树 / 头顶被挡住
#[test]
fn blocked_above() {
    let mut s = Sim::new(PLANTS.clone());
    s.set(AT, "oak_sapling");
    s.set(AT + IVec3::Y * 2, "stone");
    assert_eq!(s.meal(40), 40, "骨粉照样用掉");
    assert_eq!((s.name(AT), s.name(AT + IVec3::Y * 2)), ("oak_sapling", "stone"));
    assert_eq!(s.count("_log") + s.count("_leaves"), 0);
}

// vanilla-saplings / 树苗照原版长成树 / 超平坦也能长（和别的几种树）
#[test]
fn every_kind_grows_without_a_generator() {
    for (sapling, log) in [
        ("birch_sapling", "birch_log"),
        ("spruce_sapling", "spruce_log"),
        ("jungle_sapling", "jungle_log"),
        ("acacia_sapling", "acacia_log"),
        ("cherry_sapling", "cherry_log"),
        ("azalea", "oak_log"),
    ] {
        let mut s = Sim::new(PLANTS.clone());
        s.set(AT, sapling);
        s.meal(60);
        assert_eq!(s.name(AT), log, "{sapling}");
    }
}

// vanilla-saplings / 没有原版 jar 时树苗不长 / 没有 jar
#[test]
fn no_jar() {
    let log = world::log::Capture::start();
    let mut s = Sim::new(Arc::new(Plants::new(None)));
    s.set(AT, "oak_sapling");
    s.meal(40);
    assert_eq!(s.name(AT), "oak_sapling");
    assert!(log.has("树苗长不成树"), "日志里应有警告：{:?}", log.lines());
}
