//! 场景测试：compat-bridge-hooks 里生物的需求（openspec 变更 bridge-hooks，specs/compat-bridge-hooks/spec.md）。
//!
//! 单独成一个程序：JVM 和全局注册表一个进程只能装一次，这里共用的世界装的是 `rmc_test_mob_hooks`，和别的 `scenario_compat_bridge*` 不同。
//!
//! 约定：
//! - 测试生物在 `testmod/rmc_test_mob_hooks`，由桥装上；都用 [`shared`] 的世界，锁拿到测试结束；
//! - 测试模组说的话（[`said`]）的写法见它的 `Kinds.java`；
//! - 只要生物走刻的用 `modtest::Game`；右键、`/summon` 用真的 `game::Game`（[`Table`]），手里的东西怎么变、接着用不用都是引擎真正的那一段；
//! - 出错的日志同一种生物的同一个方法整个进程只写一次，所以 `thrower` 只在一个测试里用；
//! - 期望值来自规格。

mod common;

use common::table::Table;
use common::*;
use game::access::Sight;
use game::{Action, Pointed};
use glam::DVec3;
use modtest::Game;
use sim::hooks::command::PermissionLevel;
use sim::item::Stack;
use sim::level::Event as Ev;
use sim::mob::ext::SavedExt;
use sim::mob::{Kind, Mob, PLAYER, Used, types};
use sim::vitals::Cause;
use world::AIR;
use world::log::Capture;

/// 测试模组的 modId。
const MOD: &str = "rmc_test_mob_hooks";

/// 放生物的地方：测试世界 y < 64 是石头，离玩家几格远。
const AT: DVec3 = DVec3::new(2.5, 64.0, 4.5);

/// 音量、音调（f32）的表示误差。
const EPS: f32 = 1e-6;
/// 模组自己挪的位置的误差，每刻加的都是二进制里除得尽的数。
const EPS_POS: f64 = 1e-9;

// ---------------- 建局和操作 ----------------

fn own(name: &str) -> String {
    format!("{MOD}:{name}")
}

/// 测试模组的生物 `name` 的种类。
fn kind(s: &Started, name: &str) -> Kind {
    Kind::named(&own(name)).unwrap_or_else(|| panic!("类型表里没有 {}，启动日志：{:#?}", own(name), s.log))
}

/// `n` 个 `name`（全名）。
fn stack(name: &str, n: u8) -> Stack {
    Stack::named(name, n).unwrap_or_else(|| panic!("注册表里没有物品 {name}"))
}

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

/// 在 [`AT`] 放一只成年的 `name`。
fn spawn(s: &Started, g: &mut Game, name: &str) -> u32 {
    g.mobs.spawn(kind(s, name), AT, false, false)
}

/// 走 `n` 刻，返回模组这期间说的话里以 `prefix` 开头的。
fn ticks(g: &mut Game, n: u32, prefix: &str) -> Vec<String> {
    let log = Capture::start();
    g.mob_ticks(n);
    said_with(&log, prefix)
}

/// 说的话里以 `prefix` 开头的，按先后。
fn said_with(log: &Capture, prefix: &str) -> Vec<String> {
    said(&log.lines()).into_iter().filter(|l| l.starts_with(prefix)).collect()
}

/// 生物的声音：(去掉 `minecraft:` 的名字, 音量, 音调)。
fn cries(events: &[Ev]) -> Vec<(String, f32, f32)> {
    let short = |n: &str| n.strip_prefix("minecraft:").unwrap_or(n).to_string();
    events.iter().filter_map(|e| if let Ev::Cry { name, volume, pitch, .. } = e { Some((short(name), *volume, *pitch)) } else { None }).collect()
}

/// 玩家打编号 `id` 的一下，1 点伤害，不给击退；返回这一下引起的声音。
#[track_caller]
fn hit(g: &mut Game, id: u32) -> Vec<(String, f32, f32)> {
    let from = g.mobs.out.events.len();
    let i = g.mobs.find(id).expect("找得到");
    let at = g.player.pos;
    assert!(g.mobs.hurt(&g.world, i, 1.0, PLAYER, Some(at), 0.0), "前提：打得到");
    assert!(mob(g, id).alive(), "前提：没打死");
    cries(&g.mobs.out.events[from..])
}

