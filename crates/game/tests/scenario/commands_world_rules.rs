//! 场景测试：`/clone`、`/forceload`、`/spreadplayers`、`/worldborder`（openspec 变更 commands-world，
//! `specs/commands-world-rules/spec.md`）。
//!
//! 命令都从 `Game::command` 发，外面套一层 `execute store`，成没成、返回几从记分板读；反馈用假翻译，得到 `键(参数, 参数)`。
//! 期望值照原版 26.3 的 `CloneCommands`、`ForceLoadCommand`、`SpreadPlayersCommand`、`WorldBorderCommand`、`WorldBorder`。
//! 「随存档」的场景要读写存档，存档在 client，不在这里。

use game::access::EditWorld;
use game::command::{RED, WHITE};
use game::{Action, Game, NoHost};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::collide::BlockHit;
use sim::gamerules::Rule;
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::level::{BlockEntity, Event as Lv, kind, slot_count};
use sim::mob::Kind;
use sim::player::GameMode;
use std::sync::Mutex;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock};
use world::{AIR, BlockId, Column, LevelHeight, STONE, id_of, name_of, reg};

// ---------------- 世界 ----------------

/// 原版主世界的高度：-64 到 319。
const MIN_Y: i32 = -64;
/// 没加载的列当场生成出来，地面在这个高度（和加载了的 64 不一样）。
const PEEK_GROUND: i32 = 70;

/// 没改过的格子由 `ground` 算，改过的记在 `over` 里。
struct World {
    over: HashMap<[i32; 3], BlockId>,
    ground: fn(IVec3) -> BlockId,
    /// 哪些区块加载了。
    loaded: fn(i32, i32) -> bool,
    /// 只有这个区块里 y 64 到 79 那一段有会随机长的东西。
    growing: Option<(i32, i32)>,
    /// 当场生成过哪些列。
    peeked: Mutex<Vec<(i32, i32)>>,
}

impl World {
    fn new(ground: fn(IVec3) -> BlockId) -> Self {
        Self { over: HashMap::new(), ground, loaded: |_, _| true, growing: None, peeked: Mutex::default() }
    }

    /// 只加载了原点周围 5×5 个区块（方块 -32 到 47）。
    fn small() -> Self {
        Self { loaded: |x, z| x.abs().max(z.abs()) <= 2, ..Self::new(flat) }
    }

    fn at(&self, p: [i32; 3]) -> BlockId {
        self.block(p[0], p[1], p[2])
    }

    /// 从 `p` 往东 `n` 格都是什么。
    fn row(&self, p: [i32; 3], n: i32) -> Vec<String> {
        (0..n).map(|i| name_of(self.at([p[0] + i, p[1], p[2]])).split('[').next().unwrap().replace("minecraft:", "")).collect()
    }

    /// 从 `p` 往东依次放这些方块。
    fn put(&mut self, p: [i32; 3], names: &[&str]) {
        for (i, n) in names.iter().enumerate() {
            self.over.insert([p[0] + i as i32, p[1], p[2]], id(n));
        }
    }
}

impl Blocks for World {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        if !self.column_loaded(x, z) || !self.height().contains(y) {
            return AIR;
        }
        self.over.get(&[x, y, z]).copied().unwrap_or_else(|| (self.ground)(IVec3::new(x, y, z)))
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        (self.loaded)(x >> 4, z >> 4)
    }
    fn height(&self) -> LevelHeight {
        LevelHeight::new(MIN_Y, 384).expect("原版的高度应合法")
    }
}

impl EditWorld for World {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.over.extend(list.iter().copied());
        !list.is_empty()
    }
    fn growing(&self, cx: i32, cz: i32) -> u128 {
        if self.growing == Some((cx, cz)) { 1 << ((64 - MIN_Y) >> 4) } else { 0 }
    }
    fn peek(&self, cx: i32, cz: i32) -> Option<Arc<Column>> {
        self.peeked.lock().unwrap().push((cx, cz));
        let mut c = Column::with_height(self.height());
        for i in 0..256 {
            (PEEK_GROUND - 4..PEEK_GROUND).for_each(|y| c.set(i & 15, y, i >> 4, STONE));
        }
        Some(Arc::new(c))
    }
}

fn id(name: &str) -> BlockId {
    id_of(name).unwrap_or_else(|| panic!("应有 {name}"))
}

static WATER: LazyLock<BlockId> = LazyLock::new(|| id("water"));
static LAVA: LazyLock<BlockId> = LazyLock::new(|| id("lava"));
static GRASS: LazyLock<BlockId> = LazyLock::new(|| id("short_grass"));

/// y < 64 是石头。
fn flat(p: IVec3) -> BlockId {
    if p.y < 64 { STONE } else { AIR }
}

// ---------------- 游戏和命令 ----------------

/// 生存玩家站在 (0.5, 64, 0.5)，两手空着，允许命令，没有自然生成的生物。
fn game() -> Game {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    g.player.flying = false;
    g.player.on_ground = true;
    g.spawned = true;
    g.allow_commands = true;
    (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    g.cmd.engine = sim::commands::Commands::new(None, &g.lv.hooks);
    plain(&mut g, &mut World::new(flat), "scoreboard objectives add t dummy");
    g
}

fn start() -> (Game, World) {
    (game(), World::new(flat))
}

fn tick(g: &mut Game, w: &mut World, n: u32) {
    for _ in 0..n {
        g.tick(w, &mut NoHost::default());
    }
}

/// 假翻译：`键(参数, 参数)`，没有参数时只有键。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { key.to_string() } else { format!("{key}({})", args.join(", ")) }
}

/// 发一行准备用的命令，要成功。
fn plain(g: &mut Game, w: &mut World, line: &str) {
    let lines = g.command(&format!("/{line}"), w, &tr);
    assert!(!lines.is_empty() && lines.iter().all(|l| l.1 == WHITE), "{line}：{lines:?}");
}

/// 命令没跑到时记分板上留着的数。
const UNSET: i32 = -777;

/// 发一行命令：(成没成，没跑起来是 None；返回几；反馈)。
fn run(g: &mut Game, w: &mut World, line: &str) -> (Option<bool>, i32, Vec<(String, u32)>) {
    for holder in ["ok", "value"] {
        plain(g, w, &format!("scoreboard players set {holder} t {UNSET}"));
    }
    let lines = g.command(&format!("/execute store success score ok t store result score value t run {line}"), w, &tr);
    let score = |holder: &str| g.cmd.engine.scoreboard.get(holder, "t").expect("前面设过分数");
    let ok = match score("ok") {
        UNSET => None,
        v => Some(v != 0),
    };
    (ok, score("value"), lines)
}

