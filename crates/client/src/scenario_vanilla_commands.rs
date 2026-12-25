//! 场景测试：原版命令接到客户端上（openspec 变更 vanilla-commands）：`specs/commands-core/spec.md` 的「聊天栏执行原版命令」
//! 「命令数据随存档保存」，`specs/commands-functions/spec.md` 的「载入和每刻」里要客户端的一个场景。
//! 命令本身的场景在 `crates/sim/tests/scenario_commands_*.rs`。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 聊天栏从 `commands::say` 开始测，它返回的 `Reply::Lines` 就是聊天栏多出来的几行；翻译是假的（[`tr`]），不依赖本机的语言文件；
//! - 存档在系统临时目录的 `rmc-test-` 目录里真的建世界、关掉、重新打开，走 `session::open`、`session::close`，测完删掉。世界是超平坦；
//! - 走刻用游戏每帧的入口 `Controller::frame`，不开声卡。

use crate::camera::Controller;
use crate::commands::{Reply, hints, say};
use crate::gui::chat::{Chat, WHITE};
use crate::testkit::{Flat, in_child};
use glam::DVec3;
use sim::Blocks;
use sim::commands::EntityId;
use sim::commands::entities::uuid_text;
use sim::hooks::command::{PermissionLevel, Text, literal};
use sim::hooks::{Env, ModDef, Registrar, build};
use sim::player::GameMode;
use std::cell::Cell;
use std::sync::Arc;
use winit::keyboard::KeyCode;

// ---------------- 辅助 ----------------

/// 假翻译：没有参数时 `<键>`，有参数时 `<键:参数,参数>`。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("<{key}>") } else { format!("<{key}:{}>", args.join(",")) }
}

/// 装着这些模组的玩家控制器，玩家站在 (0.5, 64, 0.5)。
fn controller(mods: &[&ModDef]) -> Controller {
    let hooks = build(mods, &Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    c.game.allow_commands = true;
    c.game.lv.set_hooks(Arc::new(hooks));
    c
}

/// 发一行，返回聊天栏多出来的几行（文字、颜色）。
fn lines(c: &mut Controller, w: &mut Flat, line: &str) -> Vec<(String, u32)> {
    match say(line, c, w, &tr) {
        Reply::Lines(l) => l,
        Reply::Builtin => panic!("`{line}` 应当直接给出聊天栏的行，却当成了写死的指令"),
    }
}

/// 打开聊天栏，已经打了 `text`，按一次 Tab，返回输入框里的字。
fn tab(c: &Controller, text: &str) -> String {
    let names = |before: &str| hints(before, c);
    let mut chat = Chat::default();
    chat.start(text, &names);
    chat.key(KeyCode::Tab, None, false, false, &mut || None, &names);
    chat.open.as_ref().expect("输入框应开着").edit.text()
}

// ---------------- 聊天栏执行原版命令 ----------------

// commands-core / 聊天栏执行原版命令 / 从聊天栏执行
#[test]
fn chat_runs_vanilla_command() {
    let (mut c, mut w) = (controller(&[]), Flat::default());
    assert_eq!(w.block(0, 70, 0), world::AIR, "前提：(0, 70, 0) 是空气");

    let out = lines(&mut c, &mut w, "/setblock 0 70 0 stone");
    assert_eq!(w.block(0, 70, 0), world::STONE, "(0, 70, 0) 应变成石头");
    // 同模组指令：成功的反馈是白字
    assert_eq!(out, vec![("<commands.setblock.success:0,70,0>".to_string(), WHITE)], "聊天栏应只多一行成功的文字");
}

thread_local! {
    /// 模组的 `/time` 调了几次。执行函数在测试自己的线程里同步调用，并行跑时互不干扰。
    static MOD_TIME: Cell<u32> = const { Cell::new(0) };
}

fn init_time(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("time").executes(|c| {
            MOD_TIME.set(MOD_TIME.get() + 1);
            c.send_success(Text::literal("mod time"));
            Ok(1)
        }));
    });
}

static TIME: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_time };

