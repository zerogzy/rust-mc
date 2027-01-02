//! 场景测试：改世界的地形命令 `/place feature`、`/fillbiome`、带镜像的 `/place template`（openspec 变更 commands-terrain，
//! specs/commands-terrain/spec.md 的「放地物的命令」「改群系的命令」「改过的群系影响气候和颜色」三条需求，
//! 和 specs/vanilla-structures/spec.md 的场景「镜像放模板」，一个场景一个测试；design.md D1、D2、D5、D8、D9）。
//!
//! - 地形是预设 `minecraft:normal`、种子 12345。要本机的官方 26.3 jar，没有就失败。镜像的测试另外装着
//!   `crates/world/tests/data/structures-pack`（形状见里面的 `说明.md`）。
//! - 改过的群系记在 `Terrain` 里，所以改群系的测试各建一份，不共用。
//! - 命令引擎、玩家用 `modtest::commandhost::CommandGame` 的，世界换成 [`Land`]：最低 −64、高 384，全是空气，
//!   能把某个区块记成没加载；群系问地形。
//! - 改群系的地方（[`PLAINS`]）从没改过的另一份生成器（[`DIRECT`]）里找：周围全是平原，地面平、没有水。
//!   方块位置的群系在四分之一格的边界上有抖动，断言只用离边界至少 4 格的点。

use glam::{DVec3, IVec3};
use modtest::block;
use modtest::commandhost::{CommandGame, TestHost, text};
use sim::commands::{Host, Outcome, Titled};
use sim::hooks::command::{PermissionLevel, Text};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::{Kind, Mobs};
use sim::place::Edits;
use sim::player::Player;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use world::biome::Tags;
use world::generated::Generated;
use world::generator::{ChunkGenerator, GeneratorContext, Registry};
use world::terrain_gen::Terrain;
use world::vanilla::NoiseBasedChunkGenerator;
use world::{AIR, BlockId, Column, LevelHeight, STONE};

type Chunk = (i32, i32);

const SEED: i64 = 12345;
const BIOME_REGISTRY: &str = "minecraft:worldgen/biome";
const UNLOADED: &str = "argument.pos.unloaded";

// ---------------- 地形 ----------------

/// 本机的 26.3 客户端 jar，位置照 `assets::find_jar`（sim 的测试没有依赖 assets），只认 26.3。
static JAR: LazyLock<PathBuf> = LazyLock::new(|| {
    let dirs = [("USERPROFILE", "horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"), ("APPDATA", ".minecraft/versions/26.3/26.3.jar")];
    let list: Vec<PathBuf> = dirs.iter().filter_map(|(var, file)| Some(PathBuf::from(std::env::var_os(var)?).join(file))).collect();
    list.iter().find(|p| p.is_file()).cloned().unwrap_or_else(|| panic!("找不到官方 26.3 客户端 jar，这组测试必须有它，找过 {list:?}"))
});

/// 新建一份原版地形，`packs` 是另外装的数据包。
fn build(packs: &[PathBuf]) -> Arc<Terrain> {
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
        packs: &packs.iter().cloned().map(world::PackAt::Path).collect::<Vec<_>>(),
    };
    let t = r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"));
    assert_eq!(t.biome_version(), 0, "前提：新建的地形没改过群系");
    Arc::new(t)
}

/// 放地物用的，不改群系，几个测试共用。
static SHARED: LazyLock<Arc<Terrain>> = LazyLock::new(|| build(&[]));

/// 镜像用的，装了结构的测试数据包，不改群系。
static PACKED: LazyLock<Arc<Terrain>> = LazyLock::new(|| {
    let pack = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../world/tests/data/structures-pack"));
    assert!(pack.join("pack.mcmeta").is_file(), "前提：测试数据包在 {pack:?}");
    build(&[pack])
});

/// 对照：另建的一份生成器，从来不改它的群系。
static DIRECT: LazyLock<NoiseBasedChunkGenerator> = LazyLock::new(|| {
    let _ = block("stone");
    let height = LevelHeight::new(-64, 384).expect("原版主世界的高度");
    NoiseBasedChunkGenerator::new(&JAR, SEED, height, &Tags::new()).unwrap_or_else(|e| panic!("建不了对照的生成器：{e}"))
});