/// 真的一局里手拿 `held` 右键编号 `id` 的生物，返回模组说的话。
fn interact(t: &mut Table, id: u32, held: Option<Stack>) -> Vec<String> {
    *t.g.inv.hand(false) = held;
    let location = t.g.mobs.get(id).expect("找得到").pos;
    let log = Capture::start();
    t.g.act(Action::Interact { entity: Pointed::Mob(id), location }, &mut t.w);
    said(&log.lines())
}

/// 真的一局里在 [`AT`] 放一只 `name`，走一刻。
fn table_with(s: &Started, name: &str) -> (Table, u32) {
    let mut t = Table::new(s);
    let id = t.g.mobs.spawn(kind(s, name), AT, false, false);
    t.ticks(1);
    (t, id)
}

/// 真的一局里 `/summon` 一只 `name`，返回编号。
#[track_caller]
fn summon(s: &Started, t: &mut Table, name: &str) -> u32 {
    let last = t.g.mobs.list.last().map_or(0, |m| m.id);
    let line = format!("summon {} 4 64 4", own(name));
    let o = t.g.execute(&line, PermissionLevel::Gamemasters, &mut t.w);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    let k = kind(s, name);
    let new: Vec<u32> = t.g.mobs.list.iter().filter(|m| m.id > last && m.kind == k).map(|m| m.id).collect();
    assert_eq!(new.len(), 1, "{line} 应放出一只");
    new[0]
}

// ---------------- 没重写的不进 JVM ----------------

/// compat-bridge-hooks / 没重写的不进 JVM / 什么都没重写（生物；方块和物品的在 scenario_compat_bridge_hooks）
#[test]
fn nothing_overridden_stays_out_of_jvm() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let before = jvmbridge::upcalls();

    // 出生
    let id = g.spawn_egg(kind(s, "plain"), AT).expect("没有监听取消");
    g.mob_ticks(5);
    // 右键：引擎自己喂
    let env = g.env();
    let i = g.mobs.find(id).expect("找得到");
    assert_eq!(g.mobs.interact(i, Some("wheat"), &env, &|_| AIR), Used::Spend, "引擎的喂食应吃掉小麦");
    // 出声、走
    let at = mob(&g, id).pos;
    hit(&mut g, id);
    g.mob_ticks(40);
    assert!(mob(&g, id).pos.distance(at) > 1.0, "前提：挨打以后走动过");

    assert_eq!(jvmbridge::upcalls(), before, "什么都没重写，不该进 JVM");

    // 重写了的计数要变，上面的"不变"才算数
    spawn(s, &mut g, "order");
    g.mob_ticks(1);
    assert!(jvmbridge::upcalls() > before, "重写了 tick 的走一刻应进 JVM");
}

/// compat-bridge-hooks / 没重写的不进 JVM（需求正文：抛异常的按没重写处理，同一种生物的同一个方法只写一次日志）
#[test]
fn throwing_methods_count_as_not_overridden() {
    let (s, _g) = shared(MOD);
    let log = Capture::start();
    let mut t = Table::new(s);

    // finalizeSpawn：两只都照样放出来
    let id = summon(s, &mut t, "thrower");
    summon(s, &mut t, "thrower");
    let start = t.g.mobs.get(id).expect("找得到").pos;

    // tick、customServerAiStep、travel：每刻都抛，引擎照样挪它
    t.ticks(40);
    assert_eq!(said_with(&log, "go "), ["go true", "go true"], "前提：两只都找到了路");
    let m = t.g.mobs.get(id).expect("应还在");
    assert!(m.alive());
    assert!(m.pos.x - start.x >= 2.0, "travel 抛异常，应由引擎挪动，只挪了 {}", m.pos.x - start.x);

    // mobInteract：照样喂
    interact(&mut t, id, Some(stack("minecraft:wheat", 2)));
    assert_eq!(*t.g.inv.hand(false), Some(stack("minecraft:wheat", 1)), "mobInteract 抛异常，引擎应照样喂掉一个");
    assert!(t.g.mobs.get(id).unwrap().love > 0, "喂了应进入求爱");
    interact(&mut t, id, None);

    // getSoundVolume：照默认的 1
    for _ in 0..2 {
        let from = t.g.mobs.out.events.len();
        let i = t.g.mobs.find(id).expect("找得到");
        assert!(t.g.mobs.hurt_from(&Sight(&t.w), i, 1.0, Cause::Cactus, 0, None, 0.0), "前提：受了伤");
        let heard = cries(&t.g.mobs.out.events[from..]);
        assert_eq!(heard.iter().map(|c| (c.0.as_str(), c.1)).collect::<Vec<_>>(), [("entity.pig.hurt", 1.0)], "getSoundVolume 抛异常，音量应是默认的 1");
        // 等无敌时间过去
        t.ticks(20);
    }

    let lines = log.lines();
    // tick 前后带空格，免得数进 `Mobs.tick(…)` 这样的调用栈
    for method in ["finalizeSpawn", " tick ", "customServerAiStep", "travel", "mobInteract", "getSoundVolume"] {
        assert_eq!(count_lines(&lines, &[&own("thrower"), method]), 1, "{method} 应只有一条错误：{lines:#?}");
    }
}

