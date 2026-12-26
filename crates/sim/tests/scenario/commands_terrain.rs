//! 场景测试：和地形有关的命令 `/locate biome`、`/locate poi`（openspec 变更 commands-terrain，
//! specs/commands-terrain/spec.md 的「找群系的命令」「找兴趣点的命令」两条需求，一个场景一个测试；design.md D6、D7）。
//!
//! - 地形是预设 `minecraft:normal`、种子 12345，不带数据包。要本机的官方 26.3 jar，没有就失败。地形建一次，各测试共用。
//! - 命令引擎、玩家用 `modtest::commandhost::CommandGame` 的，世界换成 [`Land`]：最低 −64、高 384，全是空气，
//!   能把某个区块记成没加载。
//! - 群系的期望照原版 `BiomeSource.findClosestBiome3d` 独立写一遍（[`nearest`]），一个点一个点问另建的一份 `levelgen`
//!   （[`DIRECT`]），不调 `locate_biome`；标签的内容直接读官方 jar。

use glam::{DVec3, IVec3};
use modtest::block;
use modtest::commandhost::{CommandGame, TestHost, text};
use serde_json::Value;
use sim::commands::{Host, Outcome, TitleCmd};
use sim::hooks::command::PermissionLevel;
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::Mobs;
use sim::place::Edits;
use sim::player::Player;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use world::biome::Tags;
use world::generated::Generated;
use world::generator::{GeneratorContext, Registry};
use world::terrain_gen::Terrain;
use world::vanilla::NoiseBasedChunkGenerator;
use world::{AIR, BlockId, Column, LevelHeight};

type Chunk = (i32, i32);

const SEED: i64 = 12345;
const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";
const POI_REGISTRY: &str = "minecraft:point_of_interest_type";
const BIOME_TAGS: &str = "data/minecraft/tags/worldgen/biome/";
const POI_TAGS: &str = "data/minecraft/tags/point_of_interest_type/";

// ---------------- 官方 jar 和地形 ----------------

/// 本机的 26.3 客户端 jar，位置照 `assets::find_jar`（sim 的测试没有依赖 assets），只认 26.3。
static JAR: LazyLock<PathBuf> = LazyLock::new(|| {
    let dirs = [("USERPROFILE", "horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"), ("APPDATA", ".minecraft/versions/26.3/26.3.jar")];
    let list: Vec<PathBuf> = dirs.iter().filter_map(|(var, file)| Some(PathBuf::from(std::env::var_os(var)?).join(file))).collect();
    list.iter().find(|p| p.is_file()).cloned().unwrap_or_else(|| panic!("找不到官方 26.3 客户端 jar，这组测试必须有它，找过 {list:?}"))
});

/// 被测的：游戏按预设 `minecraft:normal` 建的地形。
static TERRAIN: LazyLock<Arc<Terrain>> = LazyLock::new(|| {
    // 方块对照表要用注册表，先装上测试模组（和 `CommandGame` 装的是同一套）
    let _ = block("stone");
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
        table: None,
        biome_tags: &r.biome_tags,
        packs: &[],
    };
    Arc::new(r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}")))
});

/// 对照：另建的一份，只用它里面的 `levelgen` 生成器（`noise()`）；sim 的测试没有直接依赖 levelgen。
static DIRECT: LazyLock<NoiseBasedChunkGenerator> = LazyLock::new(|| {
    let _ = block("stone");
    let height = LevelHeight::new(-64, 384).expect("原版主世界的高度");
    NoiseBasedChunkGenerator::new(&JAR, SEED, height, &Tags::new()).unwrap_or_else(|e| panic!("建不了对照的生成器：{e}"))
});

fn open_jar() -> zip::ZipArchive<std::io::BufReader<std::fs::File>> {
    let file = std::fs::File::open(&*JAR).expect("打不开官方 jar");
    zip::ZipArchive::new(std::io::BufReader::new(file)).expect("官方 jar 不是有效的 zip")
}

