//! 规格 `openspec/specs/game-authority/spec.md`「存档不变」。
//!
//! 固定样本 `tests/data/save-authority` 是拆分之前的代码（`ee0bd5c`）写的：超平坦、生存玩家、背包里有东西、
//! 地上两样掉落物、一头牛、床的重生点、时刻带小数。用 `session::open` 建新世界、摆好、`session::close` 写出来的。
//! 那时玩家还在 `world.json` 里；现在挪到了他自己的文件（openspec 变更 player-data）。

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
    let mut before = read();
    // 饰品格归了模组（openspec 变更 curios-mod），没装时不写这两项；样本里全是空的，没丢东西
    let player = before["player"].as_object_mut().unwrap();
    for (k, empty) in [("curios", serde_json::Value::Null), ("hidden", false.into())] {
        let v = player.remove(k).unwrap_or_else(|| panic!("前提：样本里有 {k}"));
        assert!(v.as_array().unwrap().iter().all(|x| *x == empty), "前提：样本里的 {k} 全空：{v}");
    }
    // 农夫琐事2 也归了模组（openspec 变更 farmers-dislikes-mod）：动物过日子的账、说过的提示引擎不再写
    before.as_object_mut().unwrap().remove("ranch").expect("前提：样本里有说过的提示");
    before["mobs"][0].as_object_mut().unwrap().remove("care").expect("前提：样本里的牛记着饿不饿");
    // 背包也归了模组（openspec 变更 sophisticatedbackpacks-mod），世界里不再单列这两项；样本里是空的，没丢东西
    let level = before["level"].as_object_mut().unwrap();
    for k in ["backpacks", "upgrades"] {
        let v = level.remove(k).unwrap_or_else(|| panic!("前提：样本里有 {k}"));
        assert!(v.as_array().unwrap().is_empty(), "前提：样本里的 {k} 是空的：{v}");
    }
    assert_eq!(before["drops"].as_array().map(Vec::len), Some(2), "前提：样本里有两样掉落物");
    assert_eq!(before["mobs"].as_array().map(Vec::len), Some(1), "前提：样本里有一头牛");
    assert_eq!(before["time"], 13000.375, "前提：样本里的时刻带小数");
    // 装着的东西存在物品上以后没有这张表了（item-data-ownership）；样本里是空的，别的字段照旧要一样
    assert_eq!(before["level"].as_object_mut().unwrap().remove("packs"), Some(serde_json::json!([])));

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
    session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });

    // 玩家、重生点、末影箱挪到了房主的文件里；拼回原来的地方，每个字段都要和原来一样
    let (mut after, mut host) = (read(), save::testkit::host_json(&root, WORLD));
    let (b, h) = (after.as_object_mut().unwrap(), host.as_object_mut().unwrap());
    assert!(b.remove("singleplayer_uuid").is_some(), "world.json 应记着房主是谁");
    for k in ["player", "spawn_forced"] {
        assert!(!b.contains_key(k), "world.json 里不该再有 {k}");
    }
    let level = b["level"].as_object_mut().unwrap();
    for k in ["spawn", "ender"] {
        assert!(!level.contains_key(k), "world.json 的 level 里不该再有 {k}");
    }
    assert!(!before["level"]["spawn"].is_null(), "前提：样本里有床的重生点");
    let r = h.remove("respawn").expect("房主的文件里应有重生点");
    assert!(r.get("pitch").is_none(), "睡床定的重生点没有俯仰");
    level.insert("spawn".into(), serde_json::json!([r["pos"], r["yaw"]]));
    level.insert("ender".into(), h.remove("ender").expect("房主的文件里应有末影箱"));
    assert_eq!(h.remove("version"), Some(3.into()));
    b.insert("player".into(), host);
    let (a, b) = (before.as_object().unwrap(), after.as_object().unwrap());
    assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
    for k in a.keys() {
        assert_eq!(a[k], b[k], "字段 {k}");
    }
    drop(o);
    let _ = fs::remove_dir_all(&root);
}
