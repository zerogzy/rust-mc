//! 场景测试：能力 ftb-essentials（openspec 变更 ftb-essentials-mod，`specs/ftb-essentials/spec.md`）里除「套件」以外的场景。
//! 「套件」在 `kits.rs`；「默认不装 / 没装」要另一个进程，在 `tests/scenario_ftb_not_installed.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。指令走 `Game::command`，走刻用 `Game::tick`。
//! 冷却看的是墙上时钟，测试里不等：要过冷却时存档再打开（[`reopen`]，冷却不随存档）。

use game::access::{EditWorld, Sight};
use game::command::RED;
use game::menu::{ContainerInput, HERE, SlotRef};
use game::{Action, Game, NoHost, Out};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::hooks::command::{CommandError, CommandSource, PermissionLevel, Text};
use sim::hooks::{Attachments, Hooks};
use sim::item::{Slot, Stack};
use sim::player::{GameMode, Keys};
use sim::uses::Menu;
use sim::vitals::{Cause, Effect};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use world::{AIR, BlockId, STONE};

// ---------------- 测试世界 ----------------

/// y < 64 是石头，改过的格子记在表里；`ocean` = 到处是海洋群系。
#[derive(Default)]
pub(super) struct Flat {
    over: HashMap<[i32; 3], BlockId>,
    ocean: bool,
}

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.over.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.over.extend(list.iter().copied());
        !list.is_empty()
    }
    fn roof(&self, x: i32, z: i32) -> i32 {
        let placed = self.over.iter().filter(|(p, b)| p[0] == x && p[2] == z && **b != AIR).map(|(p, _)| p[1] + 1);
        placed.max().map_or(64, |y| y.max(64))
    }
    fn is_biome(&self, _: IVec3, name: &str) -> Option<bool> {
        Some(self.ocean && name.contains("ocean"))
    }
}

// ---------------- 一局游戏 ----------------

/// 装了 ftbessentials 的事件总线。一个进程一份：附件的键认的是登记它的那一份，存档再打开要用同一份。
fn hooks() -> Arc<Hooks> {
    static HOOKS: OnceLock<Arc<Hooks>> = OnceLock::new();
    HOOKS
        .get_or_init(|| {
            modtest::install_test_mods_with(&[&ftbessentials::MOD]);
            let rules = modtest::RulesDir::new();
            let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
            Arc::new(sim::hooks::build(&[&ftbessentials::MOD], &env).unwrap_or_else(|e| panic!("ftbessentials 应通过启动检查：{e}")))
        })
        .clone()
}

pub(super) const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

fn start(pos: DVec3, mode: GameMode) -> Game {
    let hooks = hooks();
    let mut g = Game::new(pos, mode);
    g.lv.set_hooks(hooks.clone());
    g.mobs.set_hooks(hooks);
    g.allow_commands = true;
    g.world_spawn = Some(IVec3::new(0, 64, 0));
    g
}

/// 生存模式、允许作弊，站在平地上，身上没有东西。
fn game() -> (Game, Flat) {
    (start(FEET, GameMode::Survival), Flat::default())
}

fn tick(g: &mut Game, w: &mut Flat) {
    g.tick(w, &mut NoHost::default());
}

/// 假翻译：没有参数时是键，有参数时是 `键(参数, 参数)`。
pub(super) fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { key.to_string() } else { format!("{key}({})", args.join(", ")) }
}

/// 发一行指令，返回聊天栏里加了哪几行。
fn run(g: &mut Game, w: &mut Flat, line: &str) -> Vec<String> {
    g.command(line, w, &tr).into_iter().map(|l| l.0).collect()
}

/// 指令返回的数、或者报的错（`Game::command` 不给返回值）。只问一遍，交出的命令不执行，不改这局游戏。
fn result(g: &mut Game, w: &Flat, line: &str, level: PermissionLevel) -> Result<i32, CommandError> {
    let hooks = g.lv.hooks.clone();
    let actor = game::bus::actor(&g.player, &g.inv);
    let source = CommandSource::new(&actor, level);
    let (out, _) = g.lv.with_ctx(&Sight(w), &actor, |ctx| hooks.commands().expect("模组应注册了指令").execute(line, &source, ctx));
    out.result
}

/// 走到别处。
fn go(g: &mut Game, pos: DVec3) {
    (g.player.pos, g.player.old_pos) = (pos, pos);
}

/// 玩家站在哪一格。
fn cell(g: &Game) -> IVec3 {
    g.player.pos.floor().as_ivec3()
}

fn assert_at(g: &Game, want: DVec3) {
    assert!(g.player.pos.distance(want) < 1e-6, "应在 {want}，实际在 {}", g.player.pos);
}

