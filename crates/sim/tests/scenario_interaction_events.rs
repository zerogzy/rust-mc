//! 场景测试：interaction-events 在 sim 这一层的部分（openspec 变更 mod-interaction-events，specs/interaction-events/spec.md）。
//!
//! 照 design.md D14：用 `modtest::Game`，测试模组是本文件里的 `ModDef` 常量。玩家受伤、死亡由 `Game::tick`
//! 每刻调 `sim::hooks::life_events` 分发（design.md D6），所以玩家受伤以后推进 1 刻再看；生物死亡走 `Game::kill`
//! （`Mobs::hurt` 的真实入口）。
//!
//! 摔落是真摔：把玩家放到地面（y = 64）上方，`Game::walk` 让 `Player::tick` 落地结算摔落伤害
//! （伤害 = ⌊摔落距离 − 3⌋：从 y = 70.5 落下摔 6.5 格扣 3 点，从 y = 72.5 落下摔 8.5 格扣 5 点）。
//! 每个测试在摔之前先推进 1 刻：`Life` 第一刻只记下"活没活着"、不触发死亡（进世界时按当时的状态初始化）。
//!
//! 不在这一层的场景（命令扣的血也触发、重生、右键实体、攻击、挖掘速度、捡起、丢出）在 client 的
//! `scenario_interaction_events` 模块里。
//!
//! cargo 的测试多线程并行跑：处理器的记录写进 `thread_local!`，每个测试开头清空。
//! 处理器在测试自己的线程里同步调用，所以每个测试看到的只是自己的记录。

use glam::DVec3;
use modtest::{Game, RulesDir};
use sim::hooks::{DeathSource, Living, LivingDamagePost, LivingDeath, MobDrops, ModDef, Prio, Registrar};
use sim::mob::Kind;
use sim::player::{GameMode, Keys};
use sim::vitals::Cause;
use std::cell::RefCell;

// ---------------- 测试模组 ----------------

/// 死的是谁。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dead {
    Player,
    /// 生物：种类、是不是幼年。
    Mob(Kind, bool),
}

/// 处理器按调用顺序记下来的一条。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rec {
    /// 受伤事件：原因、扣掉的血量、收到时玩家的血量。
    Hurt(Cause, f32, f32),
    /// 死亡事件：死的是谁、死因。
    Death(Dead, DeathSource),
    /// 生物掉落事件：种类、是不是玩家杀的。
    Drops(Kind, bool),
}

thread_local! {
    static LOG: RefCell<Vec<Rec>> = const { RefCell::new(Vec::new()) };
}

fn log(r: Rec) {
    LOG.with(|l| l.borrow_mut().push(r));
}

fn take_log() -> Vec<Rec> {
    LOG.with(|l| std::mem::take(&mut *l.borrow_mut()))
}

/// 订阅受伤、死亡、生物掉落事件，按调用顺序记进 [`LOG`]。
fn init_watch(r: &mut Registrar) {
    r.on::<LivingDamagePost>(Prio::Normal, |ev, _| {
        // 生物的受伤后事件归 mod-damage-events（mod-entity-ai 起也触发），这里只记玩家的
        if let Some(who) = ev.entity.player() {
            log(Rec::Hurt(ev.source, ev.new_damage, who.player.vitals.health));
        }
    });
    r.on::<LivingDeath>(Prio::Normal, |ev, _| {
        let who = match ev.entity {
            Living::Player(_) => Dead::Player,
            Living::Mob(m) => Dead::Mob(m.kind, m.baby()),
        };
        log(Rec::Death(who, ev.source));
    });
    r.on::<MobDrops>(Prio::Normal, |ev, _| log(Rec::Drops(ev.kind, ev.by_player)));
}

static WATCH: ModDef = ModDef { id: "rmc_test_watch", deps: &[], init: init_watch };

// ---------------- 辅助 ----------------

/// 建一局，装上 [`WATCH`]，清空记录；先推进 1 刻让 `Life` 记下玩家活着。
fn game(rules: &RulesDir) -> Game {
    let mut g = Game::new(&[&WATCH], rules.path()).expect("建得起来");
    take_log();
    g.tick(1);
    assert!(take_log().is_empty(), "什么都没发生时不该有事件");
    g
}

