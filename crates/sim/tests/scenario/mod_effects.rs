//! 场景测试：mod-effects、mod-particles 在 sim 这一层的部分（openspec 变更 mod-effects-particles，
//! specs/mod-effects/spec.md、specs/mod-particles/spec.md；设计见 design.md D1～D8、D11）。
//!
//! 测试模组是 `modtest::TEST_A`（`rmc_test_a`，效果和粒子见 `modtest::testfx`），启动失败的几个场景用本文件里的 `ModDef`。
//! 走法：
//! - 玩家：命令交给 `Game::apply`，每刻用 `Game::live`；
//! - 生物：命令交给 `Game::apply`，每刻用 `Game::mob_ticks`，按编号找生物；
//! - “没有多出生物”用 `Game::tick`：执行生物命令，不走生物更新，也就没有自然生成。
//!
//! 不在这一层的场景：图标怎么画、从 jar 里读贴图和文字、粒子的样子和每刻变化，由 client 层的测试负责；效果的存档、虚弱、
//! 爆炸伤生物和玩家、Spooky Foods 的食物不在本文件里。
//!
//! cargo 的测试多线程并行跑：回调记录是 `thread_local!`，每个测试开头清空。

use glam::{DVec3, IVec3};
use modtest::{FxCall, Game, RulesDir, TEST_A, block, clear_fx_calls, fx_calls};
use sim::effect::{EffectCtx, EffectFlags, MobEffect, MobEffectCategory, MobEffectInstance, MobEffectProps};
use sim::hooks::{Cmd, Env, ExplosionInteraction, MobSpawn, ModDef, Prio, Registrar, Why, build};
use sim::mob::Kind;
use sim::particle::ParticleCmd;
use sim::vitals::{Cause, Effect};
use std::cell::RefCell;
use world::{AIR, Identifier, STONE};

// ---------------- 辅助 ----------------

/// 建一局，清空回调记录。`RulesDir` 要留到测试结束。
fn game(mods: &[&ModDef]) -> (Game, RulesDir) {
    let rules = RulesDir::new();
    let g = Game::new(mods, rules.path()).expect("建得起来");
    clear_fx_calls();
    (g, rules)
}

/// `rmc_test_a` 的效果；全局注册表要先装好（[`game`] 会装）。
fn fx(path: &str) -> Effect {
    let id = format!("rmc_test_a:{path}");
    Effect::parse(&id).unwrap_or_else(|| panic!("按名字找不到效果 {id}"))
}

fn inst(e: Effect, ticks: i32, amp: u8) -> MobEffectInstance {
    MobEffectInstance::new(e, ticks, amp)
}

/// 玩家身上这种效果的 (剩余刻数, 等级)。
fn on_player(g: &Game, e: Effect) -> Option<(i32, u8)> {
    g.player.vitals.effects.iter().find(|x| x.0 == e).map(|x| (x.1, x.2))
}

/// 饱食度放到 17：不够自然回血（要 18），也不会饿掉血。
fn no_regen(g: &mut Game) {
    g.player.vitals.food = 17;
    g.player.vitals.saturation = 0.0;
}

/// 在这一刻交出命令，并把这一刻走完（`Game::live` 的文档：在外面 `apply` 的 `After` 算下一次 `live` 那一刻交出的）。
/// 之后 `live(n)` 走完的就是交出之后的第 n 刻。
fn issue(g: &mut Game, cmds: Vec<Cmd>) {
    g.apply(cmds);
    g.live(1);
}

/// 走 `n` 刻，每刻开头把血补满：效果本身会扣血，测粒子时不能让玩家死掉。
fn live_healed(g: &mut Game, n: u32) {
    for _ in 0..n {
        g.player.vitals.health = 20.0;
        g.live(1);
    }
    assert!(g.player.alive(), "前提：玩家一直活着");
}

/// 玩家旁边 3 格放一只成年的，返回编号。
fn spawn(g: &mut Game, kind: Kind) -> u32 {
    g.mobs.spawn(kind, DVec3::new(3.5, 64.0, 0.5), false, false)
}

fn mob_health(g: &Game, id: u32) -> f32 {
    g.mob(id).expect("生物还在世界里").health
}

