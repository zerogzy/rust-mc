//! 场景测试：mod-recipes（openspec 变更 mod-recipes-loot，规格 `specs/mod-recipes/spec.md`，design.md D1、D2）。
//!
//! 单独成一个程序：全局模组 jar 表和规则表一个进程只能装一次，这里要装自己拼的 jar（熔炉、营火的配方）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景；没有场景、只在需求文字里的写「（需求文字）」。
//! 「切石机界面」「配方书和配方查看界面」在 client 那边，「Macaw 的 960 条」读本机 jar，都不在这个文件里。
//!
//! 约定：
//! - 只查规则表的，用 `rules::build_with(&jars, &hooks.data_types())` 自己建，每个测试拼自己的假 jar，不碰全局 `rules()`；
//! - 真的在熔炉、营火里烧的走 [`Game`]，读全局 `rules()`：[`setup`] 在用到它之前装一次全局 jar 表（[`GAME_RECIPES`]）和注册表；
//! - 登记 `rmc_test_a:crushing` 的 [`CRUSH`] 只用来建 `Hooks`（方块物品来自全局注册表里 modtest 的 `rmc_test_a`）；
//! - 第几刻从放好东西以后的第 1 刻数起；
//! - 警告用 `world::log::Capture` 收。它会收到并行的别的测试的警告，所以每个测试的配方名字都不一样。

use glam::{DVec3, IVec3};
use modtest::modjar::{self, Jars};
use modtest::{Game, RulesDir, stack};
use serde_json::Value;
use sim::hooks::{Env, Hooks, ModDef, Registrar};
use sim::item::{Slot, Stack};
use sim::recipes::{Recipe, RecipeCx, RecipeType};
use sim::rules::{Ids, Rules, build_with, rules};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use world::BlockId;
use world::log::Capture;

// ---------------- 假 jar ----------------

/// 系统临时目录下的 `rmc-test-<进程号>-<序号>-recipes`，丢掉时连同里面的文件删掉。
struct Temp(PathBuf);

impl Temp {
    fn new() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("rmc-test-{}-{n}-recipes", std::process::id()));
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

/// 在 `dir` 里拼一个 modId 是 `rmc_test_a` 的 jar，配方 (名字, json) 放在 `data/rmc_test_a/recipe/<名字>.json`，扫出来。
fn fake_jar(dir: &Path, recipes: &[(&str, &str)]) -> Jars {
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_a\"\nversion=\"1.0\"\n";
    let f = std::fs::File::create(dir.join("rmc-test-a.jar")).expect("建假 jar");
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut put = |name: &str, text: &str| {
        z.start_file(name, opt).expect("写 zip 条目");
        z.write_all(text.as_bytes()).expect("写 zip 条目");
    };
    put("META-INF/neoforge.mods.toml", toml);
    for (name, json) in recipes {
        serde_json::from_str::<Value>(json).unwrap_or_else(|e| panic!("测试写的 {name}.json 不是有效的 json：{e}"));
        put(&format!("data/rmc_test_a/recipe/{name}.json"), json);
    }
    z.finish().expect("写完 zip");
    let j = Jars::scan(dir).unwrap_or_else(|e| panic!("扫假 jar 失败：{e}"));
    assert!(j.by_mod("rmc_test_a").is_some(), "前提：应认出假模组 rmc_test_a");
    j
}

// ---------------- 测试模组 ----------------

/// 粉碎配方：一格材料，出一堆东西。
struct Crush {
    need: Ids,
    out: Stack,
}

impl Recipe for Crush {
    fn matches(&self, input: &[Slot]) -> bool {
        input.first().cloned().flatten().is_some_and(|s| self.need.contains(&s.id))
    }
    fn assemble(&self, _input: &[Slot]) -> Slot {
        Some(self.out.clone())
    }
}

/// [`parse_crush`] 缺材料时给的错误。
const NO_INGREDIENT: &str = "粉碎配方没写材料";

fn parse_crush(json: &Value, cx: &RecipeCx) -> Result<Crush, String> {
    let need = cx.ingredient(json.get("ingredient").ok_or(NO_INGREDIENT)?)?;
    let out = cx.result(json.get("result").ok_or("粉碎配方没写产出")?)?;
    Ok(Crush { need, out })
}

static CRUSHING: OnceLock<RecipeType<Crush>> = OnceLock::new();

/// 登记类型和序列化器 `rmc_test_a:crushing`。
static CRUSH: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_crush };