/// 存档、重新打开：附件照存档的写法变成 JSON 文字再读回来（同 `client` 的 `save`），位置、朝向、物品栏、世界设置照搬，
/// 其余都是新的。
fn reopen(g: &Game) -> Game {
    let again = |a: &Attachments| {
        let text = serde_json::to_string(&a.save().unwrap_or_default()).expect("附件应能写成 JSON");
        let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(&text).expect("附件应能读回来");
        Attachments::load(&map, &g.lv.hooks)
    };
    let mut n = start(g.player.pos, g.player.mode);
    n.player.attachments = again(&g.player.attachments);
    n.lv.attachments = again(&g.lv.attachments);
    n.lv.shared.attachments = again(&g.lv.shared.attachments);
    (n.player.y_rot, n.player.x_rot) = (g.player.y_rot, g.player.x_rot);
    n.inv = g.inv.clone();
    (n.allow_commands, n.world_spawn, n.world_spawn_angle, n.spawn) = (g.allow_commands, g.world_spawn, g.world_spawn_angle, g.spawn);
    n
}

/// 死亡、重生，再走一刻。虚空的伤害无敌也挡不住。
fn die_and_respawn(g: &mut Game, w: &mut Flat) {
    assert!(g.player.hurt(Cause::Void, f32::MAX) && !g.player.alive(), "前提：玩家死了");
    tick(g, w);
    g.respawn();
    assert!(g.ready(&*w), "前提：重生点加载好了");
    assert!(g.player.alive(), "前提：重生了");
    tick(g, w);
}

pub(super) fn st(name: &str) -> Slot {
    let s = Stack::named(name, 1);
    assert!(s.is_some(), "物品表里应有 {name}");
    s
}

const COOLDOWN: &str = "ftbessentials.teleport.on_cooldown(";

/// 报的是冷却没到；返回还剩几秒（"9 minutes and 59 seconds" 这种写法）。
fn cooldown_left(lines: &[String]) -> i64 {
    let [line] = lines else { panic!("应只有一行冷却没到，实际 {lines:?}") };
    let time = line.strip_prefix(COOLDOWN).and_then(|s| s.strip_suffix(')')).unwrap_or_else(|| panic!("应报冷却没到，实际 {line}"));
    let part = |p: &str| {
        let (n, unit) = p.split_once(' ').unwrap_or_else(|| panic!("看不懂的时间 {time}"));
        let size = match unit.trim_end_matches('s') {
            "second" => 1,
            "minute" => 60,
            "hour" => 3600,
            _ => panic!("看不懂的时间 {time}"),
        };
        n.parse::<i64>().expect("时间里应是数") * size
    };
    time.split(" and ").map(part).sum()
}

// ---------------- 默认不装 ----------------

// ftb-essentials / 默认不装 / 装上
#[test]
fn 装上以后补全里有() {
    let (g, _) = game();
    let all = g.suggest_mod("");
    for name in ["heal", "home", "kit", "give_me_kit", "open"] {
        assert!(all.iter().any(|s| s == name), "应有 {name}：{all:?}");
    }
    for name in ["anvil", "crafting", "stonecutter"] {
        assert!(!all.iter().any(|s| s == name), "不应有 {name}：{all:?}");
    }
}

// ---------------- 权限等级照 jar ----------------

// ftb-essentials / 权限等级照 jar / 不允许作弊
#[test]
fn 不允许作弊() {
    let (mut g, mut w) = game();
    g.allow_commands = false;
    g.player.vitals.health = 10.0;
    assert_eq!(run(&mut g, &mut w, "/sethome"), ["ftbessentials.home.set"]);
    let lines = g.command("/heal", &mut w, &tr);
    assert_eq!(lines.first(), Some(&("command.unknown.command".to_string(), RED)), "{lines:?}");
    assert_eq!(g.player.vitals.health, 10.0, "血量不变");
}

// ftb-essentials / 权限等级照 jar / 参数要权限
#[test]
fn 参数要权限() {
    let (mut g, mut w) = game();
    g.allow_commands = false;
    let none = ["ftbessentials.speed_boost.none(Player)"];
    assert_eq!(run(&mut g, &mut w, "/speed"), none);
    let lines = g.command("/speed 50", &mut w, &tr);
    assert_eq!(lines.first(), Some(&("command.unknown.argument".to_string(), RED)), "应报解析错误：{lines:?}");
    assert_eq!(run(&mut g, &mut w, "/speed"), none, "速度不变");
}

