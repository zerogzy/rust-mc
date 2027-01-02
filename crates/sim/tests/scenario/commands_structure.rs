//! 场景测试：结构的命令 `/locate structure`、`/place structure|jigsaw|template`（openspec 变更 terrain-structures，
//! specs/vanilla-structures/spec.md 的「找结构的命令」「放结构的命令」两条需求，一个场景一个测试；design.md D8）。
//!
//! - 地形是预设 `minecraft:normal`、种子 12345，装着 `crates/world/tests/data/structures-pack`（见里面的 `说明.md`；
//!   规格里的 `t:house` 等是占位，这里用包里实际的名字）。要本机的官方 26.3 jar，没有就失败。地形建一次，各测试共用。
//! - 命令引擎、玩家、生物用 `modtest::commandhost::CommandGame` 的，世界换成 [`Land`]：最低 −64、高 384，全是空气，
//!   能把某个区块记成没加载（`CommandGame` 自己的世界哪里都算加载着）。结构落在哪个高度由地形的高度图定，和 [`Land`] 里有什么无关。
//! - 期望的方块照 `说明.md` 里模板的形状和格数独立写出来；`/locate` 的期望照原版的找法用 `structure_starts` 自己算，
//!   不调 `locate_structure`。

use glam::{DVec3, IVec3};
use modtest::block;
use modtest::commandhost::{CommandGame, TestHost, text};
use sim::commands::{Host, Outcome, Titled};
use sim::hooks::command::{PermissionLevel, Text};
use sim::item::{Slot, Stack};
use sim::level::{Level, View};
use sim::mob::{Kind, Mobs, flag};
use sim::place::Edits;
use sim::player::Player;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use world::generated::Generated;
use world::generator::{GeneratorContext, Placed, Registry};
use world::terrain_gen::Terrain;
use world::vanilla::STRUCTURE_SET;
use world::{AIR, BlockId, LevelHeight, STONE};

type Chunk = (i32, i32);

const SEED: i64 = 12345;
/// 测试数据包里随机分布的结构集（除了 `ws:desert_only`）的 spacing、separation（`说明.md`「结构集」）。
const SPACING: i32 = 24;
const SEPARATION: i32 = 12;

// ---------------- 地形 ----------------

/// 本机的 26.3 客户端 jar，位置照 `assets::find_jar`（sim 的测试没有依赖 assets），只认 26.3。
static JAR: LazyLock<PathBuf> = LazyLock::new(|| {
    let dirs = [("USERPROFILE", "horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"), ("APPDATA", ".minecraft/versions/26.3/26.3.jar")];
    let list: Vec<PathBuf> = dirs.iter().filter_map(|(var, file)| Some(PathBuf::from(std::env::var_os(var)?).join(file))).collect();
    list.iter().find(|p| p.is_file()).cloned().unwrap_or_else(|| panic!("找不到官方 26.3 客户端 jar，这组测试必须有它，找过 {list:?}"))
});

/// 装了测试数据包的新世界（没有生成记录）。
static PACKED: LazyLock<Arc<Terrain>> = LazyLock::new(|| build(&Generated::default()));

/// 装着测试数据包建原版地形；`generated` 是存档里的生成记录。
fn build(generated: &Generated) -> Arc<Terrain> {
    // 方块对照表要用注册表，先装上测试模组（和 `CommandGame` 装的是同一套）
    let _ = block("stone");
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").expect("没有预设 minecraft:normal");
    let packs = [PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../world/tests/data/structures-pack"))];
    assert!(packs[0].join("pack.mcmeta").is_file(), "前提：测试数据包在 {:?}", packs[0]);
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar: Some(JAR.as_path()),
        bare: &[],
        generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &packs.map(world::PackAt::Path),
    };
    let t = r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("建不了原版世界：{e}"));
    assert!(t.structure_sets().iter().any(|s| s == "ws:thin"), "前提：数据包的结构集启用了，实际 {:?}", t.structure_sets());
    Arc::new(t)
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
    /// 地形是装了测试数据包的 [`PACKED`]。
    fn new() -> Self {
        Self::with(Some(PACKED.clone()))
    }

    fn with(terrain: Option<Arc<Terrain>>) -> Self {
        let mut game = CommandGame::new();
        game.host.terrain = terrain;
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

    /// 执行一行，要报错：(语言键, 参数)。报错的命令不能动世界、不能放生物。
    fn fail(&mut self, line: &str) -> (String, Vec<String>) {
        let (blocks, mobs) = (self.world.written.clone(), self.game.host.game.mobs.list.len());
        let o = self.run(line);
        let e = o.error.unwrap_or_else(|| panic!("{line} 没有报错：{:?}", o.results));
        assert!(o.results.iter().all(|r| !r.0), "{line} 报了错还有成功的结果：{:?}", o.results);
        assert!(self.world.written == blocks, "{line} 报了错，世界却改了");
        assert_eq!(self.game.host.game.mobs.list.len(), mobs, "{line} 报了错，却放了生物");
        (e.key().unwrap_or("").to_string(), e.args().to_vec())
    }

    /// 报错的语言键。
    fn fail_key(&mut self, line: &str) -> String {
        self.fail(line).0
    }

    /// 玩家站到这一格（命令的执行位置）。
    fn stand(&mut self, p: IVec3) {
        self.game.host.game.player.pos = p.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    }

    fn block(&self, p: IVec3) -> BlockId {
        self.world.block(p)
    }

    /// 写过的格子里这种方块（不看属性）有几格。
    fn count(&self, name: &str) -> usize {
        self.world.written.values().filter(|&&id| is(id, name)).count()
    }

    /// 写过的格子里不是空气的有几格。
    fn solid(&self) -> usize {
        self.world.written.values().filter(|&&id| id != AIR).count()
    }

    /// 把 `min..=max` 填成石头（模板里没有石头，哪些格子被写过一眼看得出）。
    fn fill_stone(&mut self, min: IVec3, max: IVec3) {
        for p in cells(min, max) {
            self.world.written.insert(p, STONE);
        }
    }

    /// 活着的猫：(位置, 有没有 `flag::KEEP`)。
    fn cats(&self) -> Vec<(DVec3, bool)> {
        self.game.host.game.mobs.list.iter().filter(|m| m.kind == Kind::Cat && m.alive()).map(|m| (m.pos, m.has(flag::KEEP))).collect()
    }

    fn mob_count(&self) -> usize {
        self.game.host.game.mobs.list.len()
    }
}

// ---------------- 辅助 ----------------

/// `id` 是不是这种方块（不看属性）；`air` 就是空气。
fn is(id: BlockId, name: &str) -> bool {
    if name == "air" { id == AIR } else { world::blocks::reg().same_block(id, block(name)) }
}

/// `min..=max` 里的每一格。
fn cells(min: IVec3, max: IVec3) -> impl Iterator<Item = IVec3> {
    (min.y..=max.y).flat_map(move |y| (min.z..=max.z).flat_map(move |z| (min.x..=max.x).map(move |x| IVec3::new(x, y, z))))
}

fn chunk_of(p: IVec3) -> Chunk {
    (p.x >> 4, p.z >> 4)
}

