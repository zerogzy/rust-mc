//! 场景测试：游戏规则和难度在生物这一侧起作用（openspec 变更 commands-rules，specs/commands-world-rules/spec.md）。
//!
//! 单独成一个程序：全局模组 jar 表和注册表一个进程只能装一次，这里要装自己拼的 jar 和本文件的 `rmc_test_r`。
//!
//! 管需求「关于生物的规则起作用」（`spawn_mobs`、`spawn_monsters`、`mob_drops`、`mob_griefing`）和需求「难度」里
//! 和平难度怪物消失、不生成的部分。每条都先看默认规则下的表现（对照，也是"前提"：这个世界、这个种子下确实会
//! 生成、会掉、会吃），再看改了以后的表现；两遍只差这一条规则。
//!
//! 写法：
//! - 内置的种类都不是怪物分类，所以文件里定义测试模组 `rmc_test_r`（[`TEST_R`]）：注册怪物分类的类型 `ghoul`
//!   （没有目标，站着不动、不打人），再订阅生物生成事件记下（种类, 原因）（[`SPAWNED`]，按线程记）。
//! - `ghoul` 要能自然生成：[`setup`] 拼一个 jar，里面一个 `neoforge:add_spawns` 修改器把它加进主世界各气候带的名单
//!   （权重 140，和温带原有的权重总和 142 差不多，大约一半的群是它；一群 2～3 只），装成全局的 jar 表，再
//!   `modtest::install_test_mods_with(&[&TEST_R])`。没登记生成位置规则，落脚处是草地就能生成（"生成条件都满足"）。
//!   临时目录 `rmc-test-<进程号>-<序号>-rules-mobs-global` 的处理照 scenario_entity_spawns.rs。
//! - 每个测试都先调 [`setup`]（经 [`game`]、[`command_game`]），免得别的测试先把全局注册表按没有 `rmc_test_r` 的样子装上。
//! - 规则经 `Level::game_rules` 改、难度经 `Level::difficulty`（或 `difficulty` 命令）改，生物那边只经
//!   `Level::brief_mobs` 拿到（`Game::mob_ticks` 每刻调；[`natural`] 自己走刻时也每刻调），不直接写 `Mobs::world`。

use glam::{DVec3, IVec3};
use modtest::commandhost::CommandGame;
use modtest::{Game, RulesDir};
use sim::gamerules::{Difficulty, Rule};
use sim::hooks::{ExplosionInteraction, ModDef, MobSpawn, Prio, Registrar, Why};
use sim::level::View;
use sim::mob::types::{AttributeSupplier, Band, EntityClass, EntityTypeBuilder, MobCategory, spawns};
use sim::mob::{Kind, flag, monster};
use sim::place::Edits;
use std::cell::RefCell;
use std::io::Write as _;
use std::sync::OnceLock;

// ---------------- 测试模组 rmc_test_r ----------------

/// 测试模组 `rmc_test_r`（见文件头）。
static TEST_R: ModDef = ModDef { id: "rmc_test_r", deps: &[], init: init_r };

/// 怪物分类的测试生物的全名。
const GHOUL: &str = "rmc_test_r:ghoul";

thread_local! {
    /// 本线程里触发过的生物生成事件：(种类, 原因)。
    static SPAWNED: RefCell<Vec<(Kind, Why)>> = const { RefCell::new(Vec::new()) };
}

fn init_r(r: &mut Registrar) {
    let ghoul = r.entity_type("ghoul", EntityTypeBuilder::of(EntityClass::monster(), MobCategory::Monster).sized(0.6, 1.8));
    r.entity_attributes(ghoul, AttributeSupplier::monster());
    // 会主动打人、又不是怪物分类的（「和平时不打玩家」用）
    modtest::testwild::wolf(r);
    r.on::<MobSpawn>(Prio::Normal, |ev, _| SPAWNED.with(|l| l.borrow_mut().push((ev.kind, ev.why))));
}

const TOML: &str = "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\nlicense=\"rmc test\"\n\n[[mods]]\nmodId=\"rmc_test_r\"\nversion=\"1.0\"\n";

/// 修改器：给主世界的群系加 `ghoul`，权重 140、一群 2～3 只（26.3 的写法）。
const MODIFIER: &str = r##"{
    "type": "neoforge:add_spawns",
    "biomes": "#minecraft:is_overworld",
    "spawners": {"type": "rmc_test_r:ghoul", "weight": 140, "count": {"type": "minecraft:uniform", "min_inclusive": 2, "max_inclusive": 3}}
}"##;

