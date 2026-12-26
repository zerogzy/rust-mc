//! 场景测试：一刻由一个入口推进，命令和关界面在权威一侧，只用权威 crate（openspec 变更 game-tick，`specs/game-authority/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。走刻都用 `Game::tick`，宿主是空的 `NoHost`：没有按键、声音和粒子。

use game::access::EditWorld;
use game::command::{RED, WHITE};
use game::menu::HERE;
use game::{Action, Game, NoHost, Out, Show, Source, Ticked};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::hooks::command::literal;
use sim::hooks::server::VanillaMenu;
use sim::hooks::{Cmd, Env, ModDef, build};
use sim::item::Stack;
use sim::level::{BlockEntity, kind};
use sim::player::{GameMode, Keys};
use sim::uses::Menu;
use std::collections::HashMap;
use std::sync::Arc;
use world::{AIR, BlockId, STONE};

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

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 箱子在哪。
const AT: IVec3 = IVec3::new(0, 64, 2);

/// 生存玩家站在平地上，不在飞。
fn game() -> (Game, Flat) {
    let mut g = Game::new(FEET, GameMode::Survival);
    g.player.flying = false;
    g.time.speed = 1.0;
    g.time.paused = false;
    (g, Flat::default())
}

fn tick(g: &mut Game, w: &mut Flat) -> Ticked {
    g.tick(w, &mut NoHost::default())
}

/// 假翻译：语言键原样返回。
fn tr(key: &str, _: &[String]) -> String {
    key.to_string()
}

fn input(keys: Keys) -> Action {
    Action::PlayerInput { keys, aim: None, shift: keys.shift, carry: false, look: None }
}

/// 放一个箱子并打开。
fn open_chest(g: &mut Game, w: &mut Flat) {
    let id = world::id_of("chest").expect("应有箱子");
    w.apply(&[(AT.to_array(), id)]);
    g.lv.restore(AT, kind(id), BlockEntity { items: vec![None; sim::level::slot_count(id)], ..Default::default() });
    g.open_menu(Menu::Chest(AT, None), id, w);
    assert_eq!(g.menu.menu, Some(Menu::Chest(AT, None)), "前提：箱子开着");
}

fn closed(g: &Game) -> bool {
    g.out.iter().any(|o| matches!(o, Out::Close))
}

// game-authority / 一刻由一个入口推进 / 不经客户端走一刻
#[test]
fn 不经客户端走一刻() {
    let (mut g, mut w) = game();
    g.player.pos = FEET + DVec3::Y * 1.5;
    g.player.on_ground = false;
    let t0 = g.time.now();
    for _ in 0..20 {
        tick(&mut g, &mut w);
    }
    assert_eq!(g.ticks, 20);
    assert_eq!(g.time.now() - t0, 20.0, "世界时间走了 20 刻");
    assert!(g.player.on_ground && (g.player.pos.y - 64.0).abs() < 1e-6, "应落到地上，实际 {:?}", g.player.pos);
}

// game-authority / 一刻由一个入口推进 / 表现从返回值里取
#[test]
fn 表现从返回值里取() {
    let (mut g, mut w) = game();
    g.player.pos = FEET + DVec3::Y * 12.0;
    g.player.on_ground = false;
    assert_eq!(g.player.vitals.health, 20.0, "前提：满血");
    let mut heard = false;
    for _ in 0..60 {
        let t = tick(&mut g, &mut w);
        heard |= t.shows.iter().any(|s| matches!(s, Show::Sound { sound, source: Source::Players, .. } if sound.starts_with("entity.player.hurt") || sound.contains("fall")));
    }
    assert!(g.player.vitals.health < 20.0, "从 12 格高摔下来应扣血，实际 {}", g.player.vitals.health);
    assert!(heard, "受伤的声音应在 Game::tick 的返回值里");
}

// game-authority / 移动键经玩家输入动作 / 按住前进
// game-authority / 移动键经玩家输入动作 / 松开
#[test]
fn 移动键经输入动作() {
    let (mut g, mut w) = game();
    tick(&mut g, &mut w);
    let start = g.player.pos;
    g.act(input(Keys { forward: true, ..Default::default() }), &mut w);
    let mut last = start;
    for i in 0..10 {
        tick(&mut g, &mut w);
        assert!(g.player.pos.distance(last) > 0.01, "第 {i} 刻没在走");
        last = g.player.pos;
    }
    assert!(g.player.pos.distance(start) > 1.0, "10 刻应走出一格多，实际 {}", g.player.pos.distance(start));
    g.act(input(Keys::default()), &mut w);
    for _ in 0..20 {
        tick(&mut g, &mut w);
    }
    let stop = g.player.pos;
    tick(&mut g, &mut w);
    assert!(g.player.pos.distance(stop) < 1e-3, "松开以后应停下");
}

