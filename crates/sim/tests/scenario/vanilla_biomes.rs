//! 场景测试：原版世界的群系用在模组地物、`execute if biome`、气候带上（openspec 变更 vanilla-terrain，
//! specs/vanilla-terrain/spec.md）。同一份规格的其他场景在 crates/world/tests/scenario/vanilla_terrain.rs。
//!
//! - 被测的是预设 `minecraft:normal` 建的地形，种子 12345；地物表由 `modtest::testgen` 现场拼的 jar 建出来。
//! - 对照的群系直接问 `levelgen`（[`DIRECT`]，另建的一份），标签的内容直接读官方 jar，都不经过被测的那条路。
//! - 要本机的官方 26.3 jar，没有就失败。

use glam::{DVec3, IVec3};
use modtest::commandhost::{CommandGame, TestHost};
use modtest::testgen::{self, Pack};
use serde_json::{Value, json};
use sim::commands::{Host, Outcome, Titled};
use sim::hooks::command::{PermissionLevel, Text};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::Mobs;
use sim::place::Edits;
use sim::player::Player;
use std::collections::BTreeSet;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use world::biome::Tags;
use world::climate::{Band, Climate};
use world::generated::Generated;
use world::generator::{GeneratorContext, Registry};
use world::terrain_gen::Terrain;
use world::vanilla::NoiseBasedChunkGenerator;
use world::worldgen::Table;
use world::{AIR, BlockId, LevelHeight};

type Chunk = (i32, i32);

const SEED: i64 = 12345;
/// 全部地底区段都放出来。
const ALL: u128 = u128::MAX;

// ---------------- 数据和生成器 ----------------

/// 本机的 26.3 客户端 jar，位置照 `assets::find_jar`（sim 的测试没有依赖 assets），只认 26.3。
static JAR: LazyLock<PathBuf> = LazyLock::new(|| {
    let dirs = [("USERPROFILE", "horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"), ("APPDATA", ".minecraft/versions/26.3/26.3.jar")];
    let list: Vec<PathBuf> = dirs.iter().filter_map(|(var, file)| Some(PathBuf::from(std::env::var_os(var)?).join(file))).collect();
    list.iter().find(|p| p.is_file()).cloned().unwrap_or_else(|| panic!("找不到官方 26.3 客户端 jar，这组测试必须有它，找过 {list:?}"))
});

/// 对照：只用它里面的 `levelgen` 生成器（`noise()`）。
static DIRECT: LazyLock<NoiseBasedChunkGenerator> = LazyLock::new(|| {
    testgen::install();
    let height = LevelHeight::new(-64, 384).expect("原版主世界的高度");
    NoiseBasedChunkGenerator::new(&JAR, SEED, height, &Tags::new()).unwrap_or_else(|e| panic!("建不了对照的生成器：{e}"))
});

/// 被测的：游戏按预设 `minecraft:normal` 建的地形，带这张模组地物表。
fn terrain(table: Option<Arc<Table>>) -> Terrain {
    // 方块对照表要用注册表，先装上测试模组
    testgen::install();
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let generated = Generated::default();
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(JAR.as_path()),
        bare: &[],
        generated: &generated,
        table,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"))
}

/// 官方 jar 里的群系标签 `minecraft:<name>`，嵌套的展开。
fn tag(name: &str) -> BTreeSet<String> {
    let at = format!("data/minecraft/tags/worldgen/biome/{name}.json");
    let file = std::fs::File::open(&*JAR).expect("打不开官方 jar");
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).expect("官方 jar 不是有效的 zip");
    let mut text = String::new();
    zip.by_name(&at).unwrap_or_else(|e| panic!("官方 jar 里没有 {at}：{e}")).read_to_string(&mut text).expect("读标签");
    let json: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{at} 不是有效的 json：{e}"));
    let mut out = BTreeSet::new();
    for v in json["values"].as_array().unwrap_or_else(|| panic!("{at} 里没有 values")) {
        let v = v.as_str().unwrap_or_else(|| panic!("{at} 里有不认识的写法 {v}"));
        match v.strip_prefix("#minecraft:") {
            Some(t) => out.extend(tag(t)),
            None => _ = out.insert(v.to_string()),
        }
    }
    out
}

