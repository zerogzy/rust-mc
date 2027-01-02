//! 场景测试：原版世界的出生点（openspec 变更 vanilla-spawn，`specs/vanilla-terrain/spec.md`）。
//!
//! - `jar_` 开头的要本机的官方 26.3 jar，没有就失败；对照数据 `data/vanilla_spawn.txt` 由 `tools/地物导出` 从原版导出。
//! - 其余的用按坐标算的假世界，不读本机文件。
//!
//! 存档和指南针的场景在 `crates/client/src/scenario_vanilla_spawn.rs`。

use game::access::EditWorld;
use game::spawn::{RADIUS, Search, world_spawn};
use game::Game;
use glam::{DVec3, IVec3};
use real_earth::stub::{self, Stub};
use sim::Blocks;
use sim::collide::{Aabb, no_collision, solid_boxes};
use sim::player::GameMode;
use std::sync::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use world::blocks::flag;
use world::generated::Generated;
use world::generator::{GeneratorContext, Registry};
use world::terrain_gen::{Terrain, water};
use world::{AIR, BlockId, GRASS, LevelHeight, STONE, id_of, name_of, reg};

// ---------------- 和原版对照 ----------------

/// 世界出生点允许和原版不一样的：种子、引擎算的位置、原因。
/// 不放地物时这些种子也和原版一样（`jar_不放地物时和原版一样`），差别只来自地物：原版一个区块接一个区块地装饰，
/// 先长的树挡着后长的；引擎里每个区块各自装饰、再叠起来（terrain-features design.md D1），区块边角上的树冠会不一样。
/// feature-borders 把被前面邻居的树冠盖住的树去掉以后，种子 8、123 和原版一样了，从这里拿掉了。
const EXCEPTIONS: &[(i64, [i32; 3], &str)] = &[
    (1, [160, 70, 160], "原版站在树冠上，高 8 格"),
    (2, [-32, 69, 0], "引擎站在树冠上，高 3 格"),
    (5, [0, 68, 0], "引擎站在树冠上，高 3 格"),
    (13, [0, 80, 0], "树冠高 4 格"),
    (14, [368, 70, 400], "引擎站在树冠上，高 4 格"),
    (2024, [0, 73, 0], "树冠低 2 格"),
    (1000000, [-240, 71, -640], "原版站在树冠上，高 4 格"),
    (3000000000, [0, 94, 0], "树冠高 1 格"),
    (315, [16, 63, 16], "原版的出生区块里有一棵树的树冠能站，引擎里没有，到了隔壁区块"),
];

/// 本机的 26.3 客户端 jar，位置照 `assets::find_jar`（game 没有依赖 assets），只认 26.3。
fn jar() -> PathBuf {
    let dirs = [("USERPROFILE", "horizon-tools/minecraft-26.3/versions/26.3/26.3.jar"), ("APPDATA", ".minecraft/versions/26.3/26.3.jar")];
    let list: Vec<PathBuf> = dirs.iter().filter_map(|(var, file)| Some(PathBuf::from(std::env::var_os(var)?).join(file))).collect();
    list.iter().find(|p| p.is_file()).cloned().unwrap_or_else(|| panic!("找不到官方 26.3 客户端 jar，这组测试必须有它，找过 {list:?}"))
}

/// 游戏按预设 `preset` 建的地形。
fn terrain(preset: &str, seed: i64, jar: Option<&Path>) -> Terrain {
    terrain_with(preset, seed, jar, true)
}

/// 同上，`features` = 原版世界放不放地物。
fn terrain_with(preset: &str, seed: i64, jar: Option<&Path>, features: bool) -> Terrain {
    terrain_from(preset, seed, jar, features, &[])
}

