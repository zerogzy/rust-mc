//! 场景测试：mod-loot 的需求「全局战利品修改器」（openspec 变更 mod-recipes-loot，specs/mod-loot/spec.md，design.md D8）。
//!
//! 单独成一个程序：全局模组 jar 表和规则表一个进程只能装一次，这里要装自己拼的 jar（给牛加钻石）和本文件的 `rmc_test_c`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景；标「补充」的守需求正文里没有单独场景的话。
//!
//! 约定：
//! - 测试模组 [`TEST_C`]（`rmc_test_c`）登记三个修改器种类：`double`（每堆数量乘 2）、`add_one`（每堆数量加 1）、`boom`（panic）。
//! - 方块的场景各自拼一个假 jar，用 `rules::build_with` 建自己的规则表（[`rules_of`]），互不影响。
//! - 「原有生物」走游戏流程，读全局 `rules()`：全局 jar 表在 [`setup`] 里装一次，里面只有给牛加钻石的修改器。
//! - 日志按"有一条含某个字符串"断言；别的测试并行写的警告也会收到，所以查日志的测试用只有自己用的修改器名字。
//! - 修改器 json 的文件名特意让"按 id 排"和"按 priority 排"的结果不同。

use glam::DVec3;
use modtest::modjar::{self, Jars};
use modtest::{Game, RulesDir};
use serde_json::{Value, json};
use sim::hooks::{Env, ModDef, Registrar};
use sim::item::Stack;
use sim::loot::{LootCx, LootModifier};
use sim::mob::Kind;
use sim::rules::{Loot, Rules, build_with, rules};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use world::log::Capture;
use world::{AIR, BlockId};

// ---------------- 测试模组 rmc_test_c ----------------

static TEST_C: ModDef = ModDef { id: "rmc_test_c", deps: &[], init: init_c };

/// 每堆数量乘 2。
struct Double;

impl LootModifier for Double {
    fn apply(&self, mut loot: Vec<Stack>, _cx: &mut LootCx) -> Vec<Stack> {
        for s in &mut loot {
            s.count *= 2;
        }
        loot
    }
}

/// 每堆数量加 1。
struct AddOne;

impl LootModifier for AddOne {
    fn apply(&self, mut loot: Vec<Stack>, _cx: &mut LootCx) -> Vec<Stack> {
        for s in &mut loot {
            s.count += 1;
        }
        loot
    }
}

/// 总是 panic。
struct Boom;

impl LootModifier for Boom {
    fn apply(&self, _loot: Vec<Stack>, _cx: &mut LootCx) -> Vec<Stack> {
        panic!("rmc-test 修改器故意 panic");
    }
}

fn init_c(r: &mut Registrar) {
    r.loot_modifier("double", |_json, _cx| Ok(Double));
    r.loot_modifier("add_one", |_json, _cx| Ok(AddOne));
    r.loot_modifier("boom", |_json, _cx| Ok(Boom));
}

// ---------------- 辅助 ----------------

/// 系统临时目录下的 `rmc-test-<进程号>-<序号>-<名字>`，丢掉时连同里面的文件删掉。
struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{n}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 在 `dir` 里拼一个 modId 为 `rmc_test_c` 的假 jar 并扫出来。`files` 是（`data/rmc_test_c/` 下的路径，内容）。
fn fake_jar(dir: &Path, files: &[(&str, Value)]) -> Jars {
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_c\"\nversion=\"1.0\"\n";
    let f = std::fs::File::create(dir.join("rmc-test-c.jar")).expect("建假 jar");
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("META-INF/neoforge.mods.toml", opt).expect("写 zip 条目");
    z.write_all(toml.as_bytes()).expect("写 zip 条目");
    for (path, json) in files {
        z.start_file(format!("data/rmc_test_c/{path}"), opt).expect("写 zip 条目");
        z.write_all(json.to_string().as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let j = Jars::scan(dir).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(j.by_mod("rmc_test_c").is_some(), "应认出假模组 rmc_test_c");
    j
}

/// 条件：正在掷的表是 `table`。
fn on_table(table: &str) -> Value {
    json!({"type": "neoforge:loot_table_id", "loot_table_id": table})
}

/// 对泥土表起作用、不写 `priority` 的修改器。
fn on_dirt(kind: &str) -> Value {
    json!({"type": kind, "condition": on_table("minecraft:blocks/dirt")})
}

/// 对泥土表起作用、写明 `priority` 的修改器。
fn on_dirt_at(kind: &str, priority: i32) -> Value {
    json!({"type": kind, "condition": on_table("minecraft:blocks/dirt"), "priority": priority})
}

/// 掉 `count` 个 `item` 的表。
fn table_of(item: &str, count: u32) -> Value {
    json!({
        "pools": [{
            "rolls": 1,
            "entries": [{"type": "minecraft:item", "name": item, "modifier": {"type": "minecraft:set_count", "count": count}}]
        }]
    })
}

/// 装全局的 jar 表、注册表和测试模组，建好全局规则表（一个测试二进制只装一次）。每个测试最先调。
fn setup() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let dir = Temp::new("global");
        let jars = fake_jar(
            dir.path(),
            &[
                (
                    "loot_modifiers/cow_gem.json",
                    json!({"type": "neoforge:add_table", "table": "rmc_test_c:gem", "condition": on_table("minecraft:entities/cow")}),
                ),
                ("loot_table/gem.json", table_of("minecraft:diamond", 1)),
            ],
        );
        modjar::install(jars).unwrap_or_else(|e| panic!("装不上全局 jar 表：{e}"));
        modtest::install_test_mods_with(&[&TEST_C]);
        // 趁临时目录还在，把全局规则表建好
        rules();
    });
}

