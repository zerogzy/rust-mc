//! 场景测试：compat-bridge-hooks 里「受伤和死亡事件」「收得到取消了的事件」（openspec 变更 bridge-hooks，specs/compat-bridge-hooks/spec.md）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_damage`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 约定：
//! - 测试模组 `rmc_test_damage` 的监听把看到的事写进日志（[`said`]），各行的写法、每种模式做什么见它的 `DamageMod.java`；
//! - 模式用 [`Mode`] 换，丢掉时换回 off（世界是共用的）；
//! - 伤害用仙人掌的：护甲减得了，不随难度变，也不归哪条游戏规则管；
//! - 玩家的 `LivingDamageEvent.Post` 最迟下一刻发，所以打完走一刻再看；
//! - 期望值来自规格。

mod common;

use common::table::Table;
use common::*;
use game::access::Sight;
use glam::{DVec3, IVec3};
use modtest::Game;
use sim::item::{Slot, Stack};
use sim::level::View;
use sim::mob::Kind;
use sim::mob::types::Attribute;
use sim::place::Edits;
use sim::player::Player;
use sim::vitals::{Cause, Guard};
use world::AIR;
use world::blocks::reg;
use world::log::Capture;

/// 测试模组的 modId。
const MOD: &str = "rmc_test_damage";

/// 放猪的地方。
const AT: DVec3 = DVec3::new(2.5, 64.0, 4.5);

/// 算过护甲的伤害（f32）的误差。
const EPS: f32 = 1e-5;

// ---------------- 建局和操作 ----------------

/// 在这一局的世界里做一次操作，改动写回世界（照 `scenario_compat_bridge_items.rs`）。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits, &Player, &mut Slot) -> R) -> R {
    let Game { world, lv, player, held, .. } = g;
    let mut e = Edits::new(&*world, lv);
    let r = f(&mut e, player, held);
    e.flush();
    let changed = e.finish();
    drop(e);
    for (p, b) in changed {
        world.set(IVec3::from(p), b);
    }
    r
}

/// 另开一局，对空使用 `mode_<name>`，返回模组说的话。物品不在、没带行为时是 None（不 panic：丢 [`Mode`] 时也要用）。
fn set_mode(s: &Started, name: &str) -> Option<Vec<String>> {
    let log = Capture::start();
    let mut g = game(s);
    g.held = Some(Stack::named(&format!("{MOD}:mode_{name}"), 1)?);
    edit(&mut g, |e, who, held| e.mod_item_use(held, who, false, false))?;
    Some(said(&log.lines()))
}