/// 同上，`packs` = 另外读结构的数据包。
fn terrain_from(preset: &str, seed: i64, jar: Option<&Path>, features: bool, packs: &[PathBuf]) -> Terrain {
    let r = Registry::builtin();
    let mut p = r.preset(preset).unwrap_or_else(|| panic!("没有预设 {preset}")).clone();
    if !features {
        p.overworld.settings["features"] = false.into();
    }
    let generated = Generated::default();
    let ctx = GeneratorContext {
        seed,
        settings: &p.overworld.settings,
        dimension: &p.overworld.dimension,
        jar,
        bare: &[],
        generated: &generated,
        table: None,
        biome_tags: &r.biome_tags,
        packs: &packs.iter().cloned().map(world::PackAt::Path).collect::<Vec<_>>(),
    };
    r.create(p.id, p.overworld.clone(), &ctx).unwrap_or_else(|e| panic!("按 {preset} 建不了地形：{e}"))
}

/// 一个种子：原版的结果和引擎的结果。
struct Case {
    seed: i64,
    vanilla_origin: (i32, i32),
    vanilla_spawn: IVec3,
    /// 原版试了几个区块，121 = 全试了。
    tried: i64,
    origin: Option<(i32, i32)>,
    spawn: Option<IVec3>,
    /// 不放地物时：原版的、引擎的；原版试了几个区块。
    bare: [IVec3; 2],
    bare_tried: i64,
    /// 引擎的出生点下面一格、那一格、上面一格。
    blocks: [BlockId; 3],
}

impl Case {
    fn new(line: &str, jar: &Path) -> Self {
        let n: Vec<i64> = line.split_whitespace().map(|v| v.parse().unwrap_or_else(|e| panic!("对照数据 {line:?}：{e}"))).collect();
        let &[seed, ox, oz, x, y, z, tried, bx, by, bz, bare_tried] = &n[..] else { panic!("对照数据 {line:?} 不是 11 个数") };
        let bare = world_spawn(&terrain_with("minecraft:normal", seed, Some(jar), false)).expect("原版世界有世界出生点");
        let t = terrain("minecraft:normal", seed, Some(jar));
        let spawn = world_spawn(&t);
        let blocks = spawn.map_or([AIR; 3], |p| {
            let c = t.column(p.x >> 4, p.z >> 4, 0).expect("原版地形不用等数据");
            [-1, 0, 1].map(|d| c.get((p.x & 15) as usize, p.y + d, (p.z & 15) as usize))
        });
        let vanilla_spawn = IVec3::new(x as i32, y as i32, z as i32);
        Self { seed, vanilla_origin: (ox as i32, oz as i32), vanilla_spawn, tried, origin: t.origin(), spawn, bare: [IVec3::new(bx as i32, by as i32, bz as i32), bare], bare_tried, blocks }
    }
}

