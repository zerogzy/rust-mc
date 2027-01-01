//! 场景测试：玩家骑着东西、旁观附着时自己的一刻（openspec 变更 commands-entity-actions，specs/commands-entities/spec.md
//! 「骑着的实体」「spectate 命令」）。只用权威 crate：命令用 `Game::execute`，按键用 `Action::PlayerInput`，走刻用 `Game::tick`。
//! 不用走玩家的一刻的场景在 `crates/sim/tests/scenario/commands_actions.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。

use game::access::EditWorld;
use game::{Action, Game, NoHost};
use glam::DVec3;
use sim::Blocks;
use sim::commands::{Commands, Outcome, Turn};
use sim::gamerules::Rule;
use sim::hooks::command::{Feedback, PermissionLevel};
use sim::mob::{Kind, Mob};
use sim::player::{GameMode, Keys};
use world::{AIR, BlockId, STONE};

/// y < 64 是石头，改不了。
struct Flat;

impl Blocks for Flat {
    fn block(&self, _: i32, y: i32, _: i32) -> BlockId {
        if y < 64 { STONE } else { AIR }
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, _: &[([i32; 3], BlockId)]) -> bool {
        false
    }
}

/// 玩家骑着牛时脚在牛脚上方多高：牛的乘客点 1.36875，玩家的坐骑点 0.6。
const ON_COW: f64 = 1.36875 - 0.6;
const PIG_SEAT: f64 = 0.86875;

/// 玩家站在 (0.5, 64, 0.5)，不自然生成生物。
fn game(mode: GameMode) -> Game {
    let mut g = Game::new(DVec3::new(0.5, 64.0, 0.5), mode);
    g.player.on_ground = true;
    g.player.flying = mode == GameMode::Spectator;
    g.time.speed = 1.0;
    g.time.paused = false;
    assert!(g.lv.game_rules.set(Rule::SPAWN_MOBS, 0));
    g
}

fn run(g: &mut Game, line: &str) -> Outcome {
    g.execute(line, PermissionLevel::Gamemasters, &mut Flat)
}

/// 执行一行，要成功，返回 1。
#[track_caller]
fn ok(g: &mut Game, line: &str) -> Vec<String> {
    let o = run(g, line);
    assert!(o.error.is_none(), "{line} 报错：{:?}", o.error);
    assert_eq!(o.results, [(true, 1)], "{line}");
    let key = |k: &str, _: &[String]| k.to_string();
    o.feedback.iter().map(|(Feedback::Success(t) | Feedback::Failure(t))| t.render(&key)).collect()
}

fn tick(g: &mut Game) {
    g.tick(&mut Flat, &mut NoHost::default());
}

fn press(g: &mut Game, keys: Keys) {
    g.act(Action::PlayerInput { keys, aim: None, shift: keys.shift, look: None }, &mut Flat);
}

fn forward() -> Keys {
    Keys { forward: true, ..Default::default() }
}

fn shift() -> Keys {
    Keys { shift: true, ..Default::default() }
}

fn only(g: &Game, kind: Kind) -> &Mob {
    let all: Vec<&Mob> = g.mobs.list.iter().filter(|m| m.kind == kind).collect();
    assert_eq!(all.len(), 1, "应正好有一只 {kind:?}");
    all[0]
}

/// 把这种生物挪开。
fn shove(g: &mut Game, kind: Kind, by: DVec3) {
    g.mobs.list.iter_mut().filter(|m| m.kind == kind).for_each(|m| m.pos += by);
}

/// `execute as <who> on vehicle` 是不是这种生物。
fn rides(g: &mut Game, who: &str, ty: &str) -> bool {
    run(g, &format!("execute as {who} on vehicle if entity @s[type={ty}]")).results.iter().any(|r| r.0)
}

/// `execute as <who> on vehicle` 有没有结果。
fn mounted(g: &mut Game, who: &str) -> bool {
    let o = run(g, &format!("execute as {who} on vehicle run data get entity @s Pos"));
    assert!(o.error.is_none(), "{:?}", o.error);
    o.results.iter().any(|r| r.0)
}

#[track_caller]
fn close(a: DVec3, b: DVec3) {
    assert!(a.distance(b) < 1e-6, "在 {a}，应在 {b}");
}

// commands-entities / 骑着的实体 / 玩家骑着
#[test]
fn 玩家骑着牛() {
    let mut g = game(GameMode::Survival);
    ok(&mut g, "summon cow 4 64 4");
    tick(&mut g);
    assert!(!mounted(&mut g, "@s"), "前提：还没骑着");
    ok(&mut g, "ride @s mount @e[type=cow,limit=1]");
    press(&mut g, forward());
    for i in 0..20 {
        // 牛自己也在走
        shove(&mut g, Kind::Cow, DVec3::X * 0.1);
        tick(&mut g);
        let seat = only(&g, Kind::Cow).pos + DVec3::Y * ON_COW;
        assert!(g.player.pos.distance(seat) < 1e-6, "第 {i} 刻不在牛背上：{}，应在 {seat}", g.player.pos);
        assert!(rides(&mut g, "@s", "cow"), "第 {i} 刻");
    }

    press(&mut g, shift());
    tick(&mut g);
    assert!(!mounted(&mut g, "@s"), "潜行以后还骑着");
    press(&mut g, Keys::default());
    // 不再跟着牛
    let at = g.player.pos;
    shove(&mut g, Kind::Cow, DVec3::X * 10.0);
    for _ in 0..5 {
        tick(&mut g);
    }
    assert!(!mounted(&mut g, "@s"));
    assert!(g.player.pos.with_y(0.0).distance(at.with_y(0.0)) < 1.0, "从 {at} 跟到了 {}", g.player.pos);
}