// ftb-essentials / 权限等级照 jar：名单里的逐条对。0、1 级只能用谁都能用的，2 级全能用
#[test]
fn 权限名单() {
    let everyone = ["back", "playerspawn", "spawn", "rtp", "home", "sethome", "delhome", "listhomes", "warp a", "listwarps", "trashcan", "enderchest", "speed", "give_me_kit a"];
    let level2 = [
        "heal", "feed", "extinguish", "fly", "god", "hat", "jump", "setwarp a", "delwarp a", "open anvil", "open crafting", "open stonecutter", "kit list", "enderchest @s", "speed 50", "speed 50 @s",
    ];
    let (mut g, w) = game();
    // 解析时的错误有出错位置；执行函数自己报的（没看着方块、没有权限领套件）没有，算作这条指令存在
    let mut usable = |line: &str, level| !matches!(result(&mut g, &w, line, level), Err(e) if e.cursor().is_some());
    for level in [PermissionLevel::All, PermissionLevel::Moderators] {
        for line in everyone {
            assert!(usable(line, level), "{level:?} 应能用 /{line}");
        }
        for line in level2 {
            assert!(!usable(line, level), "{level:?} 不应能用 /{line}");
        }
    }
    for line in everyone.into_iter().chain(level2) {
        assert!(usable(line, PermissionLevel::Gamemasters), "2 级应能用 /{line}");
    }
}

// ---------------- 传送的冷却和落点 ----------------

// ftb-essentials / 传送的冷却和落点 / 回家
#[test]
fn 回家() {
    let (mut g, mut w) = game();
    go(&mut g, DVec3::new(10.3, 70.0, 5.8));
    (g.player.y_rot, g.player.x_rot) = (37.0, 12.0);
    run(&mut g, &mut w, "/sethome");
    go(&mut g, DVec3::new(-40.2, 64.0, 91.7));
    (g.player.y_rot, g.player.x_rot) = (-120.0, -30.0);
    g.player.delta = DVec3::new(0.3, -0.5, 0.1);
    run(&mut g, &mut w, "/home");
    assert_at(&g, DVec3::new(10.5, 70.1, 5.5));
    assert_eq!((g.player.y_rot, g.player.x_rot), (37.0, 12.0), "朝向是设家时的");
    assert_eq!(g.player.delta, DVec3::ZERO);
}

// ftb-essentials / 传送的冷却和落点 / 冷却没到
#[test]
fn 创造模式也有冷却() {
    let mut w = Flat::default();
    let mut g = start(FEET, GameMode::Creative);
    run(&mut g, &mut w, "/sethome");
    run(&mut g, &mut w, "/home");
    let away = DVec3::new(20.0, 64.0, 20.0);
    go(&mut g, away);
    assert_eq!(result(&mut g, &w, "home", PermissionLevel::Owners).ok(), Some(0), "返回 0");
    cooldown_left(&run(&mut g, &mut w, "/home"));
    assert_eq!(g.player.pos, away, "位置不变");
}

// ftb-essentials / 传送的冷却和落点 / 共用冷却
#[test]
fn 两种出生点共用冷却() {
    let (mut g, mut w) = game();
    g.world_spawn = Some(IVec3::new(100, 64, -50));
    g.spawn = Some((IVec3::new(7, 64, 9), 45.0));
    run(&mut g, &mut w, "/spawn");
    assert_at(&g, DVec3::new(100.5, 64.1, -49.5));
    cooldown_left(&run(&mut g, &mut w, "/playerspawn"));
    assert_at(&g, DVec3::new(100.5, 64.1, -49.5));
    // 反过来也一样
    let mut g = reopen(&g);
    run(&mut g, &mut w, "/playerspawn");
    assert_at(&g, DVec3::new(7.5, 64.1, 9.5));
    cooldown_left(&run(&mut g, &mut w, "/spawn"));
    assert_at(&g, DVec3::new(7.5, 64.1, 9.5));
}

// ftb-essentials / 传送的冷却和落点：back 30 秒，home、warp 各 10 秒，spawn 10 秒，rtp 600 秒，互不相干
#[test]
fn 冷却各多长() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/sethome");
    run(&mut g, &mut w, "/setwarp a");
    // back 排最后：前面几次传送给它留下历史
    for (line, full) in [("/home", 10), ("/warp a", 10), ("/spawn", 10), ("/rtp", 600), ("/back", 30)] {
        let first = run(&mut g, &mut w, line);
        assert!(!first.iter().any(|l| l.starts_with(COOLDOWN)), "{line} 第一次不该在冷却：{first:?}");
        let left = cooldown_left(&run(&mut g, &mut w, line));
        // 两次之间过去的时间，机器忙时也不会有 5 秒
        assert!((full - 5..=full).contains(&left), "{line} 的冷却应是 {full} 秒，刚用完却剩 {left} 秒");
    }
}

// ftb-essentials / 传送的冷却和落点 / 重新打开世界
#[test]
fn 冷却不随存档() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/sethome");
    run(&mut g, &mut w, "/home");
    cooldown_left(&run(&mut g, &mut w, "/home"));
    let mut g = reopen(&g);
    go(&mut g, DVec3::new(50.5, 64.0, 0.5));
    run(&mut g, &mut w, "/home");
    assert_at(&g, DVec3::new(0.5, 64.1, 0.5));
}