fn mob_has(g: &Game, id: u32, e: Effect) -> bool {
    g.mob(id).expect("生物还在世界里").effects.iter().any(|x| x.effect == e)
}

fn ident(s: &str) -> Identifier {
    Identifier::parse(s).unwrap_or_else(|_| panic!("{s} 是合法的 id"))
}

/// 用这个模组建事件总线，应该失败；返回错误信息。
fn build_err(m: &ModDef) -> String {
    modtest::install_test_mods();
    let rules = RulesDir::new();
    match build(&[m], &Env { rules_dir: rules.path().to_path_buf() }) {
        Ok(_) => panic!("模组 {} 应该建不起事件总线", m.id),
        Err(e) => e,
    }
}

/// 错误里要有这两段。模组 id 特意不含路径那段，免得只写了 id 也算过。
fn assert_err_has(err: &str, path: &str, id: &str) {
    assert!(!id.contains(path), "前提：模组 id 里没有路径那段");
    assert!(err.contains(path) && err.contains(id), "错误里应同时有 {path} 和 {id}，实际是：{err}");
}

// ---------------- 启动失败用的模组 ----------------

/// 什么都不做的效果。
struct Nop;

impl MobEffect for Nop {
    fn apply_effect_tick(&self, _: &mut EffectCtx, _: u8) -> bool {
        true
    }
}

fn nop_props() -> MobEffectProps {
    MobEffectProps::of(MobEffectCategory::Neutral, 0x123456)
}

fn init_effect_twice(r: &mut Registrar) {
    r.mob_effect("twice", nop_props(), Nop);
    r.mob_effect("twice", nop_props(), Nop);
}

static EFFECT_TWICE: ModDef = ModDef { id: "rmc_test_fx_dup", deps: &[], init: init_effect_twice };

fn init_effect_bad_path(r: &mut Registrar) {
    r.mob_effect("Bad Path", nop_props(), Nop);
}

static EFFECT_BAD_PATH: ModDef = ModDef { id: "rmc_test_fx_path", deps: &[], init: init_effect_bad_path };

fn init_particle_twice(r: &mut Registrar) {
    r.particle_type("twice", false);
    r.particle_type("twice", false);
}

static PARTICLE_TWICE: ModDef = ModDef { id: "rmc_test_pt_dup", deps: &[], init: init_particle_twice };

// ================ mod-effects ================

// ---------------- 注册状态效果 ----------------

// mod-effects / 注册状态效果 / 注册后按 id 找得到
#[test]
fn 注册后按id找得到() {
    let (_g, _r) = game(&[]);
    let e = fx("bleeding");
    assert_eq!(e.name(), "rmc_test_a:bleeding");
    let Effect::Mod(n) = e else { panic!("模组效果应是 Effect::Mod，实际 {e:?}") };
    let t = sim::effect::get(n).expect("编号对应的类型在表里");
    assert_eq!(t.id.as_str(), "rmc_test_a:bleeding");
    assert_eq!(t.props.category, MobEffectCategory::Harmful);
    assert_eq!(t.props.color, 0xAA0000);
}

// mod-effects / 注册状态效果 / 同名注册两次启动失败
#[test]
fn 效果同名注册两次启动失败() {
    assert_err_has(&build_err(&EFFECT_TWICE), "twice", "rmc_test_fx_dup");
}

// mod-effects / 注册状态效果 / 路径不合法启动失败
#[test]
fn 效果路径不合法启动失败() {
    assert_err_has(&build_err(&EFFECT_BAD_PATH), "Bad Path", "rmc_test_fx_path");
}

// ---------------- 效果的每刻回调 ----------------

// mod-effects / 效果的每刻回调 / 每 10 刻扣一次血
#[test]
fn 每10刻扣一次血() {
    let (mut g, _r) = game(&[]);
    no_regen(&mut g);
    let e = fx("bleeding");
    assert_eq!(g.player.vitals.health, 20.0, "前提：满血 20");
    g.apply(vec![Cmd::AddEffect(inst(e, 30, 0))]);
    g.live(29);
    assert_eq!(on_player(&g, e), Some((1, 0)), "走 29 刻还剩 1 刻");
    g.live(1);
    assert_eq!(g.player.vitals.health, 17.0, "30 刻里扣 3 次、每次 1 点");
    assert_eq!(on_player(&g, e), None, "30 刻后效果没了");
}