/// 全部种子只算一遍，三个对照测试共用。
static CASES: LazyLock<Vec<Case>> = LazyLock::new(|| {
    let jar = jar();
    let lines: Vec<&str> = include_str!("../data/vanilla_spawn.txt").lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).collect();
    assert!(lines.len() >= 30, "对照数据至少要 30 个种子，只有 {}", lines.len());
    std::thread::scope(|s| {
        let work = |part: &[&str]| part.iter().map(|l| Case::new(l, &jar)).collect::<Vec<_>>();
        let threads: Vec<_> = lines.chunks(lines.len().div_ceil(8)).map(|part| s.spawn(move || work(part))).collect();
        threads.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
});

fn no_errors(errors: Vec<String>) {
    assert!(errors.is_empty(), "{} 个种子不对：\n{}", errors.len(), errors.join("\n"));
}

// vanilla-terrain / 原版世界的世界出生点 / 出生区块和原版一样
#[test]
fn jar_出生区块和原版一样() {
    let wrong = CASES.iter().filter(|c| c.origin != Some(c.vanilla_origin));
    no_errors(wrong.map(|c| format!("种子 {}：原版 {:?}，引擎 {:?}", c.seed, c.vanilla_origin, c.origin)).collect());
}

// vanilla-terrain / 原版世界的世界出生点 / 世界出生点和原版对得上：不放地物时没有例外，有例外的只会差在地物上
#[test]
fn jar_不放地物时和原版一样() {
    let turned = CASES.iter().filter(|c| c.bare_tried > 1).count();
    assert!(turned >= 5, "前提：至少 5 个种子要转圈，只有 {turned} 个");
    let wrong = CASES.iter().filter(|c| c.bare[0] != c.bare[1]);
    no_errors(wrong.map(|c| format!("种子 {}：原版 {}，引擎 {}", c.seed, c.bare[0], c.bare[1])).collect());
}

// vanilla-terrain / 原版世界的世界出生点 / 世界出生点和原版对得上
#[test]
fn jar_世界出生点和原版对得上() {
    for (seed, at, _) in EXCEPTIONS {
        let c = CASES.iter().find(|c| c.seed == *seed).unwrap_or_else(|| panic!("例外里的种子 {seed} 不在对照数据里"));
        assert_ne!(c.vanilla_spawn, IVec3::from(*at), "种子 {seed} 和原版一样，不该列在例外里");
    }
    let want = |c: &Case| EXCEPTIONS.iter().find(|e| e.0 == c.seed).map_or(c.vanilla_spawn, |e| IVec3::from(e.1));
    let wrong = CASES.iter().filter(|c| c.spawn != Some(want(c)));
    no_errors(wrong.map(|c| format!("种子 {}：原版 {}，应该是 {}，引擎 {:?}", c.seed, c.vanilla_spawn, want(c), c.spawn)).collect());
}

// vanilla-terrain / 原版世界的世界出生点 / 不在水里
#[test]
fn jar_世界出生点不在水里() {
    // 121 个区块全试了的，周围可能没有陆地，不在这个场景里
    let land: Vec<&Case> = CASES.iter().filter(|c| c.tried < 121).collect();
    assert!(land.len() >= 20, "前提：多数种子周围有陆地，只有 {} 个", land.len());
    let full = |id| reg().collision(id).iter().any(|b| b[4] == 1.0 && b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[5] >= 1.0);
    let good = |c: &Case| c.spawn.is_some() && full(c.blocks[0]) && c.blocks[1..].iter().all(|&id| reg().state(id).fluid == 0);
    let wrong = land.into_iter().filter(|c| !good(c));
    no_errors(wrong.map(|c| format!("种子 {}：{:?}，从下往上是 {:?}", c.seed, c.spawn, c.blocks.map(name_of))).collect());
}

// ---------------- 假世界 ----------------

/// 每一格按坐标算的世界，高度同原版主世界；`loaded` 说哪些列加载了。
struct Fake<F> {
    at: F,
    loaded: Mutex<fn(i32, i32) -> bool>,
}

fn fake<F: Fn(i32, i32, i32) -> BlockId + Sync>(at: F) -> Fake<F> {
    Fake { at, loaded: Mutex::new(|_, _| true) }
}

impl<F: Fn(i32, i32, i32) -> BlockId + Sync> Blocks for Fake<F> {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        if self.height().contains(y) && self.column_loaded(x, z) { (self.at)(x, y, z) } else { AIR }
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        (*self.loaded.lock().unwrap())(x, z)
    }
    fn height(&self) -> LevelHeight {
        LevelHeight::new(-64, 384).unwrap()
    }
}

/// 假世界的世界出生点，远离原点。
const SPAWN: IVec3 = IVec3::new(300, 64, -200);
/// 候选那个方形的边长。
const SIDE: i32 = 2 * RADIUS + 1;

/// 平地：最高一格是 y = 63 的石头。
fn flat(_: i32, y: i32, _: i32) -> BlockId {
    if y < 64 { STONE } else { AIR }
}

/// 在世界出生点周围 10 格的方形里。
fn near(x: i32, z: i32) -> bool {
    (x - SPAWN.x).abs() <= 10 && (z - SPAWN.z).abs() <= 10
}

/// 第 `k` 个候选站在 y = 64 的地面上的位置（`PlayerSpawnFinder.scheduleNext`：先 x 后 z）。
fn candidate(k: i32) -> DVec3 {
    let k = k % (SIDE * SIDE);
    DVec3::new((SPAWN.x - RADIUS + k % SIDE) as f64 + 0.5, 64.0, (SPAWN.z - RADIUS + k / SIDE) as f64 + 0.5)
}

/// 不同的随机起点。
fn starts() -> impl Iterator<Item = i32> {
    (0..SIDE * SIDE).step_by(13).chain([-1, i32::MIN, i32::MAX])
}

