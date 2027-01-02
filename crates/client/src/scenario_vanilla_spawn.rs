//! 场景测试：世界出生点记进存档、指南针指向它（openspec 变更 vanilla-spawn，specs/vanilla-terrain/spec.md）。
//!
//! 约定（照 `scenario_vanilla_features.rs`）：
//! - 打开、关闭世界走 `session::check_new` → `save::open` → `session::open` / `session::close`，和游戏里同一条路；
//! - 存档都在系统临时目录的 `rmc-test-*` 里，由 [`Rig`] 丢掉时（断言失败也算）删掉；
//! - 要读官方 jar 的测试名字以 `jar_` 开头，找不到 jar 就失败。

use crate::gui::menu::NewWorld;
use crate::options::Options;
use crate::save::{self, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use crate::things::{compass, compass_frame};
use glam::{DVec3, IVec3};
use serde_json::{Map, Value};
use sim::player::GameMode;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

/// 世界的目录名。
const WORLD: &str = "rmc-test-world";
/// 世界出生点离原点 80 格的种子（`crates/game/tests/data/vanilla_spawn.txt`）。
const SEED: i64 = 123456789;
const NORMAL: &str = "minecraft:normal";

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
    /// 用这个预设（None = 超平坦）新建世界并打开。
    fn create(tag: &str, preset: Option<&str>) -> Self {
        assert!(preset != Some(NORMAL) || crate::paths::jar().is_some(), "找不到原版 26.3 的官方 jar，这个测试要用它");
        let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
        let mut g = Self {
            o: None,
            hooks: Arc::new(sim::hooks::build(&[], &sim::hooks::Env::default()).expect("没有模组的事件总线应建得起来")),
            pools: Arc::new(jobs::build_pools(&topo)),
            options: Options::default(),
            root: temp_root(tag),
        };
        g.open(Some(&NewWorld { name: WORLD.into(), seed: SEED, creative: true, allow_commands: true, difficulty: Default::default(), preset: preset.unwrap_or("minecraft:flat").into(), settings: None }));
        g
    }

    fn open(&mut self, new: Option<&NewWorld>) {
        assert!(self.o.is_none(), "已经有打开的世界");
        if let Some(n) = new {
            session::check_new(n).unwrap_or_else(|e| panic!("新世界的地形应建得出来：{e}"));
        }
        let l = save::open(&self.root, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert_eq!(l.world.is_none(), new.is_some(), "前提：只有新世界还没有 world.json");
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
        self.o = Some(session::open(&cfg, Some(l), new, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}")));
    }

    /// 读档打开。
    fn reopen(&mut self) {
        self.open(None);
    }

    /// 保存关闭（等写盘线程写完）。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
    }

    fn game(&mut self) -> &mut ::game::Game {
        &mut self.o.as_mut().expect("世界没打开").camera.game
    }

    /// 存档里的 `world.json`（世界要先关上）。
    fn json(&self) -> Map<String, Value> {
        assert!(self.o.is_none(), "世界还开着");
        serde_json::from_slice(&fs::read(self.root.join(WORLD).join("world.json")).expect("读 world.json")).expect("解析 world.json")
    }

    fn write_json(&self, v: &Map<String, Value>) {
        fs::write(self.root.join(WORLD).join("world.json"), serde_json::to_vec_pretty(v).expect("写成 JSON")).expect("写 world.json");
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

// ---------------- 世界出生点记进存档 ----------------

/// vanilla-terrain / 世界出生点记进存档 / 存了再开
#[test]
fn jar_world_spawn_survives_reopen() {
    let mut g = Rig::create("spawn-reopen", Some(NORMAL));
    let at = g.game().world_spawn.expect("新建的原版世界应有世界出生点");
    assert!(at.with_y(0).as_dvec3().length() > 32.0, "前提：这个种子的世界出生点应不在原点附近：{at}");
    g.close();
    assert_eq!(g.json().get("world_spawn"), Some(&serde_json::json!([at.x, at.y, at.z])), "world.json 里应记着世界出生点");
    g.reopen();
    assert_eq!(g.game().world_spawn, Some(at), "再打开后世界出生点应和存之前一样");
    g.close();

    // 改成重算得不出来的值：打开后是它，说明用的是存下来的。要改刚存的这一份，和 level.json 是同一次
    let mut v = g.json();
    let other = at + IVec3::new(1000, 7, -500);
    v.insert("world_spawn".into(), serde_json::json!([other.x, other.y, other.z]));
    g.write_json(&v);
    g.reopen();
    assert_eq!(g.game().world_spawn, Some(other), "应用存下来的世界出生点，不重算");
}

/// vanilla-terrain / 世界出生点记进存档 / 旧存档
#[test]
fn jar_old_save_has_no_world_spawn() {
    let mut g = Rig::create("spawn-old", Some(NORMAL));
    let at = DVec3::new(200.5, 120.0, -300.5);
    g.game().place(at, 0.0, 0.0);
    g.close();
    let mut v = g.json();
    assert!(v.remove("world_spawn").is_some(), "前提：新存档里有 world_spawn");
    g.write_json(&v);

    g.reopen();
    let game = g.game();
    assert_eq!(game.world_spawn, None, "旧存档没有世界出生点，不现算");
    assert_eq!(game.player.pos, at, "玩家应在存档里的位置");
    assert!(game.spawned, "读档的玩家不用再找落脚的地方");
}

/// vanilla-terrain / 原版世界的世界出生点 / 没有出生区块的世界（厚平地）
#[test]
fn flat_world_has_no_world_spawn() {
    let mut g = Rig::create("spawn-flat", Some("rmc:thick_flat"));
    let game = g.game();
    assert_eq!(game.world_spawn, None, "厚平地没有世界出生点");
    let p = game.player.pos;
    assert_eq!((p.x, p.z), (0.5, 0.5), "玩家应照原来的规则从原点落地");
    assert!(!game.spawned, "玩家应等加载好再落地");
    g.close();
    let v = g.json();
    assert_eq!(v["generator"]["preset"], "rmc:thick_flat", "前提：这是厚平地");
    assert!(!v.contains_key("world_spawn"), "厚平地的 world.json 里不应有 world_spawn");
}

/// vanilla-terrain / 原版世界的世界出生点 / 超平坦
#[test]
fn vanilla_flat_world_spawn() {
    let mut g = Rig::create("spawn-vanilla-flat", None);
    assert_eq!(g.game().world_spawn, Some(IVec3::new(0, -60, 0)), "超平坦的世界出生点在出生区块 (0, 0) 的第一格、草面上");
    g.close();
    let v = g.json();
    assert_eq!(v["generator"]["preset"], "minecraft:flat", "前提：这是超平坦世界");
    assert_eq!(v["world_spawn"], serde_json::json!([0, -60, 0]), "world.json 里的世界出生点");
}

/// vanilla-terrain / 世界出生点记进存档 / 指南针
#[test]
fn compass_points_to_world_spawn() {
    // 南是 +z：原点在玩家正北，世界出生点在正南
    let at = DVec3::new(0.5, 70.0, 1000.5);
    let mut g = ::game::Game::new(at, GameMode::Creative);
    let frame = |to: DVec3, yaw: f32| compass_frame(compass(at, yaw, to));
    let origin = DVec3::new(0.5, 0.0, 0.5);
    for yaw in [0.0, 90.0, 180.0, 270.0] {
        g.world_spawn = Some(IVec3::new(0, 64, 3000));
        let now = frame(g.home(), yaw);
        assert_eq!(now, frame(at + DVec3::Z * 10.0, yaw), "朝向 {yaw}：指针应指向正南的世界出生点");
        assert_ne!(now, frame(origin, yaw), "朝向 {yaw}：指针不应指向原点");

        g.world_spawn = None;
        assert_eq!(frame(g.home(), yaw), frame(origin, yaw), "朝向 {yaw}：没有世界出生点时应指向原点");
    }
}

// ---------------- 玩家在世界出生点附近落地 ----------------

/// vanilla-terrain / 玩家在世界出生点附近落地 / 第一次进世界（只查打开时的状态：人先放在世界出生点，等加载好再落地；读档的不再落地）
#[test]
fn jar_new_world_starts_at_world_spawn() {
    let mut g = Rig::create("spawn-first", Some(NORMAL));
    let game = g.game();
    let at = game.world_spawn.expect("新建的原版世界应有世界出生点");
    assert_eq!(game.player.pos.floor().as_ivec3(), at, "玩家应在世界出生点那一格");
    assert!(!game.spawned, "新世界的玩家应等加载好再落地");
    g.close();
    g.reopen();
    assert!(g.game().spawned, "读档的玩家不用再落地");
}
