//! client 层的内容注册表场景测试（openspec 变更 mod-registry，specs/content-registry/spec.md）。
//!
//! 只写和存档、设置有关的三个需求：「存档写全名」「旧存档能读」「认不得的名字」。
//! 名字解析、别名、注册顺序等场景在 world / modtest 里测。
//!
//! 期望值一律来自规格和 `crates/client/tests/data/` 里的样本（`save-v2/expect.json` 是改动之前的程序
//! 读版本 2 样本存档读到的结果，名字是旧写法，比较时用注册表把旧名字解析成编号再比）。
//!
//! 世界目录都建在系统临时目录下的 `rmc-test-*` 里（`testkit::temp_root`），由 `Root` 守卫在测试结束
//! （包括断言失败）时删掉。保存都像游戏那样走一遍：读 → restore 进 `Inventory` / `Level` →
//! capture → `testkit::write`，不把读到的 `WorldData` 原样写回。
//! 「旧存档再保存」整个走游戏里的路：`session::open` 打开、`session::close` 保存并等写盘线程写完
//! （只写 `Streamer::dirty_regions` 里的区域，和游戏一样）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 这个测试二进制不装任何模组，所以 `mcwwindows:oak_window` 是认不得的。

use crate::inventory::{Inventory, Slot, Stack};
use crate::save::testkit::{self, block_at, copy_sample, put, region_names, region_version, temp_root};
use crate::save::{self, LevelData, Loaded};
use crate::session::{self, Config, Info};
use glam::IVec3;
use sim::level::{BlockEntity, Level};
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
    w.level.restore(&mut lv, &l.edits);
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
/// 没有不带 `:` 的名字；存档版本是 3。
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
    assert_eq!(region_version(&root.0, "w"), Some(3), "区域文件的存档版本应该是 3");
}

// content-registry / 存档写全名 / 物品写全名
/// 玩家物品栏第 0 格是 3 个 `immersiveengineering:lantern`，保存后
/// 这个玩家的文件里物品栏第 0 格的 id 是 `immersiveengineering:lantern`，数量 3；存档版本是 3。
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
    assert_eq!(j["version"], 3, "world.json 的存档版本应该是 3");
}

// content-registry / 存档写全名 / 写进去读回来一样
/// 世界里改过方块、箱子里放了物品、玩家物品栏里有东西，保存后重新读，
/// 每一格方块状态、每个箱子每一格的物品和数量、玩家物品栏每一格都和保存前一样。
#[test]
fn 写进去读回来一样() {
    let root = Root::new("cr-round");
    let chest = IVec3::new(3, 64, 0);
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
    lv.restore(chest, sim::level::kind(block("minecraft:chest")), BlockEntity { items: items.clone(), ..Default::default() });

    let mut inv = Inventory::default();
    inv.items[0] = Some(stack("immersiveengineering:lantern", 3, 0));
    inv.items[1] = Some(stack("minecraft:stone", 64, 0));
    inv.items[2] = Some(stack("minecraft:iron_pickaxe", 1, 7));
    inv.items[3] = Some(stack("immersiveengineering:workbench", 2, 0));
    inv.items[35] = Some(stack("mekanism:osmium_ore", 10, 0));
    inv.armor[0] = Some(stack("hazmat_boots", 1, 0)); // 原版没有盔甲，借防化靴（旧名字经别名查）
    inv.offhand = Some(stack("minecraft:oak_log", 16, 0));

    let before = Read { edits, inv, lv, seed: 7 };
    store(&root.0, "w", &before);
    let after = load(&root.0, "w");

    assert_eq!(all_cells(&after), all_cells(&before), "读回来的方块状态和保存前不一样");
    assert_eq!(after.lv.entities.get(&chest).map(|b| b.items.clone()), Some(items), "读回来的箱子里的物品和保存前不一样");
    assert_eq!(after.inv.items, before.inv.items, "读回来的玩家物品栏和保存前不一样");
    assert_eq!(after.inv.armor, before.inv.armor, "读回来的盔甲栏和保存前不一样");
    assert_eq!(after.inv.offhand, before.inv.offhand, "读回来的副手和保存前不一样");
}

// content-registry / 存档写全名 / 拒绝更新的存档
/// 读版本号是 4 的存档，读取失败，报错信息里含有 4，存档文件没有被改动。
/// world.json 的版本是 4、区域文件的版本是 4，两种各试一次。
#[test]
fn 拒绝更新的存档() {
    let root = Root::new("cr-newer");

    // world.json 版本 4
    copy_sample("save-v2", &root.0, "json4");
    let p = root.0.join("json4/world.json");
    let mut j: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    j["version"] = 4.into();
    fs::write(&p, serde_json::to_vec_pretty(&j).unwrap()).unwrap();
    assert_rejected(&root.0, "json4", "4");

    // 区域文件版本 4（重新算校验值，免得被当成坏文件）
    copy_sample("save-v2", &root.0, "region4");
    let p = root.0.join("region4/regions/r.0.0.bin");
    let mut b = fs::read(&p).unwrap();
    assert_eq!(&b[..4], b"MCSV");
    let n = b.len();
    assert_eq!(crc32(&b[..n - 4]).to_le_bytes(), b[n - 4..], "样本区域文件的校验值算法和预想的不一样");
    b[4..8].copy_from_slice(&4u32.to_le_bytes());
    let c = crc32(&b[..n - 4]);
    b[n - 4..].copy_from_slice(&c.to_le_bytes());
    fs::write(&p, &b).unwrap();
    assert_rejected(&root.0, "region4", "4");
}

// ---------------- 旧存档能读 ----------------

fn expect() -> serde_json::Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/save-v2/expect.json");
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}

