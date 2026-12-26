//! 场景测试：mod-worldgen「生成项的群系修改器」（openspec 变更 mod-worldgen，specs/mod-worldgen/spec.md，design.md D7、D8）。
//!
//! 写法：
//! - 测试模组 `rmc_test_g`（`modtest::testgen`）注册了实体类型 `critter`，没有登记群系修改器类型。每个测试用
//!   `testgen::Pack` 现场拼一个 jar，`Pack::build` 建一份（不装全局），看建出来的生成名单。
//! - 修改器的文件名每个测试各不相同：警告按"有一条含这个文件名"查，并行的测试互相不影响。
//! - "名单删空"要全局装着删空了的名单，而全局注册表一个进程只能装一次，所以在子进程里跑：父进程拼好 jar，把同一个
//!   测试二进制当子进程再跑两遍（只跑这一个测试，[`CHILD`] 标明是哪一遍，[`CHILD_DIR`] 是 jar 所在的目录）。
//!   第一遍是对照：jar 里没有修改器，同样的种子、世界、玩家位置，必须生成出动物；第二遍删掉干旱带的两种，走 2000 刻。
//!   哪些区块放一群只由种子和区块坐标定，所以第二遍一定也走到了"从空名单里挑一种"那一步，不会空跑通过。
//!
//! 场景"Waddles 的修改器不受影响"不在这里重复写：`mods/waddles/tests/integration/jar_waddles.rs` 的 `cold_band_list_gains_penguin`
//! 读真实的 0.15.0 jar，查了寒冷带是原有 5 项加企鹅权重 10、一群 1～4 只、另外四个带没有企鹅
//! （它没有查"没有关于这个修改器的警告"）。

use glam::IVec3;
use modtest::testgen::{self, Pack};
use modtest::{Flat, Game, RulesDir};
use serde_json::{Value, json};
use sim::hooks::Built;
use sim::level::View;
use sim::mob::Kind;
use sim::mob::kind::builtin_locals;
use sim::mob::types::{Band, spawns};
use std::path::Path;
use world::climate::Climate;

// ---------------- 修改器和名单 ----------------

/// `neoforge:add_spawns`：给 `biomes` 加 `spawners`（一项或一串）。
fn add_spawns(biomes: &str, spawners: Value) -> Value {
    json!({ "type": "neoforge:add_spawns", "biomes": biomes, "spawners": spawners })
}

/// `neoforge:remove_spawns`：从 `biomes` 删 `entity_types`（一个名字、一个 `#标签` 或一串名字）。
fn remove_spawns(biomes: &str, entity_types: Value) -> Value {
    json!({ "type": "neoforge:remove_spawns", "biomes": biomes, "entity_types": entity_types })
}