/// compat-bridge-hooks / 没重写的不进 JVM（需求正文：注册时问的两个方法抛异常，也按没重写处理）
#[test]
fn throwing_sound_methods_keep_the_type() {
    let (s, _g) = shared(MOD);
    let t = types::get(kind(s, "bad_sounds")).expect("bad_sounds 应照样注册");
    assert_eq!(t.builder.class.voice_pitch, 1.0, "getVoicePitch 抛异常，音调应不变");
    assert_eq!(t.builder.class.step_sound, "", "playStepSound 抛异常，和没重写一样没有脚步声");
    for method in ["getVoicePitch", "playStepSound"] {
        assert_eq!(count_lines(&s.log, &[&own("bad_sounds"), method]), 1, "{method} 应只有一条错误：{:#?}", s.log);
    }
}

// ---------------- 生物的每刻和移动 ----------------

/// compat-bridge-hooks / 生物的每刻和移动 / 先后
#[test]
fn three_methods_once_per_tick_in_order() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    spawn(s, &mut g, "order");
    let one = ["step customServerAiStep", "step travel", "step tick"];
    assert_eq!(ticks(&mut g, 3, "step "), [one, one, one].concat(), "3 刻应是 9 笔，每刻照这个先后");
}

/// compat-bridge-hooks / 生物的每刻和移动（需求正文：先后照 26.3；`aiStep` 在 `tick` 的 `super` 里面，走完以后）
#[test]
fn ai_step_comes_before_the_rest_of_tick() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    spawn(s, &mut g, "order_all");
    let one = ["step customServerAiStep", "step travel", "step aiStep", "step tick"];
    assert_eq!(ticks(&mut g, 2, "step "), [one, one].concat());
}

/// compat-bridge-hooks / 生物的每刻和移动 / 不许动
#[test]
fn empty_travel_stays_put() {
    let (s, _g) = shared(MOD);
    // 对照：同一个目标，没重写 travel 的走得动；需求正文：调了 super.travel 的由引擎挪动
    for name in ["walker", "strider"] {
        let mut g = game(s);
        let id = spawn(s, &mut g, name);
        assert_eq!(ticks(&mut g, 40, "go "), ["go true"], "前提：{name} 找到了路");
        let moved = mob(&g, id).pos.x - AT.x;
        assert!(moved >= 2.0, "{name} 应由引擎挪动，40 刻只走了 {moved} 格");
    }

    let mut g = game(s);
    let id = spawn(s, &mut g, "frozen");
    assert_eq!(ticks(&mut g, 40, "go "), ["go true"], "前提：目标是走到 8 格外");
    assert_eq!(mob(&g, id).pos, AT, "travel 什么都不做，40 刻后应还在原地");
}

/// compat-bridge-hooks / 身子在方块里（需求正文：没调 `super.travel` 的生物也算，照原版 `aiStep` 里 `travel` 以后总要查）
#[test]
fn self_travelling_mob_is_inside_too() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let fence = AT.floor().as_ivec3();
    g.world.set(fence, world::blocks::reg().parse(&own("thorns")).expect("thorns"));
    // 宽 0.5 的身子伸进那一格 0.2，碰不着单独一根栅栏的碰撞箱
    g.mobs.spawn(kind(s, "frozen"), fence.as_dvec3() + DVec3::new(-0.05, 0.0, 0.5), false, false);
    assert_eq!(ticks(&mut g, 3, "inside"), ["inside"; 3], "每刻一次");
}