// ---------------- 找地方 ----------------

/// 每隔 4 个区块取一个，x、z 都从 −8192 到 8191：(区块, 区块中间的地表群系)，离原点近的在前。
static GRID: LazyLock<Vec<(Chunk, &'static str)>> = LazyLock::new(|| {
    let mut all = Vec::new();
    for t in 0..16 {
        let (x0, z0) = ((t % 4 - 2) * 4096 + 8, (t / 4 - 2) * 4096 + 8);
        for (i, b) in DIRECT.noise().surface_biomes(x0, z0, 64, 64, 64).into_iter().enumerate() {
            let (x, z) = (x0 + i as i32 % 64 * 64, z0 + i as i32 / 64 * 64);
            all.push(((x >> 4, z >> 4), b.name()));
        }
    }
    all.sort_by_key(|&((x, z), _)| (x * x + z * z, x, z));
    all
});

/// 离原点最近的 `n` 个区块，从 y = 60 到 203 每个四分之一格的群系都满足 `is`；不够就失败。
fn pure_chunks(what: &str, n: usize, is: impl Fn(&str) -> bool) -> Vec<Chunk> {
    let whole = |&(cx, cz): &Chunk| {
        let here = DIRECT.noise().chunk_biomes(cx, cz);
        (0..16).all(|q| (15..=50).all(|qy| is(here.get(cx * 4 + q % 4, qy, cz * 4 + q / 4).name())))
    };
    let found: Vec<Chunk> = GRID.iter().filter(|p| is(p.1)).map(|p| p.0).filter(whole).take(n).collect();
    assert_eq!(found.len(), n, "前提：种子 {SEED} 在原点附近要有 {n} 个整个是{what}的区块");
    found
}

fn only(biome: &'static str) -> impl Fn(&str) -> bool {
    move |b| b == biome
}

// ---------------- 模组地物按真正的群系 ----------------

/// 规格没写区块数：每种群系看这么多个。
const CHUNKS: usize = 2;

/// 把 `rmc_test_g:marker` 加到群系 `biomes` 的原版世界。放置照规格：`in_square` 和 `height_range`（−40 到 −20；
/// 分布规格没写，用 `uniform`）。
fn marker_world(biomes: &str) -> Terrain {
    testgen::install();
    let height = json!({ "type": "minecraft:uniform", "min_inclusive": { "absolute": -40 }, "max_inclusive": { "absolute": -20 } });
    let placement = json!([{ "type": "minecraft:in_square" }, { "type": "minecraft:height_range", "height": height }]);
    let pack = Pack::new()
        .feature("marker", json!({ "type": "rmc_test_g:marker" }))
        .placed("marker", json!("rmc_test_g:marker"), placement)
        .add_features("add_marker", biomes, "rmc_test_g:marker", "underground_ores");
    let table = pack.build().worldgen;
    assert!(table.is_some(), "前提：加到 {biomes} 的 jar 要建得出地物表");
    terrain(table)
}

/// 这个区块里每个 `marker` 的 y。
fn markers(t: &Terrain, (cx, cz): Chunk) -> Vec<i32> {
    let id = modtest::block("rmc_test_g:marker");
    let col = t.column(cx, cz, ALL).expect("原版地形不用等数据");
    let mut out = Vec::new();
    for (i, s) in col.sections.iter().enumerate() {
        let Some(s) = s else { continue };
        let y0 = col.height.section_y(i) * 16;
        out.extend(s.iter().enumerate().filter(|&(_, &b)| b == id).map(|(k, _)| y0 + (k >> 8) as i32));
    }
    out
}

/// 有 `marker`，都在 −40 到 −20。
fn assert_marked(t: &Terrain, what: &str, c: Chunk) {
    let ys = markers(t, c);
    assert!(!ys.is_empty(), "{what}区块 {c:?} 里应有 marker");
    assert!(ys.iter().all(|y| (-40..=-20).contains(y)), "{what}区块 {c:?} 的 marker 应在 y −40 到 −20 之间，实际 {ys:?}");
}

