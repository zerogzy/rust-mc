//! 场景测试：mod-damage-events（openspec 变更 mod-entity-ai，specs/mod-damage-events/spec.md）里 sim 能断言的场景。
//! 最后一个需求「Carry On 受伤时放下」在 Carry On 模组自己的测试里。
//!
//! 写法：
//! - 处理器都在本文件的 [`WATCH`] 里：每个事件先把看到的记进本线程的 [`LOG`]，再照本线程的 [`RULE`] 决定取消、改数、
//!   交命令。[`game`] 开头两样都清掉，所以并行的测试互不影响；
//! - 玩家受伤走 `Game::hurt_player`，玩家打生物走 `Mobs::hurt`（[`hit`]）；
//! - 玩家的受伤后事件由 `Game::tick` 分发，所以要看它就先走 1 刻；
//! - 玩家在 (0.5, 64, 0.5)，平地 y < 64 是石头。

use glam::{DVec3, IVec3};
use modtest::testai::{self, COWARD, STALKER};
use modtest::{Game, RulesDir, TEST_A, counter};
use sim::hooks::{AttachKey, Cmd, DeathSource, Holder, Living, LivingDamagePost, LivingDamagePre, LivingDeath, LivingIncomingDamage, MobDrops, ModDef, Prio, Registrar};
use sim::item::Stack;
use sim::level::{Event as Ev, View};
use sim::mob::{Act, Kind, Mob, PLAYER};
use sim::player::GameMode;
use sim::vitals::{Cause, Effect, Guard};
use std::cell::RefCell;
use world::BlockId;

// ---------------- 测试模组 ----------------

#[derive(Clone, Copy, Debug, PartialEq)]
enum Who {
    Player,
    Mob(Kind),
}

/// 处理器按调用顺序记下来的一条。`health` 是收到时的血量，`original` 是原来的伤害。
#[derive(Clone, Copy, Debug, PartialEq)]
enum Rec {
    Incoming { who: Who, source: Cause, original: f32 },
    Pre { who: Who, source: Cause, original: f32, now: f32 },
    Post { who: Who, source: Cause, lost: f32, health: f32 },
    Death { who: Who, source: DeathSource },
    Drops(Kind),
    /// 受伤前事件里读到的玩家脚下那格。
    Below(BlockId),
}

/// 本线程的处理器要做什么；默认只记录。
#[derive(Clone, Copy, Default)]
struct Rule {
    /// 受伤前事件：取消。
    cancel_incoming: bool,
    /// 受伤前事件：伤害改成这个数。
    amount: Option<f32>,
    /// 受伤前事件：无敌刻数改成这个数。
    invulnerability: Option<i32>,
    /// 受伤前事件：读玩家脚下那格。
    read_below: bool,
    /// 受伤前事件：交出“这个附件设在玩家身上，值 3”。
    set_counter: Option<AttachKey<u32>>,
    /// 扣血前事件：这时的伤害改成这个数。
    new_damage: Option<f32>,
    /// 死亡事件：还要取消几次。
    cancel_deaths: u32,
    /// 取消死亡时给的血量。
    set_health: Option<f32>,
}

thread_local! {
    static LOG: RefCell<Vec<Rec>> = const { RefCell::new(Vec::new()) };
    static RULE: RefCell<Rule> = RefCell::new(Rule::default());
}

fn log(r: Rec) {
    LOG.with(|l| l.borrow_mut().push(r));
}

/// 到现在为止的记录。
fn logged() -> Vec<Rec> {
    LOG.with(|l| l.borrow().clone())
}

fn rule() -> Rule {
    RULE.with(|r| *r.borrow())
}

fn set_rule(new: Rule) {
    RULE.with(|r| *r.borrow_mut() = new);
}

fn who(e: Living) -> Who {
    match e {
        Living::Player(_) => Who::Player,
        Living::Mob(m) => Who::Mob(m.kind),
    }
}

fn health(e: Living) -> f32 {
    match e {
        Living::Player(a) => a.player.vitals.health,
        Living::Mob(m) => m.health,
    }
}

static WATCH: ModDef = ModDef { id: "rmc_test_damage", deps: &[], init: init_watch };

