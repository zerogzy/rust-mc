//! 场景测试：`/carryon`（openspec 变更 mod-config-commands，`specs/mod-commands/spec.md`「Carry On 的指令」）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 事件总线用 `modlist` 里的 `carryon` 建，装到 `Controller` 的 `lv` 和 `mobs` 上。没有加载配置文件，配置是默认值，不碰磁盘；
//! - 指令走聊天栏的入口 `commands::say`，返回的 `Reply::Lines` 就是聊天栏多出来的几行。翻译是假的，原样返回语言键。
//!   `say` 里玩家总是最高级，也不给执行结果的数，所以「权限」和要看结果的地方直接用分发器的 `execute`；
//! - "世界推进 1 刻"是触发一次玩家每刻事件（[`tick`]）：每刻里和搬运有关的就是这一步；
//! - 掉落物是 `Level::events` 里的 `Pop`、`Throw`（客户端每刻收走，变成地上的物品）；
//! - "3 格以内"按每个轴差几格算（以玩家脚所在的格子为中心，7×7×7）。

use crate::camera::Controller;
use crate::commands::{Reply, say};
use crate::gui::chat::WHITE;
use crate::interact::{EditWorld, Sight};
use crate::testkit::{Flat, block_carry, carried, set_carried};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::hooks::command::{CommandOutcome, CommandSource, PermissionLevel};
use sim::hooks::{Cmd, Ctx, Env, build};
use sim::item::Stack;
use sim::level::{BlockEntity, Event};
use sim::player::GameMode;
use sim::vitals::Effect;
use std::collections::BTreeMap;
use std::sync::Arc;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

// ---------------- 辅助 ----------------

/// 玩家脚所在的格子。
const FEET: IVec3 = IVec3::new(0, 64, 0);

fn chest() -> BlockId {
    reg().default_of("chest").expect("应有箱子")
}

/// 生存模式的玩家站在 (0.5, 64, 0.5) 的石头上，模组列表是 `[carryon]`，手上没有搬着东西。
fn controller() -> Controller {
    let mods = modlist::selected(Some(&["carryon"])).expect("模组列表里应有 carryon");
    let hooks = Arc::new(build(&mods, &Env::default()).unwrap_or_else(|e| panic!("模组列表 [carryon] 应通过启动检查：{e}")));
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    c.game.allow_commands = true;
    c.game.lv.set_hooks(hooks.clone());
    c.game.mobs.set_hooks(hooks);
    assert!(!carrying(&c), "前提：手上没有搬着东西");
    assert!(drops(&c).is_empty(), "前提：没有掉落物");
    c
}

/// 让玩家搬着一个装着 3 个圆石的箱子。
fn carry_chest(c: &mut Controller) {
    let mut items = vec![None; 27];
    items[0] = Some(Stack::named("cobblestone", 3).expect("应有圆石"));
    let inside = BlockEntity { items, ..Default::default() };
    let g = &mut c.game;
    set_carried(&mut g.player, &mut g.inv, &g.lv.hooks, block_carry(chest(), Some(inside)));
    assert!(carrying(c), "前提：搬着箱子");
}

fn carrying(c: &Controller) -> bool {
    let some = carried(&c.game.player, &c.game.lv.hooks).is_some();
    assert_eq!(c.game.inv.hands.busy, some, "手占着没有应和搬没搬东西一致");
    some
}

/// 走一刻里和搬运有关的那一步。
fn tick(c: &mut Controller, w: &mut Flat) {
    let g = &mut c.game;
    crate::hooks::player_tick_near(g.ticks + 1, Some(&g.mobs), &mut g.player, &mut g.inv, w, &mut g.lv, &mut None);
    g.mobs.run_level_cmds(&mut g.lv);
}

fn slow_down(c: &mut Controller) {
    c.game.player.affect(Effect::Slowness, 600, 0);
    assert!(slowed(c), "前提：玩家有缓慢效果");
}

fn slowed(c: &Controller) -> bool {
    c.game.player.vitals.amp(Effect::Slowness).is_some()
}

/// 在聊天栏发一行，返回聊天栏多出来的几行（文字、颜色）。
fn chat(c: &mut Controller, w: &mut Flat, line: &str) -> Vec<(String, u32)> {
    match say(line, c, w, &|key, _| key.to_string()) {
        Reply::Lines(l) => l,
        Reply::Builtin => panic!("`{line}` 应由模组执行，却当成了写死的指令"),
    }
}