/// 要成功、只有一行反馈：(返回几, 反馈)。
fn ok(g: &mut Game, w: &mut World, line: &str) -> (i32, String) {
    let (done, value, lines) = run(g, w, line);
    assert_eq!(done, Some(true), "{line} 应成功：{lines:?}");
    let [(text, WHITE)] = &lines[..] else { panic!("{line} 应只有一行白字：{lines:?}") };
    (value, text.clone())
}

/// 要执行时报错、只有一行反馈：报的什么。
fn fail(g: &mut Game, w: &mut World, line: &str) -> String {
    let (done, value, lines) = run(g, w, line);
    assert_eq!((done, value), (Some(false), 0), "{line} 应报错：{lines:?}");
    let [(text, RED)] = &lines[..] else { panic!("{line} 应只有一行红字：{lines:?}") };
    text.clone()
}

/// 要解析就不过：报的什么（不带参数）。
fn bad(g: &mut Game, w: &mut World, line: &str) -> String {
    let (done, value, lines) = run(g, w, line);
    assert_eq!((done, value), (None, UNSET), "{line} 应解析不过：{lines:?}");
    assert_eq!(lines[0].1, RED);
    lines[0].0.split('(').next().unwrap().to_string()
}

fn text(s: &str) -> String {
    s.to_string()
}

/// 四条命令都要 2 级权限。
#[test]
fn need_gamemaster_level() {
    let (mut g, mut w) = start();
    for line in ["clone 0 63 5 0 63 5 5 64 5", "forceload query 0 0", "spreadplayers 0 0 0 5 false @s", "worldborder get"] {
        let e = g.execute(line, PermissionLevel::Moderators, &mut w).error.unwrap_or_else(|| panic!("{line} 1 级权限不该能用"));
        assert_eq!(e.key(), Some("command.unknown.command"), "{line}");
        plain(&mut g, &mut w, "forceload add 0 0");
        let e = g.execute(line, PermissionLevel::Gamemasters, &mut w).error;
        assert!(e.is_none(), "{line} 2 级权限应能用：{e:?}");
        plain(&mut g, &mut w, "forceload remove 0 0");
    }
}

// ---------------- clone ----------------

/// 放一个箱子，第几格放什么、几个。
fn chest(g: &mut Game, w: &mut World, p: [i32; 3], list: &[(usize, &str, u8)]) {
    w.put(p, &["chest"]);
    let state = w.at(p);
    let mut items = vec![None; slot_count(state)];
    for &(i, name, n) in list {
        items[i] = Stack::named(name, n);
        assert!(items[i].is_some(), "应有 {name}");
    }
    g.lv.restore(p.into(), kind(state), BlockEntity { items, ..Default::default() });
}

/// 这一格的箱子里有什么；没有方块实体是 None。
fn items(g: &Game, p: [i32; 3]) -> Option<Vec<(usize, &'static str, u8)>> {
    let be = g.lv.entities.get(&IVec3::from(p))?;
    Some(be.items.iter().enumerate().filter_map(|(i, s)| s.as_ref().map(|s| (i, s.name(), s.count))).collect())
}

/// 命令没有撒东西出来，再走一刻地上也没有。
fn no_drops(g: &mut Game, w: &mut World) {
    let dropped = g.lv.events.iter().find(|e| matches!(e, Lv::Pop { .. } | Lv::Throw { .. } | Lv::Scatter { .. }));
    assert!(dropped.is_none(), "不该撒东西：{dropped:?}");
    tick(g, w, 1);
    assert!(g.drops.list.is_empty(), "地上不该有掉落物");
}

fn cloned(n: i32) -> (i32, String) {
    (n, format!("commands.clone.success({n})"))
}

/// 场景：普通复制
#[test]
fn clone_copies_blocks_and_contents() {
    let (mut g, mut w) = start();
    w.put([0, 64, 5], &["stone"]);
    chest(&mut g, &mut w, [1, 64, 5], &[(4, "dirt", 3)]);
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 1 64 5 5 64 5"), cloned(2));
    for x in [0, 5] {
        assert_eq!(w.row([x, 64, 5], 2), ["stone", "chest"], "x = {x}");
        assert_eq!(items(&g, [x + 1, 64, 5]), Some(vec![(4, "dirt", 3)]), "x = {x}");
    }
    assert_eq!(w.at([6, 64, 5]), w.at([1, 64, 5]), "箱子的朝向也一样");
    no_drops(&mut g, &mut w);
}

/// 场景：普通复制（两角反着写也一样；写明 `replace`、`normal` 和维度时同默认；空气也复制、也算数）
#[test]
fn clone_accepts_every_spelling() {
    for line in [
        "clone 2 64 5 0 64 5 5 64 5",
        "clone 0 64 5 2 64 5 5 64 5 replace",
        "clone 0 64 5 2 64 5 5 64 5 replace normal",
        "clone from minecraft:overworld 0 64 5 2 64 5 to minecraft:overworld 5 64 5",
        "clone 0 64 5 2 64 5 5 64 5 strict replace normal",
    ] {
        let (mut g, mut w) = start();
        w.put([0, 64, 5], &["stone", "air", "dirt"]);
        w.put([5, 64, 5], &["cobblestone"; 3]);
        assert_eq!(ok(&mut g, &mut w, line), cloned(3), "{line}");
        assert_eq!(w.row([5, 64, 5], 3), ["stone", "air", "dirt"], "{line}");
    }
}

/// 场景：普通复制（目标本来就一样也算复制了：原版先换成屏障再放）
#[test]
fn clone_counts_unchanged_blocks() {
    let (mut g, mut w) = start();
    assert_eq!(ok(&mut g, &mut w, "clone 0 63 5 1 63 5 5 63 5"), cloned(2));
    assert_eq!(w.row([5, 63, 5], 2), ["stone", "stone"]);
}

/// 场景：普通复制（目标高出世界的那几格放不下，不算数）
#[test]
fn clone_skips_blocks_above_the_world() {
    let (mut g, mut w) = start();
    for y in 64..67 {
        w.put([0, y, 5], &["dirt"]);
    }
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 0 66 5 5 318 5"), cloned(2));
    assert_eq!([318, 319].map(|y| w.at([5, y, 5])), [id("dirt"); 2]);
    assert!(!w.over.contains_key(&[5, 320, 5]));
}

/// 场景：不要空气
#[test]
fn clone_masked_skips_air() {
    let (mut g, mut w) = start();
    w.put([0, 64, 5], &["stone", "air"]);
    w.put([5, 64, 5], &["dirt", "dirt"]);
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 1 64 5 5 64 5 masked"), cloned(1));
    assert_eq!(w.row([5, 64, 5], 2), ["stone", "dirt"]);
}

