//! 场景测试：能力 `commands-world-rules` 里要客户端才测得到的部分（openspec 变更 commands-rules，
//! `specs/commands-world-rules/spec.md`）：规则、难度、默认游戏模式、世界出生点的朝向、强制的重生点随存档保存；
//! `setworldspawn`、`spawnpoint` 以后死了在哪重生；`keep_inventory`；`seed` 在真世界里。
//! 命令本身的语法、反馈、报错在 `crates/sim/tests/`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定（照 `scenario_allow_commands.rs`、`scenario_vanilla_commands.rs`）：
//! - 命令走真的命令宿主 `vanilla_commands::execute`，权限用这局游戏自己的（`Game::command_level`）；翻译是假的（[`tr`]）；
//! - 存档在系统临时目录的 `rmc-test-` 目录里真的建世界、关掉、重新打开，走 `session::open`、`session::close`，
//!   由 [`Rig`] 丢掉时（断言失败也算）删掉。世界是超平坦；
//! - 死亡和重生走 `Controller::respawn`、`Game::ready`（游戏每帧等重生点加载好的那个入口）；要看掉落物的走
//!   `Controller::frame`，不开声卡；
//! - 死亡界面、聊天栏里的死亡消息在 `App` 里（`main.rs` 的 `check_death`），
//!   测试里建不出 `App`，这里只测到 `Controller` / `Game` 这一层。

use crate::camera::Controller;
use crate::commands::{Reply, say};
use crate::gui::chat::{RED, WHITE};
use crate::gui::menu::NewWorld;
use crate::interact::EditWorld;
use crate::options::Options;
use crate::save::{self, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use crate::testkit::Flat;
use crate::things::{compass, compass_frame};
use glam::{DVec3, IVec3};
use serde_json::Value;
use sim::Blocks;
use sim::gamerules::{Difficulty, Rule};
use sim::hooks::command::Feedback;
use sim::hooks::{Env, build};
use sim::item::{Slot, Stack};
use sim::level::Event;
use sim::player::GameMode;
use sim::vitals::Cause;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 世界的目录名。
const WORLD: &str = "rmc-test-world";
/// 超出 32 位的种子。
const BIG_SEED: i64 = -4172144997902289642;

// ---------------- 命令的辅助 ----------------

/// 假翻译：没有参数时 `<键>`，有参数时 `<键:参数,参数>`。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("<{key}>") } else { format!("<{key}:{}>", args.join(",")) }
}

/// 一条命令执行的结果。
#[derive(Debug)]
struct Ran {
    /// 成功的反馈。
    good: Vec<String>,
    /// 失败的反馈和报的错。
    bad: Vec<String>,
    /// 每个执行者：成没成、返回的数。
    results: Vec<(bool, i32)>,
}

/// 玩家执行一行（不带 `/`），权限是这局游戏给玩家的。
fn run(c: &mut Controller, w: &mut impl EditWorld, line: &str) -> Ran {
    let level = c.game.command_level();
    let out = crate::vanilla_commands::execute(line, level, c, w);
    let mut ran = Ran { good: Vec::new(), bad: Vec::new(), results: out.results };
    for f in &out.feedback {
        match f {
            Feedback::Success(t) => ran.good.push(t.render(&tr)),
            Feedback::Failure(t) => ran.bad.push(t.render(&tr)),
        }
    }
    if let Some(e) = &out.error {
        ran.bad.push(e.message.render(&tr));
    }
    ran
}

/// 执行一行，应当成功：返回第一行反馈和返回值。
fn ok(c: &mut Controller, w: &mut impl EditWorld, line: &str) -> (String, i32) {
    let r = run(c, w, line);
    assert!(r.bad.is_empty(), "`{line}` 不应报错：{r:?}");
    assert_eq!(r.results.len(), 1, "`{line}` 应正好一个执行者：{r:?}");
    assert!(r.results[0].0, "`{line}` 应成功：{r:?}");
    (r.good.first().cloned().unwrap_or_else(|| panic!("`{line}` 应有成功的反馈：{r:?}")), r.results[0].1)
}

/// 执行一行，应当报错：报的错里有 `key`，没有成功的反馈。
fn fails(c: &mut Controller, w: &mut impl EditWorld, line: &str, key: &str) {
    let r = run(c, w, line);
    assert!(r.bad.iter().any(|l| l.contains(key)), "`{line}` 应报错 {key}：{r:?}");
    assert!(r.good.is_empty(), "`{line}` 报了错就不应有成功的反馈：{r:?}");
}

// ---------------- 测试世界里的辅助（不存档） ----------------