/// 改群系的地方：一个区块里 16×16×16 格的最低角（都对齐到 4 格，x、z 是区块的角）。
///
/// - 这个区块和周围 8 个的地表全是平原，这 16 层和上下各 8 层里每个四分之一格也都是平原；
/// - 区块里每一列的地面都在这 16 层里，都没有水。
static PLAINS: LazyLock<IVec3> = LazyLock::new(|| {
    let rings = (0..=100i32).flat_map(|r| (-r..=r).flat_map(move |z| (-r..=r).map(move |x| (x, z))).filter(move |(x, z)| x.abs().max(z.abs()) == r));
    for (cx, cz) in rings {
        let (x, z) = (cx * 16, cz * 16);
        let plains = |x: i32, z: i32, n: usize| DIRECT.surface_biomes(x, z, 4, n, n).expect("原版世界有群系").iter().all(|b| b.name() == "minecraft:plains");
        if !plains(x + 8, z + 8, 1) || !plains(x - 16, z - 16, 12) {
            continue;
        }
        let ground = DIRECT.grounds(x, z, 1, 16).expect("原版世界的地面当场就有");
        let (low, high) = (ground.iter().map(|g| g.top).min().unwrap(), ground.iter().map(|g| g.top).max().unwrap());
        let y = (low - 4) & !3;
        if high > y + 11 || ground.iter().any(|g| g.water >= g.top) {
            continue;
        }
        let whole = (-1..=1).all(|dz| {
            (-1..=1).all(|dx| {
                let b = DIRECT.noise().chunk_biomes(cx + dx, cz + dz);
                let quarts = |c: i32| c * 4..c * 4 + 4;
                (y - 8 >> 2..y + 24 >> 2).all(|qy| quarts(cz + dz).all(|qz| quarts(cx + dx).all(|qx| b.get(qx, qy, qz).name() == "minecraft:plains")))
            })
        });
        if whole {
            return IVec3::new(x, y, z);
        }
    }
    panic!("前提：种子 {SEED} 的原点周围 1600 格里有一块平的平原");
});

/// (x, y, z) 现在的群系。
fn biome(t: &Terrain, p: IVec3) -> &'static str {
    t.biome(p.x, p.y, p.z).expect("原版世界有群系").name()
}

// ---------------- 测试世界和宿主 ----------------