/// 官方 jar 里 `folder` 下的标签 `minecraft:<name>`，嵌套的展开；成员是全名。
fn tag(folder: &str, name: &str) -> BTreeSet<String> {
    let at = format!("{folder}{name}.json");
    let mut text = String::new();
    open_jar().by_name(&at).unwrap_or_else(|e| panic!("官方 jar 里没有 {at}：{e}")).read_to_string(&mut text).expect("读标签");
    let json: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{at} 不是有效的 json：{e}"));
    let mut out = BTreeSet::new();
    for v in json["values"].as_array().unwrap_or_else(|| panic!("{at} 里没有 values")) {
        let v = v.as_str().unwrap_or_else(|| panic!("{at} 里有不认识的写法 {v}"));
        match v.strip_prefix("#minecraft:") {
            Some(t) => out.extend(tag(folder, t)),
            None => _ = out.insert(v.to_string()),
        }
    }
    out
}

// ---------------- 照原版找群系 ----------------

/// `BlockPos.spiralAround(ZERO, radius, EAST, SOUTH)`：中心，然后东、南、西、北轮着走，每两段长一格。
/// 最后一段（第 4 × 半径 段）只走到方形的边。
fn spiral(radius: i32) -> Vec<(i32, i32)> {
    let (mut x, mut z) = (0, 0);
    let mut out = vec![(x, z)];
    for leg in 0..=4 * radius {
        let steps = if leg == 4 * radius { 2 * radius } else { leg / 2 + 1 };
        for _ in 0..steps {
            match leg % 4 {
                0 => x += 1,
                1 => z += 1,
                2 => x -= 1,
                _ => z -= 1,
            }
            out.push((x, z));
        }
    }
    assert_eq!(out.len() as i32, (2 * radius + 1).pow(2), "螺旋要正好盖满方形");
    out
}

/// `Mth.outFromOrigin`：从 `origin` 起，每次远 `step`，先上后下，出了范围的不要。
fn heights(origin: i32, low: i32, high: i32, step: i32) -> Vec<i32> {
    let origin = origin.clamp(low, high);
    let mut out = vec![origin];
    for far in (step..=high - low).step_by(step as usize) {
        out.extend([origin + far, origin - far].into_iter().filter(|y| (low..=high).contains(y)));
    }
    out
}

/// `BiomeSource.findClosestBiome3d`，半径 6400、水平 32、竖直 64（`LocateCommand` 的常量）：一个点一个点查，
/// 第一个 `wanted` 里的群系（全名）和它的位置。竖直的范围是 `getMinY() + 1` 到 `getMaxY() + 1`，即 −63 到 320。
fn nearest(from: IVec3, wanted: &BTreeSet<String>) -> Option<(&'static str, IVec3)> {
    let ys = heights(from.y, -63, 320, 64);
    for (dx, dz) in spiral(6400 / 32) {
        let (x, z) = (from.x + dx * 32, from.z + dz * 32);
        for &y in &ys {
            let name = DIRECT.noise().noise_biome(x >> 2, y >> 2, z >> 2).name();
            if wanted.contains(name) {
                return Some((name, IVec3::new(x, y, z)));
            }
        }
    }
    None
}

/// 三维距离按 float 开方再向下取整（`Mth.floor(Mth.sqrt((float) distSqr))`）。
fn distance(a: IVec3, b: IVec3) -> i32 {
    ((a - b).as_dvec3().length_squared() as f32).sqrt().floor() as i32
}

/// `/locate biome` 成功时该有的返回值和反馈。
fn located(shown: &str, from: IVec3, at: IVec3) -> (i32, Vec<String>) {
    let d = distance(from, at);
    (d, vec![format!("commands.locate.biome.success({shown}, [{}, {}, {}], {d})", at.x, at.y, at.z)])
}

// ---------------- 测试世界和宿主 ----------------

/// 最低 −64、高 384 的世界：没写过的格子都是空气；`unloaded` 里的区块算没加载。
#[derive(Default)]
struct Land {
    written: HashMap<IVec3, BlockId>,
    unloaded: HashSet<Chunk>,
}

impl View for Land {
    fn block(&self, p: IVec3) -> BlockId {
        match p.y {
            ..-64 | 320.. => AIR,
            _ => self.written.get(&p).copied().unwrap_or(AIR),
        }
    }
    fn loaded(&self, cx: i32, cz: i32) -> bool {
        !self.unloaded.contains(&(cx, cz))
    }
    fn height(&self) -> LevelHeight {
        LevelHeight::new(-64, 384).expect("−64、384 是对的高度")
    }
}

/// 命令看到的一局：世界是 [`Land`]，别的（含地形）交给 [`TestHost`]。
struct LandHost<'a> {
    rest: &'a mut TestHost,
    world: &'a mut Land,
}