// mod-effects / 效果的每刻回调 / 作用返回假就去掉
#[test]
fn 作用返回假就去掉() {
    let (mut g, _r) = game(&[]);
    let e = fx("fuse");
    g.apply(vec![Cmd::AddEffect(inst(e, 100, 0))]);
    assert_eq!(on_player(&g, e), Some((100, 0)), "前提：加上了");
    g.live(1);
    assert_eq!(on_player(&g, e), None, "作用返回假，当场去掉");
    let ticks = fx_calls().iter().filter(|c| c.effect == "fuse" && c.what == "tick").count();
    assert_eq!(ticks, 1, "作用恰好调 1 次");
}

// mod-effects / 效果的每刻回调 / 加上和开始的回调
#[test]
fn 加上和开始的回调() {
    let (mut g, _r) = game(&[]);
    let e = fx("bleeding");
    g.apply(vec![Cmd::AddEffect(inst(e, 205, 0))]);
    g.live(1);
    assert!(on_player(&g, e).is_some(), "前提：第二次加时第一次的还在");
    g.apply(vec![Cmd::AddEffect(inst(e, 205, 0))]);
    let calls: Vec<_> = fx_calls().into_iter().filter(|c| c.what != "tick").collect();
    let call = |what| FxCall { effect: "bleeding", what, amplifier: 0, mob: None };
    assert_eq!(calls, [call("added"), call("started"), call("started")]);
}

// mod-effects / 效果的每刻回调 / 作用里交出命令
#[test]
fn 作用里交出命令() {
    let (mut g, _r) = game(&[]);
    let below = IVec3::new(0, 63, 0);
    assert_eq!(g.at(below), STONE, "前提：站在石头上");
    g.apply(vec![Cmd::AddEffect(inst(fx("midas"), 1, 0))]);
    g.live(2);
    assert_eq!(g.at(below), block("gold_block"));
}

// ---------------- 加效果的命令和开关 ----------------

// mod-effects / 加效果的命令和开关 / 再加一次开关换成新的
#[test]
fn 再加一次开关换成新的() {
    let (mut g, _r) = game(&[]);
    g.apply(vec![Cmd::AddEffect(inst(Effect::Speed, 200, 1).visible(false).show_icon(false))]);
    assert_eq!(g.player.vitals.effect_flags(Effect::Speed), EffectFlags { visible: false, show_icon: false, ambient: false }, "前提：两个都关着");
    g.apply(vec![Cmd::AddEffect(inst(Effect::Speed, 100, 0))]);
    assert_eq!(on_player(&g, Effect::Speed), Some((200, 1)), "等级更低的不动时长和等级");
    assert_eq!(g.player.vitals.effect_flags(Effect::Speed), EffectFlags { visible: true, show_icon: true, ambient: false }, "两个开关换成新的");
}

// mod-effects / 加效果的命令和开关 / 等级更高的换掉时长
#[test]
fn 等级更高的换掉时长() {
    let (mut g, _r) = game(&[]);
    let e = fx("bleeding");
    g.apply(vec![Cmd::AddEffect(inst(e, 200, 0))]);
    g.apply(vec![Cmd::AddEffect(inst(e, 50, 2))]);
    assert_eq!(on_player(&g, e), Some((50, 2)));
}

// mod-effects / 加效果的命令和开关 / 去掉模组效果
#[test]
fn 去掉模组效果() {
    let (mut g, _r) = game(&[]);
    let e = fx("bleeding");
    g.apply(vec![Cmd::AddEffect(inst(e, 200, 0))]);
    assert_eq!(on_player(&g, e), Some((200, 0)), "前提：加上了");
    g.apply(vec![Cmd::RemoveEffect(e)]);
    assert_eq!(on_player(&g, e), None);
}

// ---------------- 图标和名字从模组 jar 读 ----------------