/// 没有模组的玩家控制器：生存模式，允许作弊，站在 `pos`（已经落地，不再找落脚的地方）。
fn controller(pos: DVec3) -> Controller {
    let hooks = build(&[], &Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
    let mut c = Controller::new(pos, GameMode::Survival);
    c.game.allow_commands = true;
    c.game.lv.set_hooks(Arc::new(hooks));
    c.game.place(pos, 0.0, 0.0);
    c
}

/// 玩家死掉（掉出世界），点重生，等重生点加载好。测试世界的列都加载着，一次就应好。
fn die_and_respawn(c: &mut Controller, w: &Flat) {
    c.game.player.hurt(Cause::Void, 9999.0);
    assert!(!c.game.player.alive(), "前提：玩家已死");
    c.respawn();
    assert!(c.game.ready(w), "测试世界的列都加载着，重生点应一次就找好");
    assert!(c.game.player.alive(), "重生后玩家应活着");
    assert!(c.game.spawned, "重生后应已落脚");
}

/// 权威一侧有没有在聊天栏里说这句话。快捷栏上方不该有。
fn told(c: &Controller, key: &str) -> bool {
    assert!(!c.game.out.iter().any(|o| matches!(o, ::game::Out::Say(k, _) if *k == key)), "{key} 应在聊天栏里，不在快捷栏上方");
    c.game.cmd.chat.contains(&sim::text::Text::key(key.to_string()))
}

/// 离 (x, z) 这一格的中心水平各差多少。
fn off(pos: DVec3, x: i32, z: i32) -> (f64, f64) {
    ((pos.x - x as f64 - 0.5).abs(), (pos.z - z as f64 - 0.5).abs())
}

fn stack(name: &str, count: u8) -> Stack {
    Stack::named(name, count).unwrap_or_else(|| panic!("应有物品 {name}"))
}

// ---------------- 存档的辅助 ----------------

/// 一个临时存档根目录和打开着的世界（可能没打开），没有模组。
/// 丢掉时先等存档线程写完（释放世界目录的锁），再删掉整个根目录；断言失败时也删。
struct Rig {
    o: Option<Opened>,
    hooks: Arc<sim::hooks::Hooks>,
    pools: Arc<jobs::Pools>,
    options: Options,
    root: PathBuf,
}

impl Rig {
    fn new(tag: &str) -> Self {
        let topo = jobs::Topology { performance: vec![0, 1, 2], efficiency: Vec::new(), detected: false };
        Self {
            o: None,
            hooks: Arc::new(build(&[], &Env::default()).expect("没有模组的事件总线应建得起来")),
            pools: Arc::new(jobs::build_pools(&topo)),
            options: Options::default(),
            root: temp_root(tag),
        }
    }

    fn open(&mut self, new: Option<&NewWorld>) {
        assert!(self.o.is_none(), "已经有打开的世界");
        if let Some(n) = new {
            session::check_new(n).unwrap_or_else(|e| panic!("新世界的地形应建得出来：{e}"));
        }
        let l = save::open(&self.root, WORLD).unwrap_or_else(|e| panic!("打不开存档：{e}"));
        assert_eq!(l.world.is_none(), new.is_some(), "前提：只有新世界还没有 world.json");
        // 这里的种子和测试里的都不一样：读档时用了它就能看出来
        let cfg = Config {
            root: &self.root,
            view: 2,
            lod_levels: 1,
            pools: self.pools.clone(),
            options: &self.options,
            seed: 999,
            preset: "minecraft:flat",
            settings: None,
            bench: false,
            eye: 0.0,
            start: None,
            time: None,
            hooks: self.hooks.clone(),
        };
        let o = session::open(&cfg, Some(l), new, WORLD).unwrap_or_else(|e| panic!("世界应能打开：{e}"));
        assert!(o.save.is_some(), "前提：这个世界应读写存档");
        self.o = Some(o);
    }

    /// 新建一个超平坦世界并打开。
    fn create_with(&mut self, seed: i64, creative: bool, allow_commands: bool) {
        self.open(Some(&NewWorld { name: WORLD.into(), seed, creative, allow_commands, difficulty: Default::default(), preset: "rmc:thick_flat".into(), settings: None }));
    }

    /// 新建一个超平坦世界并打开：生存模式，允许作弊。
    fn create(&mut self) {
        self.create_with(7, false, true);
        assert_eq!(self.game().player.mode, GameMode::Survival, "前提：玩家是生存模式");
    }

    /// 读档打开。
    fn reopen(&mut self) {
        self.open(None);
    }

    /// 保存并关闭，等写完。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
    }

    fn opened(&mut self) -> &mut Opened {
        self.o.as_mut().expect("世界没打开")
    }

    fn game(&mut self) -> &mut ::game::Game {
        &mut self.opened().camera.game
    }

    fn run(&mut self, line: &str) -> Ran {
        let o = self.opened();
        run(&mut o.camera, &mut crate::WorldEdit(&mut o.streamer, &o.lod), line)
    }

    fn ok(&mut self, line: &str) -> (String, i32) {
        let o = self.opened();
        ok(&mut o.camera, &mut crate::WorldEdit(&mut o.streamer, &o.lod), line)
    }

    /// 玩家死掉，点重生，照游戏每帧的做法等重生点、落脚处的列加载好。
    fn die_and_respawn(&mut self) {
        let o = self.opened();
        o.camera.game.player.hurt(Cause::Void, 9999.0);
        assert!(!o.camera.game.player.alive(), "前提：玩家已死");
        o.camera.respawn();
        let start = Instant::now();
        loop {
            o.streamer.update(o.camera.column(), (0.0, 0.0));
            if o.camera.game.ready(&crate::WorldEdit(&mut o.streamer, &o.lod)) {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "60 秒了重生点还没加载好，玩家在 {}", o.camera.game.player.pos);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(o.camera.game.player.alive(), "重生后玩家应活着");
        assert!(o.camera.game.spawned, "重生后应已落脚");
    }

    /// 这一格是什么方块（那一列要加载好了）。
    fn block(&mut self, p: IVec3) -> world::BlockId {
        let o = self.opened();
        o.streamer.block(p.x, p.y, p.z).unwrap_or_else(|| panic!("{p} 那一列应加载好了"))
    }

    /// 关掉的世界的 `world.json`。
    fn json(&self) -> Value {
        assert!(self.o.is_none(), "世界还开着");
        serde_json::from_slice(&fs::read(self.root.join(WORLD).join("world.json")).expect("应有 world.json")).expect("world.json 应是 JSON")
    }

    /// 改关掉的世界的 `world.json`，备份也不留。
    fn edit_json(&self, f: impl FnOnce(&mut Value)) {
        let mut v = self.json();
        f(&mut v);
        fs::write(self.root.join(WORLD).join("world.json"), v.to_string()).expect("写 world.json");
        let bak = self.root.join(WORLD).join("world.json.bak");
        if bak.exists() {
            fs::remove_file(&bak).expect("删 world.json.bak");
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        if let Some(mut o) = self.o.take()
            && let Some(mut s) = o.save.take()
        {
            s.finish();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// 每条规则现在的值都应是默认值，`except` 里的几条是给的值。
fn assert_rules(g: &::game::Game, except: &[(Rule, i32)], when: &str) {
    for r in Rule::all() {
        let want = except.iter().find(|e| e.0 == r).map_or(r.def().default, |e| e.1);
        assert_eq!(g.lv.game_rules.get(r), want, "{when}：规则 {} 的值", r.def().id);
    }
}

// ---------------- 游戏规则表：存档 ----------------

// commands-world-rules / 游戏规则表 / 新世界是默认值
#[test]
fn new_world_has_default_rules() {
    let mut g = Rig::new("rules-new");
    g.create();
    assert_eq!(g.ok("gamerule keep_inventory"), ("<commands.gamerule.query:keep_inventory,false>".to_string(), 0));
    assert_eq!(g.ok("gamerule random_tick_speed"), ("<commands.gamerule.query:random_tick_speed,3>".to_string(), 3));
    assert_eq!(g.ok("gamerule players_sleeping_percentage"), ("<commands.gamerule.query:players_sleeping_percentage,100>".to_string(), 100));
    assert_rules(g.game(), &[], "新世界");
    assert_eq!(g.game().lv.difficulty, Difficulty::Normal, "新世界的难度是普通");
}

// commands-world-rules / 游戏规则表 / 存档再读回
#[test]
fn rules_survive_reopen() {
    let mut g = Rig::new("rules-reopen");
    g.create();
    assert_eq!(g.ok("gamerule keep_inventory true"), ("<commands.gamerule.set:keep_inventory,true>".to_string(), 1));
    assert_eq!(g.ok("gamerule random_tick_speed 7"), ("<commands.gamerule.set:random_tick_speed,7>".to_string(), 7));
    g.close();
    g.reopen();
    assert_rules(g.game(), &[(Rule::KEEP_INVENTORY, 1), (Rule::RANDOM_TICK_SPEED, 7)], "再打开以后");
    assert_eq!(g.ok("gamerule keep_inventory").1, 1, "再打开以后查 keep_inventory");
    assert_eq!(g.ok("gamerule random_tick_speed").1, 7, "再打开以后查 random_tick_speed");
}

// world-border / 随存档 / 存档再打开；commands-world-rules / 强制加载的区块 / 随存档
#[test]
fn border_and_forceloads_survive_reopen() {
    let mut g = Rig::new("border-reopen");
    g.create();
    g.close();
    let v = crate::save::testkit::level_json(&g.root, WORLD);
    assert!(v.get("border").is_none() && v.get("forceloads").is_none(), "是默认的时不写进存档");
    g.reopen();
    assert_eq!(g.game().lv.border, sim::border::Border::default(), "没有这一项时是默认的边界");

    g.ok("worldborder center 100 -50");
    g.ok("worldborder set 200");
    g.ok("worldborder damage amount 1.5");
    g.ok("worldborder warning distance 9");
    g.ok("worldborder set 100 10s");
    g.ok("forceload add 0 0 20 0");
    g.ok("forceload add -1000 -1000");
    let border = &mut g.game().lv.border;
    (0..50).for_each(|_| border.tick());
    let want = border.clone();
    assert!(want.size() < 200.0 && want.size() > 100.0 && want.lerp_time() == 150, "前提：存的时候走到一半");
    let forced = g.game().lv.forceloads.clone();
    assert_eq!(forced.len(), 3, "前提：强制加载三个区块");
    g.close();
    g.reopen();

    let lv = &mut g.game().lv;
    assert_eq!(lv.forceloads, forced);
    assert!(forced.iter().all(|c| lv.forced_columns().contains(c)), "再打开以后照样加载着");
    let got = &mut lv.border;
    assert_eq!((got.center(), got.size(), got.lerp_time(), got.lerp_target()), (want.center(), want.size(), 150, 100.0));
    assert_eq!((got.damage_per_block, got.warning_blocks, got.status()), (1.5, 9, want.status()));
    (0..150).for_each(|_| got.tick());
    assert_eq!(got.size(), 100.0, "接着走完剩下的 150 刻");
}

// commands-world-rules / 游戏规则表 / 旧存档没有规则
//
// 连同这次变更加的另外两项（世界出生点的朝向、重生点是不是强制的）一起去掉：旧存档里都没有。
#[test]
fn old_save_without_rules_opens() {
    let mut g = Rig::new("rules-old");
    g.create();
    // 都改成不是默认的：没去干净就看得出来
    g.ok("gamerule keep_inventory true");
    g.ok("gamerule random_tick_speed 7");
    g.ok("difficulty hard");
    g.ok("setworldspawn 8 65 8 90 10");
    g.ok("spawnpoint @s 50 64 50 90 20");
    g.game().place(DVec3::new(3.5, 90.0, 4.5), 0.0, 0.0);
    g.close();
    g.edit_json(|v| {
        let v = v.as_object_mut().expect("world.json 应是对象");
        for key in ["game_rules", "world_spawn_angle"] {
            assert!(v.remove(key).is_some(), "前提：存好的 world.json 里有 {key}");
        }
    });
    crate::save::testkit::edit_host(&g.root, WORLD, |v| {
        let r = v["respawn"].as_object_mut().expect("前提：玩家文件里有重生点");
        assert!(r.remove("pitch").is_some(), "前提：存好的重生点是强制的");
    });

    g.reopen();
    let game = g.game();
    assert_eq!(game.player.pos, DVec3::new(3.5, 90.0, 4.5), "世界应正常打开，玩家在原来的位置");
    assert_rules(game, &[], "没有规则这一项的旧存档");
    assert_eq!(game.lv.difficulty, Difficulty::Normal, "旧存档的难度是普通");
    assert_eq!(game.world_spawn_angle, [0.0, 0.0], "旧存档的世界出生点朝向是 0、0");
    assert_eq!(game.spawn_forced, None, "旧存档的重生点不是强制的");
    // 打开以后规则照常能改
    assert_eq!(g.ok("gamerule keep_inventory true").1, 1);
}

// commands-world-rules / 游戏规则表 / 存档里的坏值
#[test]
fn bad_rule_values_fall_back_to_defaults() {
    let mut g = Rig::new("rules-bad");
    g.create();
    g.ok("gamerule keep_inventory true");
    g.ok("gamerule random_tick_speed 7");
    g.ok("gamerule respawn_radius 4");
    g.close();
    g.edit_json(|v| {
        let rules = v["game_rules"]["game_rules"].as_object_mut().expect("world.json 里应有规则的表");
        assert_eq!(rules.get("minecraft:keep_inventory"), Some(&Value::Bool(true)), "前提：存下的 keep_inventory 是 true");
        assert_eq!(rules.get("minecraft:random_tick_speed"), Some(&Value::from(7)), "前提：存下的 random_tick_speed 是 7");
        rules.insert("minecraft:rmc_test_no_such_rule".into(), true.into());
        rules.insert("minecraft:random_tick_speed".into(), (-5).into());
        rules.insert("minecraft:keep_inventory".into(), 3.into());
    });

    let log = world::log::Capture::start();
    g.reopen();
    let game = g.game();
    // 好的那条照常读回来，坏的两条是默认值
    assert_rules(game, &[(Rule::RESPAWN_RADIUS, 4)], "存档里有坏值");
    for name in ["rmc_test_no_such_rule", "random_tick_speed", "keep_inventory"] {
        assert!(log.has(name), "日志里应有一条说到 {name} 的警告：{:?}", log.lines());
    }
}

// ---------------- 难度：存档 ----------------

// commands-world-rules / 难度 / 难度存档
#[test]
fn difficulty_survives_reopen() {
    let mut g = Rig::new("rules-difficulty");
    g.create();
    assert_eq!(g.ok("difficulty"), ("<commands.difficulty.query:<options.difficulty.normal>>".to_string(), 2), "前提：新世界是普通");
    assert_eq!(g.ok("difficulty easy"), ("<commands.difficulty.success:<options.difficulty.easy>>".to_string(), 0));
    g.close();
    g.reopen();
    assert_eq!(g.game().lv.difficulty, Difficulty::Easy, "再打开以后的难度");
    assert_eq!(g.ok("difficulty").1, 1, "再打开以后查难度");
}

// ---------------- 默认游戏模式 ----------------

// commands-world-rules / 默认游戏模式（需求正文：新世界里等于建世界时选的模式，随存档保存）
#[test]
fn new_world_default_mode_is_the_chosen_mode() {
    for (creative, mode) in [(true, GameMode::Creative), (false, GameMode::Survival)] {
        let mut g = Rig::new("rules-mode-new");
        g.create_with(7, creative, true);
        assert_eq!(g.game().player.mode, mode, "前提：玩家的模式是建世界时选的");
        assert_eq!(g.game().lv.default_mode, mode, "新世界的默认模式应是建世界时选的 {mode:?}");
        g.close();
        g.reopen();
        assert_eq!(g.game().lv.default_mode, mode, "再打开以后默认模式还是 {mode:?}");
    }
}

// commands-world-rules / 默认游戏模式 / 改默认模式、默认模式存档
#[test]
fn default_mode_survives_reopen() {
    let mut g = Rig::new("rules-mode-reopen");
    g.create();
    assert_eq!(g.ok("defaultgamemode spectator"), ("<commands.defaultgamemode.success:<gameMode.spectator>>".to_string(), 0));
    assert_eq!(g.game().lv.default_mode, GameMode::Spectator, "世界的默认模式应改成旁观");
    assert_eq!(g.game().player.mode, GameMode::Survival, "已经在世界里的玩家模式不变");
    g.close();
    g.reopen();
    assert_eq!(g.game().lv.default_mode, GameMode::Spectator, "再打开以后默认模式是旁观");
    assert_eq!(g.game().player.mode, GameMode::Survival, "再打开以后玩家还是生存");
}

// ---------------- 世界出生点的命令 ----------------

// commands-world-rules / 世界出生点的命令 / 设在脚下
#[test]
fn setworldspawn_at_feet() {
    let (mut c, mut w) = (controller(DVec3::new(100.5, 70.0, -20.5)), Flat::default());
    assert_eq!(c.game.world_spawn, None, "前提：还没有世界出生点");
    let (line, n) = ok(&mut c, &mut w, "setworldspawn");
    assert_eq!(line, "<commands.setworldspawn.success:100,70,-21,0.0,0.0,minecraft:overworld>");
    assert_eq!(n, 1);
    assert_eq!(c.game.world_spawn, Some(IVec3::new(100, 70, -21)), "世界出生点应是玩家脚下那一格");
    assert_eq!(c.game.world_spawn_angle, [0.0, 0.0], "不写朝向是 0、0");
}

// commands-world-rules / 世界出生点的命令 / 带位置和朝向（含存档再读回）
//
// 读回以后再死一次：重生在新的世界出生点周围，朝向是存下来的（26.3 `TeleportTransition.createDefault` 用
// `RespawnData` 的偏航、俯仰）。
#[test]
fn world_spawn_and_angle_survive_reopen() {
    let mut g = Rig::new("rules-worldspawn");
    g.create();
    assert_eq!(g.game().world_spawn, None, "前提：超平坦的新世界没有世界出生点");
    let (line, n) = g.ok("setworldspawn 8 65 8 90 10");
    assert_eq!(line, "<commands.setworldspawn.success:8,65,8,90.0,10.0,minecraft:overworld>");
    assert_eq!(n, 1);
    assert_eq!(g.game().world_spawn, Some(IVec3::new(8, 65, 8)), "世界出生点");
    assert_eq!(g.game().world_spawn_angle, [90.0, 10.0], "世界出生点的朝向");
    g.close();
    let v = g.json();
    assert_eq!(v["world_spawn"], serde_json::json!([8, 65, 8]), "world.json 里的世界出生点");
    assert_eq!(v["world_spawn_angle"], serde_json::json!([90.0, 10.0]), "world.json 里的朝向");

    g.reopen();
    assert_eq!(g.game().world_spawn, Some(IVec3::new(8, 65, 8)), "再打开以后的世界出生点");
    assert_eq!(g.game().world_spawn_angle, [90.0, 10.0], "再打开以后的朝向");
    assert_eq!(g.game().spawn, None, "前提：玩家没有重生点");

    g.game().place(DVec3::new(300.5, 80.0, 300.5), 0.0, 0.0);
    g.die_and_respawn();
    let p = &g.game().player;
    let (dx, dz) = off(p.pos, 8, 8);
    assert!(dx <= 10.0 && dz <= 10.0, "应重生在世界出生点 (8, 8) 周围 10 格以内，却在 {}", p.pos);
    assert_eq!((p.y_rot, p.x_rot), (90.0, 10.0), "重生后的朝向应是世界出生点的");
}

// commands-world-rules / 世界出生点的命令 / 重生用新的世界出生点
// commands-world-rules / 关于伤害和玩家的规则起作用 / 出生点半径
#[test]
fn respawn_uses_new_world_spawn() {
    let (mut c, mut w) = (controller(DVec3::new(0.5, 64.0, 0.5)), Flat::default());
    // 对照：没有世界出生点时回原点
    die_and_respawn(&mut c, &w);
    assert_eq!(off(c.game.player.pos, 0, 0), (0.0, 0.0), "对照：没有世界出生点时重生在原点那一列");

    ok(&mut c, &mut w, "setworldspawn 200 64 200");
    assert_eq!(c.game.lv.game_rules.get(Rule::RESPAWN_RADIUS), 10, "前提：respawn_radius 是默认的 10");
    assert_eq!(c.game.spawn, None, "前提：玩家没有重生点");
    for _ in 0..8 {
        die_and_respawn(&mut c, &w);
        let p = c.game.player.pos;
        let (dx, dz) = off(p, 200, 200);
        assert!(dx <= 10.0 && dz <= 10.0, "落脚处应离 (200, 200) 水平不超过 10 格，却在 {p}");
        assert_eq!(p.y, 64.0, "应站在地面上：{p}");
    }

    // 半径 0：就在世界出生点那一格
    ok(&mut c, &mut w, "gamerule respawn_radius 0");
    for _ in 0..4 {
        die_and_respawn(&mut c, &w);
        assert_eq!(c.game.player.pos, DVec3::new(200.5, 64.0, 200.5), "respawn_radius 是 0 时落脚处就在世界出生点那一格");
    }
}

// commands-world-rules / 世界出生点的命令（需求正文：之后指南针用新的世界出生点）
//
// 模组的 `/spawn` 去的也是它，在 `mods/ftbessentials/tests/`。
#[test]
fn compass_follows_world_spawn() {
    // 南是 +z：原点在玩家正北
    let at = DVec3::new(0.5, 70.0, 1000.5);
    let (mut c, mut w) = (controller(at), Flat::default());
    let frame = |to: DVec3, yaw: f32| compass_frame(compass(at, yaw, to));
    let origin = DVec3::new(0.5, 0.0, 0.5);
    for yaw in [0.0, 90.0, 180.0, 270.0] {
        assert_eq!(frame(c.game.home(), yaw), frame(origin, yaw), "前提，朝向 {yaw}：没有世界出生点时指南针指向原点");
    }

    ok(&mut c, &mut w, "setworldspawn 0 64 3000");
    assert_eq!(c.game.home(), DVec3::new(0.5, 64.0, 3000.5), "指南针要指的地方应是新的世界出生点");
    for yaw in [0.0, 90.0, 180.0, 270.0] {
        let now = frame(c.game.home(), yaw);
        assert_eq!(now, frame(at + DVec3::Z * 10.0, yaw), "朝向 {yaw}：指针应指向正南的世界出生点");
        assert_ne!(now, frame(origin, yaw), "朝向 {yaw}：指针不应再指向原点");
    }

    // 再改一次，跟着变
    ok(&mut c, &mut w, "setworldspawn 8 65 8");
    assert_eq!(c.game.home(), DVec3::new(8.5, 65.0, 8.5), "再改以后跟着变");
}

// commands-world-rules / 世界出生点的命令 / 位置超出范围
#[test]
fn setworldspawn_out_of_bounds_changes_nothing() {
    let (mut c, mut w) = (controller(DVec3::new(0.5, 64.0, 0.5)), Flat::default());
    ok(&mut c, &mut w, "setworldspawn 8 65 8 90 10");
    fails(&mut c, &mut w, "setworldspawn 30000000 64 0", "argument.pos.outofbounds");
    assert_eq!(c.game.world_spawn, Some(IVec3::new(8, 65, 8)), "世界出生点不变");
    assert_eq!(c.game.world_spawn_angle, [90.0, 10.0], "朝向不变");
}

// ---------------- 玩家重生点的命令 ----------------

// commands-world-rules / 玩家重生点的命令 / 设在空地上
#[test]
fn spawnpoint_on_open_ground() {
    let (mut c, mut w) = (controller(DVec3::new(0.5, 64.0, 0.5)), Flat::default());
    assert_eq!((w.block(50, 64, 50), w.block(50, 65, 50)), (world::AIR, world::AIR), "前提：(50, 64, 50) 和上面一格是空气");
    let (line, n) = ok(&mut c, &mut w, "spawnpoint @s 50 64 50 90 0");
    assert!(line.starts_with("<commands.spawnpoint.success.single:50,64,50,90.0,0.0,minecraft:overworld,"), "反馈：{line}");
    assert_eq!(n, 1);
    assert_eq!(c.game.spawn, Some((IVec3::new(50, 64, 50), 90.0)), "重生点和偏航");
    assert_eq!(c.game.spawn_forced, Some(0.0), "重生点是强制的，俯仰 0");

    // 死两次：强制的重生点用过以后还在
    for i in 0..2 {
        die_and_respawn(&mut c, &w);
        let p = &c.game.player;
        assert_eq!(p.pos, DVec3::new(50.5, 64.1, 50.5), "第 {i} 次：应重生在重生点那一格");
        assert_eq!((p.y_rot, p.x_rot), (90.0, 0.0), "第 {i} 次：重生后的朝向");
        assert!(!told(&c, "block.minecraft.spawn.not_valid"), "第 {i} 次：不应提示重生点没了");
        assert_eq!(c.game.spawn, Some((IVec3::new(50, 64, 50), 90.0)), "第 {i} 次：重生点还在");
    }
}

// commands-world-rules / 玩家重生点的命令 / 不写参数
#[test]
fn spawnpoint_without_arguments() {
    let (mut c, mut w) = (controller(DVec3::new(10.5, 64.0, 10.5)), Flat::default());
    assert_eq!((c.game.spawn, c.game.spawn_forced), (None, None), "前提：没有重生点");
    let (line, n) = ok(&mut c, &mut w, "spawnpoint");
    assert!(line.starts_with("<commands.spawnpoint.success.single:10,64,10,0.0,0.0,minecraft:overworld,"), "反馈：{line}");
    assert_eq!(n, 1);
    assert_eq!(c.game.spawn, Some((IVec3::new(10, 64, 10), 0.0)), "重生点应是玩家脚下那一格");
    assert_eq!(c.game.spawn_forced, Some(0.0), "重生点应是强制的");
}

// commands-world-rules / 玩家重生点的命令（需求正文：偏航折到 ±180、俯仰夹到 ±90）
#[test]
fn spawnpoint_wraps_yaw_and_clamps_pitch() {
    let (mut c, mut w) = (controller(DVec3::new(0.5, 64.0, 0.5)), Flat::default());
    ok(&mut c, &mut w, "spawnpoint @s 50 64 50 270 100");
    assert_eq!(c.game.spawn, Some((IVec3::new(50, 64, 50), -90.0)), "偏航 270 应折成 -90");
    assert_eq!(c.game.spawn_forced, Some(90.0), "俯仰 100 应夹成 90");
    die_and_respawn(&mut c, &w);
    let p = &c.game.player;
    assert_eq!((p.pos, p.y_rot, p.x_rot), (DVec3::new(50.5, 64.1, 50.5), -90.0, 90.0), "重生的位置和朝向");
}

// commands-world-rules / 玩家重生点的命令 / 那一格被堵住
//
// 堵脚下那一格、只堵上面一格各做一遍：两格都要能待人。
#[test]
fn blocked_spawnpoint_falls_back_to_world_spawn() {
    for (blocked, what) in [([50, 64, 50], "重生点那一格"), ([50, 65, 50], "重生点上面一格")] {
        let (mut c, mut w) = (controller(DVec3::new(0.5, 64.0, 0.5)), Flat::default());
        ok(&mut c, &mut w, "setworldspawn 200 64 200 45 5");
        ok(&mut c, &mut w, "spawnpoint @s 50 64 50 90 20");
        // 对照：没堵时重生在重生点
        die_and_respawn(&mut c, &w);
        assert_eq!(c.game.player.pos, DVec3::new(50.5, 64.1, 50.5), "对照：没堵时重生在重生点");
        assert!(!told(&c, "block.minecraft.spawn.not_valid"), "对照：没堵时不提示");

        ok(&mut c, &mut w, &format!("setblock {} {} {} stone", blocked[0], blocked[1], blocked[2]));
        assert_eq!(w.block(blocked[0], blocked[1], blocked[2]), world::STONE, "前提：{what}填上了石头");
        die_and_respawn(&mut c, &w);
        assert!(told(&c, "block.minecraft.spawn.not_valid"), "堵住{what}：应提示 block.minecraft.spawn.not_valid，交出的提示：{:?}", c.game.out);
        let p = &c.game.player;
        let (dx, dz) = off(p.pos, 200, 200);
        assert!(dx <= 10.0 && dz <= 10.0, "堵住{what}：应重生在世界出生点 (200, 200) 周围，却在 {}", p.pos);
        // 26.3 `TeleportTransition.missingRespawnBlock`：朝向用世界出生点的
        assert_eq!((p.y_rot, p.x_rot), (45.0, 5.0), "堵住{what}：朝向应是世界出生点的");
        assert_eq!((c.game.spawn, c.game.spawn_forced), (None, None), "堵住{what}：重生点应被清掉");

        // 重生点清掉了：把石头挖掉再死，也不回那里
        w.apply(&[(blocked, world::AIR)]);
        die_and_respawn(&mut c, &w);
        let (dx, dz) = off(c.game.player.pos, 200, 200);
        assert!(dx <= 10.0 && dz <= 10.0, "堵住{what}：重生点清掉以后应还在世界出生点周围重生，却在 {}", c.game.player.pos);
    }
}

// commands-world-rules / 玩家重生点的命令 / 强制的重生点存档
#[test]
fn forced_spawnpoint_survives_reopen() {
    let mut g = Rig::new("rules-spawnpoint");
    g.create();
    let (line, n) = g.ok("spawnpoint @s 50 64 50 90 20");
    assert!(line.starts_with("<commands.spawnpoint.success.single:50,64,50,90.0,20.0,minecraft:overworld,"), "反馈：{line}");
    assert_eq!(n, 1);
    g.game().place(DVec3::new(3.5, 90.0, 4.5), 0.0, 0.0);
    g.close();
    assert_eq!(crate::save::testkit::host_json(&g.root, WORLD)["respawn"]["pitch"], serde_json::json!(20.0), "房主的文件里应记着强制和俯仰");

    g.reopen();
    assert_eq!(g.game().spawn, Some((IVec3::new(50, 64, 50), 90.0)), "再打开以后的重生点和偏航");
    assert_eq!(g.game().spawn_forced, Some(20.0), "再打开以后重生点还是强制的，俯仰 20");
    g.die_and_respawn();
    let feet = IVec3::new(50, 64, 50);
    assert_eq!((g.block(feet), g.block(feet + IVec3::Y)), (world::AIR, world::AIR), "前提：超平坦世界里 (50, 64, 50) 和上面一格是空气");
    let p = &g.game().player;
    assert_eq!(p.pos, DVec3::new(50.5, 64.1, 50.5), "应重生在重生点那一格");
    assert_eq!((p.y_rot, p.x_rot), (90.0, 20.0), "重生后的偏航、俯仰");
    assert_eq!(g.game().spawn_forced, Some(20.0), "用过以后还是强制的");
}

// commands-world-rules / 玩家重生点的命令 / 位置超出范围
#[test]
fn spawnpoint_out_of_bounds_changes_nothing() {
    let (mut c, mut w) = (controller(DVec3::new(0.5, 64.0, 0.5)), Flat::default());
    ok(&mut c, &mut w, "spawnpoint @s 50 64 50 90 20");
    fails(&mut c, &mut w, "spawnpoint @s 0 64 30000000", "argument.pos.outofbounds");
    assert_eq!(c.game.spawn, Some((IVec3::new(50, 64, 50), 90.0)), "重生点不变");
    assert_eq!(c.game.spawn_forced, Some(20.0), "强制和俯仰不变");
}

// commands-world-rules / 玩家重生点的命令（需求正文：点床设的重生点照旧不是强制的）
#[test]
fn bed_spawn_is_not_forced() {
    let r = world::blocks::reg();
    let head = r.with(r.with(r.default_of("red_bed").expect("应有红床"), "facing", "north"), "part", "head");
    let foot = r.with(head, "part", "foot");
    let bed = IVec3::new(0, 64, 0);
    let (mut c, mut w) = (controller(DVec3::new(2.5, 64.0, 0.5)), Flat::default());
    w.apply(&[(bed.to_array(), head), ([0, 64, 1], foot)]);
    ok(&mut c, &mut w, "spawnpoint @s 50 64 50 90 20");
    assert_eq!(c.game.spawn_forced, Some(20.0), "前提：命令定的重生点是强制的");

    // 白天点床：只设重生点
    c.game.lv.day = 4000.0;
    c.lie_down(bed, &w);
    assert_eq!(c.game.spawn.map(|s| s.0), Some(bed), "前提：点床以后重生点是床头");
    assert_eq!(c.game.spawn_forced, None, "点床设的重生点不是强制的");

    // 不是强制的：床没了就提示、回出生点，不因为那一格是空的就站过去
    w.apply(&[(bed.to_array(), world::AIR), ([0, 64, 1], world::AIR)]);
    die_and_respawn(&mut c, &w);
    assert!(told(&c, "block.minecraft.spawn.not_valid"), "床没了应提示 block.minecraft.spawn.not_valid：{:?}", c.game.out);
    assert_eq!(c.game.spawn, None, "床没了重生点应被清掉");
}

// ---------------- keep_inventory ----------------

/// 死在这里：离原点（没有世界出生点时重生的地方）够远，重生以后捡不到掉在这里的东西。
const DEATH: DVec3 = DVec3::new(40.5, 64.0, 40.5);

/// 物品栏的每一格：主栏、盔甲、副手。
fn slots(c: &Controller) -> Vec<Slot> {
    let inv = &c.game.inv;
    inv.items.iter().chain(&inv.armor).chain([&inv.offhand]).copied().collect()
}

/// 站在 [`DEATH`]、物品栏里有三叠东西的生存玩家，世界已经走过一刻。
fn carrying() -> (Controller, Flat, crate::fx::Fx) {
    let (mut c, mut w) = (controller(DEATH), Flat::default());
    // 不开声卡
    let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
    c.game.inv.items[0] = Some(stack("stone", 5));
    c.game.inv.items[20] = Some(stack("dirt", 3));
    c.game.inv.offhand = Some(stack("stone", 1));
    tick(&mut c, &mut w, &mut fx);
    assert!(c.game.player.alive(), "前提：玩家活着");
    assert!(c.game.drops.list.is_empty(), "前提：地上没有掉落物");
    (c, w, fx)
}

/// 走一刻（游戏每帧的入口，0.05 秒正好一刻）。
fn tick(c: &mut Controller, w: &mut Flat, fx: &mut crate::fx::Fx) {
    let n = c.game.ticks;
    c.frame(0.05, w, fx);
    assert_eq!(c.game.ticks, n + 1, "前提：一帧正好走一刻");
}

/// 地上的掉落物：(名字, 个数)，排好序。
fn dropped(c: &Controller) -> Vec<(&'static str, u8)> {
    let mut v: Vec<_> = c.game.drops.list.iter().map(|d| (d.stack.name(), d.stack.count)).collect();
    v.sort();
    v
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 死亡不掉落
#[test]
fn keep_inventory_keeps_items() {
    let (mut c, mut w, mut fx) = carrying();
    assert_eq!(ok(&mut c, &mut w, "gamerule keep_inventory true").1, 1);
    let before = slots(&c);
    assert_eq!(before.iter().flatten().count(), 3, "前提：物品栏里有三叠东西");

    c.game.player.hurt(Cause::Void, 9999.0);
    assert!(!c.game.player.alive(), "前提：玩家已死");
    for _ in 0..5 {
        tick(&mut c, &mut w, &mut fx);
        assert!(!c.game.lv.events.iter().any(|e| matches!(e, Event::Scatter { .. })), "keep_inventory 开着时不应有东西掉出去");
        assert!(c.game.drops.list.is_empty(), "地上不应有他的掉落物：{:?}", dropped(&c));
    }
    assert_eq!(slots(&c), before, "死着的时候物品栏不变");

    c.respawn();
    assert_eq!(slots(&c), before, "重生后物品栏里的东西应和死前一样");
    assert!(c.game.ready(&w) && c.game.player.alive(), "前提：重生好了");
    assert_eq!(slots(&c), before, "落脚以后物品栏也不变");
    assert!(c.game.drops.list.is_empty(), "重生以后地上也没有掉落物");
}

// commands-world-rules / 关于伤害和玩家的规则起作用 / 默认死亡掉落
#[test]
fn default_death_drops_items() {
    let (mut c, mut w, mut fx) = carrying();
    assert_eq!(ok(&mut c, &mut w, "gamerule keep_inventory").1, 0, "前提：keep_inventory 是默认的 false");

    c.game.player.hurt(Cause::Void, 9999.0);
    assert!(!c.game.player.alive(), "前提：玩家已死");
    for _ in 0..5 {
        tick(&mut c, &mut w, &mut fx);
    }
    assert_eq!(dropped(&c), [("dirt", 3), ("stone", 1), ("stone", 5)], "三叠东西都应掉在地上");
    assert!(slots(&c).iter().all(Option::is_none), "死了以后物品栏应是空的");

    c.respawn();
    assert!(slots(&c).iter().all(Option::is_none), "重生后物品栏应是空的");
    assert!(c.game.ready(&w) && c.game.player.alive(), "前提：重生好了");
    assert!(slots(&c).iter().all(Option::is_none), "落脚以后物品栏还是空的");
    assert_eq!(dropped(&c), [("dirt", 3), ("stone", 1), ("stone", 5)], "掉的东西还在地上");
}

// ---------------- seed 命令 ----------------

// commands-world-rules / seed 命令 / 小种子
#[test]
fn seed_command_reports_saved_seed() {
    let mut g = Rig::new("rules-seed-small");
    g.create_with(12345, false, true);
    assert_eq!(g.ok("seed"), ("<commands.seed.success:12345>".to_string(), 12345));
    g.close();
    // 打开时给的种子是别的（999）：读回来的应是存档里的
    g.reopen();
    assert_eq!(g.ok("seed"), ("<commands.seed.success:12345>".to_string(), 12345), "再打开以后");
}

// commands-world-rules / seed 命令 / 大种子和负种子
#[test]
fn seed_command_reports_big_seed() {
    let mut g = Rig::new("rules-seed-big");
    g.create_with(BIG_SEED, false, true);
    let low = BIG_SEED as i32;
    assert_ne!(low as i64, BIG_SEED, "前提：这个种子超出 32 位");
    assert_eq!(g.ok("seed"), ("<commands.seed.success:-4172144997902289642>".to_string(), low));
    g.close();
    g.reopen();
    assert_eq!(g.ok("seed"), ("<commands.seed.success:-4172144997902289642>".to_string(), low), "再打开以后");
}

// commands-world-rules / seed 命令 / 0 级权限也能用
#[test]
fn seed_works_without_cheats() {
    let mut g = Rig::new("rules-seed-level");
    g.create_with(12345, false, false);
    assert!(!g.game().allow_commands, "前提：这个世界不允许作弊");
    let o = g.opened();
    let mut lines = |line: &str| match say(line, &mut o.camera, &mut crate::WorldEdit(&mut o.streamer, &o.lod), &tr) {
        Reply::Lines(l) => l,
        Reply::Builtin => panic!("`{line}` 不应当成写死的指令"),
    };
    assert_eq!(lines("/seed"), vec![("<commands.seed.success:12345>".to_string(), WHITE)], "不允许作弊时 seed 也应成功");
    // 对照：要 2 级的命令在这个世界里当作没有
    let denied = lines("/gamerule keep_inventory true");
    assert_eq!(denied.first(), Some(&("<command.unknown.command>".to_string(), RED)), "对照：gamerule 应当作没有");
    assert_eq!(g.run("gamerule keep_inventory").good, Vec::<String>::new(), "对照：0 级权限查不了规则");
    assert!(!g.game().lv.game_rules.on(Rule::KEEP_INVENTORY), "规则不变");
}