/// 场景：只要一种方块
#[test]
fn clone_filtered_takes_matching_blocks() {
    let (mut g, mut w) = start();
    w.put([0, 64, 5], &["stone", "dirt"]);
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 1 64 5 5 64 5 filtered minecraft:dirt"), cloned(1));
    assert_eq!(w.row([5, 64, 5], 2), ["air", "dirt"]);
    assert_eq!(w.row([0, 64, 5], 2), ["stone", "dirt"], "源头没变");
}

/// 场景：移动
#[test]
fn clone_move_clears_the_source() {
    let (mut g, mut w) = start();
    w.put([0, 64, 5], &["stone"]);
    chest(&mut g, &mut w, [1, 64, 5], &[(0, "dirt", 3), (26, "diamond", 1)]);
    let state = w.at([1, 64, 5]);
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 1 64 5 5 64 5 replace move"), cloned(2));
    assert_eq!(w.row([0, 64, 5], 2), ["air", "air"]);
    assert_eq!(items(&g, [1, 64, 5]), None, "源头的方块实体也没了");
    assert_eq!((w.at([5, 64, 5]), w.at([6, 64, 5])), (STONE, state));
    assert_eq!(items(&g, [6, 64, 5]), Some(vec![(0, "dirt", 3), (26, "diamond", 1)]));
    no_drops(&mut g, &mut w);
}

/// 场景：移动（只清掉选中的）
#[test]
fn clone_filtered_move_clears_only_matching_blocks() {
    let (mut g, mut w) = start();
    w.put([0, 64, 5], &["stone", "dirt"]);
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 1 64 5 5 64 5 filtered minecraft:dirt move"), cloned(1));
    assert_eq!((w.row([0, 64, 5], 2), w.row([5, 64, 5], 2)), (vec![text("stone"), text("air")], vec![text("air"), text("dirt")]));
}

/// 场景：目标原来是箱子
#[test]
fn clone_over_a_chest_drops_nothing() {
    let (mut g, mut w) = start();
    w.put([0, 64, 5], &["stone"]);
    chest(&mut g, &mut w, [1, 64, 5], &[(2, "dirt", 7)]);
    // 一个箱子换成石头，另一个换成装着别的东西的箱子
    chest(&mut g, &mut w, [5, 64, 5], &[(0, "diamond", 5)]);
    chest(&mut g, &mut w, [6, 64, 5], &[(0, "diamond", 5)]);
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 1 64 5 5 64 5"), cloned(2));
    assert_eq!(w.row([5, 64, 5], 2), ["stone", "chest"]);
    assert_eq!((items(&g, [5, 64, 5]), items(&g, [6, 64, 5])), (None, Some(vec![(2, "dirt", 7)])));
    no_drops(&mut g, &mut w);
}

/// 场景：重叠
#[test]
fn clone_overlap() {
    let blocks = ["stone", "dirt", "cobblestone"];
    let (mut g, mut w) = start();
    w.put([1, 64, 5], &blocks);
    let before = w.over.clone();
    for line in ["clone 1 64 5 3 64 5 2 64 5", "clone 1 64 5 3 64 5 3 64 5 replace normal", "clone 1 64 5 3 64 5 0 64 5 masked"] {
        assert_eq!(fail(&mut g, &mut w, line), "commands.clone.overlap", "{line}");
        assert_eq!(w.over, before, "{line}：世界不该变");
    }
    // 往两边各错开一格，结果都是源头原来的样子
    assert_eq!(ok(&mut g, &mut w, "clone 1 64 5 3 64 5 2 64 5 replace force"), cloned(3));
    assert_eq!(w.row([0, 64, 5], 6), ["air", "stone", "stone", "dirt", "cobblestone", "air"]);
    w.put([1, 64, 5], &["stone", "dirt", "cobblestone", "air"]);
    assert_eq!(ok(&mut g, &mut w, "clone 1 64 5 3 64 5 0 64 5 replace force"), cloned(3));
    assert_eq!(w.row([0, 64, 5], 5), ["stone", "dirt", "cobblestone", "cobblestone", "air"]);
    // `move` 也能重叠
    let (mut g, mut w) = start();
    w.put([1, 64, 5], &blocks);
    assert_eq!(ok(&mut g, &mut w, "clone 1 64 5 3 64 5 2 64 5 replace move"), cloned(3));
    assert_eq!(w.row([0, 64, 5], 6), ["air", "air", "stone", "dirt", "cobblestone", "air"]);
}

/// 场景：严格（火把）
#[test]
fn clone_leaves_a_floating_torch() {
    for (tail, at) in [(" strict", [5, 70, 5]), ("", [8, 70, 5])] {
        let (mut g, mut w) = start();
        w.put([0, 64, 5], &["torch"]);
        let [x, y, z] = at;
        assert_eq!(ok(&mut g, &mut w, &format!("clone 0 64 5 0 64 5 {x} {y} {z}{tail}")), cloned(1));
        tick(&mut g, &mut w, 5);
        assert_eq!(w.at(at), id("torch"), "{tail:?}：悬空的火把应留着");
        // 下面那格一变就掉
        plain(&mut g, &mut w, &format!("setblock {x} {} {z} cobweb", y - 1));
        assert_eq!(w.at(at), AIR, "{tail:?}：邻居变了应掉下来");
    }
}

/// 场景：严格（需求正文：不改形状、不通知邻居）
#[test]
fn clone_strict_leaves_neighbours_alone() {
    let (mut g, mut w) = start();
    w.put([0, 64, 5], &["redstone_block"]);
    // 目标两边：一段栅栏、一盏灯
    w.put([4, 64, 5], &["oak_fence", "air", "redstone_lamp"]);
    let (r, fence, lamp) = (reg(), [4, 64, 5], [6, 64, 5]);
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 0 64 5 5 64 5 strict"), cloned(1));
    tick(&mut g, &mut w, 5);
    assert_eq!(w.at([5, 64, 5]), id("redstone_block"));
    assert!(r.is(w.at(fence), "east", "false"), "strict 时栅栏不该接上：{}", name_of(w.at(fence)));
    assert!(r.is(w.at(lamp), "lit", "false"), "strict 时灯不该亮");
    // 对照：不加 strict
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 0 64 5 5 64 5"), cloned(1));
    tick(&mut g, &mut w, 5);
    assert!(r.is(w.at(fence), "east", "true"), "栅栏应接上：{}", name_of(w.at(fence)));
    assert!(r.is(w.at(lamp), "lit", "true"), "灯应亮");
}

