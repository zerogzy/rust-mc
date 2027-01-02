//! client 层的内容注册表场景测试（openspec 变更 mod-registry，specs/content-registry/spec.md）。
//!
//! 只写和存档、设置有关的三个需求：「存档写全名」「旧设置里的名字」「认不得的名字」。
//! 名字解析、别名、注册顺序等场景在 world / modtest 里测。
//!
//! 期望值一律来自规格；认不得的名字用样本 `crates/client/tests/data/save-unknown`。
//!
//! 世界目录都建在系统临时目录下的 `rmc-test-*` 里（`testkit::temp_root`），由 `Root` 守卫在测试结束
//! （包括断言失败）时删掉。保存都像游戏那样走一遍：读 → restore 进 `Inventory` / `Level` →
//! capture → `testkit::write`，不把读到的 `WorldData` 原样写回。
//! 「游戏里开了再存一样」整个走游戏里的路：`session::open` 打开、`session::close` 保存并等写盘线程写完
//! （只写 `Streamer::dirty_regions` 里的区域，和游戏一样）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 这个测试二进制不装任何模组，所以 `mcwwindows:oak_window` 是认不得的。

use crate::inventory::{Inventory, Slot, Stack};
use crate::save::testkit::{self, block_at, copy_sample, put, region_names, region_version, temp_root};
use crate::save::{self, LevelData, Loaded};
use crate::session::{self, Config, Info};
use glam::{DVec3, IVec3};
use sim::level::{BlockEntity, Falling, Level};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use world::blocks::reg;
use world::{AIR, BlockId};

// ---------------- 辅助 ----------------

/// 临时世界根目录；丢掉时整个删掉（断言失败时也删）。
struct Root(PathBuf);

impl Root {
    fn new(tag: &str) -> Self {
        Self(temp_root(tag))
    }
}

impl std::ops::Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 方块状态名 → 编号，查不到直接失败（名字来自规格或 expect.json，必须查得到）。
fn block(name: &str) -> BlockId {
    world::id_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"))
}

/// 物品名 → 背包编号，查不到直接失败。
fn item(name: &str) -> BlockId {
    reg().item(name).unwrap_or_else(|| panic!("注册表里查不到物品 {name}"))
}

fn stack(name: &str, count: u8, damage: u16) -> Stack {
    Stack { damage, ..Stack::new(item(name), count) }
}

fn world_json(root: &Path, name: &str) -> serde_json::Value {
    serde_json::from_slice(&fs::read(root.join(name).join("world.json")).unwrap()).unwrap()
}

/// 方块名表里的一项的 id 部分（去掉 `[属性…]`）。
fn id_part(n: &str) -> &str {
    n.split('[').next().unwrap()
}

/// 读出来的东西：方块改动表、玩家物品栏、方块实体和下落方块（已经 restore 进 Inventory / Level）。
struct Read {
    edits: std::collections::HashMap<(i32, i32), std::sync::Arc<world::stream::ColumnEdits>>,
    inv: Inventory,
    lv: Level,
    seed: i64,
}

/// 像游戏进世界那样读一个存档：`save::open`，玩家物品栏 restore 进 `Inventory`，`LevelData` restore 进 `Level`。
/// 读完把 `Loaded` 丢掉（放开世界目录的锁）。
fn load(root: &Path, name: &str) -> Read {
    let l: Loaded = save::open(root, name).unwrap_or_else(|e| panic!("读存档 {name} 失败：{e}"));
    let w = l.world.as_ref().expect("存档里应该有 world.json");
    let mut inv = Inventory::default();
    w.player.as_ref().expect("应有房主").restore(&mut inv);
    let mut lv = Level::new(w.seed as u64);
    w.overworld.level.restore(&mut lv, &l.edits);
    let seed = w.seed;
    let edits = l.edits.clone();
    drop(l);
    Read { edits, inv, lv, seed }
}

/// 像游戏保存那样写：从 Inventory / Level 重新 capture，组 WorldData，`testkit::write`。
fn store(root: &Path, name: &str, r: &Read) {
    let world = testkit::world(&r.inv, LevelData::capture(&r.lv, None));
    testkit::write(root, name, &r.edits, world).unwrap_or_else(|e| panic!("保存 {name} 失败：{e}"));
}