// ftb-essentials / 传送的冷却和落点：死后重生，冷却照旧
#[test]
fn 死了冷却还在() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/sethome");
    run(&mut g, &mut w, "/home");
    die_and_respawn(&mut g, &mut w);
    cooldown_left(&run(&mut g, &mut w, "/home"));
}

// ---------------- 家和路径点 ----------------

// ftb-essentials / 家和路径点 / 第二个家
#[test]
fn 第二个家() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/sethome");
    assert_eq!(run(&mut g, &mut w, "/sethome 矿洞"), ["ftbessentials.home.too_many"]);
    assert_eq!(run(&mut g, &mut w, "/listhomes"), ["ftbessentials.home.for_player(Player)", "---", "ftbessentials.home.show_home(home, 0m)"], "仍只有一个家");
}

// ftb-essentials / 家和路径点 / 覆盖同名
#[test]
fn 覆盖同名的家() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/sethome");
    go(&mut g, DVec3::new(30.5, 64.0, 8.5));
    assert_eq!(run(&mut g, &mut w, "/sethome HOME"), ["ftbessentials.home.set"]);
    go(&mut g, FEET);
    run(&mut g, &mut w, "/home");
    assert_at(&g, DVec3::new(30.5, 64.1, 8.5));
}

// ftb-essentials / 家和路径点 / 没有这个路径点
#[test]
fn 没有这个路径点() {
    let (mut g, mut w) = game();
    assert_eq!(run(&mut g, &mut w, "/warp 没有"), ["ftbessentials.unknown_dest"]);
    assert_eq!(result(&mut g, &w, "warp 没有", PermissionLevel::Owners).ok(), Some(0), "返回 0");
    assert_eq!(g.player.pos, FEET);
}

// ftb-essentials / 家和路径点：没有这个名字、列表是空的、删掉以后
#[test]
fn 没有名字和删除() {
    let (mut g, mut w) = game();
    let mut say = |line: &str| run(&mut g, &mut w, line);
    assert_eq!(say("/home"), ["ftbessentials.unknown_dest"]);
    assert_eq!(say("/delhome"), ["ftbessentials.home.not_found"]);
    assert_eq!(say("/delwarp a"), ["ftbessentials.warp.not_found"]);
    assert_eq!(say("/listhomes"), ["ftbessentials.none"]);
    assert_eq!(say("/listwarps"), ["ftbessentials.none"]);
    // 路径点不限个数，名字存成小写
    for line in ["/setwarp A", "/setwarp b", "/setwarp c"] {
        assert_eq!(say(line), ["ftbessentials.warp.set"]);
    }
    assert_eq!(say("/listwarps"), ["a", "b", "c"].map(|n| format!("ftbessentials.home.show_home({n}, 0m)")));
    assert_eq!(say("/delwarp a"), ["ftbessentials.warp.deleted"]);
    assert_eq!(say("/warp a"), ["ftbessentials.unknown_dest"]);
    say("/sethome");
    assert_eq!(say("/delhome"), ["ftbessentials.home.deleted"]);
    assert_eq!(say("/listhomes"), ["ftbessentials.none"]);
}

// ftb-essentials / 家和路径点 / 列出来
#[test]
fn 列出路径点() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/setwarp a");
    go(&mut g, FEET + DVec3::X * 30.0);
    assert_eq!(run(&mut g, &mut w, "/listwarps"), ["ftbessentials.home.show_home(a, 30m)"]);
}

// ftb-essentials / 家和路径点 / 存了再读
#[test]
fn 家和路径点随存档() {
    let (mut g, mut w) = game();
    go(&mut g, DVec3::new(12.5, 64.0, 3.5));
    run(&mut g, &mut w, "/sethome");
    go(&mut g, DVec3::new(-70.5, 64.0, 41.5));
    run(&mut g, &mut w, "/setwarp a");
    go(&mut g, FEET);
    let mut g = reopen(&g);
    run(&mut g, &mut w, "/home");
    assert_at(&g, DVec3::new(12.5, 64.1, 3.5));
    run(&mut g, &mut w, "/warp a");
    assert_at(&g, DVec3::new(-70.5, 64.1, 41.5));
}