/// 场景：计划刻跟着走
#[test]
fn clone_copies_scheduled_ticks() {
    let (mut g, mut w) = start();
    let (from, to) = ([0, 64, 2], [5, 64, 2]);
    w.put(from, &["stone_button[face=floor,powered=false]"]);
    let hit = BlockHit { pos: from.into(), normal: IVec3::Y, point: DVec3::new(0.5, 64.1, 2.5), inside: false };
    g.act(Action::UseItemOn { hit }, &mut w);
    let down = |w: &World, p| reg().is(w.at(p), "powered", "true");
    assert!(down(&w, from), "前提：按下去了");
    tick(&mut g, &mut w, 5);
    assert!(down(&w, from), "前提：还没弹起");
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 2 0 64 2 5 64 2"), cloned(1));
    assert!(down(&w, to), "复制过去也是按着的");
    let mut n = 0;
    while down(&w, from) {
        assert!(down(&w, to), "第 {n} 刻：目标的不该先弹起");
        tick(&mut g, &mut w, 1);
        n += 1;
        assert!(n <= 20, "源头的一直没弹起");
    }
    assert!(!down(&w, to), "两个应同一刻弹起");
    assert_eq!(name_of(w.at(to)), name_of(w.at(from)));
}

/// 场景：失败
#[test]
fn clone_failures_change_nothing() {
    let (mut g, mut w) = (game(), World::small());
    w.put([0, 64, 5], &["stone"; 5]);
    let before = w.over.clone();
    assert!(g.lv.game_rules.set(Rule::MAX_BLOCK_MODIFICATIONS, 4));
    for (line, want) in [
        ("clone 0 64 5 4 64 5 10 64 5", "commands.clone.toobig(4, 5)"),
        // 起、止、目标各有一角没加载；目标的起点加载了、另一头没有
        ("clone 100 64 5 0 64 5 10 64 5", "argument.pos.unloaded"),
        ("clone 0 64 5 100 64 5 10 64 5", "argument.pos.unloaded"),
        ("clone 0 64 5 1 64 5 100 64 5", "argument.pos.unloaded"),
        ("clone 0 64 5 1 64 5 47 64 5", "argument.pos.unloaded"),
        ("clone 0 320 5 0 64 5 10 64 5", "argument.pos.outofworld"),
        ("clone 0 64 5 0 64 5 10 -65 5", "argument.pos.outofworld"),
        ("clone 0 64 5 3 64 5 10 64 5 filtered minecraft:dirt", "commands.clone.failed"),
        ("clone 0 70 5 3 70 5 10 64 5 masked", "commands.clone.failed"),
        ("clone 0 70 5 3 70 5 10 64 5 masked move", "commands.clone.failed"),
    ] {
        assert_eq!(fail(&mut g, &mut w, line), want, "{line}");
        assert_eq!(w.over, before, "{line}：世界不该变");
    }
    assert_eq!(ok(&mut g, &mut w, "clone 0 64 5 3 64 5 10 64 5"), cloned(4), "正好等于上限能复制");
}

// ---------------- forceload ----------------

fn forced(g: &Game) -> Vec<(i32, i32)> {
    g.lv.forceloads.iter().copied().collect()
}

/// 场景：加一个
#[test]
fn forceload_add_one() {
    let (mut g, mut w) = start();
    assert_eq!(ok(&mut g, &mut w, "forceload add 20 -5"), (1, text("commands.forceload.added.single([1, -1], minecraft:overworld)")));
    assert_eq!(forced(&g), [(1, -1)]);
    assert!(g.lv.forced_columns().contains(&(1, -1)), "应一直加载着");
    assert_eq!(fail(&mut g, &mut w, "forceload add 20 -5"), "commands.forceload.added.failure");
    assert_eq!(forced(&g), [(1, -1)]);
}

/// 场景：加一片
#[test]
fn forceload_add_area() {
    let all = [(0, 0), (0, 1), (1, 0), (1, 1)];
    // 两角反着写也一样
    for line in ["forceload add 0 0 31 31", "forceload add 31 0 0 31"] {
        let (mut g, mut w) = start();
        assert_eq!(ok(&mut g, &mut w, line), (4, text("commands.forceload.added.multiple(4, minecraft:overworld, [0, 0], [1, 1])")));
        assert_eq!(forced(&g), all);
    }
    // 已经有的不算：新加的只有一个时用单个的反馈
    let (mut g, mut w) = start();
    ok(&mut g, &mut w, "forceload add 0 0 15 31");
    ok(&mut g, &mut w, "forceload add 16 0");
    assert_eq!(ok(&mut g, &mut w, "forceload add 0 0 31 31"), (1, text("commands.forceload.added.single([1, 1], minecraft:overworld)")));
    assert_eq!(forced(&g), all);
}

/// 场景：去掉
#[test]
fn forceload_remove() {
    let (mut g, mut w) = start();
    ok(&mut g, &mut w, "forceload add 0 0 31 31");
    assert_eq!(ok(&mut g, &mut w, "forceload remove 5 20"), (1, text("commands.forceload.removed.single([0, 1], minecraft:overworld)")));
    assert_eq!(forced(&g), [(0, 0), (1, 0), (1, 1)]);
    assert_eq!(fail(&mut g, &mut w, "forceload remove 5 20"), "commands.forceload.removed.failure");
    // 四个里只剩三个：个数是去掉了几个，范围是写的那一片
    ok(&mut g, &mut w, "forceload add 100 100");
    assert_eq!(ok(&mut g, &mut w, "forceload remove 0 0 31 31"), (3, text("commands.forceload.removed.multiple(3, minecraft:overworld, [0, 0], [1, 1])")));
    assert_eq!(forced(&g), [(6, 6)]);
    assert_eq!(ok(&mut g, &mut w, "forceload remove all"), (0, text("commands.forceload.removed.all(minecraft:overworld)")));
    assert_eq!(forced(&g), []);
    assert!(g.lv.forced_columns().is_empty());
    assert_eq!(fail(&mut g, &mut w, "forceload remove 0 0 31 31"), "commands.forceload.removed.failure");
    // 一个也没有时 `remove all` 照样成功
    assert_eq!(ok(&mut g, &mut w, "forceload remove all").0, 0);
}

