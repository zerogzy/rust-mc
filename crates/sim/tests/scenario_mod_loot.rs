//! 场景测试：mod-loot 的「池和条目」「函数和数值」「条件」「旧键不起作用」（openspec 变更 mod-recipes-loot，
//! 规格 `specs/mod-loot/spec.md`，design.md D3～D6、D9）。
//!
//! 单独成一个程序：全局模组 jar 表和规则表一个进程只能装一次，这里要装自己拼的 jar 和 `rmc_test_c`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。「Macaw 的战利品表」要读本机的 jar，
//! 在 `jar_recipes_loot.rs`。
//!
//! 约定：
//! - 假 jar 在系统临时目录下的 `rmc-test-*` 里用 `zip` 现场拼，[`Temp`] 丢掉时删；表都在 `data/rmc_test_c/loot_table/` 下。
//! - 掷表的测试各自用 [`rules_of`] 建规则表（不碰全局的 `rules()`），"挖掉" = `Rules::drops`，
//!   "带半径 4 的爆炸炸掉" = `Rules::drops_exploded(.., Some(4.0))`。
//! - 走真实爆炸、真打死生物的测试用全局规则表：[`setup`] 装一次全局 jar 表（`survivor`、`post` 和两种生物的表）和
//!   测试模组 `rmc_test_c`。
//! - 有附魔的物品用 [`enchanted`] 造（openspec 变更 enchantment-loot 的四个场景用）。
//! - 随机数用固定种子的 [`Rng`]。
//! - 警告用 `world::log::Capture` 收。它看得到并行测试的警告，所以查警告的测试各用自己的方块名，按表名筛。

use glam::{DVec3, IVec3};
use modtest::modjar::{self, Jars};
use modtest::{Flat, Game, RulesDir};
use serde_json::{Value, json};
use sim::Blocks;
use sim::enchantment::{ENCHANTMENTS, Enchantment, Enchantments, read};
use sim::hooks::{Env, ModDef, Registrar};
use sim::item::{Slot, Stack};
use sim::mob::Kind;
use sim::mob::types::{AttributeSupplier, EntityClass, EntityTypeBuilder, MobCategory};
use sim::place::Edits;
use sim::rules::{Loot, Rules, build_with, rules};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use world::blocks::{BlockProps, ItemProps, Property, reg};
use world::log::Capture;
use world::{AIR, BlockId};

// ---------------- 测试模组 ----------------

/// 没有属性的方块。`plain` 给不查警告的测试共用（各测试的规则表是分开的），其余每个只归一个测试。
const PLAIN: [&str; 7] = ["plain", "loop_a", "loop_b", "potion", "survivor", "post", "wall_post"];
/// 有布尔属性 `on` 的方块，当双层台阶用。
const SLABS: [&str; 2] = ["slab", "old_slab"];
/// 掉落看抢夺的生物：没有上限的、上限 4 的。
const MOBS: [&str; 2] = ["looted", "looted_capped"];

static TEST_C: ModDef = ModDef { id: "rmc_test_c", deps: &[], init: init_c };

fn init_c(r: &mut Registrar) {
    for name in PLAIN {
        let b = r.block(name, BlockProps::of(), sim::behavior::Plain);
        r.block_item(b, ItemProps::of());
    }
    for name in SLABS {
        let b = r.block(name, BlockProps::of().prop(Property::bool("on")), sim::behavior::Plain);
        r.block_item(b, ItemProps::of());
    }
    for name in MOBS {
        let t = r.entity_type(name, EntityTypeBuilder::of(EntityClass::animal().should_drop_loot(true), MobCategory::Creature));
        r.entity_attributes(t, AttributeSupplier::animal());
    }
}

// ---------------- 假 jar ----------------

/// 系统临时目录下的 `rmc-test-<进程号>-<序号>-loot-jar`，丢掉时连同里面的文件删掉。
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{n}-loot-jar", std::process::id()));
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