// commands-core / 聊天栏执行原版命令 / 模组指令优先
#[test]
fn mod_command_wins_over_vanilla() {
    let (mut c, mut w) = (controller(&[&TIME]), Flat::default());
    let vanilla = c.game.cmd.engine.parse("time query time", PermissionLevel::Owners);
    assert!(vanilla.is_ok(), "前提：原版也有 /time");
    MOD_TIME.set(0);

    let out = lines(&mut c, &mut w, "/time");
    assert_eq!(MOD_TIME.get(), 1, "应调模组的执行函数，正好 1 次");
    assert_eq!(out, vec![("mod time".to_string(), WHITE)], "聊天栏里应只有模组的反馈");
}

// commands-core / 聊天栏执行原版命令 / 补全含有原版命令
#[test]
fn completion_includes_vanilla_commands() {
    let c = controller(&[]);
    let has = |list: &[String], want: &str| assert!(list.iter().any(|s| s == want), "候选里应有 {want}：{list:?}");
    has(&hints("", &c), "setblock");
    let after = hints("scoreboard", &c);
    has(&after, "objectives");
    has(&after, "players");

    // 在真的输入框里按 Tab 也补得出来
    assert_eq!(tab(&c, "/setbl"), "/setblock");
    assert_eq!(tab(&c, "/scoreboard obj"), "/scoreboard objectives");
    assert_eq!(tab(&c, "/scoreboard pl"), "/scoreboard players");
}

// ---------------- 存档 ----------------

mod saved {
    use super::*;
    use crate::gui::menu::NewWorld;
    use crate::options::Options;
    use crate::save::{self, testkit::temp_root};
    use crate::session::{self, Config, Info, Opened};
    use sim::mob::Kind;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// 存档根目录下的世界目录名。
    const NAME: &str = "rmc-test-world";

    /// 临时目录里的一个超平坦世界，没有模组。
    struct Game {
        o: Option<Opened>,
        hooks: Arc<sim::hooks::Hooks>,
        pools: Arc<jobs::Pools>,
        options: Options,
        root: PathBuf,
    }

    impl Game {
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

        fn dir(&self) -> PathBuf {
            self.root.join(NAME)
        }

        /// 往世界的 `datapacks/rmc-test-pack/` 里写一个文件；打开世界之前写。
        fn write_pack(&self, path: &str, content: &str) {
            let p = self.dir().join("datapacks").join("rmc-test-pack").join(path);
            std::fs::create_dir_all(p.parent().expect("应有上级目录")).expect("建数据包目录");
            std::fs::write(p, content).expect("写数据包文件");
        }

        fn open(&mut self, new: Option<&NewWorld>) {
            assert!(self.o.is_none(), "已经有打开的世界");
            let l = save::open(&self.root, NAME).unwrap_or_else(|e| panic!("打不开存档：{e}"));
            assert_eq!(l.world.is_none(), new.is_some(), "前提：新世界还没有 world.json，读档时已经有了");
            let root: &Path = &self.root;
            let cfg = Config { root, view: 2, lod_levels: 1, pools: self.pools.clone(), options: &self.options, seed: 7, preset: "minecraft:flat", settings: None, bench: false, eye: 0.0, start: None, time: None, hooks: self.hooks.clone() };
            self.o = Some(session::open(&cfg, Some(l), new, NAME).expect("打开世界"));
        }

        /// 新建一个世界并打开（超平坦、生存模式、允许作弊）。
        fn create(&mut self) {
            self.open(Some(&NewWorld { name: NAME.into(), seed: 7, creative: false, allow_commands: true, preset: "minecraft:flat".into(), settings: None }));
        }

        /// 读档打开之前保存过的世界。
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

        fn camera(&mut self) -> &mut Controller {
            &mut self.opened().camera
        }

        /// 玩家执行一行，不许报错。
        fn ok(&mut self, line: &str) {
            let o = self.opened();
            let out = crate::vanilla_commands::execute(line, PermissionLevel::Owners, &mut o.camera, &mut crate::WorldEdit(&mut o.streamer, &o.lod));
            assert!(out.error.is_none(), "`{line}` 报错：{:?}", out.error);
        }

        fn score(&mut self, holder: &str, objective: &str) -> Option<i32> {
            self.camera().game.cmd.engine.scoreboard.get(holder, objective)
        }