/// 场景：查询
#[test]
fn forceload_query() {
    let (mut g, mut w) = start();
    // 红字，但不算命令出错：成功、返回 0
    let (done, value, lines) = run(&mut g, &mut w, "forceload query");
    assert_eq!((done, value), (Some(true), 0));
    assert_eq!(lines, [(text("commands.forceload.added.none(minecraft:overworld)"), RED)]);

    ok(&mut g, &mut w, "forceload add -1 0");
    assert_eq!(ok(&mut g, &mut w, "forceload query"), (1, text("commands.forceload.list.single(minecraft:overworld, [-1, 0])")));
    ok(&mut g, &mut w, "forceload add 16 0");
    let two = "commands.forceload.list.multiple(2, minecraft:overworld, [1, 0], [-1, 0])";
    assert_eq!(ok(&mut g, &mut w, "forceload query"), (2, text(two)), "x 当无符号数比");

    assert_eq!(ok(&mut g, &mut w, "forceload query -16 15"), (1, text("commands.forceload.query.success([-1, 0], minecraft:overworld)")));
    assert_eq!(fail(&mut g, &mut w, "forceload query 0 0"), "commands.forceload.query.failure([0, 0], minecraft:overworld)");

    // 先比 z（有符号），再比 x（当无符号的）
    ok(&mut g, &mut w, "forceload add 80 -1");
    ok(&mut g, &mut w, "forceload add 0 16");
    let (n, list) = ok(&mut g, &mut w, "forceload query");
    assert_eq!((n, list.as_str()), (4, "commands.forceload.list.multiple(4, minecraft:overworld, [5, -1], [1, 0], [-1, 0], [0, 1])"));
}

/// 场景：太多或出界
#[test]
fn forceload_limits() {
    let (mut g, mut w) = start();
    // 257 个排成一行
    assert_eq!(fail(&mut g, &mut w, "forceload add 0 0 4111 0"), "commands.forceload.toobig(256, 257)");
    assert_eq!(fail(&mut g, &mut w, "forceload remove 0 0 4111 0"), "commands.forceload.toobig(256, 257)");
    for at in ["30000000 0", "0 30000000", "-30000001 0", "0 -30000001", "0 0 30000000 0"] {
        assert_eq!(fail(&mut g, &mut w, &format!("forceload add {at}")), "argument.pos.outofworld", "{at}");
    }
    assert_eq!(forced(&g), []);
    // 对照：正好 256 个、最边上的都行
    assert_eq!(ok(&mut g, &mut w, "forceload add 0 0 255 255").0, 256);
    assert_eq!(ok(&mut g, &mut w, "forceload add 29999999 -30000000").1, "commands.forceload.added.single([1874999, -1875000], minecraft:overworld)");
}

/// 离玩家 40 个区块的那个区块。
const FAR: (i32, i32) = (40, 0);

/// 场景：远处照样走（小麦）
#[test]
fn forceload_keeps_crops_growing() {
    let (mut g, mut w) = start();
    let at = [645, 64, 5];
    w.growing = Some(FAR);
    w.put([645, 63, 5], &["farmland[moisture=7]"]);
    w.put(at, &["wheat[age=0]"]);
    // 每刻这一段每格平均挑中一次
    assert!(g.lv.game_rules.set(Rule::RANDOM_TICK_SPEED, 4096));
    let age = |w: &World| reg().get(w.at(at), "age").and_then(|v| v.parse::<i32>().ok()).expect("小麦应还在");
    tick(&mut g, &mut w, 200);
    assert_eq!(age(&w), 0, "对照：没有强制加载时不长");
    ok(&mut g, &mut w, "forceload add 645 5");
    tick(&mut g, &mut w, 200);
    assert!(age(&w) > 0, "强制加载以后应长");
    ok(&mut g, &mut w, "forceload remove all");
    w.put(at, &["wheat[age=0]"]);
    tick(&mut g, &mut w, 200);
    assert_eq!(age(&w), 0, "去掉以后又不长了");
}

/// 场景：远处照样走（羊。放在半空看它掉不掉下来：闲逛是随机的，掉落不是）
#[test]
fn forceload_keeps_mobs_moving() {
    let (mut g, mut w) = start();
    let high = DVec3::new(648.5, 67.0, 8.5);
    plain(&mut g, &mut w, "summon sheep 648.5 67.0 8.5");
    let sheep = g.mobs.list.last().expect("前提：有一只羊").id;
    let pos = |g: &Game| g.mobs.list[g.mobs.find(sheep).expect("羊应还在")].pos;
    tick(&mut g, &mut w, 40);
    assert_eq!(pos(&g), high, "对照：没有强制加载时冻在半空");
    ok(&mut g, &mut w, "forceload add 645 5");
    // 野生的也不因为离得远收走
    let wild = g.mobs.spawn(Kind::Sheep, DVec3::new(644.5, 64.0, 4.5), false, false);
    tick(&mut g, &mut w, 40);
    assert!((pos(&g).y - 64.0).abs() < 1e-6, "强制加载以后应落到地上，实际 {}", pos(&g));
    assert!(g.mobs.find(wild).is_some(), "强制加载的区块里的羊不该收走");
    ok(&mut g, &mut w, "forceload remove 645 5");
    let i = g.mobs.find(sheep).expect("羊应还在");
    g.mobs.list[i].pos = high;
    tick(&mut g, &mut w, 40);
    assert_eq!(pos(&g), high, "去掉以后又冻住");
}

// ---------------- spreadplayers ----------------

/// 位置取整到格子中间，两点的距离最多差这么多。
const ROUND: f64 = std::f64::consts::SQRT_2;
/// 中心写 `0 0`（挪到格子中间，是 0.5）、范围 20 时，格子中间最远在哪。
const REACH: std::ops::RangeInclusive<f64> = -19.5..=20.5;

/// 在这些地方各放一只羊。
fn flock(g: &mut Game, w: &mut World, at: &[(f64, f64)]) {
    for (x, z) in at {
        plain(g, w, &format!("summon sheep {x:?} 64.0 {z:?}"));
    }
}

fn sheep(g: &Game) -> Vec<DVec3> {
    g.mobs.list.iter().filter(|m| m.kind == Kind::Sheep).map(|m| m.pos).collect()
}

fn flat_distance(a: DVec3, b: DVec3) -> f64 {
    (a - b).with_y(0.0).length()
}

/// `键(参数, 参数)` 里的参数。
fn args<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let inner = text.strip_prefix(key).and_then(|t| t.strip_prefix('(')?.strip_suffix(')'));
    inner.unwrap_or_else(|| panic!("应是 {key}，实际 {text}")).split(", ").collect()
}

