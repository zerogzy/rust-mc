//! 规格 `openspec/specs/game-authority/spec.md`「掉落物归权威一侧」里存档的那个场景。
//!
//! 世界现搭：超平坦、生存玩家、背包里有东西、地上两样掉落物、一头牛、床的重生点、时刻带小数，用 `testkit::write` 写出来，
//! 再用 `session::open` 打开、`session::close` 存一次。除了掉落物，顺带看别的每一项也不变：开一次世界不该丢东西。

use crate::inventory::Inventory;
use crate::options::Options;
use crate::save::testkit::{host_json, level_json, temp_root};
use crate::save::{self, LevelData, PlayerData, WorldData};
use crate::session::{self, Config, Info};
use glam::{DVec3, IVec3};
use sim::item::Stack;
use sim::mob::{Kind, Mobs};
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

const WORLD: &str = "authority";

/// 把那个世界写进 `root`。
fn write(root: &Path) {
    let mut p = Player::new(DVec3::new(3.5, 64.0, -2.25), GameMode::Survival);
    (p.y_rot, p.x_rot, p.vitals.health) = (45.0, 10.0, 13.0);
    let mut inv = Inventory::default();
    inv.items[0] = Stack::named("stone", 32);
    inv.items[1] = Stack::named("iron_pickaxe", 1).map(|s| Stack { damage: 7, ..s });
    let mut drops = crate::game::Drops::new();
    drops.spawn_item(DVec3::new(1.25, 64.0, 5.5), DVec3::new(0.1, 0.2, 0.0), Stack::named("dirt", 3).unwrap(), 10);
    drops.spawn_item(DVec3::new(-4.0, 65.5, 5.5), DVec3::ZERO, Stack::named("diamond", 1).unwrap(), 40);
    drops.list[1].age = 1234;
    let mut mobs = Mobs::new(7);
    mobs.spawn(Kind::Cow, DVec3::new(6.5, 64.0, 1.5), false, false);
    let level = LevelData::capture(&sim::level::Level::new(7), Some((IVec3::new(2, 64, 2), 90.0)));
    let mut w = WorldData::capture(WORLD, 7, 13000.375, PlayerData::capture(&p, &inv), &drops, level, &mobs);
    // 命令引擎什么都没有时也写这一项
    w.commands = Some(serde_json::json!({
        "random": { "salt": 0, "sequence_id": true, "states": {}, "world_seed": true },
        "schedule": [],
        "scoreboard": { "objectives": {}, "scores": {}, "slots": {} },
        "storage": {},
        "tags": {},
    }));
    save::testkit::write(root, WORLD, &HashMap::new(), w).unwrap_or_else(|e| panic!("写存档失败：{e}"));
}

/// 盘上的三份：`world.json`、主世界的 `level.json`、房主的文件。第几次存档的序号去掉，两份的要一样。
fn read(root: &Path) -> ([serde_json::Value; 3], u64) {
    let mut world: serde_json::Value = serde_json::from_slice(&fs::read(root.join(WORLD).join("world.json")).unwrap()).unwrap();
    let mut level = level_json(root, WORLD);
    let [a, b] = [&mut world, &mut level].map(|v| v.as_object_mut().unwrap().remove("saved").and_then(|n| n.as_u64()).expect("应记着第几次存档"));
    assert_eq!(a, b, "world.json 和 level.json 应是同一次存的");
    ([world, level, host_json(root, WORLD)], a)
}

// game-authority / 掉落物归权威一侧 / 存档里的掉落物
#[test]
fn 存档里的掉落物() {
    let root = temp_root("authority-save");
    write(&root);
    let (before, first) = read(&root);
    let [world, level, host] = &before;
    assert_eq!(level["drops"].as_array().map(Vec::len), Some(2), "前提：有两样掉落物");
    assert_eq!(level["mobs"].as_array().map(Vec::len), Some(1), "前提：有一头牛");
    assert_eq!(world["time"], 13000.375, "前提：时刻带小数");
    assert_eq!(host["respawn"], serde_json::json!({ "pos": [2, 64, 2], "yaw": 90.0 }), "前提：有床的重生点，睡床定的没有俯仰");
    assert!(!world["shared"].as_object().unwrap().contains_key("packs"), "装着的东西存在物品上，世界共用数据里不再写 packs");
    assert!(!level["level"].as_object().unwrap().contains_key("packs"), "维度数据里也不写 packs");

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

    let (after, second) = read(&root);
    assert!(second > first, "前提：又存了一次");
    for (what, (a, b)) in ["world.json", "level.json", "房主的文件"].into_iter().zip(before.iter().zip(&after)) {
        let (a, b) = (a.as_object().unwrap(), b.as_object().unwrap());
        assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>(), "{what} 有哪些字段");
        for k in a.keys() {
            assert_eq!(a[k], b[k], "{what} 的字段 {k}");
        }
    }
    drop(o);
    let _ = fs::remove_dir_all(&root);
}