/// compat-bridge-hooks / 生物的每刻和移动（需求正文：没调 `super.travel` 的只按模组自己设的速度和位置来）
#[test]
fn travel_without_super_follows_the_mod() {
    let (s, _g) = shared(MOD);
    for (name, want) in [("glider", DVec3::new(1.0, 0.0, 0.0)), ("slider", DVec3::new(0.0, 0.0, 2.0))] {
        let mut g = game(s);
        let id = spawn(s, &mut g, name);
        g.mob_ticks(4);
        let moved = mob(&g, id).pos - AT;
        assert!(moved.distance(want) < EPS_POS, "{name} 4 刻应挪 {want}，挪了 {moved}");
    }
}

// ---------------- 生物出生 ----------------

/// compat-bridge-hooks / 生物出生 / 出生时定样子
#[test]
fn finalize_spawn_sets_variant_once() {
    let (s, _g) = shared(MOD);
    let k = kind(s, "finalizer");
    let log = Capture::start();
    let mut g = game(s);
    let egg = stack(&own("finalizer_spawn_egg"), 1);
    assert_eq!(Kind::of_spawn_egg(egg.name()), Some(k), "前提：这是它的刷怪蛋");
    g.held = Some(egg);
    let id = g.spawn_egg(k, AT).expect("没有监听取消");
    assert_eq!(said_with(&log, "finalize "), [format!("finalize {id} SPAWN_ITEM_USE")]);
    assert_eq!(ticks(&mut g, 1, "variant "), [format!("variant {id} 3")]);

    // 存档再读回来，过一遍文本（照 scenario/compat_bridge_mobs.rs 的 save_and_read_back）
    let old = mob(&g, id).clone();
    let saved = old.save_ext();
    let text = serde_json::to_string(&saved.mod_data.clone().expect("它有自己的存档数据")).expect("写成 json");
    let back: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).expect("读回 json");
    let mut g2 = game(s);
    let mut m = Mob::default();
    m.kind = old.kind;
    (m.pos, m.yaw, m.health, m.age) = (old.pos, old.yaw, old.health, old.age);
    m.load_ext(&SavedExt { mod_data: Some(back), ..saved.clone() }, &g2.hooks);
    g2.mobs.restore(vec![m]);
    let new = g2.mobs.list.last().expect("读回来一只").id;
    assert_eq!(ticks(&mut g2, 1, "variant "), [format!("variant {new} 3")], "读回来的 variant 应还是 3");
    assert_eq!(said_with(&log, "finalize ").len(), 1, "finalizeSpawn 应只调了一次：{:#?}", said_with(&log, "finalize "));
}

/// compat-bridge-hooks / 生物出生（需求正文：自然生成的调一次，带着原因）
#[test]
fn natural_spawns_are_finalized() {
    let (s, _g) = shared(MOD);
    let k = kind(s, "finalizer");
    let mut g = game(s);
    // 动物自然生成要站在草上
    g.world.grass = true;
    let env = g.env();
    let log = Capture::start();
    for _ in 0..5 {
        g.mobs.spawn_group(&g.world, k, 0, 0, &env);
    }
    let want: Vec<String> = g.mobs.list.iter().filter(|m| m.kind == k).map(|m| format!("finalize {} NATURAL", m.id)).collect();
    assert!(!want.is_empty(), "前提：生成得出来");
    assert_eq!(said_with(&log, "finalize "), want, "每只各一次");
}

/// compat-bridge-hooks / 生物出生（调了 `super.finalizeSpawn` 的动物，一群里第一只以后有 5% 是小的，照原版 `AgeableMob`）
#[test]
fn herds_have_babies() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let k = kind(s, "finalizer");
    let mut herd: types::GroupData = None;
    let log = Capture::start();
    let babies: Vec<bool> = (0..400)
        .map(|_| {
            let id = g.mobs.spawn(k, AT, false, false);
            g.mobs.finalize_spawn(id, sim::hooks::Why::Natural, &mut herd);
            mob(&g, id).baby()
        })
        .collect();
    let said: Vec<bool> = said_with(&log, "baby ").iter().map(|x| x == "baby true").collect();
    assert_eq!(said, babies, "super.finalizeSpawn 以后 isBaby() 就该是准的");
    let n = babies.iter().filter(|b| **b).count();
    assert!(!babies[0], "第一只总是大的");
    assert!((5..=45).contains(&n), "400 只里应有 5% 上下是小的，有 {n} 只");
    // 各自单独放的（刷怪蛋）都是大的
    for _ in 0..100 {
        let id = g.mobs.spawn(k, AT, false, false);
        g.mobs.finalize_spawn(id, sim::hooks::Why::Egg, &mut None);
        assert!(!mob(&g, id).baby());
    }
}