// mod-effects / 图标和名字从模组 jar 读 / 图标和翻译键的位置
#[test]
fn 图标和翻译键的位置() {
    let (_g, _r) = game(&[]);
    let e = fx("bleeding");
    assert_eq!(e.icon(), "rmc_test_a:mob_effect/bleeding");
    assert_eq!(e.key(), "effect.rmc_test_a.bleeding");
}

// ---------------- 给生物加和去效果 ----------------

// mod-effects / 给生物加和去效果 / 生物中毒掉血
#[test]
fn 生物中毒掉血() {
    let (mut g, _r) = game(&[]);
    let cow = spawn(&mut g, Kind::Cow);
    let full = mob_health(&g, cow);
    assert_eq!(full, 10.0, "前提：满血的牛是 10");
    g.apply(vec![Cmd::AddMobEffect { mob: cow, effect: inst(Effect::Poison, 100, 0) }]);
    g.mob_ticks(100);
    assert_eq!(mob_health(&g, cow), full - 4.0, "100 刻里每 25 刻扣 1 点");
    assert!(!mob_has(&g, cow, Effect::Poison), "100 刻后中毒没了");
}

// mod-effects / 给生物加和去效果 / 中毒不会打死
#[test]
fn 中毒不会打死() {
    let (mut g, _r) = game(&[]);
    let hen = spawn(&mut g, Kind::Chicken);
    let i = g.mobs.find(hen).expect("鸡在世界里");
    g.mobs.list[i].health = 2.0;
    g.apply(vec![Cmd::AddMobEffect { mob: hen, effect: inst(Effect::Poison, 1000, 0) }]);
    g.mob_ticks(200);
    let m = g.mob(hen).expect("鸡还在世界里");
    assert!(m.alive(), "鸡还活着");
    assert_eq!(m.health, 1.0);
}

// mod-effects / 给生物加和去效果 / 模组效果在生物身上作用
#[test]
fn 模组效果在生物身上作用() {
    let (mut g, _r) = game(&[]);
    let cow = spawn(&mut g, Kind::Cow);
    let full = mob_health(&g, cow);
    let e = fx("bleeding");
    g.apply(vec![Cmd::AddMobEffect { mob: cow, effect: inst(e, 30, 0) }]);
    g.mob_ticks(30);
    assert!(mob_health(&g, cow) < full, "牛扣过血，实际血量 {}", mob_health(&g, cow));
    assert!(!mob_has(&g, cow, e), "30 刻后效果没了");
    let calls = fx_calls();
    assert!(calls.iter().all(|c| c.effect == "bleeding" && c.mob == Some(cow)), "目标都是这头牛（{cow}）：{calls:?}");
    // 规则同玩家的每刻回调：剩 30、20、10 刻时各作用一次
    assert_eq!(calls.iter().filter(|c| c.what == "tick").count(), 3, "{calls:?}");
    assert_eq!(g.player.vitals.health, 20.0, "玩家没有跟着扣血");
}

// mod-effects / 给生物加和去效果 / 去掉生物的效果
#[test]
fn 去掉生物的效果() {
    let (mut g, _r) = game(&[]);
    let cow = spawn(&mut g, Kind::Cow);
    g.apply(vec![Cmd::AddMobEffect { mob: cow, effect: inst(Effect::Slowness, 200, 0) }]);
    g.mob_ticks(1);
    assert!(mob_has(&g, cow, Effect::Slowness), "前提：加上了");
    g.apply(vec![Cmd::RemoveMobEffect { mob: cow, effect: Effect::Slowness }]);
    g.mob_ticks(1);
    assert!(!mob_has(&g, cow, Effect::Slowness));
}

// mod-effects / 给生物加和去效果 / 生物不在时没事
#[test]
fn 生物不在时没事() {
    let (mut g, _r) = game(&[]);
    let cow = spawn(&mut g, Kind::Cow);
    assert!(g.mob(99999).is_none(), "前提：世界里没有这个编号");
    g.apply(vec![Cmd::AddMobEffect { mob: 99999, effect: inst(Effect::Poison, 100, 0) }]);
    g.mob_ticks(5);
    assert!(g.mob(cow).is_some(), "牛还在");
    assert!(g.mobs.list.iter().all(|m| m.effects.is_empty()), "别的生物身上没有多出效果");
}

