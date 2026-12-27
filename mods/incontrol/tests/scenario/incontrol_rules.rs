//! 场景测试：incontrol-rules（openspec 变更 mod-event-bus，specs/incontrol-rules/spec.md）。
//!
//! 用 `modtest` 建一局（design.md D13）：每个测试一个临时规则目录 `rmc-test-<进程号>-<序号>-rules`，测完自动删掉。
//! 规格里玩家那边的结果在这一层这样断言：
//! - "物品栏多了钻石"：交出了 `Cmd::Give(钻石)` 或 `Cmd::InventoryAdd { item: 钻石, count, .. }`，数量加起来对得上
//!   （openspec 变更 vanilla-parity 起 give 交 `InventoryAdd`，design.md D6）；
//! - "快捷栏上方提示"：交出了 `Cmd::Message(..)`；
//! - "箱子的界面没打开"：右键方块事件被取消；
//! - "挖掘进度是 0"：左键方块事件被取消，而且方块还在；
//! - "手里数量不变"：放置返回 None（client 只在放下时扣物品）。
//!
//! 命令真的进了物品栏、显示出提示，由 client 层的场景测试负责。

use modapi::{Cmd, MobSpawn, ModDef, Prio, Registrar, Stack, Why};
use modtest::sim::level::View;
use modtest::sim::mob::{Kind, flag};
use modtest::{Game, RulesDir, block, stack};
use modapi::{DVec3, IVec3};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::LazyLock;

/// InControl 的 7 个规则文件。
const FILES: [&str; 7] = ["spawn.json", "loot.json", "breakevents.json", "placeevents.json", "leftclicks.json", "rightclicks.json", "effects.json"];

/// 自然生成用的种子和刻数。动物种类按种子随机，种子 1 附近只出猪和羊；生成名单一改，哪个种子出牛就跟着变，
/// 所以不写死：从 1 往后找第一个不加规则时 100 刻里放出至少 4 头牛（一群）的。
/// 各测试里的对照组（`control_cows_spawn` 或记录器）证明同样设置下确实会生成牛，免得"不生成牛"空过。
static SPAWN_SEED: LazyLock<u64> = LazyLock::new(|| {
    (1..80)
        .find(|&seed| {
            let (_d, mut g) = game_seed(&[], seed);
            natural(&mut g);
            cows(&g) >= 4
        })
        .expect("种子 1..80 里总有一个会在草地上自然生成一群牛")
});
const SPAWN_TICKS: u32 = 100;

/// 建一局：规则目录里先把 7 个文件都写成 `[]`，再写 `files` 里给的。返回的目录要留着，drop 时会删掉。
fn game(files: &[(&str, &str)]) -> (RulesDir, Game) {
    game_seed(files, 1)
}

/// 同 [`game`]，指定种子（自然生成的测试用 [`SPAWN_SEED`]）。
fn game_seed(files: &[(&str, &str)], seed: u64) -> (RulesDir, Game) {
    let d = RulesDir::new();
    for f in FILES {
        d.write(f, "[]");
    }
    for (name, json) in files {
        d.write(name, json);
    }
    let g = Game::with_seed(&[&incontrol::MOD], d.path(), seed).expect("InControl 应通过启动检查");
    (d, g)
}

/// 命令里给了几个 `name`：`Give` 按 `Stack.count` 算，`InventoryAdd` 按 `count` 算（`item.count` 不看，design.md D4）。
/// `InventoryAdd` 放不全时才执行的 `or_else` 不算。
fn gives(cmds: &[Cmd], name: &str) -> u32 {
    cmds.iter()
        .map(|c| match c {
            Cmd::Give(s) if s.name() == name => s.count as u32,
            Cmd::InventoryAdd { item, count, .. } if item.name() == name => (*count).max(0) as u32,
            _ => 0,
        })
        .sum()
}

/// 命令里（连同 `InventoryAdd` 的 `or_else`）在玩家身上生成的 `name` 掉落物一共几个。
fn spawned(cmds: &[Cmd], name: &str) -> u32 {
    cmds.iter()
        .map(|c| match c {
            Cmd::SpawnAtPlayer { item, count, .. } if item.name() == name => (*count).max(0) as u32,
            Cmd::InventoryAdd { or_else, .. } => spawned(or_else, name),
            _ => 0,
        })
        .sum()
}