/// 生成项：`critter` 权重 7、一群 2～3 只（26.3 的写法）。
fn critter_spawner() -> Value {
    json!({ "type": "rmc_test_g:critter", "weight": 7, "count": { "type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 3 } })
}

/// 建出来的这一份里 `rmc_test_g:critter` 的种类。
fn critter_in(b: &Built) -> Kind {
    b.entities.iter().find(|t| t.id.to_string() == "rmc_test_g:critter").expect("rmc_test_g:critter 已注册").kind
}

/// 这个带的名单；没有改过名单（`spawns` 是 None）时就是原有的。
fn list(b: &Built, band: Band) -> Vec<(Kind, u32)> {
    b.spawns.as_ref().map_or(builtin_locals(band), |t| t.list(band)).to_vec()
}

/// 原有名单去掉 `gone`，其余的先后和权重不变。
fn builtin_without(band: Band, gone: &[Kind]) -> Vec<(Kind, u32)> {
    builtin_locals(band).iter().copied().filter(|l| !gone.contains(&l.0)).collect()
}

/// 没有一条警告提到修改器文件 `name`。
fn assert_no_warning(log: &world::log::Capture, name: &str) {
    assert!(!log.has(name), "不应有关于修改器 {name} 的警告，实际：{:?}", log.lines());
}

// mod-worldgen / 生成项的群系修改器 / 不写代码加生成项
#[test]
fn add_spawns_without_code() {
    let log = world::log::Capture::start();
    let b = Pack::new().modifier("plain_add_critter", add_spawns("#c:is_snowy", critter_spawner())).build();
    let critter = critter_in(&b);
    let t = b.spawns.as_ref().expect("修改器加了生成项，应有自然生成名单");
    let mut want = builtin_locals(Band::Cold).to_vec();
    assert_eq!(want.len(), 5, "前提：寒冷带原有 5 项");
    want.push((critter, 7));
    assert_eq!(t.list(Band::Cold), &want[..], "寒冷带的名单是原有 5 项后面多一项 critter 权重 7");
    assert_eq!(t.herd(critter), Some([2, 3]), "critter 一群 2～3 只");
    for band in [Band::Dry, Band::Cool, Band::Temperate, Band::Hot] {
        assert_eq!(t.list(band), builtin_locals(band), "{band:?} 的名单应不变");
    }
    assert_no_warning(&log, "plain_add_critter");
}

// mod-worldgen / 生成项的群系修改器 / 删掉原有的种类
#[test]
fn remove_spawns_builtin_kind() {
    for band in [Band::Cold, Band::Cool, Band::Temperate, Band::Hot] {
        assert!(builtin_locals(band).iter().any(|l| l.0 == Kind::Sheep), "前提：{band:?} 原有的名单里有绵羊");
    }
    let log = world::log::Capture::start();
    let b = Pack::new().modifier("plain_remove_sheep", remove_spawns("#minecraft:is_overworld", json!("minecraft:sheep"))).build();
    for band in Band::ALL {
        assert_eq!(list(&b, band), builtin_without(band, &[Kind::Sheep]), "{band:?} 的名单应只少了绵羊，其余各项的先后和权重不变");
    }
    assert_no_warning(&log, "plain_remove_sheep");
}

// 边角：entity_types 写 jar 里的实体类型标签（design.md D7「实体类型标签读 jar 的 tags/entity_type/」）
#[test]
fn remove_spawns_by_entity_tag() {
    // 标签里一个原有的种类、一个模组的种类（后者写成带 required 的样子）
    let tag = json!({ "values": ["minecraft:sheep", { "id": "rmc_test_g:critter", "required": false }] });
    let log = world::log::Capture::start();
    let b = Pack::new()
        .file("data/rmc_test_g/tags/entity_type/unwanted.json", serde_json::to_vec(&tag).unwrap())
        .modifier("tagged_add_critter", add_spawns("#c:is_snowy", critter_spawner()))
        .modifier("tagged_remove", remove_spawns("#minecraft:is_overworld", json!("#rmc_test_g:unwanted")))
        .build();
    let critter = critter_in(&b);
    for band in Band::ALL {
        assert_eq!(list(&b, band), builtin_without(band, &[Kind::Sheep, critter]), "{band:?} 的名单应是原有的去掉绵羊，也没有 critter");
    }
    assert_no_warning(&log, "tagged_add_critter");
    assert_no_warning(&log, "tagged_remove");
}

// 边角：先全部 ADD 再全部 REMOVE（design.md D7），和文件名的先后无关
#[test]
fn removes_run_after_all_adds() {
    let add = || add_spawns("#c:is_snowy", json!([critter_spawner()]));
    // 对照：只有加的那个文件时，寒冷带有 critter
    let only_add = Pack::new().modifier("b_add_critter", add()).build();
    let critter = critter_in(&only_add);
    assert!(list(&only_add, Band::Cold).contains(&(critter, 7)), "对照：没有删的修改器时寒冷带应有 critter 权重 7");

    // 删的文件名排在前面，加的排在后面
    let b = Pack::new().modifier("a_remove_critter", remove_spawns("#c:is_snowy", json!("rmc_test_g:critter"))).modifier("b_add_critter", add()).build();
    let critter = critter_in(&b);
    for band in Band::ALL {
        let l = list(&b, band);
        assert!(!l.iter().any(|x| x.0 == critter), "{band:?} 的名单里不应有 critter：{l:?}");
        assert_eq!(l, builtin_locals(band), "{band:?} 的名单应和原有的一样");
    }
}

// ---------------- 名单删空：子进程 ----------------

/// 子进程里的环境变量：跑哪一遍（[`KEPT`] 或 [`EMPTIED`]）。
const CHILD: &str = "RMC_TEST_WORLDGEN_SPAWNS_CHILD";
/// 子进程里的环境变量：测试 jar 所在的目录（父进程拼好，等子进程结束后删）。
const CHILD_DIR: &str = "RMC_TEST_WORLDGEN_SPAWNS_DIR";
/// 对照：没有修改器。
const KEPT: &str = "kept";
/// 干旱带的两种都删掉。
const EMPTIED: &str = "emptied";
/// 走多少刻（规格的数字）。
const TICKS: u32 = 2000;

/// 干旱带的测试世界：方块、光照照 [`Flat`]，气候换成不下雨的。
struct Dry<'a>(&'a Flat);

impl View for Dry<'_> {
    fn block(&self, p: IVec3) -> world::BlockId {
        View::block(self.0, p)
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        View::light(self.0, p)
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        View::loaded(self.0, cx, cz)
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        View::growing(self.0, cx, cz)
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        View::roof(self.0, x, z)
    }
    fn climate(&self, _x: i32, _z: i32) -> Climate {
        Climate { temp: 2.0, rain: false, lapse: 0.0, from: 0 }
    }
}

/// 在干旱带的草地上让 `Mobs` 走 [`TICKS`] 刻（真实的自然生成入口），第一次有生物时停下，返回 (第几刻, 生成的种类)；
/// 走完也没有是 None。种子固定（1），玩家不动。
fn first_spawn() -> Option<(u32, Vec<Kind>)> {
    let rules = RulesDir::new();
    let mut g = Game::new(&[], rules.path()).expect("建一局");
    g.world.grass = true;
    let dry = Dry(&g.world);
    assert_eq!(Band::of(&dry.climate(0, 0), dry.roof(0, 0)), Band::Dry, "前提：测试世界是干旱带");
    // 半径 8：少于 24 只时每 400 刻在远处补一群（半径不到 5 不补），刚进范围时放一群和后来补一群两条路都走到
    let mut env = g.env();
    env.radius = 8;
    for t in 1..=TICKS {
        g.mobs.tick(&dry, &env);
        if !g.mobs.list.is_empty() {
            return Some((t, g.mobs.list.iter().map(|m| m.kind).collect()));
        }
    }
    None
}

/// 子进程的本体：把 `dir` 里的 jar 装成全局的 jar 表和注册表，再走自然生成。
fn child(mode: &str, dir: &Path) {
    let log = world::log::Capture::start();
    let jars = modjar::Jars::scan(dir).unwrap_or_else(|e| panic!("扫测试 jar 失败：{e}"));
    assert!(jars.by_mod("rmc_test_g").is_some(), "应认出测试模组 rmc_test_g 的 jar");
    modjar::install(jars).expect("装全局模组 jar 表");
    testgen::install();
    match mode {
        KEPT => {
            let (tick, kinds) = first_spawn().expect("对照：没删时干旱带应自然生成动物，结果 2000 刻一只也没有");
            println!("对照：第 {tick} 刻生成了 {kinds:?}");
            assert!(kinds.iter().all(|k| [Kind::Coyote, Kind::Gazelle].contains(k)), "对照：干旱带生成的应是郊狼或瞪羚，实际 {kinds:?}");
        }
        EMPTIED => {
            let t = spawns().expect("删了生成项，应装上了自然生成名单");
            assert!(t.list(Band::Dry).is_empty(), "干旱带的名单应删空了，实际 {:?}", t.list(Band::Dry));
            assert_no_warning(&log, "empty_dry");
            let got = first_spawn();
            assert!(got.is_none(), "干旱带的名单删空后 {TICKS} 刻里一只也不应生成，实际（第几刻, 种类）：{got:?}");
        }
        m => panic!("不认识的子进程模式 {m}"),
    }
}

/// 把这个测试二进制当子进程再跑一遍，只跑 `test`，装 `pack` 的 jar。输出照样打出来，失败就失败。
fn run_child(test: &str, mode: &str, pack: &Pack) {
    pack.write();
    let out = std::process::Command::new(std::env::current_exe().expect("找不到测试二进制"))
        .args([format!("mod_worldgen_spawns::{test}").as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, mode)
        .env(CHILD_DIR, pack.dir())
        .output()
        .expect("跑不起子进程");
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    print!("{stdout}");
    eprint!("{stderr}");
    assert!(stdout.contains("1 passed") || stdout.contains("1 failed"), "子进程里没有跑到测试 {test}");
    assert!(out.status.success(), "测试 {test} 在子进程里（{mode}）失败了（输出见上）");
}

// mod-worldgen / 生成项的群系修改器 / 名单删空
#[test]
fn emptied_band_spawns_nothing() {
    if let Ok(mode) = std::env::var(CHILD) {
        let dir = std::env::var_os(CHILD_DIR).expect("子进程要有 jar 的目录");
        child(&mode, Path::new(&dir));
        return;
    }
    let mut dry: Vec<Kind> = builtin_locals(Band::Dry).iter().map(|l| l.0).collect();
    dry.sort_by_key(|k| k.index());
    let mut want = vec![Kind::Coyote, Kind::Gazelle];
    want.sort_by_key(|k| k.index());
    assert_eq!(dry, want, "前提：干旱带原有的就是郊狼和瞪羚");

    run_child("emptied_band_spawns_nothing", KEPT, &Pack::new());
    let remove = remove_spawns("#minecraft:is_overworld", json!(["minecraft:coyote", "minecraft:gazelle"]));
    run_child("emptied_band_spawns_nothing", EMPTIED, &Pack::new().modifier("empty_dry", remove));
}