/// 生成器直接给的结果叠起来：每一格最后是什么（后写的盖先写的）。
fn folded(placed: &Placed) -> HashMap<IVec3, BlockId> {
    placed.blocks.iter().map(|&(p, id)| (IVec3::from_array(p), id)).collect()
}

/// 世界里写过的格子和 `want` 一模一样（两个方向都查）。
fn assert_world_is(g: &Game, want: &HashMap<IVec3, BlockId>, what: &str) {
    for (p, id) in want {
        assert_eq!(g.block(*p), *id, "{what}：{p} 该是 {}，实际是 {}", world::name_of(*id), world::name_of(g.block(*p)));
    }
    for (p, id) in &g.world.written {
        assert_eq!(want.get(p), Some(id), "{what}：{p} 多写了 {}", world::name_of(*id));
    }
}

/// `/locate` 报的距离：水平距离按 float 算再向下取整（26.3 `LocateCommand.dist`）。
fn flat_distance(from: IVec3, x: i32, z: i32) -> i32 {
    let (dx, dz) = (x - from.x, z - from.z);
    ((dx * dx + dz * dz) as f32).sqrt().floor() as i32
}

/// 区块所在的格子（26.3 `RandomSpreadStructurePlacement.getPotentialStructureChunk` 里的 `floorDiv`）。
fn grid_of(c: Chunk) -> Chunk {
    (c.0.div_euclid(SPACING), c.1.div_euclid(SPACING))
}

/// 格子 (gx, gz) 里结构 `id` 的起点区块：把这个格子的 24×24 个区块用 `structure_starts` 全看一遍。
/// 线性分布的每个格子正好一个候选区块，落在格子的前 12×12 里（`说明.md`「结构集」）；不是这样就失败。
fn start_in(t: &Terrain, id: &str, (gx, gz): Chunk) -> Chunk {
    let mut found = Vec::new();
    for cz in gz * SPACING..(gz + 1) * SPACING {
        for cx in gx * SPACING..(gx + 1) * SPACING {
            if t.structure_starts(cx, cz).iter().any(|s| &*s.structure == id) {
                found.push((cx, cz));
            }
        }
    }
    assert_eq!(found.len(), 1, "前提：格子 ({gx}, {gz}) 里 {id} 正好一个起点，实际 {found:?}");
    let c = found[0];
    let limit = SPACING - SEPARATION;
    assert!(c.0 - gx * SPACING < limit && c.1 - gz * SPACING < limit, "前提：{id} 的起点 {c:?} 落在格子 ({gx}, {gz}) 的前 {limit}×{limit} 里");
    c
}

/// `/locate structure <问的>` 成功时该有的反馈。结构集没有 `locate_offset`，报的是起点区块的角。
fn located(asked_shown: &str, from: IVec3, c: Chunk) -> (i32, Vec<String>) {
    let (x, z) = (c.0 * 16, c.1 * 16);
    let d = flat_distance(from, x, z);
    (d, vec![format!("commands.locate.structure.success({asked_shown}, [{x}, ~, {z}], {d})")])
}

// ---------------- 模板的形状（照 说明.md） ----------------

/// 模板 `ws:hut`（7×5×7）里 (x, y, z) 这一格是什么方块。None = 拼图方块（引擎没有这种方块，`/place template` 没有默认处理器，
/// 不会换成 `final_state`，所以这一格不写）。
fn hut_cell(x: i32, y: i32, z: i32) -> Option<&'static str> {
    let wall = x == 0 || x == 6 || z == 0 || z == 6;
    let corner = (x == 0 || x == 6) && (z == 0 || z == 6);
    Some(match (y, wall) {
        (0, _) => "oak_planks",
        (4, _) => "oak_slab",
        (_, true) if corner => "oak_log",
        (2, true) if [(3, 0), (3, 6), (0, 3)].contains(&(x, z)) => "glass",
        (1, true) if (x, z) == (6, 3) => return None,
        (_, true) => "cobblestone",
        (1, false) if (x, z) == (1, 1) => "chest",
        (_, false) => "air",
    })
}

/// 模板 `ws:hut` 的每一格：(模板里的位置, 方块)。
fn hut_cells() -> impl Iterator<Item = (IVec3, Option<&'static str>)> {
    cells(IVec3::ZERO, IVec3::new(6, 4, 6)).map(|p| (p, hut_cell(p.x, p.y, p.z)))
}

/// 不转。
fn keep(p: IVec3) -> IVec3 {
    p
}

/// 顺时针转 90°，轴心在原点（26.3 `StructureTemplate.transform`：`CLOCKWISE_90` 是 (x, z) → (−z, x)）。
fn clockwise(p: IVec3) -> IVec3 {
    IVec3::new(-p.z, p.y, p.x)
}

/// 转过以后小屋占的范围，四周再多出一格（好查外面没被写）。
fn hut_box(pos: IVec3, turn: fn(IVec3) -> IVec3) -> (IVec3, IVec3) {
    let (a, b) = (pos + turn(IVec3::ZERO), pos + turn(IVec3::new(6, 4, 6)));
    (a.min(b) - IVec3::ONE, a.max(b) + IVec3::ONE)
}

/// 在填满石头的一块地方放一次小屋的模板（`extra` 是位置后面的参数），返回被写过的格子（模板里的位置）。
/// 被写过的每一格都要是模板那一格的方块；拼图方块那一格、小屋外面一圈都要还是石头。
fn place_hut(g: &mut Game, pos: IVec3, turn: fn(IVec3) -> IVec3, extra: &str) -> BTreeSet<[i32; 3]> {
    let (min, max) = hut_box(pos, turn);
    g.fill_stone(min, max);
    let line = format!("place template ws:hut {} {} {}{extra}", pos.x, pos.y, pos.z);
    let (value, feedback) = g.ok(&line);
    assert_eq!(value, 1, "{line} 的返回值");
    assert_eq!(feedback, [format!("commands.place.template.success(ws:hut, {}, {}, {})", pos.x, pos.y, pos.z)], "{line} 的反馈");

    let mut placed = BTreeSet::new();
    let mut inside = HashSet::new();
    for (t, want) in hut_cells() {
        let p = pos + turn(t);
        inside.insert(p);
        let got = g.block(p);
        if got == STONE {
            continue;
        }
        let want = want.unwrap_or_else(|| panic!("{line}：拼图方块那一格 {t}（世界里 {p}）被写成了 {}", world::name_of(got)));
        assert!(is(got, want), "{line}：模板 {t}（世界里 {p}）该是 {want}，实际是 {}", world::name_of(got));
        placed.insert(t.to_array());
    }
    for p in cells(min, max).filter(|p| !inside.contains(p)) {
        assert_eq!(g.block(p), STONE, "{line}：小屋外面的 {p} 被写了");
    }
    placed
}

// ---------------- 找结构的命令 ----------------