/// 测试模组现在的模式；丢掉时换回 off。
struct Mode(&'static Started);

impl Mode {
    fn on(s: &'static Started, name: &str) -> Self {
        let m = Self(s);
        assert_eq!(set_mode(s, name), Some(vec![format!("mode {name}")]), "应换到 {name}，启动日志：{:#?}", s.log);
        m
    }
}

impl Drop for Mode {
    fn drop(&mut self) {
        let got = set_mode(self.0, "off");
        if !std::thread::panicking() {
            assert_eq!(got, Some(vec!["mode off".to_string()]), "应换回 off");
        }
    }
}

/// 开一局，放一只猪，走一刻（第一刻只记下玩家活着）。返回猪的编号。
fn with_pig(s: &Started) -> (Game, u32) {
    let mut g = game(s);
    let pig = g.mobs.spawn(Kind::Pig, AT, false, false);
    g.tick(1);
    (g, pig)
}

/// 猪受一次伤，返回引擎说伤没伤到。
fn hurt_pig(g: &mut Game, pig: u32, damage: f32) -> bool {
    let i = g.mobs.find(pig).expect("猪还在");
    g.mobs.hurt_from(&g.world, i, damage, Cause::Cactus, 0, None, 0.0)
}

fn pig_health(g: &Game, pig: u32) -> f32 {
    g.mobs.get(pig).expect("猪还在").health
}

/// 猪和玩家先后各受一次 `damage`，再走一刻。返回 (猪掉的血, 玩家掉的血, 说的话)。
fn hurt_both(g: &mut Game, pig: u32, damage: f32) -> (f32, f32, Vec<String>) {
    let (a, b) = (pig_health(g, pig), g.player.vitals.health);
    let log = Capture::start();
    hurt_pig(g, pig, damage);
    g.hurt_player(Cause::Cactus, damage);
    let lost = (a - pig_health(g, pig), b - g.player.vitals.health);
    g.tick(1);
    (lost.0, lost.1, said(&log.lines()))
}

// ---------------- 受伤和死亡事件 ----------------

/// compat-bridge-hooks / 受伤和死亡事件 / 取消伤害
#[test]
fn cancelled_damage_does_nothing() {
    let (s, _g) = shared(MOD);
    // 对照：没人取消时三个事件玩家和生物都发，血照掉
    let (mut g, pig) = with_pig(s);
    let (a, b, lines) = hurt_both(&mut g, pig, 3.0);
    assert_eq!((a, b), (3.0, 3.0), "前提：没取消时各掉 3 点");
    let all = |who: &str| ["incoming", "pre", "post"].map(|e| format!("{e} {who} 3.0 3.0"));
    assert_eq!(lines, [all("minecraft:pig"), all("player")].concat(), "三个事件玩家和生物都发");

    let _mode = Mode::on(s, "cancel");
    let (mut g, pig) = with_pig(s);
    let (a, b, lines) = hurt_both(&mut g, pig, 3.0);
    assert_eq!((a, b), (0.0, 0.0), "取消了，都不该掉血");
    assert_eq!(lines, ["incoming minecraft:pig 3.0 3.0", "incoming player 3.0 3.0"], "取消了，Pre、Post 都不该发");
}

/// compat-bridge-hooks / 受伤和死亡事件 / 改伤害（需求正文：玩家也一样）
#[test]
fn both_events_change_the_damage() {
    let (s, _g) = shared(MOD);
    let _mode = Mode::on(s, "change");
    let (mut g, pig) = with_pig(s);
    let (a, b, lines) = hurt_both(&mut g, pig, 3.0);
    let want = |who: &str| [format!("incoming {who} 3.0 3.0"), format!("pre {who} 6.0 3.0"), format!("post {who} 2.0 3.0")];
    assert_eq!(lines, [want("minecraft:pig"), want("player")].concat(), "Pre 看到改成的 6，Post 里扣掉的是 2");
    assert_eq!((a, b), (2.0, 2.0), "应按后一个改的掉 2 点");
}

/// compat-bridge-hooks / 受伤和死亡事件（需求正文：`LivingIncomingDamageEvent` 在护甲之前，`Pre` 在护甲之后、扣血之前）
#[test]
fn incoming_is_before_armor_and_pre_after() {
    let (s, _g) = shared(MOD);
    // 猪和玩家都是 20 点护甲、没有韧性
    let armored = || {
        let (mut g, pig) = with_pig(s);
        let i = g.mobs.find(pig).unwrap();
        g.mobs.list[i].set_attribute_base(Attribute::Armor, Some(20.0));
        g.player.vitals.guard = Guard { armor: 20.0, ..Guard::default() };
        (g, pig)
    };
    // CombatRules.getDamageAfterAbsorb：10 点伤害 × (1 − (20 − 10 / 2) / 25) = 4
    let (mut g, pig) = armored();
    let (a, b, lines) = hurt_both(&mut g, pig, 10.0);
    for (who, lost) in [("minecraft:pig", a), ("player", b)] {
        assert!(lines.contains(&format!("incoming {who} 10.0 10.0")), "{who} 的 incoming 应是没减过护甲的 10：{lines:?}");
        let head = format!("pre {who} ");
        let pre = lines.iter().find_map(|l| l.strip_prefix(&head)).unwrap_or_else(|| panic!("{who} 应有 Pre：{lines:?}"));
        let (now, original) = pre.split_once(' ').expect("两个数");
        let now: f32 = now.parse().expect("是个数");
        assert!((now - 4.0).abs() < EPS, "{who} 的 Pre 应是减过护甲的 4，是 {now}");
        assert_eq!(original, "10.0", "{who} 的 Pre 里原来的伤害");
        assert!((lost - 4.0).abs() < EPS, "{who} 应掉 4 点，掉了 {lost}");
    }

    // 前一个改过的还要过护甲：6 × (1 − (20 − 6 / 2) / 25) = 1.92；后一个改的就是最后扣的，不再减
    let _mode = Mode::on(s, "change");
    let (mut g, pig) = armored();
    let (a, b, lines) = hurt_both(&mut g, pig, 3.0);
    for who in ["minecraft:pig", "player"] {
        let head = format!("pre {who} ");
        let now: f32 = lines.iter().find_map(|l| l.strip_prefix(&head)?.split(' ').next()?.parse().ok()).unwrap_or_else(|| panic!("{who} 应有 Pre：{lines:?}"));
        assert!((now - 1.92).abs() < EPS, "{who} 的 Pre 应是 6 减过护甲的 1.92，是 {now}");
    }
    assert_eq!((a, b), (2.0, 2.0), "Pre 改成 2，就掉 2 点");
}

/// compat-bridge-hooks / 受伤和死亡事件（需求正文：能改无敌刻数）
#[test]
fn incoming_changes_invulnerability_ticks() {
    let (s, _g) = shared(MOD);
    // 紧接着的两下同样的伤害，返回猪、玩家一共各掉多少
    let twice = || {
        let (mut g, pig) = with_pig(s);
        let (a, b) = (pig_health(&g, pig), g.player.vitals.health);
        for _ in 0..2 {
            hurt_pig(&mut g, pig, 3.0);
            g.hurt_player(Cause::Cactus, 3.0);
        }
        (a - pig_health(&g, pig), b - g.player.vitals.health)
    };
    assert_eq!(twice(), (3.0, 3.0), "前提：平常第二下在无敌时间里");
    let _mode = Mode::on(s, "no_invul");
    assert_eq!(twice(), (6.0, 6.0), "无敌刻数改成 0，第二下也该掉血");
}

/// 真的一局：玩家带着钻石，旁边一只猪，各受到致命伤，再走 3 刻。返回这一局、猪的编号、打完当场的血量（猪, 玩家）。
fn mortal_wounds(s: &Started) -> (Table, u32, (f32, f32)) {
    let mut t = Table::new(s);
    *t.g.inv.hand(false) = Stack::named("diamond", 5);
    assert!(t.g.inv.hand(false).is_some(), "前提：有钻石");
    let pig = t.g.mobs.spawn(Kind::Pig, AT, false, false);
    // 每刻里把受伤事件要用的东西同步给玩家
    t.ticks(1);
    let i = t.g.mobs.find(pig).expect("猪还在");
    assert!(t.g.mobs.hurt_from(&Sight(&t.w), i, 100.0, Cause::Cactus, 0, None, 0.0), "前提：伤得到猪");
    assert!(t.g.player.hurt_in(&Sight(&t.w), Cause::Cactus, 100.0), "前提：伤得到玩家");
    let health = (t.g.mobs.get(pig).expect("猪还在").health, t.g.player.vitals.health);
    t.ticks(3);
    (t, pig, health)
}

/// compat-bridge-hooks / 受伤和死亡事件 / 不死
#[test]
fn cancelled_death_keeps_both_alive() {
    let (s, _g) = shared(MOD);
    // 对照：没人取消时都死、都掉东西
    let log = Capture::start();
    let (t, pig, _) = mortal_wounds(s);
    assert!(!t.g.player.alive() && t.g.mobs.get(pig).is_none_or(|m| !m.alive()), "前提：没人取消时都死了");
    let names: Vec<&str> = t.g.drops.list.iter().map(|d| d.stack.name()).collect();
    assert!(names.contains(&"diamond") && names.contains(&"porkchop"), "前提：没人取消时地上有玩家和猪掉的东西：{names:?}");
    assert_eq!(said(&log.lines()).iter().filter(|l| l.starts_with("death ")).count(), 2, "前提：各发一次死亡事件");
    drop(t);

    let _mode = Mode::on(s, "spare");
    let log = Capture::start();
    let (t, pig, health) = mortal_wounds(s);
    let deaths: Vec<String> = said(&log.lines()).into_iter().filter(|l| l.starts_with("death ")).collect();
    assert_eq!(deaths, ["death minecraft:pig", "death player"], "死亡事件各发一次");
    assert_eq!(health, (4.0, 4.0), "取消了死亡、给了 4 点血");
    assert!(t.g.player.alive(), "玩家应活着");
    assert!(t.g.mobs.get(pig).is_some_and(|m| m.alive()), "猪应活着");
    assert_eq!(t.g.drops.list.iter().map(|d| d.stack.name()).collect::<Vec<_>>(), Vec::<&str>::new(), "地上不该有东西");
    assert_eq!(t.g.inv.items[0], Stack::named("diamond", 5), "玩家的东西应还在身上");
}

// ---------------- 收得到取消了的事件 ----------------

/// 挖 `block`，返回 (挖没挖掉, 监听按先后说的名字)。
fn break_block(s: &Started, block: &str) -> (bool, Vec<String>) {
    let p = IVec3::new(5, 64, 5);
    let mut g = game(s);
    g.world.set(p, reg().default_of(block).unwrap_or_else(|| panic!("注册表里没有方块 {block}")));
    let log = Capture::start();
    let dug = g.dig(p);
    assert_eq!(dug, View::block(&g.world, p) == AIR, "挖没挖掉和世界里的应一样");
    (dug, said(&log.lines()).iter().filter_map(|l| l.strip_prefix("break ").map(str::to_string)).collect())
}

/// compat-bridge-hooks / 收得到取消了的事件 / 改回来
///
/// 甲、乙、丙、丁是 a、b、c、d。丁没说要收，但排在改回来以后，那时事件没有取消，照常收到。
#[test]
fn receiver_uncancels_the_event() {
    let (s, _g) = shared(MOD);
    let (dug, heard) = break_block(s, "cobblestone");
    assert_eq!(heard, ["a", "c", "d"], "甲、丙被调，乙没有");
    assert!(dug, "事件最后没有取消，应挖得掉");
}

/// compat-bridge-hooks / 收得到取消了的事件（需求正文：收得到，不改回来的还是取消的）
#[test]
fn receiving_alone_keeps_it_cancelled() {
    let (s, _g) = shared(MOD);
    let (dug, heard) = break_block(s, "bricks");
    assert_eq!(heard, ["a", "c"]);
    assert!(!dug, "没人改回来，应挖不掉");
}

/// compat-bridge-hooks / 收得到取消了的事件（需求正文：登记时说了的，`@SubscribeEvent(receiveCanceled = true)` 也是登记）
#[test]
fn annotated_receiver_uncancels_too() {
    let (s, _g) = shared(MOD);
    let (dug, heard) = break_block(s, "stone_bricks");
    assert_eq!(heard, ["a", "c"]);
    assert!(dug, "事件最后没有取消，应挖得掉");
}

/// compat-bridge-hooks / 收得到取消了的事件（需求正文说的是"本模组前面的监听"，没有限定同一档）
#[test]
fn receiver_in_a_later_priority_uncancels() {
    let (s, _g) = shared(MOD);
    let (dug, heard) = break_block(s, "sandstone");
    assert_eq!(heard, ["a", "c"], "甲在 HIGH 取消，乙在 NORMAL 没说要收，丙在 LOW 要收");
    assert!(dug, "事件最后没有取消，应挖得掉");
}
