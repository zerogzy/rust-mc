//! 场景测试：compat-bridge-items 的前四个需求（openspec 变更 compat-bridge-2，specs/compat-bridge-items/spec.md，design.md D5、D7、D8）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_items`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 约定：
//! - 测试物品在 `testmod/rmc_test_items`，由桥装上；都用 [`shared`] 的世界，锁拿到测试结束；
//! - 使用、吃完走引擎的派发函数（`Edits::mod_item_use*`、`item_use::finish`），收尾照 client 的 `Interact`；
//! - 出错的日志同一个物品的同一个方法整个进程只写一次，所以 `throw_late`、`throw_early` 各只在一个测试里吃；
//! - 期望值来自规格。

mod common;

use common::*;
use glam::{DVec3, IVec3};
use modtest::Game;
use sim::behavior::InteractionResult;
use sim::effect::MobEffectInstance;
use sim::hooks::{Cmd, ExplosionInteraction};
use sim::item::{Slot, Stack};
use sim::item_behavior;
use sim::item_use::{self, GRAY, HoverLine, HoverString, Used};
use sim::level::View;
use sim::mob::Kind;
use sim::place::{Edits, UP, Use};
use sim::player::{GameMode, Player};
use sim::vitals::{Effect, food};
use world::Identifier;
use world::blocks::{ItemFood, reg};
use world::log::Capture;

/// 测试模组的 modId。
const MOD: &str = "rmc_test_items";

/// 「引擎没有的效果」用的物品和它加的效果。引擎有 `unluck`，不能用它；物品名里不带效果名，日志里的效果 id 才不会碰巧对上。
const MISSING_ITEM: &str = "missing_effect";
const MISSING_EFFECT: &str = "minecraft:levitation";

/// 测试世界 y < 64 是石头，这一格在地面上，离玩家几格远。
const GROUND: IVec3 = IVec3::new(5, 63, 5);

// ---------------- 建局和操作 ----------------

/// `n` 个测试模组的物品 `name`。
fn item(s: &Started, name: &str, n: u8) -> Stack {
    Stack::named(&format!("{MOD}:{name}"), n).unwrap_or_else(|| panic!("注册表里没有物品 {MOD}:{name}，启动日志：{:#?}", s.log))
}

/// `n` 个原版物品 `name`。
fn vanilla(name: &str, n: u8) -> Slot {
    Some(Stack::named(name, n).unwrap_or_else(|| panic!("没有原版物品 {name}")))
}

/// 开一局：生存模式，饥饿值 10、饱和 0，主手拿 `n` 个 `name`。
fn holding(s: &Started, name: &str, n: u8) -> Game {
    let mut g = game(s);
    (g.player.vitals.food, g.player.vitals.saturation) = (10, 0.0);
    g.held = Some(item(s, name, n));
    g
}

/// 饥饿值和饱和。
fn hunger(g: &Game) -> (i32, f32) {
    (g.player.vitals.food, g.player.vitals.saturation)
}

/// 物品自己带的吃法。
fn item_food(s: &Started, name: &str) -> ItemFood {
    reg().item_of(item(s, name, 1).id).and_then(|i| i.food).unwrap_or_else(|| panic!("{name} 应有食物属性"))
}

/// 在这一局的世界里做一次操作，改动写回世界。`f` 拿到玩家和主手那一格。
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

/// 主手对空使用。没带行为的物品是 None。
fn use_air(g: &mut Game, sneaking: bool) -> Option<Used> {
    edit(g, |e, who, held| e.mod_item_use(held, who, false, sneaking))
}

/// 对空使用会不会开始吃：带行为的看行为说的，没带的看吃不吃得下（client 对普通食物的做法）。
fn starts_eating(g: &mut Game) -> bool {
    let f = food(g.held.clone().expect("手里应有东西").name()).expect("手里应是能吃的");
    use_air(g, false).map_or_else(|| g.player.can_eat(f.always), |u| u.eat)
}