fn init_crush(r: &mut Registrar) {
    let t = r.recipe_type::<Crush>("crushing");
    r.recipe_serializer("crushing", t, parse_crush);
    let _ = CRUSHING.set(t);
}

/// 序列化器 `crushing` 登记两次（类型只登记一次，名字不同，报错里的 `crushing` 只能来自序列化器）。
static TWO_SERIALIZERS: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_two_serializers };

fn init_two_serializers(r: &mut Registrar) {
    let t = r.recipe_type::<Crush>("crush_type");
    r.recipe_serializer("crushing", t, parse_crush);
    r.recipe_serializer("crushing", t, parse_crush);
}

/// 类型 `grinding` 登记两次。
static TWO_TYPES: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_two_types };

fn init_two_types(r: &mut Registrar) {
    r.recipe_type::<Crush>("grinding");
    r.recipe_type::<Crush>("grinding");
}

fn hooks(m: &ModDef) -> Result<Hooks, String> {
    let dir = RulesDir::new();
    sim::hooks::build(&[m], &Env { rules_dir: dir.path().to_path_buf() })
}

// ---------------- 全局 ----------------

/// 全局 jar 表里的配方（熔炉、营火真烧用的）：widget 能在熔炉和营火里烧，toggle 只有 blasting 配方，keyhole 只有 smoking 配方。
const GAME_RECIPES: [(&str, &str); 4] = [
    (
        "game_smelt",
        r#"{"type": "minecraft:smelting", "ingredient": "rmc_test_a:widget", "result": {"id": "minecraft:gold_ingot", "count": 2}, "cookingtime": 40}"#,
    ),
    (
        "game_campfire",
        r#"{"type": "minecraft:campfire_cooking", "ingredient": "rmc_test_a:widget", "result": {"id": "minecraft:gold_ingot", "count": 2}, "cookingtime": 30}"#,
    ),
    (
        "game_blast",
        r#"{"type": "minecraft:blasting", "ingredient": "rmc_test_a:toggle", "result": {"id": "minecraft:gold_ingot", "count": 2}, "cookingtime": 40}"#,
    ),
    (
        "game_smoke",
        r#"{"type": "minecraft:smoking", "ingredient": "rmc_test_a:keyhole", "result": {"id": "minecraft:gold_ingot", "count": 2}, "cookingtime": 40}"#,
    ),
];

/// 装上全局的 jar 表、注册表，建好全局规则表。一个进程只做一次，每个测试最先调。
fn setup() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let dir = Temp::new();
        modjar::install(fake_jar(&dir.0, &GAME_RECIPES)).unwrap_or_else(|e| panic!("装全局 jar 表：{e}"));
        modtest::install_test_mods();
        // 趁假 jar 还在，把全局规则表建好
        rules();
    });
}

/// 用装着这些配方的假 jar 和 [`CRUSH`] 建规则表，返回它和建表时收到的警告。
fn table(recipes: &[(&str, &str)]) -> (Rules, Vec<String>) {
    setup();
    let types = hooks(&CRUSH).unwrap_or_else(|e| panic!("建测试模组：{e}")).data_types();
    let dir = Temp::new();
    let jars = fake_jar(&dir.0, recipes);
    let log = Capture::start();
    let r = build_with(&jars, &types);
    (r, log.lines())
}

fn crushing() -> RecipeType<Crush> {
    *CRUSHING.get().expect("前提：CRUSH 初始化过")
}

/// 拿一个 `name` 去查粉碎配方：(配方 id, 产出)。
fn crush(r: &Rules, name: &str) -> Option<(String, Slot)> {
    let input = [Some(stack(name, 1))];
    r.recipe_for(crushing(), &input).map(|h| (h.id.clone(), h.value.assemble(&input)))
}

fn crush_ids(r: &Rules) -> Vec<&str> {
    r.recipes(crushing()).iter().map(|h| h.id.as_str()).collect()
}

/// 有一条警告同时含有 `parts` 里的每一个。
#[track_caller]
fn assert_warned(log: &[String], parts: &[&str]) {
    assert!(log.iter().any(|l| parts.iter().all(|p| l.contains(p))), "日志里应有一条同时含有 {parts:?} 的警告，收到的：{log:#?}");
}

fn id(name: &str) -> BlockId {
    stack(name, 1).id
}

// ---------------- 注册配方类型和序列化器 ----------------