/// 能力 vanilla-structures / 需求「找结构的命令」/ 场景「找到最近的」
///
/// 期望照 26.3 `ChunkGenerator.findNearestMapStructure` 独立算：随机分布的从执行位置所在的格子起一圈一圈往外
/// （一圈 = `spacing` 个区块，x 在外、z 在里，只走边），哪一圈碰到有起点的格子就停。这个包里每个格子都有一个 `ws:thin`，
/// 所以报的是**执行位置所在格子里的那个**，不一定是直线最近的。
/// 后半测生成记录（design.md D8）：起点区块去过、当时的名单里没有这个结构集的不算，要报下一圈的第一个。
#[test]
fn locate_nearest() {
    // 执行位置所在的区块在格子的后半（候选只落在前半），所以起点一定不在这个区块
    for from in [IVec3::new(46 * 16 + 3, 64, 46 * 16 + 11), IVec3::new(-5 * 16 + 2, 90, -30 * 16 + 7)] {
        let origin = chunk_of(from);
        let c = start_in(&PACKED, "ws:thin", grid_of(origin));
        assert_ne!(c, origin, "前提：最近的起点不在执行位置所在的区块");
        let want = located("ws:thin", from, c);
        assert!(want.0 > 0, "前提：距离不是 0");

        let mut g = Game::new();
        g.stand(from);
        assert_eq!(g.ok("locate structure ws:thin"), want, "从 {from} 找 ws:thin（该是区块 {c:?} 的角）");
        assert!(g.world.written.is_empty() && g.mob_count() == 0, "/locate 不动世界");
    }

    // ---- 生成记录 ----
    let from = IVec3::new(46 * 16 + 3, 64, 46 * 16 + 11);
    let grid = grid_of(chunk_of(from));
    assert_eq!(grid, (1, 1));
    let near = start_in(&PACKED, "ws:thin", grid);
    // 第 1 圈照 x 在外、z 在里的次序，第一个是 (−1, −1) 那一格
    let next = start_in(&PACKED, "ws:thin", (grid.0 - 1, grid.1 - 1));
    // 对照：另一个格子里的起点区块也去过，但当时的名单里有这个结构集
    let far_from = IVec3::new(116 * 16 + 5, 64, 116 * 16 + 5);
    let kept = start_in(&PACKED, "ws:thin", grid_of(chunk_of(far_from)));

    let with: Vec<String> = PACKED.feature_set();
    let without: Vec<String> = with.iter().filter(|n| !n.starts_with(STRUCTURE_SET)).cloned().collect();
    assert!(with.contains(&format!("{STRUCTURE_SET}ws:thin")), "前提：现在的名单里有结构集 ws:thin，实际 {with:?}");
    assert!(without.len() < with.len() && !without.iter().any(|n| n.contains("ws:thin")));
    let mut record = Generated::default();
    record.set_current(without.clone());
    record.mark(near);
    record.set_current(with.clone());
    record.mark(kept);
    assert_eq!(record.set_of(near), Some(&without), "前提：区块 {near:?} 记成了在没有结构集的名单下生成的");
    assert_eq!(record.set_of(kept), Some(&with), "前提：区块 {kept:?} 记成了在有结构集的名单下生成的");
    assert_eq!(record.set_of(next), None, "前提：区块 {next:?} 没去过");

    let visited = build(&record);
    assert!(visited.structure_starts(near.0, near.1).iter().any(|s| &*s.structure == "ws:thin"), "前提：照算区块 {near:?} 还是有 ws:thin 的起点");
    let mut g = Game::with(Some(visited));
    g.stand(from);
    let want = located("ws:thin", from, next);
    assert_ne!(want, located("ws:thin", from, near), "前提：跳过和不跳过报的不一样");
    assert_eq!(g.ok("locate structure ws:thin"), want, "区块 {near:?} 去过、当时没有这个结构集，要跳过它报 {next:?}");
    // 去过、当时就有这个结构集的照样算
    g.stand(far_from);
    assert_eq!(g.ok("locate structure ws:thin"), located("ws:thin", far_from, kept), "区块 {kept:?} 去过、当时有这个结构集，照样算");
}

/// 能力 vanilla-structures / 需求「找结构的命令」/ 场景「标签」
///
/// `#ws:houses` 里是 `ws:thin`、`ws:box` 两种，各在自己的结构集里；第 0 圈两个集都有起点，取离执行位置近的那个
/// （26.3 比的是 `distSqr`，带 y；报的位置 y 都是 0）。名字显示成 `#ws:houses (实际找到的结构 id)`。
#[test]
fn locate_tag() {
    let mut winners = HashMap::new();
    // 在区块 0..72 的九个格子里各找一个执行位置，两种结构都要当过"找到的那个"
    for grid in (0..9).map(|i| (i % 3, i / 3)) {
        let from = IVec3::new((grid.0 * SPACING + 12) * 16 + 8, 70, (grid.1 * SPACING + 12) * 16 + 8);
        assert_eq!(grid_of(chunk_of(from)), grid);
        let dist = |c: Chunk| {
            let (dx, dy, dz) = ((c.0 * 16 - from.x) as f64, -from.y as f64, (c.1 * 16 - from.z) as f64);
            dx * dx + dy * dy + dz * dz
        };
        let (thin, bx) = (start_in(&PACKED, "ws:thin", grid), start_in(&PACKED, "ws:box", grid));
        if dist(thin) == dist(bx) {
            continue; // 一样远的不拿来测（谁先谁后不是这个场景要说的）
        }
        let (id, c) = if dist(bx) < dist(thin) { ("ws:box", bx) } else { ("ws:thin", thin) };
        winners.entry(id).or_insert((from, c));
    }
    assert_eq!(winners.len(), 2, "前提：九个格子里 ws:thin、ws:box 都有离得更近的时候，实际 {winners:?}");

    for (id, (from, c)) in winners {
        let mut g = Game::new();
        g.stand(from);
        let want = located(&format!("#ws:houses ({id})"), from, c);
        assert_eq!(g.ok("locate structure #ws:houses"), want, "从 {from} 找 #ws:houses（该是 {id}，区块 {c:?}）");
    }
}

/// 能力 vanilla-structures / 需求「找结构的命令」/ 场景「找不到和不存在」
///
/// - 不存在的 id、不存在的标签：`commands.locate.structure.invalid`，参数是问的名字。
/// - `minecraft:village_plains`：官方 jar 里有这个结构（注册表里查得到），但官方的结构集不启用，哪个启用的集都不放它，
///   所以是 `commands.locate.structure.not_found`（原版 `placementScans` 是空的时候也是这个）。
/// - 宿主没有地形：实现当作注册表里没有，走 `invalid`（`Host::terrain` 的说明）。
///
/// `ws:desert_only`（存在、启用，但附近没有沙漠）没有测：要先断言 100 圈（半径 600 个区块）里确实没有起点，暴力搜不动。
#[test]
fn locate_missing() {
    let data = PACKED.structure_data().expect("前提：地形读了结构数据");
    assert!(data.all_structure_ids().contains(&"minecraft:village_plains"), "前提：注册表里有官方的 minecraft:village_plains");
    assert!(!data.all_structure_ids().contains(&"ws:nope"), "前提：没有结构 ws:nope");
    assert!(data.structure_tag("ws:nope").is_none(), "前提：没有标签 #ws:nope");
    assert!(data.structure_tag("ws:houses").is_some(), "前提：有标签 #ws:houses");
    assert!(PACKED.structure_sets().iter().all(|s| s.starts_with("ws:")), "前提：启用的结构集都是数据包的，实际 {:?}", PACKED.structure_sets());

    let mut g = Game::new();
    assert_eq!(g.fail("locate structure ws:nope"), ("commands.locate.structure.invalid".to_string(), vec!["ws:nope".to_string()]));
    assert_eq!(g.fail("locate structure #ws:nope"), ("commands.locate.structure.invalid".to_string(), vec!["#ws:nope".to_string()]));
    assert_eq!(
        g.fail("locate structure minecraft:village_plains"),
        ("commands.locate.structure.not_found".to_string(), vec!["minecraft:village_plains".to_string()])
    );
    // 没写命名空间的补 minecraft:
    assert_eq!(g.fail("locate structure village_plains"), ("commands.locate.structure.not_found".to_string(), vec!["minecraft:village_plains".to_string()]));
    // 同一局里存在的照样找得到（上面的失败不是因为这一局问不了结构）
    assert!(g.ok("locate structure ws:thin").1[0].starts_with("commands.locate.structure.success(ws:thin, ["));

    let mut none = Game::with(None);
    assert_eq!(none.fail_key("locate structure ws:thin"), "commands.locate.structure.invalid", "宿主没有地形时当作没有这个结构");
    assert_eq!(none.fail_key("locate structure #ws:houses"), "commands.locate.structure.invalid", "宿主没有地形时当作没有这个标签");
}