/// mod-server-data / 共用的模组数据在服务器上 / 传送点和工具包
#[test]
fn 路径点和套件记在服务器上() {
    let (mut g, mut w) = game();
    g.inv.items[0] = st("stone");
    assert_eq!(run(&mut g, &mut w, "/setwarp home"), ["ftbessentials.warp.set"]);
    assert_eq!(run(&mut g, &mut w, "/kit create_from_player_inv start"), ["ftbessentials.kit.created(start)"]);
    let mut g = reopen(&g);
    assert_eq!(run(&mut g, &mut w, "/listwarps"), ["ftbessentials.home.show_home(home, 0m)"], "传送点还在");
    assert_eq!(run(&mut g, &mut w, "/kit list"), ["ftbessentials.kit.count(1)", "• start"], "工具包还在");
    let server = g.lv.shared.attachments.save().unwrap_or_default();
    let level = g.lv.attachments.save().unwrap_or_default();
    for (id, name) in [("ftbessentials:warps", "home"), ("ftbessentials:kits", "start")] {
        assert!(server.get(id).is_some_and(|all| all.get(name).is_some()), "{name} 应记在服务器的 {id} 里，服务器上：{server:?}，世界上：{level:?}");
        assert!(!level.contains_key(id), "世界上不应有 {id}：{level:?}");
    }
}

// ---------------- 返回上一处 ----------------

/// 历史是空的那一行。
fn history_empty() -> Vec<(String, u32)> {
    vec![("ftbessentials.teleport.history_empty".to_string(), RED)]
}

// ftb-essentials / 返回上一处 / 传送之后
#[test]
fn 传送之后返回() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/sethome");
    go(&mut g, DVec3::new(20.5, 64.0, 3.5));
    run(&mut g, &mut w, "/home");
    assert_eq!(cell(&g), IVec3::new(0, 64, 0), "前提：到了乙地");
    run(&mut g, &mut w, "/back");
    assert_eq!(cell(&g), IVec3::new(20, 64, 3));
    // 过冷却：存档再打开；历史随存档，去掉的那一步也就不在了
    let mut g = reopen(&g);
    assert_eq!(g.command("/back", &mut w, &tr), history_empty());
    assert_eq!(cell(&g), IVec3::new(20, 64, 3));
}

// ftb-essentials / 返回上一处 / 死了之后
#[test]
fn 死了之后返回() {
    let (mut g, mut w) = game();
    go(&mut g, DVec3::new(200.5, 64.0, 200.5));
    tick(&mut g, &mut w);
    die_and_respawn(&mut g, &mut w);
    assert!(cell(&g).as_dvec3().distance(DVec3::new(200.0, 64.0, 200.0)) > 100.0, "前提：在出生点重生，实际 {}", g.player.pos);
    run(&mut g, &mut w, "/back");
    assert_eq!(cell(&g), IVec3::new(200, 64, 200));
}

// ftb-essentials / 返回上一处 / 落点被堵住
#[test]
fn 落点被堵住() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/sethome");
    go(&mut g, DVec3::new(20.5, 64.0, 3.5));
    run(&mut g, &mut w, "/home");
    let old = IVec3::new(20, 64, 3);
    w.apply(&[(old.to_array(), STONE), ((old + IVec3::Y).to_array(), STONE)]);
    run(&mut g, &mut w, "/back");
    let at = cell(&g);
    for p in [at, at + IVec3::Y] {
        assert_eq!(w.block(p.x, p.y, p.z), AIR, "{p} 应是空的，玩家在 {}", g.player.pos);
    }
    assert!((at - old).abs().max_element() <= 3, "应就近落在 {old} 旁边，实际在 {at}");
}

// ftb-essentials / 返回上一处：脚下空着、头那一格堵着，也要换地方
#[test]
fn 落点的头被堵住() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/sethome");
    go(&mut g, DVec3::new(20.5, 64.0, 3.5));
    run(&mut g, &mut w, "/home");
    w.apply(&[([20, 65, 3], STONE)]);
    run(&mut g, &mut w, "/back");
    let at = cell(&g);
    assert_ne!(at, IVec3::new(20, 64, 3), "头那一格是石头，不该落在原处");
    for p in [at, at + IVec3::Y] {
        assert_eq!(w.block(p.x, p.y, p.z), AIR, "{p} 应是空的");
    }
}

// ftb-essentials / 返回上一处 / 超过十步
#[test]
fn 历史最多十步() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/sethome");
    for i in 1..=11 {
        go(&mut g, DVec3::new(i as f64 * 100.0 + 0.5, 64.0, 0.5));
        run(&mut g, &mut w, "/home");
        assert_eq!(cell(&g), IVec3::new(0, 64, 0), "前提：第 {i} 次回家成功");
        g = reopen(&g);
    }
    for i in (2..=11).rev() {
        run(&mut g, &mut w, "/back");
        assert_eq!(cell(&g), IVec3::new(i * 100, 64, 0));
        g = reopen(&g);
    }
    assert_eq!(g.command("/back", &mut w, &tr), history_empty(), "最早的一步应去掉了");
}

// ---------------- 随机传送和跳到看着的地方 ----------------