impl Host for LandHost<'_> {
    fn view(&self) -> &dyn View {
        &*self.world
    }
    fn with_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs, &dyn View)) {
        f(&mut self.rest.game.mobs, &*self.world)
    }
    fn edit(&mut self, f: &mut dyn FnMut(&mut Edits)) {
        let mut e = Edits::new(&*self.world, &mut self.rest.game.lv);
        f(&mut e);
        e.flush();
        let changed = e.finish();
        drop(e);
        self.world.written.extend(changed.into_iter().map(|(p, b)| (IVec3::from(p), b)));
    }
    fn terrain(&self) -> Option<&Terrain> {
        self.rest.terrain()
    }
    /// 从写过的方块拼出这一列；没加载的是 None，没写过的是空列。
    fn column(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        if !self.world.loaded(cx, cz) {
            return None;
        }
        let mut col = Column::with_height(self.world.height());
        for (p, &id) in self.world.written.iter().filter(|(p, _)| chunk_of(**p) == (cx, cz)) {
            col.set((p.x & 15) as usize, p.y, (p.z & 15) as usize, id);
        }
        Some(Arc::new(col))
    }

    // 下面的和世界无关，原样转给 TestHost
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
    fn message(&mut self, text: String, color: Option<u32>) {
        self.rest.message(text, color)
    }
    fn title(&mut self, t: TitleCmd) {
        self.rest.title(t)
    }
    fn translate(&self, key: &str, args: &[String]) -> String {
        self.rest.translate(key, args)
    }
    fn item_name(&self, id: BlockId) -> String {
        self.rest.item_name(id)
    }
    fn spawn_point(&self) -> DVec3 {
        self.rest.spawn_point()
    }
}

/// 一局：命令引擎和 [`Land`]。
struct Game {
    game: CommandGame,
    world: Land,
}

impl Game {
    /// 有地形的一局，玩家站在 `from` 这一格（命令的执行位置）。
    fn with_terrain(from: IVec3) -> Self {
        let mut g = Self::bare(from);
        g.game.host.terrain = Some(TERRAIN.clone());
        g
    }

    /// 没有地形的一局：兴趣点只看方块，用不着地形。
    fn bare(from: IVec3) -> Self {
        let mut game = CommandGame::new();
        game.host.game.player.pos = from.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        Self { game, world: Land::default() }
    }

    /// 玩家以 2 级权限执行一行（不带斜杠）。
    fn run(&mut self, line: &str) -> Outcome {
        let mut host = LandHost { rest: &mut self.game.host, world: &mut self.world };
        self.game.commands.execute(&mut host, line, PermissionLevel::Gamemasters)
    }

    /// 执行一行，要成功：(返回值, 反馈的字)。
    fn ok(&mut self, line: &str) -> (i32, Vec<String>) {
        let o = self.run(line);
        assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
        assert_eq!(o.results.len(), 1, "{line} 的结果：{:?}", o.results);
        assert!(o.results[0].0, "{line} 没有成功：{o:?}");
        (o.results[0].1, o.feedback.iter().map(text).collect())
    }

    /// 执行一行，要报错：(语言键, 参数)。
    fn fail(&mut self, line: &str) -> (String, Vec<String>) {
        let o = self.run(line);
        let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
        assert!(o.results.iter().all(|r| !r.0), "{line} 报了错还有成功的结果：{:?}", o.results);
        (e.key().unwrap_or("").to_string(), e.args().to_vec())
    }

    /// 写一格，并确认宿主给命令的那一列里真的有它。
    fn put(&mut self, p: IVec3, id: BlockId) {
        assert_ne!(id, AIR, "前提：{p} 写的不是空气");
        self.world.written.insert(p, id);
        assert_eq!(self.world.block(p), id, "前提：{p} 写进了世界");
        let host = LandHost { rest: &mut self.game.host, world: &mut self.world };
        let (cx, cz) = chunk_of(p);
        if let Some(col) = host.column(cx, cz) {
            assert_eq!(col.get((p.x & 15) as usize, p.y, (p.z & 15) as usize), id, "前提：{p} 在宿主给的那一列里");
        } else {
            assert!(!self.world.loaded(cx, cz), "前提：加载着的区块 ({cx}, {cz}) 要有列");
        }
    }