/// 把玩家放到 (0.5, `y`, 0.5)、静止，按空键走 60 刻让他落到 y = 64 的地面上。
fn fall_from(g: &mut Game, y: f64) {
    let p = DVec3::new(0.5, y, 0.5);
    g.player.pos = p;
    g.player.old_pos = p;
    g.player.delta = DVec3::ZERO;
    g.player.fall_distance = 0.0;
    g.walk(Keys::default(), 60);
    assert!((g.player.pos.y - 64.0).abs() < 1e-6, "玩家应该落到地面上，现在 y = {}", g.player.pos.y);
}

fn deaths(l: &[Rec]) -> usize {
    l.iter().filter(|r| matches!(r, Rec::Death(..))).count()
}

// ---------------- 玩家受伤事件 ----------------

// interaction-events / 玩家受伤事件 / 摔伤
#[test]
fn fall_damage_fires_once() {
    let rules = RulesDir::new();
    let mut g = game(&rules);
    assert_eq!(g.player.mode, GameMode::Survival);
    assert_eq!(g.player.vitals.health, 20.0);
    // 摔 6.5 格：⌊6.5 − 3⌋ = 3 点摔落伤害
    fall_from(&mut g, 70.5);
    assert_eq!(g.player.vitals.health, 17.0, "真摔应该正好扣 3 点");
    g.tick(1);
    assert_eq!(take_log(), vec![Rec::Hurt(Cause::Fall, 3.0, 17.0)]);
}

// interaction-events / 玩家受伤事件 / 没受伤不触发
#[test]
fn creative_fall_fires_nothing() {
    let rules = RulesDir::new();
    let mut g = game(&rules);
    g.player.mode = GameMode::Creative;
    fall_from(&mut g, 70.5);
    assert_eq!(g.player.vitals.health, 20.0, "创造模式不掉血");
    g.tick(1);
    assert_eq!(take_log(), vec![]);
}

// ---------------- 死亡事件 ----------------

// interaction-events / 死亡事件 / 生物死亡在掉落之前
#[test]
fn mob_death_before_drops() {
    let rules = RulesDir::new();
    let mut g = game(&rules);
    let id = g.mobs.spawn(Kind::Sheep, DVec3::new(0.5, 64.0, 3.5), false, false);
    g.kill(id, true);
    assert_eq!(take_log(), vec![Rec::Death(Dead::Mob(Kind::Sheep, false), DeathSource::Mob { by_player: true }), Rec::Drops(Kind::Sheep, true)]);
}

// interaction-events / 死亡事件 / 玩家死亡
#[test]
fn player_death_after_hurt() {
    let rules = RulesDir::new();
    let mut g = game(&rules);
    g.player.vitals.health = 2.0;
    // 摔 8.5 格：⌊8.5 − 3⌋ = 5 点摔落伤害
    fall_from(&mut g, 72.5);
    assert!(!g.player.alive(), "血量 2 受 5 点应该死了");
    g.tick(1);
    // 规格这个场景只要先后和死因；扣掉的血量（5 还是剩下的 2）由「摔伤」场景守，这里不断言
    let l = take_log();
    assert_eq!(l.len(), 2, "应该是受伤一次、死亡一次：{l:?}");
    assert!(matches!(l[0], Rec::Hurt(Cause::Fall, _, _)), "第一条应该是摔落的受伤事件：{l:?}");
    assert_eq!(l[1], Rec::Death(Dead::Player, DeathSource::Damage(Cause::Fall)));
}

// interaction-events / 死亡事件 / 一次死亡只触发一次
#[test]
fn player_death_fires_once() {
    let rules = RulesDir::new();
    let mut g = game(&rules);
    g.player.vitals.health = 2.0;
    fall_from(&mut g, 72.5);
    assert!(!g.player.alive());
    g.tick(1);
    let mut l = take_log();
    assert_eq!(deaths(&l), 1, "死后推进 1 刻应该收到 1 次死亡事件：{l:?}");
    // 不重生，再推进 40 刻
    g.tick(40);
    l.extend(take_log());
    assert_eq!(deaths(&l), 1, "一次死亡只触发一次：{l:?}");
}
