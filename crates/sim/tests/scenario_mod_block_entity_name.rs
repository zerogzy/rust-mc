//! mod-menus「自定义名字」里「写明的掉落带名字」的场景测试（openspec 变更 mod-menus，规格 `specs/mod-menus/spec.md`）。
//!
//! 单独一个测试程序：掉落要查战利品表，规则表 `sim::rules::rules()` 一个进程只建一次，用的是全局的模组 jar 表。
//! 所以 [`setup`] 在碰任何规则之前，先在系统临时目录的 `rmc-test-*` 里拼一个 `rmc_test_a` 的假 jar（`bin`、`crate`
//! 的战利品表，各掉一个自己，不带条件），装成全局 jar 表。其余 4 个场景在 `scenario_mod_block_entity.rs`。
//!
//! 期望值来自规格。

use glam::{DVec3, IVec3};
use modtest::{Game, RulesDir, TEST_A, block, stack};
use sim::item::{Stack, title_id, title_text};
use sim::level::View;
use sim::place::Edits;
use std::io::Write as _;
use std::path::{Path, PathBuf};

// ---------------- 假 jar ----------------

/// 系统临时目录下的 `rmc-test-<进程号>-<名字>`，丢掉时连同里面的文件删掉。
struct Temp(PathBuf);

impl Temp {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).expect("建临时目录");
        Self(p)
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const TOML: &str = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";

const BIN: &str = r#"{
    "type": "minecraft:block",
    "pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "rmc_test_a:bin"}]}]
}"#;

const CRATE: &str = r#"{
    "type": "minecraft:block",
    "pools": [{"rolls": 1, "entries": [{"type": "minecraft:item", "name": "rmc_test_a:crate"}]}]
}"#;

/// 在 `dir` 里拼 `rmc_test_a` 的假 jar，扫成 jar 表。
fn fake_jar(dir: &Path) -> modjar::Jars {
    let path = dir.join("rmc-test-a.jar");
    let f = std::fs::File::create(&path).unwrap_or_else(|e| panic!("建 {} 失败：{e}", path.display()));
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, body) in [
        ("META-INF/neoforge.mods.toml", TOML),
        ("data/rmc_test_a/loot_table/blocks/bin.json", BIN),
        ("data/rmc_test_a/loot_table/blocks/crate.json", CRATE),
    ] {
        z.start_file(name, opt).expect("写 zip 条目");
        z.write_all(body.as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let j = modjar::Jars::scan(dir).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(j.by_mod("rmc_test_a").is_some(), "应认出假模组 rmc_test_a");
    j
}

/// 装上全局的 jar 表和测试模组，当场把规则表建出来（读完 jar），再删掉临时目录。
fn setup() {
    let dir = Temp::new("name-loot");
    modjar::install(fake_jar(&dir.0)).expect("装全局模组 jar 表");
    modtest::install_test_mods();
    let _ = sim::rules::rules();
}

// ---------------- 辅助 ----------------

/// 在一次 `Edits` 里做 `f`，改动写回测试世界。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits) -> R) -> R {
    let mut e = Edits::new(&g.world, &mut g.lv);
    let r = f(&mut e);
    e.flush();
    let l = e.finish();
    drop(e);
    for (q, b) in l {
        g.world.set(IVec3::from(q), b);
    }
    r
}

/// 用改名为 `零件` 的方块物品把 `name` 放在 `p`（客户端放好方块后调 `Edits::unpack`），确认方块实体记住了名字。
fn place_named(g: &mut Game, p: IVec3, name: &str) {
    let named = Stack { title: title_id("零件"), ..stack(name, 1) };
    let b = block(name);
    edit(g, |e| {
        e.set(p, b);
        e.unpack(p, named);
    });
    assert_eq!(g.world.block(p), b, "前提：{p} 应已放下 {name}");
    let be = g.lv.entities.get(&p).unwrap_or_else(|| panic!("前提：{p} 的 {name} 应有方块实体"));
    assert_eq!(title_text(be.title), "零件", "前提：{name} 的方块实体应记住名字 零件");
}

/// `p` 这一格的方块 `name` 掉的那一个方块物品。
fn dropped(g: &mut Game, p: IVec3, name: &str) -> Stack {
    let b = g.world.block(p);
    let list = edit(g, |e| e.drops(p, b, None));
    let want = stack(name, 1).id;
    assert_eq!(list.iter().map(|s| (s.id, s.count)).collect::<Vec<_>>(), vec![(want, 1)], "{name} 应掉一个自己的方块物品，实际：{list:?}");
    list[0]
}

// ---------------- 自定义名字 ----------------

// mod-menus / 自定义名字 / 写明的掉落带名字
#[test]
fn 写明的掉落带名字() {
    setup();
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    g.player.pos = DVec3::new(5.5, 64.0, 5.5);
    g.player.old_pos = g.player.pos;
    let (p, q) = (IVec3::new(0, 64, 0), IVec3::new(3, 64, 0));
    place_named(&mut g, p, "rmc_test_a:bin");
    place_named(&mut g, q, "rmc_test_a:crate");
    let bin = dropped(&mut g, p, "rmc_test_a:bin");
    assert_eq!(title_text(bin.title), "零件", "bin 掉的物品名字应是 零件");
    let krate = dropped(&mut g, q, "rmc_test_a:crate");
    assert_eq!(krate.title, 0, "crate 掉的物品不应有自定义名字，实际是 {}", title_text(krate.title));
}