/// 一行白字。
fn white(s: &str) -> Vec<(String, u32)> {
    vec![(s.to_string(), WHITE)]
}

/// 以 `level` 级的执行者直接执行一行（不带斜杠），返回结果和交出的命令；命令不执行。
fn run_as(c: &Controller, w: &Flat, level: PermissionLevel, line: &str) -> (CommandOutcome, Vec<Cmd>) {
    let actor = crate::hooks::actor(&c.game.player, &c.game.inv);
    let source = CommandSource::new(&actor, level);
    let view = Sight(w);
    let mut ctx = Ctx::new(&view, c.game.lv.world_info(), &c.game.lv.census, 1, 1);
    let out = c.game.lv.hooks.commands().expect("carryon 应注册了指令").execute(line, &source, &mut ctx);
    (out, ctx.finish().1)
}

fn count<'a>(stacks: impl Iterator<Item = &'a Stack>) -> BTreeMap<&'static str, u32> {
    let mut m = BTreeMap::new();
    for s in stacks {
        *m.entry(s.name()).or_insert(0) += s.count as u32;
    }
    m
}

/// 掉出来的东西：名字 → 总个数。
fn drops(c: &Controller) -> BTreeMap<&'static str, u32> {
    count(c.game.lv.events.iter().filter_map(|e| match e {
        Event::Pop { stack, .. } | Event::Throw { stack, .. } => Some(stack),
        _ => None,
    }))
}

/// 世界里所有的箱子。
fn chests(w: &Flat) -> Vec<IVec3> {
    w.0.iter().filter(|(_, b)| reg().block(**b).name == "chest").map(|(p, _)| IVec3::from_array(*p)).collect()
}

/// 玩家 3 格以内的全部格子，包括玩家所在的。
fn within_3() -> impl Iterator<Item = IVec3> {
    (-3..=3).flat_map(|y| (-3..=3).flat_map(move |z| (-3..=3).map(move |x| FEET + IVec3::new(x, y, z))))
}

// ---------------- 场景 ----------------

// mod-commands / Carry On 的指令 / 清掉
#[test]
fn clear_removes_carried_chest() {
    let (mut c, mut w) = (controller(), Flat::default());
    carry_chest(&mut c);
    slow_down(&mut c);

    assert_eq!(chat(&mut c, &mut w, "/carryon clear"), white("Cleared 1 Item!"));
    assert!(!carrying(&c), "手上不应再搬着东西");
    assert!(!slowed(&c), "缓慢效果应去掉了");
    // 当时没有，过 1 刻也没有
    for when in ["执行后", "再过 1 刻"] {
        assert!(chests(&w).is_empty(), "{when}：世界里不应有新的箱子：{:?}", chests(&w));
        assert!(drops(&c).is_empty(), "{when}：不应有新的掉落物：{:?}", drops(&c));
        tick(&mut c, &mut w);
    }
    assert!(chests(&w).is_empty() && drops(&c).is_empty(), "东西应直接消失");
}

// mod-commands / Carry On 的指令 / 没搬东西也这么说
#[test]
fn clear_with_empty_hands_says_the_same() {
    let (mut c, mut w) = (controller(), Flat::default());
    slow_down(&mut c);

    assert_eq!(chat(&mut c, &mut w, "/carryon clear"), white("Cleared 1 Item!"));
    assert!(slowed(&c), "没搬东西时缓慢效果应还在");
}

// mod-commands / Carry On 的指令 / 放下
#[test]
fn place_puts_chest_near_player() {
    let (mut c, mut w) = (controller(), Flat::default());
    carry_chest(&mut c);
    // 需求正文：`place` 也去掉缓慢效果
    slow_down(&mut c);

    assert_eq!(chat(&mut c, &mut w, "/carryon place"), white("Placed 1 Item!"));
    tick(&mut c, &mut w);
    assert!(!carrying(&c), "手上不应再搬着东西");
    assert!(!slowed(&c), "缓慢效果应去掉了");
    let at = chests(&w);
    assert_eq!(at.len(), 1, "世界里应正好有 1 个箱子：{at:?}");
    assert!(within_3().any(|p| p == at[0]), "箱子应在玩家 3 格以内，实际在 {}", at[0]);
    // 玩家站在 (0.5, 64, 0.5)，身体占着 FEET 和它上面一格
    assert!(at[0] != FEET && at[0] != FEET + IVec3::Y, "箱子不应放在玩家身上，实际在 {}", at[0]);
    let be = c.game.lv.entities.get(&at[0]).expect("放下的箱子应有方块实体");
    assert_eq!(count(be.items.iter().flatten()), BTreeMap::from([("cobblestone", 3)]), "箱子里应有 3 个圆石");
    assert!(drops(&c).is_empty(), "放下了就不应再掉东西：{:?}", drops(&c));
}