/// 吃完一个的结果。
struct Ate {
    /// 手上放不下、另外给玩家的（容器）。
    extra: Slot,
    /// 交出的命令，还没执行。
    cmds: Vec<Cmd>,
}

/// 吃掉主手的一个：先确认能开始吃，再照 client 吃完时的顺序结算（`finish` → 换容器 → `finish_using_item`）。
fn eat(g: &mut Game) -> Ate {
    assert!(starts_eating(g), "应能开始吃 {:?}", g.held);
    let held = g.held.clone().expect("手里应有东西");
    let f = food(held.name()).expect("手里应是能吃的");
    let (out, mut cmds) = item_use::finish(&mut g.player, &mut g.lv, held.clone(), &mut |p, _, s| p.consume(s.name(), &f));
    let left = f.left.and_then(|n| Stack::named(n, 1));
    let (hand, extra) = item_use::remainder(held.count, out, left, g.player.mode == GameMode::Creative);
    g.held = hand;
    cmds.extend(item_behavior::finish_using_item(&g.player, held.id, &mut g.lv));
    Ate { extra, cmds }
}

/// 按先后执行命令。`Game::apply` 不管着火，照 client 的 `hooks::apply` 补上。
fn run(g: &mut Game, cmds: Vec<Cmd>) {
    for c in cmds {
        if let Cmd::Fire(secs) = c {
            g.player.vitals.fire = g.player.vitals.fire.max(secs * 20);
        } else {
            g.apply(vec![c]);
        }
    }
}

fn id(s: &str) -> Identifier {
    Identifier::parse(s).unwrap_or_else(|_| panic!("{s} 应是合法的 id"))
}

// ---------------- 食物属性 ----------------

// compat-bridge-items / 食物属性 / 食物的数值
#[test]
fn snack_values() {
    let (s, _g) = shared(MOD);
    let f = item_food(s, "snack");
    assert_eq!(f.food.nutrition, 4, "营养");
    assert!(f.food.can_always_eat, "应随时能吃");
    assert_eq!(f.ticks, 16, "0.8 秒是 16 刻");
    assert_eq!(f.converts_to, reg().item("minecraft:bowl"), "应换成碗");
    assert!(!f.drink, "是吃的，不是喝的");
    assert_eq!(item(s, "snack", 1).max(), 16, "最多叠 16 个");

    // 真的吃一个：饱着也能开始吃，饱和加 2.4，碗另外给
    let mut g = holding(s, "snack", 3);
    g.player.vitals.food = 20;
    assert!(starts_eating(&mut g), "饱着也应能吃");
    g.player.vitals.food = 10;
    let a = eat(&mut g);
    assert_eq!(hunger(&g), (14, 2.4), "饥饿值加 4、饱和加 2.4");
    assert_eq!((g.held, a.extra), (Some(item(s, "snack", 2)), vanilla("minecraft:bowl", 1)), "剩 2 个，另给一个碗");

    // 最后一个吃完手里就是碗
    let mut g = holding(s, "snack", 1);
    let a = eat(&mut g);
    assert_eq!((g.held, a.extra), (vanilla("minecraft:bowl", 1), None), "最后一个吃完手里应是碗");
}

// compat-bridge-items / 食物属性 / 默认的吃法
#[test]
fn default_consumable() {
    let (s, _g) = shared(MOD);
    let f = item_food(s, "plain_food");
    assert_eq!(f.ticks, 32, "默认吃 32 刻");
    assert!(!f.food.can_always_eat, "不能随时吃");
    assert_eq!(f.converts_to, None, "不换成别的物品");

    let mut g = holding(s, "plain_food", 2);
    g.player.vitals.food = 20;
    assert!(!starts_eating(&mut g), "饱着不该能吃");
    g.player.vitals.food = 10;
    let a = eat(&mut g);
    assert_eq!((g.held, a.extra), (Some(item(s, "plain_food", 1)), None), "只少 1 个，不给别的东西");
}