fn assert_unmarked(t: &Terrain, what: &str, c: Chunk) {
    let ys = markers(t, c);
    assert!(ys.is_empty(), "{what}区块 {c:?} 里不应有 marker，实际在 y = {ys:?}");
}

// vanilla-terrain / 模组地物按真正的群系 / 只加到一个群系
#[test]
fn feature_added_to_one_biome() {
    let t = marker_world("minecraft:desert");
    for c in pure_chunks("沙漠", CHUNKS, only("minecraft:desert")) {
        assert_marked(&t, "沙漠", c);
    }
    for c in pure_chunks("平原", CHUNKS, only("minecraft:plains")) {
        assert_unmarked(&t, "平原", c);
    }
}

// vanilla-terrain / 模组地物按真正的群系 / 按标签
#[test]
fn feature_added_by_tag() {
    let (ocean, deep) = (tag("is_ocean"), tag("is_deep_ocean"));
    assert!(!ocean.contains("minecraft:plains"), "前提：平原不在 #minecraft:is_ocean 里");
    assert!(!deep.is_empty() && deep.is_subset(&ocean), "前提：深海都在 #minecraft:is_ocean 里");
    let t = marker_world("#minecraft:is_ocean");
    // 浅海直接写在标签里，深海是标签里套的标签，两种都看
    for c in pure_chunks("浅海", CHUNKS, |b| ocean.contains(b) && !deep.contains(b)) {
        assert_marked(&t, "浅海", c);
    }
    for c in pure_chunks("深海", CHUNKS, |b| deep.contains(b)) {
        assert_marked(&t, "深海", c);
    }
    for c in pure_chunks("平原", CHUNKS, only("minecraft:plains")) {
        assert_unmarked(&t, "平原", c);
    }
}

// ---------------- 群系能查到 ----------------

/// 命令看到的世界：群系、气候、高度转给原版地形，写法同 `world::stream::Streamer`；方块用不到，全是空气。
struct Ground<'a>(&'a Terrain);

impl View for Ground<'_> {
    fn block(&self, _: IVec3) -> BlockId {
        AIR
    }
    fn height(&self) -> LevelHeight {
        self.0.height()
    }
    fn climate(&self, x: i32, z: i32) -> Climate {
        self.0.climate(x >> 4, z >> 4)
    }
    fn is_biome(&self, p: IVec3, name: &str) -> Option<bool> {
        let data = self.0.biome_data()?;
        Some(data.is(self.0.biome(p.x, p.y, p.z)?, name))
    }
}

/// 世界是 [`Ground`]，别的交给 [`TestHost`]。
struct GroundHost<'a> {
    rest: &'a mut TestHost,
    world: Ground<'a>,
}

impl Host for GroundHost<'_> {
    fn view(&self) -> &dyn View {
        &self.world
    }
    fn with_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs, &dyn View)) {
        f(&mut self.rest.game.mobs, &self.world)
    }

    // 下面的和群系无关，原样转给 TestHost
    fn edit(&mut self, f: &mut dyn FnMut(&mut Edits)) {
        self.rest.edit(f)
    }
    fn level(&self) -> &Level {
        self.rest.level()
    }
    fn level_mut(&mut self) -> &mut Level {
        self.rest.level_mut()
    }
    fn player(&self) -> &Player {
        self.rest.player()
    }
    fn player_mut(&mut self) -> &mut Player {
        self.rest.player_mut()
    }
    fn mobs(&self) -> &Mobs {
        self.rest.mobs()
    }
    fn clock(&self) -> i64 {
        self.rest.clock()
    }
    fn set_clock(&mut self, t: i64) {
        self.rest.set_clock(t)
    }
    fn slot(&self, i: usize) -> Slot {
        self.rest.slot(i)
    }
    fn set_slot(&mut self, i: usize, s: Slot) {
        self.rest.set_slot(i, s)
    }
    fn selected(&self) -> usize {
        self.rest.selected()
    }
    fn give(&mut self, s: Stack) -> u8 {
        self.rest.give(s)
    }
    fn message(&mut self, text: Text) {
        self.rest.message(text)
    }
    fn title(&mut self, t: Titled) {
        self.rest.title(t)
    }
    fn translate(&self, key: &str, args: &[String]) -> String {
        self.rest.translate(key, args)
    }
    fn item_name(&self, id: BlockId) -> Text {
        self.rest.item_name(id)
    }
    fn spawn_point(&self) -> DVec3 {
        self.rest.spawn_point()
    }
}