// mod-recipes / 注册配方类型和序列化器 / 自定义类型的配方能查到
#[test]
fn custom_type_is_found() {
    let (r, _) = table(&[(
        "crush_stone",
        r#"{"type": "rmc_test_a:crushing", "ingredient": "minecraft:stone", "result": {"id": "minecraft:cobblestone", "count": 2}}"#,
    )]);
    assert_eq!(crush_ids(&r), ["rmc_test_a:crush_stone"]);
    assert_eq!(crush(&r, "stone"), Some(("rmc_test_a:crush_stone".to_string(), Some(stack("cobblestone", 2)))));
    assert_eq!(crush(&r, "dirt"), None, "泥土对不上这条配方");
    let by_id = r.recipe_by_id(crushing(), "rmc_test_a:crush_stone").expect("按 id 应能查到");
    assert_eq!(by_id.value.out, stack("cobblestone", 2));
    assert!(r.recipe_by_id(crushing(), "rmc_test_a:crush_dirt").is_none(), "没有的 id 查不到");
}

// mod-recipes / 注册配方类型和序列化器 / 两条都对得上时取第一条
#[test]
fn first_match_wins() {
    // jar 里先写 b_second：先后按路径排，不按写进 zip 的次序
    let (r, _) = table(&[
        ("b_second", r#"{"type": "rmc_test_a:crushing", "ingredient": "minecraft:stone", "result": {"id": "minecraft:dirt"}}"#),
        ("a_first", r#"{"type": "rmc_test_a:crushing", "ingredient": "minecraft:stone", "result": {"id": "minecraft:cobblestone"}}"#),
    ]);
    assert_eq!(crush(&r, "stone"), Some(("rmc_test_a:a_first".to_string(), Some(stack("cobblestone", 1)))));
    assert_eq!(crush_ids(&r), ["rmc_test_a:a_first", "rmc_test_a:b_second"]);
}

// mod-recipes / 注册配方类型和序列化器 / 序列化器重名
#[test]
fn duplicate_serializer_fails_startup() {
    setup();
    let Err(e) = hooks(&TWO_SERIALIZERS) else { panic!("序列化器 crushing 登记两次，启动应失败") };
    assert!(e.contains("rmc_test_a:crushing"), "报错里应含有 rmc_test_a:crushing，实际：{e}");
}

// mod-recipes / 注册配方类型和序列化器 /（需求文字）同一个 id 的类型注册两次报错
#[test]
fn duplicate_type_fails_startup() {
    setup();
    let Err(e) = hooks(&TWO_TYPES) else { panic!("类型 grinding 登记两次，启动应失败") };
    assert!(e.contains("rmc_test_a:grinding"), "报错里应含有 rmc_test_a:grinding，实际：{e}");
}

// mod-recipes / 注册配方类型和序列化器 / 解析出错的配方
#[test]
fn parse_error_skips_only_that_recipe() {
    let (r, log) = table(&[
        ("broken_crush", r#"{"type": "rmc_test_a:crushing", "result": {"id": "minecraft:cobblestone"}}"#),
        ("good_crush", r#"{"type": "rmc_test_a:crushing", "ingredient": "minecraft:stone", "result": {"id": "minecraft:cobblestone"}}"#),
    ]);
    assert_eq!(crush_ids(&r), ["rmc_test_a:good_crush"]);
    assert_eq!(crush(&r, "stone").map(|c| c.0).as_deref(), Some("rmc_test_a:good_crush"));
    assert_warned(&log, &["rmc_test_a:broken_crush", NO_INGREDIENT]);
}

// mod-recipes / 注册配方类型和序列化器 / 没有登记的类型
#[test]
fn unregistered_type_is_skipped() {
    let (r, log) = table(&[(
        "mystery",
        r#"{"type": "rmc_test_a:unknown", "ingredient": "minecraft:stone", "result": {"id": "minecraft:cobblestone"}}"#,
    )]);
    assert!(crush_ids(&r).is_empty(), "没登记的类型不该归到 crushing：{:?}", crush_ids(&r));
    assert_warned(&log, &["rmc_test_a:mystery", "rmc_test_a:unknown"]);
}

// ---------------- 材料和产出的解析 ----------------

// mod-recipes / 材料和产出的解析 / 标签和列表
#[test]
fn ingredient_tag_and_list() {
    let (r, _) = table(&[
        ("by_tag", r##"{"type": "rmc_test_a:crushing", "ingredient": "#minecraft:planks", "result": {"id": "minecraft:stick"}}"##),
        ("by_list", r#"{"type": "rmc_test_a:crushing", "ingredient": ["minecraft:dirt", "minecraft:stone"], "result": {"id": "minecraft:cobblestone"}}"#),
    ]);
    let which = |n: &str| crush(&r, n).map(|c| c.0);
    assert_eq!(which("oak_planks").as_deref(), Some("rmc_test_a:by_tag"));
    assert_eq!(which("dirt").as_deref(), Some("rmc_test_a:by_list"));
    assert_eq!(which("stone").as_deref(), Some("rmc_test_a:by_list"));
    assert_eq!(which("cobblestone"), None, "圆石两条都对不上");
}

// mod-recipes / 材料和产出的解析 / 产出的数量越界
#[test]
fn result_count_out_of_range() {
    let (r, log) = table(&[(
        "count_100",
        r#"{"type": "rmc_test_a:crushing", "ingredient": "minecraft:stone", "result": {"id": "minecraft:cobblestone", "count": 100}}"#,
    )]);
    assert!(crush_ids(&r).is_empty(), "count 是 100 的不该加载：{:?}", crush_ids(&r));
    assert_warned(&log, &["rmc_test_a:count_100"]);
}

// mod-recipes / 材料和产出的解析 /（需求文字）count 缺省 1、范围 1～99
#[test]
fn result_count_limits() {
    let (r, log) = table(&[
        ("count_0", r#"{"type": "rmc_test_a:crushing", "ingredient": "minecraft:stone", "result": {"id": "minecraft:cobblestone", "count": 0}}"#),
        ("count_99", r#"{"type": "rmc_test_a:crushing", "ingredient": "minecraft:stone", "result": {"id": "minecraft:cobblestone", "count": 99}}"#),
        ("count_default", r#"{"type": "rmc_test_a:crushing", "ingredient": "minecraft:stone", "result": {"id": "minecraft:cobblestone"}}"#),
    ]);
    let got: Vec<(&str, u8)> = r.recipes(crushing()).iter().map(|h| (h.id.as_str(), h.value.out.count)).collect();
    assert_eq!(got, [("rmc_test_a:count_99", 99), ("rmc_test_a:count_default", 1)]);
    assert_warned(&log, &["rmc_test_a:count_0"]);
}

// ---------------- 切石机 ----------------

// mod-recipes / 切石机配方 / 切石机里能选
#[test]
fn stonecutting_is_appended() {
    let (without, _) = table(&[]);
    let (with, _) = table(&[(
        "cut_widget",
        r#"{"type": "minecraft:stonecutting", "ingredient": "minecraft:stone", "result": {"id": "rmc_test_a:widget", "count": 2}}"#,
    )]);
    let old = without.cut(id("stone"));
    assert!(!old.is_empty(), "前提：石头原来就有切石配方");
    let mut want = old.to_vec();
    want.push(stack("rmc_test_a:widget", 2));
    assert_eq!(with.cut(id("stone")), want, "应该是原有的配方在前，最后多一项 2 个 widget");
}

// ---------------- 炉子和营火：规则表 ----------------

/// 熔炉、营火各自烧 `name` 的结果。
fn stations(r: &Rules, name: &str) -> [Option<(Stack, i32)>; 2] {
    let i = id(name);
    [r.cook_in("furnace", i), r.campfire_cook(i).map(|(s, t)| (s, i32::from(t)))]
}

// mod-recipes / 炉子和营火的配方 / 没有高炉和烟熏炉
#[test]
fn blasting_and_smoking_are_skipped() {
    let (r, log) = table(&[
        ("only_blast", r#"{"type": "minecraft:blasting", "ingredient": "rmc_test_a:widget", "result": {"id": "minecraft:gold_ingot"}, "cookingtime": 40}"#),
        ("only_smoke", r#"{"type": "minecraft:smoking", "ingredient": "rmc_test_a:toggle", "result": {"id": "minecraft:gold_ingot"}, "cookingtime": 40}"#),
    ]);
    assert_eq!(stations(&r, "rmc_test_a:widget"), [const { None }; 2], "只有 blasting 配方的，熔炉和营火都不能烧");
    assert_eq!(stations(&r, "rmc_test_a:toggle"), [const { None }; 2], "只有 smoking 配方的，熔炉和营火都不能烧");
    assert_warned(&log, &["rmc_test_a:only_blast", "minecraft:blasting"]);
    assert_warned(&log, &["rmc_test_a:only_smoke", "minecraft:smoking"]);
}

// mod-recipes / 炉子和营火的配方 /（需求文字）smelting、campfire_cooking 分别只在熔炉、营火里能用，时间是 cookingtime
#[test]
fn each_type_has_its_own_station() {
    let (r, _) = table(&[
        ("own_smelting", r#"{"type": "minecraft:smelting", "ingredient": "rmc_test_a:widget", "result": {"id": "minecraft:gold_ingot"}, "cookingtime": 41}"#),
        ("own_campfire", r#"{"type": "minecraft:campfire_cooking", "ingredient": "rmc_test_b:gadget", "result": {"id": "minecraft:gold_ingot"}, "cookingtime": 44}"#),
    ]);
    let gold = |time: i32| Some((stack("gold_ingot", 1), time));
    assert_eq!(stations(&r, "rmc_test_a:widget"), [gold(41), None], "smelting 只在熔炉");
    assert_eq!(stations(&r, "rmc_test_b:gadget"), [None, gold(44)], "campfire_cooking 只在营火");
}

// mod-recipes / 炉子和营火的配方 /（需求文字）原有的配方优先
#[test]
fn existing_recipes_come_first() {
    let (r, _) = table(&[
        ("clash_smelting", r#"{"type": "minecraft:smelting", "ingredient": "minecraft:raw_iron", "result": {"id": "minecraft:gold_ingot", "count": 2}, "cookingtime": 40}"#),
        ("clash_campfire", r#"{"type": "minecraft:campfire_cooking", "ingredient": "minecraft:beef", "result": {"id": "minecraft:gold_ingot", "count": 2}, "cookingtime": 30}"#),
    ]);
    assert_eq!(r.cook_in("furnace", id("raw_iron")), Some((stack("iron_ingot", 1), 200)), "粗铁还是烧成铁锭");
    assert_eq!(r.campfire_cook(id("beef")), Some((stack("cooked_beef", 1), 600)), "生牛肉还是烤成牛排");
}

// mod-recipes / 炉子和营火的配方 / 缺时间
#[test]
fn missing_cookingtime_is_skipped() {
    let (r, log) = table(&[(
        "no_time",
        r#"{"type": "minecraft:smelting", "ingredient": "rmc_test_a:widget", "result": {"id": "minecraft:gold_ingot"}}"#,
    )]);
    assert_eq!(stations(&r, "rmc_test_a:widget"), [const { None }; 2], "没有 cookingtime 的不该加载");
    assert_warned(&log, &["rmc_test_a:no_time", "cookingtime"]);
}

// mod-recipes / 炉子和营火的配方 / 没有机器的类型
#[test]
fn type_without_machine_is_skipped() {
    let (r, log) = table(&[(
        "smith_widget",
        r#"{"type": "minecraft:smithing_transform", "template": "minecraft:stick", "base": "rmc_test_a:widget", "addition": "minecraft:gold_ingot", "result": {"id": "rmc_test_a:toggle"}}"#,
    )]);
    assert_eq!(stations(&r, "rmc_test_a:widget"), [const { None }; 2], "锻造配方不该进炉子和营火");
    assert!(r.cut(id("rmc_test_a:widget")).is_empty(), "锻造配方不该进切石机");
    assert_warned(&log, &["rmc_test_a:smith_widget", "minecraft:smithing_transform"]);
}

// ---------------- 炉子和营火：真的烧 ----------------

/// 熔炉、营火放在哪。
const AT: IVec3 = IVec3::new(2, 64, 0);

fn new_game(dir: &RulesDir) -> Game {
    setup();
    Game::new(&[], dir.path()).unwrap_or_else(|e| panic!("建一局：{e}"))
}

/// 在 [`AT`] 放一个灭着的熔炉，里面是 [原料, 燃料, 产出]。
fn furnace(g: &mut Game, items: [Slot; 3]) {
    let r = world::reg();
    let state = r.with(modtest::block("furnace"), "lit", "false");
    g.world.set(AT, state);
    // 登记方块实体（以后每刻都走它）
    g.lv.adopt(AT, state);
    g.lv.entities.get_mut(&AT).expect("前提：熔炉有方块实体").items = items.to_vec();
}

/// [`AT`] 那格方块实体里的东西。
fn items(g: &Game) -> Vec<Slot> {
    g.lv.entities.get(&AT).expect("方块实体还在").items.clone()
}

// mod-recipes / 炉子和营火的配方 / 熔炉烧模组的配方
#[test]
fn furnace_smelts_mod_recipe() {
    let dir = RulesDir::new();
    let mut g = new_game(&dir);
    furnace(&mut g, [Some(stack("rmc_test_a:widget", 1)), Some(stack("coal", 1)), None]);
    g.tick(39);
    assert_eq!(items(&g)[2], None, "第 39 刻产出格应该还是空的");
    assert_eq!(items(&g)[0], Some(stack("rmc_test_a:widget", 1)), "第 39 刻原料还在");
    g.tick(2);
    assert_eq!(items(&g)[2], Some(stack("gold_ingot", 2)), "第 41 刻产出格应该有 2 个金锭");
    assert_eq!(items(&g)[0], None, "第 41 刻原料格应该空了");
}

// mod-recipes / 炉子和营火的配方 / 放不下整份就不烧
#[test]
fn furnace_waits_for_room_for_whole_result() {
    let dir = RulesDir::new();
    let mut g = new_game(&dir);
    let start = [Some(stack("rmc_test_a:widget", 1)), Some(stack("coal", 1)), Some(stack("gold_ingot", 63))];
    furnace(&mut g, start.clone());
    g.tick(100);
    assert_eq!(items(&g), start, "63 + 2 放不下：过 100 刻，金锭还是 63 个，widget 和煤都没动");
}

// mod-recipes / 炉子和营火的配方 / 放不下整份就不烧（对照：刚好放得下的要烧）
#[test]
fn furnace_fills_stack_exactly() {
    let dir = RulesDir::new();
    let mut g = new_game(&dir);
    furnace(&mut g, [Some(stack("rmc_test_a:widget", 1)), Some(stack("coal", 1)), Some(stack("gold_ingot", 62))]);
    g.tick(41);
    assert_eq!(items(&g)[2], Some(stack("gold_ingot", 64)), "62 + 2 刚好放得下");
    assert_eq!(items(&g)[0], None, "原料用掉了");
}

// mod-recipes / 炉子和营火的配方 / 没有高炉和烟熏炉（真放进熔炉）
#[test]
fn furnace_does_not_burn_blasting_or_smoking_recipe() {
    for (name, ty) in [("rmc_test_a:toggle", "blasting"), ("rmc_test_a:keyhole", "smoking")] {
        let dir = RulesDir::new();
        let mut g = new_game(&dir);
        let start = [Some(stack(name, 1)), Some(stack("coal", 1)), None];
        furnace(&mut g, start.clone());
        g.tick(100);
        assert_eq!(items(&g), start, "只有 {ty} 配方的 {name}，熔炉过 100 刻也不该烧");
    }
}

// mod-recipes / 炉子和营火的配方 / 营火
#[test]
fn campfire_cooks_mod_recipe() {
    let dir = RulesDir::new();
    let mut g = new_game(&dir);
    let state = world::reg().with(modtest::block("campfire"), "lit", "true");
    assert!(world::reg().is(state, "lit", "true"), "前提：营火点着");
    g.world.set(AT, state);
    g.lv.adopt(AT, state);
    g.held = Some(stack("rmc_test_a:widget", 1));
    g.right_click(AT, sim::place::UP, AT.as_dvec3() + DVec3::new(0.5, 0.4, 0.5));
    assert_eq!(g.held, None, "手里的 widget 应该放上去了");
    assert_eq!(items(&g).into_iter().flatten().collect::<Vec<_>>(), [stack("rmc_test_a:widget", 1)], "营火上应该有 1 个 widget");
    let gold = |g: &Game| g.drops().iter().filter(|s| s.name() == "gold_ingot").map(|s| s.count as u32).sum::<u32>();
    g.tick(29);
    assert_eq!(gold(&g), 0, "第 29 刻还没烤好");
    g.tick(1);
    assert_eq!(gold(&g), 2, "30 刻后应该掉出 2 个金锭，掉出来的：{:?}", g.drops());
    assert_eq!(g.drops().iter().map(|s| s.count as u32).sum::<u32>(), 2, "除了 2 个金锭不该掉别的：{:?}", g.drops());
    assert!(items(&g).iter().all(|s| s.is_none()), "营火上应该空了：{:?}", items(&g));
}
