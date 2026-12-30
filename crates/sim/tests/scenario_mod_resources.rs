//! 场景测试：mod-resources 的「合成配方」第 1 个场景和「方块战利品表」（openspec 变更 mod-registry，任务 11.2，
//! 规格 `openspec/specs/mod-resources/spec.md`，design.md D9）。
//!
//! 单独成一个程序：全局注册表一个进程只能装一次，这里要装带窗户模组的那种。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//! 「合成配方」的"配方查看界面里有它"在 `crates/client/src/scenario_mod_resources.rs`。
//!
//! 约定：
//! - 规则表用 `sim::rules::build(&jars)` 自己建（不碰全局的 `rules()`）；模组 jar 表用 `modjar::Jars::scan` 自己建，不装全局。
//! - 规则表按名字查物品、方块要全局注册表：这个测试二进制里用 `modtest::install_mods(&[&mcwwindows::MOD, &TEST_A])` 装一次
//!   （[`setup`]，每个测试最先调）。假方块用测试模组 `rmc_test_a` 的 `widget`、`toggle`。
//! - "生存模式玩家空手挖掉" = 按挖掉方块时用的掉落入口 `Rules::drops`，工具是空手（`tool: None`）。
//!   （`modtest::Game` 会自己装 `rmc_test_a`、`rmc_test_b` 的全局注册表，和这里要的带窗户的注册表冲突，所以不用它。）
//! - 窗户 jar 从 `modtest::windows_jar()` 拿（本机 `run/mods/`，只读）；假 jar 在系统临时目录下的 `rmc-test-*` 里用 `zip` 现场拼，
//!   [`Temp`] 在测试结束时删掉。
//! - 警告用 `world::log::Capture` 收，按"有一条含某个字符串"断言。

use modtest::modjar::Jars;
use sim::item::{Slot, Stack};
use sim::rules::{Loot, Rules, build};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use world::log::Capture;
use world::{AIR, BlockId};

// ---------------- 辅助 ----------------

/// 装上带窗户模组和测试模组 `rmc_test_a` 的全局注册表（一个测试二进制只装一次）。
fn setup() {
    static DONE: OnceLock<Result<(), String>> = OnceLock::new();
    if let Err(e) = DONE.get_or_init(|| modtest::install_mods(&[&mcwwindows::MOD, &modtest::TEST_A])) {
        panic!("装不上带窗户模组和 rmc_test_a 的注册表：{e}");
    }
}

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

/// 用这些条目拼一个 jar（zip，不压缩）。
fn write_jar(path: &Path, entries: &[(&str, &[u8])]) {
    let f = std::fs::File::create(path).unwrap_or_else(|e| panic!("建 {} 失败：{e}", path.display()));
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in entries {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(bytes).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
}

/// 用窗户 jar 建的规则表（扫 `run/mods/`，只留 mcwwindows），建一次。
fn windows_rules() -> &'static Rules {
    static R: OnceLock<Rules> = OnceLock::new();
    setup();
    R.get_or_init(|| {
        let jar = modtest::windows_jar();
        let dir = jar.parent().expect("窗户 jar 应在 run/mods 目录里");
        let mut j = Jars::scan(dir).unwrap_or_else(|e| panic!("扫 {} 失败：{e}", dir.display()));
        j.check(&["mcwwindows"], &[("mcwwindows", "2.4.3")]);
        assert!(j.by_mod("mcwwindows").is_some(), "run/mods 里应认出窗户模组");
        build(&j)
    })
}

/// 测试模组 `rmc_test_a` 的假 jar：
/// - `widget` 的表：`minecraft:item` 条目，条件 `minecraft:match_tool`，谓词是规格里那个旧写法 `{"enchantments":[...]}`；
/// - `toggle` 的表：`minecraft:item` 条目，条件 `minecraft:random_chance`（概率 1，认了这个条件也是必掉；不支持就该不掉）。
fn fake_jar(dir: &Path) -> Jars {
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
    let widget = br#"{
        "type": "minecraft:block",
        "pools": [{
            "rolls": 1,
            "entries": [{"type": "minecraft:item", "name": "rmc_test_a:widget"}],
            "conditions": [{"condition": "minecraft:match_tool", "predicate": {"enchantments": [{"enchantment": "minecraft:silk_touch"}]}}]
        }]
    }"#;
    let toggle = br#"{
        "type": "minecraft:block",
        "pools": [{
            "rolls": 1,
            "entries": [{"type": "minecraft:item", "name": "rmc_test_a:toggle"}],
            "conditions": [{"condition": "minecraft:random_chance", "chance": 1.0}]
        }]
    }"#;
    write_jar(
        &dir.join("rmc-test-a.jar"),
        &[
            ("META-INF/neoforge.mods.toml", toml.as_bytes()),
            ("data/rmc_test_a/loot_table/blocks/widget.json", widget),
            ("data/rmc_test_a/loot_table/blocks/toggle.json", toggle),
        ],
    );
    let j = Jars::scan(dir).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(j.by_mod("rmc_test_a").is_some(), "应认出假模组 rmc_test_a");
    j
}