/// compat-bridge-hooks / 生物出生（需求正文：`summon` 放出的调一次，带着原因）
///
/// 原版 26.3 `SummonCommand` 给的原因是 `COMMAND`；`MOB_SUMMONED` 是别的方块、效果招来的。
#[test]
fn summoned_mobs_are_finalized() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let log = Capture::start();
    let id = summon(s, &mut t, "finalizer");
    let got = said_with(&log, "finalize ");
    assert_eq!(got.len(), 1, "应调一次：{got:?}");
    assert_eq!(got, [format!("finalize {id} COMMAND")]);
}

// ---------------- 右键生物 ----------------

/// compat-bridge-hooks / 右键生物 / 用掉
#[test]
fn stick_glows_and_wheat_is_eaten() {
    let (s, _g) = shared(MOD);
    let (mut t, id) = table_with(s, "toucher");
    assert!(!t.g.mobs.get(id).unwrap().glowing(), "前提：没在发光");

    let two = Some(stack("minecraft:stick", 2));
    assert_eq!(interact(&mut t, id, two.clone()), ["interact minecraft:stick"], "应调一次，手里是木棍");
    let m = t.g.mobs.get(id).unwrap();
    assert!(m.glowing(), "拿木棍点应发光");
    assert_eq!(m.love, 0, "拿木棍点不该进入求爱");
    assert_eq!(*t.g.inv.hand(false), two, "模组没动手里的木棍");

    assert_eq!(interact(&mut t, id, Some(stack("minecraft:wheat", 2))), ["interact minecraft:wheat"]);
    assert!(t.g.mobs.get(id).unwrap().love > 0, "走 super，应进入求爱");
    assert_eq!(*t.g.inv.hand(false), Some(stack("minecraft:wheat", 1)), "应吃掉一个小麦");
}

/// compat-bridge-hooks / 右键生物（需求正文：用掉了的不再使用手里的物品，`PASS` 的照旧往下走）
#[test]
fn consumed_interaction_skips_the_item() {
    let (s, _g) = shared(MOD);
    let (mut t, id) = table_with(s, "toucher");
    let used = interact(&mut t, id, Some(stack(&own("probe_used"), 1)));
    assert_eq!(used, [format!("interact {}", own("probe_used"))], "用掉了，不该再用手里的物品");
    let passed = interact(&mut t, id, Some(stack(&own("probe_pass"), 1)));
    assert_eq!(passed, [format!("interact {}", own("probe_pass")), "use probe_pass".to_string()], "PASS 应接着用手里的物品");
}

/// compat-bridge-hooks / 右键生物（需求正文：调 `super.mobInteract` 得到引擎的喂食，不看模组自己最后返回什么）
#[test]
fn super_mob_interact_feeds() {
    let (s, _g) = shared(MOD);
    let (mut t, id) = table_with(s, "wrapper");
    let lines = interact(&mut t, id, Some(stack("minecraft:wheat", 2)));
    assert!(t.g.mobs.get(id).unwrap().love > 0, "super 里应喂了它、进入求爱，模组说的：{lines:?}");
    assert_eq!(*t.g.inv.hand(false), Some(stack("minecraft:wheat", 1)), "super 里应吃掉一个小麦");
    assert_eq!(lines, ["super true"], "喂了的，super 的结果应算用掉");
}

/// compat-bridge-hooks / 右键生物（需求正文：喂食只在调 `super` 时做）
#[test]
fn refusing_mob_is_not_fed() {
    let (s, _g) = shared(MOD);
    let (mut t, id) = table_with(s, "refuser");
    let two = Some(stack("minecraft:wheat", 2));
    interact(&mut t, id, two.clone());
    assert_eq!(t.g.mobs.get(id).unwrap().love, 0, "没调 super，引擎不该自己喂");
    assert_eq!(*t.g.inv.hand(false), two, "小麦不该少");
}

/// compat-bridge-hooks / 右键生物（`mobInteract` 里问手里的东西有没有物品标签）
#[test]
fn item_tags_work_inside_mob_interact() {
    let (s, _g) = shared(MOD);
    for (item, want) in [("minecraft:iron_pickaxe", "pickaxe true"), ("minecraft:wheat", "pickaxe false")] {
        let (mut t, id) = table_with(s, "refuser");
        let log = Capture::start();
        interact(&mut t, id, Some(stack(item, 1)));
        assert!(log.lines().iter().any(|l| l.contains(want)), "{item} 应说 {want}：{:?}", log.lines());
    }
}