// compat-bridge-items / 食物属性 / 喝的
#[test]
fn drink_without_food() {
    let (s, _g) = shared(MOD);
    assert!(item_food(s, "drink").drink, "物品属性里应是喝的");
    assert!(food(item(s, "drink", 1).name()).is_some_and(|f| f.drink), "引擎吃东西时也应认为它是喝的");

    // 饱着能喝；饿着喝也不加，说明不是被上限挡住的
    for level in [20, 10] {
        let mut g = holding(s, "drink", 3);
        g.player.vitals.food = level;
        let a = eat(&mut g);
        assert_eq!(hunger(&g), (level, 0.0), "饥饿值 {level} 时喝完应不变");
        assert_eq!((g.held, a.extra), (Some(item(s, "drink", 2)), None), "数量少 1");
    }
}

// compat-bridge-items / 食物属性 / 吃完的效果
#[test]
fn consume_effects_apply() {
    let (s, _g) = shared(MOD);
    let mut g = holding(s, "effects", 2);
    g.player.affect(Effect::Poison, 600, 0);
    let a = eat(&mut g);
    run(&mut g, a.cmds);
    assert_eq!(g.player.vitals.effects, [(Effect::Speed, 200, 1)], "应只有速度 200 刻等级 1，中毒去掉了");
    // 默认结算照做
    assert_eq!((g.player.vitals.food, g.held), (14, Some(item(s, "effects", 1))));
}

// ---------------- 物品的方法回调到 Java ----------------

// compat-bridge-items / 物品的方法回调到 Java / 吃完调 super 再做事
#[test]
fn finish_calls_super_then_glows() {
    let (s, _g) = shared(MOD);
    let mut g = holding(s, "glow", 3);
    let a = eat(&mut g);
    run(&mut g, a.cmds);
    // 营养 4、系数 0.5：饱和加 4
    assert_eq!(hunger(&g), (14, 4.0), "super 应加饥饿值和饱和");
    assert_eq!((g.held, a.extra), (Some(item(s, "glow", 2)), None), "手里剩 2 个");
    assert_eq!(g.player.vitals.effects, [(Effect::Glowing, 100, 0)], "应有发光 100 刻");
}

// compat-bridge-items / 物品的方法回调到 Java / 吃完换掉返回的物品
#[test]
fn finish_replaces_stack() {
    let (s, _g) = shared(MOD);
    let mut g = holding(s, "swap", 3);
    let a = eat(&mut g);
    assert_eq!(hunger(&g), (10, 0.0), "没调 super，饥饿值和饱和不变");
    assert_eq!((g.held, a.extra), (vanilla("minecraft:diamond", 1), None), "手里应是一个钻石");
}

// compat-bridge-items / 物品的方法回调到 Java / 对空使用
#[test]
fn use_transforms_held_item() {
    let (s, _g) = shared(MOD);
    // 只剩 1 个时消耗完是空的，也要换成金锭
    for n in [1, 3] {
        let mut g = holding(s, "to_gold", n);
        let u = use_air(&mut g, false).expect("重写了 use，应带行为");
        assert_eq!(u.result, InteractionResult::Success, "拿 {n} 个时的结果");
        assert!(!u.eat, "不是吃");
        assert_eq!(g.held, vanilla("minecraft:gold_ingot", 1), "拿 {n} 个时手里应是金锭");
    }
}

// compat-bridge-items / 物品的方法回调到 Java / use 里调 super
#[test]
fn use_super_starts_eating() {
    let (s, _g) = shared(MOD);
    let mut g = holding(s, "picky_food", 2);
    let u = use_air(&mut g, false).expect("重写了 use，应带行为");
    assert!(u.eat && u.result.consumes_action(), "饿着、不潜行应开始吃：{u:?}");

    let mut g = holding(s, "picky_food", 2);
    let u = use_air(&mut g, true).expect("重写了 use，应带行为");
    assert!(!u.eat, "潜行时不该开始吃");
    assert_eq!(u.result, InteractionResult::Fail, "潜行时结果是失败");
    assert_eq!((g.held.clone(), hunger(&g)), (Some(item(s, "picky_food", 2)), (10, 0.0)), "潜行时什么都不变");
}

