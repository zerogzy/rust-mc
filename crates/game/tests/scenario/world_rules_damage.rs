//! 场景测试：游戏规则和难度在权威一侧（`game::Game`）起作用的部分
//! （openspec 变更 commands-rules，`specs/commands-world-rules/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。每条都测默认时的表现和改了以后的表现。
//! 命令本身（`gamerule`、`difficulty`、`spawnpoint`、`setworldspawn`、`tick`）的语法和反馈在
//! `crates/sim/tests/scenario/world_rules_commands.rs`，这里直接改 `game.lv.game_rules`、`game.lv.difficulty`、
//! `game.spawn`、`game.spawn_forced`、`game.world_spawn`、`game.lv.tick`，看 `Game` 的一刻里它们起不起作用。
//!
//! 原版对照：26.3 `ServerPlayer`（`findRespawnAndUseSpawnBlock`、`startSleepInBed`、`setRespawnPosition`、`restoreFrom`）、
//! `Bee.doHurtTarget`、`SleepStatus`、`PlayerSpawnFinder`。

use game::access::{EditWorld, Sight};
use game::bus::settle_death;
use game::{Game, Out};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::gamerules::{Difficulty, Rule};
use sim::item::Stack;
use sim::level::Event as Lv;
use sim::mob::Kind;
use sim::player::{GameMode, Keys, Options};
use sim::vitals::{Cause, Effect};
use std::collections::{BTreeMap, HashMap, HashSet};
use world::{AIR, BlockId, STONE, reg};

// ---------------- 世界和一刻 ----------------

/// y < 64 是石头，改过的格子记在表里。
#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

/// 床头那一格；床尾在它南边一格。
const BED: IVec3 = IVec3::new(0, 64, 0);
/// 床边站的地方（离床 3 格以内）。
const BESIDE: DVec3 = DVec3::new(2.5, 64.0, 0.5);
/// 世界出生点，远离原点。
const WORLD_SPAWN: IVec3 = IVec3::new(300, 64, -200);
/// `spawnpoint` 定的重生点（规格「设在空地上」的位置）。
const POINT: IVec3 = IVec3::new(50, 64, 50);

/// 平地上摆着一张朝北的红床。
fn bed_world() -> Flat {
    let r = reg();
    let head = r.with(r.with(r.default_of("red_bed").expect("前提：有红床"), "facing", "north"), "part", "head");
    let foot = r.with(head, "part", "foot");
    Flat(HashMap::from([([BED.x, BED.y, BED.z], head), ([BED.x, BED.y, BED.z + 1], foot)]))
}

/// 生存模式，站在 `pos` 的石头地上，物品栏空着，规则和难度都是默认值。
fn game_at(pos: DVec3) -> Game {
    let mut g = Game::new(pos, GameMode::Survival);
    g.player.on_ground = true;
    g.spawned = true;
    (g.inv.items, g.inv.armor, g.inv.offhand) = ([const { None }; 36], [const { None }; 4], None);
    g
}

fn game() -> Game {
    game_at(DVec3::new(0.5, 64.0, 0.5))
}

/// 有世界出生点的游戏；`n` 不同，随机数就不同（找落脚处从哪个候选开始是随机的）。
fn game_with_world_spawn(n: i32) -> Game {
    let mut g = game();
    g.world_spawn = Some(WORLD_SPAWN);
    for _ in 0..n {
        g.lv.int(2);
    }
    g
}

/// 改一条规则；值不合类型或范围时测试失败。
fn set(g: &mut Game, r: Rule, v: i32) {
    assert!(g.lv.game_rules.set(r, v), "规则 {} 不收 {v}", r.def().id);
}

/// 完整的一刻，各步的先后照 `camera::Controller::frame`：刻速、手、世界（生物在里面）、结算事件、身体、掉落物、
/// 死亡结算、时间。
fn tick(g: &mut Game, w: &mut Flat) {
    g.lv.tick.tick();
    if !g.hands_begin(w) {
        g.hands_end(w);
    }
    g.world_tick(w, false);
    g.settle(&Sight(&*w));
    let alive = g.player.alive();
    g.body_tick(w, Keys::default(), &Options::default(), alive, None);
    g.drops.tick(&*w, &g.player, alive, &mut g.inv, &mut g.lv, false);
    settle_death(&mut g.player, &mut g.inv, &*w, &mut g.lv);
    g.ticks += 1;
    g.pass_time();
}

/// 只有身体和时间的一刻（睡觉、时间的场景用）：不跑世界，免得自然生成的动物把睡着的人打醒。
fn quiet_tick(g: &mut Game, w: &mut Flat) {
    g.lv.tick.tick();
    g.body_tick(w, Keys::default(), &Options::default(), true, None);
    g.ticks += 1;
    g.pass_time();
}

/// 只有刻速和时间的一刻。
fn clock_tick(g: &mut Game) {
    g.lv.tick.tick();
    g.pass_time();
}

/// 快捷栏上方有没有这条提示。
fn said(g: &Game, key: &str) -> bool {
    g.out.iter().any(|o| matches!(o, Out::Say(k, _) if *k == key))
}

/// 聊天栏里有没有这句话。重生点的两句在聊天栏里，不在快捷栏上方。
fn told(g: &Game, key: &str) -> bool {
    assert!(!said(g, key), "{key} 应在聊天栏里，不在快捷栏上方");
    g.cmd.chat.contains(&sim::text::Text::key(key.to_string()))
}

/// 玩家当场死掉（掉出世界）。
fn kill(g: &mut Game) {
    g.player.hurt(Cause::Void, 99.0);
    assert!(!g.player.alive(), "前提：玩家死了");
}