/// 每个测试先调：拼全局用的 jar、装成全局 jar 表，再装 `rmc_test_a`、`rmc_test_b`、`rmc_test_r`。一个进程只做一次。
fn setup() {
    static DONE: OnceLock<()> = OnceLock::new();
    DONE.get_or_init(|| {
        // 先清掉以前几次运行留下的（那些进程已经结束，jar 不再开着；还开着的删不掉，不影响）
        if let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("rmc-test-") && name.ends_with("-rules-mobs-global") {
                    let _ = std::fs::remove_dir_all(e.path());
                }
            }
        }
        let dir = std::env::temp_dir().join(format!("rmc-test-{}-0-rules-mobs-global", std::process::id()));
        std::fs::create_dir_all(&dir).expect("建临时目录");
        let path = dir.join("rmc-test-r.jar");
        let f = std::fs::File::create(&path).unwrap_or_else(|e| panic!("建 {} 失败：{e}", path.display()));
        let mut z = zip::ZipWriter::new(f);
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, body) in [("META-INF/neoforge.mods.toml", TOML), ("data/rmc_test_r/neoforge/biome_modifier/ghouls.json", MODIFIER)] {
            z.start_file(name, opt).expect("写 zip 条目");
            z.write_all(body.as_bytes()).expect("写 zip 条目");
        }
        z.finish().expect("写完 zip");
        let j = modjar::Jars::scan(&dir).unwrap_or_else(|e| panic!("扫测试 jar 失败：{e}"));
        assert!(j.by_mod("rmc_test_r").is_some(), "应认出测试模组 rmc_test_r 的 jar");
        modjar::install(j).expect("装全局模组 jar 表");
        modtest::install_test_mods_with(&[&TEST_R]);
        // 数据文件已经在建注册表时读完；删不掉就留到下一次运行时清
        let _ = std::fs::remove_dir_all(&dir);
    });
}

/// 怪物分类的测试生物的种类；顺带断言分类（输入形态）。
fn ghoul() -> Kind {
    setup();
    let k = Kind::named(GHOUL).expect("rmc_test_r:ghoul 已注册");
    assert!(monster(k), "前提：rmc_test_r:ghoul 是怪物分类");
    assert!(!monster(Kind::Cow) && !monster(Kind::Sheep), "前提：牛、羊不是怪物分类");
    k
}

/// 用 `rmc_test_r` 建一局（种子 1），规则目录是临时的。`grass` = 地面是草地（y = 63 草方块，动物自然生成要站在草上）。
fn game(grass: bool) -> (Game, RulesDir) {
    setup();
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_R], rules.path()).expect("用 rmc_test_r 建一局");
    g.world.grass = grass;
    (g, rules)
}

/// 带命令的一局（石头地面，不会自然生成）。
fn command_game() -> CommandGame {
    setup();
    CommandGame::new()
}

/// 把一条布尔规则关掉，先断言它默认开着。
fn turn_off(g: &mut Game, r: Rule) {
    assert!(g.lv.game_rules.on(r), "前提：规则 {} 默认是 true", r.def().id);
    assert!(g.lv.game_rules.set(r, 0), "规则 {} 应能改成 false", r.def().id);
    assert!(!g.lv.game_rules.on(r));
}

/// 生物走 `n` 刻（`Game::mob_ticks`），每刻把生物要改的方块写回测试世界（像 client）。返回改过的格子和改成了什么。
fn run(g: &mut Game, n: u32) -> Vec<(IVec3, world::BlockId)> {
    let mut changed = Vec::new();
    for _ in 0..n {
        g.mob_ticks(1);
        for (p, b) in std::mem::take(&mut g.mobs.out.blocks) {
            g.world.set(IVec3::from(p), b);
            changed.push((IVec3::from(p), b));
        }
    }
    changed
}

// ---------------- 自然生成 ----------------

/// 规格的数字：过 800 刻。
const TICKS: u32 = 800;