fn wet(w: &impl Blocks, p: IVec3) -> bool {
    reg().state(w.block(p.x, p.y, p.z)).fluid != 0
}

/// 离世界出生点水平不超过 11 格，身体不在方块里也不在液体里。
fn assert_free(w: &impl Blocks, at: DVec3) {
    let d = at - SPAWN.as_dvec3();
    assert!(d.x.abs() <= 11.0 && d.z.abs() <= 11.0, "{at} 离世界出生点太远");
    assert!(no_collision(w, &Aabb::at_feet(at, 0.6, 1.8), Default::default()), "{at}：身体卡在方块里");
    let feet = at.floor().as_ivec3();
    assert!(!wet(w, feet) && !wet(w, feet + IVec3::Y), "{at}：身体在液体里");
}

/// 同上，脚下还得是能站的方块。
fn assert_standing(w: &impl Blocks, at: DVec3) {
    assert_free(w, at);
    let below = at.floor().as_ivec3() - IVec3::Y;
    let id = w.block(below.x, below.y, below.z);
    assert!(at.y.fract() == 0.0 && solid_boxes(id).iter().any(|b| b[4] == 1.0), "{at}：脚下是 {}，站不住", name_of(id));
}

/// 有世界出生点的游戏；`n` 不同，随机数就不同。
fn game(n: i32) -> Game {
    let mut g = Game::new(DVec3::new(0.5, 150.0, 0.5), GameMode::Survival);
    g.world_spawn = Some(SPAWN);
    for _ in 0..n {
        g.lv.int(2);
    }
    g
}

/// 在很远的地方死掉，点重生。
fn die_far_away(g: &mut Game) {
    g.player.pos = DVec3::new(5000.0, 70.0, 5000.0);
    (g.player.vitals.health, g.player.vitals.dead) = (0.0, Some("death.attack.generic".into()));
    g.spawned = true;
    g.respawn();
}

fn land(g: &mut Game, w: &impl Blocks) -> DVec3 {
    assert!(g.ready(w) && g.spawned, "都加载好了，应该已经落地");
    g.player.pos
}

// ---------------- 玩家落在哪 ----------------

// vanilla-terrain / 原版世界的世界出生点 / 超平坦
#[test]
fn 超平坦的世界出生点() {
    let t = terrain("minecraft:flat", 12345, None);
    assert_eq!((t.origin(), world_spawn(&t)), (Some((0, 0)), Some(IVec3::new(0, -60, 0))));
}

// vanilla-terrain / 原版世界的世界出生点 / 没有出生区块的世界
#[test]
fn 别的预设没有世界出生点() {
    // 真实地球用不下载数据的平地，走的是同一个生成器
    let earth = stub::terrain(Stub::flat(63, GRASS, "Cfa"), None, &Generated::default());
    for t in [terrain("rmc:thick_flat", 12345, None), earth] {
        assert_eq!((t.origin(), world_spawn(&t)), (None, None), "{}", t.preset());
    }

    let w = fake(flat);
    let mut g = game(0);
    g.world_spawn = None;
    g.go_to_spawn();
    assert_eq!(land(&mut g, &w), DVec3::new(0.5, 64.0, 0.5), "第一次进");
    die_far_away(&mut g);
    assert_eq!(land(&mut g, &w), DVec3::new(0.5, 64.0, 0.5), "重生");
}

// vanilla-terrain / 玩家在世界出生点附近落地 / 第一次进世界
#[test]
fn 第一次进世界() {
    let (water, fence, plant) = (water(), id_of("minecraft:oak_fence").unwrap(), id_of("minecraft:short_grass").unwrap());
    // 高低不平，有水洼、栅栏和草
    let w = fake(|x, y, z| {
        let top = 63 + (x.div_euclid(3) + z.div_euclid(4)).rem_euclid(3);
        let pond = (x + z).rem_euclid(5) < 2;
        match y - top {
            ..0 => STONE,
            0 if pond => water,
            0 => GRASS,
            1 if pond => AIR,
            1 if x.rem_euclid(3) == 0 => fence,
            1 => plant,
            _ => AIR,
        }
    });
    let mut spots = HashSet::new();
    for n in 0..20 {
        let mut g = game(n);
        g.go_to_spawn();
        let at = land(&mut g, &w);
        assert_standing(&w, at);
        spots.insert(at.floor().as_ivec3());
    }
    assert!(spots.len() > 1, "起点是随机的，不该每次都落在 {spots:?}");
    for k in starts() {
        assert_standing(&w, Search::new(SPAWN, k).run(&w).unwrap());
    }
}