// ---------------- 延后执行命令 ----------------

// mod-effects / 延后执行命令 / 过 80 刻才执行
#[test]
fn 过80刻才执行() {
    let (mut g, _r) = game(&[]);
    issue(&mut g, vec![Cmd::After { ticks: 80, cmds: vec![Cmd::Potion(Effect::FireResistance, 540, 0)] }]);
    g.live(79);
    assert_eq!(on_player(&g, Effect::FireResistance), None, "走 79 刻时还没有");
    g.live(1);
    assert_eq!(on_player(&g, Effect::FireResistance), Some((540, 0)), "第 80 刻加上");
}

// mod-effects / 延后执行命令 / 按交出的先后
#[test]
fn 按交出的先后() {
    let (mut g, _r) = game(&[]);
    let p = IVec3::new(5, 64, 5);
    let later = |b| Cmd::After { ticks: 5, cmds: vec![Cmd::SetBlock(p, b)] };
    issue(&mut g, vec![later(STONE), later(block("gold_block"))]);
    g.live(4);
    assert_eq!(g.at(p), AIR, "走 4 刻时还没换");
    g.live(1);
    assert_eq!(g.at(p), block("gold_block"), "后交出的后执行");
}

// mod-effects / 延后执行命令 / 重生后玩家命令丢掉
#[test]
fn 重生后玩家命令丢掉() {
    let (mut g, _r) = game(&[]);
    let p = IVec3::new(5, 64, 5);
    let cmds = vec![Cmd::Potion(Effect::Speed, 600, 0), Cmd::SetBlock(p, block("gold_block"))];
    issue(&mut g, vec![Cmd::After { ticks: 10, cmds }]);
    g.live(5);
    assert_eq!((on_player(&g, Effect::Speed), g.at(p)), (None, AIR), "前提：第 5 刻还没执行");
    g.player.hurt(Cause::Magic, 1000.0);
    assert!(!g.player.alive(), "前提：玩家死了");
    g.respawn();
    g.live(10);
    assert!(g.player.alive(), "重生后活着");
    assert_eq!(on_player(&g, Effect::Speed), None, "玩家命令丢掉");
    assert_eq!(g.at(p), block("gold_block"), "世界命令照常执行");
}

// ---------------- 生成生物的命令 ----------------

// mod-effects / 生成生物的命令 / 生成一只鸡
#[test]
fn 生成一只鸡() {
    let (mut g, _r) = game(&[]);
    assert_eq!(g.mobs.list.len(), 0, "前提：世界里没有生物");
    g.apply(vec![Cmd::SpawnMob { entity: ident("minecraft:chicken"), pos: IVec3::new(3, 64, 3) }]);
    g.tick(1);
    assert_eq!(g.mobs.list.len(), 1, "多一只");
    let m = &g.mobs.list[0];
    assert_eq!(m.kind, Kind::Chicken);
    assert!(!m.baby(), "是成年的");
    assert_eq!(m.pos, DVec3::new(3.5, 64.0, 3.5));
}

thread_local! {
    /// 生物生成事件里看到的 (种类, 原因)。
    static SPAWNS: RefCell<Vec<(Kind, Why)>> = const { RefCell::new(Vec::new()) };
}

/// 记下生物生成事件的原因并取消。
fn init_cancel_spawn(r: &mut Registrar) {
    r.on::<MobSpawn>(Prio::Normal, |ev, _| {
        SPAWNS.with(|l| l.borrow_mut().push((ev.kind, ev.why)));
        ev.cancel = true;
    });
}

static CANCEL_SPAWN: ModDef = ModDef { id: "rmc_test_cancel_spawn", deps: &[], init: init_cancel_spawn };