/// 用这些文件拼假 jar，带上 [`TEST_C`] 登记的种类建一份自己的规则表。
fn rules_of(files: &[(&str, Value)]) -> Rules {
    setup();
    let dir = Temp::new("modifiers");
    let jars = fake_jar(dir.path(), files);
    let env = RulesDir::new();
    let hooks = sim::hooks::build(&[&TEST_C], &Env { rules_dir: env.path().to_path_buf() }).unwrap_or_else(|e| panic!("启动应成功：{e}"));
    build_with(&jars, &hooks.data_types())
}

/// 空手挖掉 `block`，掉出来的每一堆：(物品名, 个数)，按名字排。
fn dig(rules: &Rules, block: &str) -> Vec<(&'static str, u8)> {
    let block: BlockId = world::reg().default_of(block).unwrap_or_else(|| panic!("注册表里查不到方块 {block}"));
    let above = |_: i32| AIR;
    let mut random = || 0.5;
    let mut out: Vec<_> = rules.drops(Loot { block, tool: None, above: &above, random: &mut random }).iter().map(|s| (s.name(), s.count)).collect();
    out.sort();
    out
}

/// 期望的掉落，写成和 [`dig`] 一样的样子。
fn want(items: &[(&str, u8)]) -> Vec<(&'static str, u8)> {
    let mut out: Vec<_> = items.iter().map(|&(n, k)| (modtest::stack(n, k).name(), k)).collect();
    out.sort();
    out
}

/// 列表里 `item` 一共几个。
fn count(drops: &[Stack], item: &str) -> u32 {
    let id = modtest::stack(item, 1).id;
    drops.iter().filter(|s| s.id == id).map(|s| s.count as u32).sum()
}

// ---------------- 全局战利品修改器 ----------------

// mod-loot / 全局战利品修改器 / 改一张表
#[test]
fn modifier_changes_one_table() {
    let r = rules_of(&[("loot_modifiers/double_dirt.json", on_dirt("rmc_test_c:double"))]);
    assert_eq!(dig(&r, "minecraft:dirt"), want(&[("minecraft:dirt", 2)]), "泥土表的数量应乘 2");
    assert_eq!(dig(&r, "minecraft:oak_log"), want(&[("minecraft:oak_log", 1)]), "条件不成立的橡木原木不应改");
}

// mod-loot / 全局战利品修改器 / 先后
#[test]
fn higher_priority_goes_first() {
    // 按 id 排是先乘后加（3 个），按 priority 是先加后乘（4 个）
    let r = rules_of(&[
        ("loot_modifiers/a_double.json", on_dirt("rmc_test_c:double")),
        ("loot_modifiers/z_add.json", on_dirt_at("rmc_test_c:add_one", 2000)),
    ]);
    assert_eq!(dig(&r, "minecraft:dirt"), want(&[("minecraft:dirt", 4)]), "应先加 1 再乘 2");
}

// mod-loot / 全局战利品修改器 / 先后（补充：缺省的 priority 是 1000，一样大的按 id 排）
#[test]
fn equal_priority_goes_by_id() {
    // 一个写明 1000，一个不写：缺省不是 1000 的话，下面两份里总有一份的结果不对
    let r = rules_of(&[
        ("loot_modifiers/a_add.json", on_dirt_at("rmc_test_c:add_one", 1000)),
        ("loot_modifiers/b_double.json", on_dirt("rmc_test_c:double")),
    ]);
    assert_eq!(dig(&r, "minecraft:dirt"), want(&[("minecraft:dirt", 4)]), "id 在前的 a_add 应先做");

    let r = rules_of(&[
        ("loot_modifiers/a_double.json", on_dirt_at("rmc_test_c:double", 1000)),
        ("loot_modifiers/b_add.json", on_dirt("rmc_test_c:add_one")),
    ]);
    assert_eq!(dig(&r, "minecraft:dirt"), want(&[("minecraft:dirt", 3)]), "id 在前的 a_double 应先做");
}

