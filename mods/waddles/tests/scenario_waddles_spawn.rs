//! 场景测试：waddles 的「自然生成」（openspec 变更 mod-entities，specs/waddles/spec.md），sim 侧，不读真实 jar。
//!
//! 单独成一个程序：全局模组 jar 表和注册表一个进程只能装一次，这里要装自己拼的假 Waddles jar。
//!
//! 覆盖需求「自然生成」里的 4 个场景："草方块上亮的地方能生成""雪块上不生成""暗的地方不生成""jar 不在就不自然生成"。
//! 读本机 jar 的"寒冷带的名单多了企鹅"在 `tests/integration/jar_waddles.rs`。
//!
//! 写法照 design.md D11、D13、D14：
//! - 企鹅能落脚的方块标签 `waddles:penguin_spawnable_blocks`、生成项、群系标签都只在 jar 里，没有 jar 时企鹅哪儿都刷不出来。
//!   所以 [`setup`] 先在系统临时目录下的 `rmc-test-*` 里用 `zip` 拼一个假 Waddles jar（modId `waddles`、版本 `0.15.0`，
//!   四个数据文件照抄 jar 原文），`modjar::install` 装成全局 jar 表，再 `modtest::install_test_mods_with(&[&waddles::MOD])`
//!   装全局注册表（建表时读 jar 的方块标签和群系修改器）。一个进程只装一次；装完 jar 表里的数据都已经读进注册表和生成名单，
//!   临时目录随即删掉。
//! - 放一群用 `Mobs::spawn_group`（自然生成的入口），世界是 `modtest::Flat`（`grass` 为真：y = 63 是草方块、y < 63 是泥土），
//!   外面包一层 [`Cold`] 把气候换成寒冷带。
//! - "生成了几只"数 `g.mobs.list` 里活着的企鹅。

use modapi::IVec3;
use modtest::modjar::{self, Jars};
use modtest::sim;
use modtest::{Flat, Game, RulesDir};
use sim::hooks::{Env, build_all_in};
use sim::level::View;
use sim::mob::Kind;
use sim::mob::kind::builtin_locals;
use sim::mob::types::{Band, spawns};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use world::BlockId;
use world::climate::Climate;

/// 企鹅的种类名。
const PENGUIN: &str = "waddles:adelie_penguin";
/// 放一群的中心（落脚的格子在它周围 ±5 格以内）。
const CX: i32 = 0;
const CZ: i32 = 0;
/// Flat 的地表高度：y = 63 是地表方块，落脚那一格是 y = 64。
const GROUND_Y: i32 = 63;
/// 每个场景放几群（每群至少 1 只，多放几群让"一只也没有"不靠运气）。
const GROUPS: usize = 10;

// ---------------- 假 jar ----------------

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

/// 在 `dir` 里拼假 Waddles jar：`neoforge.mods.toml` 加上自然生成用的四个数据文件（内容照抄 Waddles 0.15.0 的 jar）。
fn write_fake_waddles_jar(dir: &Path) {
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"waddles\"\nversion=\"0.15.0\"\n";
    let modifier = br##"{"type": "waddles:penguin_spawn", "spawn": {"type": "waddles:adelie_penguin", "weight": 10, "count": {"type": "minecraft:uniform", "min_inclusive": 1, "max_inclusive": 4}}, "includeBiomes": "#waddles:spawn_include", "excludeBiomes": "#waddles:spawn_exclude"}"##;
    let blocks = br##"{"replace": false, "values": ["minecraft:grass_block"]}"##;
    let exclude = br##"{"values": ["#c:is_forest", "#c:is_mountain", "#c:is_nether"]}"##;
    let include = br##"{"values": [{"id": "#c:is_snowy", "required": false}]}"##;
    write_jar(
        &dir.join("Waddles-neoforge-26.3-0.15.0.jar"),
        &[
            ("META-INF/neoforge.mods.toml", toml.as_bytes()),
            ("data/waddles/neoforge/biome_modifier/add_penguin_spawn.json", modifier),
            ("data/waddles/tags/block/penguin_spawnable_blocks.json", blocks),
            ("data/waddles/tags/worldgen/biome/spawn_exclude.json", exclude),
            ("data/waddles/tags/worldgen/biome/spawn_include.json", include),
        ],
    );
}

// ---------------- 辅助 ----------------