/// 场景：散开几只生物
#[test]
fn spread_entities() {
    let (mut g, mut w) = start();
    flock(&mut g, &mut w, &[(3.5, 3.5), (3.5, 4.5), (3.5, 5.5)]);
    let me = g.player.pos;
    let (n, shown) = ok(&mut g, &mut w, "spreadplayers 0 0 5 20 false @e[type=sheep]");
    assert_eq!(n, 3);
    let list = sheep(&g);
    assert_eq!(list.len(), 3);
    let mut total = 0.0;
    for (i, p) in list.iter().enumerate() {
        assert!(p.y == 64.0 && REACH.contains(&p.x) && REACH.contains(&p.z), "应在范围里的地面上：{p}");
        assert_eq!((p.x.rem_euclid(1.0), p.z.rem_euclid(1.0)), (0.5, 0.5), "应在格子中间：{p}");
        let near = (0..3).filter(|&j| j != i).map(|j| flat_distance(*p, list[j])).fold(f64::MAX, f64::min);
        assert!(near >= 5.0 - ROUND, "离得太近：{list:?}");
        total += near;
    }
    let a = args(&shown, "commands.spreadplayers.success.entities");
    assert_eq!(a[..3], ["3", "0.5", "0.5"]);
    let average: f64 = a[3].parse().expect("平均距离应是数");
    assert!(average >= 5.0 && (average - total / 3.0).abs() <= ROUND + 0.01, "平均的最近距离：{average}，照格子算 {}", total / 3.0);
    assert_eq!(g.player.pos, me, "没选中的不动");
}

/// 场景：散开几只生物（落点在整个范围里均匀随机，`Mth.nextDouble(random, minX, maxX)`）
#[test]
fn spread_covers_the_whole_range() {
    let (mut g, mut w) = start();
    g.player.y_rot = 33.0;
    let mut seen = HashSet::new();
    for _ in 0..60 {
        let done = ok(&mut g, &mut w, "spreadplayers 0 0 0 20 false @s");
        // 只有一个时平均距离是 0
        assert_eq!(done, (1, text("commands.spreadplayers.success.entities(1, 0.5, 0.5, 0.00)")));
        let p = g.player.pos;
        assert!(p.y == 64.0 && REACH.contains(&p.x) && REACH.contains(&p.z), "{p}");
        seen.insert((p.x > 0.5, p.z > 0.5));
    }
    assert_eq!(seen.len(), 4, "60 次应四个方向都去过，实际 {seen:?}");
    assert_eq!(g.player.y_rot, 33.0, "朝向不变");
}

/// 场景：限制高度
#[test]
fn spread_under_a_height() {
    let (mut g, mut w) = (game(), World::new(|p| if p.y < 64 || p.y == 80 { STONE } else { AIR }));
    ok(&mut g, &mut w, "spreadplayers 0 0 0 20 false @s");
    assert_eq!(g.player.pos.y, 81.0, "对照：不限制时在上面那层");
    assert_eq!(ok(&mut g, &mut w, "spreadplayers 0 0 0 20 under 70 false @s").0, 1);
    assert_eq!(g.player.pos.y, 64.0);
}

/// 场景：按队伍
#[test]
fn spread_teams() {
    let (mut g, mut w) = start();
    flock(&mut g, &mut w, &[(3.5, 3.5), (6.5, 6.5)]);
    let (n, shown) = ok(&mut g, &mut w, "spreadplayers 0 0 5 20 true @e");
    // 只有一处时没有"最近的别处"：原版加的是 Double.MAX_VALUE，加两次就成了 Infinity，`String.format` 写成 Infinity
    assert_eq!((n, shown.as_str()), (1, "commands.spreadplayers.success.teams(1, 0.5, 0.5, Infinity)"));
    let list = sheep(&g);
    assert_eq!(list, [g.player.pos; 2], "都没有队伍，在同一处");
    assert_eq!(g.player.pos.y, 64.0);

    // 玩家进了队，和两只羊分开
    plain(&mut g, &mut w, "team add a");
    plain(&mut g, &mut w, "team join a @s");
    let (n, shown) = ok(&mut g, &mut w, "spreadplayers 0 0 5 20 true @e");
    assert_eq!(n, 2);
    let a = args(&shown, "commands.spreadplayers.success.teams");
    assert_eq!(a[..3], ["2", "0.5", "0.5"]);
    assert!(a[3].parse::<f64>().is_ok_and(|d| d >= 5.0), "{shown}");
    let list = sheep(&g);
    assert_eq!(list[0], list[1]);
    assert!(flat_distance(list[0], g.player.pos) >= 5.0 - ROUND, "{list:?}，玩家 {}", g.player.pos);
    // 生物进了队也当没有队伍
    plain(&mut g, &mut w, "team join a @e[type=sheep,limit=1]");
    assert_eq!(ok(&mut g, &mut w, "spreadplayers 0 0 5 20 true @e").0, 2);
    let list = sheep(&g);
    assert_eq!(list[0], list[1]);
}

/// 场景：散不开（间隔太大）
#[test]
fn spread_too_far_apart() {
    let (mut g, mut w) = start();
    flock(&mut g, &mut w, &[(3.5, 3.5), (6.5, 6.5), (9.5, 9.5)]);
    let before = (g.player.pos, sheep(&g));
    let shown = fail(&mut g, &mut w, "spreadplayers 0 0 100 5 false @e[type=sheep]");
    let a = args(&shown, "commands.spreadplayers.failed.entities");
    assert_eq!(a[..3], ["3", "0.5", "0.5"]);
    // 最近的两处最多隔一条对角线
    assert!(a[3].parse::<f64>().is_ok_and(|d| (0.0..=10.0 * ROUND + 0.01).contains(&d)), "{shown}");
    assert_eq!(a[3].split('.').nth(1).map(str::len), Some(2), "两位小数：{shown}");

    plain(&mut g, &mut w, "team add a");
    plain(&mut g, &mut w, "team join a @s");
    let shown = fail(&mut g, &mut w, "spreadplayers 0 0 100 5 true @e");
    assert_eq!(args(&shown, "commands.spreadplayers.failed.teams")[..3], ["2", "0.5", "0.5"]);
    assert_eq!((g.player.pos, sheep(&g)), before, "谁也没动");
}

/// 场景：散不开（没有能站的地方：水、岩浆、不在 `entities_can_teleport_to` 里的草）
#[test]
fn spread_nowhere_to_stand() {
    let grounds: [(&str, fn(IVec3) -> BlockId); 3] = [
        ("水", |p| if p.y < 64 { *WATER } else { AIR }),
        ("岩浆", |p| if p.y < 64 { *LAVA } else { AIR }),
        ("草", |p| if p.y == 64 { *GRASS } else { flat(p) }),
    ];
    for (what, ground) in grounds {
        let (mut g, mut w) = (game(), World::new(ground));
        let before = g.player.pos;
        for (teams, key) in [(false, "entities"), (true, "teams")] {
            let shown = fail(&mut g, &mut w, &format!("spreadplayers 0 0 0 5 under 70 {teams} @s"));
            assert_eq!(shown, format!("commands.spreadplayers.failed.{key}(1, 0.5, 0.5, 0.00)"), "{what}");
        }
        assert_eq!(g.player.pos, before, "{what}：不该动");
    }
}