/// 最低 −64、高 384 的世界：没写过的格子都是空气；`unloaded` 里的区块算没加载；群系问 `terrain`。
#[derive(Default)]
struct Land {
    written: HashMap<IVec3, BlockId>,
    unloaded: HashSet<Chunk>,
    terrain: Option<Arc<Terrain>>,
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
    /// 和游戏里的 `ChunkStore::is_biome` 一样问地形。
    fn is_biome(&self, p: IVec3, name: &str) -> Option<bool> {
        let t = self.terrain.as_ref()?;
        Some(t.biome_data()?.is(t.biome(p.x, p.y, p.z)?, name))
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

/// 一局：命令引擎和 [`Land`]。
struct Game {
    game: CommandGame,
    world: Land,
}

impl Game {
    fn new(terrain: &Arc<Terrain>) -> Self {
        let mut game = CommandGame::new();
        game.host.terrain = Some(terrain.clone());
        Self { game, world: Land { terrain: Some(terrain.clone()), ..Land::default() } }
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

    /// 执行一行，要报错：(语言键, 参数)。报错的命令不能改方块，也不能改群系。
    fn fail(&mut self, line: &str) -> (String, Vec<String>) {
        let (blocks, version) = (self.world.written.clone(), self.biome_version());
        let o = self.run(line);
        let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
        assert!(o.results.iter().all(|r| !r.0), "{line} 报了错还有成功的结果：{:?}", o.results);
        assert!(self.world.written == blocks, "{line} 报了错，世界却改了");
        assert_eq!(self.biome_version(), version, "{line} 报了错，群系却改了");
        (e.key().unwrap_or("").to_string(), e.args().to_vec())
    }

    fn biome_version(&self) -> u32 {
        self.world.terrain.as_ref().map_or(0, |t| t.biome_version())
    }

    /// `execute if biome` 认不认这一格是 `name`。
    fn if_biome(&mut self, p: IVec3, name: &str) -> bool {
        let line = format!("execute if biome {} {} {} {name}", p.x, p.y, p.z);
        let o = self.run(&line);
        match o.error {
            None => {
                assert_eq!(o.results, [(true, 1)], "{line} 的结果");
                true
            }
            Some(e) => {
                assert_eq!(e.key().unwrap_or(""), "commands.execute.conditional.fail", "{line} 报的错");
                false
            }
        }
    }

    /// 玩家站到这一格（命令的执行位置）。
    fn stand(&mut self, p: IVec3) {
        self.game.host.game.player.pos = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    }

    fn block(&self, p: IVec3) -> BlockId {
        self.world.block(p)
    }

    /// 把 `min..=max` 填成这种方块。
    fn lay(&mut self, min: IVec3, max: IVec3, id: BlockId) {
        self.world.written.extend(cells(min, max).map(|p| (p, id)));
    }

    /// 以 `pos` 脚下为中心铺一块草地：一层草方块，下面三层泥土。
    fn meadow(&mut self, pos: IVec3) {
        let r = IVec3::new(8, 0, 8);
        self.lay(pos - r - IVec3::Y, pos + r - IVec3::Y, block("grass_block"));
        self.lay(pos - r - IVec3::Y * 4, pos + r - IVec3::Y * 2, block("dirt"));
    }
}

// ---------------- 辅助 ----------------

/// `min..=max` 里的每一格。
fn cells(min: IVec3, max: IVec3) -> impl Iterator<Item = IVec3> {
    (min.y..=max.y).flat_map(move |y| (min.z..=max.z).flat_map(move |z| (min.x..=max.x).map(move |x| IVec3::new(x, y, z))))
}

/// `id` 是不是这种方块（不看属性）。
fn is(id: BlockId, name: &str) -> bool {
    id != AIR && world::blocks::reg().same_block(id, block(name))
}

fn chunk_of(p: IVec3) -> Chunk {
    (p.x >> 4, p.z >> 4)
}

/// 报错：语言键和参数。
fn error(key: &str, args: &[&str]) -> (String, Vec<String>) {
    (key.to_string(), args.iter().map(|a| a.to_string()).collect())
}

/// 一条 `/fillbiome`；`rest` 是位置后面的参数。
fn fill(from: IVec3, to: IVec3, rest: &str) -> String {
    format!("fillbiome {} {} {} {} {} {} {rest}", from.x, from.y, from.z, to.x, to.y, to.z)
}

/// `/fillbiome` 成功时该有的返回值和反馈：`min`、`max` 是对齐到 4 格以后的两个角。
fn filled(count: i32, min: IVec3, max: IVec3) -> (i32, Vec<String>) {
    let args = [count, min.x, min.y, min.z, max.x, max.y, max.z].map(|v| v.to_string()).join(", ");
    (count, vec![format!("commands.fillbiome.success.count({args})")])
}

// ---------------- 放地物的命令 ----------------

/// `pos` 上长着一棵原版的橡树，别的格子和 `before` 一样。形状照官方 jar 的 `worldgen/feature/oak.json`：
/// 直的树干 4～6 格（4 + 0..=2），树叶是 `blob`（高 3、半径 2），从树干顶上一格往下四层，不带装饰；
/// 树干下面的草方块变成泥土（`soil_beneath_tree`）。
fn assert_oak(g: &Game, before: &HashMap<IVec3, BlockId>, pos: IVec3) {
    let changed: HashMap<IVec3, BlockId> = g.world.written.iter().filter(|(p, id)| before.get(*p).copied().unwrap_or(AIR) != **id).map(|(p, id)| (*p, *id)).collect();
    let logs = changed.values().filter(|id| is(**id, "oak_log")).count() as i32;
    assert!((4..=6).contains(&logs), "树干该有 4～6 格，实际 {logs}");
    for y in 0..logs {
        let id = g.block(pos + IVec3::Y * y);
        assert!(is(id, "oak_log"), "{pos} 往上第 {y} 格该是橡木原木，实际是 {}", world::name_of(id));
        assert_eq!(world::blocks::reg().get(id, "axis"), Some("y"), "树干是竖的");
    }
    let top = pos + IVec3::Y * logs;
    assert!(is(g.block(top), "oak_leaves"), "树干顶上一格 {top} 该是橡树叶，实际是 {}", world::name_of(g.block(top)));
    assert!(is(g.block(pos - IVec3::Y), "dirt"), "树干下面的草方块该变成泥土，实际是 {}", world::name_of(g.block(pos - IVec3::Y)));
    let mut leaves = 0;
    for (p, id) in &changed {
        if is(*id, "oak_leaves") {
            let d = *p - top;
            assert!(d.x.abs() <= 2 && d.z.abs() <= 2 && (-3..=0).contains(&d.y), "{p} 的树叶离树冠顶 {top} 太远");
            leaves += 1;
        } else {
            assert!(is(*id, "oak_log") || *p == pos - IVec3::Y, "{p} 多写了 {}", world::name_of(*id));
        }
    }
    // 上面两层半径 1、下面两层半径 2，去掉树干，四角可有可无：至少 5 + 4 + 20 + 20
    assert!(leaves >= 49, "树叶只有 {leaves} 格");
}

/// 能力 commands-terrain / 需求「放地物的命令」/ 场景「放一棵树」
///
/// 种在区块的边上，树叶伸进旁边的区块。再试没写位置的：种在执行位置。
#[test]
fn place_feature_oak() {
    let pos = IVec3::new(47, 70, -25);
    assert_ne!(chunk_of(pos), chunk_of(pos + IVec3::X), "前提：种在区块的边上");
    let mut g = Game::new(&SHARED);
    g.meadow(pos);
    let before = g.world.written.clone();
    assert_eq!(g.ok("place feature minecraft:oak 47 70 -25"), (1, vec!["commands.place.feature.success(minecraft:oak, 47, 70, -25)".to_string()]));
    assert_oak(&g, &before, pos);
    assert!(g.world.written.iter().any(|(p, id)| is(*id, "oak_leaves") && chunk_of(*p) != chunk_of(pos)), "树叶要伸进旁边的区块");

    // 没写位置、没写命名空间
    let stand = IVec3::new(-200, 90, 300);
    let mut g = Game::new(&SHARED);
    g.meadow(stand);
    g.stand(stand);
    let before = g.world.written.clone();
    assert_eq!(g.ok("place feature oak"), (1, vec!["commands.place.feature.success(minecraft:oak, -200, 90, 300)".to_string()]));
    assert_oak(&g, &before, stand);
}

/// 能力 commands-terrain / 需求「放地物的命令」/ 场景「放不成」
///
/// 26.3 `TreeFeature.getMaxFreeTreeHeight`：第 2 层就挡住，能长的高度是 0，不够，一格都不写。
/// 世界没变由 [`Game::fail`] 查。拿掉石头就种得成，说明挡住它的正是石头。
#[test]
fn place_feature_blocked() {
    let pos = IVec3::new(8, 70, 8);
    let mut g = Game::new(&SHARED);
    g.meadow(pos);
    let open = g.world.written.clone();
    let roof = (pos + IVec3::new(-3, 2, -3), pos + IVec3::new(3, 2, 3));
    g.lay(roof.0, roof.1, STONE);
    assert_eq!(g.fail("place feature minecraft:oak 8 70 8"), error("commands.place.feature.failed", &[]));

    g.world.written = open.clone();
    assert_eq!(g.ok("place feature minecraft:oak 8 70 8").0, 1, "没有石头就种得成");
    assert_oak(&g, &open, pos);
}

/// 能力 commands-terrain / 需求「放地物的命令」/ 场景「旁边没加载」
///
/// 周围 8 个区块里哪个没加载都不行，自己没加载也不行；再远的不管。
#[test]
fn place_feature_beside_unloaded() {
    let pos = IVec3::new(-24, 70, 40);
    let (cx, cz) = chunk_of(pos);
    let mut g = Game::new(&SHARED);
    g.meadow(pos);
    let line = "place feature minecraft:oak -24 70 40";
    for (dx, dz) in (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx, dz))) {
        g.world.unloaded = HashSet::from([(cx + dx, cz + dz)]);
        assert_eq!(g.world.loaded(cx, cz), (dx, dz) != (0, 0), "前提：位置所在的区块加载着（除了最中间那次）");
        assert_eq!(g.fail(line), error(UNLOADED, &[]), "差 ({dx}, {dz}) 的区块没加载");
    }
    let far = (-2..=2).flat_map(|dz| (-2..=2).map(move |dx| (dx, dz))).filter(|(dx, dz): &(i32, i32)| dx.abs().max(dz.abs()) == 2);
    g.world.unloaded = far.map(|(dx, dz)| (cx + dx, cz + dz)).collect();
    let before = g.world.written.clone();
    assert_eq!(g.ok(line).0, 1, "隔一个区块的没加载，照放");
    assert_oak(&g, &before, pos);
}

/// 能力 commands-terrain / 需求「放地物的命令」/ 场景「没有这个地物」
///
/// 参数照 26.3 `ResourceOrIdArgument`：id 和注册表的名字。
#[test]
fn place_unknown_feature() {
    let mut g = Game::new(&SHARED);
    g.meadow(IVec3::new(8, 70, 8));
    let want = error("argument.resource_or_id.no_such_element", &["minecraft:nope", "minecraft:worldgen/feature"]);
    assert_eq!(g.fail("place feature minecraft:nope 8 70 8"), want);
    assert_eq!(g.fail("place feature minecraft:nope"), want);
}

// ---------------- 改群系的命令 ----------------

/// 能力 commands-terrain / 需求「改群系的命令」/ 场景「改一片」
///
/// 原来 4×4×4 个四分之一格都是平原（[`PLAINS`] 查过），所以正好变 64 格。两个角没对齐，反馈里是对齐以后的。
#[test]
fn fill_biome_box() {
    let t = build(&[]);
    let lo = *PLAINS;
    let mut g = Game::new(&t);
    // 里面离边至少 4 格的点，和外面六个方向离边 4 格的点
    let inside = [IVec3::splat(4), IVec3::splat(8), IVec3::splat(11), IVec3::new(4, 11, 8)].map(|d| lo + d);
    let outside = [IVec3::X, IVec3::Y, IVec3::Z].map(|a| [IVec3::splat(8) - a * 13, IVec3::splat(8) + a * 12]).concat();
    for p in inside.into_iter().chain(outside.iter().map(|d| lo + *d)) {
        assert_eq!(biome(&t, p), "minecraft:plains", "前提：{p} 原来是平原");
        assert!(g.if_biome(p, "minecraft:plains") && !g.if_biome(p, "minecraft:desert"), "前提：命令也认 {p} 是平原");
    }

    // 两个角的次序也是乱的
    let line = fill(lo + IVec3::new(15, 1, 14), lo + IVec3::new(2, 13, 0), "minecraft:desert");
    assert_eq!(g.ok(&line), filled(64, lo, lo + IVec3::splat(12)));
    for p in inside {
        assert!(g.if_biome(p, "minecraft:desert") && !g.if_biome(p, "minecraft:plains"), "{p} 该变成沙漠，实际是 {}", biome(&t, p));
    }
    for d in outside {
        assert!(g.if_biome(lo + d, "minecraft:plains"), "外面的 {} 不该变，实际是 {}", lo + d, biome(&t, lo + d));
    }
    assert!(g.world.written.is_empty(), "/fillbiome 不动方块");
}

/// 能力 commands-terrain / 需求「改群系的命令」/ 场景「只改符合的」
///
/// 西边 8 格宽是沙漠、东边 8 格宽是平原：各 2×4×4 = 32 个四分之一格。再用标签换回去一次。
#[test]
fn fill_biome_replace() {
    let t = build(&[]);
    let lo = *PLAINS;
    let hi = lo + IVec3::splat(15);
    let (west, east) = (lo + IVec3::new(4, 8, 8), lo + IVec3::new(12, 8, 8));
    let mut g = Game::new(&t);
    assert_eq!(g.ok(&fill(lo, lo + IVec3::new(7, 15, 15), "minecraft:desert")).0, 32, "前提：西边一半改成沙漠");
    assert_eq!((biome(&t, west), biome(&t, east)), ("minecraft:desert", "minecraft:plains"), "前提：一半沙漠、一半平原");

    let top = lo + IVec3::splat(12);
    assert_eq!(g.ok(&fill(lo, hi, "minecraft:forest replace minecraft:desert")), filled(32, lo, top));
    assert_eq!((biome(&t, west), biome(&t, east)), ("minecraft:forest", "minecraft:plains"), "只有沙漠那一半变成森林");
    // 已经没有沙漠了
    assert_eq!(g.fail(&fill(lo, hi, "minecraft:savanna replace minecraft:desert")), error("commands.fillbiome.no_changes", &[]));

    // 标签：forest 在 #minecraft:is_forest 里，plains 不在
    assert_eq!(g.ok(&fill(lo, hi, "minecraft:savanna replace #minecraft:is_forest")), filled(32, lo, top));
    assert_eq!((biome(&t, west), biome(&t, east)), ("minecraft:savanna", "minecraft:plains"), "只有森林那一半变成热带草原");

    // 不认识的名字
    assert_eq!(g.fail(&fill(lo, hi, "minecraft:nope")), error("argument.resource.not_found", &["minecraft:nope", BIOME_REGISTRY]));
    assert_eq!(g.fail(&fill(lo, hi, "minecraft:desert replace minecraft:nope")), error("argument.resource.not_found", &["minecraft:nope", BIOME_REGISTRY]));
    assert_eq!(g.fail(&fill(lo, hi, "minecraft:desert replace #minecraft:nope")), error("argument.resource_tag.not_found", &["minecraft:nope", BIOME_REGISTRY]));
}

/// 能力 commands-terrain / 需求「改群系的命令」/ 场景「没有变化」
///
/// 范围里已经全是要改成的群系；对齐以后盖到同一片的另一种写法也一样。
#[test]
fn fill_biome_no_changes() {
    let t = build(&[]);
    let lo = *PLAINS;
    let mut g = Game::new(&t);
    let none = error("commands.fillbiome.no_changes", &[]);
    assert_eq!(g.fail(&fill(lo, lo + IVec3::splat(15), "minecraft:plains")), none, "本来就是平原");

    let line = fill(lo, lo + IVec3::splat(15), "minecraft:desert");
    assert_eq!(g.ok(&line).0, 64);
    assert_eq!(g.fail(&line), none, "同一条再执行一次");
    assert_eq!(g.fail(&fill(lo + IVec3::splat(3), lo + IVec3::splat(12), "minecraft:desert")), none, "对齐以后是同一片");
    // 大一圈（东边多一列四分之一格）：只数真的变了的
    assert_eq!(g.ok(&fill(lo, lo + IVec3::new(16, 15, 15), "minecraft:desert")).0, 16, "只数真的变了的");
}

/// 能力 commands-terrain / 需求「改群系的命令」/ 场景「太大」
///
/// 对齐以后是 0～60，61³ = 226981。
#[test]
fn fill_biome_too_big() {
    let t = build(&[]);
    let mut g = Game::new(&t);
    let want = error("commands.fillbiome.toobig", &["32768", "226981"]);
    assert_eq!(g.fail("fillbiome 0 0 0 63 63 63 minecraft:desert"), want);
    assert_eq!(g.fail("fillbiome 63 63 63 0 0 0 minecraft:desert replace minecraft:plains"), want, "反过来写、带 replace 的也一样");
    assert_eq!(t.biome_version(), 0, "一格都没改");
}

/// 能力 commands-terrain / 需求「改群系的命令」/ 场景「没加载」
///
/// 三个区块一排，两个角都加载着、中间那个没加载；和角上那个没加载。
#[test]
fn fill_biome_unloaded() {
    let t = build(&[]);
    let lo = *PLAINS;
    let (from, to) = (lo - IVec3::X * 16, lo + IVec3::new(31, 15, 15));
    let line = fill(from, to, "minecraft:desert");
    let mut g = Game::new(&t);
    let centers = [-8, 8, 24].map(|x| lo + IVec3::new(x, 8, 8));
    for (c, what) in [(lo, "中间的"), (from, "第一个角的"), (to, "第二个角的")] {
        g.world.unloaded = HashSet::from([chunk_of(c)]);
        assert_eq!(g.fail(&line), error(UNLOADED, &[]), "{what}区块没加载");
        assert_eq!(t.biome_version(), 0, "{what}区块没加载：一格都没改");
        assert_eq!(centers.map(|p| biome(&t, p)), ["minecraft:plains"; 3], "{what}区块没加载：加载着的也不能改");
    }
    // 都加载了就成：12×4×4 个四分之一格
    g.world.unloaded.clear();
    assert_eq!(g.ok(&line), filled(192, from, lo + IVec3::new(28, 12, 12)));
    assert_eq!(centers.map(|p| biome(&t, p)), ["minecraft:desert"; 3]);
}

// ---------------- 改过的群系影响气候和颜色 ----------------

/// 能力 commands-terrain / 需求「改过的群系影响气候和颜色」/ 场景「气候跟着变」
///
/// 后半测颜色：改成樱花树林，它的草、树叶、水的颜色在官方 jar 里直接写着（#b6db61、#b6db61、#5db7ef，平原的水是 #3f76e4）。
/// 雪原和平原的草色只差在颜色图里，测试进程没有读颜色图，比不出来，所以不用雪原。
#[test]
fn edited_biome_changes_climate_and_colors() {
    let t = build(&[]);
    let lo = *PLAINS;
    let (cx, cz) = chunk_of(lo);
    let y = t.grounds(lo.x + 8, lo.z + 8, 1, 1).expect("原版世界的地面当场就有")[0].top + 1;
    let around: Vec<Chunk> = (-1..=1).flat_map(|z| (-1..=1).map(move |x| (cx + x, cz + z))).filter(|c| *c != (cx, cz)).collect();
    let climates = |t: &Terrain| around.iter().map(|c| t.climate(c.0, c.1)).collect::<Vec<_>>();
    let (before, others) = (t.climate(cx, cz), climates(&t));
    assert!(!before.cold(y) && before.rain, "前提：平原下雨、不下雪，实际 {before:?}");

    let mut g = Game::new(&t);
    // 只改地下的，地表的气候不变
    let deep = lo - IVec3::Y * 32;
    assert!(g.ok(&fill(deep, deep + IVec3::splat(15), "minecraft:snowy_plains")).0 > 0);
    assert_eq!(t.climate(cx, cz), before, "只改了地下，地表的气候不变");
    // 地表的
    assert_eq!(g.ok(&fill(lo, lo + IVec3::splat(15), "minecraft:snowy_plains")).0, 64);
    let after = t.climate(cx, cz);
    assert!(after.cold(y) && after.rain, "雪原冷得能下雪，实际 {after:?}");
    assert_eq!(climates(&t), others, "旁边没改的区块气候不变");

    // ---- 颜色 ----
    let t = build(&[]);
    let area = |origin: [i32; 2], texel: i32, n: usize| world::tint::biome_area(&t, origin, texel, n, n).expect("原版世界有颜色");
    // 8×8 个点，每点 32 格；改的区块在 (3, 3) 这一点里，占四分之一
    const AT: usize = 3 * 8 + 3;
    let origin = [lo.x - 96, lo.z - 96];
    let (one, wide) = (area([lo.x, lo.z], 16, 1), area(origin, 32, 8));
    assert_eq!(one[0][2], 0xE4_763F, "前提：平原的水色（0xBBGGRR）");
    assert_eq!(wide[AT], one[0], "前提：改之前整个点都是平原的颜色");
    let mut g = Game::new(&t);
    assert_eq!(g.ok(&fill(lo, lo + IVec3::splat(15), "minecraft:cherry_grove")).0, 64);

    let cherry = [0x61_DBB6, 0x61_DBB6, 0xEF_B75D];
    assert_eq!(area([lo.x, lo.z], 16, 1), [cherry], "改过的 16×16 格是樱花树林的颜色");
    let now = area(origin, 32, 8);
    for (i, (now, was)) in now.iter().zip(&wide).enumerate() {
        if i != AT {
            assert_eq!(now, was, "离得远的第 {i} 点颜色不变");
            continue;
        }
        assert_ne!(now, was, "一个点里只改了 16×16 格也要看得出来");
        for (what, k) in [("草", 0), ("树叶", 1), ("水", 2)] {
            for shift in [0, 8, 16] {
                let part = |c: u32| (c >> shift & 255) as f64;
                let want = part(was[k]) * 0.75 + part(cherry[k]) * 0.25;
                assert!((part(now[k]) - want).abs() <= 1.0, "{what}的颜色该混进四分之一：该是 {want}，实际是 {}", part(now[k]));
            }
        }
    }
}

/// 能力 commands-terrain / 需求「改过的群系影响气候和颜色」/ 场景「生成不受影响」
///
/// 一份没改过；另一份先把整个区块从底到顶改成沙漠，再第一次生成（不会吃到改之前的缓存）。沙漠的地面是沙子、没有草，
/// 生成时要是看了改过的群系，这一列和相邻的都会不同。
#[test]
fn edited_biome_keeps_generation() {
    let (plain, edited) = (build(&[]), build(&[]));
    let lo = *PLAINS;
    let (cx, cz) = chunk_of(lo);
    let n = edited.generator().fill_biomes([lo.x, -64, lo.z], [lo.x + 15, 319, lo.z + 15], "minecraft:desert", &|_| true);
    assert_eq!(n, 4 * 4 * 96, "前提：整个区块的四分之一格都改了");
    assert_eq!(biome(&edited, lo + IVec3::splat(8)), "minecraft:desert", "前提：改成了沙漠");
    assert!(plain.grounds(lo.x, lo.z, 1, 16).expect("原版世界的地面当场就有").iter().any(|g| is(g.id, "grass_block")), "前提：没改过的地面有草方块");

    for (x, z) in (-1..=1).flat_map(|z| (-1..=1).map(move |x| (cx + x, cz + z))) {
        let column = |t: &Terrain| -> Arc<Column> { t.column(x, z, 0).expect("原版世界的列当场就有") };
        let (want, got) = (column(&plain), column(&edited));
        assert_eq!(want.height, got.height);
        for y in want.height.ys() {
            for i in 0..256 {
                let (a, b) = (want.get(i & 15, y, i >> 4), got.get(i & 15, y, i >> 4));
                assert_eq!(a, b, "区块 ({x}, {z}) 列内 ({}, {y}, {}) 该是 {}，实际是 {}", i & 15, i >> 4, world::name_of(a), world::name_of(b));
            }
        }
    }
}

// ---------------- 镜像放模板 ----------------

/// 模板 `ws:hut` 的最大角（7×5×7）。
const HUT: IVec3 = IVec3::new(6, 4, 6);

/// 在填满石头的地方放一次小屋，`extra` 是位置后面的参数，`turn` 是模板里的位置该到哪（相对给的位置）。
/// 返回 [`cells`] 次序的模板每一格放成了什么（没写的还是石头），和猫的位置（相对给的位置）。小屋外面一圈不能被写。
fn place_hut(extra: &str, turn: fn(IVec3) -> IVec3) -> (Vec<BlockId>, DVec3) {
    let pos = IVec3::new(40, 80, -90);
    let mut g = Game::new(&PACKED);
    let (a, b) = (pos + turn(IVec3::ZERO), pos + turn(HUT));
    let (min, max) = (a.min(b) - IVec3::ONE, a.max(b) + IVec3::ONE);
    g.lay(min, max, STONE);
    let line = format!("place template ws:hut 40 80 -90 {extra}");
    assert_eq!(g.ok(&line), (1, vec!["commands.place.template.success(ws:hut, 40, 80, -90)".to_string()]), "{line}");

    let inside: HashSet<IVec3> = cells(IVec3::ZERO, HUT).map(|t| pos + turn(t)).collect();
    assert_eq!(inside.len(), 245, "前提：{line} 的坐标变换一格对一格");
    for (p, id) in &g.world.written {
        assert!(inside.contains(p) || *id == STONE, "{line}：小屋外面的 {p} 写了 {}", world::name_of(*id));
    }
    let mobs = &g.game.host.game.mobs.list;
    assert_eq!(mobs.len(), 1, "{line}：只放一只猫（村民引擎没有）");
    assert!(mobs[0].kind == Kind::Cat, "{line}：放的是猫");
    (cells(IVec3::ZERO, HUT).map(|t| g.block(pos + turn(t))).collect(), mobs[0].pos - pos.as_dvec3())
}

/// 能力 vanilla-structures / 需求「放结构的命令」/ 场景「镜像放模板」
///
/// 坐标照 26.3 `StructureTemplate.transform`：`LEFT_RIGHT` 是 z → −z，`FRONT_BACK` 是 x → −x，然后 `CLOCKWISE_90` 是
/// (x, z) → (−z, x)，轴心在给的位置；生物的坐标翻的是 1 − z、1 − x，转 90° 是 (1 − z, x)。
/// 每一格和没镜像放下的那一格比。小屋里有朝向的只有朝南的箱子（原木是竖的，半砖没有朝向）。
#[test]
fn place_template_mirrored() {
    // 先建局（装上测试模组）再取注册表
    let (plain, cat) = place_hut("none none", |t| t);
    let r = world::blocks::reg();
    let at = |t: IVec3| plain[cells(IVec3::ZERO, HUT).position(|c| c == t).unwrap()];
    // 前提：小屋沿 x、沿 z 翻过来都和原来不一样
    assert!(is(at(IVec3::new(0, 2, 3)), "glass") && !is(at(IVec3::new(6, 2, 3)), "glass"), "前提：玻璃只在西面有，东面没有");
    let chest = at(IVec3::new(1, 1, 1));
    assert!(is(chest, "chest") && !is(at(IVec3::new(1, 1, 5)), "chest"), "前提：箱子靠北");
    assert_eq!(r.get(chest, "facing"), Some("south"), "前提：箱子朝南");
    assert_eq!(plain.iter().filter(|id| **id == STONE).count(), 1, "前提：只有拼图方块那一格没写");
    assert!(cat.distance(DVec3::new(3.5, 1.0, 3.5)) < 1e-6, "前提：没镜像时猫在 (3.5, 1, 3.5)，实际 {cat}");

    type Case = (&'static str, fn(IVec3) -> IVec3, &'static str, DVec3);
    let cases: [Case; 3] = [
        ("none left_right", |t| IVec3::new(t.x, t.y, -t.z), "north", DVec3::new(3.5, 1.0, -2.5)),
        ("none front_back", |t| IVec3::new(-t.x, t.y, t.z), "south", DVec3::new(-2.5, 1.0, 3.5)),
        // 先沿 x 翻：(−x, z)；再顺时针转：(−z, −x)。箱子翻完还朝南，转完朝西
        ("clockwise_90 front_back", |t| IVec3::new(-t.z, t.y, -t.x), "west", DVec3::new(-2.5, 1.0, -2.5)),
    ];
    for (extra, turn, facing, cat) in cases {
        let (got, at) = place_hut(extra, turn);
        for ((t, got), was) in cells(IVec3::ZERO, HUT).zip(got).zip(&plain) {
            let want = if is(*was, "chest") { r.with(*was, "facing", facing) } else { *was };
            assert_eq!(got, want, "{extra}：模板 {t}（到了 {}）该是 {}，实际是 {}", turn(t), world::name_of(want), world::name_of(got));
        }
        assert!(at.distance(cat) < 1e-6, "{extra}：猫该在 {cat}，实际在 {at}");
    }
}