/// compat-bridge-hooks / 右键生物（调了 `super` 以后出错：已经喂过的照样算用掉，不喂第二遍）
#[test]
fn an_error_after_super_feeds_once() {
    let (s, _g) = shared(MOD);
    let mut t = Table::new(s);
    let id = t.g.mobs.spawn(kind(s, "late_thrower"), AT, true, false);
    t.ticks(1);
    let age = t.g.mobs.get(id).unwrap().age;
    assert!(age < 0, "前提：是小的");
    interact(&mut t, id, Some(stack("minecraft:wheat", 2)));
    assert_eq!(*t.g.inv.hand(false), Some(stack("minecraft:wheat", 1)), "应用掉一个");
    // 喂一次长大剩下时间的一成（`ageUp`）
    assert_eq!(t.g.mobs.get(id).unwrap().age, age + (-age / 200).max(1) * 20, "应只长大一次");
}

/// compat-bridge-hooks / 右键生物（需求正文：拴绳用上了的不调）
#[test]
fn lead_comes_before_mob_interact() {
    let (s, _g) = shared(MOD);
    let (mut t, id) = table_with(s, "toucher");
    let lines = interact(&mut t, id, Some(stack("minecraft:lead", 1)));
    assert!(t.g.mobs.get(id).unwrap().leash.is_some(), "前提：拴上了");
    assert_eq!(lines, Vec::<String>::new(), "拴绳用上了，不该调 mobInteract");
}

// ---------------- 生物的声音 ----------------

/// compat-bridge-hooks / 生物的声音 / 小声
#[test]
fn quiet_mob_with_pig_steps() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "quiet");

    let hurt = hit(&mut g, id);
    assert_eq!(hurt.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["entity.pig.hurt"]);
    assert!((hurt[0].1 - 0.4).abs() < EPS, "受伤声的音量应是 0.4，是 {}", hurt[0].1);
    // 需求正文：getVoicePitch 得到音调的倍数。原版的音调是 1 加减最多 0.2，这里是它的一半
    assert!((0.4 - EPS..=0.6 + EPS).contains(&hurt[0].2), "音调应是原来的一半，是 {}", hurt[0].2);

    let from = g.mobs.out.events.len();
    let start = mob(&g, id).pos;
    for _ in 0..100 {
        g.mob_ticks(1);
        if mob(&g, id).pos.distance(start) >= 4.0 {
            break;
        }
    }
    assert!(mob(&g, id).pos.distance(start) >= 4.0, "前提：走了 4 格");
    let heard: Vec<String> = cries(&g.mobs.out.events[from..]).into_iter().map(|c| c.0).filter(|n| n != "entity.pig.ambient").collect();
    assert!(!heard.is_empty(), "走 4 格应有脚步声");
    assert!(heard.iter().all(|n| n == "entity.pig.step"), "脚步声应是猪的：{heard:?}");
}

/// compat-bridge-hooks / 生物的声音（需求正文：音量也用在叫声和死亡声上）
#[test]
fn volume_covers_ambient_and_death() {
    let (s, _g) = shared(MOD);
    let mut g = game(s);
    let id = spawn(s, &mut g, "quiet");
    // 叫声是随机的，平均 500 刻一次；种子固定，每次跑都一样
    let mut ambient = None;
    for _ in 0..10_000 {
        let from = g.mobs.out.events.len();
        g.mob_ticks(1);
        ambient = cries(&g.mobs.out.events[from..]).into_iter().find(|c| c.0 == "entity.pig.ambient");
        if ambient.is_some() {
            break;
        }
    }
    let ambient = ambient.expect("10000 刻里应叫过");
    assert!((ambient.1 - 0.4).abs() < EPS, "叫声的音量应是 0.4，是 {}", ambient.1);

    let from = g.mobs.out.events.len();
    g.kill(id, true);
    let death: Vec<_> = cries(&g.mobs.out.events[from..]).into_iter().filter(|c| c.0 == "entity.pig.death").collect();
    assert_eq!(death.len(), 1, "应有一次死亡声");
    assert!((death[0].1 - 0.4).abs() < EPS, "死亡声的音量应是 0.4，是 {}", death[0].1);
}