        /// 活着的猪：编号和 x 坐标，按存档的次序。
        fn pigs(&mut self) -> Vec<(u32, f64)> {
            self.camera().game.mobs.list.iter().filter(|m| m.alive() && m.kind == pig()).map(|m| (m.id, m.pos.x)).collect()
        }

        /// 这只生物在记分板里的名字（它的 UUID）；命令没碰过的还没有 UUID，也就没有分数。
        fn mob_name(&mut self, id: u32) -> Option<String> {
            self.camera().game.cmd.engine.uuid_of(EntityId::Mob(id)).map(uuid_text)
        }

        /// 排着的函数：(名字, 还剩几刻)。
        fn scheduled(&mut self) -> Vec<(String, i64)> {
            let c = self.camera();
            let now = c.game.lv.time as i64;
            c.game.cmd.engine.scheduled().into_iter().map(|(id, at)| (id, at as i64 - now)).collect()
        }
    }

    impl Drop for Game {
        fn drop(&mut self) {
            if let Some(mut o) = self.o.take()
                && let Some(mut s) = o.save.take()
            {
                s.finish();
            }
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn pig() -> Kind {
        Kind::named("pig").expect("应有猪")
    }

    const MCMETA: &str = r#"{"pack":{"description":"","min_format":107,"max_format":107}}"#;

    // commands-core / 命令数据随存档保存 / 存了再读
    #[test]
    fn command_data_survives_reopen() {
        let mut g = Game::new("commands-reopen");
        g.write_pack("pack.mcmeta", MCMETA);
        g.write_pack("data/t/function/f.mcfunction", "scoreboard players add n t 1");
        g.create();
        assert_eq!(g.camera().game.cmd.engine.functions(), ["t:f"], "前提：数据包的函数载入了");

        // 最前面放一头死了的牛：它不进存档，两头猪读档后的编号就和原来不一样
        let cow = Kind::named("cow").expect("应有牛");
        let mobs = &mut g.camera().game.mobs;
        mobs.spawn(cow, DVec3::new(20.5, 64.0, 0.5), false, false);
        mobs.list[0].death = 1;
        mobs.spawn(pig(), DVec3::new(2.5, 64.0, 0.5), false, false);
        mobs.spawn(pig(), DVec3::new(9.5, 64.0, 0.5), false, false);
        let before = g.pigs();
        assert_eq!(before.iter().map(|p| p.1).collect::<Vec<_>>(), [2.5, 9.5], "前提：两头猪");
        // 世界时间不是 0：排期还剩几刻要算对
        g.camera().game.lv.time = 500;

        g.ok("scoreboard objectives add t dummy");
        // 玩家在 x = 0.5，远的是第二头
        g.ok("tag @e[type=pig,sort=furthest,limit=1] add a");
        g.ok("scoreboard players set @e[type=pig,tag=a] t 5");
        g.ok("data merge storage x:y {v:1b}");
        g.ok("schedule function t:f 100t");
        let second = g.mob_name(before[1].0).expect("命令碰过的猪应有 UUID");
        assert_eq!(g.score(&second, "t"), Some(5), "前提：第二头猪 5 分");
        assert_eq!(g.scheduled(), [("t:f".to_string(), 100)], "前提：函数排着");

        g.close();
        g.reopen();

        let after = g.pigs();
        assert_eq!(after.iter().map(|p| p.1).collect::<Vec<_>>(), [2.5, 9.5], "两头猪都应读回来，次序不变");
        assert_ne!(after[1].0, before[1].0, "前提：第二头猪的编号变了，否则测不出分数和标签跟着猪走");
        assert_eq!(g.mob_name(after[1].0), Some(second.clone()), "第二头猪的 UUID 应不变");
        assert_eq!(g.score(&second, "t"), Some(5), "第二头猪的分数应还在");
        assert_eq!(g.camera().game.cmd.engine.scoreboard.holders().cloned().collect::<Vec<_>>(), [second.clone()], "第一头猪没有分数");
        // 选有标签的记上分，看记到了谁头上
        g.ok("scoreboard objectives add tagged dummy");
        g.ok("scoreboard players set @e[tag=a] tagged 1");
        assert_eq!(g.score(&second, "tagged"), Some(1), "第二头猪的标签应还在");
        assert_eq!(g.camera().game.cmd.engine.scoreboard.holders().cloned().collect::<Vec<_>>(), [second], "第一头猪、玩家没有标签");
        assert_eq!(g.camera().game.cmd.engine.storage("x:y").map(|t| t.to_string()).as_deref(), Some("{v:1b}"), "存储应不变");
        assert_eq!(g.scheduled(), [("t:f".to_string(), 100)], "函数应还排着，还剩 100 刻");
    }

    // commands-core / 命令数据随存档保存 / 旧存档
    #[test]
    fn old_save_without_command_data_opens() {
        let mut g = Game::new("commands-old");
        g.create();
        g.camera().game.place(DVec3::new(3.5, 90.0, 4.5), 0.0, 0.0);
        g.ok("scoreboard objectives add t dummy");
        g.ok("scoreboard players set a t 5");
        g.ok("data merge storage x:y {v:1b}");
        g.close();

        // 变成旧存档：去掉命令数据，备份也不留
        let file = g.dir().join("world.json");
        let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).expect("应有 world.json")).expect("world.json 应是 JSON");
        let gone = v.as_object_mut().expect("world.json 应是对象").remove("commands");
        assert!(gone.is_some(), "前提：存好的 world.json 里有 commands");
        std::fs::write(&file, v.to_string()).expect("写 world.json");
        let bak = g.dir().join("world.json.bak");
        if bak.exists() {
            std::fs::remove_file(&bak).expect("删 world.json.bak");
        }