// mod-loot / 全局战利品修改器 / 加一张表
#[test]
fn add_table_adds_another_table() {
    // 按 id 排会先加木棍再乘 2，木棍变成 6 个
    let r = rules_of(&[
        (
            "loot_modifiers/a_sticks.json",
            json!({"type": "neoforge:add_table", "table": "rmc_test_c:sticks", "condition": on_table("minecraft:blocks/dirt")}),
        ),
        ("loot_modifiers/z_double.json", on_dirt_at("rmc_test_c:double", 2000)),
        ("loot_table/sticks.json", table_of("minecraft:stick", 3)),
    ]);
    assert_eq!(dig(&r, "minecraft:dirt"), want(&[("minecraft:dirt", 2), ("minecraft:stick", 3)]));
}

// mod-loot / 全局战利品修改器 / 加一张表（补充：加进来的表不再过修改器）
#[test]
fn added_table_skips_modifiers() {
    let r = rules_of(&[
        (
            "loot_modifiers/a_sticks.json",
            json!({"type": "neoforge:add_table", "table": "rmc_test_c:sticks", "condition": on_table("minecraft:blocks/dirt")}),
        ),
        ("loot_modifiers/b_double_sticks.json", json!({"type": "rmc_test_c:double", "condition": on_table("rmc_test_c:sticks")})),
        ("loot_table/sticks.json", table_of("minecraft:stick", 3)),
    ]);
    assert_eq!(dig(&r, "minecraft:dirt"), want(&[("minecraft:dirt", 1), ("minecraft:stick", 3)]), "针对木棍表的修改器不应起作用");
}

// mod-loot / 全局战利品修改器 / 原有生物
#[test]
fn builtin_mob_loot_goes_through_modifiers() {
    setup();
    let dir = RulesDir::new();
    let mut g = Game::new(&[&TEST_C], dir.path()).unwrap_or_else(|e| panic!("建局失败：{e}"));
    let mut slay = |kind: Kind, pos: DVec3| {
        let id = g.spawn_egg(kind, pos).expect("刷怪蛋应放得出来");
        let i = g.mobs.find(id).expect("找得到刚放的生物");
        assert!(!g.mobs.list[i].baby(), "前提：放的是成年的");
        g.kill(id, true)
    };
    let cow = slay(Kind::Cow, DVec3::new(4.5, 64.0, 0.5));
    let pig = slay(Kind::Pig, DVec3::new(-4.5, 64.0, 0.5));
    assert_eq!(count(&cow, "minecraft:diamond"), 1, "牛应多掉 1 个钻石，实际掉了 {cow:?}");
    assert!(count(&cow, "minecraft:beef") >= 1, "牛原来的掉落应还在，实际掉了 {cow:?}");
    assert_eq!(count(&pig, "minecraft:diamond"), 0, "猪不应掉钻石，实际掉了 {pig:?}");
    assert!(count(&pig, "minecraft:porkchop") >= 1, "猪原来的掉落应还在，实际掉了 {pig:?}");
}

// mod-loot / 全局战利品修改器 / 修改器出错
#[test]
fn panicking_modifier_is_skipped() {
    let log = Capture::start();
    let r = rules_of(&[
        ("loot_modifiers/broken_boom.json", on_dirt_at("rmc_test_c:boom", 2000)),
        ("loot_modifiers/broken_then_double.json", on_dirt("rmc_test_c:double")),
    ]);
    assert_eq!(dig(&r, "minecraft:dirt"), want(&[("minecraft:dirt", 2)]), "出错的跳过，后面的照样乘 2");
    assert!(log.has("rmc_test_c:broken_boom"), "日志里应有一条含 rmc_test_c:broken_boom 的错误，收到的：{:#?}", log.lines());
}

// mod-loot / 全局战利品修改器 / 没有登记的种类
#[test]
fn unregistered_type_is_skipped_with_warning() {
    let log = Capture::start();
    let r = rules_of(&[
        ("loot_modifiers/stranger.json", on_dirt_at("rmc_test_c:never_registered", 2000)),
        ("loot_modifiers/then_double.json", on_dirt("rmc_test_c:double")),
    ]);
    assert_eq!(dig(&r, "minecraft:dirt"), want(&[("minecraft:dirt", 2)]), "其他修改器应照常");
    let lines = log.lines();
    assert!(
        lines.iter().any(|l| l.contains("rmc_test_c:stranger") && l.contains("rmc_test_c:never_registered")),
        "日志里应有一条同时含 rmc_test_c:stranger 和 rmc_test_c:never_registered 的警告，收到的：{lines:#?}"
    );
}