// vanilla-terrain / 群系能查到 / 执行条件
#[test]
fn execute_if_biome() {
    let t = terrain(None);
    let (cx, cz) = pure_chunks("平原", 1, only("minecraft:plains"))[0];
    // 站在区块中间的地面上
    let (x, z) = (cx * 16 + 8, cz * 16 + 8);
    let y = t.column(cx, cz, 0).expect("原版地形不用等数据").top(8, 8).0 + 1;
    assert_eq!(DIRECT.noise().biome(x, y, z).name(), "minecraft:plains", "前提：({x}, {y}, {z}) 要是平原");
    assert!(tag("is_overworld").contains("minecraft:plains"), "前提：平原在 #minecraft:is_overworld 里");

    let mut game = CommandGame::new();
    game.host.game.player.pos = DVec3::new(x as f64 + 0.5, y as f64, z as f64 + 0.5);
    let mut run = |biome: &str| -> Outcome {
        let mut host = GroundHost { rest: &mut game.host, world: Ground(&t) };
        game.commands.execute(&mut host, &format!("execute if biome ~ ~ ~ {biome}"), PermissionLevel::Gamemasters)
    };
    for biome in ["minecraft:plains", "#minecraft:is_overworld"] {
        let o = run(biome);
        assert!(o.error.is_none(), "{biome} 应通过，报错：{:?}", o.error);
        assert_eq!(o.results, [(true, 1)], "{biome} 应通过");
    }
    // 不通过，而且是条件不成立，不是命令写错、位置没加载这些别的错
    let error = run("minecraft:desert").error.expect("minecraft:desert 不应通过");
    assert_eq!(error.key(), Some("commands.execute.conditional.fail"), "{error:?}");
}

// ---------------- 群系的天气和生物 ----------------

/// 规格没写高度：气候带在 y = 70 看，那里还没有按高度降温。
const BAND_Y: i32 = 70;

/// 官方 jar 里的一份 json。
fn jar_json(zip: &mut zip::ZipArchive<std::fs::File>, name: &str) -> Value {
    let mut text = String::new();
    zip.by_name(name).unwrap_or_else(|e| panic!("jar 里没有 {name}：{e}")).read_to_string(&mut text).expect("读 json");
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}：{e}"))
}

/// 用官方 jar 建的名单，不带模组。
fn jar_spawns() -> sim::mob::biome_spawns::BiomeSpawns {
    let t = terrain(None);
    let data = t.biome_data().expect("原版世界要有群系数据");
    sim::mob::biome_spawns::BiomeSpawns::build(data, &Default::default(), sim::mob::types::all())
}

