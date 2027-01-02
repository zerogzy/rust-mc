//! 场景测试：命令改过的群系随世界存盘（openspec 变更 commands-terrain，specs/commands-terrain/spec.md 的
//! 「改过的群系存进世界」，一个场景一个测试；design.md D3）。
//!
//! 约定（照 `scenario_vanilla_features.rs`）：
//! - 打开、关闭世界走 `save::open` → `session::open` / `session::close`，和游戏里同一条路；
//! - 世界是预设 `minecraft:normal`、种子 [`SEED`]；改群系直接调生成器的 `fill_biomes`（命令也是调它）；
//! - 存档都在系统临时目录的 `rmc-test-*` 里，由 [`Rig`] 丢掉时（断言失败也算）删掉；
//! - 都要读官方 jar，名字以 `jar_` 开头，找不到 jar 就失败。

use crate::gui::menu::NewWorld;
use crate::options::Options;
use crate::save::{self, testkit::{overworld_dir, temp_root}};
use crate::session::{self, Config, Info, Opened};
use glam::IVec3;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use world::terrain_gen::Terrain;

/// 世界的目录名。
const WORLD: &str = "rmc-test-world";
const SEED: i64 = 12345;
/// 改成的群系：种子算出来的主世界里没有它，看到它就是改过的。
const TO: &str = "minecraft:the_void";
/// 改的一片：两个角（都含），跨四个区块，一个坐标是负的。
const MIN: IVec3 = IVec3::new(-16, 48, 0);
const MAX: IVec3 = IVec3::new(15, 95, 31);

// ---------------- 辅助 ----------------

/// 一个临时存档根目录和打开着的世界（可能没打开），没有模组。
/// 丢掉时先等存档线程写完（释放世界目录的锁），再删掉整个根目录；断言失败时也删。
struct Rig {
    o: Option<Opened>,
    hooks: Arc<sim::hooks::Hooks>,
    pools: Arc<jobs::Pools>,
    options: Options,
    root: PathBuf,
}

impl Rig {
    fn new(tag: &str) -> Self {
        assert!(crate::paths::jar().is_some(), "找不到原版 26.3 的官方 jar，这个测试要用它");
        let topo = jobs::Topology { performance: vec![0, 1], efficiency: Vec::new(), detected: false };
        Self {
            o: None,
            hooks: Arc::new(sim::hooks::build(&[], &sim::hooks::Env::default()).expect("没有模组的事件总线应建得起来")),
            pools: Arc::new(jobs::build_pools(&topo)),
            options: Options::default(),
            root: temp_root(tag),
        }
    }

