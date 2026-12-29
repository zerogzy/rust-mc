//! 场景测试：能力 `commands-core` 里的“允许作弊”（openspec 变更 vanilla-parity-2，design.md D3）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 约定：
//! - 聊天栏从 `commands::say` 开始测，它返回的 `Reply::Lines` 就是聊天栏多出来的几行；翻译是假的（[`tr`]），不依赖本机的语言文件；
//! - 界面走真实的 `Menu`：鼠标移到控件中间按下、松开，看按钮上的字和交给 main 的 `Cmd::Open`。字来自假的原版 jar 里的语言表（[`LANG`]）；
//! - 存档在系统临时目录的 `rmc-test-` 目录里真的建世界、关掉、重新打开，走 `session::open`、`session::close`，由 [`Rig`] 丢掉时
//!   （断言失败也算）删掉。世界是超平坦；
//! - 菜单要读存档目录的测试在子进程里跑，先用 `paths::set_saves` 换成临时目录，不碰用户的存档；
//! - 断言"没有"的地方都有对照：只把 `allow_commands` 打开，同样的操作就有。

use crate::camera::Controller;
use crate::commands::{Reply, say};
use crate::gui::Gui;
use crate::gui::chat::{RED, WHITE};
use crate::gui::menu::{Cmd, Menu, NewWorld, world_line};
use crate::options::Options;
use crate::save::{self, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use crate::testkit::{Flat, hints, in_child};
use glam::DVec3;
use sim::Blocks;
use sim::gamerules::Difficulty;
use sim::hooks::command::{PermissionLevel, Text, literal};
use sim::hooks::{Env, ModDef, Registrar, build};
use sim::player::GameMode;
use std::cell::RefCell;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const SETBLOCK: &str = "/setblock 0 70 0 stone";

// ---------------- 聊天栏的辅助 ----------------

/// 假翻译：没有参数时 `<键>`，有参数时 `<键:参数,参数>`。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("<{key}>") } else { format!("<{key}:{}>", args.join(",")) }
}