// ---------------- 放结构的命令 ----------------

/// 能力 vanilla-structures / 需求「放结构的命令」/ 场景「放一个结构」
///
/// `ws:twice`（不改地形，小屋加小间两片）和 `ws:plain`（一片 20×20 的平台，跨区块）。世界里的方块和生成器直接给的
/// （后写的盖先写的）逐格相同；各种方块的格数照 `说明.md`；小屋里的猫放了、不会自己消失，村民引擎没有、不放。
#[test]
fn place_structure() {
    let generator = PACKED.generator();

    // ---- ws:twice，位置写 ~ ~ ~ ----
    let pos = IVec3::new(1000, 100, -701);
    let expected = generator.place_structure("ws:twice", pos.to_array()).expect("前提：生成器拼得出 ws:twice");
    let ids: Vec<&str> = expected.mobs.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids.iter().filter(|i| **i == "minecraft:cat").count(), 1, "前提：结构带一只猫，实际 {ids:?}");
    assert_eq!(ids.iter().filter(|i| **i == "minecraft:villager").count(), 1, "前提：结构带一个村民，实际 {ids:?}");
    assert_eq!(ids.len(), 2, "前提：结构只带这两个生物，实际 {ids:?}");
    let cat = DVec3::from_array(expected.mobs.iter().find(|m| m.id == "minecraft:cat").unwrap().pos);

    let mut g = Game::new();
    g.stand(pos);
    assert_eq!(g.ok("place structure ws:twice ~ ~ ~"), (1, vec!["commands.place.structure.success(ws:twice, 1000, 100, -701)".to_string()]));
    assert_world_is(&g, &folded(&expected), "place structure ws:twice");
    // 小屋 + 小间（拼图方块换成了 final_state）：说明.md「模板」
    for (name, n) in [("cobblestone", 57), ("oak_planks", 49 + 32), ("oak_slab", 49), ("oak_log", 12), ("glass", 3 + 25), ("stone_bricks", 25), ("chest", 1)] {
        assert_eq!(g.count(name), n, "放下的 {name} 的格数");
    }
    assert_eq!(g.solid(), 171 + 82, "放下的不是空气的格数（小屋 171 + 小间 82）");
    // 起点在执行位置所在的区块：起始片从区块的角起，两片加起来不到 32 格宽
    let corner = IVec3::new(pos.x >> 4 << 4, 0, pos.z >> 4 << 4);
    for (p, id) in &g.world.written {
        assert!((p.x - corner.x).abs() <= 32 && (p.z - corner.z).abs() <= 32, "{p} 的 {} 离执行位置所在的区块太远", world::name_of(*id));
        let inside = (0..3).all(|i| (expected.min[i]..=expected.max[i]).contains(&p.to_array()[i]));
        assert!(inside, "{p} 在结构的范围 {:?}..{:?} 外面", expected.min, expected.max);
    }
    // 生物：猫放了、带 KEEP，位置是模板里的位置；村民引擎没有，不放
    let cats = g.cats();
    assert_eq!(cats.len(), 1, "该有一只猫：{cats:?}");
    assert!(cats[0].0.distance(cat) < 1e-6, "猫在 {}，该在 {cat}", cats[0].0);
    assert!(cats[0].1, "结构里的猫要带 flag::KEEP（不会自己消失）");
    assert_eq!(g.mob_count(), 1, "除了猫不该有别的生物（村民引擎没有）");

    // ---- ws:plain，位置写数字 ----
    let pos = IVec3::new(-300, 70, 520);
    let expected = generator.place_structure("ws:plain", pos.to_array()).expect("前提：生成器拼得出 ws:plain");
    let chunks = ((expected.min[0] >> 4, expected.min[2] >> 4), (expected.max[0] >> 4, expected.max[2] >> 4));
    assert_ne!(chunks.0, chunks.1, "前提：ws:plain 跨区块");
    let mut g = Game::new();
    assert_eq!(g.ok("place structure ws:plain -300 70 520"), (1, vec!["commands.place.structure.success(ws:plain, -300, 70, 520)".to_string()]));
    assert_world_is(&g, &folded(&expected), "place structure ws:plain");
    assert_eq!((g.count("stone_bricks"), g.count("oak_log"), g.solid()), (400, 8, 408), "平台的石砖、柱子的原木、一共几格");
    let touched: HashSet<Chunk> = g.world.written.keys().map(|p| chunk_of(*p)).collect();
    assert!(touched.len() > 1, "平台该写进不止一个区块：{touched:?}");
    assert_eq!(g.mob_count(), 0, "ws:plain 不带生物");
}

/// 能力 vanilla-coded-structures / 需求「放写死的结构」/ 场景「放一条沉船」
///
/// 两种结构照原版 `PlaceCommand` 放、不查群系，所以位置随便给；方块落在哪个高度由生成出来的地形定。
#[test]
fn place_shipwreck_and_buried_treasure() {
    let data = PACKED.structure_data().expect("前提：地形读了结构数据");
    for id in ["minecraft:shipwreck", "minecraft:buried_treasure"] {
        assert!(data.all_structure_ids().contains(&id), "前提：注册表里有官方的 {id}");
    }
    let pos = IVec3::new(2005, 90, -2995);
    // 写进世界、带战利品表的方块实体：(位置, 表)
    let loot = |g: &Game| -> Vec<(IVec3, String)> {
        let entities = &g.game.host.game.lv.entities;
        g.world.written.keys().filter_map(|p| Some((*p, entities.get(p)?.loot.as_ref()?.0.clone()))).collect()
    };
    let place = |g: &mut Game, id: &str| {
        let line = format!("place structure {id} {} {} {}", pos.x, pos.y, pos.z);
        assert_eq!(g.ok(&line), (1, vec![format!("commands.place.structure.success({id}, {}, {}, {})", pos.x, pos.y, pos.z)]), "{line}");
    };

    let mut g = Game::new();
    place(&mut g, "minecraft:shipwreck");
    let planks = g.world.written.values().filter(|&&id| world::name_of(id).to_string().contains("_planks")).count();
    assert!(planks > 0, "世界里该有船的木板");
    let boxes = loot(&g);
    assert!(!boxes.is_empty(), "该有带战利品表的箱子");
    for (p, table) in boxes {
        assert!(is(g.block(p), "chest"), "{p} 带战利品表的该是箱子，实际是 {}", world::name_of(g.block(p)));
        assert!(table.starts_with("minecraft:chests/shipwreck_"), "{p} 的战利品表 {table}");
    }

    let mut g = Game::new();
    place(&mut g, "minecraft:buried_treasure");
    let column = ((pos.x >> 4) * 16 + 9, (pos.z >> 4) * 16 + 9);
    let boxes = loot(&g);
    assert_eq!(boxes.len(), 1, "宝藏只有一个箱子：{boxes:?}");
    let (p, table) = &boxes[0];
    assert_eq!((p.x, p.z), column, "箱子在那个区块的 (9, 9) 那一列");
    assert!(is(g.block(*p), "chest"), "{p} 该是箱子");
    assert_eq!(table, "minecraft:chests/buried_treasure");
}