    /// 拿掉一格。
    fn take(&mut self, p: IVec3) {
        assert!(self.world.written.remove(&p).is_some(), "前提：{p} 原来有方块");
    }
}

fn chunk_of(p: IVec3) -> Chunk {
    (p.x >> 4, p.z >> 4)
}

/// 报错：语言键和参数。
fn error(key: &str, args: &[&str]) -> (String, Vec<String>) {
    (key.to_string(), args.iter().map(|a| a.to_string()).collect())
}

/// `/locate poi` 成功时该有的返回值和反馈；y 显示成 `~`。
fn poi_at(shown: &str, x: i32, z: i32, distance: i32) -> (i32, Vec<String>) {
    (distance, vec![format!("commands.locate.poi.success({shown}, [{x}, ~, {z}], {distance})")])
}

// ---------------- 找群系的命令 ----------------

/// 能力 commands-terrain / 需求「找群系的命令」/ 场景「找到最近的群系」
///
/// 沙漠从规格写的 (0, 64, 0) 找。再从半空中一个不对齐、x 是负数的位置找繁茂洞穴：它只在地下，竖直方向要往下取样才碰得到，
/// 距离也要算上 y。
#[test]
fn locate_nearest_biome() {
    for (from, name) in [(IVec3::new(0, 64, 0), "minecraft:desert"), (IVec3::new(-1003, 200, 777), "minecraft:lush_caves")] {
        let (_, at) = nearest(from, &BTreeSet::from([name.to_string()])).unwrap_or_else(|| panic!("前提：{from} 周围 6400 格里有 {name}"));
        assert_ne!(at, from, "前提：{name} 不在执行位置");
        if name == "minecraft:lush_caves" {
            let flat = distance(from, at.with_y(from.y));
            assert!(at.y < from.y && flat != distance(from, at), "前提：{at} 在 {from} 下面，算不算 y 距离不一样");
        }
        let mut g = Game::with_terrain(from);
        assert_eq!(g.ok(&format!("locate biome {name}")), located(name, from, at), "从 {from} 找 {name}");
        assert!(g.world.written.is_empty(), "/locate 不动世界");
    }
}

/// 能力 commands-terrain / 需求「找群系的命令」/ 场景「用标签找」
///
/// 标签的成员从官方 jar 读（`is_ocean` 里嵌着 `#minecraft:is_deep_ocean`）。
#[test]
fn locate_biome_by_tag() {
    let oceans = tag(BIOME_TAGS, "is_ocean");
    assert!(oceans.contains("minecraft:ocean") && oceans.contains("minecraft:deep_ocean"), "前提：标签展开了，实际 {oceans:?}");
    let from = IVec3::new(0, 64, 0);
    let (name, at) = nearest(from, &oceans).expect("前提：6400 格里有海洋");
    assert!(oceans.contains(name));

    let mut g = Game::with_terrain(from);
    let want = located(&format!("#minecraft:is_ocean ({name})"), from, at);
    assert_eq!(g.ok("locate biome #minecraft:is_ocean"), want);
    // 没写命名空间的补 minecraft:
    assert_eq!(g.ok("locate biome #is_ocean"), want);
}

/// 能力 commands-terrain / 需求「找群系的命令」/ 场景「找不到」
///
/// `the_void` 在注册表里，但主世界的生成器不会给出它；标签 `#minecraft:is_nether` 里的也都不会，名字带着 #。
#[test]
fn locate_biome_not_found() {
    let possible: BTreeSet<&str> = DIRECT.noise().possible_biomes().into_iter().map(|b| b.name()).collect();
    assert!(possible.contains("minecraft:plains"), "前提：主世界有平原");
    assert!(open_jar().file_names().any(|n| n == "data/minecraft/worldgen/biome/the_void.json"), "前提：官方 jar 里有群系 the_void");
    assert!(!possible.contains("minecraft:the_void"), "前提：主世界没有 the_void");
    let nether = tag(BIOME_TAGS, "is_nether");
    assert!(!nether.is_empty() && nether.iter().all(|b| !possible.contains(b.as_str())), "前提：主世界没有下界的群系 {nether:?}");

    let mut g = Game::with_terrain(IVec3::new(0, 64, 0));
    assert_eq!(g.fail("locate biome minecraft:the_void"), error("commands.locate.biome.not_found", &["minecraft:the_void"]));
    assert_eq!(g.fail("locate biome #minecraft:is_nether"), error("commands.locate.biome.not_found", &["#minecraft:is_nether"]));
}