// biome-spawns / 群系的名单 / 和官方 jar 一样
#[test]
fn spawn_lists_equal_the_jar() {
    use sim::mob::types::MobCategory;
    let s = jar_spawns();
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&*JAR).expect("开 jar")).expect("读 jar");
    let root = "data/minecraft/worldgen/biome/";
    let names: Vec<String> = zip.file_names().filter(|n| n.starts_with(root) && n.ends_with(".json")).map(str::to_owned).collect();
    assert_eq!(names.len(), 67, "26.3 的群系个数");
    let (mut entries, mut unknown) = (0, BTreeSet::new());
    for file in &names {
        let j = jar_json(&mut zip, file);
        let name = format!("minecraft:{}", &file[root.len()..file.len() - 5]);
        let lists = s.get(world::BiomeKey::of(&name)).unwrap_or_else(|| panic!("没有 {name}"));
        let a = &j["attributes"];
        let p = a["minecraft:gameplay/creature_world_gen_spawn_probability"].as_f64().unwrap_or(0.1) as f32;
        assert_eq!(lists.probability, p, "{name} 放动物的概率");
        let raw = &a["minecraft:gameplay/natural_mob_spawns"];
        let raw = raw.get("argument").unwrap_or(raw);
        let by = raw["spawns_by_category"].as_object();
        for (i, cat) in ["monster", "creature", "ambient", "axolotls", "underground_water_creature", "water_creature", "water_ambient", "misc"].iter().enumerate() {
            let want: Vec<(String, u64, [u64; 2])> = by
                .and_then(|b| b.get(*cat))
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|e| {
                    let c = &e["count"];
                    let count = c.as_u64().map_or_else(|| [c["min_inclusive"].as_u64().unwrap(), c["max_inclusive"].as_u64().unwrap()], |n| [n, n]);
                    (e["type"].as_str().unwrap().to_owned(), e["weight"].as_u64().unwrap(), count)
                })
                .collect();
            let list = lists.of(MobCategory::ALL[i]);
            let got: Vec<_> = list.iter().map(|e| (e.id.clone(), e.weight as u64, e.count.map(|n| n as u64))).collect();
            assert_eq!(got, want, "{name} 的 {cat}");
            entries += got.len();
            unknown.extend(list.iter().filter(|e| e.kind.is_none()).map(|e| e.id.clone()));
        }
    }
    assert!(entries > 700, "比了 {entries} 项");
    // debt.md 里列的就是这些；补上一种就从那里划掉一种
    assert_eq!(unknown.len(), 46, "引擎没有的：{unknown:?}");
    // 引擎认识的种类里没有写 spawn_costs 的（只有下界的末影人、骷髅、恶魂、炽足兽）
    assert!(!s.has_costs);
}

// biome-spawns / 群系的名单 / 没有怪物的群系
#[test]
fn mushroom_fields_and_deep_dark_have_no_monsters() {
    use sim::mob::types::MobCategory;
    let s = jar_spawns();
    let monsters = |n: &str| s.get(world::BiomeKey::of(n)).expect("有这个群系").of(MobCategory::Monster).len();
    assert_eq!((monsters("minecraft:mushroom_fields"), monsters("minecraft:deep_dark")), (0, 0));
    assert!(monsters("minecraft:plains") > 0, "对照");
}

// vanilla-terrain / 群系的天气和生物 / 每个群系都有气候带
#[test]
fn every_biome_has_a_band() {
    let t = terrain(None);
    let data = t.biome_data().expect("原版世界要有群系数据");
    // 原版主世界会出现的全部群系：26.3 的这个标签就是照主世界的群系表生成的
    let all = tag("is_overworld");
    for (c, b) in GRID.iter() {
        assert!(all.contains(*b), "前提：名单要全，区块 {c:?} 的 {b} 不在里面");
    }

    let band_of = |name: &str| {
        // 没有数据的群系会悄悄当成平原，所以先看有没有
        let key = data.keys().find(|k| k.name() == name).unwrap_or_else(|| panic!("没有群系 {name} 的数据，对不到气候带"));
        let climate = data.climate(key, 8, 8);
        let band = Band::of(&climate, BAND_Y);
        // 干旱带的名单是空的：原版沙漠里引擎有的动物一种都不生成
        assert_eq!(sim::mob::kind::locals(&climate, BAND_Y).is_empty(), band == Band::Dry, "{name} 的气候带应有自然生成的名单");
        band
    };
    for name in &all {
        band_of(name);
    }
    for (name, want) in [("minecraft:snowy_plains", Band::Cold), ("minecraft:desert", Band::Dry), ("minecraft:jungle", Band::Hot)] {
        assert!(all.contains(name), "前提：{name} 在主世界的名单里");
        assert_eq!(band_of(name), want, "{name} 的气候带");
        // 世界里真正是这个群系的地方也一样
        let (cx, cz) = pure_chunks(name, 1, only(name))[0];
        assert_eq!(Band::of(&t.climate(cx, cz), BAND_Y), want, "{name} 区块 ({cx}, {cz}) 的气候带");
    }
}