// commands-entities / 骑着的实体 / 存和读
#[test]
fn 存了再读都还骑着() {
    let mut g = game(GameMode::Survival);
    ok(&mut g, r#"summon pig 8 64 8 {Passengers:[{id:"minecraft:chicken"}]}"#);
    ok(&mut g, "summon cow 4 64 4");
    ok(&mut g, "ride @s mount @e[type=cow,limit=1]");
    tick(&mut g);

    // 编号不保留：读档以后整体换一批
    let ids: Vec<u32> = g.mobs.list.iter().map(|m| m.id).collect();
    let saved = g.cmd.engine.save(&ids, &[], g.lv.time);
    for m in &mut g.mobs.list {
        m.id += 1000;
    }
    let ids: Vec<u32> = ids.iter().map(|i| i + 1000).collect();
    let mut engine = Commands::new(None, &g.lv.hooks);
    engine.restore(&saved, &ids, &[], g.lv.time);
    g.cmd.engine = engine;

    for _ in 0..5 {
        tick(&mut g);
    }
    assert!(rides(&mut g, "@s", "cow"), "玩家骑着牛");
    assert!(rides(&mut g, "@e[type=chicken]", "pig"), "鸡骑着猪");
    close(g.player.pos, only(&g, Kind::Cow).pos + DVec3::Y * ON_COW);
    close(only(&g, Kind::Chicken).pos, only(&g, Kind::Pig).pos + DVec3::Y * PIG_SEAT);
}

/// 旁观的玩家附在一头猪上，走过一刻。
fn watching() -> Game {
    let mut g = game(GameMode::Spectator);
    ok(&mut g, "summon pig 8 64 8");
    ok(&mut g, "spectate @e[type=pig,limit=1]");
    tick(&mut g);
    assert!(g.cmd.engine.watching().is_some(), "前提：附着");
    close(g.player.pos, only(&g, Kind::Pig).pos);
    g
}

/// 看回自己了：猪挪开也不跟，按移动键自己能飞。
#[track_caller]
fn free(g: &mut Game) {
    assert!(g.cmd.engine.watching().is_none(), "还附着");
    press(g, Keys::default());
    shove(g, Kind::Pig, DVec3::X * 10.0);
    let at = g.player.pos;
    tick(g);
    assert!(g.player.pos.distance(at) < 0.5, "从 {at} 跟到了 {}", g.player.pos);
    let at = g.player.pos;
    press(g, forward());
    for _ in 0..10 {
        tick(g);
    }
    assert!(g.player.pos.with_y(0.0).distance(at.with_y(0.0)) > 1.0, "应能自己飞：{at} 到 {}", g.player.pos);
    assert!(g.player.flying && g.cmd.engine.watching().is_none());
}

// commands-entities / spectate 命令 / 附上和回来
#[test]
fn 旁观附着跟着猪() {
    let mut g = watching();
    let from = only(&g, Kind::Pig).pos;
    // 附着时移动键不起作用
    press(&mut g, forward());
    for i in 0..20 {
        shove(&mut g, Kind::Pig, DVec3::X * 0.2);
        g.mobs.list[0].yaw += 7.0;
        tick(&mut g);
        let pig = only(&g, Kind::Pig);
        assert!(g.player.pos.distance(pig.pos) < 1e-6, "第 {i} 刻：玩家在 {}，猪在 {}", g.player.pos, pig.pos);
        assert_eq!((g.player.y_rot, g.player.x_rot), (pig.yaw, pig.pitch), "第 {i} 刻的朝向");
    }
    assert!(only(&g, Kind::Pig).pos.distance(from) > 2.0, "前提：猪走开了几格");
    assert_eq!(ok(&mut g, "spectate"), ["commands.spectate.success.stopped"]);
    free(&mut g);
}

// player-movement / 服务端挪他 / 传送时说了朝向：附着时被传送，当场就说绝对的（`setCamera(this)`），以后不再说一遍
#[test]
fn 附着时被传送只说一次() {
    let mut g = watching();
    (g.walks, g.spawned) = (Some(Default::default()), true);
    tick(&mut g);
    g.walks.as_mut().unwrap().out.clear();
    let turn = [g.player.y_rot, g.player.x_rot];
    ok(&mut g, "tp @s 20.5 70.0 0.5");
    for _ in 0..3 {
        tick(&mut g);
    }
    let said = std::mem::take(&mut g.walks.as_mut().unwrap().out);
    assert_eq!(said.iter().map(|p| (p.pos, p.turn)).collect::<Vec<_>>(), [(DVec3::new(20.5, 70.0, 0.5), Turn::to(turn))]);
}

// commands-entities / spectate 命令 / 按潜行
#[test]
fn 按潜行回到自己() {
    let mut g = watching();
    press(&mut g, shift());
    tick(&mut g);
    free(&mut g);
}

// commands-entities / spectate 命令 / 目标没了
#[test]
fn 目标没了回到自己() {
    let mut g = watching();
    ok(&mut g, "kill @e[type=pig]");
    for _ in 0..25 {
        tick(&mut g);
    }
    assert!(!g.mobs.list.iter().any(|m| m.kind == Kind::Pig), "前提：猪没了");
    free(&mut g);
}

// commands-entities / spectate 命令（需求里写的：不再旁观时也回到自己）
#[test]
fn 不再旁观回到自己() {
    let mut g = watching();
    ok(&mut g, "gamemode creative");
    tick(&mut g);
    assert!(g.cmd.engine.watching().is_none());
    shove(&mut g, Kind::Pig, DVec3::X * 10.0);
    let at = g.player.pos;
    tick(&mut g);
    assert!(g.player.pos.distance(at) < 1.0, "从 {at} 跟到了 {}", g.player.pos);
}