// mod-effects / 生成生物的命令 / 生成事件能取消
#[test]
fn 生成事件能取消() {
    let (mut g, _r) = game(&[&CANCEL_SPAWN]);
    SPAWNS.with(|l| l.borrow_mut().clear());
    g.apply(vec![Cmd::SpawnMob { entity: ident("minecraft:chicken"), pos: IVec3::new(3, 64, 3) }]);
    g.tick(1);
    let seen = SPAWNS.with(|l| l.borrow().clone());
    assert_eq!(seen.len(), 1, "生成事件触发一次");
    assert!(seen[0].0 == Kind::Chicken && matches!(seen[0].1, Why::Summoned), "原因是召唤");
    assert_eq!(g.mobs.list.len(), 0, "取消了就不出现");
}

// mod-effects / 生成生物的命令 / 引擎没有的种类
#[test]
fn 引擎没有的种类() {
    let (mut g, _r) = game(&[]);
    let log = world::log::Capture::start();
    let warden = || Cmd::SpawnMob { entity: ident("minecraft:warden"), pos: IVec3::new(3, 64, 3) };
    g.apply(vec![warden()]);
    g.tick(1);
    assert_eq!(g.mobs.list.len(), 0, "没有多出生物");
    // 需求正文：每种只警告一次（这个测试程序里只有这里生成监守者）
    g.apply(vec![warden()]);
    g.tick(1);
    let warned = log.lines().iter().filter(|l| l.contains("minecraft:warden")).count();
    assert_eq!(warned, 1, "只警告一次：{:?}", log.lines());
    // 游戏照常：后面的命令还能执行
    g.apply(vec![Cmd::SpawnMob { entity: ident("minecraft:chicken"), pos: IVec3::new(3, 64, 3) }]);
    g.tick(1);
    assert_eq!(g.mobs.list.len(), 1, "之后照样能生成鸡");
}

// ---------------- 爆炸的命令 ----------------

// mod-effects / 爆炸的命令 / 炸掉方块
#[test]
fn 炸掉方块() {
    let (mut g, _r) = game(&[]);
    g.world.grass = true;
    let dirt = IVec3::new(8, 62, 8);
    assert_eq!(g.at(dirt), block("dirt"), "前提：草方块下面是泥土");
    g.apply(vec![Cmd::Explode { pos: DVec3::new(8.5, 64.5, 8.5), power: 4.0, interaction: ExplosionInteraction::Tnt }]);
    g.live(1);
    assert_eq!(g.at(dirt), AIR, "爆炸中心下面的泥土没了");
}

// ---------------- 冻结的命令 ----------------

// mod-effects / 冻结的命令 / 冻结 240 刻
#[test]
fn 冻结240刻() {
    let (mut g, _r) = game(&[]);
    assert_eq!(g.player.vitals.frozen, 0, "前提：没有冻结");
    g.apply(vec![Cmd::Freeze(240)]);
    assert_eq!(g.player.vitals.frozen, 240, "可以超过 140");
    g.live(10);
    assert_eq!(g.player.vitals.frozen, 220, "每刻减 2");
}

// mod-effects / 冻结的命令 / 设成 0 就解冻
#[test]
fn 设成0就解冻() {
    let (mut g, _r) = game(&[]);
    g.player.vitals.frozen = 200;
    g.apply(vec![Cmd::Freeze(0)]);
    assert_eq!(g.player.vitals.frozen, 0);
}

// ================ mod-particles ================

// ---------------- 注册粒子类型 ----------------

// mod-particles / 注册粒子类型 / 注册后查得到（只查类型；样子在客户端）
#[test]
fn 粒子注册后查得到() {
    let (g, _r) = game(&[&TEST_A]);
    let ember: Vec<_> = sim::particle::types(&g.hooks).iter().filter(|t| t.id == ident("rmc_test_a:ember")).collect();
    assert_eq!(ember.len(), 1, "类型表里有一个 rmc_test_a:ember");
    assert!(!ember[0].override_limiter, "ember 注册时没有“远处也显示”");
}

// mod-particles / 注册粒子类型 / 类型注册两次启动失败
#[test]
fn 粒子类型注册两次启动失败() {
    assert_err_has(&build_err(&PARTICLE_TWICE), "twice", "rmc_test_pt_dup");
}

// ---------------- 效果冒的粒子 ----------------

/// 这批粒子都是 `id`、颜色是 `color`。
fn assert_all(list: &[ParticleCmd], id: &str, color: u32) {
    for p in list {
        assert_eq!((p.particle.as_str(), p.color), (id, Some(color)));
    }
}