/// 每个测试先调：拼假 Waddles jar 装成全局 jar 表，再装 `rmc_test_a`、`rmc_test_b`、`waddles` 的全局注册表（一个进程只装一次）。
fn setup() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        let dir = Temp::new("waddles-jar");
        write_fake_waddles_jar(dir.path());
        let jars = Jars::scan(dir.path()).unwrap_or_else(|e| panic!("扫假 Waddles jar 失败：{e}"));
        let j = jars.by_mod("waddles").expect("应认出假 jar 的模组 waddles");
        assert_eq!(j.version, "0.15.0", "假 jar 的版本应是 0.15.0");
        modjar::install(jars).unwrap_or_else(|e| panic!("装不上全局 jar 表：{e}"));
        modtest::install_test_mods_with(&[&waddles::MOD]);
        // 方块标签、生成名单在装注册表时已经读完；临时目录在这里删掉
        drop(dir);
    });
}

fn penguin() -> Kind {
    Kind::named(PENGUIN).expect("按全名查得到 waddles:adelie_penguin")
}

/// 寒冷带的气候（气温 0.1 低于 0.15，会下雪）。
const COLD: Climate = Climate { temp: 0.1, rain: true, lapse: 0.0, from: 0 };

/// 把 `Flat` 的气候换成寒冷带，其余照转。
struct Cold<'a>(&'a Flat);

impl View for Cold<'_> {
    fn block(&self, p: IVec3) -> BlockId {
        View::block(self.0, p)
    }
    fn light(&self, p: IVec3) -> [u8; 2] {
        View::light(self.0, p)
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        View::loaded(self.0, cx, cz)
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        View::roof(self.0, x, z)
    }
    fn climate(&self, _x: i32, _z: i32) -> Climate {
        COLD
    }
}

/// 只装 `waddles` 的一局，地面是草地（y = 63 草方块）；规则目录随返回值一起活着。
fn game() -> (Game, RulesDir) {
    setup();
    let rules = RulesDir::new();
    let mut g = Game::new(&[&waddles::MOD], rules.path()).expect("waddles 启动成功");
    g.world.grass = true;
    (g, rules)
}

fn count_penguins(g: &Game) -> usize {
    let k = penguin();
    g.mobs.list.iter().filter(|m| m.kind == k && m.alive()).count()
}

/// 落脚那一片（中心 ±5 格）的每一列各调一次 `f(x, z)`。
fn each_column(mut f: impl FnMut(i32, i32)) {
    for x in CX - 5..=CX + 5 {
        for z in CZ - 5..=CZ + 5 {
            f(x, z);
        }
    }
}

/// 前提：这一片的地表、落脚格和光照是要的样子，而且这里是寒冷带。
fn assert_ground(g: &Game, ground: &str, light: [u8; 2]) {
    let v = Cold(&g.world);
    assert_eq!(Band::of(&v.climate(CX, CZ), GROUND_Y + 1), Band::Cold, "前提：这里是寒冷带");
    each_column(|x, z| {
        assert_eq!(v.roof(x, z), GROUND_Y + 1, "前提：({x}, {z}) 落脚在 y = {}", GROUND_Y + 1);
        let b = View::block(&v, IVec3::new(x, GROUND_Y, z));
        assert_eq!(world::reg().block(b).name, ground, "前提：({x}, {z}) 的地表是 {ground}");
        assert_eq!(View::light(&v, IVec3::new(x, GROUND_Y + 1, z)), light, "前提：({x}, {z}) 落脚格的 (天空光, 方块光)");
    });
}

/// 在这一片放 [`GROUPS`] 群企鹅，返回每群生成了几只。
fn spawn_groups(g: &mut Game) -> Vec<usize> {
    let env = g.env();
    let k = penguin();
    let mut out = Vec::new();
    for _ in 0..GROUPS {
        let before = count_penguins(g);
        let v = Cold(&g.world);
        g.mobs.spawn_group(&v, k, CX, CZ, &env);
        out.push(count_penguins(g) - before);
    }
    out
}

// ---------------- 自然生成 ----------------

// waddles / 自然生成 / 草方块上亮的地方能生成
#[test]
fn spawns_on_bright_grass() {
    let (mut g, _rules) = game();
    assert_ground(&g, "grass_block", [15, 0]);
    let n = spawn_groups(&mut g);
    for (i, &c) in n.iter().enumerate() {
        assert!((1..=4).contains(&c), "第 {i} 群：寒冷带亮处的草方块上放一群企鹅应生成 1～4 只，实际 {c} 只（各群：{n:?}）");
    }
}

// waddles / 自然生成 / 雪块上不生成
#[test]
fn no_spawn_on_snow_block() {
    let (mut g, _rules) = game();
    let snow = modtest::block("snow_block");
    each_column(|x, z| g.world.set(IVec3::new(x, GROUND_Y, z), snow));
    assert_ground(&g, "snow_block", [15, 0]);
    let n = spawn_groups(&mut g);
    assert_eq!(count_penguins(&g), 0, "地表是雪块时一只企鹅也不应生成，各群生成了 {n:?} 只");
}