/// 在 `dir` 里拼一个 `rmc_test_c` 的 jar，`tables` 是 (`loot_table/` 下的路径，不带 `.json`；内容)。
fn fake_jar(dir: &Path, tables: &[(&str, Value)]) -> Jars {
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_c\"\nversion=\"1.0\"\n";
    let f = std::fs::File::create(dir.join("rmc-test-c.jar")).expect("建 jar");
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("META-INF/neoforge.mods.toml", opt).expect("写 zip 条目");
    z.write_all(toml.as_bytes()).expect("写 zip 条目");
    for (path, table) in tables {
        z.start_file(format!("data/rmc_test_c/loot_table/{path}.json"), opt).expect("写 zip 条目");
        z.write_all(table.to_string().as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let j = Jars::scan(dir).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(j.by_mod("rmc_test_c").is_some(), "应认出假模组 rmc_test_c");
    j
}

/// 装一次全局 jar 表、注册表和规则表。规则表当场建好，临时 jar 之后就能删。
fn setup() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let dir = Temp::new();
        let table = json!({"type": "minecraft:block", "pools": [{
            "rolls": 1,
            "condition": {"type": "minecraft:survives_explosion"},
            "entries": [item("rmc_test_c:survivor")],
        }]});
        let always = json!({"type": "minecraft:block", "pools": [{"rolls": 1, "entries": [item("rmc_test_c:survivor")]}]});
        let looted = |more: Value| {
            let mut bonus = json!({"type": "minecraft:enchanted_count_increase", "enchantment": "minecraft:looting", "count": 1});
            bonus.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            json!({"type": "minecraft:entity", "pools": [{"rolls": 1, "entries": [
                {"type": "minecraft:item", "name": "minecraft:dirt", "modifier": [set_count(2), bonus]},
            ]}]})
        };
        let tables = [
            ("blocks/survivor", table),
            ("blocks/post", always),
            ("entities/looted", looted(json!({}))),
            ("entities/looted_capped", looted(json!({"limit": 4}))),
        ];
        modjar::install(fake_jar(&dir.0, &tables)).expect("装全局 jar 表");
        modtest::install_test_mods_with(&[&TEST_C]);
        rules();
    });
}

/// 用这些表的假 jar 建一份规则表。
fn rules_of(tables: &[(&str, Value)]) -> Rules {
    setup();
    let rules_dir = RulesDir::new();
    let hooks = sim::hooks::build(&[&TEST_C], &Env { rules_dir: rules_dir.path().to_path_buf() }).expect("建事件总线");
    let dir = Temp::new();
    build_with(&fake_jar(&dir.0, tables), &hooks.data_types())
}

/// 只有一张表的规则表，表是方块 `plain` 的，池是 `pools`。
fn plain(pools: Value) -> Rules {
    rules_of(&[("blocks/plain", json!({"type": "minecraft:block", "pools": pools}))])
}

// ---------------- json 片段 ----------------

fn item(name: &str) -> Value {
    json!({"type": "minecraft:item", "name": name})
}

/// 条件「工具是 `name`」。
fn tool_is(name: &str) -> Value {
    json!({"type": "minecraft:match_tool", "predicate": {"items": name}})
}

fn set_count(n: u32) -> Value {
    json!({"type": "minecraft:set_count", "count": n})
}

// ---------------- 掷 ----------------

/// 固定种子的随机数（SplitMix64）。
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