/// 玩家站着不动，在新的一片草地上走 `TICKS` 刻真实的自然生成（`Mobs::tick` → `populate`），返回这段时间里原因是
/// "自然生成"的生成事件的种类。像 `Game::mob_ticks`：每刻先 `brief_mobs`；只是半径用 8（`mob_ticks` 固定是 4）：
/// 约 200 个新区块、一成有一群，另外少于 24 只时每 400 刻在远处补一群（半径不到 5 不补），两条路都走到。
fn natural(g: &mut Game) -> Vec<Kind> {
    assert_eq!(Band::of(&g.world.climate(0, 0), g.world.roof(0, 0)), Band::Temperate, "前提：测试世界是温带");
    assert_eq!(world::blocks::reg().block(View::block(&g.world, IVec3::new(0, 63, 0))).name, "grass_block", "前提：地面是草方块");
    assert!(g.mobs.list.is_empty(), "前提：开始时没有生物");
    SPAWNED.with(|l| l.borrow_mut().clear());
    let mut env = g.env();
    env.radius = 8;
    for _ in 0..TICKS {
        g.lv.brief_mobs(&mut g.mobs);
        g.mobs.tick(&g.world, &env);
    }
    SPAWNED.with(|l| l.borrow().iter().filter(|s| s.1 == Why::Natural).map(|s| s.0).collect())
}

/// 自然生成的种类分成（怪物几只, 别的几只）。
fn split(kinds: &[Kind]) -> (usize, usize) {
    let m = kinds.iter().filter(|k| monster(**k)).count();
    (m, kinds.len() - m)
}

/// 前提：全局的自然生成名单里温带有 `ghoul`。
fn assert_ghoul_listed(ghoul: Kind) {
    let t = spawns().expect("前提：修改器加了生成项，应装上了自然生成名单");
    assert!(t.list(Band::Temperate).contains(&(ghoul, 140)), "前提：温带的名单里有 ghoul 权重 140，实际 {:?}", t.list(Band::Temperate));
}

