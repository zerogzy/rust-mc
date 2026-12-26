//! 场景测试：entity-types「自然生成的登记」（openspec 变更 mod-entities，specs/entity-types/spec.md，design.md D11、D14）。
//!
//! 单独成一个程序：全局模组 jar 表和注册表一个进程只能装一次，这里要装自己拼的 jar 和本文件的 `rmc_test_e`。
//!
//! 5 个场景各一个测试。写法：
//! - 文件里定义测试模组 `rmc_test_e`（[`TEST_E`]）：注册类型 `critter`（属性取动物的默认值）、群系修改器类型
//!   `rmc_test_e:add`（[`add_modifier`]：`biomes` 里有这个气候带时，加 `spawners` 里的生成项）、`critter` 的生成位置规则
//!   "脚下是草方块"（[`on_grass`]），再订阅生物生成事件记下（种类, 原因）（[`SPAWNED`]，按线程记）。
//! - 名单的三个场景（"修改器加的生成项进了名单""经过标签文件再指到群系标签""没人登记的修改器类型"）各自在
//!   `rmc-test-` 开头的临时目录里现场拼一个 jar，用 `sim::hooks::build_all_in` 建（不装全局）。
//! - 位置规则的两个场景要全局装着 `critter` 和含它的生成名单：[`setup`] 先拼一个 jar（修改器：`critter` 权重 7、
//!   一群 2～3 只、包含 `#c:is_snowy`），装成全局的模组 jar 表，再 `modtest::install_test_mods_with(&[&TEST_E])`。
//!   全局 jar 表一直开着里面的 jar，所以这个临时目录（`rmc-test-<进程号>-<序号>-spawns-global`）不交给 `Temp` 删，
//!   装完以后试着删一次（实测 Windows 上也删得掉）；万一删不掉留下了，下一次运行 [`setup`] 时清掉以前留下的。
//! - 每个测试都先调 [`setup`]，免得别的测试先碰了全局注册表、把它按没有 `rmc_test_e` 的样子装上。

use glam::IVec3;
use modtest::{Flat, Game, RulesDir};
use sim::hooks::{Env, ModDef, MobSpawn, Prio, Registrar, Why, build_all_in};
use sim::level::View;
use sim::mob::Kind;
use sim::mob::kind::builtin_locals;
use sim::mob::types::{AttributeSupplier, Band, BiomeLookup, EntityClass, EntityTypeBuilder, Heightmap, MobCategory, Operation, SpawnCtx, SpawnPlacementType, SpawnTable, SpawnerData, in_holder_set};
use std::cell::RefCell;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use world::climate::Climate;

// ---------------- 测试模组 rmc_test_e ----------------

/// 测试模组 `rmc_test_e`（见文件头）。
static TEST_E: ModDef = ModDef { id: "rmc_test_e", deps: &[], init: init_e };

thread_local! {
    /// 本线程里触发过的生物生成事件：(种类, 原因)。
    static SPAWNED: RefCell<Vec<(Kind, Why)>> = const { RefCell::new(Vec::new()) };
}

fn init_e(r: &mut Registrar) {
    let critter = r.entity_type("critter", EntityTypeBuilder::of(EntityClass::animal(), MobCategory::Creature).sized(0.4, 0.95));
    r.entity_attributes(critter, AttributeSupplier::animal());
    r.biome_modifier_serializer("add", add_modifier);
    r.spawn_placement(critter, SpawnPlacementType::OnGround, Heightmap::MotionBlockingNoLeaves, on_grass, Operation::And);
    r.on::<MobSpawn>(Prio::Normal, |ev, _| SPAWNED.with(|l| l.borrow_mut().push((ev.kind, ev.why))));
}

/// 修改器类型 `rmc_test_e:add`：`biomes`（`HolderSet<Biome>`）里有这个气候带时，加 `spawners` 里的生成项（一项或一串）。
fn add_modifier(v: &serde_json::Value, lookup: &dyn BiomeLookup) -> Result<Vec<SpawnerData>, String> {
    let biomes = v.get("biomes").ok_or("修改器没有 biomes")?;
    if !in_holder_set(lookup, biomes) {
        return Ok(Vec::new());
    }
    SpawnerData::list_from_json(v.get("spawners").ok_or("修改器没有 spawners")?, lookup)
}

/// `critter` 的生成位置规则：脚下是草方块。
fn on_grass(c: &SpawnCtx) -> bool {
    world::blocks::reg().block(c.below).name == "grass_block"
}

// ---------------- 临时目录和测试 jar ----------------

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

const TOML: &str = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_e\"\nversion=\"1.0\"\n";

/// 修改器文件的路径（jar 里的条目名）。
fn modifier_path(name: &str) -> String {
    format!("data/rmc_test_e/neoforge/biome_modifier/{name}.json")
}