        g.reopen();
        assert_eq!(g.camera().game.player.pos, DVec3::new(3.5, 90.0, 4.5), "世界应正常打开，玩家在原来的位置");
        let engine = &g.camera().game.cmd.engine;
        assert_eq!(engine.scoreboard.objectives().count(), 0, "记分板应是空的");
        assert_eq!(engine.scoreboard.get("a", "t"), None, "记分板应是空的");
        assert!(engine.storage("x:y").is_none(), "没有命令存储");
        assert!(engine.scheduled().is_empty(), "没有排着的函数");
        // 打开以后命令照常能用
        g.ok("scoreboard objectives add t dummy");
        g.ok("scoreboard players set a t 1");
        assert_eq!(g.score("a", "t"), Some(1));
    }

    // commands-functions / 载入和每刻 / 游戏里每刻跑
    //
    // 在子进程里跑：`Controller::frame` 会改全局的指南针、时钟画面，不影响并行的别的测试。
    #[test]
    fn datapack_functions_run_every_tick() {
        in_child(concat!(module_path!(), "::datapack_functions_run_every_tick"), || {
            let mut g = Game::new("commands-tick");
            g.write_pack("pack.mcmeta", MCMETA);
            g.write_pack("data/minecraft/tags/function/load.json", r#"{"values":["t:init"]}"#);
            g.write_pack("data/minecraft/tags/function/tick.json", r#"{"values":["t:tick"]}"#);
            g.write_pack("data/t/function/init.mcfunction", "scoreboard objectives add t dummy\nscoreboard players set n t 0\n");
            g.write_pack("data/t/function/tick.mcfunction", "scoreboard players add n t 1\n");
            g.create();

            // 没有资源索引，也不开声卡
            let mut fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
            let start = Instant::now();
            // 玩家脚下的列加载好之前，每帧都不走刻；加载好以后 0.05 秒的一帧正好一刻
            while g.camera().game.ticks < 5 {
                assert!(start.elapsed() < Duration::from_secs(60), "60 秒了还没走完 5 刻，只走了 {}", g.camera().game.ticks);
                let o = g.opened();
                let was = o.camera.game.ticks;
                o.streamer.update(o.camera.column(), (0.0, 0.0));
                // 6000 = 中午
                o.camera.game.time.set(6000.0);
                o.camera.frame(0.05, &mut crate::WorldEdit(&mut o.streamer, &o.lod), &mut fx);
                assert!(o.camera.game.ticks <= was + 1, "前提：一帧最多走一刻");
                if o.camera.game.ticks == was {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
            assert_eq!(g.camera().game.ticks, 5, "前提：正好走了 5 刻");
            assert_eq!(g.score("n", "t"), Some(5), "#minecraft:load 跑一次、#minecraft:tick 每刻跑，n 应是 5");
        });
    }
}