/// 真的生成出来的一片地：没生成的列当作没加载，光照当作露天。
struct Patch<'a> {
    t: &'a Terrain,
    cols: std::collections::HashMap<Chunk, Arc<world::Column>>,
}

impl View for Patch<'_> {
    fn block(&self, p: IVec3) -> BlockId {
        self.cols.get(&(p.x >> 4, p.z >> 4)).map_or(AIR, |c| if self.height().ys().contains(&p.y) { c.get((p.x & 15) as usize, p.y, (p.z & 15) as usize) } else { AIR })
    }
    fn height(&self) -> LevelHeight {
        self.t.height()
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        self.cols.contains_key(&(cx, cz))
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        let r = world::blocks::reg();
        let blocks = |id: BlockId| r.state(id).flag(world::blocks::flag::BLOCKS_MOTION) || r.state(id).fluid != 0;
        self.height().ys().rev().find(|&y| blocks(self.block(IVec3::new(x, y, z)))).map_or(self.height().min_y(), |y| y + 1)
    }
    fn climate(&self, x: i32, z: i32) -> Climate {
        self.t.climate(x >> 4, z >> 4)
    }
    fn biome_at(&self, p: IVec3) -> Option<world::BiomeKey> {
        self.t.biome(p.x, p.y, p.z)
    }
    fn biome_data(&self) -> Option<&Arc<world::biome::Biomes>> {
        self.t.biome_data()
    }
}

// biome-spawns / 按所在的群系生成 / 真的原版地形
#[test]
fn real_terrain_gets_the_biomes_own_animals() {
    use sim::mob::types::MobCategory;
    let t = terrain(None);
    let s = sim::mob::biome_spawns::BiomeSpawns::installed(t.biome_data().unwrap());
    // 种子 12345 里这个群系占得很满的两处，各 16×16 个区块。水面多的地方本来就放不下几只
    for (name, x0, z0) in [("minecraft:plains", -1024, 2560), ("minecraft:forest", 128, -1408)] {
        let share = (0..81).filter(|i| t.biome(x0 + (i % 9 - 4) * 32, 100, z0 + (i / 9 - 4) * 32) == Some(world::BiomeKey::of(name))).count();
        assert!(share >= 54, "前提：({x0}, {z0}) 周围多半是 {name}，81 个点里只有 {share} 个");
        let (cx, cz) = ((x0 >> 4) - 8, (z0 >> 4) - 8);
        let chunks: Vec<Chunk> = (0..256).map(|i| (cx + i % 16, cz + i / 16)).collect();
        let cols = chunks.iter().map(|&c| (c, t.column(c.0, c.1, 0).expect("生成一列"))).collect();
        let v = Patch { t: &t, cols };
        let mut m = Mobs::new(SEED as u64);
        let mut n = 0;
        for &c in &chunks {
            m.spawn_original(&v, c, &s, &[]);
            // 名单看的是区块西北角、最高处的群系
            let corner = v.biome_at(IVec3::new(c.0 * 16, v.height().end() - 1, c.1 * 16)).unwrap();
            let list = s.get(corner).unwrap().of(MobCategory::Creature);
            for a in &m.list[n..] {
                assert!(list.iter().any(|e| e.kind == Some(a.kind)), "{:?} 在 {}，那个区块是 {}", a.kind, a.pos, corner.name());
                let below = v.block(a.pos.floor().as_ivec3() - IVec3::Y);
                assert!(["animals_spawnable_on", "wolves_spawnable_on", "foxes_spawnable_on"].iter().any(|tag| world::blocks::reg().tag(below, tag)), "{:?} 站在 {}", a.kind, world::blocks::reg().block(below).name);
            }
            n = m.list.len();
        }
        println!("{name}（{x0}, {z0}）256 个区块：{n} 只");
        assert!(n >= 10, "{name} 周围只有 {n} 只");
    }
}