/// 修改器 `rmc_test_e:add`：给 `biomes` 加 `critter` 权重 7、一群 2～3 只（26.3 的写法）。
fn critter_modifier(biomes: &str) -> String {
    format!(
        r#"{{
    "type": "rmc_test_e:add",
    "biomes": "{biomes}",
    "spawners": {{"type": "rmc_test_e:critter", "weight": 7, "count": {{"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 3}}}}
}}"#
    )
}

/// 在 `dir` 里拼一个声明 modId `rmc_test_e` 的 jar，再放上这些数据文件（条目名, 内容），扫成 jar 表。
fn jar_with(dir: &Path, files: &[(String, String)]) -> modjar::Jars {
    let path = dir.join("rmc-test-e.jar");
    let f = std::fs::File::create(&path).unwrap_or_else(|e| panic!("建 {} 失败：{e}", path.display()));
    let mut z = zip::ZipWriter::new(f);
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("META-INF/neoforge.mods.toml", opt).expect("写 zip 条目");
    z.write_all(TOML.as_bytes()).expect("写 zip 条目");
    for (name, body) in files {
        z.start_file(name.as_str(), opt).expect("写 zip 条目");
        z.write_all(body.as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let j = modjar::Jars::scan(dir).unwrap_or_else(|e| panic!("扫测试 jar 失败：{e}"));
    assert!(j.by_mod("rmc_test_e").is_some(), "应认出测试模组 rmc_test_e 的 jar");
    j
}

/// 每个测试先调：拼全局用的 jar（修改器包含 `#c:is_snowy`）、装成全局 jar 表，再装 `rmc_test_a`、`rmc_test_b`、`rmc_test_e`。
/// 一个进程只做一次。
fn setup() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        // 先清掉以前几次运行留下的（那些进程已经结束，jar 不再开着；还开着的删不掉，不影响）
        if let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("rmc-test-") && name.ends_with("-spawns-global") {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        let dir = Temp::new("spawns-global");
        let j = jar_with(dir.path(), &[(modifier_path("critters"), critter_modifier("#c:is_snowy"))]);
        let p = dir.path().to_path_buf();
        // 不让 Temp 删：全局 jar 表开着这个 jar（见文件头）
        std::mem::forget(dir);
        modjar::install(j).expect("装全局模组 jar 表");
        modtest::install_test_mods_with(&[&TEST_E]);
        // 数据文件已经在建注册表时读完；删不掉就留到下一次运行时清
        let _ = std::fs::remove_dir_all(&p);
    });
}

/// 用 `rmc_test_e` 和给的 jar 表建一份（不装），必须成功。
fn build_with(jars: &modjar::Jars) -> sim::hooks::Built {
    let rules = RulesDir::new();
    build_all_in(&[&TEST_E], &Env { rules_dir: rules.path().to_path_buf() }, jars).unwrap_or_else(|e| panic!("启动应成功，结果失败：{e}"))
}

/// 建出来的这一份里 `rmc_test_e:critter` 的种类。
fn critter_in(b: &sim::hooks::Built) -> Kind {
    b.entities.iter().find(|t| t.id.to_string() == "rmc_test_e:critter").expect("rmc_test_e:critter 已注册").kind
}

/// 寒冷带是原有的再接 `(critter, 7)`。
fn assert_cold_has_critter(t: &SpawnTable, critter: Kind) {
    let mut want = builtin_locals(Band::Cold).to_vec();
    assert_eq!(want.len(), 5, "寒冷带原有 5 项");
    want.push((critter, 7));
    assert_eq!(t.list(Band::Cold), &want[..], "寒冷带的名单是原有 5 项后面多一项 critter 权重 7");
}

/// 除寒冷带以外的四个带名单不变。
fn assert_others_unchanged(t: &SpawnTable) {
    for b in [Band::Dry, Band::Cool, Band::Temperate, Band::Hot] {
        assert_eq!(t.list(b), builtin_locals(b), "{b:?} 的名单应不变");
    }
}

// ---------------- 寒冷带的测试世界 ----------------

/// 寒冷带：方块、光照照 [`Flat`]，气候换成寒冷带的。
struct Cold<'a>(&'a Flat);

impl View for Cold<'_> {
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
        Climate { temp: 0.1, rain: true, lapse: 0.0, from: 0 }
    }
}

/// 放一群的位置。
const AT: (i32, i32) = (8, 8);