// mod-particles / 身上的效果冒粒子 / 模组效果冒自己颜色的粒子
#[test]
fn 模组效果冒自己颜色的粒子() {
    let (mut g, _r) = game(&[]);
    g.apply(vec![Cmd::AddEffect(inst(fx("bleeding"), 4000, 0))]);
    live_healed(&mut g, 400);
    let list = g.particles();
    assert_all(&list, "minecraft:entity_effect", 0xAA0000);
    assert!((60..=140).contains(&list.len()), "400 刻应冒 60 到 140 个，实际 {}", list.len());
    // 玩家站着不动：宽 0.6、高 1.8
    let feet = g.player.pos;
    for p in &list {
        assert!(p.count == 0 || (p.count == 1 && p.dist == DVec3::ZERO), "一次冒一个，位置不再散开：数量 {}，散布 {}", p.count, p.dist);
        let d = p.pos - feet;
        assert!(d.x.abs() <= 0.3 + 1e-6 && d.z.abs() <= 0.3 + 1e-6 && (-1e-6..=1.8 + 1e-6).contains(&d.y), "位置应在玩家身体里，离脚下 {d}");
    }
}

// mod-particles / 身上的效果冒粒子 / 关掉粒子就不冒
#[test]
fn 关掉粒子就不冒() {
    let (mut g, _r) = game(&[]);
    let e = fx("bleeding");
    g.apply(vec![Cmd::AddEffect(inst(e, 4000, 0).visible(false))]);
    live_healed(&mut g, 400);
    assert_eq!(on_player(&g, e), Some((3600, 0)), "前提：效果一直在");
    assert_eq!(g.particles().len(), 0);
}

// mod-particles / 身上的效果冒粒子 / 用注册时写的粒子
#[test]
fn 用注册时写的粒子() {
    let (mut g, _r) = game(&[]);
    g.apply(vec![Cmd::AddEffect(inst(fx("marked"), 4000, 0))]);
    g.live(100);
    let list = g.particles();
    assert!(!list.is_empty(), "100 刻里应冒过粒子");
    assert!(list.iter().all(|p| p.particle.as_str() == "rmc_test_a:ember"), "都应是 rmc_test_a:ember");
}

// mod-particles / 身上的效果冒粒子 / 生物身上的原版效果
#[test]
fn 生物身上的原版效果() {
    let (mut g, _r) = game(&[]);
    let cow = spawn(&mut g, Kind::Cow);
    g.apply(vec![Cmd::AddMobEffect { mob: cow, effect: inst(Effect::Poison, 1000, 0) }]);
    g.mob_ticks(200);
    assert!(mob_has(&g, cow, Effect::Poison), "前提：牛一直中毒");
    let list = g.particles();
    assert!(!list.is_empty(), "200 刻里应冒过粒子");
    assert_all(&list, "minecraft:entity_effect", 0x87A363);
}

// mod-particles / 身上的效果冒粒子 / 玩家身上的原版效果也冒
#[test]
fn 玩家身上的原版效果也冒() {
    let (mut g, _r) = game(&[]);
    g.apply(vec![Cmd::AddEffect(inst(Effect::Speed, 4000, 0))]);
    g.live(400);
    let list = g.particles();
    assert_all(&list, "minecraft:entity_effect", 0x33EBFF);
    assert!((60..=140).contains(&list.len()), "400 刻应冒 60 到 140 个，实际 {}", list.len());
}

// mod-particles / 身上的效果冒粒子 / 隐身和信标给的少冒
#[test]
fn 隐身和信标给的少冒() {
    for (e, range) in [(inst(Effect::Invisibility, 9000, 0), 140..=260), (inst(Effect::Speed, 9000, 0).ambient(true), 100..=200)] {
        let (mut g, _r) = game(&[]);
        g.apply(vec![Cmd::AddEffect(e)]);
        g.live(3000);
        assert!(on_player(&g, e.effect).is_some(), "前提：效果一直在");
        let n = g.particles().len();
        assert!(range.contains(&n), "{:?} 冒了 {n} 个", e.effect);
    }
}