// vanilla-terrain / 玩家在世界出生点附近落地 / 没有床重生
#[test]
fn 没有床重生() {
    let w = fake(flat);
    for n in 0..10 {
        let mut g = game(n);
        die_far_away(&mut g);
        let at = land(&mut g, &w);
        assert_standing(&w, at);
        assert!(g.player.alive() && !g.respawning);
    }
}

// vanilla-terrain / 玩家在世界出生点附近落地 / 没有床重生（需求正文：床没了）
#[test]
fn 床没了重生() {
    let w = fake(flat);
    let mut g = game(0);
    g.spawn = Some((IVec3::new(5000, 64, 5000), 0.0));
    die_far_away(&mut g);
    let at = land(&mut g, &w);
    assert_standing(&w, at);
    assert!(g.spawn.is_none(), "没了的床不该还是重生点");
    assert_eq!(g.cmd.chat, [sim::text::Text::key("block.minecraft.spawn.not_valid")], "聊天栏里应提示床没了");
    assert!(g.out.is_empty(), "不在快捷栏上方");
}

// vanilla-terrain / 玩家在世界出生点附近落地 / 出生点盖了房子
#[test]
fn 出生点盖了房子() {
    let planks = id_of("minecraft:oak_planks").unwrap();
    let w = fake(|x, y, z| if near(x, z) && (64..66).contains(&y) { planks } else { flat(x, y, z) });
    let mut g = game(0);
    die_far_away(&mut g);
    let first = land(&mut g, &w);
    for at in starts().map(|k| Search::new(SPAWN, k).run(&w).unwrap()).chain([first]) {
        assert_standing(&w, at);
        assert_eq!(at.y, 66.0, "应站在堆的方块上面：{at}");
    }
}

// vanilla-terrain / 玩家在世界出生点附近落地 / 四周都是水
#[test]
fn 四周都是水() {
    let water = water();
    // 最高一格水是 y = 62；10 格以外是陆地，不该跑到那里去
    let w = fake(|x, y, z| match y {
        55..=62 if near(x, z) => water,
        63 if near(x, z) => AIR,
        _ => flat(x, y, z),
    });
    // 世界出生点在水面上（一个区块也没找到时是 y = 64），或者在水里
    for center in [SPAWN, SPAWN.with_y(58)] {
        let mut g = game(0);
        g.world_spawn = Some(center);
        die_far_away(&mut g);
        let first = land(&mut g, &w);
        for at in starts().map(|k| Search::new(center, k).run(&w).unwrap()).chain([first]) {
            assert_free(&w, at);
            assert_eq!(at, DVec3::new(300.5, 63.0, -199.5), "应在世界出生点那一列的水面上");
        }
    }
}

// vanilla-terrain / 玩家在世界出生点附近落地（需求正文：从随机一个候选开始、每个候选恰好试一次）
#[test]
fn 候选的次序() {
    assert_eq!(RADIUS, 10);
    let water = water();
    for k in 0..SIDE * SIDE {
        assert_eq!(Search::new(SPAWN, k).run(&fake(flat)), Some(candidate(k)), "从第 {k} 个候选开始");
        // 这一个站不住，下一个错开 17 个
        let first = candidate(k).floor().as_ivec3();
        let w = fake(|x, y, z| if (x, y, z) == (first.x, 63, first.z) { water } else { flat(x, y, z) });
        assert_eq!(Search::new(SPAWN, k).run(&w), Some(candidate(k + 17)), "第 {k} 个候选站不住");
    }
    // 只有一个候选是干的，从哪开始都找得到它
    let dry = candidate(123);
    let (x0, z0) = (dry.x.floor() as i32, dry.z.floor() as i32);
    let w = fake(|x, y, z| if y == 63 && (x, z) != (x0, z0) { water } else { flat(x, y, z) });
    for k in starts() {
        assert_eq!(Search::new(SPAWN, k).run(&w), Some(dry), "从第 {k} 个候选开始");
    }
}