/// 在很远的地方死掉，点重生，等落地。
fn die_and_respawn(g: &mut Game, w: &Flat) {
    g.player.pos = DVec3::new(5000.5, 64.0, 5000.5);
    kill(g);
    g.respawn();
    assert!(g.ready(w) && g.spawned, "都加载好了，应该已经落地");
    assert!(g.player.alive() && !g.respawning, "重生以后应该活着");
}

/// 离世界出生点那一格水平差几格（x、z 里大的那个）。
fn off_world_spawn(at: DVec3) -> i32 {
    let p = at.floor().as_ivec3();
    (p.x - WORLD_SPAWN.x).abs().max((p.z - WORLD_SPAWN.z).abs())
}

// ---------------- 难度：生物和爆炸的伤害 ----------------

/// 难度是 `d` 时，一只生物打中玩家一下（原始伤害 `damage`），经 `Game` 的一刻结算。
fn hit(d: Difficulty, kind: Kind, damage: f32) -> Game {
    let (mut g, mut w) = (game(), Flat::default());
    g.lv.difficulty = d;
    assert_eq!(g.player.vitals.health, 20.0, "前提：满血");
    assert!(g.inv.armor.iter().all(Option::is_none), "前提：没穿盔甲");
    // 生物打中玩家记在 `mobs.out.hits` 里，这一刻的 `mob_tick` 取走结算
    g.mobs.out.hits.push((kind, damage, DVec3::new(2.5, 64.0, 0.5), sim::mob::PLAYER));
    g.world_tick(&mut w, false);
    assert!(g.mobs.out.hits.is_empty(), "打中的记录应在这一刻取走");
    g
}

fn poison(g: &Game) -> Option<i32> {
    g.player.vitals.effects.iter().find(|e| e.0 == Effect::Poison).map(|e| e.1)
}

// commands-world-rules / 难度 / 生物伤害按难度缩放
#[test]
fn 生物伤害按难度缩放() {
    assert_eq!(game().lv.difficulty, Difficulty::Normal, "新世界的难度是普通");
    let lost = Difficulty::ALL.map(|d| 20.0 - hit(d, Kind::Wolf, 4.0).player.vitals.health);
    assert_eq!(lost, [0.0, 3.0, 4.0, 6.0], "原始伤害 4，和平、简单、普通、困难依次该掉 0、3、4、6 点血");
}

// commands-world-rules / 难度（需求正文：简单是 min(d/2+1, d)，困难是 1.5 倍）
#[test]
fn 生物伤害的算法() {
    // 原始伤害 1：简单是 min(1.5, 1) = 1，不会比原来多
    for (damage, want) in [(1.0, [0.0, 1.0, 1.0, 1.5]), (2.0, [0.0, 2.0, 2.0, 3.0]), (10.0, [0.0, 6.0, 10.0, 15.0])] {
        let lost = Difficulty::ALL.map(|d| 20.0 - hit(d, Kind::Wolf, damage).player.vitals.health);
        assert_eq!(lost, want, "原始伤害 {damage}");
    }
}

// commands-world-rules / 难度 / 生物伤害按难度缩放（和平时伤害是 0：不算受伤，也没有受伤的无敌时间）
#[test]
fn 和平时被打不算受伤() {
    let g = hit(Difficulty::Peaceful, Kind::Wolf, 4.0);
    assert_eq!((g.player.vitals.health, g.player.vitals.hurt_time), (20.0, 0), "和平时不该受伤");
    assert!(g.player.alive());
    let g = hit(Difficulty::Normal, Kind::Wolf, 4.0);
    assert_eq!(g.player.vitals.hurt_time, 10, "对照：普通难度下被打了，有受伤的表现");
}

// commands-world-rules / 难度 / 生物伤害按难度缩放（这一刻改难度，这一刻就起作用）
#[test]
fn 改了难度下一下就按新的算() {
    let mut w = Flat::default();
    let mut g = game();
    let mut blow = |g: &mut Game| {
        // 过了受伤的无敌时间再打下一下
        g.player.vitals.cooldown = 0;
        let before = g.player.vitals.health;
        g.mobs.out.hits.push((Kind::Wolf, 4.0, DVec3::new(2.5, 64.0, 0.5), sim::mob::PLAYER));
        g.world_tick(&mut w, false);
        before - g.player.vitals.health
    };
    assert_eq!(blow(&mut g), 4.0, "默认（普通）");
    g.lv.difficulty = Difficulty::Hard;
    assert_eq!(blow(&mut g), 6.0, "改成困难");
    g.lv.difficulty = Difficulty::Easy;
    assert_eq!(blow(&mut g), 3.0, "改成简单");
    g.lv.difficulty = Difficulty::Peaceful;
    assert_eq!(blow(&mut g), 0.0, "改成和平");
    g.lv.difficulty = Difficulty::Normal;
    assert_eq!(blow(&mut g), 4.0, "改回普通");
}

// commands-world-rules / 难度（需求正文：爆炸的伤害也随难度变）
#[test]
fn 爆炸伤害按难度缩放() {
    let lost = Difficulty::ALL.map(|d| {
        let (mut g, mut w) = (game(), Flat::default());
        g.lv.difficulty = d;
        // 3 格外一次威力 2 的爆炸，没有东西挡着
        g.lv.events.push(Lv::Explode { pos: DVec3::new(3.5, 64.0, 0.5), power: 2.0, seen: vec![1.0], loud: 4.0, by: 0, own: true });
        tick(&mut g, &mut w);
        20.0 - g.player.vitals.health
    });
    let normal = lost[2];
    assert!(normal > 2.0 && normal < 13.0, "前提：普通难度下炸掉了血、困难下也炸不死，掉了 {normal}");
    assert_eq!(lost, [0.0, (normal / 2.0 + 1.0).min(normal), normal, normal * 1.5], "和平、简单、普通、困难");
}