/// 场景：散不开（只有一角能站时换着地方找，总落在那一角）
#[test]
fn spread_finds_the_safe_corner() {
    let (mut g, mut w) = (game(), World::new(|p| if p.y >= 64 { AIR } else if p.x >= 5 && p.z >= 5 { STONE } else { *WATER }));
    for _ in 0..20 {
        assert_eq!(ok(&mut g, &mut w, "spreadplayers 0 0 0 20 under 70 false @s").0, 1);
        let p = g.player.pos;
        assert!(p.y == 64.0 && p.x > 5.0 && p.z > 5.0, "应在石头上：{p}");
    }
}

/// 场景：高度太低
#[test]
fn spread_height_below_the_world() {
    let (mut g, mut w) = start();
    let before = g.player.pos;
    let line = "spreadplayers 0 0 0 5 under -65 false @s";
    assert_eq!(fail(&mut g, &mut w, line), "commands.spreadplayers.failed.invalid.height(-65, -64)");
    // 正好是最低一层不算太低，只是没有地方站
    let shown = fail(&mut g, &mut w, "spreadplayers 0 0 0 5 under -64 false @s");
    assert_eq!(shown, "commands.spreadplayers.failed.entities(1, 0.5, 0.5, 0.00)");
    assert_eq!(g.player.pos, before);
}

/// 场景：散开几只生物（参数不对、一个也没选中）
#[test]
fn spread_bad_arguments() {
    let (mut g, mut w) = start();
    assert_eq!(bad(&mut g, &mut w, "spreadplayers 0 0 -1 5 false @s"), "argument.float.low");
    assert_eq!(bad(&mut g, &mut w, "spreadplayers 0 0 0 0.5 false @s"), "argument.float.low");
    assert_eq!(bad(&mut g, &mut w, "spreadplayers 0"), "argument.pos2d.incomplete");
    assert_eq!(fail(&mut g, &mut w, "spreadplayers 0 0 0 5 false @e[type=cow]"), "argument.entity.notfound.entity");
}

/// 场景：散开几只生物（中心没加载：原版 `getBlockState` 会把区块生成出来，这里当场生成来看，每列一次）
#[test]
fn spread_onto_unloaded_ground() {
    let (mut g, mut w) = (game(), World::small());
    flock(&mut g, &mut w, &[(3.5, 3.5), (6.5, 6.5)]);
    assert_eq!(ok(&mut g, &mut w, "spreadplayers 1000 1000 5 20 false @e[type=sheep]").0, 2);
    for p in sheep(&g) {
        let near = |v: f64| (980.5..=1020.5).contains(&v);
        assert!(p.y == PEEK_GROUND as f64 && near(p.x) && near(p.z), "应在那边的地面上：{p}");
    }
    let peeked = w.peeked.lock().unwrap();
    assert!(!peeked.is_empty());
    assert_eq!(peeked.iter().collect::<BTreeSet<_>>().len(), peeked.len(), "同一列只该生成一次：{peeked:?}");
}

// ---------------- worldborder ----------------

/// 默认多宽：源码写的是 `5.999997E7F`。
const DEFAULT: f64 = 59_999_968.0;

/// 边界马上改成 100 格宽的一局。
fn bordered() -> (Game, World) {
    let (mut g, mut w) = start();
    ok(&mut g, &mut w, "worldborder set 100");
    (g, w)
}