// ftb-essentials / 随机传送和跳到看着的地方 / 随机传送
#[test]
fn 随机传送() {
    let (mut g, mut w) = game();
    let lines = run(&mut g, &mut w, "/rtp");
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert_eq!(lines[0], "ftbessentials.rtp.looking");
    let at = cell(&g);
    assert!(lines[1].starts_with("ftbessentials.rtp.found(1, "), "到处是陆地，第 1 次就该找到：{}", lines[1]);
    assert!(lines[1].contains(&format!("x {}", at.x)) && lines[1].contains(&format!("z {}", at.z)), "应写着坐标 {at}：{}", lines[1]);
    // 距离按那一格的角算，取整最多差一格多
    let far = g.player.pos.with_y(0.0).length();
    assert!((498.0..=25002.0).contains(&far), "离原点 {far}");
    // 脚下是地面：落稳了正好站在地上，没有埋进去、也没有摔伤
    for _ in 0..20 {
        tick(&mut g, &mut w);
    }
    assert!(g.player.on_ground && (g.player.pos.y - 64.0).abs() < 1e-6, "应站在地面上，实际 {}", g.player.pos);
    assert_eq!(g.player.vitals.health, 20.0);
}

// ftb-essentials / 随机传送和跳到看着的地方 / 全是海
#[test]
fn 全是海() {
    let (mut g, mut w) = game();
    w.ocean = true;
    go(&mut g, DVec3::new(33.2, 64.0, -7.9));
    let before = cell(&g);
    let lines = g.command("/rtp", &mut w, &tr);
    assert_eq!(lines.first().map(|l| l.0.as_str()), Some("ftbessentials.rtp.looking"));
    assert_eq!(lines.last(), Some(&("ftbessentials.rtp.failed".to_string(), RED)));
    assert_eq!((cell(&g).x, cell(&g).z), (before.x, before.z), "水平位置还在原来那一格");
}

// ftb-essentials / 随机传送和跳到看着的地方 / 跳到墙上
#[test]
fn 跳到柱子顶上() {
    let (mut g, mut w) = game();
    // 往南 20 格一根三格高的柱子
    w.apply(&[64, 65, 66].map(|y| ([0, y, 20], STONE)));
    // 看着最下面那一格朝北的面的正中间
    let down = f64::from(sim::player::STAND_EYE) - 0.5;
    (g.player.y_rot, g.player.x_rot) = (0.0, (down / 19.5).atan().to_degrees() as f32);
    run(&mut g, &mut w, "/jump");
    assert_at(&g, DVec3::new(0.5, 67.0, 20.5));
    for _ in 0..5 {
        tick(&mut g, &mut w);
    }
    assert!(g.player.on_ground, "应站在柱子顶上");
    assert_at(&g, DVec3::new(0.5, 67.0, 20.5));
    assert_eq!(g.command("/back", &mut w, &tr), history_empty(), "历史里没有多出一步");
}

// ftb-essentials / 随机传送和跳到看着的地方 / 看着天
#[test]
fn 看着天跳() {
    let (mut g, mut w) = game();
    g.player.x_rot = -90.0;
    assert_eq!(g.command("/jump", &mut w, &tr), [("ftbessentials.kit.not_looking_at_block".to_string(), RED)]);
    assert_eq!(g.player.pos, FEET);
}

// ---------------- 改玩家状态的指令 ----------------

/// 3 点血、饿着、着火、中毒。
fn hurting() -> (Game, Flat) {
    let (mut g, w) = game();
    let p = &mut g.player;
    (p.vitals.health, p.vitals.food, p.vitals.saturation, p.vitals.fire) = (3.0, 2, 0.0, 100);
    p.affect(Effect::Poison, 200, 0);
    assert!(p.vitals.has(Effect::Poison), "前提：中毒了");
    (g, w)
}

// ftb-essentials / 改玩家状态的指令 / 治疗
#[test]
fn 治疗() {
    let (mut g, mut w) = hurting();
    run(&mut g, &mut w, "/heal");
    let v = &g.player.vitals;
    assert_eq!((v.health, v.food), (20.0, 20));
    assert!(v.saturation > 0.0, "饱和也加");
    assert!(v.fire <= 0, "不着火");
    assert!(v.effects.is_empty(), "没有效果：{:?}", v.effects);
}

// ftb-essentials / 改玩家状态的指令：feed 只加饱食和饱和，extinguish 只灭火
#[test]
fn 喂饱和灭火各管各的() {
    let (mut g, mut w) = hurting();
    run(&mut g, &mut w, "/feed");
    let v = &g.player.vitals;
    assert_eq!((v.health, v.food, v.fire), (3.0, 20, 100));
    assert!(v.saturation > 0.0 && v.has(Effect::Poison));

    let (mut g, mut w) = hurting();
    run(&mut g, &mut w, "/extinguish");
    let v = &g.player.vitals;
    assert_eq!((v.health, v.food, v.saturation), (3.0, 2, 0.0));
    assert!(v.fire <= 0 && v.has(Effect::Poison));
}