fn block(name: &str) -> BlockId {
    setup();
    world::reg().default_of(name).unwrap_or_else(|| panic!("注册表里查不到方块 {name}"))
}

fn item(name: &str) -> Stack {
    setup();
    Stack::named(name, 1).unwrap_or_else(|| panic!("注册表里查不到物品 {name}"))
}

/// 生存模式玩家空手挖掉 `b` 掉出来的东西：(物品名, 个数)。
fn dig_by_hand(rules: &Rules, b: BlockId) -> Vec<(&'static str, u8)> {
    let above = |_: i32| AIR;
    let mut random = || 0.5;
    rules.drops(Loot { block: b, tool: None, above: &above, random: &mut random }).iter().map(|s| (s.name(), s.count)).collect()
}

// ---------------- 合成配方 ----------------

// mod-resources / 合成配方 / 合成橡木窗户
#[test]
fn craft_oak_window() {
    let rules = windows_rules();
    let a: Slot = Some(item("mcwwindows:window_base"));
    let b: Slot = Some(item("minecraft:oak_log"));
    // " A " / "ABA" / " A "
    let grid: Vec<Slot> = vec![None, a.clone(), None, a.clone(), b, a.clone(), None, a, None];
    let out = rules.craft(&grid, 3).expect("3×3 里摆成 ` A / ABA / A ` 应能合出东西");
    let want = item("mcwwindows:oak_window");
    assert_eq!((out.id, out.count), (want.id, 4), "应产出 4 个 mcwwindows:oak_window，实际 {} 个 {}", out.count, out.name());
}

// ---------------- 方块战利品表 ----------------

// mod-resources / 方块战利品表 / 挖窗户掉自己
#[test]
fn oak_window_drops_itself() {
    let rules = windows_rules();
    assert_eq!(dig_by_hand(rules, block("mcwwindows:oak_window")), [("mcwwindows:oak_window", 1)]);
}

// mod-resources / 方块战利品表 / 谓词里不认识的键被忽略
#[test]
fn unknown_predicate_key_is_ignored() {
    setup();
    let dir = Temp::new("loot");
    let log = Capture::start();
    let rules = build(&fake_jar(dir.path()));
    let got = dig_by_hand(&rules, block("rmc_test_a:widget"));
    assert_eq!(got, [("rmc_test_a:widget", 1)], "谓词里的 enchantments 不认识、被忽略（空谓词，空手也满足），应照常掉出表里的物品");
    let about: Vec<String> = log.lines().into_iter().filter(|l| l.contains("widget")).collect();
    assert!(about.is_empty(), "日志里不应有关于这张表的警告，实际：{about:#?}");
}

// mod-resources / 方块战利品表 / 不支持的写法
#[test]
fn unsupported_condition_drops_nothing() {
    setup();
    let dir = Temp::new("loot");
    let log = Capture::start();
    let rules = build(&fake_jar(dir.path()));
    let got = dig_by_hand(&rules, block("rmc_test_a:toggle"));
    assert!(got.is_empty(), "用了不支持的 minecraft:random_chance 的表不应掉东西，实际掉了 {got:?}");
    // 表名照 26.3 的战利品表 id：<命名空间>:blocks/<方块路径>
    let line = log.lines().into_iter().find(|l| l.contains("rmc_test_a:blocks/toggle") && l.contains("minecraft:random_chance"));
    assert!(line.is_some(), "日志里应有一条同时含表名 rmc_test_a:blocks/toggle 和 minecraft:random_chance 的警告，收到的：{:#?}", log.lines());
}