/// (现在多宽, 还要变几刻)。
fn size(g: &Game) -> (f64, i64) {
    (g.lv.border.size(), g.lv.border.lerp_time())
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// 场景：马上改大小
#[test]
fn border_set_immediately() {
    let (mut g, mut w) = start();
    assert_eq!(size(&g), (DEFAULT, 0), "前提：默认的边界");
    assert_eq!(ok(&mut g, &mut w, "worldborder set 100"), (-59_999_868, text("commands.worldborder.set.immediate(100.0)")));
    assert_eq!(size(&g), (100.0, 0));
    let b = g.lv.border.bounds();
    assert_eq!((b.min_x, b.min_z, b.max_x, b.max_z), (-50.0, -50.0, 50.0, 50.0));
    assert_eq!(ok(&mut g, &mut w, "worldborder get"), (100, text("commands.worldborder.get(100)")));
    // 返回值往 0 取整；时间写 0 也是马上
    assert_eq!(ok(&mut g, &mut w, "worldborder set 98.5 0"), (-1, text("commands.worldborder.set.immediate(98.5)")));
    assert_eq!(ok(&mut g, &mut w, "worldborder add 1.5"), (1, text("commands.worldborder.set.immediate(100.0)")));
    assert_eq!(ok(&mut g, &mut w, "worldborder add -40"), (-40, text("commands.worldborder.set.immediate(60.0)")));
    assert_eq!(size(&g), (60.0, 0));
}

/// 场景：慢慢改
#[test]
fn border_set_over_time() {
    let (mut g, mut w) = bordered();
    assert_eq!(ok(&mut g, &mut w, "worldborder set 50 10s"), (-50, text("commands.worldborder.set.shrink(50.0, 10.00)")));
    assert_eq!(size(&g), (100.0, 200), "还没开始变");
    tick(&mut g, &mut w, 100);
    assert_eq!(size(&g), (75.0, 100));
    assert_eq!(ok(&mut g, &mut w, "worldborder get"), (75, text("commands.worldborder.get(75)")));
    tick(&mut g, &mut w, 100);
    assert_eq!(size(&g), (50.0, 0));
    tick(&mut g, &mut w, 10);
    assert_eq!(size(&g), (50.0, 0), "到了就停");

    // 变大；不写单位是刻
    assert_eq!(ok(&mut g, &mut w, "worldborder set 60 50"), (10, text("commands.worldborder.set.grow(60.0, 2.50)")));
    tick(&mut g, &mut w, 25);
    assert_eq!(size(&g), (55.0, 25));
    // 变到一半马上改，渐变就停了
    assert_eq!(ok(&mut g, &mut w, "worldborder set 80"), (25, text("commands.worldborder.set.immediate(80.0)")));
    tick(&mut g, &mut w, 30);
    assert_eq!(size(&g), (80.0, 0));
}

/// 场景：接着加
#[test]
fn border_add_extends_the_lerp() {
    let (mut g, mut w) = bordered();
    assert_eq!(ok(&mut g, &mut w, "worldborder add 10 10s"), (10, text("commands.worldborder.set.grow(110.0, 10.00)")));
    tick(&mut g, &mut w, 100);
    assert_eq!(size(&g), (105.0, 100));
    // 从 105 到 115，还剩的 100 刻加上新的 200 刻
    assert_eq!(ok(&mut g, &mut w, "worldborder add 10 10s"), (10, text("commands.worldborder.set.grow(115.0, 15.00)")));
    assert_eq!(size(&g), (105.0, 300));
    tick(&mut g, &mut w, 150);
    assert!(near(size(&g).0, 110.0) && size(&g).1 == 150, "{:?}", size(&g));
    tick(&mut g, &mut w, 149);
    assert!(size(&g).0 < 115.0 && size(&g).1 == 1, "{:?}", size(&g));
    tick(&mut g, &mut w, 1);
    assert_eq!(size(&g), (115.0, 0));
}

/// 场景：中心
#[test]
fn border_center() {
    let (mut g, mut w) = bordered();
    assert_eq!(fail(&mut g, &mut w, "worldborder center 0.0 0.0"), "commands.worldborder.center.failed", "默认就在原点");
    // `Vec2Argument.vec2()`：整数挪到格子中间
    assert_eq!(ok(&mut g, &mut w, "worldborder center 10 20"), (0, text("commands.worldborder.center.success(10.50, 20.50)")));
    assert_eq!(g.lv.border.center(), (10.5, 20.5));
    let b = g.lv.border.bounds();
    assert_eq!((b.min_x, b.min_z, b.max_x, b.max_z), (-39.5, -29.5, 60.5, 70.5));
    assert_eq!(fail(&mut g, &mut w, "worldborder center 10 20"), "commands.worldborder.center.failed");
    for at in ["30000000 0", "0 -30000000"] {
        assert_eq!(fail(&mut g, &mut w, &format!("worldborder center {at}")), "commands.worldborder.set.failed.far(2.9999984E7)", "{at}");
    }
    assert_eq!(g.lv.border.center(), (10.5, 20.5), "报错时没变");
    ok(&mut g, &mut w, "worldborder center 29999984.0 -29999984.0");
    assert_eq!(g.lv.border.center(), (29_999_984.0, -29_999_984.0), "正好在最远处可以");
    // 相对的从玩家算
    ok(&mut g, &mut w, "worldborder center ~ ~1");
    assert_eq!(g.lv.border.center(), (0.5, 1.5));
}

/// 场景：伤害和警告
#[test]
fn border_damage_and_warning() {
    let (mut g, mut w) = start();
    for (line, value, key, shown) in [
        ("damage amount 1", 1, "damage.amount", "1.00"),
        ("damage buffer 2", 2, "damage.buffer", "2.00"),
        ("warning distance 10", 10, "warning.distance", "10"),
        ("warning time 20s", 400, "warning.time", "20.00"),
    ] {
        let line = format!("worldborder {line}");
        assert_eq!(ok(&mut g, &mut w, &line), (value, format!("commands.worldborder.{key}.success({shown})")));
        assert_eq!(fail(&mut g, &mut w, &line), format!("commands.worldborder.{key}.failed"));
    }
    let b = &g.lv.border;
    assert_eq!((b.damage_per_block, b.safe_zone, b.warning_blocks, b.warning_time), (1.0, 2.0, 10, 400));
    for line in ["damage amount -1", "damage buffer -1"] {
        assert_eq!(bad(&mut g, &mut w, &format!("worldborder {line}")), "argument.float.low", "{line}");
    }
    assert_eq!(bad(&mut g, &mut w, "worldborder warning distance -1"), "argument.integer.low");
    assert_eq!(bad(&mut g, &mut w, "worldborder warning time -1"), "argument.time.tick_count_too_low");
}

/// 场景：伤害和警告（默认值照 `WorldBorder.Settings.DEFAULT`，设成默认值就是没有变化）
#[test]
fn border_defaults() {
    let (mut g, mut w) = start();
    for (line, key) in [("damage buffer 5", "damage.buffer"), ("warning distance 5", "warning.distance"), ("warning time 15s", "warning.time")] {
        assert_eq!(fail(&mut g, &mut w, &format!("worldborder {line}")), format!("commands.worldborder.{key}.failed"));
    }
    // 默认的 0.2 是 64 位的，命令读的是 32 位的，不相等；返回值取整
    assert_eq!(ok(&mut g, &mut w, "worldborder damage amount 0.2"), (0, text("commands.worldborder.damage.amount.success(0.20)")));
    assert_eq!(g.lv.border.damage_per_block, 0.2_f32 as f64);
}

/// 场景：大小不对
#[test]
fn border_bad_size() {
    let (mut g, mut w) = bordered();
    for (line, want) in [
        ("set 100", "nochange"),
        ("set 100 10s", "nochange"),
        ("add 0", "nochange"),
        ("set 0.5", "small"),
        ("set -5", "small"),
        ("add -99.5", "small"),
        ("add 59999968", "big(5.999997E7)"),
    ] {
        assert_eq!(fail(&mut g, &mut w, &format!("worldborder {line}")), format!("commands.worldborder.set.failed.{want}"), "{line}");
        assert_eq!(size(&g), (100.0, 0), "{line}：不该变");
    }
    assert_eq!(bad(&mut g, &mut w, "worldborder set 60000000"), "argument.double.big");
    assert_eq!(bad(&mut g, &mut w, "worldborder set -60000000"), "argument.double.low");
    // 正好 1 格、正好最大都行
    assert_eq!(ok(&mut g, &mut w, "worldborder set 1").0, -99);
    assert_eq!(ok(&mut g, &mut w, "worldborder set 59999968").0, 59_999_967);
}

/// 场景：马上改大小（反馈里的小数照 Java 的 `String.format`：正好一半时进上去）
#[test]
fn border_numbers_round_half_up() {
    let (mut g, mut w) = start();
    assert_eq!(ok(&mut g, &mut w, "worldborder set 2.25").1, "commands.worldborder.set.immediate(2.3)");
    ok(&mut g, &mut w, "worldborder set 100.5");
    assert_eq!(ok(&mut g, &mut w, "worldborder get"), (101, text("commands.worldborder.get(101)")));
    assert_eq!(ok(&mut g, &mut w, "worldborder center 0.125 0.625").1, "commands.worldborder.center.success(0.13, 0.63)");
    assert_eq!(ok(&mut g, &mut w, "worldborder damage amount 0.125").1, "commands.worldborder.damage.amount.success(0.13)");
}