    fn open(&mut self, new: Option<&NewWorld>) {
        assert!(self.o.is_none(), "已经有打开的世界");
        let l = save::open(&self.root, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert_eq!(l.world.is_none(), new.is_some(), "前提：只有新世界还没有 world.json");
        // 这里的种子和预设跟测试里的不一样：读档时用了它就能看出来
        let cfg = Config {
            root: &self.root,
            view: 2,
            lod_levels: 1,
            pools: self.pools.clone(),
            options: &self.options,
            seed: 999,
            preset: "minecraft:flat",
            settings: None,
            bench: false,
            eye: 0.0,
            start: None,
            time: None,
            hooks: self.hooks.clone(),
        };
        let o = session::open(&cfg, Some(l), new, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert!(o.save.is_some(), "前提：这个世界应读写存档");
        assert_eq!((o.terrain.preset().as_str(), o.seed), ("minecraft:normal", SEED), "前提：打开的是那个原版世界");
        self.o = Some(o);
    }

    /// 新建原版世界并打开。
    fn create(&mut self) {
        self.open(Some(&NewWorld { name: WORLD.into(), seed: SEED, creative: true, allow_commands: true, difficulty: Default::default(), preset: "minecraft:normal".into(), settings: None }));
    }

    /// 读档打开。
    fn reopen(&mut self) {
        self.open(None);
    }

    /// 保存关闭（等写盘线程写完）。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
        assert!(self.root.join(WORLD).join("world.json").is_file(), "前提：世界存下来了");
    }

    fn terrain(&self) -> &Terrain {
        &self.o.as_ref().expect("世界没打开").terrain
    }

    /// 主世界目录里的文件。
    fn file(&self, name: &str) -> PathBuf {
        overworld_dir(&self.root, WORLD).join(name)
    }

    /// 把 [`MIN`] 到 [`MAX`] 改成 [`TO`]。
    fn edit(&self) {
        let n = self.terrain().generator().fill_biomes(MIN.to_array(), MAX.to_array(), TO, &|_| true);
        assert_eq!(n, 8 * 12 * 8, "前提：每个四分之一格都真的变了");
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(mut o) = self.o.take()
            && let Some(mut s) = o.save.take()
        {
            s.finish();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// 改的一片里面和四周的点（每 4 格一个，竖直每 8 格一个）。
fn points() -> impl Iterator<Item = IVec3> {
    let (lo, hi) = (MIN - IVec3::splat(24), MAX + IVec3::splat(24));
    (lo.y..=hi.y).step_by(8).flat_map(move |y| (lo.z..=hi.z).step_by(4).flat_map(move |z| (lo.x..=hi.x).step_by(4).map(move |x| IVec3::new(x, y, z))))
}

/// [`points`] 上现在的群系。
fn biomes(t: &Terrain) -> Vec<&'static str> {
    points().map(|p| t.biome(p.x, p.y, p.z).expect("原版世界有群系").name()).collect()
}

/// `now` 在改过的一片里是 [`TO`]，外面和 `natural`（没改过时的）一样。边界两侧不到 4 格的点有抖动，不看。
fn assert_edited(now: &[&str], natural: &[&str], what: &str) {
    let (mut inside, mut outside) = (0, 0);
    for ((p, now), was) in points().zip(now).zip(natural) {
        if p.cmpge(MIN + 4).all() && p.cmple(MAX - 4).all() {
            assert_eq!(*now, TO, "{what}：改过的 {p}");
            inside += 1;
        } else if p.cmplt(MIN - 4).any() || p.cmpgt(MAX + 4).any() {
            assert_eq!(now, was, "{what}：没改的 {p} 该和原来一样");
            outside += 1;
        }
    }
    assert!(inside > 100 && outside > 100, "前提：里面、外面都查了不少点，实际 {inside}、{outside}");
}

// ---------------- 改过的群系存进世界 ----------------

/// 能力 commands-terrain / 需求「改过的群系存进世界」/ 场景「存了再读」
///
/// 再打开以后不改、又存一次，第三次打开也还在。
#[test]
fn jar_edited_biomes_survive_reopen() {
    let mut g = Rig::new("biomes-reopen");
    g.create();
    let natural = biomes(g.terrain());
    assert!(!natural.contains(&TO), "前提：种子算出来的没有 {TO}");
    g.edit();
    let edited = biomes(g.terrain());
    assert_edited(&edited, &natural, "存之前");
    g.close();
    assert!(g.file("biomes.json").is_file(), "改过群系的世界存了 biomes.json");

    for round in ["再打开", "没再改、又存了一次以后打开"] {
        g.reopen();
        let now = biomes(g.terrain());
        assert_edited(&now, &natural, round);
        assert!(now == edited, "{round}：连边界上的点也和存之前一样");
        g.close();
    }
}

/// 能力 commands-terrain / 需求「改过的群系影响气候和颜色」：已经加载着、查过气候的区块，改完马上按新的群系算
/// （每列记着上次查到的气候，design.md D4）。
#[test]
fn jar_edited_biome_changes_climate_of_loaded_column() {
    let mut g = Rig::new("biomes-climate");
    g.create();
    let o = g.o.as_mut().expect("世界打开着");
    let start = std::time::Instant::now();
    while o.streamer.column(0, 0).is_none() {
        assert!(start.elapsed().as_secs() < 60, "区块 (0, 0) 一直没加载");
        o.streamer.update((0, 0), (0.0, 0.0));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(o.streamer.climate(8, 8).rain, "前提：原来会下雨");
    let n = o.terrain.generator().fill_biomes([0, -64, 0], [15, 319, 15], "minecraft:desert", &|_| true);
    assert!(n > 0, "前提：改成了沙漠");
    assert!(!o.streamer.climate(8, 8).rain, "改成沙漠以后不下雨");
}

/// 能力 commands-terrain / 需求「改过的群系存进世界」/ 场景「没改过不写文件」
#[test]
fn jar_untouched_world_has_no_biome_file() {
    let mut g = Rig::new("biomes-none");
    g.create();
    g.close();
    g.reopen();
    g.close();
    let names: Vec<String> = fs::read_dir(overworld_dir(&g.root, WORLD)).expect("读主世界的目录").flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(names.iter().any(|n| n == "level.json"), "前提：看的是主世界的目录，实际 {names:?}");
    assert!(!names.iter().any(|n| n.starts_with("biomes.json")), "没改过群系，不该有 biomes.json，实际 {names:?}");
}

/// 能力 commands-terrain / 需求「改过的群系存进世界」/ 场景「文件坏了」
///
/// 几种坏法：不是 JSON、不认识的版本、群系的编号超出名单、一个区块的格数大得离谱。最后再改一次，照样存得下来。
#[test]
fn jar_broken_biome_file_is_ignored() {
    let mut g = Rig::new("biomes-broken");
    g.create();
    let natural = biomes(g.terrain());
    g.edit();
    assert!(biomes(g.terrain()) != natural, "前提：改过以后不一样");
    g.close();

    let (file, backup) = (g.file("biomes.json"), g.file("biomes.json.bak"));
    assert!(file.is_file(), "前提：有 biomes.json 可以弄坏");
    let broken = [
        "这不是 JSON",
        r#"{"version": 99, "palette": ["minecraft:desert"], "chunks": {"0,0": [[1536, 0]]}}"#,
        r#"{"version": 1, "palette": ["minecraft:desert"], "chunks": {"0,0": [[1536, 7]]}}"#,
        r#"{"version": 1, "palette": ["minecraft:desert"], "chunks": {"0,0": [[4000000000, 0]]}}"#,
    ];
    for bad in broken {
        fs::write(&file, bad).expect("写坏 biomes.json");
        fs::write(&backup, bad).expect("写坏备份");
        let log = world::log::Capture::start();
        g.reopen();
        // 并行的测试也会写警告：认自己的存档目录
        assert!(log.has(&file.display().to_string()), "{bad}：该有一条警告说 biomes.json 坏了，实际 {:?}", log.lines());
        assert_eq!(g.terrain().biome_version(), 0, "{bad}：当作没改过");
        assert!(biomes(g.terrain()) == natural, "{bad}：群系照种子算");
        g.close();
    }

    g.reopen();
    g.edit();
    g.close();
    g.reopen();
    assert_edited(&biomes(g.terrain()), &natural, "坏了以后重新改、再存");
}