/// 命令里的提示。
fn messages(cmds: &[Cmd]) -> Vec<String> {
    cmds.iter().filter_map(|c| if let Cmd::Message(m) = c { Some(m.clone()) } else { None }).collect()
}

/// 名字 → 总个数。
fn tally(list: &[Stack]) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    for s in list {
        *m.entry(s.name()).or_insert(0) += s.count as u32;
    }
    m
}

fn name_at(g: &Game, p: IVec3) -> &'static str {
    modapi::reg().block(g.world.block(p)).name
}

/// 在 `p` 放一块 `name`，让玩家挖它。返回挖之后那一格是不是空气（被挖掉了）。
fn dig_one(g: &mut Game, p: IVec3, name: &str) -> bool {
    g.world.set(p, block(name));
    g.dig(p);
    name_at(g, p) == "air"
}

/// 活着的牛有几头。
fn cows(g: &Game) -> usize {
    g.mobs.list.iter().filter(|m| m.kind == Kind::Cow && m.alive()).count()
}

/// 地面换成草地，跑 `SPAWN_TICKS` 刻自然生成。
fn natural(g: &mut Game) {
    g.world.grass = true;
    g.mob_ticks(SPAWN_TICKS);
}

/// 对照组：同样的种子、同样的设置，规则都是 `[]` 时自然生成会放出牛。
fn control_cows_spawn() {
    let (_d, mut g) = game_seed(&[], *SPAWN_SEED);
    natural(&mut g);
    assert!(cows(&g) > 0, "对照：不加规则时 {SPAWN_TICKS} 刻里草地上应自然生成牛");
}

const DIRT_AT: IVec3 = IVec3::new(2, 64, 2);

// ---------------- 规则文件 ----------------

