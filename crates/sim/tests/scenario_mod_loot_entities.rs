//! 场景测试：mod-loot 的需求「模组实体的战利品」（openspec 变更 mod-recipes-loot，specs/mod-loot/spec.md，design.md D7），
//! 5 个场景全部在这里。
//!
//! 单独成一个程序：全局模组 jar 表和规则表一个进程只能装一次，这里要装自己拼的 jar 和本文件的 `rmc_test_c`。
//!
//! 走游戏流程：
//! - 全局 jar 表里装一个假 jar（[`setup`]），再装注册表，测试模组是 [`TEST_C`]（`rmc_test_c`）；先装 jar 表，启动检查才看得到有哪些表。
//! - 每个场景用自己的实体类型，互不影响：
//!   - `dropper`：登记要掉落，表掉 2 个钻石；
//!   - `slain`：登记要掉落，表掉 1 个钻石，池条件是 `killed_by_player`；
//!   - `keeper`：登记不掉落，表和 `dropper` 的一样；
//!   - `legacy`：登记要掉落，和 `dropper` 一样的表只放在老路径 `loot_tables/entities/` 下。
//! - 成年的用 `Game::spawn_egg` 放，杀用 `Game::kill`；刷怪蛋只放成年的，幼年的用 `Mobs::spawn` 放。
//!   「摔死」用 `kill(id, false)`（不是玩家打死的）代替。
//! - 启动时的警告收的是 [`setup`] 装注册表期间写的那些。

use glam::DVec3;
use modtest::{Game, RulesDir};
use sim::hooks::{MobDrops, ModDef, Prio, Registrar};
use sim::item::Stack;
use sim::mob::Kind;
use sim::mob::types::{AttributeSupplier, EntityClass, EntityTypeBuilder, MobCategory};
use std::cell::RefCell;
use std::io::Write;
use std::path::Path;
use std::sync::OnceLock;
use world::log::Capture;

// ---------------- 测试模组 ----------------

/// 测试模组 `rmc_test_c`：(实体类型, 登记要不要掉落)。
static TEST_C: ModDef = ModDef { id: "rmc_test_c", deps: &[], init: init_c };

fn init_c(r: &mut Registrar) {
    for (name, drop) in [("dropper", true), ("slain", true), ("keeper", false), ("legacy", true)] {
        let t = r.entity_type(name, EntityTypeBuilder::of(EntityClass::animal().should_drop_loot(drop), MobCategory::Creature));
        r.entity_attributes(t, AttributeSupplier::animal());
    }
}

/// 一次生物掉落事件：种类，和处理器看到的列表（物品名, 个数）。
type Seen = (Kind, Vec<(&'static str, u8)>);

thread_local! {
    static SEEN: RefCell<Vec<Seen>> = const { RefCell::new(Vec::new()) };
}

/// 订阅生物掉落事件，只记下看到的，不改列表。
static WATCH: ModDef = ModDef { id: "rmc_test_c_watch", deps: &[], init: init_watch };

fn init_watch(r: &mut Registrar) {
    r.on::<MobDrops>(Prio::Normal, |ev, _| {
        SEEN.with(|l| l.borrow_mut().push((ev.kind, names(&ev.drops))));
    });
}

// ---------------- 假 jar ----------------

const TOML: &str = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_c\"\nversion=\"1.0\"\n";

/// 掉 2 个钻石。
const TWO_DIAMONDS: &str = r#"{
    "type": "minecraft:entity",
    "pools": [{
        "rolls": 1,
        "entries": [{
            "type": "minecraft:item",
            "name": "minecraft:diamond",
            "modifier": {"type": "minecraft:set_count", "count": 2}
        }]
    }]
}"#;

/// 玩家打死的才掉 1 个钻石。
const PLAYER_ONLY: &str = r#"{
    "type": "minecraft:entity",
    "pools": [{
        "rolls": 1,
        "condition": {"type": "minecraft:killed_by_player"},
        "entries": [{"type": "minecraft:item", "name": "minecraft:diamond"}]
    }]
}"#;

fn write_jar(path: &Path, entries: &[(&str, &str)]) {
    let f = std::fs::File::create(path).unwrap_or_else(|e| panic!("建 {} 失败：{e}", path.display()));
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, text) in entries {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(text.as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
}

/// 临时目录，丢掉时删掉。
struct Temp(std::path::PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 每个测试先调：装全局 jar 表，再装注册表（一个进程只做一次）。返回装注册表期间写的警告。
///
/// 临时目录扫完就删：`Jars` 一直开着 jar 文件，Rust 开文件带 `FILE_SHARE_DELETE`，删掉以后照样能从开着的句柄读
/// （全局 jar 表是 static，不会丢掉，等测试结束再删就没有机会了）。
fn setup() -> &'static [String] {
    static STARTUP: OnceLock<Vec<String>> = OnceLock::new();
    STARTUP.get_or_init(|| {
        let dir = Temp(std::env::temp_dir().join(format!("rmc-test-{}-loot-entities", std::process::id())));
        let _ = std::fs::remove_dir_all(&dir.0);
        std::fs::create_dir_all(&dir.0).expect("建临时目录");
        write_jar(
            &dir.0.join("rmc-test-c.jar"),
            &[
                ("META-INF/neoforge.mods.toml", TOML),
                ("data/rmc_test_c/loot_table/entities/dropper.json", TWO_DIAMONDS),
                ("data/rmc_test_c/loot_table/entities/slain.json", PLAYER_ONLY),
                ("data/rmc_test_c/loot_table/entities/keeper.json", TWO_DIAMONDS),
                ("data/rmc_test_c/loot_tables/entities/legacy.json", TWO_DIAMONDS),
            ],
        );
        let jars = modtest::modjar::Jars::scan(&dir.0).expect("扫假 jar");
        assert!(jars.by_mod("rmc_test_c").is_some(), "应认出假模组 rmc_test_c");
        modtest::modjar::install(jars).expect("装全局 jar 表");
        let log = Capture::start();
        modtest::install_test_mods_with(&[&TEST_C]);
        log.lines()
    })
}

// ---------------- 辅助 ----------------

/// 装 [`TEST_C`] 和掉落事件处理器 [`WATCH`] 的一局；规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    setup();
    SEEN.with(|l| l.borrow_mut().clear());
    let rules = RulesDir::new();
    let g = Game::new(&[&TEST_C, &WATCH], rules.path()).expect("rmc_test_c 启动成功");
    (g, rules)
}