type Drops = Vec<(&'static str, u8)>;

fn list(v: Vec<Stack>) -> Drops {
    v.iter().map(|s| (s.name(), s.count)).collect()
}

fn block(name: &str) -> BlockId {
    setup();
    reg().default_of(&format!("rmc_test_c:{name}")).unwrap_or_else(|| panic!("没有方块 rmc_test_c:{name}"))
}

fn tool(name: &str) -> Slot {
    setup();
    Some(Stack::named(name, 1).unwrap_or_else(|| panic!("没有物品 {name}")))
}

/// 一件 `name`，附着 `level` 级的 `ench`（全名）。
fn enchanted(name: &str, ench: &str, level: i32) -> Slot {
    let comps = sim::components::load(&json!({"minecraft:enchantments": {ench: level}}).to_string());
    let s = tool(name).unwrap().with_comps(comps);
    assert_eq!(read(&s, ENCHANTMENTS), [(ench.to_string(), level)], "前提：{name} 附上了魔");
    Some(s)
}

/// 玩家拿 `tool` 挖掉 `b`。
fn dig(rules: &Rules, b: BlockId, tool: Slot, rng: &mut Rng) -> Drops {
    list(rules.drops(Loot { block: b, tool, above: &|_| AIR, random: &mut || rng.next() }))
}

/// 带半径 4 的爆炸炸掉 `b`。
fn blast(rules: &Rules, b: BlockId, rng: &mut Rng) -> Drops {
    list(rules.drops_exploded(Loot { block: b, tool: None, above: &|_| AIR, random: &mut || rng.next() }, Some(4.0)))
}

/// 空手挖一次 `plain`。
fn dig_plain(rules: &Rules) -> Drops {
    dig(rules, block("plain"), None, &mut Rng(1))
}

fn total(d: &Drops) -> u32 {
    d.iter().map(|(_, n)| *n as u32).sum()
}

// ---------------- 池和条目 ----------------

// mod-loot / 池和条目 / 按权重抽
#[test]
fn weighted_entries() {
    let rules = plain(json!([{"rolls": 1, "entries": [
        {"type": "minecraft:item", "name": "minecraft:diamond", "weight": 1},
        {"type": "minecraft:item", "name": "minecraft:dirt", "weight": 3},
    ]}]));
    let (b, mut rng) = (block("plain"), Rng(1));
    let mut diamonds = 0;
    for i in 0..4000 {
        let d = dig(&rules, b, None, &mut rng);
        assert!(d == [("diamond", 1)] || d == [("dirt", 1)], "第 {i} 次应恰好掉 1 个钻石或 1 个泥土，实际 {d:?}");
        diamonds += (d[0].0 == "diamond") as u32;
    }
    assert!((900..=1100).contains(&diamonds), "4000 次里钻石应有 900～1100 次，实际 {diamonds}");
}

// mod-loot / 池和条目 / 权重 0 抽不到
#[test]
fn zero_weight_never_picked() {
    let rules = plain(json!([{"rolls": 1, "entries": [
        {"type": "minecraft:item", "name": "minecraft:diamond", "weight": 0},
        {"type": "minecraft:item", "name": "minecraft:dirt", "weight": 1},
    ]}]));
    let (b, mut rng) = (block("plain"), Rng(2));
    for i in 0..100 {
        assert_eq!(dig(&rules, b, None, &mut rng), [("dirt", 1)], "第 {i} 次");
    }
}

// mod-loot / 池和条目 / 备选条目
#[test]
fn alternatives_take_first_match() {
    let rules = plain(json!([{"rolls": 1, "entries": [{"type": "minecraft:alternatives", "children": [
        {"type": "minecraft:item", "name": "minecraft:diamond", "condition": tool_is("minecraft:iron_pickaxe")},
        item("minecraft:dirt"),
    ]}]}]));
    let (b, mut rng) = (block("plain"), Rng(3));
    for _ in 0..50 {
        assert_eq!(dig(&rules, b, tool("iron_pickaxe"), &mut rng), [("diamond", 1)], "拿铁镐");
        assert_eq!(dig(&rules, b, None, &mut rng), [("dirt", 1)], "空手");
    }
}

// mod-loot / 池和条目 / 顺序和成组
#[test]
fn sequence_stops_and_group_goes_on() {
    let children = json!([
        item("minecraft:dirt"),
        {"type": "minecraft:item", "name": "minecraft:diamond", "condition": tool_is("minecraft:iron_pickaxe")},
        item("minecraft:stone"),
    ]);
    let rules = plain(json!([
        {"rolls": 1, "entries": [{"type": "minecraft:sequence", "children": children.clone()}]},
        {"rolls": 1, "entries": [{"type": "minecraft:group", "children": children}]},
    ]));
    let (b, mut rng) = (block("plain"), Rng(4));
    let (mut sequence, mut group) = (BTreeSet::new(), BTreeSet::new());
    for i in 0..200 {
        // 空手：钻石的条件不成立。池按先后掷，第一堆是 sequence 的，第二堆是 group 的
        let d = dig(&rules, b, None, &mut rng);
        assert_eq!(d.len(), 2, "第 {i} 次两池应各出一堆，实际 {d:?}");
        assert!(d.iter().all(|s| s.1 == 1), "第 {i} 次每堆应是 1 个，实际 {d:?}");
        sequence.insert(d[0].0);
        group.insert(d[1].0);
    }
    assert_eq!(sequence, BTreeSet::from(["dirt"]), "sequence 遇到条件不成立的就停");
    assert_eq!(group, BTreeSet::from(["dirt", "stone"]), "group 跳过条件不成立的");
}

// mod-loot / 池和条目 / 标签和嵌套的表
#[test]
fn tag_and_nested_table() {
    let rules = rules_of(&[
        ("blocks/plain", json!({"type": "minecraft:block", "pools": [
            {"rolls": 1, "entries": [{"type": "minecraft:tag", "items": "#minecraft:planks", "expand": false}]},
            {"rolls": 1, "entries": [{"type": "minecraft:loot_table", "value": "rmc_test_c:sticks"}]},
        ]})),
        ("sticks", json!({"pools": [{"rolls": 1, "entries": [
            {"type": "minecraft:item", "name": "minecraft:stick", "modifier": set_count(3)},
        ]}]})),
    ]);
    // 规则表 `data/rules.json` 里 `planks` 标签的成员
    let mut want: Drops = [
        "oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "pale_oak", "mangrove", "bamboo", "cherry", "poplar",
    ]
    .iter()
    .map(|w| (Stack::named(&format!("{w}_planks"), 1).unwrap_or_else(|| panic!("没有物品 {w}_planks")).name(), 1))
    .collect();
    want.push(("stick", 3));
    want.sort();
    let mut got = dig_plain(&rules);
    got.sort();
    assert_eq!(got, want);
}

// mod-loot / 池和条目 / 表绕回自己
#[test]
fn table_cycle_is_cut() {
    let nest = |t: &str| json!({"rolls": 1, "entries": [{"type": "minecraft:loot_table", "value": t}]});
    let log = Capture::start();
    let rules = rules_of(&[
        ("blocks/loop_a", json!({"type": "minecraft:block", "pools": [nest("rmc_test_c:blocks/loop_b")]})),
        ("blocks/loop_b", json!({"type": "minecraft:block", "pools": [
            {"rolls": 1, "entries": [item("minecraft:dirt")]},
            nest("rmc_test_c:blocks/loop_a"),
        ]})),
    ]);
    assert_eq!(dig(&rules, block("loop_a"), None, &mut Rng(5)), [("dirt", 1)]);
    let about: Vec<String> = log.lines().into_iter().filter(|l| l.contains("rmc_test_c:blocks/loop_")).collect();
    assert_eq!(about.len(), 1, "日志里应有一条关于绕回来的表的警告，收到的：{:#?}", log.lines());
}

// mod-loot / 池和条目 / 超过一组的拆开
#[test]
fn oversized_stack_is_split() {
    let rules = plain(json!([{"rolls": 1, "entries": [
        {"type": "minecraft:item", "name": "minecraft:dirt", "modifier": set_count(100)},
    ]}]));
    assert_eq!(dig_plain(&rules), [("dirt", 64), ("dirt", 36)]);
}

// ---------------- 函数和数值 ----------------

// mod-loot / 函数和数值 / 双层台阶掉两个
#[test]
fn double_slab_drops_two() {
    let rules = rules_of(&[("blocks/slab", json!({"type": "minecraft:block", "pools": [{"rolls": 1, "entries": [{
        "type": "minecraft:item",
        "name": "rmc_test_c:slab",
        "modifier": {
            "type": "minecraft:set_count",
            "count": 2,
            "condition": {"type": "minecraft:match_block", "blocks": "rmc_test_c:slab", "state": {"on": "true"}},
        },
    }]}]}))]);
    let b = block("slab");
    assert_eq!(dig(&rules, reg().with(b, "on", "true"), None, &mut Rng(6)), [("rmc_test_c:slab", 2)], "on 为真");
    assert_eq!(dig(&rules, reg().with(b, "on", "false"), None, &mut Rng(6)), [("rmc_test_c:slab", 1)], "on 为假");
}

// mod-loot / 函数和数值 / 均匀分布的数量
#[test]
fn uniform_count() {
    let rules = plain(json!([{"rolls": 1, "entries": [{
        "type": "minecraft:item",
        "name": "minecraft:dirt",
        "modifier": {"type": "minecraft:set_count", "count": {"type": "minecraft:uniform", "min": 2, "max": 4}},
    }]}]));
    let (b, mut rng) = (block("plain"), Rng(7));
    let mut seen = BTreeSet::new();
    for i in 0..300 {
        let d = dig(&rules, b, None, &mut rng);
        assert!(d.len() == 1 && d[0].0 == "dirt", "第 {i} 次应掉一堆泥土，实际 {d:?}");
        seen.insert(d[0].1);
    }
    assert_eq!(seen, BTreeSet::from([2, 3, 4]));
}

// mod-loot / 函数和数值 / 加数量再封顶
#[test]
fn add_count_then_limit() {
    let rules = plain(json!([{"rolls": 1, "entries": [{
        "type": "minecraft:item",
        "name": "minecraft:dirt",
        "modifier": [
            set_count(3),
            {"type": "minecraft:set_count", "count": 4, "add": true},
            {"type": "minecraft:limit_count", "limit": {"max": 5}},
        ],
    }]}]));
    assert_eq!(dig_plain(&rules), [("dirt", 5)]);
}

// mod-loot / 函数和数值 / 三层的先后
#[test]
fn entry_then_pool_then_table() {
    let mut table = json!({
        "type": "minecraft:block",
        "pools": [{
            "rolls": 1,
            "entries": [{"type": "minecraft:item", "name": "minecraft:dirt", "modifier": set_count(1)}],
            "modifier": {"type": "minecraft:set_count", "count": 1, "add": true},
        }],
        "modifier": {"type": "minecraft:limit_count", "limit": {"max": 1}},
    });
    assert_eq!(dig_plain(&rules_of(&[("blocks/plain", table.clone())])), [("dirt", 1)], "三层都有");
    table.as_object_mut().unwrap().remove("modifier").expect("去掉表上的");
    assert_eq!(dig_plain(&rules_of(&[("blocks/plain", table)])), [("dirt", 2)], "去掉表上的");
}

// mod-loot / 函数和数值 / 烧过的
#[test]
fn furnace_smelt_cooks_the_stack() {
    let rules = plain(json!([{"rolls": 1, "entries": [{
        "type": "minecraft:item",
        "name": "minecraft:beef",
        "modifier": [set_count(3), {"type": "minecraft:furnace_smelt"}],
    }]}]));
    assert_eq!(dig_plain(&rules), [("cooked_beef", 3)]);
}

// mod-loot / 函数和数值 / 没有附魔的加成
#[test]
fn enchanted_bonus_is_level_zero() {
    let rules = plain(json!([{"rolls": 1, "entries": [{
        "type": "minecraft:item",
        "name": "minecraft:dirt",
        "modifier": [set_count(2), {"type": "minecraft:enchanted_count_increase", "enchantment": "minecraft:looting", "count": 1}],
    }]}]));
    assert_eq!(dig_plain(&rules), [("dirt", 2)]);
}

// mod-loot / 函数和数值 / 三种时运的算法
#[test]
fn fortune_formulas() {
    // 掷 500 次，出过哪些个数
    let counts = |formula: &str, parameters: Value, seed: u64| {
        let rules = plain(json!([{"rolls": 1, "entries": [{
            "type": "minecraft:item",
            "name": "minecraft:dirt",
            "modifier": [set_count(2), {
                "type": "minecraft:apply_bonus",
                "enchantment": "minecraft:fortune",
                "formula": formula,
                "parameters": parameters,
            }],
        }]}]));
        let (b, pick, mut rng) = (block("plain"), enchanted("iron_pickaxe", "minecraft:fortune", 3), Rng(seed));
        let mut seen = BTreeSet::new();
        for i in 0..500 {
            let d = dig(&rules, b, pick.clone(), &mut rng);
            assert!(d.len() == 1 && d[0].0 == "dirt", "{formula} 第 {i} 次应掉一堆泥土，实际 {d:?}");
            seen.insert(d[0].1);
        }
        seen
    };
    let got = [
        counts("minecraft:ore_drops", json!({}), 14),
        counts("minecraft:uniform_bonus_count", json!({"bonusMultiplier": 2}), 15),
        counts("minecraft:binomial_with_bonus_count", json!({"extra": 3, "probability": 1.0}), 16),
    ];
    // 每种个数的概率至少 1/7，500 次里都该出过
    let want = [BTreeSet::from([2, 4, 6, 8]), (2..=8).collect(), BTreeSet::from([8])];
    assert_eq!(got, want, "依次是 ore_drops、uniform_bonus_count、binomial_with_bonus_count");
}

/// 登记了抢夺（只管主手）的附魔表。
fn looting() -> Arc<Enchantments> {
    let e = json!({
        "description": "x", "supported_items": ["minecraft:iron_sword"], "weight": 2, "max_level": 3, "anvil_cost": 4, "slots": ["mainhand"],
        "min_cost": {"base": 15, "per_level_above_first": 9}, "max_cost": {"base": 65, "per_level_above_first": 9},
    });
    let e = Enchantment::from_bytes("minecraft:looting", e.to_string().as_bytes()).expect("读抢夺");
    Arc::new(Enchantments::new(vec![Arc::new(e)], BTreeMap::new()))
}

// mod-loot / 函数和数值 / 抢夺的加成和上限
#[test]
fn looting_bonus_and_limit() {
    setup();
    let dir = RulesDir::new();
    let mut g = Game::new(&[&TEST_C], dir.path()).unwrap();
    g.lv.enchantments = looting();
    // 玩家主手拿着 `sword` 打死一只
    let mut kill = |name: &str, sword: Slot| {
        let kind = Kind::named(&format!("rmc_test_c:{name}")).unwrap_or_else(|| panic!("没有生物 {name}"));
        let id = g.spawn_egg(kind, DVec3::new(2.5, 64.0, 0.5)).expect("刷怪蛋放得出来");
        g.held = sword;
        // 走一刻，生物那边才看得到附魔的注册表和玩家手里的剑
        g.mob_ticks(1);
        assert!(g.mobs.get(id).is_some_and(|m| m.alive()), "前提：打之前 {name} 活着");
        let got = list(g.kill(id, true));
        assert!(g.mobs.get(id).is_none_or(|m| !m.alive()), "前提：打死了 {name}");
        got
    };
    // 对照：没有附魔的剑
    assert_eq!(kill("looted", tool("iron_sword")), [("dirt", 2)], "没有附魔的剑");
    assert_eq!(kill("looted", enchanted("iron_sword", "minecraft:looting", 3)), [("dirt", 5)], "抢夺 III");
    assert_eq!(kill("looted_capped", enchanted("iron_sword", "minecraft:looting", 3)), [("dirt", 4)], "抢夺 III，上限 4");
}

// ---------------- 条件 ----------------

// mod-loot / 条件 / 组合条件
#[test]
fn combined_conditions() {
    let rules = plain(json!([{
        "rolls": 1,
        "condition": {"type": "minecraft:all_of", "terms": [
            {"type": "minecraft:inverted", "term": tool_is("minecraft:iron_pickaxe")},
            {"type": "minecraft:any_of", "terms": [tool_is("minecraft:stick"), tool_is("minecraft:iron_shovel")]},
        ]},
        "entries": [item("minecraft:dirt")],
    }]));
    let (b, mut rng) = (block("plain"), Rng(8));
    for t in ["stick", "iron_shovel"] {
        assert_eq!(dig(&rules, b, tool(t), &mut rng), [("dirt", 1)], "拿 {t}");
    }
    assert_eq!(dig(&rules, b, tool("iron_pickaxe"), &mut rng), [], "拿铁镐");
    assert_eq!(dig(&rules, b, None, &mut rng), [], "空手");
}

// mod-loot / 条件 / 爆炸里存活
#[test]
fn survives_explosion_by_radius() {
    let rules = plain(json!([{
        "rolls": 1,
        "condition": {"type": "minecraft:survives_explosion"},
        "entries": [item("minecraft:dirt")],
    }]));
    let (b, mut rng) = (block("plain"), Rng(9));
    let mut n = 0;
    for i in 0..2000 {
        let d = blast(&rules, b, &mut rng);
        assert!(d.is_empty() || d == [("dirt", 1)], "第 {i} 次爆炸应不掉或掉 1 个泥土，实际 {d:?}");
        n += !d.is_empty() as u32;
        assert_eq!(dig(&rules, b, None, &mut rng), [("dirt", 1)], "玩家第 {i} 次挖");
    }
    assert!((400..=600).contains(&n), "2000 次爆炸里应有 400～600 次掉东西，实际 {n}");
}

// mod-loot / 条件 / 爆炸衰减
#[test]
fn explosion_decay_by_radius() {
    let rules = plain(json!([{"rolls": 1, "entries": [{
        "type": "minecraft:item",
        "name": "minecraft:dirt",
        "modifier": [set_count(40), {"type": "minecraft:explosion_decay"}],
    }]}]));
    let (b, mut rng) = (block("plain"), Rng(10));
    let mut sum = 0;
    for i in 0..200 {
        let d = blast(&rules, b, &mut rng);
        assert!(d.iter().all(|s| s.0 == "dirt"), "第 {i} 次爆炸：{d:?}");
        sum += total(&d);
        assert_eq!(dig(&rules, b, None, &mut rng), [("dirt", 40)], "玩家第 {i} 次挖");
    }
    let mean = sum as f64 / 200.0;
    assert!((8.0..=12.0).contains(&mean), "平均每次应掉 8～12 个，实际 {mean}");
}

/// 半空中的爆炸中心，在格子 [`CELL`] 的正中（地面在 y < 64，威力 4 碰不碰得到地面都不影响）。
const CENTER: DVec3 = DVec3::new(0.5, 80.5, 0.5);
const CELL: IVec3 = IVec3::new(0, 80, 0);

fn at(w: &Flat, p: IVec3) -> BlockId {
    Blocks::block(w, p.x, p.y, p.z)
}

/// `lv.events` 里掉出来的 `rmc_test_c:survivor` 一共几个；取完清空事件。
fn take_survivors(g: &mut Game) -> u32 {
    let n = total(&list(g.drops()).into_iter().filter(|s| s.0 == "rmc_test_c:survivor").collect());
    g.lv.events.clear();
    n
}

// mod-loot / 条件 / TNT 不衰减
#[test]
fn tnt_does_not_decay() {
    setup();
    let dir = RulesDir::new();
    let mut g = Game::new(&[], dir.path()).unwrap();
    let (b, p) = (block("survivor"), CELL + IVec3::X);
    for i in 0..20 {
        g.world.set(p, b);
        g.explode(CENTER, 4.0);
        assert_eq!(at(&g.world, p), AIR, "第 {i} 次应炸掉");
        assert_eq!(take_survivors(&mut g), 1, "第 {i} 次炸掉应掉 1 个");
    }
}

// mod-loot / 条件 / 爆炸里存活（带半径的爆炸走真实流程 `Edits::explode_with`，design.md D5）
#[test]
fn decaying_explosion_drops_fewer_than_destroyed() {
    setup();
    let dir = RulesDir::new();
    let mut g = Game::new(&[], dir.path()).unwrap();
    let b = block("survivor");
    // 中心周围一圈 26 格
    let shell: Vec<IVec3> =
        (0..27).map(|i| IVec3::new(i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1)).filter(|d| *d != IVec3::ZERO).map(|d| CELL + d).collect();
    let (mut destroyed, mut dropped) = (0, 0);
    for _ in 0..40 {
        for &p in &shell {
            g.world.set(p, b);
        }
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.explode_with(CENTER, 4.0, 4.0, sim::hooks::ExplosionInteraction::Block, 0, true);
        e.flush();
        let changed = e.finish();
        drop(e);
        for (p, id) in changed {
            g.world.set(IVec3::from(p), id);
        }
        destroyed += shell.iter().filter(|p| at(&g.world, **p) == AIR).count() as u32;
        dropped += take_survivors(&mut g);
    }
    assert_eq!(destroyed, 40 * 26, "前提：一圈方块每次都全炸掉");
    // 每个以 1/4 的概率存活：平均 260 个，标准差约 14
    assert!((190..=330).contains(&dropped), "炸掉 {destroyed} 个，应掉约四分之一，实际掉 {dropped} 个");
}

// mod-loot / 条件 / 爆炸里存活：贴墙的用立着的那种的表（`Blocks.wallVariant`），表里没写会炸没的就一个不少
#[test]
fn wall_variant_explodes_by_the_standing_table() {
    setup();
    let dir = RulesDir::new();
    let mut g = Game::new(&[], dir.path()).unwrap();
    let p = CELL + IVec3::X;
    for name in ["post", "wall_post"] {
        for i in 0..20 {
            g.world.set(p, block(name));
            let mut e = Edits::new(&g.world, &mut g.lv);
            e.explode_with(CENTER, 4.0, 4.0, sim::hooks::ExplosionInteraction::Block, 0, true);
            e.flush();
            let changed = e.finish();
            drop(e);
            for (p, id) in changed {
                g.world.set(IVec3::from(p), id);
            }
            assert_eq!(at(&g.world, p), AIR, "前提：{name} 第 {i} 次炸掉了");
            assert_eq!(take_survivors(&mut g), 1, "{name} 第 {i} 次");
        }
    }
}

// mod-loot / 条件 / 不支持的函数
#[test]
fn unsupported_function_drops_nothing() {
    let log = Capture::start();
    let rules = rules_of(&[("blocks/potion", json!({"type": "minecraft:block", "pools": [{"rolls": 1, "entries": [{
        "type": "minecraft:item",
        "name": "rmc_test_c:potion",
        "modifier": {"type": "minecraft:set_potion", "id": "minecraft:swiftness"},
    }]}]}))]);
    assert_eq!(dig(&rules, block("potion"), None, &mut Rng(11)), [], "用了不支持的函数的表不掉东西");
    let n = log.lines().iter().filter(|l| l.contains("rmc_test_c:blocks/potion") && l.contains("minecraft:set_potion")).count();
    assert_eq!(n, 1, "日志里应有一条同时含表名和 minecraft:set_potion 的警告，收到的：{:#?}", log.lines());
}

// mod-loot / 条件 / 要精准采集的模组方块
#[test]
fn silk_touch_only() {
    let by_predicate = json!({"type": "minecraft:match_tool", "predicate": {"predicates": {
        "minecraft:enchantments": [{"enchantments": "minecraft:silk_touch", "levels": {"min": 1}}],
    }}});
    let silk = enchanted("iron_pickaxe", "minecraft:silk_touch", 1);
    for (what, cond) in [("引用 can_silk_touch", json!("minecraft:tool/can_silk_touch")), ("match_tool 写着精准采集", by_predicate)] {
        let rules = plain(json!([{"rolls": 1, "entries": [
            {"type": "minecraft:item", "name": "rmc_test_c:plain", "condition": cond},
        ]}]));
        let (b, mut rng) = (block("plain"), Rng(17));
        assert_eq!(dig(&rules, b, silk.clone(), &mut rng), [("rmc_test_c:plain", 1)], "{what}：精准采集的镐");
        assert_eq!(dig(&rules, b, tool("iron_pickaxe"), &mut rng), [], "{what}：没有附魔的镐");
    }
}

// mod-loot / 条件 / 按等级的概率
#[test]
fn table_bonus_by_level() {
    let rules = plain(json!([{
        "rolls": 1,
        "condition": {"type": "minecraft:table_bonus", "enchantment": "minecraft:fortune", "chances": [0.0, 0.0, 0.0, 1.0]},
        "entries": [item("minecraft:dirt")],
    }]));
    let (b, mut rng) = (block("plain"), Rng(18));
    let [two, three] = [2, 3].map(|l| enchanted("iron_pickaxe", "minecraft:fortune", l));
    for i in 0..100 {
        assert_eq!(dig(&rules, b, three.clone(), &mut rng), [("dirt", 1)], "时运 III 第 {i} 次");
        assert_eq!(dig(&rules, b, two.clone(), &mut rng), [], "时运 II 第 {i} 次");
    }
}

// ---------------- 旧键不起作用 ----------------

// mod-loot / 旧键不起作用 / 旧写法的双层台阶掉一个
#[test]
fn old_style_double_slab_drops_one() {
    let log = Capture::start();
    let rules = rules_of(&[("blocks/old_slab", json!({"type": "minecraft:block", "pools": [{
        "bonus_rolls": 0.0,
        "rolls": 1.0,
        "entries": [{
            "type": "minecraft:item",
            "name": "rmc_test_c:old_slab",
            "functions": [
                {
                    "function": "minecraft:set_count",
                    "add": false,
                    "count": 2.0,
                    "conditions": [{
                        "condition": "minecraft:block_state_property",
                        "block": "rmc_test_c:old_slab",
                        "properties": {"on": "true"},
                    }],
                },
                {"function": "minecraft:explosion_decay"},
            ],
        }],
    }]}))]);
    let double = reg().with(block("old_slab"), "on", "true");
    assert_eq!(dig(&rules, double, None, &mut Rng(12)), [("rmc_test_c:old_slab", 1)]);
    let about: Vec<String> = log.lines().into_iter().filter(|l| l.contains("old_slab")).collect();
    assert!(about.is_empty(), "日志里不应有关于这张表的警告，实际：{about:#?}");
}

// mod-loot / 旧键不起作用 / 旧写法的爆炸条件
#[test]
fn old_style_survives_explosion_is_ignored() {
    let rules = plain(json!([{
        "rolls": 1,
        "conditions": [{"condition": "minecraft:survives_explosion"}],
        "entries": [item("minecraft:dirt")],
    }]));
    let (b, mut rng) = (block("plain"), Rng(13));
    for i in 0..100 {
        assert_eq!(blast(&rules, b, &mut rng), [("dirt", 1)], "第 {i} 次爆炸");
    }
}