/// 能力 commands-terrain / 需求「找群系的命令」/ 场景「没有这个群系」
///
/// 参数照 26.3 `ResourceArgument`、`ResourceOrTagArgument`：id（标签的也不带 #）和注册表的名字。
#[test]
fn locate_unknown_biome() {
    let mut g = Game::with_terrain(IVec3::new(0, 64, 0));
    assert_eq!(g.fail("locate biome minecraft:nope"), error("argument.resource.not_found", &["minecraft:nope", BIOME_REGISTRY]));
    assert_eq!(g.fail("locate biome #minecraft:nope"), error("argument.resource_tag.not_found", &["minecraft:nope", BIOME_REGISTRY]));
}

// ---------------- 找兴趣点的命令 ----------------

/// 能力 commands-terrain / 需求「找兴趣点的命令」/ 场景「找到最近的」
///
/// 远近比的是三维距离，报的是水平距离；没加载的区块里的不算。
#[test]
fn locate_nearest_poi() {
    let hive = block("beehive");
    let mut g = Game::bare(IVec3::new(3, 64, -2));
    // 水平差 (−23, 35)：√1754 = 41.88
    let near = IVec3::new(-20, 70, 33);
    g.put(IVec3::new(100, 64, 5), hive);
    g.put(near, hive);
    let want = poi_at("minecraft:beehive", -20, 33, 41);
    assert_eq!(g.ok("locate poi minecraft:beehive"), want);
    assert_eq!(g.ok("locate poi beehive"), want, "没写命名空间的补 minecraft:");

    // 水平只差 2 格、高 76 格的：三维比 near（√1790 = 42.3）远
    g.put(IVec3::new(5, 140, -2), hive);
    assert_eq!(g.ok("locate poi minecraft:beehive"), want, "比的是三维距离");
    // near 没了就轮到它（另一个水平差 97 格），报的距离只算水平的
    g.take(near);
    assert_eq!(g.ok("locate poi minecraft:beehive"), poi_at("minecraft:beehive", 5, -2, 2), "报的是水平距离");

    // 最近的在没加载的区块里：不算；加载了就是它
    let hidden = IVec3::new(20, 64, -2);
    g.world.unloaded.insert(chunk_of(hidden));
    g.put(hidden, hive);
    assert_eq!(g.ok("locate poi minecraft:beehive"), poi_at("minecraft:beehive", 5, -2, 2), "没加载的区块里的不算");
    g.world.unloaded.clear();
    assert_eq!(g.ok("locate poi minecraft:beehive"), poi_at("minecraft:beehive", 20, -2, 17));
}

/// 能力 commands-terrain / 需求「找兴趣点的命令」/ 场景「床只算床头」
///
/// 床脚离得更近，报的还是床头；只剩床脚时找不到。
#[test]
fn locate_bed_head() {
    let r = world::blocks::reg;
    let bed = block("red_bed");
    // 朝南的床，床头在床脚的南边（z 大一格）
    let head = r().with(r().with(bed, "facing", "south"), "part", "head");
    let foot = r().with(head, "part", "foot");
    assert_eq!((r().get(head, "part"), r().get(head, "facing")), (Some("head"), Some("south")), "前提：床头的属性");
    assert_eq!((r().get(foot, "part"), r().get(foot, "facing")), (Some("foot"), Some("south")), "前提：床脚的属性");

    let mut g = Game::bare(IVec3::new(0, 64, 0));
    let (foot_at, head_at) = (IVec3::new(10, 64, 4), IVec3::new(10, 64, 5));
    g.put(foot_at, foot);
    g.put(head_at, head);
    // 床头 √125 = 11.2，床脚 √116 = 10.8
    assert_eq!(g.ok("locate poi minecraft:home"), poi_at("minecraft:home", 10, 5, 11));
    g.take(head_at);
    assert_eq!(g.fail("locate poi minecraft:home"), error("commands.locate.poi.not_found", &["minecraft:home"]), "床脚不算");
}