// compat-bridge-items / 物品的方法回调到 Java / 右键方块
#[test]
fn use_on_stone() {
    let (s, _g) = shared(MOD);
    let block = |name: &str| reg().default_of(name).unwrap_or_else(|| panic!("没有方块 {name}"));
    for (mode, damage) in [(GameMode::Survival, 1), (GameMode::Creative, 0)] {
        let mut g = holding(s, "chisel", 1);
        g.player.mode = mode;
        assert_eq!(g.world.block(GROUND), block("minecraft:stone"), "前提：点的是石头");
        let point = GROUND.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        let at = Use { pos: GROUND, face: UP, point, inside: false, yaw: 0.0, pitch: 90.0, shift: false };
        let u = edit(&mut g, |e, who, held| e.mod_item_use_on(&at, held, who, false)).expect("重写了 useOn，应带行为");
        assert_eq!(u.result, InteractionResult::Success, "{mode:?} 的结果");
        assert_eq!(g.world.block(GROUND), block("minecraft:cobblestone"), "{mode:?}：那一格应是圆石");
        assert_eq!(g.held, Some(Stack { damage, ..item(s, "chisel", 1) }), "{mode:?}：磨损应是 {damage}");
    }
}

// compat-bridge-items / 物品的方法回调到 Java / 右键生物
#[test]
fn interact_with_cow() {
    let (s, _g) = shared(MOD);
    let mut g = holding(s, "glow_wand", 1);
    let at = |x: f64| DVec3::new(x, 64.0, 5.5);
    let cow = g.mobs.spawn(Kind::Cow, at(5.5), false, false);
    let other = g.mobs.spawn(Kind::Cow, at(9.5), false, false);

    let i = g.mobs.find(cow).expect("牛应在");
    let u = Edits::new(&g.world, &mut g.lv).mod_item_interact(&mut g.held, &g.player, false, false, &mut g.mobs.list[i]);
    assert_eq!(u.expect("重写了 interactLivingEntity，应带行为").result, InteractionResult::Success);

    // 命令照 client 的路子执行：先世界命令，再轮到生物的
    let cmds = g.take_cmds();
    run(&mut g, cmds);
    let env = g.env();
    g.mobs.run_level_cmds(&mut g.lv);
    g.mobs.run_effect_cmds(&g.world, &env, &mut g.lv);
    assert_eq!(g.mobs.get(cow).expect("牛应在").effects, [MobEffectInstance::new(Effect::Glowing, 100, 0)], "点的牛应发光 100 刻");
    assert!(g.mobs.get(other).expect("牛应在").effects.is_empty(), "没点的牛不该有效果");
    assert!(g.player.vitals.effects.is_empty(), "玩家不该有效果");
}

// compat-bridge-items / 物品的方法回调到 Java / 提示文字
#[test]
fn hover_text_lines() {
    let (s, _g) = shared(MOD);
    let lines = item_use::hover_text(&item(s, "labelled", 3), false);
    let want = [
        HoverLine { text: HoverString::Translatable("tip.rmc_test_items.count".into(), vec!["3".into(), "x".into()]), color: GRAY },
        // 没给颜色的是提示框默认的白色
        HoverLine { text: HoverString::Literal("literal line".into()), color: 0xFFFF_FFFF },
    ];
    assert_eq!(lines, want);
}

// compat-bridge-items / 物品的方法回调到 Java / 没重写的不进 JVM
#[test]
fn plain_food_stays_out_of_jvm() {
    let (s, _g) = shared(MOD);
    let mut g = holding(s, "plain_food", 3);
    let before = jvmbridge::upcalls();
    let a = eat(&mut g);
    assert_eq!(jvmbridge::upcalls(), before, "没重写方法的食物不该进 JVM");
    assert_eq!(hunger(&g), (14, 4.0), "饥饿值和饱和照常加");
    assert_eq!((g.held, a.cmds), (Some(item(s, "plain_food", 2)), vec![]));

    // 重写了的计数要变，上面的"不变"才算数
    let mut g = holding(s, "glow", 1);
    eat(&mut g);
    assert!(jvmbridge::upcalls() > before, "重写了 finishUsingItem 的应进 JVM");
}