// mod-commands / Carry On 的指令 / 没有地方放
#[test]
fn place_without_room_drops_items() {
    let (mut c, mut w) = (controller(), Flat::default());
    // 只填 3 格以内，更远的地方照旧是空的
    w.apply(&within_3().map(|p| (p.to_array(), STONE)).collect::<Vec<_>>());
    for p in within_3() {
        assert_ne!(w.block(p.x, p.y, p.z), AIR, "前提：3 格以内 {p} 不是空气");
    }
    carry_chest(&mut c);

    chat(&mut c, &mut w, "/carryon place");
    tick(&mut c, &mut w);
    assert!(!carrying(&c), "手上不应再搬着东西");
    assert_eq!(drops(&c), BTreeMap::from([("chest", 1), ("cobblestone", 3)]), "掉落物应是 1 个箱子和 3 个圆石");
    assert!(chests(&w).is_empty(), "掉成了物品就不应再放出箱子：{:?}", chests(&w));
}

// mod-commands / Carry On 的指令 / 权限
#[test]
fn targets_and_place_need_level_2() {
    let (mut c, w) = (controller(), Flat::default());
    carry_chest(&mut c);
    slow_down(&mut c);

    let (out, cmds) = run_as(&c, &w, PermissionLevel::Moderators, "carryon clear");
    assert_eq!(out.result, Ok(1), "1 级应能执行 /carryon clear");
    assert!(cmds.iter().any(|x| matches!(x, Cmd::SetData { key, .. } if key.id().to_string() == "carryon:carry")),"/carryon clear 应交出清掉搬着的东西的命令");

    for line in ["carryon clear @s", "carryon place"] {
        let (out, cmds) = run_as(&c, &w, PermissionLevel::Moderators, line);
        let e = out.result.expect_err(&format!("1 级执行 `{line}` 应报错"));
        assert_eq!(e.key(), Some("command.unknown.argument"), "`{line}`：不够格的节点当作不存在");
        assert_eq!(cmds.len(), 0, "`{line}` 报错时不应交出命令");
        // 对照：2 级能执行，证明上面报错是因为权限
        let (out, cmds) = run_as(&c, &w, PermissionLevel::Gamemasters, line);
        assert_eq!(out.result, Ok(1), "对照：2 级应能执行 `{line}`");
        assert!(!cmds.is_empty(), "对照：2 级执行 `{line}` 应交出命令");
    }
}

// mod-commands / Carry On 的指令 / 调试搬着的方块
#[test]
fn debug_shows_carried_block() {
    let (mut c, mut w) = (controller(), Flat::default());
    carry_chest(&mut c);

    let lines = chat(&mut c, &mut w, "/carryon debug");
    assert_eq!(lines.len(), 3, "反馈应有 3 行：{lines:?}");
    for ((text, color), head) in lines.iter().zip(["Block: ", "BlockState: ", "NBT: "]) {
        assert!(text.starts_with(head), "这一行应以 `{head}` 开头：{text}");
        assert_eq!(*color, WHITE, "成功的反馈是白色：{text}");
    }
    assert!(lines[0].0.contains("minecraft:chest"), "第一行应含有 minecraft:chest：{}", lines[0].0);
}

// mod-commands / Carry On 的指令 / 调试时没搬东西
#[test]
fn debug_with_empty_hands_is_silent() {
    let (mut c, mut w) = (controller(), Flat::default());

    assert_eq!(chat(&mut c, &mut w, "/carryon debug"), vec![], "没搬东西时聊天栏不应多出字");
    let (out, _) = run_as(&c, &w, PermissionLevel::Owners, "carryon debug");
    assert_eq!(out.result, Ok(0), "没搬东西时结果应是 0");
    assert!(out.feedback.is_empty(), "没搬东西时不应有反馈：{:?}", out.feedback);
}