/// 方块改动表里全部格子：(列, 列内下标) → 编号，便于整体比较。
fn all_cells(r: &Read) -> BTreeMap<((i32, i32), u32), BlockId> {
    r.edits.iter().flat_map(|(&c, e)| e.iter().map(move |(&k, &id)| ((c, k), id))).collect()
}

/// 方块实体：位置 → 每一格物品。
fn entity_items(lv: &Level) -> BTreeMap<[i32; 3], Vec<Slot>> {
    lv.entities.iter().map(|(p, be)| (p.to_array(), be.items.clone())).collect()
}

/// 下落方块：(位置, 编号)。
fn falling(lv: &Level) -> Vec<([f64; 3], BlockId)> {
    lv.falling.iter().map(|f| (f.pos.to_array(), f.id)).collect()
}

/// 目录下全部文件（相对路径 → 字节）。
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(base: &Path, d: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for e in fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(base, &p, out);
            } else {
                out.insert(p.strip_prefix(base).unwrap().to_path_buf(), fs::read(&p).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(dir, dir, &mut out);
    out
}

/// 区域文件的 CRC32（和存档格式一样：IEEE 多项式，覆盖校验值之前的全部字节）。
fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

/// 读存档失败，而且存档原有的文件一个字节没变、没有多出备份或改名的坏文件（`lock` 是打开时占住世界用的，不算存档内容）。
fn assert_rejected(root: &Path, name: &str, version: &str) {
    let dir = root.join(name);
    let before = snapshot(&dir);
    let r = save::open(root, name);
    let err = match r {
        Ok(_) => panic!("版本 {version} 的存档应该读取失败"),
        Err(e) => e,
    };
    assert!(err.contains(version), "报错信息里应该含有存档的版本号 {version}：{err}");
    let mut after = snapshot(&dir);
    after.remove(Path::new("lock"));
    assert_eq!(before.keys().collect::<Vec<_>>(), after.keys().collect::<Vec<_>>(), "读取失败后存档目录里的文件变了");
    for (p, b) in &before {
        assert!(after[p] == *b, "读取失败后 {} 的内容被改动了", p.display());
    }
}

// ---------------- 存档写全名 ----------------

// content-registry / 存档写全名 / 方块名表写全名
/// 放下 `minecraft:oak_log[axis=x]` 和 `immersiveengineering:workbench` 后保存，
/// 区域文件的方块名表里有 `minecraft:oak_log[axis=x]`，有以 `immersiveengineering:workbench` 开头的一项，
/// 没有不带 `:` 的名字；存档版本是 4。
#[test]
fn 方块名表写全名() {
    let root = Root::new("cr-names");
    let mut edits = std::collections::HashMap::new();
    put(&mut edits, IVec3::new(0, 64, 0), block("minecraft:oak_log[axis=x]"));
    put(&mut edits, IVec3::new(1, 64, 0), block("immersiveengineering:workbench"));
    testkit::write(&root.0, "w", &edits, testkit::world(&Inventory::default(), LevelData::default())).unwrap();

    let names = region_names(&root.0, "w");
    assert!(names.iter().any(|n| n == "minecraft:oak_log[axis=x]"), "方块名表里应该有 minecraft:oak_log[axis=x]：{names:?}");
    assert!(names.iter().any(|n| n.starts_with("immersiveengineering:workbench")), "方块名表里应该有以 immersiveengineering:workbench 开头的一项：{names:?}");
    assert!(names.iter().all(|n| id_part(n).contains(':')), "方块名表里不该有不带 : 的名字：{names:?}");
    assert_eq!(region_version(&root.0, "w"), Some(4), "区域文件的存档版本应该是 4");
}

// content-registry / 存档写全名 / 物品写全名
/// 玩家物品栏第 0 格是 3 个 `immersiveengineering:lantern`，保存后
/// 这个玩家的文件里物品栏第 0 格的 id 是 `immersiveengineering:lantern`，数量 3；存档版本是 4。
#[test]
fn 物品写全名() {
    let root = Root::new("cr-items");
    let mut inv = Inventory::default();
    inv.items[0] = Some(stack("immersiveengineering:lantern", 3, 0));
    testkit::write(&root.0, "w", &std::collections::HashMap::new(), testkit::world(&inv, LevelData::default())).unwrap();

    let j = world_json(&root.0, "w");
    let host = testkit::host_json(&root.0, "w");
    let first = &host["items"][0];
    assert_eq!(first["id"], "immersiveengineering:lantern", "玩家文件里物品栏第 0 格：{first}");
    assert_eq!(first["count"], 3, "玩家文件里物品栏第 0 格：{first}");
    assert_eq!(j["version"], 4, "world.json 的存档版本应该是 4");
    assert_eq!(host["version"], 4, "玩家文件的存档版本应该是 4");
    assert_eq!(testkit::level_json(&root.0, "w")["version"], 4, "level.json 的存档版本应该是 4");
}

/// [`lived_in`] 里箱子的位置。
const CHEST: IVec3 = IVec3::new(3, 64, 0);

/// 改过方块、箱子里放了物品、有一个下落方块、玩家物品栏里有东西的世界。
fn lived_in() -> Read {
    let chest = CHEST;
    let mut edits = std::collections::HashMap::new();
    put(&mut edits, IVec3::new(0, 64, 0), block("minecraft:oak_log[axis=x]"));
    put(&mut edits, IVec3::new(1, 64, 0), block("minecraft:oak_stairs[facing=east,half=top]"));
    put(&mut edits, IVec3::new(2, 64, 0), block("immersiveengineering:workbench"));
    put(&mut edits, chest, block("minecraft:chest"));
    put(&mut edits, IVec3::new(5, 63, 0), AIR); // 挖掉一格地面
    put(&mut edits, IVec3::new(-20, 70, 33), block("minecraft:stone")); // 另一列

    let mut lv = Level::new(7);
    let mut items: Vec<Slot> = vec![None; 27];
    items[0] = Some(stack("immersiveengineering:lantern", 5, 0));
    items[4] = Some(stack("minecraft:stone", 1, 0));
    items[10] = Some(stack("minecraft:iron_pickaxe", 1, 7));
    items[26] = Some(stack("immersiveengineering:workbench", 2, 0));
    lv.restore(chest, sim::level::kind(block("minecraft:chest")), BlockEntity { items, ..Default::default() });
    let up = DVec3::new(6.5, 70.0, 0.5);
    lv.falling.push(Falling { pos: up, old: up, vel: DVec3::ZERO, id: block("minecraft:anvil[facing=east]"), time: 0, fall: 0.0, key: 0 });

    let mut inv = Inventory::default();
    inv.items[0] = Some(stack("immersiveengineering:lantern", 3, 0));
    inv.items[1] = Some(stack("minecraft:stone", 64, 0));
    inv.items[2] = Some(stack("minecraft:iron_pickaxe", 1, 7));
    inv.items[3] = Some(stack("immersiveengineering:workbench", 2, 0));
    inv.items[35] = Some(stack("mekanism:osmium_ore", 10, 0));
    inv.armor[0] = Some(stack("hazmat_boots", 1, 0)); // 原版没有盔甲，借防化靴（旧名字经别名查）
    inv.offhand = Some(stack("minecraft:oak_log", 16, 0));

    Read { edits, inv, lv, seed: 7 }
}

// content-registry / 存档写全名 / 写进去读回来一样
/// 世界里改过方块、箱子里放了物品、玩家物品栏里有东西，保存后重新读，
/// 每一格方块状态、每个箱子每一格的物品和数量、玩家物品栏每一格都和保存前一样。
#[test]
fn 写进去读回来一样() {
    let root = Root::new("cr-round");
    let before = lived_in();
    store(&root.0, "w", &before);
    let after = load(&root.0, "w");

    assert_eq!(all_cells(&after), all_cells(&before), "读回来的方块状态和保存前不一样");
    assert_eq!(after.lv.entities.get(&CHEST).map(|b| b.items.clone()), Some(before.lv.entities[&CHEST].items.clone()), "读回来的箱子里的物品和保存前不一样");
    assert_eq!(falling(&after.lv), falling(&before.lv), "读回来的下落方块和保存前不一样");
    assert_eq!(after.inv.items, before.inv.items, "读回来的玩家物品栏和保存前不一样");
    assert_eq!(after.inv.armor, before.inv.armor, "读回来的盔甲栏和保存前不一样");
    assert_eq!(after.inv.offhand, before.inv.offhand, "读回来的副手和保存前不一样");
}

// content-registry / 存档写全名 / 拒绝更新的存档
/// 读版本号是 5 的存档，读取失败，报错信息里含有 5，存档文件没有被改动。
/// `world.json`、主世界的 `level.json`、区域文件的版本是 5，三种各试一次。
#[test]
fn 拒绝更新的存档() {
    let root = Root::new("cr-newer");

    // world.json 版本 5
    copy_sample("save-unknown", &root.0, "json5");
    let p = root.0.join("json5/world.json");
    let mut j = world_json(&root.0, "json5");
    assert_eq!(j["version"], 4, "前提：样本是版本 4");
    j["version"] = 5.into();
    fs::write(&p, serde_json::to_vec_pretty(&j).unwrap()).unwrap();
    assert_rejected(&root.0, "json5", "5");

    // level.json 版本 5
    copy_sample("save-unknown", &root.0, "level5");
    testkit::edit_level(&root.0, "level5", |j| {
        assert_eq!(j["version"], 4, "前提：样本是版本 4");
        j["version"] = 5.into();
    });
    assert_rejected(&root.0, "level5", "5");

    // 区域文件版本 5（重新算校验值，免得被当成坏文件）
    copy_sample("save-unknown", &root.0, "region5");
    let p = testkit::overworld_dir(&root.0, "region5").join("region/r.0.0.bin");
    let mut b = fs::read(&p).unwrap();
    assert_eq!(&b[..4], b"MCSV");
    let n = b.len();
    assert_eq!(crc32(&b[..n - 4]).to_le_bytes(), b[n - 4..], "样本区域文件的校验值算法和预想的不一样");
    b[4..8].copy_from_slice(&5u32.to_le_bytes());
    let c = crc32(&b[..n - 4]);
    b[n - 4..].copy_from_slice(&c.to_le_bytes());
    fs::write(&p, &b).unwrap();
    assert_rejected(&root.0, "region5", "5");
}

/// 像游戏那样打开世界 `root/name`（`save::open` → `session::open`），什么都不改，回到标题画面
/// （`session::close`：最后保存一次，等后台写盘线程写完）。事件总线用空的模组列表建（规则目录用临时的）。
fn open_and_close(root: &Path, name: &str) {
    let rules = modtest::RulesDir::new();
    let hooks = Arc::new(sim::hooks::build(&[], &sim::hooks::Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("建事件总线失败：{e}")));
    let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
    let pools = Arc::new(jobs::build_pools(&topo));
    let options = crate::options::Options::default();
    // 视距取小值，其余照游戏里没有命令行参数时的样子（不是跑分、不指定位置和时间）
    let cfg = Config { root, view: 2, lod_levels: 1, pools, options: &options, seed: 7, preset: "minecraft:flat", settings: None, bench: false, eye: 0.0, start: None, time: None, hooks };
    let l = save::open(root, name).unwrap_or_else(|e| panic!("读存档 {name} 失败：{e}"));
    assert!(l.world.is_some(), "前提：存档里应有 world.json");
    let mut o = session::open(&cfg, Some(l), None, name).expect("打开世界");
    assert!(o.save.is_some(), "前提：这个世界应读写存档");
    session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
    assert!(o.save.is_none(), "session::close 应交还存档句柄（等写盘线程写完、放开世界目录的锁）");
}

// content-registry / 存档写全名 / 写进去读回来一样
/// 同一个场景走游戏里的路：`session::open` 打开，什么都不改，`session::close` 保存，再读一次，和第一次读到的一样。
#[test]
fn 游戏里开了再存一样() {
    let root = Root::new("cr-resave");
    store(&root.0, "w", &lived_in());
    let first = load(&root.0, "w");
    assert!(!first.edits.is_empty() && !first.lv.entities.is_empty() && !falling(&first.lv).is_empty(), "前提：有改过的方块、箱子、下落方块");
    let saved = world_json(&root.0, "w")["saved"].as_u64().expect("前提：记着第几次存档");

    open_and_close(&root.0, "w");

    assert!(world_json(&root.0, "w")["saved"].as_u64() > Some(saved), "前提：又存了一次");
    let names = region_names(&root.0, "w");
    assert!(!names.is_empty(), "保存后应该有方块名表");
    assert!(names.iter().all(|n| id_part(n).contains(':')), "方块名表里不该有不带 : 的名字：{names:?}");

    let again = load(&root.0, "w");
    assert_eq!(again.seed, first.seed);
    assert_eq!(all_cells(&again), all_cells(&first), "再读回来的方块和第一次读到的不一样");
    assert_eq!(entity_items(&again.lv), entity_items(&first.lv), "再读回来的方块实体物品和第一次读到的不一样");
    assert_eq!(again.inv.items, first.inv.items, "再读回来的玩家物品栏和第一次读到的不一样");
    assert_eq!(falling(&again.lv), falling(&first.lv), "再读回来的下落方块和第一次读到的不一样");
}

// ---------------- 旧设置里的名字 ----------------

// content-registry / 旧设置里的名字 / 旧设置里的物品名
/// JEI 的设置文件书签里有物品 `ie_lantern`，读出来书签是
/// `immersiveengineering:lantern`；再写出这份设置，书签写的是 `immersiveengineering:lantern`。
#[test]
fn 旧设置里的物品名() {
    let o = jei::Config::parse(br#"{"list":["ie_lantern"]}"#).expect("设置应该能读");
    assert_eq!(o.list, vec!["immersiveengineering:lantern".to_string()], "读出来的书签");
    let out = serde_json::to_string(&o).unwrap();
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["list"], serde_json::json!(["immersiveengineering:lantern"]), "写出来的书签：{out}");
}

// ---------------- 认不得的名字 ----------------

// content-registry / 认不得的名字 / 认不得的方块
/// 方块名表里有 `minecraft:not_a_block`，用在 (0,64,0)；(1,64,0) 是 `minecraft:stone`。
/// 读完后 (0,64,0) 是空气，(1,64,0) 是石头，日志里有一条含 `minecraft:not_a_block` 的警告。
#[test]
fn 认不得的方块() {
    let log = world::log::Capture::start();
    let root = Root::new("cr-unknown-block");
    copy_sample("save-unknown", &root.0, "w");
    let r = load(&root.0, "w");
    assert_eq!(block_at(&r.edits, IVec3::new(0, 64, 0)), Some(AIR), "(0,64,0) 应该是空气");
    assert_eq!(block_at(&r.edits, IVec3::new(1, 64, 0)), Some(block("minecraft:stone")), "(1,64,0) 应该是石头");
    assert!(log.has("minecraft:not_a_block"), "日志里应该有一条含 minecraft:not_a_block 的警告：{:?}", log.lines());
}

// content-registry / 认不得的名字 / 模组没装时它的方块
/// 存档里 (2,64,0) 是 `mcwwindows:oak_window`，这个测试不装 mcwwindows。
/// 读完那一格是空气，日志里有一条含 `mcwwindows:oak_window` 的警告。
#[test]
fn 模组没装时它的方块() {
    assert!(world::id_of("mcwwindows:oak_window").is_none(), "前提：这个测试不装 mcwwindows");
    let log = world::log::Capture::start();
    let root = Root::new("cr-missing-mod");
    copy_sample("save-unknown", &root.0, "w");
    let r = load(&root.0, "w");
    assert_eq!(block_at(&r.edits, IVec3::new(2, 64, 0)), Some(AIR), "(2,64,0) 应该是空气");
    assert!(log.has("mcwwindows:oak_window"), "日志里应该有一条含 mcwwindows:oak_window 的警告：{:?}", log.lines());
}

// content-registry / 认不得的名字 / 认不得的物品
/// 玩家物品栏第 0 格的 id 是 `rmc_test_missing:thing`，第 1 格是 1 个 `minecraft:stone`。
/// 读完后第 0 格是空的，第 1 格是 1 个石头，日志里有一条含 `rmc_test_missing:thing` 的警告。
#[test]
fn 认不得的物品() {
    let log = world::log::Capture::start();
    let root = Root::new("cr-unknown-item");
    copy_sample("save-unknown", &root.0, "w");
    let r = load(&root.0, "w");
    assert_eq!(r.inv.items[0], None, "第 0 格应该是空的");
    assert_eq!(r.inv.items[1], Some(stack("minecraft:stone", 1, 0)), "第 1 格应该是 1 个石头");
    assert!(log.has("rmc_test_missing:thing"), "日志里应该有一条含 rmc_test_missing:thing 的警告：{:?}", log.lines());
}