fn pos3(v: &serde_json::Value) -> [i32; 3] {
    let a = v.as_array().unwrap();
    [a[0].as_i64().unwrap() as i32, a[1].as_i64().unwrap() as i32, a[2].as_i64().unwrap() as i32]
}

/// expect.json 里一列物品（slot、id、count、damage）展开成 `n` 格；名字是旧写法，按注册表解析。
fn expect_slots(list: &serde_json::Value, n: usize) -> Vec<Slot> {
    let mut out = vec![None; n];
    for it in list.as_array().unwrap() {
        let slot = it["slot"].as_u64().unwrap() as usize;
        let s = stack(it["id"].as_str().unwrap(), it["count"].as_u64().unwrap() as u8, it["damage"].as_u64().unwrap() as u16);
        assert!(slot < n, "expect.json 的格子号 {slot} 超出 {n} 格");
        out[slot] = Some(s);
    }
    out
}

// content-registry / 旧存档能读 / 读版本 2 的样本存档
/// 样本记下的每一格方块状态、每个方块实体里的物品、玩家物品栏每一格
/// （以及下落方块），和改动之前的程序读到的（expect.json）一样；番茄是农夫乐事和森罗物语的，
/// 这个测试不装它们，照「认不得的名字」读成空的，日志里有警告。
#[test]
fn 读版本2的样本存档() {
    let log = world::log::Capture::start();
    let root = Root::new("cr-v2");
    copy_sample("save-v2", &root.0, "w");
    let r = load(&root.0, "w");
    let e = expect();

    for b in e["blocks"].as_array().unwrap() {
        let (p, name) = (pos3(&b["pos"]), b["name"].as_str().unwrap());
        assert_eq!(block_at(&r.edits, IVec3::from_array(p)), Some(block(name)), "{p:?} 的方块应该是 {name}");
    }

    let got = entity_items(&r.lv);
    let ents = e["block_entities"].as_array().unwrap();
    assert_eq!(got.len(), ents.len(), "方块实体的个数不对：{:?}", got.keys().collect::<Vec<_>>());
    let mut tomatoes = 0;
    for be in ents {
        let p = pos3(&be["pos"]);
        let items = got.get(&p).unwrap_or_else(|| panic!("{p:?} 应该有方块实体"));
        let (gone, kept): (Vec<_>, Vec<_>) = be["items"].as_array().unwrap().iter().cloned().partition(|i| i["id"] == "cookery_tomato");
        tomatoes += gone.len();
        assert_eq!(*items, expect_slots(&kept.into(), items.len()), "{p:?} 方块实体里的物品不对");
    }

    assert!(["farmersdelight:tomato", "kaleidoscope_cookery:tomato"].iter().all(|n| reg().item(n).is_none()), "前提：这个测试不装农夫乐事、森罗物语");
    assert_eq!(tomatoes, 1, "前提：箱子里有一格森罗物语的番茄");
    let (gone, kept): (Vec<_>, Vec<_>) = e["player_items"].as_array().unwrap().iter().cloned().partition(|i| i["id"] == "tomato" || i["id"] == "cookery_tomato");
    assert_eq!(gone.iter().map(|i| i["slot"].clone()).collect::<Vec<_>>(), [0, 4], "前提：样本里番茄在第 0 格（森罗物语）、第 4 格（农夫乐事）");
    assert_eq!(r.inv.items.to_vec(), expect_slots(&kept.into(), r.inv.items.len()), "玩家物品栏不对");
    assert!(log.has("cookery_tomato") && log.has("tomato"), "日志里应该有含 tomato 的警告：{:?}", log.lines());

    let want: Vec<([f64; 3], BlockId)> = e["falling"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let a = f["pos"].as_array().unwrap();
            ([a[0].as_f64().unwrap(), a[1].as_f64().unwrap(), a[2].as_f64().unwrap()], block(f["name"].as_str().unwrap()))
        })
        .collect();
    assert_eq!(falling(&r.lv), want, "下落方块不对");
}

/// 每个区域文件头里的存档版本（文件名 → 版本）。
fn region_versions(root: &Path, name: &str) -> BTreeMap<String, u32> {
    let dir = root.join(name).join("regions");
    fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "bin"))
        .map(|p| {
            let b = fs::read(&p).unwrap();
            (p.file_name().unwrap().to_string_lossy().to_string(), u32::from_le_bytes(b[4..8].try_into().unwrap()))
        })
        .collect()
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

// content-registry / 旧存档能读 / 旧存档再保存
/// 读版本 2 的样本存档后保存，再读一次。存档版本是 3（每个区域文件和 world.json），
/// 方块名表里没有不带 `:` 的名字；读回来的方块和物品和第一次读到的一样。
/// 保存走游戏里的路（`session::open` → `session::close`），不改任何方块：旧版本的区域文件也要重写成版本 3。
#[test]
fn 旧存档再保存() {
    let root = Root::new("cr-resave");
    copy_sample("save-v2", &root.0, "w");
    let before = region_versions(&root.0, "w");
    assert!(!before.is_empty() && before.values().all(|&v| v == 2), "前提：样本的区域文件都是版本 2：{before:?}");
    assert_eq!(world_json(&root.0, "w")["version"], 2, "前提：样本的 world.json 是版本 2");
    let first = load(&root.0, "w");

    open_and_close(&root.0, "w");

    let after = region_versions(&root.0, "w");
    assert_eq!(after.keys().collect::<Vec<_>>(), before.keys().collect::<Vec<_>>(), "保存后的区域文件应和样本的一一对应");
    for (f, v) in &after {
        assert_eq!(*v, 3, "区域文件 {f} 的存档版本应该是 3");
    }
    assert_eq!(world_json(&root.0, "w")["version"], 3, "world.json 的存档版本应该是 3");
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

// content-registry / 旧存档能读 / 旧设置里的物品名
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