/// 装着这些模组的玩家控制器，生存模式，站在 (0.5, 64, 0.5)；世界允不允许作弊由 `allow` 定。
fn controller(mods: &[&ModDef], allow: bool) -> Controller {
    let hooks = build(mods, &Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"));
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    c.game.allow_commands = allow;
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

/// 命令 `line`（带 `/`）当作没有时聊天栏的两行。错在开头，所以第二行是整条命令加上指出位置的字。
fn unknown(line: &str) -> Vec<(String, u32)> {
    vec![(tr("command.unknown.command", &[]), RED), (format!("{}{}", &line[1..], tr("command.context.here", &[])), RED)]
}

fn has(list: &[String], want: &str) -> bool {
    list.iter().any(|s| s == want)
}

// ---------------- 存档的辅助 ----------------

/// 一个临时存档根目录和打开着的世界（可能没打开），没有模组。
/// 丢掉时先等存档线程写完（释放世界目录的锁），再删掉整个根目录；断言失败时也删。
struct Rig {
    /// 打开着的世界。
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

    /// 打开目录名是 `dir` 的世界；`new` 是新建。
    fn open(&mut self, dir: &str, new: Option<&NewWorld>) -> &mut Opened {
        assert!(self.o.is_none(), "已经有打开的世界");
        if let Some(n) = new {
            session::check_new(n).unwrap_or_else(|e| panic!("新世界的地形应建得出来：{e}"));
        }
        let l = save::open(&self.root, dir).unwrap_or_else(|e| panic!("打不开存档 {dir}：{e}"));
        assert_eq!(l.world.is_none(), new.is_some(), "前提：新世界还没有 world.json，读档时已经有了");
        let cfg = Config {
            root: &self.root,
            view: 2,
            lod_levels: 1,
            pools: self.pools.clone(),
            options: &self.options,
            seed: 7,
            preset: "minecraft:flat",
            settings: None,
            bench: false,
            eye: 0.0,
            start: None,
            time: None,
            hooks: self.hooks.clone(),
        };
        let o = session::open(&cfg, Some(l), new, dir).unwrap_or_else(|e| panic!("世界 {dir} 应能打开：{e}"));
        assert!(o.save.is_some(), "前提：这个世界应读写存档");
        self.o.insert(o)
    }

    /// 新建一个超平坦世界并打开，目录名和世界名都是 `name`。
    fn create(&mut self, name: &str, creative: bool, allow_commands: bool) -> &mut Opened {
        let o = self.open(name, Some(&NewWorld { name: name.into(), seed: 7, creative, allow_commands, difficulty: Default::default(), preset: "minecraft:flat".into(), settings: None }));
        assert_eq!(o.camera.game.player.mode, mode(creative), "前提：{name} 的游戏模式");
        o
    }

    /// 保存并关闭，等写完。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
    }

    /// 把关掉的世界变成旧存档：从 `world.json` 里去掉 `allow_commands`，备份也不留。`was` 是去掉之前应有的值。
    fn make_old(&self, dir: &str, was: bool) {
        let file = self.root.join(dir).join("world.json");
        let mut v: serde_json::Value = serde_json::from_slice(&fs::read(&file).expect("应有 world.json")).expect("world.json 应是 JSON");
        let gone = v.as_object_mut().expect("world.json 应是对象").remove("allow_commands");
        assert_eq!(gone, Some(serde_json::Value::Bool(was)), "前提：存好的 world.json 里有 allow_commands");
        fs::write(&file, v.to_string()).expect("写 world.json");
        let bak = self.root.join(dir).join("world.json.bak");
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

fn mode(creative: bool) -> GameMode {
    if creative { GameMode::Creative } else { GameMode::Survival }
}

// ---------------- 界面的辅助 ----------------

/// 假的原版 jar 里的语言表：只有这里断言到的几个键，字是测试自己定的。
const LANG: &str = r#"{
    "options.generic_value": "%s: %s",
    "options.on": "ON",
    "options.off": "OFF",
    "selectWorld.allowCommands": "CHEATS",
    "selectWorld.gameMode": "MODE",
    "selectWorld.gameMode.survival": "SURVIVAL",
    "selectWorld.gameMode.creative": "CREATIVE"
}"#;

const ON: &str = "CHEATS: ON";
const OFF: &str = "CHEATS: OFF";
const SURVIVAL: &str = "MODE: SURVIVAL";
const CREATIVE: &str = "MODE: CREATIVE";

/// 临时目录，丢掉时删除。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 标题画面上打开的菜单。
struct Ui {
    g: Gui,
    o: Options,
    m: Menu,
    /// 放假 jar 的目录。字段按次序丢掉：`g` 先关 jar，再删目录。
    _tmp: Temp,
}

impl Ui {
    /// 从标题画面打开 `page` 这一页（`Page::parse` 的名字）。
    fn new(page: &str) -> Self {
        let tmp = Temp(temp_root("allow-commands-jar"));
        let p = tmp.0.join("client.jar");
        let mut z = zip::ZipWriter::new(fs::File::create(&p).expect("建假的原版 jar"));
        let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        z.start_file("assets/minecraft/lang/en_us.json", opt).expect("写 zip 条目");
        z.write_all(LANG.as_bytes()).expect("写 zip 条目");
        z.finish().expect("写完 zip");
        let jar = assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开假的原版 jar：{}", e.0));

        let mut g = Gui::new(Some(jar), None, "en_us");
        g.resize(1280, 720);
        assert_eq!(g.tr("options.on"), "ON", "前提：用上了假 jar 里的语言表");
        let o = Options::default();
        let mut m = Menu::title(&mut g, &o, false);
        m.test_open(&mut g, &o, page);
        Self { g, o, m, _tmp: tmp }
    }

    /// 鼠标移到控件中间，按下再松开。
    fn click(&mut self, id: &str) {
        self.g.mouse = self.m.test_center(&mut self.g, &self.o, id);
        self.m.mouse_down(&mut self.g, &mut self.o, 0, false);
        self.m.mouse_up();
    }

    /// 控件上的字。
    fn label(&mut self, id: &str) -> String {
        let all = self.m.test_widgets(&mut self.g, &self.o);
        all.iter().find(|w| w.0 == id).unwrap_or_else(|| panic!("这一页没有 {id}：{all:?}")).2.clone()
    }

    /// 游戏模式按钮和作弊开关上的字。
    fn shown(&mut self) -> [String; 2] {
        [self.label("GameMode"), self.label("Cheats")]
    }

    /// 按“创建新的世界”，返回交给 main 的目录名和新世界。
    fn create(&mut self) -> (String, NewWorld) {
        self.m.cmds.clear();
        self.click("Create");
        let opened = self.m.cmds.drain(..).find_map(|c| match c {
            Cmd::Open { dir, new } => Some((dir, new)),
            _ => None,
        });
        let (dir, new) = opened.expect("按了创建应交出 Cmd::Open");
        (dir, new.expect("应是新建世界"))
    }
}

/// 子进程里把菜单用的存档目录换成 `g` 的临时目录。
fn use_saves(g: &Rig) {
    crate::paths::set_saves(g.root.clone());
    assert_eq!(crate::paths::saves(), g.root, "前提：菜单读的是临时存档目录，不是用户的");
}

// ---------------- 允许作弊 ----------------

// commands-core / 允许作弊 / 不允许时执行
#[test]
fn denied_command_is_unknown() {
    let (mut c, mut w) = (controller(&[], false), Flat::default());
    assert_eq!(w.block(0, 70, 0), world::AIR, "前提：(0, 70, 0) 是空气");
    assert_eq!(lines(&mut c, &mut w, SETBLOCK), unknown(SETBLOCK), "应只有 command.unknown.command 和指出位置的一行，都是红字");
    assert_eq!(w.block(0, 70, 0), world::AIR, "世界不应变");

    // 对照：只打开开关，同一条就执行
    c.game.allow_commands = true;
    lines(&mut c, &mut w, SETBLOCK);
    assert_eq!(w.block(0, 70, 0), world::STONE, "对照：允许作弊时应变成石头");
}

// commands-core / 允许作弊 / 不允许时的补全
#[test]
fn denied_commands_are_not_suggested() {
    let mut c = controller(&[], false);
    let list = hints("", &mut c);
    for name in ["setblock", "gamemode"] {
        assert!(!has(&list, name), "不允许作弊时不应列出 {name}：{list:?}");
    }
    assert!(has(&list, "random"), "0 级就能用的 random 应列出：{list:?}");

    // 对照：只打开开关，两条都有
    c.game.allow_commands = true;
    let list = hints("", &mut c);
    for name in ["setblock", "gamemode", "random"] {
        assert!(has(&list, name), "对照：允许作弊时应列出 {name}：{list:?}");
    }
}

thread_local! {
    /// 调过的模组指令，按先后。执行函数在测试自己的线程里同步调用，并行跑时互不干扰。
    static CALLS: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

fn take_calls() -> Vec<&'static str> {
    CALLS.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

/// `/rmcadmin` 要 2 级，`/rmcopen` 要 0 级。
fn init_levels(r: &mut Registrar) {
    r.register_commands(|d| {
        d.register(literal("rmcadmin").requires(|s| s.has_permission(PermissionLevel::Gamemasters)).executes(|c| {
            CALLS.with(|l| l.borrow_mut().push("admin"));
            c.send_success(Text::literal("admin ok"));
            Ok(1)
        }));
        d.register(literal("rmcopen").requires(|s| s.has_permission(PermissionLevel::All)).executes(|c| {
            CALLS.with(|l| l.borrow_mut().push("open"));
            c.send_success(Text::literal("open ok"));
            Ok(1)
        }));
    });
}

static LEVELS: ModDef = ModDef { id: "rmc_test_a", deps: &[], init: init_levels };

// commands-core / 允许作弊 / 不允许时的模组指令
#[test]
fn denied_mod_command_is_unknown() {
    let (mut c, mut w) = (controller(&[&LEVELS], false), Flat::default());
    take_calls();
    assert_eq!(lines(&mut c, &mut w, "/rmcadmin"), unknown("/rmcadmin"), "要 2 级的应当作没有");
    assert!(take_calls().is_empty(), "要 2 级的不应执行");
    assert_eq!(lines(&mut c, &mut w, "/rmcopen"), vec![("open ok".to_string(), WHITE)], "要 0 级的应照常执行");
    assert_eq!(take_calls(), ["open"], "要 0 级的应正好执行 1 次");
    // 需求正文：模组指令的补全也看它
    let list = hints("", &mut c);
    assert!(!has(&list, "rmcadmin") && has(&list, "rmcopen"), "补全里应只有要 0 级的那条：{list:?}");

    // 对照：只打开开关，要 2 级的也执行
    c.game.allow_commands = true;
    assert_eq!(lines(&mut c, &mut w, "/rmcadmin"), vec![("admin ok".to_string(), WHITE)], "对照：允许作弊时应执行");
    assert_eq!(take_calls(), ["admin"]);
}

// commands-core / 允许作弊 / 生存世界允许作弊
#[test]
fn survival_world_with_cheats_runs_commands() {
    let mut g = Rig::new("allow-commands-survival");
    let o = g.create("rmc-test-world", false, true);
    // 命令只能改加载好的列
    let start = Instant::now();
    while o.streamer.column(0, 0).is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "60 秒了区块 (0, 0) 还没生成好");
        o.streamer.update((0, 0), (0.0, 0.0));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(o.streamer.block(0, 70, 0), Some(world::AIR), "前提：(0, 70, 0) 是空气");

    let out = match say(SETBLOCK, &mut o.camera, &mut crate::WorldEdit(&mut o.streamer, &o.lod), &tr) {
        Reply::Lines(l) => l,
        Reply::Builtin => panic!("`{SETBLOCK}` 不应当成写死的指令"),
    };
    assert_eq!(o.streamer.block(0, 70, 0), Some(world::STONE), "(0, 70, 0) 应变成石头，聊天栏：{out:?}");
}

// commands-core / 允许作弊 / 存了再读
#[test]
fn allow_commands_survives_reopen() {
    let mut g = Rig::new("allow-commands-reopen");
    // 两个都和“跟着游戏模式”相反，读回来的只能是存下的值
    for (name, creative, allow) in [("rmc-test-survival", false, true), ("rmc-test-creative", true, false)] {
        assert_eq!(g.create(name, creative, allow).camera.game.allow_commands, allow, "{name}：新建以后");
        g.close();
        let game = &g.open(name, None).camera.game;
        assert_eq!(game.player.mode, mode(creative), "{name}：再打开的游戏模式");
        assert_eq!(game.allow_commands, allow, "{name}：再打开以后");
        g.close();
    }
}

// commands-core / 允许作弊 / 旧存档
#[test]
fn old_save_follows_game_mode() {
    let mut g = Rig::new("allow-commands-old");
    for (name, creative) in [("rmc-test-creative", true), ("rmc-test-survival", false)] {
        // 存下的值和应得的相反，没删干净就看得出来
        g.create(name, creative, !creative);
        g.close();
        g.make_old(name, !creative);
        let game = &g.open(name, None).camera.game;
        assert_eq!(game.player.mode, mode(creative), "前提：{name} 的玩家的游戏模式");
        assert_eq!(game.allow_commands, creative, "{name}：没有这一项时创造允许，生存不允许");
        g.close();
    }
}

// ---------------- 新建世界的作弊开关 ----------------

// commands-core / 新建世界的作弊开关 / 没动过时跟着游戏模式
#[test]
fn switch_follows_game_mode_until_touched() {
    let mut ui = Ui::new("create");
    assert_eq!(ui.shown(), [SURVIVAL, OFF], "刚打开时");
    ui.click("GameMode");
    assert_eq!(ui.shown(), [CREATIVE, ON], "点成创造以后");

    // 需求正文：开关在游戏模式下面
    let [mode, cheats] = ["GameMode", "Cheats"].map(|id| ui.m.test_center(&mut ui.g, &ui.o, id));
    assert!(cheats.1 > mode.1, "开关应在游戏模式下面：游戏模式在 {mode:?}，开关在 {cheats:?}");
}

// commands-core / 新建世界的作弊开关 / 动过以后不跟
#[test]
fn touched_switch_stays() {
    let mut ui = Ui::new("create");
    assert_eq!(ui.shown(), [SURVIVAL, OFF], "前提：刚打开时是生存、关");
    ui.click("Cheats");
    assert_eq!(ui.shown(), [SURVIVAL, ON], "点一次开关以后");
    ui.click("GameMode");
    assert_eq!(ui.shown(), [CREATIVE, ON], "点成创造以后");
    ui.click("GameMode");
    assert_eq!(ui.shown(), [SURVIVAL, ON], "点回生存以后");
}

// commands-core / 新建世界的作弊开关 / 建出来的世界
//
// 在子进程里跑：点“创建”时菜单要到存档目录里找没用过的目录名，要先换成临时目录。
#[test]
fn created_world_keeps_switch() {
    in_child(concat!(module_path!(), "::created_world_keeps_switch"), || {
        let mut g = Rig::new("allow-commands-create");
        use_saves(&g);
        let mut ui = Ui::new("create");
        ui.click("Cheats");
        assert_eq!(ui.shown(), [SURVIVAL, ON], "前提：生存模式，开关点开了");
        // 默认的真实地球要下载数据，换成超平坦
        ui.click("Tab(1)");
        ui.click("MapType");
        let (dir, new) = ui.create();
        assert_eq!(new.preset, "minecraft:flat","前提：按一次地图类型选中超平坦");

        let game = &g.open(&dir, Some(&new)).camera.game;
        assert_eq!(game.player.mode, GameMode::Survival, "新世界应是生存模式");
        assert!(game.allow_commands, "新世界应允许作弊");
    });
}

// commands-core / 新建世界的作弊开关 / 重新创建
//
// 在子进程里跑：菜单从存档目录读世界列表，要先换成临时目录。
#[test]
fn recreate_keeps_switch() {
    in_child(concat!(module_path!(), "::recreate_keeps_switch"), || {
        let mut g = Rig::new("allow-commands-recreate");
        use_saves(&g);
        g.create("rmc-test-creative", true, false);
        g.close();

        let mut ui = Ui::new("worlds");
        assert_eq!(ui.label("World(0)"), "rmc-test-creative", "前提：列表里是临时目录里的那个世界");
        ui.click("World(0)");
        ui.click("Recreate");
        assert_eq!(ui.shown(), [CREATIVE, OFF], "重新创建的界面应带上原来的游戏模式和开关");
    });
}

// world-options / 新建世界的难度 / 依次换
#[test]
fn difficulty_button_cycles() {
    let mut ui = Ui::new("create");
    let mut seen = vec![ui.label("Difficulty")];
    for _ in 0..4 {
        ui.click("Difficulty");
        seen.push(ui.label("Difficulty"));
    }
    let want = ["normal", "hard", "peaceful", "easy", "normal"].map(|d| format!("options.difficulty: options.difficulty.{d}"));
    assert_eq!(seen, want, "刚打开时是普通，点一次换一个");
    let [mode, difficulty, cheats] = ["GameMode", "Difficulty", "Cheats"].map(|id| ui.m.test_center(&mut ui.g, &ui.o, id).1);
    assert_eq!((difficulty - mode, cheats - difficulty), (28.0, 28.0), "三个按钮从上到下，隔 8 像素");
}

// world-options / 新建世界的难度 / 建出来的世界
// world-options / 新建世界的难度 / 重新创建
#[test]
fn created_world_keeps_difficulty() {
    in_child(concat!(module_path!(), "::created_world_keeps_difficulty"), || {
        let mut g = Rig::new("allow-commands-difficulty");
        use_saves(&g);
        let mut ui = Ui::new("create");
        ui.click("Difficulty");
        ui.click("Tab(1)");
        ui.click("MapType");
        let (dir, new) = ui.create();
        assert_eq!((new.preset.as_str(), new.difficulty), ("minecraft:flat", Difficulty::Hard), "前提：超平坦、困难");
        assert_eq!(g.open(&dir, Some(&new)).camera.game.lv.difficulty, Difficulty::Hard, "新世界应是困难");
        g.close();
        assert_eq!(g.open(&dir, None).camera.game.lv.difficulty, Difficulty::Hard, "存了再读还是困难");
        g.close();

        let mut ui = Ui::new("worlds");
        ui.click("World(0)");
        ui.click("Recreate");
        assert_eq!(ui.label("Difficulty"), "options.difficulty: options.difficulty.hard", "重新创建的界面应带上原来的难度");
    });
}

// commands-core / 新建世界的作弊开关 / 世界列表
#[test]
fn world_list_marks_allowed_worlds() {
    let mut g = Rig::new("allow-commands-list");
    // 都和“跟着游戏模式”相反：按游戏模式标就会标错
    let worlds = [("rmc-test-survival", false, true), ("rmc-test-creative", true, false)];
    for (name, creative, allow) in worlds {
        g.create(name, creative, allow);
        g.close();
    }
    let list = save::list(&g.root);
    assert_eq!(list.len(), 2, "前提：列表里正好两个世界");
    for (name, _, allow) in worlds {
        let info = list.iter().find(|i| i.name == name).unwrap_or_else(|| panic!("列表里应有 {name}"));
        assert!(info.broken.is_none(), "前提：{name} 读得出来：{:?}", info.broken);
        assert_eq!(info.allow_commands, allow, "{name}：列表读到的值");
        let line = world_line(info, &|k| tr(k, &[]));
        assert_eq!(line.contains("<selectWorld.commands>"), allow, "{name}：只有允许作弊的才标出 selectWorld.commands，这一行是 {line}");
    }
}