// ftb-essentials / 改玩家状态的指令 / 开了飞行再死一次
#[test]
fn 开了飞行再死一次() {
    let (mut g, mut w) = game();
    assert!(!g.player.may_fly(), "前提：生存模式不能飞");
    run(&mut g, &mut w, "/fly");
    assert_eq!(g.hands_on.note, Some(Text::key("ftbessentials.flight.enabled")), "快捷栏上方的提示");
    assert!(g.player.may_fly());
    die_and_respawn(&mut g, &mut w);
    assert!(g.player.may_fly(), "重生以后仍然能飞");
    // 重新打开后也还在
    let mut g = reopen(&g);
    tick(&mut g, &mut w);
    assert!(g.player.may_fly(), "重新打开以后仍然能飞");
    // 飞着的时候关掉：马上不能飞
    g.player.flying = true;
    run(&mut g, &mut w, "/fly");
    assert_eq!(g.hands_on.note, Some(Text::key("ftbessentials.flight.disabled")));
    assert!(!g.player.may_fly() && !g.player.flying);
    tick(&mut g, &mut w);
    assert!(!g.player.may_fly(), "过一刻也不会又能飞");
}

// ftb-essentials / 改玩家状态的指令：god 是开关，重生和重新打开后还在
#[test]
fn 无敌重生后还在() {
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/god");
    assert_eq!(g.hands_on.note, Some(Text::key("ftbessentials.god_mode.enabled")));
    assert!(!g.player.hurt(Cause::Magic, 5.0), "开着时不受伤");
    die_and_respawn(&mut g, &mut w);
    assert!(!g.player.hurt(Cause::Magic, 5.0), "重生以后仍不受伤");
    let mut g = reopen(&g);
    tick(&mut g, &mut w);
    assert!(!g.player.hurt(Cause::Magic, 5.0), "重新打开以后仍不受伤");
    run(&mut g, &mut w, "/god");
    assert_eq!(g.hands_on.note, Some(Text::key("ftbessentials.god_mode.disabled")));
    tick(&mut g, &mut w);
    assert!(g.player.hurt(Cause::Magic, 5.0), "关掉以后会受伤");
}

/// 一直往前走，走稳以后一刻走多远。
fn pace(g: &mut Game, w: &mut Flat) -> f64 {
    let keys = Keys { forward: true, ..Default::default() };
    g.act(Action::PlayerInput { keys, aim: None, shift: false, look: None }, w);
    for _ in 0..40 {
        tick(g, w);
    }
    let from = g.player.pos;
    tick(g, w);
    g.player.pos.distance(from)
}

/// `/speed` 显示的那一行。
fn speed_line(percent: i32) -> String {
    format!("ftbessentials.speed_boost(Player, attribute.name.movement_speed, {percent})")
}

// ftb-essentials / 改玩家状态的指令 / 加速
#[test]
fn 加速() {
    let (mut g, mut w) = game();
    let plain = pace(&mut g, &mut w);
    assert!(plain > 0.1, "前提：在走，一刻 {plain} 格");
    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/speed 100");
    assert_eq!(run(&mut g, &mut w, "/speed"), [speed_line(100)]);
    let k = pace(&mut g, &mut w) / plain;
    assert!((k - 2.0).abs() < 0.01, "应是原来的两倍快，实际 {k} 倍");
}

// ftb-essentials / 改玩家状态的指令：速度 0 是去掉，随存档，死后没有
#[test]
fn 速度去掉_存档_死亡() {
    let none = ["ftbessentials.speed_boost.none(Player)"];
    let (mut g, mut w) = game();
    let plain = pace(&mut g, &mut w);

    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/speed 100");
    let mut g = reopen(&g);
    assert_eq!(run(&mut g, &mut w, "/speed"), [speed_line(100)], "随存档");
    let k = pace(&mut g, &mut w) / plain;
    assert!((k - 2.0).abs() < 0.01, "重新打开以后仍是两倍快，实际 {k} 倍");
    assert_eq!(run(&mut g, &mut w, "/speed 0"), none);
    let k = pace(&mut g, &mut w) / plain;
    assert!((k - 1.0).abs() < 0.01, "去掉以后和原来一样快，实际 {k} 倍");

    let (mut g, mut w) = game();
    run(&mut g, &mut w, "/speed 100");
    die_and_respawn(&mut g, &mut w);
    assert_eq!(run(&mut g, &mut w, "/speed"), none, "死后没有");
    let k = pace(&mut g, &mut w) / plain;
    assert!((k - 1.0).abs() < 0.01, "死后和原来一样快，实际 {k} 倍");
}