// vanilla-terrain / 玩家在世界出生点附近落地 / 第一次进世界（design.md D2：候选的那一列加载好了再判断）
#[test]
fn 没加载就等() {
    // x >= 300 是水，先只加载这一半
    let water = water();
    let w = fake(|x, y, z| if y == 63 && x >= SPAWN.x { water } else { flat(x, y, z) });
    *w.loaded.lock().unwrap() = |x, _| x >= SPAWN.x;
    // 第 10 个候选 x = 300，在水里；下一个是第 27 个，x = 296，没加载
    let mut s = Search::new(SPAWN, 10);
    for _ in 0..3 {
        assert_eq!(s.run(&w), None, "要看的列没加载，应该等");
    }
    *w.loaded.lock().unwrap() = |_, _| true;
    assert_eq!(s.run(&w), Some(candidate(27)), "加载以后接着找");

    let w = fake(flat);
    *w.loaded.lock().unwrap() = |_, _| false;
    let mut g = game(0);
    die_far_away(&mut g);
    for _ in 0..3 {
        assert!(!g.ready(&w) && !g.spawned, "没加载，不该落地");
        // 列按玩家的位置加载，等的时候人得在世界出生点
        let d = g.player.pos - SPAWN.as_dvec3();
        assert!(d.x.abs() <= 11.0 && d.z.abs() <= 11.0, "等的时候在 {}", g.player.pos);
    }
    *w.loaded.lock().unwrap() = |_, _| true;
    let at = land(&mut g, &w);
    assert_standing(&w, at);
}

// vanilla-terrain / 玩家在世界出生点附近落地 / 头顶是树叶（装着叶间穿行时落在树下，见 mods/passablefoliage 的场景测试）
#[test]
fn 头顶是树叶就站在树冠上() {
    let leaves = id_of("minecraft:oak_leaves").unwrap();
    assert!(!reg().state(leaves).flag(flag::PASSABLE), "前提：没装叶间穿行");
    let w = fake(|x, y, z| if (68..=70).contains(&y) { leaves } else { flat(x, y, z) });
    for k in starts() {
        let at = Search::new(SPAWN, k).run(&w).unwrap();
        assert_standing(&w, at);
        assert_eq!(at.y, 71.0, "应站在树冠上：{at}");
    }
}

/// 空的世界，带着地形；写进去的方块记下来。
struct Placed(Terrain, HashMap<[i32; 3], BlockId>);

impl Blocks for Placed {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.1.get(&[x, y, z]).copied().unwrap_or(AIR)
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Placed {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.1.extend(list.iter().copied());
        !list.is_empty()
    }
    fn terrain(&self) -> Option<&Terrain> {
        Some(&self.0)
    }
}

// vanilla-structures / 放结构的命令：从 `Game::command` 执行时，命令引擎要拿得到这个世界的地形
// （拿不到时命令只会说没有这个模板；合 terrain-structures 时要手工搬这一处）。
#[test]
fn jar_放结构的命令拿得到地形() {
    let pack = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../world/tests/data/structures-pack"));
    assert!(pack.join("pack.mcmeta").is_file(), "前提：测试数据包在 {pack:?}");
    let mut w = Placed(terrain_from("minecraft:normal", 12345, Some(&jar()), false, &[pack]), HashMap::new());
    let mut g = Game::new(DVec3::new(0.5, 80.0, 0.5), GameMode::Creative);
    let lines = g.command("/place template ws:hut 8 80 8", &mut w, &|key: &str, _: &[String]| key.to_string());
    assert_eq!(lines.len(), 1, "应只有一行结果：{lines:?}");
    assert_eq!(lines[0].0, "commands.place.template.success");
    assert_eq!(name_of(w.block(8, 80, 8)), "minecraft:oak_planks", "地板的一角");
    assert_eq!(name_of(w.block(11, 82, 8)), "minecraft:glass", "模板 (3, 2, 0) 是玻璃");
}