// commands-world-rules / 难度 / 蜂毒的时间
#[test]
fn 蜂毒的时间() {
    // Bee.doHurtTarget：普通 10 秒、困难 18 秒，简单没有；和平时伤害是 0，没蜇着
    let got = Difficulty::ALL.map(|d| poison(&hit(d, Kind::Bee, 2.0)));
    assert_eq!(got, [None, None, Some(200), Some(360)], "和平、简单、普通、困难的中毒刻数");
}

// commands-world-rules / 难度 / 蜂毒的时间（蜇是蜇了：简单难度照样掉血，只是不中毒）
#[test]
fn 简单难度蜜蜂照样蜇疼() {
    // 蜜蜂的伤害是 2：简单 min(2, 2) = 2，普通 2，困难 3
    let lost = Difficulty::ALL.map(|d| 20.0 - hit(d, Kind::Bee, 2.0).player.vitals.health);
    assert_eq!(lost, [0.0, 2.0, 2.0, 3.0]);
}

// commands-world-rules / 难度 / 蜂毒的时间（对照：别的生物打人不中毒）
#[test]
fn 别的生物打人不中毒() {
    for d in Difficulty::ALL {
        assert_eq!(poison(&hit(d, Kind::Wolf, 2.0)), None, "{}", d.name());
    }
}

// ---------------- keep_inventory ----------------

/// 往物品栏里放几样东西：快捷栏、背包、盔甲、副手都有。
fn fill(g: &mut Game) {
    let s = |name: &str, n: u8| Some(Stack::named(name, n).unwrap_or_else(|| panic!("前提：有物品 {name}")));
    g.inv.items[0] = s("iron_pickaxe", 1);
    g.inv.items[5] = s("bread", 3);
    g.inv.items[20] = s("stone", 64);
    g.inv.armor[3] = s("carved_pumpkin", 1);
    g.inv.offhand = s("cobblestone", 7);
    g.inv.selected = 5;
}

/// 物品栏里每一格的东西：(第几格, 名字, 个数)；主栏 0..36，盔甲 36..40，副手 40。
fn carried(g: &Game) -> Vec<(usize, &'static str, u8)> {
    let all = g.inv.items.iter().chain(&g.inv.armor).chain([&g.inv.offhand]);
    all.enumerate().filter_map(|(i, s)| s.clone().map(|s| (i, s.name(), s.count))).collect()
}

/// 名字 → 总个数。
fn totals(list: impl Iterator<Item = Stack>) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    for s in list {
        *m.entry(s.name()).or_default() += s.count as u32;
    }
    m
}

/// 地上的掉落物。
fn on_ground(g: &Game) -> BTreeMap<&'static str, u32> {
    totals(g.drops.list.iter().map(|i| i.stack.clone()))
}