// game-authority / 指令由权威一侧执行 /原版命令
#[test]
fn 原版命令() {
    let (mut g, mut w) = game();
    g.allow_commands = true;
    let lines = g.command("/time set 1000", &mut w, &tr);
    assert_eq!(g.time.now(), 1000.0);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].1, WHITE);
}

// game-authority / 指令由权威一侧执行 /不认识的命令
#[test]
fn 不认识的命令() {
    let (mut g, mut w) = game();
    g.allow_commands = true;
    let t0 = g.time.now();
    let lines = g.command("/nosuchcommand", &mut w, &tr);
    assert_eq!(lines.iter().map(|l| l.1).collect::<Vec<_>>(), [RED, RED]);
    assert_eq!(lines[0].0, "command.unknown.command");
    assert_eq!(g.time.now(), t0);
    assert!(w.0.is_empty(), "世界不变");
}

/// 测试模组的指令要去的地方。
const FAR: DVec3 = DVec3::new(30.5, 64.0, -6.5);

/// `/rmctp` 交传送，`/rmccraft` 交打开工作台。
static MOD: ModDef = ModDef {
    id: "rmc_test_tick",
    deps: &[],
    init: |r| {
        r.register_commands(|d| {
            d.register(literal("rmctp").executes(|c| {
                c.ctx.cmd(Cmd::Teleport { pos: FAR, rot: None });
                Ok(1)
            }));
            d.register(literal("rmccraft").executes(|c| {
                c.ctx.cmd(Cmd::OpenMenu { menu: VanillaMenu::Crafting, title: None });
                Ok(1)
            }));
        });
    },
};

/// 装着测试模组的一局。
fn modded() -> (Game, Flat) {
    let (mut g, w) = game();
    g.lv.set_hooks(Arc::new(build(&[&MOD], &Env::default()).expect("建事件总线应当成功")));
    (g, w)
}

// game-authority / 指令由权威一侧执行 / 模组指令传送玩家
#[test]
fn 模组指令传送玩家() {
    let (mut g, mut w) = modded();
    assert!(g.player.pos.distance(FAR) > 10.0, "前提：离得远");
    let lines = g.command("/rmctp", &mut w, &tr);
    assert!(lines.is_empty(), "{lines:?}");
    assert!(g.player.pos.distance(FAR) < 1e-6, "应在 {FAR}，实际 {:?}", g.player.pos);
}

// game-authority / 指令由权威一侧执行 / 要开界面的指令
#[test]
fn 要开界面的指令() {
    let (mut g, mut w) = modded();
    assert!(g.menu.menu.is_none(), "前提：没开着方块的容器");
    g.command("/rmccraft", &mut w, &tr);
    assert_eq!(g.menu.menu, Some(Menu::Craft(HERE)));
    assert!(g.out.iter().any(|o| matches!(o, Out::Open { menu: Menu::Craft(p), .. } if *p == HERE)), "应通知界面打开");
    // 随身的界面不看距离：走几刻还开着
    for _ in 0..5 {
        tick(&mut g, &mut w);
    }
    assert_eq!(g.menu.menu, Some(Menu::Craft(HERE)));
}

// game-authority / 指令由权威一侧执行 /死着时发命令
#[test]
fn 死着照常执行() {
    let (mut g, mut w) = game();
    g.allow_commands = true;
    g.player.hurt(sim::vitals::Cause::Magic, f32::MAX);
    assert!(!g.player.alive());
    assert_eq!(g.command("/time set 1000", &mut w, &tr).len(), 1);
    assert_eq!(g.time.now(), 1000.0);
}