// incontrol-rules / 规则文件 / 没有目录时建好空文件
#[test]
fn missing_dir_creates_empty_files() {
    let d = RulesDir::new();
    std::fs::remove_dir_all(d.path()).unwrap();
    assert!(!d.path().exists());
    Game::new(&[&incontrol::MOD], d.path()).expect("目录不存在时 InControl 也应能启动");
    assert!(d.path().is_dir(), "规则目录应建好了");
    let mut names: Vec<String> = std::fs::read_dir(d.path()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    let mut want: Vec<String> = FILES.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(names, want, "目录里应正好有这 7 个文件");
    for f in FILES {
        let s = std::fs::read_to_string(d.path().join(f)).unwrap();
        let v: serde_json::Value = serde_json::from_str(&s).unwrap_or_else(|e| panic!("{f} 应是合法 json：{e}"));
        assert_eq!(v, serde_json::json!([]), "{f} 应解析成空数组");
    }
}

// incontrol-rules / 规则文件 / 空规则什么也不做
#[test]
fn empty_rules_do_nothing() {
    let (_d, mut g) = game(&[]);
    g.world.set(DIRT_AT, block("dirt"));
    assert!(g.dig(DIRT_AT), "泥土应挖掉");
    assert_eq!(name_at(&g, DIRT_AT), "air");
    assert_eq!(tally(&g.drops()), BTreeMap::from([("dirt", 1)]), "应掉出 1 个泥土");
    assert!(g.take_cmds().is_empty(), "玩家物品栏不应有变化（不应交出玩家命令）");
}

// ---------------- 写错的规则不生效，其他照常 ----------------

// incontrol-rules / 写错的规则不生效，其他照常 / 一条写错
#[test]
fn one_bad_rule_skipped() {
    let json = r#"[{"biome": "minecraft:plains", "result": "deny"}, {"block": "minecraft:dirt", "result": "deny"}]"#;
    let (d, mut g) = game(&[("breakevents.json", json)]);
    let (_, msgs) = incontrol::rules::load(d.path());
    assert!(
        msgs.iter().any(|m| m.contains("breakevents.json") && m.contains("第 1 条")),
        "打印的内容里应含有 breakevents.json 和第 1 条：{msgs:?}"
    );
    assert!(!dig_one(&mut g, DIRT_AT, "dirt"), "泥土应挖不掉（第 2 条生效）");
}

// incontrol-rules / 写错的规则不生效，其他照常 / 整个文件写坏
#[test]
fn broken_file_skipped() {
    let (d, mut g) = game(&[("placeevents.json", "{not json")]);
    let (_, msgs) = incontrol::rules::load(d.path());
    assert!(msgs.iter().any(|m| m.contains("placeevents.json")), "打印的内容里应含有 placeevents.json：{msgs:?}");
    let on = IVec3::new(3, 63, 3);
    let r = g.place(block("dirt"), on);
    assert!(r.is_some(), "玩家应能正常放方块");
    assert_eq!(name_at(&g, on + IVec3::Y), "dirt");
}

// ---------------- 文件和事件的对应 ----------------

// incontrol-rules / 文件和事件的对应 / 刷怪蛋不受生成规则管
#[test]
fn spawn_egg_not_affected() {
    control_cows_spawn();
    let (_d, mut g) = game_seed(&[("spawn.json", r#"[{"mob": "minecraft:cow", "result": "deny"}]"#)], *SPAWN_SEED);
    natural(&mut g);
    assert_eq!(cows(&g), 0, "自然生成不应再生成牛");
    g.held = Some(stack("cow_spawn_egg", 1));
    let id = g.spawn_egg(Kind::Cow, DVec3::new(0.5, 64.0, 3.5)).expect("刷怪蛋应照样能放出牛");
    let i = g.mobs.find(id).expect("找得到放出来的牛");
    assert_eq!(g.mobs.list[i].kind, Kind::Cow);
    assert_eq!(cows(&g), 1);
}

// ---------------- 玩家操作类规则只取第一条对上的 ----------------

const AXE_RULE: &str = r##"[{"block": "#minecraft:logs", "helditem": "minecraft:diamond_axe", "result": "deny", "message": "不许砍"}]"##;

// incontrol-rules / 玩家操作类规则只取第一条对上的 / 拒绝并提示
#[test]
fn deny_with_message() {
    let (_d, mut g) = game(&[("breakevents.json", AXE_RULE)]);
    g.held = Some(stack("diamond_axe", 1));
    let p = IVec3::new(1, 64, 1);
    g.world.set(p, block("oak_log"));
    assert!(!g.dig(p), "挖原木应被取消");
    assert_eq!(name_at(&g, p), "oak_log", "原木应还在");
    let cmds = g.take_cmds();
    assert_eq!(messages(&cmds), vec!["不许砍".to_string()], "应提示\"不许砍\"：{cmds:?}");
}

// incontrol-rules / 玩家操作类规则只取第一条对上的 / 条件不满足照常
#[test]
fn condition_not_met_normal() {
    let (_d, mut g) = game(&[("breakevents.json", AXE_RULE)]);
    g.held = Some(stack("iron_axe", 1));
    let p = IVec3::new(1, 64, 1);
    g.world.set(p, block("oak_log"));
    assert!(g.dig(p), "原木应被挖掉");
    assert_eq!(name_at(&g, p), "air");
    assert_eq!(tally(&g.drops()), BTreeMap::from([("oak_log", 1)]), "应掉出 1 个橡木原木");
    let cmds = g.take_cmds();
    assert!(messages(&cmds).is_empty(), "不应有提示：{cmds:?}");
}

// incontrol-rules / 玩家操作类规则只取第一条对上的 / 只用第一条
#[test]
fn only_first_rule() {
    let json = r#"[{"block": "minecraft:dirt", "result": "allow", "give": "minecraft:diamond"}, {"block": "minecraft:dirt", "result": "deny"}]"#;
    let (_d, mut g) = game(&[("breakevents.json", json)]);
    assert!(dig_one(&mut g, DIRT_AT, "dirt"), "泥土应被挖掉");
    let cmds = g.take_cmds();
    assert_eq!(gives(&cmds, "diamond"), 1, "玩家物品栏应多了 1 个钻石：{cmds:?}");
}

// incontrol-rules / 玩家操作类规则只取第一条对上的 / 拒绝时动作照样执行
#[test]
fn deny_still_runs_actions() {
    let json = r#"[{"block": "minecraft:dirt", "result": "deny", "give": {"item": "minecraft:diamond", "count": 3}}]"#;
    let (_d, mut g) = game(&[("breakevents.json", json)]);
    assert!(!dig_one(&mut g, DIRT_AT, "dirt"), "泥土应还在");
    let cmds = g.take_cmds();
    assert_eq!(gives(&cmds, "diamond"), 3, "玩家物品栏应多了 3 个钻石：{cmds:?}");
}

// incontrol-rules / 玩家操作类规则只取第一条对上的 / 同一格换上的方块被挖掉
#[test]
fn replaced_block_dug() {
    let json = r#"[{"block": "minecraft:dirt", "result": "allow", "setblock": "minecraft:gold_block"}]"#;
    let (_d, mut g) = game(&[("breakevents.json", json)]);
    assert_eq!(g.held, None, "玩家应空手");
    assert!(g.player.mode == modtest::sim::player::GameMode::Survival, "玩家应是生存模式");
    g.world.set(DIRT_AT, block("dirt"));
    assert!(g.dig(DIRT_AT), "泥土应被挖掉");
    assert_eq!(name_at(&g, DIRT_AT), "air", "那一格应是空气");
    assert_eq!(tally(&g.drops()), BTreeMap::from([("dirt", 1)]), "掉出来的应是 1 个泥土，没有金块");
}

// incontrol-rules / 玩家操作类规则只取第一条对上的 / 放置规则
#[test]
fn place_rule() {
    let (_d, mut g) = game(&[("placeevents.json", r#"[{"block": "minecraft:dirt", "result": "deny"}]"#)]);
    let on = IVec3::new(3, 63, 3);
    assert_eq!(g.place(block("dirt"), on), None, "泥土应放不下（返回 None，client 就不扣物品）");
    assert_eq!(name_at(&g, on + IVec3::Y), "air", "泥土应放不下");
    let r = g.place(block("cobblestone"), on);
    assert!(r.is_some(), "圆石应放下了");
    assert_eq!(name_at(&g, on + IVec3::Y), "cobblestone");
}

// incontrol-rules / 玩家操作类规则只取第一条对上的 / 放置被拒绝时换上的方块被盖掉
//
// 走 `Game::right_click`（像 client 那样只在放下时扣手里的物品），手里的数量直接看 `g.held`。
// 玩家挪到 (2.5,64,2.5)：默认站的 (0.5,64,0.5) 正好占着要放的 (0,64,0)。
#[test]
fn place_deny_overrides_setblock() {
    let json = r#"[{"block": "minecraft:dirt", "result": "deny", "setblock": "minecraft:gold_block"}]"#;
    let (_d, mut g) = game(&[("placeevents.json", json)]);
    let stand = DVec3::new(2.5, 64.0, 2.5);
    g.player.pos = stand;
    g.player.old_pos = stand;
    let on = IVec3::new(0, 63, 0);
    assert_eq!(name_at(&g, on), "stone", "前提：(0,63,0) 是石头");
    g.held = Some(stack("dirt", 64));
    g.right_click(on, modtest::sim::place::UP, on.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
    assert_eq!(name_at(&g, on + IVec3::Y), "air", "(0,64,0) 应是空气");
    let held = g.held.map(|s| (s.name(), s.count));
    assert_eq!(held, Some(("dirt", 64)), "手里应还是 64 个泥土");
}

// incontrol-rules / 玩家操作类规则只取第一条对上的 / 左键规则
#[test]
fn left_click_rule() {
    let (_d, mut g) = game(&[("leftclicks.json", r#"[{"block": "minecraft:stone", "result": "deny"}]"#)]);
    let p = IVec3::new(1, 63, 1);
    assert_eq!(name_at(&g, p), "stone");
    let f = g.left_click(p);
    assert!(f.cancelled, "左键石头应被取消（挖掘进度停在 0）");
    assert_eq!(name_at(&g, p), "stone", "石头应还在");
}

// incontrol-rules / 玩家操作类规则只取第一条对上的 / 右键规则
#[test]
fn right_click_rule() {
    let (_d, mut g) = game(&[("rightclicks.json", r#"[{"block": "minecraft:chest", "result": "deny"}]"#)]);
    let p = IVec3::new(1, 64, 1);
    g.world.set(p, block("chest"));
    assert_eq!(g.held, None, "玩家应空手");
    let f = g.use_item_on_event(p, IVec3::Y);
    assert!(f.cancelled, "右键箱子应被取消（界面不打开）");
}

// ---------------- 玩家效果规则按每个玩家的刻数看 ----------------

const EFFECT_RULE: &str = r#"[{"timeout": 20, "give": "minecraft:diamond"}]"#;

/// 玩家进世界时世界的游戏刻。故意不是 20 的倍数：新规格按玩家自己的刻数看，不看游戏刻（design.md D5），
/// 从这里起连续 19 刻里有一刻（1020）是 20 的倍数，按游戏刻算就会提前给。
const JOIN_TICK: u64 = 1005;

/// 玩家每刻事件走一刻（游戏刻 `tick`），交出的命令像 client 那样当场执行（世界附件 `incontrol:tick_counter`
/// 由交出的 `SetData { holder: Level }` 写回，design.md D5），返回这一刻交出的命令。
fn effect_tick(g: &mut Game, tick: u64) -> Vec<Cmd> {
    let cmds = g.player_tick(tick).cmds;
    g.apply(cmds.clone());
    cmds
}

// incontrol-rules / 玩家效果规则按每个玩家的刻数看 / 每 20 刻给一次
#[test]
fn effects_every_20_ticks() {
    let (_d, mut g) = game(&[("effects.json", EFFECT_RULE)]);
    let mut cmds = Vec::new();
    for t in JOIN_TICK..JOIN_TICK + 40 {
        cmds.extend(effect_tick(&mut g, t));
    }
    assert_eq!(gives(&cmds, "diamond"), 2, "进世界以后 40 刻应给 2 个钻石：{cmds:?}");
}

// incontrol-rules / 玩家效果规则按每个玩家的刻数看 / 进世界第一刻不给
#[test]
fn effects_not_on_first_ticks() {
    let (_d, mut g) = game(&[("effects.json", EFFECT_RULE)]);
    let mut cmds = Vec::new();
    for t in JOIN_TICK..JOIN_TICK + 19 {
        cmds.extend(effect_tick(&mut g, t));
    }
    assert_eq!(gives(&cmds, "diamond"), 0, "进世界以后的前 19 刻不应给钻石：{cmds:?}");
    cmds.extend(effect_tick(&mut g, JOIN_TICK + 19));
    assert_eq!(gives(&cmds, "diamond"), 1, "第 20 刻以后应给了 1 个钻石：{cmds:?}");
}

// ---------------- give 和 drop 的物品写法 ----------------

// incontrol-rules / give 和 drop 的物品写法 / 前面带数量的旧写法不认
#[test]
fn count_prefix_string_rejected() {
    let json = r#"[{"block": "minecraft:dirt", "result": "deny", "give": "3 minecraft:diamond"}]"#;
    let (d, mut g) = game(&[("breakevents.json", json)]);
    let (_, msgs) = incontrol::rules::load(d.path());
    assert!(
        msgs.iter().any(|m| m.contains("breakevents.json") && m.contains("第 1 条")),
        "打印的内容里应含有 breakevents.json 和第 1 条：{msgs:?}"
    );
    assert!(dig_one(&mut g, DIRT_AT, "dirt"), "泥土应被挖掉（这条规则不生效）");
    let cmds = g.take_cmds();
    assert_eq!(gives(&cmds, "diamond"), 0, "物品栏里不应有钻石：{cmds:?}");
    assert_eq!(spawned(&cmds, "diamond"), 0, "也不应在玩家身上掉钻石：{cmds:?}");
}

// incontrol-rules / give 和 drop 的物品写法 / drop 的数量没有上限
#[test]
fn drop_count_unbounded() {
    let json = r#"[{"block": "minecraft:dirt", "result": "deny", "drop": {"item": "minecraft:diamond", "count": 100}}]"#;
    let (_d, mut g) = game(&[("breakevents.json", json)]);
    assert!(!dig_one(&mut g, DIRT_AT, "dirt"), "泥土应还在");
    assert_eq!(name_at(&g, DIRT_AT), "dirt");
    assert_eq!(tally(&g.drops()), BTreeMap::from([("diamond", 100)]), "应一共掉出 100 个钻石");
    for e in &g.lv.events {
        match e {
            modtest::sim::level::Event::Pop { pos, stack } => assert_eq!(*pos, DIRT_AT, "{} 应掉在泥土那一格", stack.name()),
            modtest::sim::level::Event::Throw { pos, stack, .. } => {
                assert_eq!(pos.floor().as_ivec3(), DIRT_AT, "{} 应从泥土那一格掉出：{pos}", stack.name())
            }
            _ => {}
        }
    }
}

// ---------------- give 和 drop 有几项时只挑一项 ----------------

/// 挖 20 块泥土（每块都应挖掉），返回交出的命令。
fn dig_20_dirt_cmds(g: &mut Game) -> Vec<Cmd> {
    let dug = dig_20_dirt(g);
    assert_eq!(dug, 20, "20 块泥土都应挖掉");
    g.take_cmds()
}

// incontrol-rules / give 和 drop 有几项时只挑一项 / 几项时只给一项
#[test]
fn several_items_give_one() {
    let json = r#"[{"block": "minecraft:dirt", "give": ["minecraft:diamond", "minecraft:emerald"]}]"#;
    let (_d, mut g) = game(&[("breakevents.json", json)]);
    let cmds = dig_20_dirt_cmds(&mut g);
    let (dia, eme) = (gives(&cmds, "diamond"), gives(&cmds, "emerald"));
    assert_eq!(dia + eme, 20, "钻石和绿宝石一共应是 20 个（钻石 {dia}，绿宝石 {eme}）：{cmds:?}");
}

// incontrol-rules / give 和 drop 有几项时只挑一项 / 权重
#[test]
fn weighted_pick() {
    let json = r#"[{"block": "minecraft:dirt", "give": ["1=minecraft:diamond", "0=minecraft:emerald"]}]"#;
    let (_d, mut g) = game(&[("breakevents.json", json)]);
    let cmds = dig_20_dirt_cmds(&mut g);
    assert_eq!(gives(&cmds, "diamond"), 20, "应有 20 个钻石：{cmds:?}");
    assert_eq!(gives(&cmds, "emerald"), 0, "不应有绿宝石：{cmds:?}");
}

// ---------------- give 给物品的做法 ----------------

// incontrol-rules / give 给物品的做法 / 数量是 0 时什么也不发生
#[test]
fn give_zero_nothing() {
    let json = r#"[{"block": "minecraft:dirt", "give": {"item": "minecraft:diamond", "count": 0}}]"#;
    let (d, mut g) = game(&[("breakevents.json", json)]);
    let (_, msgs) = incontrol::rules::load(d.path());
    assert!(!msgs.iter().any(|m| m.contains("breakevents.json")), "不应打印关于 breakevents.json 的出错信息：{msgs:?}");
    assert!(dig_one(&mut g, DIRT_AT, "dirt"), "泥土应被挖掉");
    let cmds = g.take_cmds();
    assert_eq!(gives(&cmds, "diamond"), 0, "物品栏里不应有钻石：{cmds:?}");
    assert_eq!(spawned(&cmds, "diamond"), 0, "玩家身上不应掉钻石：{cmds:?}");
    assert!(!tally(&g.drops()).contains_key("diamond"), "地上不应有钻石：{:?}", tally(&g.drops()));
}

// ---------------- 生成规则可以接着往下看 ----------------

// incontrol-rules / 生成规则可以接着往下看 / 改血量
#[test]
fn spawn_health() {
    let json = r#"[{"mob": "minecraft:cow", "healthset": 4, "healthmultiply": 2, "healthadd": 1, "nodespawn": true}]"#;
    let (_d, mut g) = game_seed(&[("spawn.json", json)], *SPAWN_SEED);
    natural(&mut g);
    assert!(cows(&g) > 0, "应自然生成了牛");
    for m in g.mobs.list.iter().filter(|m| m.kind == Kind::Cow) {
        assert_eq!(m.health, 9.0, "牛的血量应是 9");
        assert!(m.has(flag::KEEP), "牛应带着不会消失的标记");
    }
}

// incontrol-rules / 生成规则可以接着往下看 / continue 后被后面的拒绝
#[test]
fn spawn_continue_then_deny() {
    control_cows_spawn();
    let json = r#"[{"mob": "minecraft:cow", "healthset": 4, "continue": true}, {"mob": "minecraft:cow", "result": "deny"}]"#;
    let (_d, mut g) = game_seed(&[("spawn.json", json)], *SPAWN_SEED);
    natural(&mut g);
    assert_eq!(cows(&g), 0, "自然生成不应生成牛");
}

// incontrol-rules / 生成规则可以接着往下看 / 不 continue 就停
#[test]
fn spawn_no_continue_stops() {
    let json = r#"[{"mob": "minecraft:cow", "healthset": 4}, {"mob": "minecraft:cow", "result": "deny"}]"#;
    let (_d, mut g) = game_seed(&[("spawn.json", json)], *SPAWN_SEED);
    natural(&mut g);
    assert!(cows(&g) > 0, "牛应生成了");
    for m in g.mobs.list.iter().filter(|m| m.kind == Kind::Cow) {
        assert_eq!(m.health, 4.0, "牛的血量应是 4");
    }
}

thread_local! {
    /// 记录器看到的原因为自然生成的牛的生成事件数。
    static NATURAL_COW_EVENTS: RefCell<u32> = const { RefCell::new(0) };
}

/// 记录器：排在 InControl 前面（`First`），数原因为自然生成的牛的生成事件。
fn record_natural_cows(r: &mut Registrar) {
    r.on::<MobSpawn>(Prio::First, |ev, _| {
        if ev.kind == Kind::Cow && ev.why == Why::Natural {
            NATURAL_COW_EVENTS.with(|n| *n.borrow_mut() += 1);
        }
    });
}
const RECORDER: ModDef = ModDef { id: "recorder", deps: &[], init: record_natural_cows };

// incontrol-rules / 生成规则可以接着往下看 / 数量上限
#[test]
fn spawn_mincount() {
    NATURAL_COW_EVENTS.with(|n| *n.borrow_mut() = 0);
    let d = RulesDir::new();
    for f in FILES {
        d.write(f, "[]");
    }
    d.write("spawn.json", r#"[{"mob": "minecraft:cow", "mincount": {"mob": "cow", "amount": 3}, "result": "deny"}]"#);
    let mut g = Game::with_seed(&[&incontrol::MOD, &RECORDER], d.path(), *SPAWN_SEED).expect("应通过启动检查");
    for i in 0..3 {
        g.mobs.spawn(Kind::Cow, DVec3::new(0.5 + i as f64 * 2.0, 64.0, 4.5), false, false);
    }
    assert_eq!(cows(&g), 3, "世界里应已经有 3 头活着的牛");
    g.census();
    natural(&mut g);
    let seen = NATURAL_COW_EVENTS.with(|n| *n.borrow());
    assert!(seen > 0, "{SPAWN_TICKS} 刻里应有原因为自然生成的牛的生成事件（否则这个测试是空过）");
    assert_eq!(cows(&g), 3, "原因为自然生成的牛的生成事件都应被取消（{seen} 次事件，牛还应只有原来 3 头）");
}

// ---------------- 掉落规则全部生效 ----------------

/// 放一头成年牛让玩家杀死，返回地上掉出的东西。
fn kill_cow(g: &mut Game) -> BTreeMap<&'static str, u32> {
    let id = g.mobs.spawn(Kind::Cow, DVec3::new(0.5, 64.0, 3.5), false, false);
    tally(&g.kill(id, true))
}

// incontrol-rules / 掉落规则全部生效 / 换掉掉落
#[test]
fn loot_replace() {
    let json = r#"[{"mob": "minecraft:cow", "removeall": true, "item": "minecraft:diamond", "itemcount": "2-2"}]"#;
    let (_d, mut g) = game(&[("loot.json", json)]);
    assert_eq!(kill_cow(&mut g), BTreeMap::from([("diamond", 2)]), "地上应只掉出 2 个钻石");
}

// incontrol-rules / 掉落规则全部生效 / 两条都生效
#[test]
fn loot_both_rules() {
    let json = r#"[{"mob": "minecraft:cow", "removeall": true, "item": "minecraft:diamond"}, {"mob": "minecraft:cow", "item": "minecraft:emerald"}]"#;
    let (_d, mut g) = game(&[("loot.json", json)]);
    assert_eq!(kill_cow(&mut g), BTreeMap::from([("diamond", 1), ("emerald", 1)]), "地上应只掉出 1 个钻石和 1 个绿宝石");
}

// ---------------- 随机条件 ----------------

/// 挖 20 块泥土，返回挖掉了几块。
fn dig_20_dirt(g: &mut Game) -> usize {
    (0..20).filter(|i| dig_one(g, IVec3::new(i % 5 + 2, 64, i / 5 + 2), "dirt")).count()
}

// incontrol-rules / 随机条件 / 0 和 1
#[test]
fn random_0_and_1() {
    let (_d, mut g) = game(&[("breakevents.json", r#"[{"random": 0, "result": "deny"}]"#)]);
    assert_eq!(dig_20_dirt(&mut g), 20, "random 为 0 时 20 块都应挖掉");
    let (_d, mut g) = game(&[("breakevents.json", r#"[{"random": 1, "result": "deny"}]"#)]);
    assert_eq!(dig_20_dirt(&mut g), 0, "random 为 1 时 20 块都应还在");
}

// ---------------- 时间、天气、数量条件按世界的实际情况 ----------------

// incontrol-rules / 时间、天气、数量条件按世界的实际情况 / 时刻
#[test]
fn time_condition() {
    let (_d, mut g) = game(&[("breakevents.json", r#"[{"time": "lt(13000)", "result": "deny"}]"#)]);
    g.lv.clock = 6000;
    assert!(!dig_one(&mut g, DIRT_AT, "dirt"), "6000 刻应挖不掉");
    g.lv.clock = 18000;
    assert!(dig_one(&mut g, DIRT_AT, "dirt"), "18000 刻应挖掉了");
}

// incontrol-rules / 时间、天气、数量条件按世界的实际情况 / 下雨
#[test]
fn weather_condition() {
    let (_d, mut g) = game(&[("breakevents.json", r#"[{"weather": "rain", "result": "deny"}]"#)]);
    g.lv.weather.raining = true;
    g.lv.weather.thundering = false;
    g.lv.weather.rain = 1.0;
    g.lv.weather.thunder = 0.0;
    assert!(g.lv.weather.is_raining() && !g.lv.weather.is_thundering(), "场景本身应是在下雨、没有打雷");
    assert!(!dig_one(&mut g, DIRT_AT, "dirt"), "下雨时应挖不掉");
    g.lv.weather.raining = false;
    g.lv.weather.rain = 0.0;
    assert!(!g.lv.weather.is_raining(), "场景本身应是晴天");
    assert!(dig_one(&mut g, DIRT_AT, "dirt"), "晴天应挖掉了");
}

// ---------------- 名字的写法 ----------------

// incontrol-rules / 名字的写法 / 前缀可省
#[test]
fn prefix_optional() {
    for json in [r#"[{"block": "minecraft:dirt", "result": "deny"}]"#, r#"[{"block": "dirt", "result": "deny"}]"#] {
        let (_d, mut g) = game(&[("breakevents.json", json)]);
        assert!(!dig_one(&mut g, DIRT_AT, "dirt"), "{json}：泥土应挖不掉");
    }
}

// incontrol-rules / 名字的写法 / 标签
#[test]
fn tag_name() {
    let (_d, mut g) = game(&[("breakevents.json", r##"[{"block": "#minecraft:logs", "result": "deny"}]"##)]);
    assert!(!dig_one(&mut g, IVec3::new(1, 64, 1), "oak_log"), "橡木原木应挖不掉");
    assert!(!dig_one(&mut g, IVec3::new(2, 64, 1), "birch_log"), "白桦原木应挖不掉");
}