/// 用 `rmc_test_e` 建一局，地面是草地（y = 63 草方块）。`snow` 为真时把 `AT` 周围 21×21 的地表（y = 63）换成雪块
/// （`spawn_group` 在 ±5 格内找落脚点）。在寒冷带的 `AT` 放一群 `critter`，返回 (生出来的种类, 本线程记下的生成事件)。
fn spawn_critters(snow: bool) -> (Vec<Kind>, Vec<(Kind, Why)>) {
    setup();
    let critter = Kind::named("rmc_test_e:critter").expect("rmc_test_e:critter 已注册");
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_E], rules.path()).expect("用 rmc_test_e 建一局");
    g.world.grass = true;
    if snow {
        let s = modtest::block("snow_block");
        for dz in -10..=10 {
            for dx in -10..=10 {
                g.world.set(IVec3::new(AT.0 + dx, 63, AT.1 + dz), s);
            }
        }
    }
    let cold = Cold(&g.world);
    assert_eq!(Band::of(&cold.climate(AT.0, AT.1), cold.roof(AT.0, AT.1)), Band::Cold, "测试世界应是寒冷带");
    let want_ground = if snow { "snow_block" } else { "grass_block" };
    assert_eq!(world::blocks::reg().block(View::block(&cold, IVec3::new(AT.0, 63, AT.1))).name, want_ground, "地表方块");
    SPAWNED.with(|l| l.borrow_mut().clear());
    let env = g.env();
    g.mobs.spawn_group(&cold, critter, AT.0, AT.1, &env);
    let kinds = g.mobs.list.iter().map(|m| m.kind).collect();
    (kinds, SPAWNED.with(|l| l.borrow().clone()))
}

// ---------------- 自然生成的登记 ----------------

// entity-types / 自然生成的登记 / 修改器加的生成项进了名单
#[test]
fn modifier_adds_to_cold_list() {
    setup();
    let dir = Temp::new("spawns-add");
    let jars = jar_with(dir.path(), &[(modifier_path("critters"), critter_modifier("#c:is_snowy"))]);
    let b = build_with(&jars);
    let critter = critter_in(&b);
    let t = b.spawns.as_ref().expect("修改器加了生成项，应有自然生成名单");
    assert_cold_has_critter(t, critter);
    assert_eq!(t.herd(critter), Some([2, 3]), "critter 一群 2～3 只");
    assert_others_unchanged(t);
    drop(b);
    drop(jars);
}

// entity-types / 自然生成的登记 / 经过标签文件再指到群系标签
#[test]
fn modifier_through_tag_file() {
    setup();
    let dir = Temp::new("spawns-tag");
    let jars = jar_with(
        dir.path(),
        &[
            (modifier_path("critters"), critter_modifier("#rmc_test_e:cold_places")),
            ("data/rmc_test_e/tags/worldgen/biome/cold_places.json".to_string(), r##"{"values": ["#c:is_snowy"]}"##.to_string()),
        ],
    );
    let b = build_with(&jars);
    let critter = critter_in(&b);
    let t = b.spawns.as_ref().expect("修改器加了生成项，应有自然生成名单");
    assert_cold_has_critter(t, critter);
    assert_others_unchanged(t);
    drop(b);
    drop(jars);
}

// entity-types / 自然生成的登记 / 位置规则不过就不生成
#[test]
fn placement_rule_fails_no_spawn() {
    let (kinds, events) = spawn_critters(true);
    assert!(kinds.is_empty(), "地表全是雪块，一只也不应生成，实际生成了 {kinds:?}");
    assert!(events.is_empty(), "没过位置规则就不应触发生成事件，实际 {events:?}");
}

// entity-types / 自然生成的登记 / 位置规则过了就生成
#[test]
fn placement_rule_passes_spawns() {
    let critter = {
        setup();
        Kind::named("rmc_test_e:critter").expect("rmc_test_e:critter 已注册")
    };
    let (kinds, events) = spawn_critters(false);
    assert!((2..=3).contains(&kinds.len()), "应生成 2～3 只，实际 {} 只：{kinds:?}", kinds.len());
    assert!(kinds.iter().all(|&k| k == critter), "生成的都应是 critter，实际 {kinds:?}");
    assert_eq!(events.len(), kinds.len(), "每只一次生物生成事件：{events:?}");
    assert!(events.iter().all(|&(k, w)| k == critter && w == Why::Natural), "生成事件的种类是 critter、原因是自然生成，实际 {events:?}");
}

// entity-types / 自然生成的登记 / 没人登记的修改器类型
#[test]
fn unregistered_modifier_type_warns() {
    setup();
    let dir = Temp::new("spawns-nobody");
    let jars = jar_with(dir.path(), &[(modifier_path("stray"), r##"{"type": "nobody:thing", "biomes": "#c:is_snowy"}"##.to_string())]);
    let log = world::log::Capture::start();
    let b = build_with(&jars);
    let path = modifier_path("stray");
    assert!(
        log.lines().iter().any(|l| l.contains("nobody:thing") && l.contains(&path)),
        "应有一条警告同时含 nobody:thing 和 {path}，实际警告：{:?}",
        log.lines()
    );
    if let Some(t) = &b.spawns {
        for band in Band::ALL {
            assert_eq!(t.list(band), builtin_locals(band), "{band:?} 的名单应不变");
        }
    }
    drop(b);
    drop(jars);
}