/// 物品栏里有东西的玩家在 (40.5, 64, 40.5) 死了，过 3 刻。返回死前物品栏里的东西。
fn die_with_items(g: &mut Game, w: &mut Flat) -> Vec<(usize, &'static str, u8)> {
    fill(g);
    let before = carried(g);
    assert_eq!(before.len(), 5, "前提：物品栏里有 5 格东西");
    g.player.pos = DVec3::new(40.5, 64.0, 40.5);
    tick(g, w);
    assert_eq!((carried(g), on_ground(g)), (before.clone(), BTreeMap::new()), "前提：活着的时候东西都在身上");
    kill(g);
    for _ in 0..3 {
        tick(g, w);
    }
    before
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 默认死亡掉落
#[test]
fn 默认死亡掉落() {
    let (mut g, mut w) = (game(), Flat::default());
    assert!(!g.lv.game_rules.on(Rule::KEEP_INVENTORY), "新世界 keep_inventory 是 false");
    let before = die_with_items(&mut g, &mut w);
    let want = totals(before.iter().map(|&(_, name, n)| Stack::named(name, n).unwrap()));
    assert_eq!(carried(&g), [], "死的那一刻物品栏就该掉空");
    assert_eq!(on_ground(&g), want, "物品栏里的东西都该掉在地上");
    assert!(g.drops.list.iter().all(|i| i.pos.distance(DVec3::new(40.5, 64.0, 40.5)) < 8.0), "掉落物应在死的地方附近");

    g.respawn();
    assert!(g.ready(&w) && g.player.alive(), "重生");
    assert_eq!(carried(&g), [], "重生后物品栏是空的");
    assert_eq!(g.inv.selected, 0, "重生后选中第 0 格");
    assert_eq!(on_ground(&g), want, "重生后东西还在地上");
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 死亡不掉落
#[test]
fn 死亡不掉落() {
    let (mut g, mut w) = (game(), Flat::default());
    set(&mut g, Rule::KEEP_INVENTORY, 1);
    let before = die_with_items(&mut g, &mut w);
    assert_eq!(on_ground(&g), BTreeMap::new(), "keep_inventory 开着，地上不该有他的掉落物");
    assert!(!g.lv.events.iter().any(|e| matches!(e, Lv::Scatter { .. } | Lv::Pop { .. } | Lv::Throw { .. })), "也不该有还没落地的掉落物");
    assert_eq!(carried(&g), before, "死着的时候东西还在身上");

    g.respawn();
    assert!(g.ready(&w) && g.player.alive(), "重生");
    assert_eq!(carried(&g), before, "重生后物品栏里的东西和死前一样");
    for _ in 0..3 {
        tick(&mut g, &mut w);
    }
    assert_eq!((carried(&g), on_ground(&g)), (before, BTreeMap::new()), "重生后再过几刻也一样");
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 死亡不掉落（规则改回去以后照旧掉）
#[test]
fn 死亡不掉落_改回去照旧掉() {
    let (mut g, mut w) = (game(), Flat::default());
    set(&mut g, Rule::KEEP_INVENTORY, 1);
    let before = die_with_items(&mut g, &mut w);
    g.respawn();
    assert!(g.ready(&w) && g.player.alive(), "重生");
    assert_eq!(carried(&g), before, "前提：第一次死没有掉");

    set(&mut g, Rule::KEEP_INVENTORY, 0);
    g.player.pos = DVec3::new(40.5, 64.0, 40.5);
    kill(&mut g);
    for _ in 0..3 {
        tick(&mut g, &mut w);
    }
    assert_eq!(carried(&g), [], "规则关掉以后再死，物品栏该掉空");
    assert_eq!(on_ground(&g).values().sum::<u32>(), before.iter().map(|b| b.2 as u32).sum::<u32>(), "东西都该在地上");
    g.respawn();
    assert!(g.ready(&w) && g.player.alive(), "重生");
    assert_eq!(carried(&g), [], "重生后物品栏是空的");
}

// ---------------- respawn_radius ----------------

/// 规则 `respawn_radius` 是 `radius`（None = 不改，用默认值）时，40 个不同的随机起点各自第一次进世界、再死一次重生，
/// 落脚的位置。
fn landings(radius: Option<i32>) -> Vec<DVec3> {
    let w = Flat::default();
    let mut out = Vec::new();
    for n in 0..40 {
        let mut g = game_with_world_spawn(n);
        if let Some(r) = radius {
            set(&mut g, Rule::RESPAWN_RADIUS, r);
        }
        g.go_to_spawn();
        assert!(g.ready(&w) && g.spawned, "都加载好了，应该已经落地");
        out.push(g.player.pos);
        die_and_respawn(&mut g, &w);
        out.push(g.player.pos);
    }
    out
}

fn spots(list: &[DVec3]) -> HashSet<IVec3> {
    list.iter().map(|p| p.floor().as_ivec3()).collect()
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 出生点半径（规则是 0）
#[test]
fn 出生点半径是零() {
    let at = landings(Some(0));
    let want = DVec3::new(WORLD_SPAWN.x as f64 + 0.5, 64.0, WORLD_SPAWN.z as f64 + 0.5);
    for p in &at {
        assert_eq!(*p, want, "半径 0：落脚处就在世界出生点那一格");
    }
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 出生点半径（规则是 10，也是默认值）
#[test]
fn 出生点半径默认是十() {
    assert_eq!(game().lv.game_rules.get(Rule::RESPAWN_RADIUS), 10, "新世界 respawn_radius 是 10");
    for radius in [None, Some(10)] {
        let at = landings(radius);
        for p in &at {
            assert!(off_world_spawn(*p) <= 10 && p.y == 64.0, "{radius:?}：{p} 离世界出生点超过 10 格，或者不在地面上");
        }
        // 对照半径 0：起点是随机的，不会每次都落在世界出生点那一格
        assert!(spots(&at).len() > 10, "{radius:?}：80 次只落在 {} 个地方", spots(&at).len());
        assert!(at.iter().any(|p| off_world_spawn(*p) > 3), "{radius:?}：没有一次落在 3 格以外");
    }
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 出生点半径（需求正文：规则决定在多大范围里找）
#[test]
fn 出生点半径改小改大() {
    let small = landings(Some(3));
    for p in &small {
        assert!(off_world_spawn(*p) <= 3, "半径 3：{p} 离世界出生点超过 3 格");
    }
    assert!(spots(&small).len() > 1, "半径 3：不该每次都落在同一格");

    let one = landings(Some(1));
    for p in &one {
        assert!(off_world_spawn(*p) <= 1, "半径 1：{p} 离世界出生点超过 1 格");
    }
    assert!(spots(&one).len() > 1, "半径 1：9 个候选，不该每次都落在同一格");

    let big = landings(Some(20));
    for p in &big {
        assert!(off_world_spawn(*p) <= 20, "半径 20：{p} 离世界出生点超过 20 格");
    }
    assert!(big.iter().any(|p| off_world_spawn(*p) > 10), "半径 20：80 次没有一次落在 10 格以外，规则没起作用");
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 出生点半径（改规则以后下一次重生就按新的）
#[test]
fn 出生点半径改了下一次重生就按新的() {
    let w = Flat::default();
    let want = DVec3::new(WORLD_SPAWN.x as f64 + 0.5, 64.0, WORLD_SPAWN.z as f64 + 0.5);
    let mut far = false;
    for n in 0..20 {
        let mut g = game_with_world_spawn(n);
        die_and_respawn(&mut g, &w);
        far |= g.player.pos != want;
        set(&mut g, Rule::RESPAWN_RADIUS, 0);
        die_and_respawn(&mut g, &w);
        assert_eq!(g.player.pos, want, "规则改成 0 以后重生");
    }
    assert!(far, "对照：默认半径下 20 次重生不该次次落在世界出生点那一格");
}

// ---------------- 世界出生点 ----------------

// commands-world-rules / 世界出生点的命令 / 重生用新的世界出生点
#[test]
fn 重生用新的世界出生点() {
    let w = Flat::default();
    for n in 0..10 {
        let mut g = game_with_world_spawn(n);
        die_and_respawn(&mut g, &w);
        assert!(off_world_spawn(g.player.pos) <= 10, "前提：先在原来的世界出生点周围重生，现在在 {}", g.player.pos);
        // `setworldspawn 200 64 200` 改的就是这一项
        g.world_spawn = Some(IVec3::new(200, 64, 200));
        die_and_respawn(&mut g, &w);
        let p = g.player.pos.floor().as_ivec3();
        let radius = g.lv.game_rules.get(Rule::RESPAWN_RADIUS);
        assert!((p.x - 200).abs() <= radius && (p.z - 200).abs() <= radius, "落脚处 {} 离 (200, 200) 超过 {radius} 格", g.player.pos);
        assert_eq!(g.home(), DVec3::new(200.5, 64.0, 200.5), "指南针也指新的世界出生点");
    }
}

// commands-world-rules / 世界出生点的命令 / 带位置和朝向（世界出生点的朝向用在没有重生点的玩家身上）
#[test]
fn 重生用世界出生点的朝向() {
    let w = Flat::default();
    let mut g = game_with_world_spawn(0);
    assert_eq!(g.world_spawn_angle, [0.0, 0.0], "默认朝向是 0、0");
    (g.player.y_rot, g.player.x_rot) = (135.0, 40.0);
    die_and_respawn(&mut g, &w);
    assert_eq!((g.player.y_rot, g.player.x_rot), (0.0, 0.0), "默认：重生后朝向是 0、0");
    // `setworldspawn 300 64 -200 90 10`
    g.world_spawn_angle = [90.0, 10.0];
    die_and_respawn(&mut g, &w);
    assert_eq!((g.player.y_rot, g.player.x_rot), (90.0, 10.0), "重生后朝向用世界出生点的偏航和俯仰");
}

// ---------------- 玩家重生点 ----------------

// commands-world-rules / 玩家重生点的命令 / 设在空地上
#[test]
fn 强制的重生点不用是床() {
    let w = Flat::default();
    let mut g = game_with_world_spawn(0);
    // `spawnpoint @s 50 64 50 90 0`
    (g.spawn, g.spawn_forced) = (Some((POINT, 90.0)), Some(0.0));
    die_and_respawn(&mut g, &w);
    assert_eq!(g.player.pos, DVec3::new(50.5, 64.0 + 0.1, 50.5), "应重生在 (x+0.5, y+0.1, z+0.5)");
    assert_eq!((g.player.y_rot, g.player.x_rot), (90.0, 0.0), "朝向用存的偏航和俯仰");
    assert!(!told(&g, "block.minecraft.spawn.not_valid"), "站得进人，不该提示重生点没了");
    assert_eq!((g.spawn, g.spawn_forced), (Some((POINT, 90.0)), Some(0.0)), "重生点还在，还是强制的");

    // 再死一次还在这里
    die_and_respawn(&mut g, &w);
    assert_eq!(g.player.pos, DVec3::new(50.5, 64.0 + 0.1, 50.5), "第二次重生");
}

// commands-world-rules / 玩家重生点的命令 / 强制的重生点存档（重生那一半：偏航 90、俯仰 20）
#[test]
fn 强制的重生点用存的俯仰() {
    let w = Flat::default();
    let mut g = game_with_world_spawn(0);
    // 世界出生点的朝向不该混进来
    g.world_spawn_angle = [-45.0, 5.0];
    (g.spawn, g.spawn_forced) = (Some((POINT, 90.0)), Some(20.0));
    die_and_respawn(&mut g, &w);
    assert_eq!(g.player.pos, DVec3::new(50.5, 64.0 + 0.1, 50.5));
    assert_eq!((g.player.y_rot, g.player.x_rot), (90.0, 20.0), "偏航 90、俯仰 20");
}

// commands-world-rules / 玩家重生点的命令（需求正文：点床设的重生点不是强制的；对照「设在空地上」）
#[test]
fn 不是强制的重生点没有床就没了() {
    let w = Flat::default();
    let mut g = game_with_world_spawn(0);
    assert_eq!(g.spawn_forced, None, "默认不是强制的");
    g.spawn = Some((POINT, 90.0));
    die_and_respawn(&mut g, &w);
    assert!(told(&g, "block.minecraft.spawn.not_valid"), "那里没有床，应提示重生点没了");
    assert!(off_world_spawn(g.player.pos) <= 10, "应回世界出生点周围，现在在 {}", g.player.pos);
    assert_eq!(g.spawn, None, "重生点应清掉");
}

// commands-world-rules / 玩家重生点的命令 / 那一格被堵住
#[test]
fn 强制的重生点被堵住() {
    // 那一格、上面一格被石头填上，两格都填上
    for (what, filled) in [("脚那一格", vec![0]), ("头那一格", vec![1]), ("两格", vec![0, 1])] {
        let mut w = Flat::default();
        let mut g = game_with_world_spawn(0);
        (g.spawn, g.spawn_forced) = (Some((POINT, 90.0)), Some(0.0));
        die_and_respawn(&mut g, &w);
        assert_eq!(g.player.pos, DVec3::new(50.5, 64.0 + 0.1, 50.5), "前提：没堵的时候重生在那一格");
        assert!(g.out.is_empty(), "前提：还没有提示");

        for dy in filled {
            w.0.insert([POINT.x, POINT.y + dy, POINT.z], STONE);
        }
        die_and_respawn(&mut g, &w);
        assert!(told(&g, "block.minecraft.spawn.not_valid"), "{what}被石头填上：应提示 block.minecraft.spawn.not_valid");
        assert!(off_world_spawn(g.player.pos) <= 10 && g.player.pos.y == 64.0, "{what}被石头填上：应重生在世界出生点周围，现在在 {}", g.player.pos);
        assert_eq!((g.spawn, g.spawn_forced), (None, None), "{what}被石头填上：重生点应清掉");

        // 清掉以后再死：直接回世界出生点，不再提示
        g.out.clear();
        die_and_respawn(&mut g, &w);
        assert!(off_world_spawn(g.player.pos) <= 10 && g.out.is_empty(), "{what}：重生点清掉以后再死，现在在 {}", g.player.pos);
    }
}

// commands-world-rules / 玩家重生点的命令（需求正文：强制的重生点那一格是床就站到床边）
#[test]
fn 强制的重生点是床就站到床边() {
    let w = bed_world();
    let mut g = game_with_world_spawn(0);
    (g.spawn, g.spawn_forced) = (Some((BED, 90.0)), Some(20.0));
    die_and_respawn(&mut g, &w);
    let p = g.player.pos;
    assert!(!told(&g, "block.minecraft.spawn.not_valid"), "床还在，不该提示重生点没了");
    assert!(p.y == 64.0 && (p - DVec3::new(0.5, 64.0, 0.5)).length() < 2.5, "应站在床边的地上，现在在 {p}");
    assert!(p.floor().as_ivec3() != BED && p.floor().as_ivec3() != BED + IVec3::Z, "不该站在床里：{p}");
    // RespawnPosAngle.of(p, pos, 0.0F)：面朝床，俯仰 0，不用存的俯仰
    assert_eq!(g.player.x_rot, 0.0, "站到床边时俯仰是 0");
    assert_eq!((g.spawn.map(|s| s.0), g.spawn_forced), (Some(BED), Some(20.0)), "重生点还在，还是强制的");
}

// commands-world-rules / 玩家重生点的命令（需求正文：点床设的重生点照旧不是强制的——睡床以后不再是强制的）
#[test]
fn 睡床以后不再是强制的() {
    let mut w = bed_world();
    let mut g = game_at(BESIDE);
    g.world_spawn = Some(WORLD_SPAWN);
    (g.spawn, g.spawn_forced) = (Some((POINT, 90.0)), Some(0.0));
    // 白天点床：只设重生点
    g.lv.day = 6000.0;
    assert!(!g.lv.is_night(), "前提：白天");
    g.lie_down(BED, &w);
    assert!(told(&g, "block.minecraft.set_spawn"), "点了床，应提示重生点已设置");
    assert_eq!(g.spawn.map(|s| s.0), Some(BED), "重生点改到床上");
    assert_eq!(g.spawn_forced, None, "点床设的重生点不是强制的");

    // 看得见的后果：床拆了以后，床头那一格是空的，强制的会重生在那一格，不是强制的就没了
    w.0.clear();
    g.out.clear();
    die_and_respawn(&mut g, &w);
    assert!(told(&g, "block.minecraft.spawn.not_valid"), "床没了，应提示重生点没了");
    assert!(off_world_spawn(g.player.pos) <= 10, "应回世界出生点周围，现在在 {}", g.player.pos);
    assert_eq!((g.spawn, g.spawn_forced), (None, None), "重生点应清掉");
}

// commands-world-rules / 玩家重生点的命令（同上；`spawnpoint` 正好定在床头那一格，再去点这张床）
// 原版 `ServerPlayer.startSleepInBed` 每次都 `setRespawnPosition(new RespawnConfig(.., false), true)`：位置相同时只是不提示
// （`isSamePosition`），重生点照样换成不强制的。
#[test]
fn 睡床以后不再是强制的_重生点本来就在这张床上() {
    let mut w = bed_world();
    let mut g = game_at(BESIDE);
    g.world_spawn = Some(WORLD_SPAWN);
    (g.spawn, g.spawn_forced) = (Some((BED, 90.0)), Some(0.0));
    g.lv.day = 6000.0;
    g.lie_down(BED, &w);
    assert!(!told(&g, "block.minecraft.set_spawn"), "位置没变，不提示重生点已设置");
    assert_eq!(g.spawn.map(|s| s.0), Some(BED), "重生点还在床上");
    assert_eq!(g.spawn_forced, None, "点过床，重生点不再是强制的");

    w.0.clear();
    g.out.clear();
    die_and_respawn(&mut g, &w);
    assert!(told(&g, "block.minecraft.spawn.not_valid"), "床没了，应提示重生点没了");
    assert!(off_world_spawn(g.player.pos) <= 10, "应回世界出生点周围，现在在 {}", g.player.pos);
}

// commands-world-rules / 玩家重生点的命令（对照：没点过床，强制的重生点在床没了以后还能用）
#[test]
fn 强制的重生点床没了还能用() {
    let mut w = bed_world();
    let mut g = game_with_world_spawn(0);
    (g.spawn, g.spawn_forced) = (Some((BED, 90.0)), Some(0.0));
    w.0.clear();
    die_and_respawn(&mut g, &w);
    assert_eq!(g.player.pos, DVec3::new(0.5, 64.0 + 0.1, 0.5), "床没了，那一格站得进人，强制的重生点重生在那一格");
    assert!(!told(&g, "block.minecraft.spawn.not_valid"));
}

// ---------------- players_sleeping_percentage ----------------

/// 夜里（15000）躺在床上的玩家。
fn asleep(percentage: Option<i32>) -> (Game, Flat) {
    let w = bed_world();
    let mut g = game_at(BESIDE);
    if let Some(p) = percentage {
        set(&mut g, Rule::PLAYERS_SLEEPING_PERCENTAGE, p);
    }
    g.time.set(15000.0);
    g.lv.day = 15000.0;
    assert!(g.lv.is_night(), "前提：夜里");
    g.lie_down(BED, &w);
    assert!(g.sleep.is_some(), "前提：躺下了");
    (g, w)
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 睡觉的比例凑不够
#[test]
fn 睡觉的比例凑不够() {
    let (mut g, mut w) = asleep(Some(101));
    assert!(!g.enough_sleeping(), "一个玩家，要 max(1, ⌈1 × 101 ÷ 100⌉) = 2 个睡着的，不够");
    for n in 1..=200 {
        quiet_tick(&mut g, &mut w);
        assert!(g.sleep.is_some() && !g.morning, "第 {n} 刻：不该被叫醒");
        assert_eq!(g.time.now(), 15000.0 + n as f64, "第 {n} 刻：时间该照平时的速度走");
    }
    assert_eq!(g.time.now(), 15200.0, "躺了 200 刻，时间没有跳到早上，也没有比平时走得快");
    assert!(!said(&g, "Tempus fugit!"));
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 睡觉的比例凑不够（对照：默认值下睡觉跳过夜晚）
#[test]
fn 默认睡觉跳过夜晚() {
    assert_eq!(game().lv.game_rules.get(Rule::PLAYERS_SLEEPING_PERCENTAGE), 100, "新世界 players_sleeping_percentage 是 100");
    for percentage in [None, Some(100)] {
        let (mut g, mut w) = asleep(percentage);
        assert!(g.enough_sleeping(), "{percentage:?}：一个玩家睡着就够");
        let mut n = 0;
        while g.sleep.is_some() && n < 200 {
            quiet_tick(&mut g, &mut w);
            n += 1;
        }
        assert!(n < 200 && g.sleep.is_none(), "{percentage:?}：躺了 200 刻还没到早上");
        let now = g.time.now();
        assert!((24000.0..24100.0).contains(&now), "{percentage:?}：醒来该是早上，现在是 {now}（躺了 {n} 刻）");
        assert!(!said(&g, "Tempus fugit!"), "原版醒来没有提示");
    }
}

// commands-world-rules / 关于伤害和玩家的规则起作用（需求正文：大于 100 时不跳夜；`SleepStatus.sleepersNeeded`）
#[test]
fn 睡觉的比例的分界() {
    // 一个玩家：max(1, ⌈1 × p ÷ 100⌉)，p 不超过 100 都是 1 个，超过就是 2 个以上
    for (p, enough) in [(0, true), (1, true), (50, true), (100, true), (101, false), (150, false), (200, false), (1000, false)] {
        let (mut g, mut w) = asleep(Some(p));
        assert_eq!(g.enough_sleeping(), enough, "players_sleeping_percentage = {p}");
        // 睡够 100 刻：够就到早上，不够就和平时一样
        for n in 1..=100 {
            assert_eq!(g.time.now(), 14999.0 + n as f64, "players_sleeping_percentage = {p}：睡够 100 刻之前时间照常走");
            quiet_tick(&mut g, &mut w);
        }
        assert_eq!(g.time.now(), if enough { 24000.0 } else { 15100.0 }, "players_sleeping_percentage = {p}");
    }
    // 没睡着的时候这条规则不影响时间
    for p in [100, 101] {
        let mut g = game();
        set(&mut g, Rule::PLAYERS_SLEEPING_PERCENTAGE, p);
        g.time.set(15000.0);
        for _ in 0..200 {
            clock_tick(&mut g);
        }
        assert_eq!(g.time.now(), 15200.0, "players_sleeping_percentage = {p}");
    }
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 睡觉的比例凑不够（躺着的时候把规则改回来，接着就跳夜）
#[test]
fn 睡觉的比例改回来就跳夜() {
    let (mut g, mut w) = asleep(Some(101));
    for _ in 0..50 {
        quiet_tick(&mut g, &mut w);
    }
    assert!(g.sleep.is_some() && g.time.now() == 15050.0, "前提：躺了 50 刻，时间照常");
    set(&mut g, Rule::PLAYERS_SLEEPING_PERCENTAGE, 100);
    let mut n = 0;
    while g.sleep.is_some() && n < 200 {
        quiet_tick(&mut g, &mut w);
        n += 1;
    }
    let now = g.time.now();
    assert!(n < 200 && (24000.0..24100.0).contains(&now), "规则改回 100 以后该跳到早上，现在是 {now}（又躺了 {n} 刻）");
}

// ---------------- advance_time ----------------

// commands-world-rules / 关于世界更新的规则起作用 / 时间不走
#[test]
fn 时间不走() {
    let (mut g, mut w) = (game(), Flat::default());
    assert!(g.lv.game_rules.on(Rule::ADVANCE_TIME), "新世界 advance_time 是 true");
    g.time.set(1000.0);
    // 默认：时间和游戏刻都走
    let (ticks, level) = (g.ticks, g.lv.time);
    for _ in 0..100 {
        tick(&mut g, &mut w);
    }
    assert_eq!(g.time.now(), 1100.0, "默认：过 100 刻，一天里的时刻多 100");
    assert_eq!((g.ticks - ticks, g.lv.time - level), (100, 100), "默认：游戏刻多了 100");

    // 关掉：时刻不变，游戏刻照走
    set(&mut g, Rule::ADVANCE_TIME, 0);
    let (ticks, level) = (g.ticks, g.lv.time);
    for n in 1..=100 {
        tick(&mut g, &mut w);
        assert_eq!(g.time.now(), 1100.0, "advance_time 关着，第 {n} 刻时间走了");
        assert_eq!(g.time.view(0.5), 1100.0, "画面用的时刻也该停着");
    }
    assert_eq!((g.ticks - ticks, g.lv.time - level), (100, 100), "advance_time 关着：游戏刻照样多了 100");

    // 再打开：接着走
    set(&mut g, Rule::ADVANCE_TIME, 1);
    for _ in 0..100 {
        tick(&mut g, &mut w);
    }
    assert_eq!(g.time.now(), 1200.0, "再打开：接着走");
}

// commands-world-rules / 关于世界更新的规则起作用 / 时间不走（等地形加载、不跑刻的时候也不走）
#[test]
fn 时间不走_等地形的时候() {
    let mut g = game();
    g.time.set(1000.0);
    g.wait(1.0);
    assert_eq!(g.time.now(), 1020.0, "默认：等 1 秒，时间走 20 刻");
    set(&mut g, Rule::ADVANCE_TIME, 0);
    g.wait(5.0);
    assert_eq!(g.time.now(), 1020.0, "advance_time 关着：等的时候时间也不走");
}

// commands-world-rules / 关于世界更新的规则起作用 / 时间不走（夜里躺在床上也不拨钟）
#[test]
fn 时间不走_睡觉也不拨钟() {
    let (mut g, mut w) = asleep(None);
    set(&mut g, Rule::ADVANCE_TIME, 0);
    for n in 1..=200 {
        quiet_tick(&mut g, &mut w);
        assert_eq!(g.time.now(), 15000.0, "advance_time 关着，睡觉的第 {n} 刻时间动了");
    }
}

// ---------------- 钟停住、走得慢（`time pause`、`time rate`，openspec 变更 commands-scoreboard） ----------------

// commands-core / 改世界的命令 / 停住和快慢（`pass_time` 那一半：命令引擎把快慢写在 `lv.clock_rate`，停着是 0）
#[test]
fn 钟停住时时间不走() {
    let mut g = game();
    assert_eq!(g.lv.clock_rate, 1.0, "新世界照常走");
    g.time.set(1000.0);
    clock_tick(&mut g);
    assert_eq!(g.time.now(), 1001.0, "前提：默认一刻走 1");
    g.lv.clock_rate = 0.0;
    for n in 1..=20 {
        clock_tick(&mut g);
        assert_eq!((g.time.now(), g.time.view(0.5)), (1001.0, 1001.0), "停着，第 {n} 刻时间走了");
        assert!(!g.time.paused, "面板上的暂停是另一个开关，不能被动到");
    }
    g.lv.clock_rate = 1.0;
    for _ in 0..20 {
        clock_tick(&mut g);
    }
    assert_eq!(g.time.now(), 1021.0, "`time resume` 以后接着走");
}

// commands-core / 改世界的命令 / 停住和快慢（`time rate 0.5`，和时间服务给的快慢相乘）
#[test]
fn 钟走得慢一半() {
    struct Double;
    impl sim::hooks::TimeService for Double {
        fn rate(&self, _: &sim::hooks::TimeCtx) -> f64 {
            2.0
        }
    }
    static DOUBLE: sim::hooks::ModDef = sim::hooks::ModDef { id: "double", deps: &[], init: |r| r.time_service(Double) };
    let mut g = game();
    g.time.set(1000.0);
    g.lv.clock_rate = 0.5;
    for _ in 0..20 {
        clock_tick(&mut g);
    }
    assert_eq!(g.time.now(), 1010.0, "过 20 刻走 10");
    g.lv.hooks = std::sync::Arc::new(sim::hooks::build(&[&DOUBLE], &sim::hooks::Env::default()).expect("应能装上"));
    for _ in 0..20 {
        clock_tick(&mut g);
    }
    assert_eq!(g.time.now(), 1030.0, "时间服务给两倍，再过 20 刻走 20");
}

// commands-core / 改世界的命令 / 停住和快慢（停着时睡觉：时刻不动，睡够 100 刻直接到早上，照 `ServerLevel.tick` 的 moveToTimeMarker）
#[test]
fn 钟停住时睡觉照样到早上() {
    let (mut g, mut w) = asleep(None);
    g.lv.clock_rate = 0.0;
    let mut n = 0;
    while g.time.now() == 15000.0 && n < 200 {
        quiet_tick(&mut g, &mut w);
        n += 1;
    }
    assert_eq!(g.time.now(), 24000.0, "直接跳到早上，没有中间的时刻（躺了 {n} 刻）");
    assert!((100..=102).contains(&n), "睡够 100 刻才到早上，现在是第 {n} 刻");
    for _ in 0..5 {
        quiet_tick(&mut g, &mut w);
    }
    assert!(g.sleep.is_none(), "到早上就醒了");
    assert_eq!(g.time.now(), 24000.0, "醒了以后钟还是停着的");
    assert!(!g.time.paused, "面板上的暂停不能被动到");
}

// ---------------- 冻结 ----------------

// commands-world-rules / 刻速 / 冻结时世界不动（`pass_time` 那一半：一天里的时刻不变）
#[test]
fn 冻结时时间不走() {
    let mut g = game();
    g.time.set(1000.0);
    assert!(!g.lv.tick.is_frozen(), "新世界没有冻结");
    for _ in 0..100 {
        clock_tick(&mut g);
    }
    assert_eq!(g.time.now(), 1100.0, "默认：过 100 刻，时间多 100");

    // `tick freeze`
    g.lv.tick.set_frozen(true);
    for n in 1..=100 {
        clock_tick(&mut g);
        assert!(!g.lv.tick.runs(), "前提：冻结着，世界不动");
        assert_eq!((g.time.now(), g.time.view(0.5)), (1100.0, 1100.0), "冻结着，第 {n} 刻时间走了");
    }

    // `tick unfreeze`
    g.lv.tick.set_frozen(false);
    for _ in 0..100 {
        clock_tick(&mut g);
    }
    assert_eq!(g.time.now(), 1200.0, "解冻以后接着走");
}

// commands-world-rules / 刻速 / 冻结时走几刻（`pass_time` 那一半）
#[test]
fn 冻结时走几刻() {
    let mut g = game();
    g.time.set(1000.0);
    g.lv.tick.set_frozen(true);
    clock_tick(&mut g);
    assert_eq!(g.time.now(), 1000.0, "前提：冻结着不走");
    // `tick step 5`
    assert!(g.lv.tick.step_if_paused(5), "前提：冻结时能走刻");
    for _ in 0..100 {
        clock_tick(&mut g);
    }
    assert_eq!(g.time.now(), 1005.0, "冻结以后走 5 刻，再过 100 刻的时间：时间正好多 5");
    assert!(g.lv.tick.is_frozen(), "走完还是冻结的");
}

// commands-world-rules / 刻速 / 冻结时世界不动（夜里躺在床上，冻结着不跳夜）
#[test]
fn 冻结时睡觉不跳夜() {
    let (mut g, mut w) = asleep(None);
    g.lv.tick.set_frozen(true);
    for n in 1..=200 {
        quiet_tick(&mut g, &mut w);
        assert_eq!(g.time.now(), 15000.0, "冻结着，睡觉的第 {n} 刻时间动了");
    }
}