fn kind(name: &str) -> Kind {
    Kind::named(name).unwrap_or_else(|| panic!("按全名查得到 {name}"))
}

fn names(l: &[Stack]) -> Vec<(&'static str, u8)> {
    l.iter().map(|s| (s.name(), s.count)).collect()
}

const POS: DVec3 = DVec3::new(2.5, 64.0, 0.5);

/// 用刷怪蛋放一只成年的，杀掉，返回掉出来的东西（物品名, 个数）。
fn kill_adult(g: &mut Game, name: &str, by_player: bool) -> Vec<(&'static str, u8)> {
    let id = g.spawn_egg(kind(name), POS).expect("刷怪蛋放得出来");
    kill(g, id, false, by_player)
}

/// 杀掉编号 `id` 的（先确认它是不是幼年的），确认它真死了，返回掉出来的东西。
fn kill(g: &mut Game, id: u32, baby: bool, by_player: bool) -> Vec<(&'static str, u8)> {
    assert_eq!(g.mobs.get(id).expect("放出来的找得到").baby(), baby, "前提：是不是幼年的");
    let got = g.kill(id, by_player);
    assert!(g.mobs.get(id).is_none_or(|m| !m.alive()), "前提：打死了");
    assert!(g.drops().is_empty(), "生物的掉落不应从世界那边出来：{:?}", names(&g.drops()));
    names(&got)
}

/// 取出到现在为止掉落事件处理器看到的。
fn seen() -> Vec<Seen> {
    SEEN.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

/// 启动警告里含有这个实体类型 id 的。
fn warnings_about(id: &str) -> Vec<&'static String> {
    setup().iter().filter(|l| l.contains(id)).collect()
}

// ---------------- 模组实体的战利品 ----------------

// mod-loot / 模组实体的战利品 / 杀掉掉东西
#[test]
fn killed_mob_drops_its_table() {
    let (mut g, _rules) = game();
    let got = kill_adult(&mut g, "rmc_test_c:dropper", true);
    assert_eq!(got, [("diamond", 2)], "应掉出 2 个钻石");
    assert_eq!(seen(), [(kind("rmc_test_c:dropper"), vec![("diamond", 2)])], "掉落事件应触发 1 次，列表里有这 2 个钻石");
}

// mod-loot / 模组实体的战利品 / 幼年的不掉
#[test]
fn baby_drops_nothing() {
    let (mut g, _rules) = game();
    let id = g.mobs.spawn(kind("rmc_test_c:dropper"), POS, true, false);
    assert_eq!(kill(&mut g, id, true, true), [], "幼年的不掉");
    // 对照：同一局里成年的掉
    assert_eq!(kill_adult(&mut g, "rmc_test_c:dropper", true), [("diamond", 2)], "对照：成年的掉 2 个钻石");
}

// mod-loot / 模组实体的战利品 / 要玩家打死
#[test]
fn killed_by_player_condition() {
    let (mut g, _rules) = game();
    assert_eq!(kill_adult(&mut g, "rmc_test_c:slain", true), [("diamond", 1)], "玩家打死的掉");
    assert_eq!(kill_adult(&mut g, "rmc_test_c:slain", false), [], "不是玩家打死的不掉");
    // 对照：没有这个条件的表，不是玩家打死的也掉
    assert_eq!(kill_adult(&mut g, "rmc_test_c:dropper", false), [("diamond", 2)], "对照：没有条件的表照掉");
}

// mod-loot / 模组实体的战利品 / 登记了不掉落
#[test]
fn should_drop_loot_false_drops_nothing() {
    let (mut g, _rules) = game();
    assert_eq!(kill_adult(&mut g, "rmc_test_c:keeper", true), [], "登记了不掉落的什么都不掉");
    // 对照：同样的表，登记了要掉落的掉
    assert_eq!(kill_adult(&mut g, "rmc_test_c:dropper", true), [("diamond", 2)], "对照：登记了要掉落的掉 2 个钻石");
}

// mod-loot / 模组实体的战利品 / 老路径读不到
#[test]
fn old_path_is_not_read() {
    let (mut g, _rules) = game();
    assert_eq!(kill_adult(&mut g, "rmc_test_c:legacy", true), [], "loot_tables/ 下的表不读，不掉东西");
    assert!(!warnings_about("rmc_test_c:legacy").is_empty(), "启动时应有一条含 rmc_test_c:legacy 的警告：{:?}", setup());
}

// mod-loot / 模组实体的战利品 / 老路径读不到（反面：表放对了地方的没有这条警告，design.md D7「有表的不写」）
#[test]
fn types_with_a_table_do_not_warn() {
    for id in ["rmc_test_c:dropper", "rmc_test_c:slain"] {
        let l = warnings_about(id);
        assert!(l.is_empty(), "{id} 有表，启动时不应有关于它的警告：{l:?}");
    }
}