/// 能力 commands-terrain / 需求「找兴趣点的命令」/ 场景「用标签找」
///
/// `#minecraft:bee_home` 里是蜂箱和蜂巢，名字后面带上找到的是哪种。
#[test]
fn locate_poi_by_tag() {
    let mut g = Game::bare(IVec3::new(0, 64, 0));
    g.put(IVec3::new(-30, 64, -40), block("beehive"));
    assert_eq!(g.ok("locate poi #minecraft:bee_home"), poi_at("#minecraft:bee_home (minecraft:beehive)", -30, -40, 50));
    // 蜂箱不是蜂巢，也不在村庄的标签里；标签找不到时名字带着 #
    assert_eq!(g.fail("locate poi minecraft:bee_nest"), error("commands.locate.poi.not_found", &["minecraft:bee_nest"]));
    assert_eq!(g.fail("locate poi #minecraft:village"), error("commands.locate.poi.not_found", &["#minecraft:village"]));
    // 更近的地方多一个蜂巢
    g.put(IVec3::new(6, 64, 8), block("bee_nest"));
    assert_eq!(g.ok("locate poi #minecraft:bee_home"), poi_at("#minecraft:bee_home (minecraft:bee_nest)", 6, 8, 10));
    assert_eq!(g.ok("locate poi minecraft:beehive"), poi_at("minecraft:beehive", -30, -40, 50));
}

/// 能力 commands-terrain / 需求「找兴趣点的命令」/ 场景「太远的不算」
///
/// 半径 256 格，三维距离，正好 256 的算。需求里写的"没有这种兴趣点""没有这个标签"没有单独的场景，也在这里查。
#[test]
fn locate_poi_too_far() {
    let hive = block("beehive");
    let mut g = Game::bare(IVec3::new(0, 64, 0));
    let missing = error("commands.locate.poi.not_found", &["minecraft:beehive"]);
    // 300 格外；刚过 256 的四个方向；水平 255、高 30 格的（√65925 = 256.8）；两轴都不到 256 的斜角（282.8）
    let far = [(300, 64, 0), (257, 64, 0), (-257, 64, 0), (0, 64, 257), (0, 64, -257), (255, 94, 0), (200, 64, 200)];
    for p in far.map(IVec3::from) {
        g.put(p, hive);
        assert_eq!(g.fail("locate poi minecraft:beehive"), missing, "唯一的蜂箱在 {p}");
        g.take(p);
    }
    for (x, z) in [(256, 0), (-256, 0), (0, 256), (0, -256)] {
        let p = IVec3::new(x, 64, z);
        g.put(p, hive);
        assert_eq!(g.ok("locate poi minecraft:beehive"), poi_at("minecraft:beehive", x, z, 256), "正好 256 格的算");
        g.take(p);
    }

    assert_eq!(g.fail("locate poi minecraft:nope"), error("argument.resource.not_found", &["minecraft:nope", POI_REGISTRY]));
    assert_eq!(g.fail("locate poi #minecraft:nope"), error("argument.resource_tag.not_found", &["minecraft:nope", POI_REGISTRY]));
}

/// 能力 commands-terrain / 需求「找兴趣点的命令」：标签和原版 jar 里的相同（design.md D7）
///
/// 代码里写死的标签和成员，对官方 jar 里 `tags/point_of_interest_type` 的全部文件，成员递归展开。
#[test]
fn poi_tags_match_the_jar() {
    let jar = open_jar();
    let names: Vec<&str> = jar.file_names().filter_map(|n| n.strip_prefix(POI_TAGS)?.strip_suffix(".json")).collect();
    assert_eq!(names.len(), 3, "前提：官方 jar 里有三个兴趣点标签，实际 {names:?}");
    let short = |id: String| id.strip_prefix("minecraft:").unwrap_or_else(|| panic!("标签里有不是原版的 {id}")).to_string();
    let want: BTreeMap<String, BTreeSet<String>> = names.iter().map(|n| (format!("minecraft:{n}"), tag(POI_TAGS, n).into_iter().map(short).collect())).collect();

    let ours: Vec<(&str, &[&str])> = sim::commands::poi_tags().collect();
    assert_eq!(ours.len(), want.len(), "标签的个数");
    for (id, members) in &ours {
        let set: BTreeSet<String> = members.iter().map(|m| m.to_string()).collect();
        assert_eq!(set.len(), members.len(), "{id} 的成员有重复的");
        assert_eq!(Some(&set), want.get(*id), "标签 {id} 的成员");
    }
    let ids: BTreeSet<&str> = ours.iter().map(|t| t.0).collect();
    assert_eq!(ids.len(), ours.len(), "标签有重复的");
}