// 补充：命令宿主的方法都接上了——`/help` 列得到模组的指令，`/debug function` 写到给的目录、用给的时间
#[test]
fn 宿主接上了() {
    let (mut g, mut w) = modded();
    let lines = g.command("/help", &mut w, &tr);
    assert!(lines.iter().any(|l| l.0 == "/rmctp"), "{lines:?}");

    let dir = std::env::temp_dir().join(format!("rmc-test-game-debug-{}", std::process::id()));
    let pack = dir.join("datapacks/a");
    std::fs::create_dir_all(pack.join("data/t/function")).expect("建不了临时目录");
    std::fs::write(pack.join("pack.mcmeta"), r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#).expect("写不了文件");
    std::fs::write(pack.join("data/t/function/a.mcfunction"), "say hi\n").expect("写不了文件");
    g.cmd.engine = sim::commands::Commands::new(Some(dir.join("datapacks")), &g.lv.hooks);
    g.cmd.debug_dir = Some(dir.join("debug"));
    g.cmd.local_time = Some(|_| [2026, 1, 2, 3, 4, 5]);
    let o = g.execute("debug function t:a", sim::hooks::command::PermissionLevel::Owners, &mut w);
    let file = std::fs::read_to_string(dir.join("debug/debug-trace-2026-01-02_03.04.05.txt"));
    let _ = std::fs::remove_dir_all(&dir);
    assert!(o.error.is_none(), "{:?}", o.error);
    assert!(file.expect("应写出跟踪文件").contains("[C] say hi"));
}

// game-authority / 界面还能不能开着由权威一侧判断 / 方块拆了
#[test]
fn 方块拆了就关() {
    let (mut g, mut w) = game();
    open_chest(&mut g, &mut w);
    let id = g.menu_id;
    w.apply(&[(AT.to_array(), AIR)]);
    tick(&mut g, &mut w);
    assert!(g.menu.menu.is_none(), "容器应关了");
    assert!(closed(&g), "界面应收到关闭的通知");
    // 带旧编号的点击不处理
    g.inv.items[0] = Stack::named("stone", 10);
    let before = g.inv.items;
    g.act(Action::ContainerClick { container_id: id, slot_num: 0, button_num: 0, input: game::menu::ContainerInput::Pickup }, &mut w);
    assert_eq!(g.inv.items, before);
    assert!(g.inv.carried.is_none());
}

// game-authority / 界面还能不能开着由权威一侧判断 / 走远了
#[test]
fn 走远了就关() {
    let (mut g, mut w) = game();
    open_chest(&mut g, &mut w);
    g.player.pos = FEET + DVec3::new(9.5, 0.0, 0.0);
    tick(&mut g, &mut w);
    assert!(g.menu.menu.is_none(), "容器应关了");
    assert!(closed(&g), "界面应收到关闭的通知");
}

// game-authority / 界面还能不能开着由权威一侧判断 / 还在旁边
#[test]
fn 还在旁边不关() {
    let (mut g, mut w) = game();
    open_chest(&mut g, &mut w);
    g.player.pos = FEET + DVec3::new(3.0, 0.0, 0.0);
    for _ in 0..20 {
        tick(&mut g, &mut w);
    }
    assert_eq!(g.menu.menu, Some(Menu::Chest(AT, None)));
    assert!(!closed(&g));
}

// commands-functions / schedule / 在一刻里的位置（真的一刻：沙子和排期都是 2 刻，排期先跑）
#[test]
fn 排期在时间推进之后方块之前() {
    let dir = std::env::temp_dir().join(format!("rmc-test-{}-schedule", std::process::id()));
    let write = |path: &str, text: &str| {
        let p = dir.join("p").join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    write("pack.mcmeta", r#"{"pack":{"description":"","min_format":111,"max_format":111}}"#);
    write("data/minecraft/tags/function/tick.json", r#"{"values":["t:tick"]}"#);
    write("data/t/function/tick.mcfunction", "execute store result score a t run time query gametime");
    write("data/t/function/f.mcfunction", "execute store result score b t run time query gametime\nexecute store success score s t if block 0 70 0 sand");

    let (mut g, mut w) = game();
    g.cmd.engine = sim::commands::Commands::new(Some(dir.clone()), &g.lv.hooks);
    let _ = std::fs::remove_dir_all(&dir);
    let t0 = g.lv.time as i32;
    for line in ["scoreboard objectives add t dummy", "setblock 0 70 0 sand", "schedule function t:f 2t"] {
        let o = g.execute(line, sim::hooks::command::PermissionLevel::Gamemasters, &mut w);
        assert!(o.error.is_none(), "{line}：{:?}", o.error);
    }
    tick(&mut g, &mut w);
    assert_eq!(w.block(0, 70, 0), world::id_of("sand").unwrap(), "前提：第一刻沙子还没动");
    tick(&mut g, &mut w);
    let v = |k| g.cmd.engine.scoreboard.get(k, "t");
    assert_eq!((v("a"), v("b")), (Some(t0 + 1), Some(t0 + 2)));
    assert_eq!(v("s"), Some(1), "排期跑的时候沙子还在");
    assert_eq!(w.block(0, 70, 0), AIR, "同一刻里沙子随后掉下去");
}

// game-authority / 一刻由一个入口推进：冻结着（`tick freeze`）世界不动、玩家照常；只有世界的一刻不动玩家
#[test]
fn 冻结和只有世界的一刻() {
    let (mut g, mut w) = game();
    g.player.pos = FEET + DVec3::Y * 1.5;
    g.player.on_ground = false;
    let (t0, y0) = (g.time.now(), g.player.pos.y);
    let t = g.world_only_tick(&mut w);
    assert!(t.ran);
    assert_eq!((g.time.now() - t0, g.ticks, g.player.pos.y), (1.0, 0, y0), "时间走一刻，玩家的刻数和位置不动");
    g.lv.tick.set_frozen(true);
    let t = tick(&mut g, &mut w);
    assert!(!t.ran && t.shows.is_empty() && t.picked.is_empty());
    assert_eq!((g.time.now() - t0, g.ticks), (1.0, 1), "时间不走，玩家的刻数照走");
    tick(&mut g, &mut w);
    assert!(g.player.pos.y < y0, "玩家照样往下掉");
}