/// vanilla-coded-structures「放写死的结构」，D3/D4 的沉船战利品抽取次序。
#[test]
fn place_shipwreck_rolls_template_chest_before_marker() {
    const COMMAND_SEED: u64 = 12345;
    let mut g = Game::new();
    g.game.host.game.lv = Level::new(COMMAND_SEED);
    let mut expected = Level::new(COMMAND_SEED);
    // 结构导出 loot.txt 的 shipwreck@11,10 只有一个补给箱。先为模板箱子取种子，再由补给标记覆盖。
    let mut draw = || i64::from(expected.random()) << 32 | i64::from(expected.random());
    let _template_seed = draw();
    let marker_seed = draw();

    g.ok("place structure minecraft:shipwreck 176 90 160");

    let lv = &mut g.game.host.game.lv;
    let mut chests = g.world.written.keys().filter(|&&p| is(g.world.block(p), "chest"));
    let chest = chests.next().expect("沉船该有一个补给箱");
    assert!(chests.next().is_none(), "沉船只该有一个箱子");
    let (table, seed) = lv.entities.get(chest).and_then(|entity| entity.loot.as_ref()).expect("补给箱该有战利品数据");
    assert_eq!(table, "minecraft:chests/shipwreck_supply");
    assert_eq!(*seed, marker_seed, "补给箱用第二次抽取的种子");
    assert_eq!(lv.random(), expected.random(), "命令随机源随后应到第三次抽取");
}

#[test]
fn place_shipwreck_finishes_markers_before_next_chunk() {
    // 原版导出的 (-9,35) 船，第一列一个补给箱，下一列两个箱子。
    let mut g = Game::new();
    g.game.host.game.lv = Level::new(12345);
    let mut expected = Level::new(12345);
    let mut draw = || i64::from(expected.random()) << 32 | i64::from(expected.random());
    let rolls: [i64; 6] = std::array::from_fn(|_| draw());
    g.ok("place structure minecraft:shipwreck -144 90 560");
    let lv = &mut g.game.host.game.lv;
    let seed = |p| lv.entities.get(&p).and_then(|d| d.loot.as_ref()).expect("原版箱子").1;
    assert_eq!(seed(IVec3::new(-140, 53, 568)), rolls[1]);
    assert_eq!(seed(IVec3::new(-142, 50, 584)), rolls[4]);
    assert_eq!(seed(IVec3::new(-141, 53, 577)), rolls[5]);
    assert_eq!(lv.random(), expected.random());
}

/// 能力 vanilla-coded-structures / 需求「放写死的结构」/ 场景「搁浅沉船的命令随机数」
#[test]
fn place_beached_shipwreck_draws_before_loot_only_when_loaded() {
    const COMMAND: &str = "place structure minecraft:shipwreck_beached 80 90 2496";
    let mut g = Game::new();
    g.game.host.game.lv = Level::new(SEED as u64);
    g.world.unloaded.insert((5, 157));
    assert_eq!(g.fail_key(COMMAND), "argument.pos.unloaded", "船尾所在区块没加载时应拒绝放置");
    let mut expected = Level::new(SEED as u64);
    assert_eq!(g.game.host.game.lv.random(), expected.random(), "放置失败时不应抽取随机数");

    g.world.unloaded.clear();
    g.game.host.game.lv = Level::new(SEED as u64);
    // 搁浅下沉先抽一次，随后每个区块先抽模板箱子，再抽战利品标记。
    let mut expected = Level::new(SEED as u64);
    expected.random();
    let rolls: [i64; 6] = std::array::from_fn(|_| i64::from(expected.random()) << 32 | i64::from(expected.random()));
    assert_eq!(g.ok(COMMAND).0, 1, "两个区块都加载后应放下搁浅沉船");
    assert_eq!(g.count("chest"), 3, "搁浅沉船应有三个箱子");

    let lv = &mut g.game.host.game.lv;
    // 箱子的水平坐标来自原版导出的 loot.txt，高度由地形决定。
    for (x, z, table, roll) in [
        (84, 2504, "minecraft:chests/shipwreck_supply", 1),
        (85, 2514, "minecraft:chests/shipwreck_map", 4),
        (86, 2520, "minecraft:chests/shipwreck_treasure", 5),
    ] {
        let p = g.world.written.iter().find_map(|(p, &id)| ((p.x, p.z) == (x, z) && is(id, "chest")).then_some(p));
        let p = p.unwrap_or_else(|| panic!("坐标 ({x}, {z}) 应有箱子"));
        let (actual_table, seed) = lv.entities.get(p).and_then(|entity| entity.loot.as_ref()).expect("箱子应带战利品数据");
        assert_eq!(actual_table, table, "箱子 {p} 的战利品表应和原版导出一致");
        assert_eq!(*seed, rolls[roll], "箱子 {p} 应使用对应标记抽取的种子");
    }
    assert_eq!(lv.random(), expected.random(), "放置应先抽一次下沉随机数，再抽六个长整数");
}