fn init_watch(r: &mut Registrar) {
    r.on::<LivingIncomingDamage>(Prio::Normal, |ev, ctx| {
        log(Rec::Incoming { who: who(ev.entity), source: ev.source, original: ev.original_amount });
        let rule = rule();
        if rule.read_below
            && let Some(a) = ev.entity.player()
        {
            log(Rec::Below(ctx.block(a.player.pos.floor().as_ivec3() - IVec3::Y)));
        }
        if let Some(key) = rule.set_counter {
            ctx.cmd(Cmd::set_data(Holder::Player, key, 3));
        }
        if let Some(n) = rule.amount {
            ev.amount = n;
        }
        if let Some(n) = rule.invulnerability {
            ev.invulnerability_ticks = n;
        }
        if rule.cancel_incoming {
            ev.cancel = true;
        }
    });
    r.on::<LivingDamagePre>(Prio::Normal, |ev, _| {
        log(Rec::Pre { who: who(ev.entity), source: ev.source, original: ev.original_damage, now: ev.new_damage });
        if let Some(n) = rule().new_damage {
            ev.new_damage = n;
        }
    });
    r.on::<LivingDamagePost>(Prio::Normal, |ev, _| {
        log(Rec::Post { who: who(ev.entity), source: ev.source, lost: ev.new_damage, health: health(ev.entity) });
    });
    r.on::<LivingDeath>(Prio::Normal, |ev, _| {
        log(Rec::Death { who: who(ev.entity), source: ev.source });
        let mut rule = rule();
        if rule.cancel_deaths > 0 {
            rule.cancel_deaths -= 1;
            set_rule(rule);
            ev.cancel = true;
            ev.set_health = rule.set_health;
        }
    });
    r.on::<MobDrops>(Prio::Normal, |ev, _| log(Rec::Drops(ev.kind)));
}

// ---------------- 辅助 ----------------

/// 装了 `rmc_test_a`、`rmc_test_ai`、[`WATCH`] 的一局，处理器照 `rule` 办事。先走 1 刻，让 `Life` 记下玩家活着。
fn game(rule: Rule) -> (Game, RulesDir) {
    modtest::install_test_mods_with(&[&testai::MOD]);
    let rules = RulesDir::new();
    let mut g = Game::new(&[&TEST_A, &testai::MOD, &WATCH], rules.path()).unwrap_or_else(|e| panic!("建一局失败：{e}"));
    LOG.with(|l| l.borrow_mut().clear());
    set_rule(rule);
    g.tick(1);
    assert_eq!(logged(), [], "前提：什么都没发生时没有事件");
    let v = &g.player.vitals;
    assert_eq!((g.player.mode, v.health, v.cooldown, v.guard.armor), (GameMode::Survival, 20.0, 0, 0.0), "前提：生存模式、满血、没有无敌时间、没穿盔甲");
    (g, rules)
}

/// 护甲值 20、韧性 0。
fn wear_armor(g: &mut Game) {
    g.player.vitals.guard = Guard { armor: 20.0, toughness: 0.0, ..Guard::default() };
}