// 补充：jar 的 `SpeedCommand.showSpeed` 把 0.29f 变成 double 再乘 100、去掉小数，29 显示成 28
#[test]
fn 二十九显示二十八() {
    let (mut g, mut w) = game();
    assert_eq!(run(&mut g, &mut w, "/speed 29"), [speed_line(28)]);
    assert_eq!(run(&mut g, &mut w, "/speed"), [speed_line(28)]);
}

// ftb-essentials / 改玩家状态的指令 / 超出范围
#[test]
fn 速度超出范围() {
    let (mut g, mut w) = game();
    for (line, key) in [("/speed 2001", "argument.integer.big(2000, 2001)"), ("/speed -101", "argument.integer.low(-100, -101)")] {
        let lines = g.command(line, &mut w, &tr);
        assert_eq!(lines.first(), Some(&(key.to_string(), RED)), "{line}：{lines:?}");
    }
    assert_eq!(run(&mut g, &mut w, "/speed"), ["ftbessentials.speed_boost.none(Player)"], "速度不变");
    // 两头的值都收
    for n in [2000, -100] {
        assert_eq!(run(&mut g, &mut w, &format!("/speed {n}")), [speed_line(n)]);
    }
}

// ---------------- 随身界面和帽子 ----------------

/// 发 `line` 应打开 `menu`，并且通知了界面。
fn opens(g: &mut Game, w: &mut Flat, line: &str, menu: Menu) {
    g.out.clear();
    run(g, w, line);
    assert_eq!(g.menu.menu, Some(menu), "{line}");
    assert!(g.out.iter().any(|o| matches!(o, Out::Open { menu: m, .. } if *m == menu)), "{line} 应通知界面打开：{:?}", g.out);
}

// ftb-essentials / 随身界面和帽子 / 随身工作台（铁砧、切石机、末影箱同样）
#[test]
fn 随身界面走开也不关() {
    for (line, menu) in [("/open crafting", Menu::Craft(HERE)), ("/open anvil", Menu::Anvil(HERE)), ("/open stonecutter", Menu::Cutter(HERE)), ("/enderchest", Menu::Ender(HERE))] {
        let (mut g, mut w) = game();
        opens(&mut g, &mut w, line, menu);
        go(&mut g, FEET + DVec3::X * 20.0);
        for _ in 0..5 {
            tick(&mut g, &mut w);
        }
        assert_eq!(g.menu.menu, Some(menu), "{line}：走开 20 格还开着");
        assert!(!g.out.iter().any(|o| matches!(o, Out::Close)), "{line}：不应通知界面关掉");
    }
}

/// 左键点开着的容器里的一格。
fn click(g: &mut Game, w: &mut Flat, r: SlotRef) {
    let slot_num = g.menu.slots.iter().position(|&s| s == r).unwrap_or_else(|| panic!("容器里应有 {r:?}")) as i16;
    let container_id = g.menu.id;
    g.act(Action::ContainerClick { container_id, slot_num, button_num: 0, input: ContainerInput::Pickup }, w);
}

// ftb-essentials / 随身界面和帽子 / 垃圾桶
#[test]
fn 垃圾桶() {
    let (mut g, mut w) = game();
    g.inv.items[0] = st("stone");
    opens(&mut g, &mut w, "/trashcan", Menu::Chest(HERE, None));
    assert_eq!(g.menu.slots.iter().filter(|s| matches!(s, SlotRef::Box(_))).count(), 36, "四行");
    assert_eq!(g.menu.label, Some(Text::translatable("sidebar_button.ftbessentials.trash_can", &[])), "标题写垃圾桶，不写箱子");
    click(&mut g, &mut w, SlotRef::Inv(0));
    click(&mut g, &mut w, SlotRef::Box(0));
    assert_eq!((g.menu.bag[0].clone(), g.inv.carried.clone()), (st("stone"), None), "前提：石头放进去了");
    let container_id = g.menu.id;
    g.act(Action::ContainerClose { container_id }, &mut w);
    assert_eq!(g.menu.menu, None, "前提：关上了");
    tick(&mut g, &mut w);
    opens(&mut g, &mut w, "/trashcan", Menu::Chest(HERE, None));
    assert!(g.menu.bag.iter().all(|s| s.is_none()), "垃圾桶是空的");
    assert!(g.inv.items.iter().all(|s| s.is_none()) && g.inv.carried.is_none(), "物品栏里也没有");
    assert!(g.drops.list.is_empty(), "也没有掉在地上");
}

// ftb-essentials / 随身界面和帽子 / 戴帽子
#[test]
fn 戴帽子() {
    let (mut g, mut w) = game();
    g.inv.selected = 3;
    g.inv.items[3] = st("stone");
    // Inventory::armor 是脚、腿、胸、头
    g.inv.armor[3] = st("dirt");
    run(&mut g, &mut w, "/hat");
    assert_eq!((g.inv.armor[3].clone(), g.inv.items[3].clone()), (st("stone"), st("dirt")));
}