/// 能力 vanilla-coded-structures / 需求「放写死的结构」/ 场景「模板越界写入未加载区块」
#[test]
fn place_shipwreck_rejects_unloaded_chest_outside_template_bounds() {
    // gzip 压缩的模板 NBT：size 为 [1, 1, 1]，唯一的方块是在 [0, 0, 16] 的带空 NBT 的箱子。
    let template: &[u8] = &[
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0a, 0x35, 0x8c, 0xbb, 0x0e, 0xc2, 0x30,
        0x10, 0x04, 0x07, 0x39, 0x3c, 0x6c, 0x0a, 0x28, 0xf8, 0x1a, 0xea, 0xd4, 0x94, 0xf4, 0x17, 0xeb,
        0x10, 0x16, 0x89, 0x1d, 0xc5, 0x57, 0xf1, 0xf5, 0xc8, 0x48, 0x5e, 0x69, 0x8b, 0xd1, 0xac, 0x36,
        0x80, 0xe3, 0x3c, 0x8a, 0xc9, 0x53, 0xb7, 0x9a, 0x4a, 0x86, 0x1b, 0x9e, 0xa1, 0xa6, 0xaf, 0x3a,
        0x9a, 0x84, 0x5d, 0xaf, 0xe7, 0xb8, 0xca, 0xac, 0x66, 0x1a, 0x1a, 0x9e, 0x18, 0x1e, 0xb2, 0x28,
        0x97, 0x25, 0x65, 0x8d, 0x9b, 0xbc, 0xec, 0x1e, 0xdf, 0x5a, 0x0d, 0xcf, 0x61, 0x9a, 0x4b, 0xfc,
        0xd4, 0xff, 0xcc, 0xe3, 0xd6, 0x52, 0xfb, 0x59, 0xcf, 0xd5, 0xb1, 0xaf, 0x26, 0xa6, 0x0d, 0x02,
        0x2e, 0x4f, 0x06, 0xfc, 0x00, 0x5b, 0xfd, 0x22, 0x81, 0x8f, 0x00, 0x00, 0x00,
    ];
    let pack = modtest::testgen::Pack::new().file("data/minecraft/structure/shipwreck/rightsideup_full_degraded.nbt", template);
    let packs = [PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../world/tests/data/structures-pack")), pack.write()];
    let r = Registry::builtin();
    let stem = PACKED.stem().clone();
    let ctx = GeneratorContext {
        seed: SEED,
        settings: &stem.settings,
        dimension: &stem.dimension,
        jar: Some(JAR.as_path()),
        bare: &[],
        generated: &Generated::default(),
        table: None,
        biome_tags: &r.biome_tags,
        packs: &packs.map(world::PackAt::Path),
    };
    let terrain = r.create(PACKED.preset(), stem.clone(), &ctx).expect("应建成带替换模板的地形");
    let pos = IVec3::new(80, 90, 2496);
    let placed = terrain.generator().place_structure("minecraft:shipwreck_beached", pos.to_array()).expect("前提：生成器应读到替换模板");
    let source = chunk_of(pos);
    let is_in_source = |p| chunk_of(IVec3::from_array(p)) == source;
    assert!(is_in_source(placed.min) && is_in_source(placed.max), "前提：声明的范围只覆盖起点区块");
    let chest = IVec3::from_array(placed.entities.first().expect("前提：替换模板应带箱子数据").pos);
    let neighbor = chunk_of(chest);
    assert_eq!(neighbor, (5, 157), "前提：实际箱子落在相邻区块");
    assert!(placed.blocks.iter().any(|&(p, id)| p == chest.to_array() && is(id, "chest")), "前提：生成器应写入越界的箱子");

    let mut g = Game::with(Some(Arc::new(terrain)));
    g.game.host.game.lv = Level::new(SEED as u64);
    let chest_id = block("chest");
    g.world.written.insert(chest, chest_id);
    let mut items = vec![None; sim::level::slot_count(chest_id)];
    items[0] = Some(Stack::new(STONE, 7));
    g.game.host.game.lv.entities.insert(chest, sim::level::BlockEntity { items: items.clone(), ..Default::default() });
    g.world.unloaded.insert(neighbor);

    let outcome = g.run("place structure minecraft:shipwreck_beached 80 90 2496");
    let entity = g.game.host.game.lv.entities.get(&chest).expect("原有箱子的方块实体应保留");
    assert_eq!(entity.items, items, "拒绝放置前不应清空或替换未加载箱子的物品栏");
    assert_eq!(outcome.error.as_ref().and_then(|e| e.key()), Some("argument.pos.unloaded"), "实际写入的区块没加载时应拒绝放置");
    assert!(outcome.results.iter().all(|r| !r.0), "拒绝放置时不应报告成功");
    assert_eq!(g.world.written, HashMap::from([(chest, chest_id)]), "拒绝放置时不应改动方块");
    assert_eq!(g.game.host.game.lv.random(), Level::new(SEED as u64).random(), "实际写入的区块没加载时不应抽取随机数");
}

/// 能力 vanilla-structures / 需求「放结构的命令」/ 场景「从模板池拼」
///
/// 池 `ws:hut`、中心片里叫 `ws:hut_door` 的接口对到给的位置上（照原版落在低一格的地方，那一格是接口的 `final_state` 圆石），往外接出小间。
/// 深度 1 和 3 放下的一样：照原版 `JigsawPlacement`，中心片是第 0 层，只要深度 ≥ 1 它的接口就照自己的池接；小间的接口指向
/// `minecraft:empty`，再深也接不出东西。所以这个包测不出"深度大的放得更多"，这里断言的是两次相同、都是小屋加小间。
/// 深度 0、21 在解析参数时就失败（范围 1..20）。
#[test]
fn place_jigsaw() {
    let pos = IVec3::new(-300, 90, 200);
    let mut worlds = Vec::new();
    for depth in [1, 3, 20] {
        let mut g = Game::new();
        let line = format!("place jigsaw ws:hut ws:hut_door {depth} -300 90 200");
        assert_eq!(g.ok(&line), (1, vec!["commands.place.jigsaw.success(-300, 90, 200)".to_string()]), "{line}");
        // 接口的 x、z 就是给的位置；y 低一格：26.3 `JigsawPlacement.addPieces` 对好接口以后还要把中心片挪
        // `bottomY − (minY + groundLevelDelta)`，没有高度图时 `bottomY` 就是 `minY`、`groundLevelDelta` 是 1，所以整片往下一格
        let door = pos - IVec3::Y;
        assert!(is(g.block(door), "cobblestone"), "{line}：接口落在的那一格 {door} 该是圆石，实际是 {}", world::name_of(g.block(door)));
        assert!(is(g.block(door - IVec3::Y), "oak_planks"), "{line}：接口下面一格 {} 该是地板的木板", door - IVec3::Y);
        for (name, n) in [("cobblestone", 57), ("oak_planks", 49 + 32), ("oak_slab", 49), ("oak_log", 12), ("glass", 3 + 25), ("stone_bricks", 25), ("chest", 1)] {
            assert_eq!(g.count(name), n, "{line}：放下的 {name} 的格数");
        }
        assert!(g.world.written.len() >= 245, "{line}：放下的不少于起始模板的 245 格，实际 {}", g.world.written.len());
        assert_eq!(g.world.written.len(), 245 + 100, "{line}：小屋 245 格加小间 100 格（含空气）");
        // 接口在模板的 y=1，落在 89：地板在 88、屋顶（y=4）在 92
        let ys: BTreeSet<i32> = g.world.written.iter().filter(|(_, id)| is(**id, "oak_slab")).map(|(p, _)| p.y).collect();
        assert_eq!(ys, BTreeSet::from([92]), "{line}：屋顶的半砖该在 y=92");
        let cats = g.cats();
        assert_eq!((cats.len(), g.mob_count()), (1, 1), "{line}：该有一只猫、没有别的生物");
        assert!(cats[0].1, "{line}：猫要带 flag::KEEP");
        worlds.push(g.world.written);
    }
    assert!(worlds[0] == worlds[1] && worlds[1] == worlds[2], "深度 1、3、20 放下的该一样");

    // 没写位置：用执行位置
    let mut g = Game::new();
    g.stand(pos);
    assert_eq!(g.ok("place jigsaw ws:hut ws:hut_door 3"), (1, vec!["commands.place.jigsaw.success(-300, 90, 200)".to_string()]));
    assert!(g.world.written == worlds[0], "没写位置时放在执行位置，和写了位置的一样");

    // 深度的范围是 1..20：0 和 21 是语法错误
    let mut g = Game::new();
    assert_eq!(g.fail_key("place jigsaw ws:hut ws:hut_door 0 -300 90 200"), "argument.integer.low");
    assert_eq!(g.fail_key("place jigsaw ws:hut ws:hut_door 21 -300 90 200"), "argument.integer.big");
    assert_eq!(g.fail_key("place jigsaw ws:hut ws:hut_door 0"), "argument.integer.low");
    assert_eq!(g.fail_key("place jigsaw ws:hut ws:hut_door 21"), "argument.integer.big");
    // 池不存在；池存在但中心片里没有叫这个名字的接口
    let data = PACKED.structure_data().expect("前提：地形读了结构数据");
    assert!(data.pool("ws:nope").is_none() && data.pool("ws:hut").is_some(), "前提：没有池 ws:nope，有池 ws:hut");
    assert_eq!(g.fail("place jigsaw ws:nope ws:hut_door 3 -300 90 200"), ("commands.place.jigsaw.invalid".to_string(), vec!["ws:nope".to_string()]));
    assert_eq!(g.fail_key("place jigsaw ws:hut ws:nope 3 -300 90 200"), "commands.place.jigsaw.failed");
    // 小间的接口叫 ws:annex_door，不在池 ws:hut 的中心片里
    assert_eq!(g.fail_key("place jigsaw ws:hut ws:annex_door 3 -300 90 200"), "commands.place.jigsaw.failed");
    assert!(g.world.written.is_empty(), "失败的几条不动世界");
}

/// 能力 vanilla-structures / 需求「放结构的命令」/ 场景「放模板」
///
/// 先把要放的地方填满石头再放，逐格和 `说明.md` 里模板的形状比（空气也是模板存着的方块，要写）。
/// 拼图方块、`ws:odd` 里的下界岩、荧石、石英块引擎没有，不写，原地还是石头。
#[test]
fn place_template() {
    // ---- 不转：每一格都是模板的方块 ----
    let pos = IVec3::new(40, 80, -90);
    let mut g = Game::new();
    let all = place_hut(&mut g, pos, keep, "");
    assert_eq!(all.len(), 244, "整片写 245 格里除了拼图方块的 244 格");
    assert_eq!(g.block(pos + IVec3::new(6, 1, 3)), STONE, "拼图方块那一格原样不动");
    for t in [IVec3::new(3, 2, 0), IVec3::new(3, 2, 6), IVec3::new(0, 2, 3)] {
        assert!(is(g.block(pos + t), "glass"), "模板 {t} 该是玻璃");
    }
    assert!(is(g.block(pos + IVec3::new(6, 2, 3)), "cobblestone"), "模板 (6, 2, 3) 该是圆石（只有三面有玻璃）");
    assert_eq!(g.block(pos + IVec3::new(3, 2, 3)), AIR, "屋里的空气也要写（原来是石头）");
    let chest = g.block(pos + IVec3::new(1, 1, 1));
    assert!(is(chest, "chest"));
    assert_eq!(world::blocks::reg().get(chest, "facing"), Some("south"), "箱子朝南");
    // 模板里的实体：猫放了、带 KEEP，村民不放
    let cats = g.cats();
    assert_eq!((cats.len(), g.mob_count()), (1, 1), "该有一只猫、没有别的生物：{cats:?}");
    assert!(cats[0].0.distance(pos.as_dvec3() + DVec3::new(3.5, 1.0, 3.5)) < 1e-6, "猫在 {}", cats[0].0);
    assert!(cats[0].1, "模板里的猫要带 flag::KEEP");

    // ---- 顺时针转 90°：每一格等于模板转过以后的方块 ----
    let mut g = Game::new();
    let turned = place_hut(&mut g, pos, clockwise, " clockwise_90");
    assert_eq!(turned.len(), 244);
    // 只有三面有玻璃，转没转、转的方向对不对看得出来
    assert!(is(g.block(pos + IVec3::new(-3, 2, 0)), "glass"), "模板 (0, 2, 3) 转到 (−3, 2, 0)，该是玻璃");
    assert!(is(g.block(pos + IVec3::new(-3, 2, 6)), "cobblestone"), "模板 (6, 2, 3) 转到 (−3, 2, 6)，该是圆石");
    assert_eq!(g.block(pos + IVec3::new(-3, 1, 6)), STONE, "拼图方块转到 (−3, 1, 6)，原样不动");
    let chest = g.block(pos + IVec3::new(-1, 1, 1));
    assert!(is(chest, "chest"), "箱子转到 (−1, 1, 1)");
    assert_eq!(world::blocks::reg().get(chest, "facing"), Some("west"), "朝南的箱子顺时针转 90° 朝西");
    // 别的旋转写法：认识的照放，不认识的报错
    let mut g = Game::new();
    for r in ["none", "180", "counterclockwise_90"] {
        g.ok(&format!("place template ws:hut 40 80 -90 {r}"));
    }
    assert_eq!(g.fail_key("place template ws:hut 40 80 -90 sideways"), "argument.enum.invalid");

    // ---- 完整度 0.5、种子 7：去掉一部分，同一个种子两次相同 ----
    let mut g = Game::new();
    let half = place_hut(&mut g, pos, keep, " none none 0.5 7");
    let total = 245.0;
    assert!((half.len() as f64) >= 0.3 * total && (half.len() as f64) <= 0.7 * total, "完整度 0.5 放下 {} 格，该在 245 格的 30% 到 70% 之间", half.len());
    assert!(half.len() < all.len() && half.is_subset(&all), "比完整度 1 的少");
    let again = place_hut(&mut g, IVec3::new(-500, 30, 77), keep, " none none 0.5 7");
    assert_eq!(again, half, "同样的种子再放一次（换个地方），留下的格子相同");
    let other = place_hut(&mut g, IVec3::new(300, 30, 77), keep, " none none 0.5 8");
    assert_ne!(other, half, "换个种子，留下的格子不同");
    let full = place_hut(&mut g, IVec3::new(600, 30, 77), keep, " none none 1 7");
    assert_eq!(full, all, "完整度 1 全放");
    let none = place_hut(&mut g, IVec3::new(900, 30, 77), keep, " none none 0 7 strict");
    assert!(none.len() < half.len(), "完整度 0 比 0.5 放得少（实际 {} 格）", none.len());
    // 完整度的范围是 0..1
    assert_eq!(g.fail_key("place template ws:hut 40 80 -90 none none 1.5 7"), "argument.float.big");

    // ---- 没有的镜像（有的那两种在 commands_terrain.rs）----
    let mut g = Game::new();
    assert_eq!(g.fail_key("place template ws:hut 40 80 -90 none upside_down"), "argument.enum.invalid");
    assert!(g.world.written.is_empty() && g.mob_count() == 0, "报错的几条不动世界");

    // ---- 引擎没有的方块不放，原地保持原样 ----
    for name in ["netherrack", "glowstone", "quartz_block"] {
        assert!(world::blocks::reg().default_of(name).is_none(), "前提：引擎没有 {name}");
    }
    let skipped = |what: &str| PACKED.structure_skipped().iter().filter(|(n, _)| n.ends_with(what)).map(|(_, n)| *n).sum::<u64>();
    let before = ["netherrack", "glowstone", "quartz_block"].map(skipped);
    let mut g = Game::new();
    let (min, max) = (pos - IVec3::ONE, pos + IVec3::new(5, 3, 5));
    g.fill_stone(min, max);
    assert_eq!(g.ok("place template ws:odd 40 80 -90"), (1, vec!["commands.place.template.success(ws:odd, 40, 80, -90)".to_string()]));
    let mut written = 0;
    for p in cells(min, max) {
        let t = p - pos;
        let got = g.block(p);
        let inside = (0..5).contains(&t.x) && (0..3).contains(&t.y) && (0..5).contains(&t.z);
        let want = match (t.y, t.x, t.z) {
            (0, ..) if inside => "cobblestone",
            (2, 2, 2) => "oak_planks",
            // y=1 的九格是引擎没有的方块，别的格子模板里没存：都还是原来的石头
            _ => "stone",
        };
        assert!(is(got, want), "ws:odd 模板 {t}（世界里 {p}）该是 {want}，实际是 {}", world::name_of(got));
        written += (got != STONE) as usize;
    }
    assert_eq!(written, 26, "ws:odd 整片写 26 格（另外 9 格是引擎没有的方块）");
    assert_eq!(g.mob_count(), 0);
    // 没放的记了数（别的测试也可能同时在放，所以只看至少多了这么多）
    let after = ["netherrack", "glowstone", "quartz_block"].map(skipped);
    for (i, n) in [4, 2, 3].into_iter().enumerate() {
        assert!(after[i] >= before[i] + n, "没放的方块计数：第 {i} 种放之前 {}，放之后 {}，至少该多 {n}", before[i], after[i]);
    }
}

/// 能力 vanilla-structures / 需求「放结构的命令」/ 场景「没加载和不存在」
///
/// 盖到的区块里有一个没加载：`argument.pos.unloaded`，世界一格不改（[`Game::fail`] 每次都查）。
/// 不存在的结构、模板：`commands.place.structure.invalid`、`commands.place.template.invalid`。
#[test]
fn place_unloaded_and_missing() {
    let generator = PACKED.generator();

    // ---- 结构：包围盒盖到的区块里，执行位置以外的一个没加载 ----
    let pos = IVec3::new(-300, 70, 520);
    let expected = generator.place_structure("ws:plain", pos.to_array()).expect("前提：生成器拼得出 ws:plain");
    let covered: Vec<Chunk> = (expected.min[2] >> 4..=expected.max[2] >> 4).flat_map(|cz| (expected.min[0] >> 4..=expected.max[0] >> 4).map(move |cx| (cx, cz))).collect();
    let other = *covered.iter().find(|c| **c != chunk_of(pos)).expect("前提：ws:plain 除了执行位置所在的区块还盖到别的区块");
    let mut g = Game::new();
    g.world.unloaded.insert(other);
    assert_eq!(g.fail_key("place structure ws:plain -300 70 520"), "argument.pos.unloaded", "区块 {other:?} 没加载");
    assert!(g.world.written.is_empty() && g.mob_count() == 0, "没加载时一格都不能放");
    // 换成盖不到的区块没加载：照放
    g.world.unloaded.clear();
    let outside = (expected.max[0] + 64 >> 4, expected.max[2] + 64 >> 4);
    assert!(!covered.contains(&outside));
    g.world.unloaded.insert(outside);
    assert_eq!(g.ok("place structure ws:plain -300 70 520").0, 1, "没加载的区块 {outside:?} 结构盖不到，照放");
    assert_eq!(g.count("stone_bricks"), 400);

    // ---- 模板：查的是位置到位置加上尺寸这一片 ----
    // ws:wide 是 20×3×20，从 (10, 80, 10) 到 (30, 83, 30)，盖到区块 (0..=1, 0..=1)
    let size = generator.template_size("ws:wide").expect("前提：有模板 ws:wide");
    assert_eq!(size, [20, 3, 20], "前提：ws:wide 的尺寸");
    for c in [(1, 1), (1, 0), (0, 1), (0, 0)] {
        let mut g = Game::new();
        g.world.unloaded.insert(c);
        assert_eq!(g.fail_key("place template ws:wide 10 80 10"), "argument.pos.unloaded", "区块 {c:?} 没加载");
        assert!(g.world.written.is_empty(), "没加载时一格都不能放");
    }
    let mut g = Game::new();
    g.world.unloaded.extend([(2, 0), (0, 2), (2, 2), (-1, 0), (0, -1)]);
    assert_eq!(g.ok("place template ws:wide 10 80 10").0, 1, "没加载的区块模板盖不到，照放");
    assert_eq!((g.count("stone_bricks"), g.count("oak_log"), g.world.written.len()), (400, 8, 408));
    assert!(is(g.block(IVec3::new(10, 80, 10)), "stone_bricks") && is(g.block(IVec3::new(29, 80, 29)), "stone_bricks"), "平台从 (10, 80, 10) 到 (29, 80, 29)");

    // ---- 拼图：只查位置所在的区块（原版 `placeJigsaw` 就是这样） ----
    let mut g = Game::new();
    g.world.unloaded.insert(chunk_of(IVec3::new(-300, 90, 200)));
    assert_eq!(g.fail_key("place jigsaw ws:hut ws:hut_door 3 -300 90 200"), "argument.pos.unloaded");
    assert!(g.world.written.is_empty() && g.mob_count() == 0, "没加载时一格都不能放");

    // ---- 不存在 ----
    let data = PACKED.structure_data().expect("前提：地形读了结构数据");
    assert!(!data.all_structure_ids().contains(&"ws:nope") && generator.template_size("ws:nope").is_none(), "前提：没有结构、模板 ws:nope");
    let mut g = Game::new();
    assert_eq!(g.fail("place structure ws:nope -300 70 520"), ("commands.place.structure.invalid".to_string(), vec!["ws:nope".to_string()]));
    assert_eq!(g.fail("place structure ws:nope"), ("commands.place.structure.invalid".to_string(), vec!["ws:nope".to_string()]));
    assert_eq!(g.fail("place template ws:nope 10 80 10"), ("commands.place.template.invalid".to_string(), vec!["ws:nope".to_string()]));
    assert_eq!(g.fail("place template ws:nope"), ("commands.place.template.invalid".to_string(), vec!["ws:nope".to_string()]));
    // 模板的名字不是结构的名字：ws:hut 是模板和池，不是结构
    assert!(!data.all_structure_ids().contains(&"ws:hut"), "前提：没有叫 ws:hut 的结构");
    assert_eq!(g.fail_key("place structure ws:hut -300 70 520"), "commands.place.structure.invalid");
    // 宿主没有地形：都当作不存在
    let mut none = Game::with(None);
    assert_eq!(none.fail_key("place structure ws:plain -300 70 520"), "commands.place.structure.invalid");
    assert_eq!(none.fail_key("place template ws:wide 10 80 10"), "commands.place.template.invalid");
    assert_eq!(none.fail_key("place jigsaw ws:hut ws:hut_door 3 -300 90 200"), "commands.place.jigsaw.invalid");
}