// ---------------- 物品的方法出错 ----------------

// compat-bridge-items / 物品的方法出错 / 调过 super 以后抛异常
#[test]
fn throw_after_super_settles_once() {
    let (s, _g) = shared(MOD);
    let log = Capture::start();
    let mut g = holding(s, "throw_late", 5);
    // 每次营养 4、饱和 4，只加一份
    for (left, want) in [(4, (14, 4.0)), (3, (18, 8.0))] {
        eat(&mut g);
        assert_eq!(hunger(&g), want, "剩 {left} 个时的饥饿值和饱和");
        assert_eq!(g.held, Some(item(s, "throw_late", left)), "每次只少 1 个");
    }
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &["rmc_test_items:throw_late", "finishUsingItem", "IllegalStateException"]), 1, "应只有一条错误：{lines:#?}");
    assert_eq!(count_lines(&lines, &["rmc_test_items:throw_late"]), 1, "不该有这个物品的别的日志：{lines:#?}");
}

// compat-bridge-items / 物品的方法出错 / 没调 super 就抛异常
#[test]
fn throw_before_super_still_settles() {
    let (s, _g) = shared(MOD);
    let log = Capture::start();
    let mut g = holding(s, "throw_early", 3);
    eat(&mut g);
    assert_eq!(hunger(&g), (14, 4.0), "饥饿值和饱和照加一份");
    assert_eq!(g.held, Some(item(s, "throw_early", 2)), "数量少 1");
    // 需求正文：写一条含物品 id、方法名和异常类名的错误
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &["rmc_test_items:throw_early", "finishUsingItem", "IllegalStateException"]), 1, "应有一条错误：{lines:#?}");
}

// ---------------- Java 交出的命令 ----------------

// compat-bridge-items / Java 交出的命令 / 对玩家的命令
#[test]
fn player_commands_in_order() {
    let (s, _g) = shared(MOD);
    let mut g = holding(s, "player_cmds", 2);
    g.player.affect(Effect::Poison, 600, 0);
    let a = eat(&mut g);
    let want = [
        Cmd::AddEffect(MobEffectInstance::new(Effect::Strength, 300, 1)),
        Cmd::RemoveEffect(Effect::Poison),
        Cmd::Freeze(100),
        Cmd::Damage(2.0),
        Cmd::Message("hello".into()),
        Cmd::Give(vanilla("minecraft:diamond", 1).unwrap()),
    ];
    assert_eq!(a.cmds, want, "应正好是这六条，按调用的先后");
}

// compat-bridge-items / Java 交出的命令 / 点燃会清掉冻结
#[test]
fn ignite_clears_freeze() {
    let (s, _g) = shared(MOD);
    let mut g = holding(s, "ignite", 2);
    g.player.vitals.frozen = 100;
    assert!(g.player.vitals.fire <= 0, "前提：吃之前没着火");
    let a = eat(&mut g);
    run(&mut g, a.cmds);
    assert_eq!(g.player.vitals.fire, 60, "应着火 60 刻");
    assert_eq!(g.player.vitals.frozen, 0, "冻结应清掉");
}

// compat-bridge-items / Java 交出的命令 / 对世界的命令
#[test]
fn world_commands() {
    let (s, _g) = shared(MOD);
    let mut g = holding(s, "world_cmds", 2);
    // 坐标带小数和负数，看得出位置对不对、取整是不是向下
    let pos = DVec3::new(3.25, 70.5, -2.75);
    g.player.pos = pos;
    let a = eat(&mut g);
    let want = [
        Cmd::add_particle(id("minecraft:sonic_boom"), pos, DVec3::new(0.0, 2.0, 0.0)),
        Cmd::Explode { pos, power: 2.0, interaction: ExplosionInteraction::Tnt },
        Cmd::SpawnMob { entity: id("minecraft:chicken"), pos: IVec3::new(3, 70, -3) },
    ];
    assert_eq!(a.cmds, want, "应正好是粒子、爆炸、生成生物三条");
}