/// 在玩家东边 3 格放一头成年牛。
fn cow(g: &mut Game) -> u32 {
    let id = g.mobs.spawn(Kind::Cow, DVec3::new(3.5, 64.0, 0.5), false, false);
    assert_eq!((mob(g, id).health, mob(g, id).max_hp()), (10.0, 10.0), "前提：牛满血，血量 10");
    id
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

/// 玩家打编号 `id` 的生物一下；返回真的受伤了没有。
fn hit(g: &mut Game, id: u32, damage: f32) -> bool {
    let i = g.mobs.find(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"));
    let from = g.player.pos;
    g.mobs.hurt(&g.world, i, damage, PLAYER, Some(from), 0.4)
}

/// 生物掉出来的东西（`mobs.out`，`Mobs::tick` 不清它，由调用方取走）。
fn mob_drops(g: &Game) -> Vec<Stack> {
    g.mobs.out.events.iter().filter_map(|e| if let Ev::Throw { stack, .. } | Ev::Pop { stack, .. } = e { Some(stack.clone()) } else { None }).collect()
}

fn incoming() -> Vec<Rec> {
    logged().into_iter().filter(|r| matches!(r, Rec::Incoming { .. })).collect()
}

fn pres() -> Vec<Rec> {
    logged().into_iter().filter(|r| matches!(r, Rec::Pre { .. })).collect()
}

fn posts() -> Vec<Rec> {
    logged().into_iter().filter(|r| matches!(r, Rec::Post { .. })).collect()
}

/// 死亡事件里死的是谁，按先后。
fn deaths() -> Vec<Who> {
    logged().into_iter().filter_map(|r| if let Rec::Death { who, .. } = r { Some(who) } else { None }).collect()
}

/// 生物掉落事件的次数。
fn drop_events() -> usize {
    logged().iter().filter(|r| matches!(r, Rec::Drops(_))).count()
}

#[track_caller]
fn assert_near(got: f32, want: f32, what: &str) {
    assert!((got - want).abs() < 1e-4, "{what}应是 {want}，实际 {got}");
}

// ---------------- 受伤前事件 ----------------

// mod-damage-events / 受伤前事件 / 取消玩家的伤害
#[test]
fn cancel_player_damage() {
    let (mut g, _rules) = game(Rule { cancel_incoming: true, ..Rule::default() });
    let hurt = g.hurt_player(Cause::Cactus, 5.0);
    assert_eq!(incoming(), [Rec::Incoming { who: Who::Player, source: Cause::Cactus, original: 5.0 }], "前提：受伤前事件触发了，处理器取消了它");
    assert!(!hurt, "应返回“没有受伤”");
    assert_eq!(g.player.vitals.health, 20.0, "血量应还是 20");
    assert_eq!(g.player.vitals.cooldown, 0, "无敌时间应是 0");
    g.tick(1);
    assert_eq!(posts(), [], "受伤后事件不应触发");
}

// mod-damage-events / 受伤前事件 / 改玩家的伤害
#[test]
fn change_player_damage() {
    let (mut g, _rules) = game(Rule { amount: Some(2.0), ..Rule::default() });
    assert!(g.hurt_player(Cause::Cactus, 5.0), "应受了伤");
    assert_eq!(g.player.vitals.health, 18.0, "血量应是 18");
    assert_eq!(incoming(), [Rec::Incoming { who: Who::Player, source: Cause::Cactus, original: 5.0 }], "处理器看到原来的伤害应是 5，原因是仙人掌");
}

// mod-damage-events / 受伤前事件 / 改在护甲之前
#[test]
fn change_applies_before_armor() {
    let (mut g, _rules) = game(Rule { amount: Some(10.0), ..Rule::default() });
    wear_armor(&mut g);
    assert!(g.hurt_player(Cause::Cactus, 20.0), "应受了伤");
    assert_eq!(incoming(), [Rec::Incoming { who: Who::Player, source: Cause::Cactus, original: 20.0 }], "前提：原来的伤害是 20");
    assert_near(20.0 - g.player.vitals.health, 4.0, "扣掉的血");
}

/// 玩家打一头牛 3 点，之后走 20 刻：(打中了没有, 打前打后的血量和速度, 20 刻里逃跑过没有)。
fn hit_and_watch(rule: Rule) -> (bool, [(f32, DVec3); 2], bool) {
    let (mut g, _rules) = game(rule);
    let id = cow(&mut g);
    let state = |g: &Game| (mob(g, id).health, mob(g, id).vel);
    let before = state(&g);
    let hurt = hit(&mut g, id, 3.0);
    let after = state(&g);
    assert_eq!(incoming(), [Rec::Incoming { who: Who::Mob(Kind::Cow), source: Cause::PlayerAttack, original: 3.0 }], "前提：受伤前事件触发了一次");
    let mut fled = false;
    for _ in 0..20 {
        g.mob_ticks(1);
        fled |= mob(&g, id).doing() == Act::Flee;
    }
    (hurt, [before, after], fled)
}

// mod-damage-events / 受伤前事件 / 取消生物的伤害
#[test]
fn cancel_mob_damage() {
    // 受惊的倒计时在外面读不到，看它逃不逃跑
    let (hurt, [before, after], fled) = hit_and_watch(Rule::default());
    assert!(hurt && after.0 < before.0 && after.1 != before.1 && fled, "前提：不取消时掉血、被击退、逃跑");
    let (hurt, [before, after], fled) = hit_and_watch(Rule { cancel_incoming: true, ..Rule::default() });
    assert!(!hurt, "应返回“没有受伤”");
    assert_eq!(after, before, "牛的血量、速度都不应变");
    assert!(!fled, "牛不应受惊");
}

// mod-damage-events / 受伤前事件 / 改生物的伤害
#[test]
fn change_mob_damage() {
    let (mut g, _rules) = game(Rule { amount: Some(1.0), ..Rule::default() });
    let id = cow(&mut g);
    assert!(hit(&mut g, id, 3.0), "应打中了");
    assert_eq!(mob(&g, id).health, 9.0, "牛的血量应是 9");
}

// mod-damage-events / 受伤前事件 / 无敌时间能改
#[test]
fn change_invulnerability_ticks() {
    let (mut g, _rules) = game(Rule { invulnerability: Some(0), ..Rule::default() });
    assert!(g.hurt_player(Cause::Cactus, 3.0), "第一次应受伤");
    assert_eq!(g.player.vitals.health, 17.0, "前提：第一次扣了 3 点");
    assert!(g.hurt_player(Cause::Cactus, 3.0), "同一刻里第二次也应受伤");
    assert_eq!(g.player.vitals.health, 14.0, "血量应从 20 变成 14");
}

// mod-damage-events / 受伤前事件 / 免疫的不触发
#[test]
fn immune_does_not_fire() {
    let (mut g, _rules) = game(Rule::default());
    g.player.mode = GameMode::Creative;
    assert!(!g.hurt_player(Cause::Cactus, 5.0), "前提：创造模式不受伤");
    g.player.mode = GameMode::Survival;
    g.player.affect(Effect::FireResistance, 200, 0);
    assert!(g.player.vitals.has(Effect::FireResistance), "前提：有抗火");
    assert!(!g.hurt_player(Cause::Lava, 4.0), "前提：有抗火时岩浆不伤人");
    assert_eq!(incoming(), [], "受伤前事件一次也不应触发");
    // 去掉抗火就触发：上面不是因为没接上处理器
    g.player.remove_effect(Effect::FireResistance);
    assert!(g.hurt_player(Cause::Lava, 4.0), "没有抗火时岩浆伤人");
    assert_eq!(incoming(), [Rec::Incoming { who: Who::Player, source: Cause::Lava, original: 4.0 }]);
}

// mod-damage-events / 受伤前事件 / 处理器读得到世界
#[test]
fn handler_reads_world() {
    let (mut g, _rules) = game(Rule { read_below: true, ..Rule::default() });
    let gold = modtest::block("minecraft:gold_block");
    let below = IVec3::new(0, 63, 0);
    g.world.set(below, gold);
    assert_eq!(g.player.pos.floor().as_ivec3() - IVec3::Y, below, "前提：玩家站在金块上");
    assert!(g.hurt_player(Cause::Fall, 3.0), "前提：摔落受了伤");
    let read: Vec<Rec> = logged().into_iter().filter(|r| matches!(r, Rec::Below(_))).collect();
    assert_eq!(read, [Rec::Below(gold)], "处理器读到的应是 minecraft:gold_block");
}

// mod-damage-events / 受伤前事件 / 处理器交出的命令执行
#[test]
fn handler_command_runs() {
    let (mut g, _rules) = game(Rule::default());
    let key = counter(&g.hooks);
    set_rule(Rule { set_counter: Some(key), ..Rule::default() });
    assert!(!g.player.attachments.has_data(key), "前提：玩家身上没有这个附件");
    assert!(g.hurt_player(Cause::Cactus, 1.0), "前提：受了伤");
    assert_eq!(incoming().len(), 1, "前提：处理器交出了一次命令");
    g.tick(1);
    assert_eq!(g.player.attachments.get(key), Some(&3), "玩家身上的附件应是 3");
}

// ---------------- 扣血前事件 ----------------

// mod-damage-events / 扣血前事件 / 看到减过护甲的伤害
#[test]
fn pre_sees_damage_after_armor() {
    let (mut g, _rules) = game(Rule::default());
    wear_armor(&mut g);
    assert!(g.hurt_player(Cause::Cactus, 10.0), "前提：受了伤");
    let list = pres();
    let [Rec::Pre { who: Who::Player, source: Cause::Cactus, original, now }] = list[..] else { panic!("扣血前事件应恰好触发一次，是玩家、仙人掌：{list:?}") };
    assert_eq!(original, 10.0, "原来的伤害应是 10");
    assert_near(now, 4.0, "这时的伤害");
}

// mod-damage-events / 扣血前事件 / 改了就按改过的扣
#[test]
fn pre_changes_final_damage() {
    let (mut g, _rules) = game(Rule { new_damage: Some(6.0), ..Rule::default() });
    assert!(g.hurt_player(Cause::Cactus, 1.0), "玩家应受了伤");
    assert_eq!(g.player.vitals.health, 14.0, "玩家血量应是 14");
    let id = cow(&mut g);
    assert!(hit(&mut g, id, 1.0), "应打中了牛");
    assert_eq!(mob(&g, id).health, 4.0, "牛的血量应是 4");
}

// ---------------- 受伤后事件对生物也触发 ----------------

// mod-damage-events / 受伤后事件对生物也触发 / 打牛一下
#[test]
fn post_fires_for_cow() {
    let (mut g, _rules) = game(Rule::default());
    let id = cow(&mut g);
    assert!(hit(&mut g, id, 3.0), "前提：打中了");
    assert_eq!(posts(), [Rec::Post { who: Who::Mob(Kind::Cow), source: Cause::PlayerAttack, lost: 3.0, health: 7.0 }], "应当场收到 1 次：牛、血量 7、玩家攻击、扣掉 3");
}

// mod-damage-events / 受伤后事件对生物也触发 / 生物打生物
#[test]
fn post_fires_for_mob_hit_by_mob() {
    let (mut g, _rules) = game(Rule::default());
    let [stalker, coward] = [STALKER, COWARD].map(|n| Kind::named(n).unwrap_or_else(|| panic!("按全名查得到 {n}")));
    let by = g.mobs.spawn(stalker, DVec3::new(5.5, 64.0, 5.5), false, false);
    let victim = g.mobs.spawn(coward, DVec3::new(6.5, 64.0, 5.5), false, false);
    let (from, i) = (mob(&g, by).pos, g.mobs.find(victim).expect("找得到 coward"));
    assert!(g.mobs.hurt(&g.world, i, 3.0, by, Some(from), 0.4), "前提：打中了");
    let list = posts();
    let [Rec::Post { who, source, .. }] = list[..] else { panic!("应恰好收到 1 次：{list:?}") };
    assert_eq!(who, Who::Mob(coward), "实体应是 coward");
    assert_eq!(source, Cause::Mob(stalker), "原因应是被 stalker 打的");
}

// mod-damage-events / 受伤后事件对生物也触发 / 摔落
#[test]
fn post_fires_for_fall() {
    let (mut g, _rules) = game(Rule::default());
    let id = g.mobs.spawn(Kind::Cow, DVec3::new(3.5, 74.0, 0.5), false, false);
    assert_eq!(g.world.block(IVec3::new(3, 63, 0)), world::STONE, "前提：下面是石头，离牛 10 格");
    g.mob_ticks(60);
    let m = mob(&g, id);
    assert!((m.pos.y - 64.0).abs() < 1e-6, "前提：牛落到了地面，现在 y = {}", m.pos.y);
    let list = posts();
    let [Rec::Post { who, source, .. }] = list[..] else { panic!("应恰好收到 1 次：{list:?}") };
    assert_eq!((who, source), (Who::Mob(Kind::Cow), Cause::Fall), "应是牛，原因是摔落");
}

// mod-damage-events / 受伤后事件对生物也触发 / 无敌时间里挨打不触发
#[test]
fn post_does_not_fire_while_invulnerable() {
    let (mut g, _rules) = game(Rule::default());
    let id = cow(&mut g);
    assert!(hit(&mut g, id, 3.0), "前提：第一下打中了");
    assert!(!hit(&mut g, id, 3.0), "前提：第二下落在无敌时间里");
    assert_eq!(posts().len(), 1, "受伤后事件应只收到 1 次：{:?}", posts());
}

// ---------------- 死亡能取消 ----------------

// mod-damage-events / 死亡能取消 / 玩家不死
#[test]
fn player_death_cancelled() {
    let (mut g, _rules) = game(Rule { cancel_deaths: u32::MAX, set_health: Some(1.0), ..Rule::default() });
    let diamond = Some(modtest::stack("diamond", 1));
    g.held = diamond.clone();
    g.player.vitals.health = 2.0;
    g.hurt_player(Cause::Cactus, 5.0);
    assert_eq!(deaths(), [Who::Player], "前提：死亡事件当场触发了，处理器取消了它");
    // 当场和下一刻都要活着
    for when in ["受伤后", "再走 1 刻后"] {
        assert!(g.player.alive(), "{when}玩家应活着");
        assert_eq!(g.player.vitals.health, 1.0, "{when}血量应是 1");
        assert_eq!(g.held, diamond, "{when}手上的东西应还在");
        assert!(g.drops().is_empty(), "{when}不应掉东西：{:?}", g.drops());
        g.tick(1);
    }
    assert_eq!(deaths(), [Who::Player], "死亡事件不应再触发");
}

// mod-damage-events / 死亡能取消 / 生物不死
#[test]
fn mob_death_cancelled() {
    let (mut g, _rules) = game(Rule { cancel_deaths: u32::MAX, set_health: Some(4.0), ..Rule::default() });
    let id = cow(&mut g);
    let i = g.mobs.find(id).expect("找得到牛");
    g.mobs.list[i].health = 3.0;
    hit(&mut g, id, 10.0);
    assert_eq!(deaths(), [Who::Mob(Kind::Cow)], "前提：死亡事件触发了，处理器取消了它");
    assert!(mob(&g, id).alive(), "牛应活着");
    assert_eq!(mob(&g, id).health, 4.0, "牛的血量应是 4");
    assert!(mob_drops(&g).is_empty(), "不应有掉落物：{:?}", mob_drops(&g));
    assert_eq!(drop_events(), 0, "生物掉落事件不应触发");
}

// mod-damage-events / 死亡能取消 / 取消了没给血量的生物
#[test]
fn mob_death_cancelled_without_health() {
    let (mut g, _rules) = game(Rule { cancel_deaths: u32::MAX, set_health: None, ..Rule::default() });
    let id = cow(&mut g);
    hit(&mut g, id, 100.0);
    assert_eq!(deaths(), [Who::Mob(Kind::Cow)], "前提：死亡事件触发了，处理器取消了它");
    assert!(g.mobs.get(id).is_some(), "前提：牛还没消失");
    for t in 1..=25 {
        g.mob_ticks(1);
        assert!(mob_drops(&g).is_empty(), "第 {t} 刻不应有掉落物：{:?}", mob_drops(&g));
    }
    assert!(g.mobs.get(id).is_none(), "牛应不在了");
}

// mod-damage-events / 死亡能取消 / 不取消照常死
#[test]
fn deaths_not_cancelled() {
    let (mut g, _rules) = game(Rule::default());
    let id = cow(&mut g);
    assert!(hit(&mut g, id, 100.0), "前提：打中了");
    assert!(!mob(&g, id).alive(), "牛应死了");
    assert!(!mob_drops(&g).is_empty(), "牛应照常掉东西");
    g.player.vitals.health = 2.0;
    assert!(g.hurt_player(Cause::Cactus, 5.0), "前提：玩家受了伤");
    g.tick(1);
    assert!(!g.player.alive(), "玩家应死了");
    assert_eq!(deaths(), [Who::Mob(Kind::Cow), Who::Player], "死亡事件应一共收到 2 次");
}

// mod-damage-events / 死亡能取消 / 不死以后还能再死
#[test]
fn can_die_after_cancelled_death() {
    let (mut g, _rules) = game(Rule { cancel_deaths: 1, set_health: Some(1.0), ..Rule::default() });
    g.hurt_player(Cause::Cactus, 100.0);
    assert!(g.player.alive(), "第一次应活着");
    assert_eq!(g.player.vitals.health, 1.0, "前提：血量是处理器给的 1");
    assert_eq!(deaths(), [Who::Player], "前提：第一次的死亡事件触发了");
    for _ in 0..20 {
        g.tick(1);
        // 无敌时间在 Player::live 里倒数，Game::tick 不走它
        g.player.live(&g.world);
    }
    assert!(g.player.alive(), "前提：隔了 20 刻还活着");
    assert_eq!(g.player.vitals.cooldown, 0, "前提：无敌时间过了");
    g.hurt_player(Cause::Cactus, 100.0);
    g.tick(1);
    assert!(!g.player.alive(), "第二次应死了");
    assert_eq!(deaths(), [Who::Player, Who::Player], "死亡事件应收到 2 次");
}
