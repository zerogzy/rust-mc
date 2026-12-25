//! 规格 `openspec/specs/game-authority/spec.md`「存档不变」。
//!
//! 固定样本 `tests/data/save-authority` 是拆分之前的代码（`ee0bd5c`）写的：超平坦、生存玩家、背包里有东西、
//! 地上两样掉落物、一头牛、床的重生点、时刻带小数。用 `session::open` 建新世界、摆好、`session::close` 写出来的。

use crate::options::Options;
use crate::save;
use crate::save::testkit::{copy_sample, temp_root};
use crate::session::{self, Config, Info};
use std::fs;
use std::sync::Arc;

const WORLD: &str = "authority";

// game-authority / 存档不变 / 旧存档
// game-authority / 掉落物归权威一侧 / 存档里的掉落物
#[test]
fn 旧存档读进来再存不变() {
    let root = temp_root("authority-save");
    copy_sample("save-authority", &root, WORLD);
    let read = || serde_json::from_slice::<serde_json::Value>(&fs::read(root.join(WORLD).join("world.json")).unwrap()).unwrap();
    let before = read();
    assert_eq!(before["drops"].as_array().map(Vec::len), Some(2), "前提：样本里有两样掉落物");
    assert_eq!(before["mobs"].as_array().map(Vec::len), Some(1), "前提：样本里有一头牛");
    assert_eq!(before["time"], 13000.375, "前提：样本里的时刻带小数");

    let rules = modtest::RulesDir::new();
    let hooks = Arc::new(sim::hooks::build(&[], &sim::hooks::Env { rules_dir: rules.path().to_path_buf() }).unwrap());
    let pools = Arc::new(jobs::build_pools(&jobs::Topology { performance: vec![0, 1], efficiency: Vec::new(), detected: false }));
    let options = Options::default();
    let cfg = Config { root: &root, view: 2, lod_levels: 1, pools, options: &options, seed: 1, preset: "minecraft:flat", settings: None, bench: false, eye: 0.0, start: None, time: None, hooks };
    let l = save::open(&root, WORLD).unwrap();
    let mut o = session::open(&cfg, Some(l), None, WORLD).unwrap();
    let drops: Vec<_> = o.camera.game.drops.list.iter().map(|d| (d.pos.to_array(), d.delta.to_array(), d.stack.name(), d.stack.count, d.age, d.pickup_delay)).collect();
    assert_eq!(drops, [([1.25, 64.0, 5.5], [0.1, 0.2, 0.0], "dirt", 3, 0, 10), ([-4.0, 65.5, 5.5], [0.0; 3], "diamond", 1, 1234, 40)]);
    assert_eq!(o.camera.game.time.now(), 13000.375);
    session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, earth: o.earth, bare: &o.bare });

    let after = read();
    let (a, b) = (before.as_object().unwrap(), after.as_object().unwrap());
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    for k in a.keys() {
        assert_eq!(a[k], b[k], "字段 {k}");
    }
    drop(o);
    let _ = fs::remove_dir_all(&root);
}