// waddles / 自然生成 / 暗的地方不生成
#[test]
fn no_spawn_in_dark() {
    let (mut g, _rules) = game();
    each_column(|x, z| g.world.set_light(IVec3::new(x, GROUND_Y + 1, z), [8, 8]));
    assert_ground(&g, "grass_block", [8, 8]);
    let n = spawn_groups(&mut g);
    assert_eq!(count_penguins(&g), 0, "落脚格天空光、方块光都是 8 时一只企鹅也不应生成，各群生成了 {n:?} 只");
}

// waddles / 自然生成 / jar 不在就不自然生成
#[test]
fn no_jar_no_natural_spawn() {
    setup();
    let rules = RulesDir::new();
    let built = build_all_in(&[&waddles::MOD], &Env { rules_dir: rules.path().to_path_buf() }, &Jars::empty()).expect("没有 jar 时 waddles 照样启动成功");
    let k = built.entities.iter().find(|t| t.spec.name == PENGUIN).map(|t| t.kind).expect("没有 jar 时照样注册了企鹅类型");
    assert_eq!(k, penguin(), "前提：这次启动的企鹅和全局注册表里的是同一个种类");
    for b in Band::ALL {
        let list = built.spawns.as_ref().map_or(builtin_locals(b), |t| t.list(b));
        assert!(!list.iter().any(|&(x, _)| x == k), "jar 不在时 {b:?} 带的名单里不应有企鹅：{list:?}");
    }
    // 对照：装了假 jar 的全局名单里寒冷带有企鹅（说明上面的"没有"是因为没有 jar）
    let global = spawns().expect("装了假 jar 时应有自然生成名单");
    assert!(global.list(Band::Cold).iter().any(|&(x, _)| x == k), "对照：装了假 jar 时寒冷带的名单里应有企鹅");
}

// biome-spawns / 群系修改器按真正的群系 / 企鹅只在下雪的群系
//
// 群系名和 `minecraft:is_*` 三个标签照官方 26.3 jar 抄了用得到的几个；`c:` 标签是 NeoForge 自带的那份，不是假的。
#[test]
fn penguins_only_in_real_snowy_biomes() {
    use sim::mob::biome_spawns::BiomeSpawns;
    use sim::mob::types::MobCategory;
    setup();
    let dir = Temp::new("waddles-biomes");
    write_fake_waddles_jar(dir.path());
    let jars = Jars::scan(dir.path()).expect("扫假 Waddles jar");
    let rules = RulesDir::new();
    let built = build_all_in(&[&waddles::MOD], &Env { rules_dir: rules.path().to_path_buf() }, &jars).expect("带假 jar 启动");
    let mut tags = built.generators.biome_tags.clone();
    for (tag, names) in [
        ("minecraft:is_forest", &["minecraft:forest", "minecraft:grove"][..]),
        ("minecraft:is_mountain", &["minecraft:snowy_slopes", "minecraft:jagged_peaks", "minecraft:frozen_peaks"][..]),
        ("minecraft:is_nether", &["minecraft:nether_wastes"][..]),
    ] {
        tags.insert(tag.into(), names.iter().map(|n| n.to_string()).collect());
    }
    const PLAIN: &str = r##"{"temperature": 0.0, "downfall": 0.5, "has_precipitation": true, "effects": {"water_color": "#3f76e4"}}"##;
    let snowy = ["minecraft:ice_spikes", "minecraft:snowy_beach", "minecraft:snowy_plains", "minecraft:snowy_taiga"];
    // 最后两个气温一样低，但不在 `c:is_snowy` 里：按气候带分就会有企鹅
    let others = [
        "minecraft:grove", "minecraft:snowy_slopes", "minecraft:jagged_peaks", "minecraft:frozen_peaks", "minecraft:plains", "minecraft:forest",
        "minecraft:nether_wastes", "minecraft:frozen_river", "minecraft:frozen_ocean",
    ];
    let list: Vec<(&str, &str)> = snowy.iter().chain(&others).map(|n| (*n, PLAIN)).collect();
    let biomes = std::sync::Arc::new(world::biome::Biomes::from_json(&list, tags).expect("假群系"));
    let s = BiomeSpawns::build(&biomes, &built.spawn_modifiers, &built.entities);
    let has = |n: &str| s.get(world::BiomeKey::of(n)).expect("有这个群系").of(MobCategory::Creature).iter().any(|e| e.kind == Some(penguin()) && (e.weight, e.count) == (10, [1, 4]));
    for n in snowy {
        assert!(has(n), "{n} 应有企鹅（权重 10，一群 1～4 只）");
    }
    for n in others {
        assert!(!has(n), "{n} 不应有企鹅");
    }
}