/// 在 (8, 8) 附近直接放一群 `ghoul`（`Mobs::spawn_group`，自然生成的入口），返回生出来几只。先走一刻让规则抄过去。
fn spawn_ghoul_group(g: &mut Game, ghoul: Kind) -> usize {
    g.mob_ticks(1);
    let before = g.mobs.list.iter().filter(|m| m.kind == ghoul).count();
    let env = g.env();
    g.mobs.spawn_group(&g.world, ghoul, 8, 8, &env);
    g.mobs.list.iter().filter(|m| m.kind == ghoul).count() - before
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / 场景：不生成生物
#[test]
fn spawn_mobs_off_spawns_nothing() {
    let ghoul = ghoul();
    assert_ghoul_listed(ghoul);
    // 对照：默认规则下，这片新区块 800 刻里有自然生成的生物
    let (mut g, _rules) = game(true);
    assert!(g.lv.game_rules.on(Rule::SPAWN_MOBS), "前提：spawn_mobs 默认是 true");
    let kinds = natural(&mut g);
    assert!(!kinds.is_empty(), "前提：默认规则下 800 刻里应有自然生成的生物，结果一只也没有");
    assert!(!g.mobs.list.is_empty(), "前提：默认规则下 800 刻后世界里有生物");

    // spawn_mobs = false：同样的种子、世界、玩家位置，一只也不生成（动物、怪物都算）
    let (mut g, _rules) = game(true);
    turn_off(&mut g, Rule::SPAWN_MOBS);
    let kinds = natural(&mut g);
    assert!(kinds.is_empty(), "spawn_mobs 是 false 时不应有自然生成的生物，实际生成了 {kinds:?}");
    assert!(g.mobs.list.is_empty(), "spawn_mobs 是 false 时 800 刻后世界里不应有生物，实际 {:?}", g.mobs.list.iter().map(|m| m.kind).collect::<Vec<_>>());
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / 场景：不生成怪物
#[test]
fn spawn_monsters_off_spawns_animals_only() {
    let ghoul = ghoul();
    assert_ghoul_listed(ghoul);
    // 对照：默认规则下怪物和动物都生成（"它的生成条件都满足"）
    let (mut g, _rules) = game(true);
    assert!(g.lv.game_rules.on(Rule::SPAWN_MONSTERS), "前提：spawn_monsters 默认是 true");
    let kinds = natural(&mut g);
    let (monsters, animals) = split(&kinds);
    assert!(monsters > 0, "前提：默认规则下 800 刻里应自然生成 ghoul，实际生成的是 {kinds:?}");
    assert!(animals > 0, "前提：默认规则下 800 刻里应自然生成动物，实际生成的是 {kinds:?}");
    assert!(g.mobs.list.iter().any(|m| m.kind == ghoul), "前提：默认规则下 800 刻后世界里有 ghoul");

    // spawn_monsters = false：没有怪物，动物照常
    let (mut g, _rules) = game(true);
    turn_off(&mut g, Rule::SPAWN_MONSTERS);
    let kinds = natural(&mut g);
    let (monsters, animals) = split(&kinds);
    assert_eq!(monsters, 0, "spawn_monsters 是 false 时不应生成怪物分类的生物，实际生成的是 {kinds:?}");
    assert!(animals > 0, "spawn_monsters 是 false 时动物应照常生成，实际生成的是 {kinds:?}");
    assert!(!g.mobs.list.iter().any(|m| monster(m.kind)), "spawn_monsters 是 false 时 800 刻后世界里不应有怪物");
    assert!(g.mobs.list.iter().any(|m| !monster(m.kind)), "spawn_monsters 是 false 时 800 刻后世界里应有动物");
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / 场景：不生成怪物
/// 直接走"放一群"这一步：同一个位置，默认放得出一群，关了以后一只也放不出。
#[test]
fn spawn_monsters_off_blocks_a_group() {
    let ghoul = ghoul();
    let (mut g, _rules) = game(true);
    // 别的自然生成关掉不了（关 spawn_mobs 会连怪物一起挡住），所以只数 ghoul
    let n = spawn_ghoul_group(&mut g, ghoul);
    assert!((2..=3).contains(&n), "前提：默认规则下这里放得出一群 ghoul（2～3 只），实际 {n} 只");

    let (mut g, _rules) = game(true);
    turn_off(&mut g, Rule::SPAWN_MONSTERS);
    let n = spawn_ghoul_group(&mut g, ghoul);
    assert_eq!(n, 0, "spawn_monsters 是 false 时不应放出 ghoul");

    // spawn_mobs 关着时怪物也不生成（原版 `ServerLevel.isSpawningMonsters` 要两条都开着）
    let (mut g, _rules) = game(true);
    turn_off(&mut g, Rule::SPAWN_MOBS);
    let n = spawn_ghoul_group(&mut g, ghoul);
    assert_eq!(n, 0, "spawn_mobs 是 false 时不应放出 ghoul");
}

// ---------------- 和平难度 ----------------

/// 能力 commands-world-rules / 需求：难度 / "和平时怪物分类的生物不生成"
#[test]
fn peaceful_spawns_no_monsters() {
    let ghoul = ghoul();
    assert_ghoul_listed(ghoul);
    // 对照：普通难度下怪物会生成
    let (mut g, _rules) = game(true);
    assert_eq!(g.lv.difficulty, Difficulty::Normal, "前提：新世界是普通难度");
    let kinds = natural(&mut g);
    assert!(split(&kinds).0 > 0, "前提：普通难度下 800 刻里应自然生成 ghoul，实际生成的是 {kinds:?}");

    // 和平：没有怪物，动物照常
    let (mut g, _rules) = game(true);
    g.lv.difficulty = Difficulty::Peaceful;
    let kinds = natural(&mut g);
    let (monsters, animals) = split(&kinds);
    assert_eq!(monsters, 0, "和平难度下不应生成怪物分类的生物，实际生成的是 {kinds:?}");
    assert!(animals > 0, "和平难度下动物应照常生成，实际生成的是 {kinds:?}");
    assert!(!g.mobs.list.iter().any(|m| monster(m.kind)), "和平难度下 800 刻后世界里不应有怪物");

    // 直接放一群也放不出
    let (mut g, _rules) = game(true);
    g.lv.difficulty = Difficulty::Peaceful;
    assert_eq!(spawn_ghoul_group(&mut g, ghoul), 0, "和平难度下不应放出 ghoul");
    // 简单、困难照常
    for d in [Difficulty::Easy, Difficulty::Hard] {
        let (mut g, _rules) = game(true);
        g.lv.difficulty = d;
        let n = spawn_ghoul_group(&mut g, ghoul);
        assert!((2..=3).contains(&n), "{d:?} 难度下应放得出一群 ghoul（2～3 只），实际 {n} 只");
    }
}

/// 世界里放一只自然来的 ghoul、一只刷怪蛋放的 ghoul（不会自己消失的）和一头牛，执行 `line`，过 2 刻。
/// 返回 (自然来的 ghoul 还在, 刷怪蛋的 ghoul 还在, 牛还在)。
fn after_difficulty(line: &str) -> (bool, bool, bool) {
    let ghoul = ghoul();
    let mut c = command_game();
    let g = &mut c.host.game;
    assert_eq!(g.lv.difficulty, Difficulty::Normal, "前提：新世界是普通难度");
    let wild = g.mobs.spawn(ghoul, DVec3::new(4.5, 64.0, 4.5), false, false);
    let egg = g.spawn_egg(ghoul, DVec3::new(-4.5, 64.0, 4.5)).expect("刷怪蛋放得出 ghoul");
    let cow = g.mobs.spawn(Kind::Cow, DVec3::new(4.5, 64.0, -4.5), false, false);
    // 先过几刻：普通难度下都在
    g.mob_ticks(5);
    for (id, what) in [(wild, "自然来的 ghoul"), (egg, "刷怪蛋的 ghoul"), (cow, "牛")] {
        assert!(g.mobs.get(id).is_some_and(|m| m.alive()), "前提：普通难度下过 5 刻，{what}还在");
    }
    let o = c.run(line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    let g = &mut c.host.game;
    g.mob_ticks(2);
    (g.mobs.get(wild).is_some(), g.mobs.get(egg).is_some(), g.mobs.get(cow).is_some_and(|m| m.alive()))
}

/// 能力 commands-world-rules / 需求：难度 / 场景：和平时怪物消失
#[test]
fn peaceful_removes_monsters() {
    // 对照：改成别的难度，怪物不消失
    assert_eq!(after_difficulty("difficulty easy"), (true, true, true), "对照：改成简单难度过 2 刻，怪物和牛都还在");
    assert_eq!(after_difficulty("difficulty hard"), (true, true, true), "对照：改成困难难度过 2 刻，怪物和牛都还在");

    let (wild, egg, cow) = after_difficulty("difficulty peaceful");
    assert!(!wild, "和平难度过 2 刻，怪物应没了");
    // 原版 `Mob.checkDespawn`：和平难度的判断在"不会自己消失"之前，刷怪蛋放的也没了
    assert!(!egg, "和平难度过 2 刻，刷怪蛋放的怪物也应没了");
    assert!(cow, "和平难度过 2 刻，牛应还在");
}

// ---------------- mob_drops ----------------

/// 放一头牛，过 1 刻（规则抄给生物），玩家杀死它，返回掉出来的东西的名字。
fn kill_cow(g: &mut Game) -> Vec<&'static str> {
    let id = g.spawn_egg(Kind::Cow, DVec3::new(3.5, 64.0, 3.5)).expect("刷怪蛋放得出牛");
    g.mob_ticks(1);
    assert!(g.mobs.get(id).is_some_and(|m| m.alive() && !m.baby()), "前提：有一头活着的成年牛");
    let drops = g.kill(id, true);
    assert!(g.mobs.get(id).is_some_and(|m| !m.alive()), "牛应被杀死了");
    drops.iter().map(|s| s.name()).collect()
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / 场景：生物不掉东西
#[test]
fn mob_drops_off_drops_nothing() {
    // 对照：默认规则下牛掉牛肉（1～3 块，一定有）
    let (mut g, _rules) = game(false);
    assert!(g.lv.game_rules.on(Rule::MOB_DROPS), "前提：mob_drops 默认是 true");
    let drops = kill_cow(&mut g);
    assert!(drops.contains(&"beef"), "前提：默认规则下杀死一头牛掉牛肉，实际掉了 {drops:?}");

    let (mut g, _rules) = game(false);
    turn_off(&mut g, Rule::MOB_DROPS);
    let drops = kill_cow(&mut g);
    assert!(drops.is_empty(), "mob_drops 是 false 时杀死一头牛不应掉东西，实际掉了 {drops:?}");
}

// ---------------- mob_griefing：羊吃草 ----------------

/// 只留一只剪了毛的羊（自然生成关掉），在草地上待 6000 刻。返回 (变成泥土的草方块有几格, 羊的毛长回来了没有)。
fn sheep_grazes(griefing: bool) -> (usize, bool) {
    let (mut g, _rules) = game(true);
    // 两遍都关掉自然生成：只看这一只羊
    turn_off(&mut g, Rule::SPAWN_MOBS);
    if !griefing {
        turn_off(&mut g, Rule::MOB_GRIEFING);
    } else {
        assert!(g.lv.game_rules.on(Rule::MOB_GRIEFING), "前提：mob_griefing 默认是 true");
    }
    let id = g.spawn_egg(Kind::Sheep, DVec3::new(3.5, 64.0, 3.5)).expect("刷怪蛋放得出羊");
    let i = g.mobs.find(id).expect("羊在");
    g.mobs.list[i].set(flag::SHEARED, true);
    let (grass, dirt) = (modtest::block("grass_block"), modtest::block("dirt"));
    assert_eq!(View::block(&g.world, IVec3::new(3, 63, 3)), grass, "前提：羊脚下是草方块");
    let changed = run(&mut g, 6000);
    let sheep = g.mobs.get(id).expect("6000 刻后羊还在");
    assert!(sheep.alive(), "6000 刻后羊还活着");
    assert_eq!(g.mobs.list.len(), 1, "世界里只有这一只羊");
    // 羊走到过的地方：离出生点 64 格以内的地表
    let at = sheep.pos.floor().as_ivec3();
    let mut eaten = 0;
    for dz in -64..=64 {
        for dx in -64..=64 {
            let b = View::block(&g.world, IVec3::new(3 + dx, 63, 3 + dz));
            assert!(b == grass || b == dirt, "地表只应是草方块或泥土，({}, 63, {}) 是 {}", 3 + dx, 3 + dz, world::blocks::reg().block(b).name);
            eaten += (b == dirt) as usize;
        }
    }
    assert!((at.x - 3).abs() <= 64 && (at.z - 3).abs() <= 64, "羊没走出数的范围，在 {at}");
    assert_eq!(eaten, changed.iter().filter(|c| c.1 == dirt).map(|c| c.0).collect::<std::collections::HashSet<_>>().len(), "数到的泥土和生物改的格子对得上");
    (eaten, !sheep.has(flag::SHEARED))
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / 场景：羊不吃掉草
#[test]
fn mob_griefing_off_sheep_leaves_grass() {
    // 对照：默认规则下有草方块变成泥土，羊吃到了草、毛长回来
    let (eaten, regrown) = sheep_grazes(true);
    assert!(eaten > 0, "前提：默认规则下羊在草地上待 6000 刻，应有草方块变成泥土");
    assert!(regrown, "前提：默认规则下羊吃到了草，剪掉的毛长回来了");

    let (eaten, regrown) = sheep_grazes(false);
    assert_eq!(eaten, 0, "mob_griefing 是 false 时不应有草方块变成泥土");
    // 原版 `EatBlockGoal`：规则关着时草不变，`mob.ate()` 照样调，毛照样长回来
    assert!(regrown, "mob_griefing 是 false 时羊照样算吃到了草，剪掉的毛应长回来");
}

// ---------------- mob_griefing：生物的爆炸 ----------------

/// 在石头中间 (0.5, 56.5, 0.5) 炸一次（威力 3），返回被炸掉的石头有几格。
fn blast(g: &mut Game, interaction: ExplosionInteraction) -> usize {
    let c = DVec3::new(0.5, 56.5, 0.5);
    for d in [IVec3::ZERO, IVec3::X * 3, IVec3::Y * 3, IVec3::Z * 3, IVec3::NEG_Y * 3] {
        assert_eq!(View::block(&g.world, c.floor().as_ivec3() + d), world::STONE, "前提：爆炸中心周围是石头");
    }
    let list = {
        let mut e = Edits::new(&g.world, &mut g.lv);
        e.explode_with(c, 3.0, 4.0, interaction, 0);
        e.flush();
        e.finish()
    };
    list.iter().filter(|(p, b)| *b == world::AIR && View::block(&g.world, IVec3::from(*p)) == world::STONE).count()
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / 场景：生物的爆炸不炸方块
#[test]
fn mob_griefing_off_mob_explosion_keeps_blocks() {
    // 对照：默认规则下生物的爆炸炸掉石头
    let (mut g, _rules) = game(false);
    assert!(g.lv.game_rules.on(Rule::MOB_GRIEFING), "前提：mob_griefing 默认是 true");
    let n = blast(&mut g, ExplosionInteraction::Mob);
    assert!(n > 0, "前提：默认规则下来源是生物的爆炸在石头中间炸开，应炸掉方块");

    let (mut g, _rules) = game(false);
    turn_off(&mut g, Rule::MOB_GRIEFING);
    let n = blast(&mut g, ExplosionInteraction::Mob);
    assert_eq!(n, 0, "mob_griefing 是 false 时来源是生物的爆炸不应炸掉方块，实际炸掉 {n} 格");
    // 对照：这条规则只管生物的爆炸，TNT、方块的爆炸照样炸
    let n = blast(&mut g, ExplosionInteraction::Tnt);
    assert!(n > 0, "mob_griefing 是 false 时 TNT 的爆炸照样炸掉方块");
    let (mut g, _rules) = game(false);
    turn_off(&mut g, Rule::MOB_GRIEFING);
    let n = blast(&mut g, ExplosionInteraction::Block);
    assert!(n > 0, "mob_griefing 是 false 时方块的爆炸照样炸掉方块");
}

// ---------------- mob_griefing：老鼠、麻雀、狐狸 ----------------

/// 只留要看的那只（自然生成关掉），玩家站远一点（30 格外，不吓着它们）。
fn pest_game(griefing: bool) -> (Game, RulesDir) {
    let (mut g, rules) = game(true);
    turn_off(&mut g, Rule::SPAWN_MOBS);
    if !griefing {
        turn_off(&mut g, Rule::MOB_GRIEFING);
    } else {
        assert!(g.lv.game_rules.on(Rule::MOB_GRIEFING), "前提：mob_griefing 默认是 true");
    }
    g.player.pos = DVec3::new(30.5, 64.0, 0.5);
    (g, rules)
}

/// 一只老鼠、5 格外一个有它想吃的东西的箱子，过 900 刻。返回被翻过的箱子。
fn rat_and_chest(griefing: bool) -> Vec<IVec3> {
    let (mut g, _rules) = pest_game(griefing);
    let chest = IVec3::new(0, 64, 0);
    g.world.set(chest, modtest::block("chest"));
    // 像 client 隔一阵填的：这个箱子里有老鼠想吃的
    g.mobs.stores.push(chest);
    let rat = g.mobs.spawn(Kind::Rat, DVec3::new(5.5, 64.0, 3.5), false, false);
    run(&mut g, 900);
    assert!(g.mobs.get(rat).is_some_and(|m| m.alive()), "900 刻后老鼠还在");
    assert_eq!(world::blocks::reg().block(View::block(&g.world, chest)).name, "chest", "箱子还在");
    std::mem::take(&mut g.mobs.out.pilfer)
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / "老鼠不翻箱子"
#[test]
fn mob_griefing_off_rat_leaves_chest() {
    let chest = IVec3::new(0, 64, 0);
    assert_eq!(rat_and_chest(true), [chest], "前提：默认规则下老鼠 900 刻里翻了这个箱子");
    assert_eq!(rat_and_chest(false), [], "mob_griefing 是 false 时老鼠不应翻箱子");
}

/// 一只麻雀、几格外三格熟了的小麦（长在耕地上），过 1500 刻。返回还是原样（age 7）的小麦有几格。
fn sparrow_and_wheat(griefing: bool) -> usize {
    let (mut g, _rules) = pest_game(griefing);
    let r = world::blocks::reg();
    let ripe = r.with(modtest::block("wheat"), "age", "7");
    assert_ne!(ripe, modtest::block("wheat"), "前提：熟了的小麦和刚种的不是一个状态");
    for x in 0..3 {
        g.world.set(IVec3::new(x, 63, 0), modtest::block("farmland"));
        g.world.set(IVec3::new(x, 64, 0), ripe);
    }
    assert!(!g.env().night(), "前提：是白天（麻雀夜里不啄）");
    let bird = g.mobs.spawn(Kind::Sparrow, DVec3::new(8.5, 64.0, 3.5), false, false);
    let changed = run(&mut g, 1500);
    assert!(g.mobs.get(bird).is_some_and(|m| m.alive()), "1500 刻后麻雀还在");
    let kept = (0..3).filter(|&x| View::block(&g.world, IVec3::new(x, 64, 0)) == ripe).count();
    if !griefing {
        assert!(changed.is_empty(), "mob_griefing 是 false 时麻雀不应改任何方块，实际改了 {changed:?}");
    }
    kept
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / "动物不吃庄稼"
#[test]
fn mob_griefing_off_sparrow_leaves_wheat() {
    let kept = sparrow_and_wheat(true);
    assert!(kept < 3, "前提：默认规则下麻雀 1500 刻里啄了熟了的小麦，结果三格都没动");
    assert_eq!(sparrow_and_wheat(false), 3, "mob_griefing 是 false 时三格小麦都应是原样");
}

/// 一只老鼠、几格外三格熟了的胡萝卜，过 900 刻。返回还在的胡萝卜有几格。
fn rat_and_carrots(griefing: bool) -> usize {
    let (mut g, _rules) = pest_game(griefing);
    let r = world::blocks::reg();
    let ripe = r.with(modtest::block("carrots"), "age", "7");
    assert_ne!(ripe, modtest::block("carrots"), "前提：熟了的胡萝卜和刚种的不是一个状态");
    for x in 0..3 {
        g.world.set(IVec3::new(x, 63, 0), modtest::block("farmland"));
        g.world.set(IVec3::new(x, 64, 0), ripe);
    }
    let rat = g.mobs.spawn(Kind::Rat, DVec3::new(5.5, 64.0, 3.5), false, false);
    let changed = run(&mut g, 900);
    assert!(g.mobs.get(rat).is_some_and(|m| m.alive()), "900 刻后老鼠还在");
    if !griefing {
        assert!(changed.is_empty(), "mob_griefing 是 false 时老鼠不应改任何方块，实际改了 {changed:?}");
    }
    (0..3).filter(|&x| View::block(&g.world, IVec3::new(x, 64, 0)) == ripe).count()
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / "动物不吃庄稼"
#[test]
fn mob_griefing_off_rat_leaves_crops() {
    let kept = rat_and_carrots(true);
    assert!(kept < 3, "前提：默认规则下老鼠 900 刻里啃掉了熟了的胡萝卜，结果三格都还在");
    assert_eq!(rat_and_carrots(false), 3, "mob_griefing 是 false 时三格胡萝卜都应还在");
}

/// 夜里生存模式的玩家旁边一只野狼，过 200 刻。返回咬了几下。
fn wolf_bites(difficulty: Difficulty) -> usize {
    let (mut g, _rules) = game(true);
    turn_off(&mut g, Rule::SPAWN_MOBS);
    g.prey = true;
    g.lv.difficulty = difficulty;
    g.lv.clock = 15000;
    assert!(g.env().night() && g.env().prey, "前提：是夜里，玩家是生存模式");
    let at = g.player.pos + DVec3::new(2.0, 0.0, 0.0);
    g.mobs.spawn(Kind::named("rmc_test_r:wolf").expect("rmc_test_r:wolf 已注册"), at, false, false);
    g.mob_ticks(200);
    assert_eq!(g.mobs.list.len(), 1, "前提：狼一直在（野狼不是怪物分类，和平时不消失）");
    g.struck.len()
}

/// 能力 commands-world-rules / 需求：难度 / 场景：和平时不打玩家
#[test]
fn peaceful_wolf_leaves_player_alone() {
    assert!(wolf_bites(Difficulty::Normal) > 0, "前提：普通难度下野狼 200 刻里咬了玩家");
    assert_eq!(wolf_bites(Difficulty::Peaceful), 0, "和平难度下野狼不应打玩家");
}

/// 夜里一只狐狸、几格外干草块上一窝蛋，过 300 刻。返回被踩的蛋在哪。
fn fox_and_eggs(griefing: bool) -> Vec<IVec3> {
    let (mut g, _rules) = pest_game(griefing);
    g.lv.clock = 15000;
    assert!(g.env().night(), "前提：是夜里");
    let egg = IVec3::new(4, 65, 1);
    g.world.set(egg - IVec3::Y, modtest::block("hay_block"));
    g.world.set(egg, modtest::block("laid_chicken_egg"));
    let fox = g.mobs.spawn(Kind::Fox, DVec3::new(1.5, 64.0, 6.5), false, false);
    run(&mut g, 300);
    assert!(g.mobs.get(fox).is_some_and(|m| m.alive()), "300 刻后狐狸还在");
    std::mem::take(&mut g.mobs.out.crush)
}

/// 能力 commands-world-rules / 需求：关于生物的规则起作用 / "狐狸不踩蛋"
#[test]
fn mob_griefing_off_fox_leaves_eggs() {
    let egg = IVec3::new(4, 65, 1);
    assert!(fox_and_eggs(true).contains(&egg), "前提：默认规则下狐狸 300 刻里踩了这窝蛋");
    assert_eq!(fox_and_eggs(false), [], "mob_griefing 是 false 时狐狸不应踩蛋");
}