// compat-bridge-items / Java 交出的命令 / 引擎没有的效果
#[test]
fn unknown_effect_warns() {
    let (s, _g) = shared(MOD);
    let short = MISSING_EFFECT.trim_start_matches("minecraft:");
    assert!(Effect::parse(MISSING_EFFECT).is_none() && Effect::parse(short).is_none(), "前提：引擎没有 {MISSING_EFFECT}");
    let log = Capture::start();
    let mut g = holding(s, MISSING_ITEM, 2);
    let a = eat(&mut g);
    assert!(a.cmds.is_empty(), "不该有命令：{:?}", a.cmds);
    let lines = log.lines();
    assert_eq!(count_lines(&lines, &[MISSING_EFFECT]), 1, "应有一条含 {MISSING_EFFECT} 的警告：{lines:#?}");
    // 只是效果没加上，吃照常算完
    assert_eq!((hunger(&g), g.held), ((14, 4.0), Some(item(s, MISSING_ITEM, 1))));
}

// ---------------- 药水 ----------------

/// 只装测试模组和 `rust`，拿着装有 `given`（组件编号）的 `potion_kit` 对空使用：[说的话], 手上的, 给玩家的, 掉出来的。
fn use_kit(dir: &std::path::Path, rust: &[&str], given: impl FnOnce(&mut Stack)) -> (Vec<String>, Slot, Vec<Stack>, Vec<Stack>) {
    copy_test_jar(&subdir(dir, "mods"), MOD);
    let s = start_with(dir, rust);
    let mut g = holding(&s, "potion_kit", 1);
    given(g.held.as_mut().unwrap());
    use_air(&mut g, false).expect("重写了 use，应带行为");
    let (mut said, mut got) = (Vec::new(), Vec::new());
    for e in &g.lv.events {
        match e {
            sim::level::Event::Cmd(Cmd::Message(m)) => said.push(m.clone()),
            sim::level::Event::Cmd(Cmd::Give(s)) => got.push(s.clone()),
            _ => {}
        }
    }
    (said, g.held.clone(), got, g.drops())
}

/// 装着药水 `id` 的内容。
fn contents(id: &str) -> sim::alchemy::PotionContents {
    sim::alchemy::PotionContents { potion: Some(sim::alchemy::Potion::parse(id).unwrap_or_else(|| panic!("没有药水 {id}"))), ..Default::default() }
}

// vanilla-extra-potions / 兼容桥里的药水 / 装着原版扩展模组
#[test]
fn water_bottle_with_vanilla_extra() {
    in_child("water_bottle_with_vanilla_extra", |dir| {
        let (said, held, got, drops) = use_kit(dir, &["vanilla_extra"], |s| contents("minecraft:swiftness").put(s));
        assert_eq!(said, ["given false minecraft:swiftness", "made true water", "held true water"]);
        let bottle = sim::item::water_bottle().expect("有水瓶");
        assert_eq!((bottle.name(), sim::alchemy::PotionContents::of(&bottle)), ("potion", Some(&contents("minecraft:water"))), "前提：引擎的水瓶是药水");
        assert_eq!((held, got, drops), (Some(bottle.clone()), vec![bottle.clone()], vec![bottle]), "手上、给的、掉的都还装着水");
    });
}

// vanilla-extra-potions / 兼容桥里的药水 / 没装原版扩展模组
#[test]
fn water_bottle_without_vanilla_extra() {
    in_child("water_bottle_without_vanilla_extra", |dir| {
        let (said, held, got, drops) = use_kit(dir, &["farmers_dislikes"], |_| {});
        assert_eq!(said, ["given false none", "made false water", "held false water"]);
        let bottle = Stack::named("farmers_dislikes:water_bottle", 1).expect("农夫琐事2 的水瓶");
        assert_eq!((held, got, drops), (Some(bottle.clone()), vec![bottle.clone()], vec![bottle]));
    });
}
