//! 场景测试：能力 `world-options`（openspec 变更 world-options）里界面的部分，都不开窗口、不用显卡。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写；规格场景之外的写「能力 / 需求 / （补充）……」。
//!
//! 约定：
//! - 菜单是暂停菜单，从「世界选项」按钮点进去。输入走真实的 `mouse_down`、`mouse_up`、`key`、`wheel`：鼠标先移到控件中间，看不见的先滚到看得见；
//!   每次输入前后做的事和 main.rs 的 `menu_input` 一样（[`Ui::before`]、[`Ui::after`]）；
//! - 字来自假的原版 jar 里的语言表（[`LANG`]），表里没有的显示语言键本身。字体也没有，每个字都是 6 宽的框；
//! - 随存档的场景在系统临时目录的 `rmc-test-` 目录里真的建世界、存、关、再打开，由 [`Rig`] 丢掉时（断言失败也算）删掉。

use crate::camera::Controller;
use crate::commands::{Reply, say};
use crate::gui::Gui;
use crate::gui::canvas::{Canvas, argb};
use crate::gui::menu::{Cmd, Do, Field, Menu, NewWorld, Page, TestWidget};
use crate::options::{Opt, Options};
use crate::save::{self, testkit::temp_root};
use crate::session::{self, Config, Info, Opened};
use crate::testkit::Flat;
use ::game::Action;
use glam::DVec3;
use sim::gamerules::{Difficulty, Kind, Rule};
use sim::hooks::{Env, build};
use sim::player::GameMode;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use winit::keyboard::KeyCode;

// ---------------- 界面的辅助 ----------------

/// 假的原版 jar 里的语言表，字是测试自己定的。
const LANG: &str = r#"{
    "options.generic_value": "%s: %s",
    "options.on": "ON",
    "options.off": "OFF",
    "difficulty.lock.question": "LOCK %s?",
    "commands.gamerule.set": "SET %s=%s",
    "editGamerule.default": "DEFAULT %s",
    "gamerule.category.minecraft.chat": "zz聊天类",
    "gamerule.category.minecraft.spawning": "刷怪类",
    "gamerule.minecraft.keep_inventory": "死亡不掉落",
    "gamerule.minecraft.pvp": "PVP",
    "gamerule.minecraft.pvp.description": "Players can hurt each other when this is on, which includes arrows and tridents thrown by hand"
}"#;
const PVP_TEXT: &str = "Players can hurt each other when this is on, which includes arrows and tridents thrown by hand";

const DEFAULT_MODE: &str = "WorldOpt(DefaultMode)";
const PERSONAL_MODE: &str = "WorldOpt(PersonalMode)";
const ALLOW: &str = "WorldOpt(AllowCommands)";
const DIFFICULTY: &str = "WorldOpt(Difficulty)";
const LOCK: &str = "WorldOpt(Lock)";
const APPLY: &str = "WorldApply";
const RULES: &str = "Open(GameRules)";
const LIMITS: &str = "Open(Restrictions)";
const SEARCH: &str = "Field(RuleSearch)";
const DONE: &str = "RulesDone";
/// 「取消」「否」「完成」（限制页）。弹窗开着时是弹窗里的「否」，见 [`Ui::find`]。
const BACK: &str = "Back";

const SURVIVAL: GameMode = GameMode::Survival;
const CREATIVE: GameMode = GameMode::Creative;
const SPECTATOR: GameMode = GameMode::Spectator;

/// 一条布尔规则的按钮。
fn toggle(r: Rule) -> String {
    format!("{:?}", Do::Rule(r))
}

/// 一条整数规则的输入框。
fn field(r: Rule) -> String {
    format!("{:?}", Do::Field(Field::Rule(r)))
}

/// 一条规则的控件。
fn control(r: Rule) -> String {
    if r.def().kind == Kind::Bool { toggle(r) } else { field(r) }
}

/// 假翻译：没有参数时 `<键>`，有参数时 `<键:参数,参数>`。
fn tr(key: &str, args: &[String]) -> String {
    if args.is_empty() { format!("<{key}>") } else { format!("<{key}:{}>", args.join(",")) }
}

/// 临时目录，丢掉时删除。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 只有这几个文件的假原版 jar 开出来的 `Gui`，语言是 en_us。
fn gui(files: &[(&str, &str)]) -> (Gui, Temp) {
    let tmp = Temp(temp_root("world-options-jar"));
    let p = tmp.0.join("client.jar");
    let mut z = zip::ZipWriter::new(fs::File::create(&p).expect("建假的原版 jar"));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, body) in files {
        z.start_file(*name, opt).expect("写 zip 条目");
        z.write_all(body.as_bytes()).expect("写 zip 条目");
    }
    z.finish().expect("写完 zip");
    let jar = assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开假的原版 jar：{}", e.0));
    (Gui::new(Some(jar), None, "en_us"), tmp)
}

/// 世界里开着的暂停菜单。
struct Ui {
    g: Gui,
    o: Options,
    m: Menu,
    c: Controller,
    w: Flat,
    /// 菜单交出来的「设置改了」。
    changed: Vec<Opt>,
    /// 菜单交出来的规则改动，一次一份。
    sent: Vec<Vec<(Rule, i32)>>,
    /// 菜单交出来几次「应用更改」。
    applied: usize,
    /// 放假 jar 的目录。字段按次序丢掉：`g` 先关 jar，再删目录。
    _tmp: Temp,
}

impl Ui {
    /// 世界的默认模式是 `default`、玩家是 `mode`、允不允许命令是 `allow`，难度普通，规则都是默认值；停在暂停菜单。
    fn new(default: GameMode, mode: GameMode, allow: bool) -> Self {
        let (mut g, tmp) = gui(&[("assets/minecraft/lang/en_us.json", LANG)]);
        g.resize(1280, 720);
        assert_eq!(g.tr("options.on"), "ON", "前提：用上了假 jar 里的语言表");
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), mode);
        c.game.lv.set_hooks(Arc::new(build(&[], &Env::default()).expect("没有模组的事件总线应建得起来")));
        c.game.lv.default_mode = default;
        c.game.allow_commands = allow;
        c.game.cmd.words = g.words();
        assert_eq!((c.game.lv.difficulty, c.game.lv.difficulty_locked), (Difficulty::Normal, false), "前提：难度普通、没锁");
        Self { g, o: Options::default(), m: Menu::pause(), c, w: Flat::default(), changed: Vec::new(), sent: Vec::new(), applied: 0, _tmp: tmp }
    }

    /// 生存世界，世界选项页开着。
    fn world(allow: bool) -> Self {
        let mut ui = Self::new(SURVIVAL, SURVIVAL, allow);
        ui.enter();
        ui
    }

    /// 允许命令的生存世界，规则页开着。
    fn rules() -> Self {
        let mut ui = Self::world(true);
        ui.click(RULES);
        assert!(ui.m.page() == Page::GameRules, "前提：规则页打开了");
        ui
    }

    /// 从暂停菜单点进世界选项。
    #[track_caller]
    fn enter(&mut self) {
        assert!(self.m.page() == Page::Pause, "前提：在暂停菜单");
        self.click("Open(World)");
        assert!(self.m.page() == Page::World, "点「世界选项」应打开世界选项页");
    }

    /// 处理输入前：`menu_input` 开头那一行。
    fn before(&mut self) {
        self.m.world = Some(self.c.game.world_options());
    }

    /// 处理输入后：照 `menu_input` 把菜单要做的事交给世界，其余的记下来。
    fn after(&mut self) {
        for c in std::mem::take(&mut self.m.cmds) {
            match c {
                Cmd::World(edits) => {
                    self.applied += 1;
                    edits.apply(&mut self.c.game, &mut self.w);
                }
                Cmd::GameRules(entries) => {
                    self.sent.push(entries.clone());
                    let _ = self.c.game.act(Action::SetGameRules { entries }, &mut self.w);
                }
                Cmd::Changed(o) => self.changed.push(o),
                _ => {}
            }
        }
    }

    /// 这一页的控件，按摆的先后。
    fn all(&mut self) -> Vec<TestWidget> {
        self.before();
        self.m.test_detail(&mut self.g, &self.o)
    }

    /// 控件；同名的取最后一个：弹窗的「否」和它下面那一页的「取消」都是 `Back`，弹窗的在后面。
    #[track_caller]
    fn find(&mut self, id: &str) -> TestWidget {
        let all = self.all();
        let ids: Vec<String> = all.iter().map(|w| w.id.clone()).collect();
        all.into_iter().rfind(|w| w.id == id).unwrap_or_else(|| panic!("这一页没有 {id}：{ids:?}"))
    }

    #[track_caller]
    fn label(&mut self, id: &str) -> String {
        self.find(id).label
    }

    #[track_caller]
    fn active(&mut self, id: &str) -> bool {
        self.find(id).active
    }

    /// 页脚、搜索框、弹窗的按钮不在列表里，不用滚。
    fn fixed(&self, id: &str) -> bool {
        !matches!(self.m.page(), Page::World | Page::GameRules) || [APPLY, BACK, DONE, SEARCH].contains(&id)
    }

    /// 鼠标移到控件中间；列表里的先用滚轮滚到整个都看得见。
    #[track_caller]
    fn aim(&mut self, id: &str) {
        let r = self.find(id).r;
        let mut p = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        if !self.fixed(id) {
            let (top, bottom) = (36.0 + r[3] / 2.0, self.g.size.1 - 33.0 - r[3] / 2.0);
            for _ in 0..500 {
                p = self.m.test_center(&mut self.g, &self.o, id);
                if (top..=bottom).contains(&p.1) {
                    break;
                }
                self.m.wheel(if p.1 > bottom { -1.0 } else { 1.0 });
            }
            assert!((top..=bottom).contains(&p.1), "{id} 滚不到看得见的地方：在 {p:?}，应在 {top}～{bottom}");
        }
        self.g.mouse = p;
        self.m.mouse_move(&mut self.g, &mut self.o, 0.0);
    }

    /// 在鼠标现在的位置按下、松开左键。
    fn press_here(&mut self, shift: bool) {
        self.before();
        self.m.mouse_down(&mut self.g, &mut self.o, 0, shift);
        self.after();
        self.before();
        self.m.mouse_up();
        self.after();
    }

    #[track_caller]
    fn click(&mut self, id: &str) {
        self.aim(id);
        self.press_here(false);
    }

    #[track_caller]
    fn shift_click(&mut self, id: &str) {
        self.aim(id);
        self.press_here(true);
    }

    fn key(&mut self, code: KeyCode, text: Option<&str>, shift: bool, ctrl: bool) {
        self.before();
        self.m.key(&mut self.g, &mut self.o, code, text, shift, ctrl, false, &mut || None);
        self.after();
    }

    fn esc(&mut self) {
        self.key(KeyCode::Escape, None, false, false);
    }

    /// 点进输入框，全选，换成 `s`：英文、数字一个键一个字，别的从输入法来。
    #[track_caller]
    fn write(&mut self, id: &str, s: &str) {
        self.click(id);
        self.key(KeyCode::KeyA, None, false, true);
        self.key(KeyCode::Backspace, None, false, false);
        if s.is_ascii() {
            for c in s.chars() {
                self.key(KeyCode::KeyB, Some(c.encode_utf8(&mut [0; 4])), false, false);
            }
        } else {
            self.before();
            self.m.ime(s);
            self.after();
        }
        self.all();
        assert_eq!(self.m.test_field(id), s, "前提：{id} 里写进去了");
    }

    /// 输入框里的字。
    fn typed(&mut self, id: &str) -> String {
        self.all();
        self.m.test_field(id)
    }

    /// 画一遍，数这种颜色的顶点。
    fn drawn(&mut self, color: u32) -> usize {
        self.before();
        let mut cv = Canvas::new(self.g.scale as f32, self.g.atlas.white);
        self.m.draw(&mut self.g, &mut cv, &self.o);
        cv.verts.iter().filter(|v| v.color == argb(color)).count()
    }

    /// 规则页上的类别标题和规则，按上下次序；标题前面加 `#`。
    fn listed(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for w in self.all() {
            if let Some(t) = w.label.strip_prefix("§e§l§n") {
                out.push(format!("#{t}"));
            }
            out.extend(Rule::all().find(|&r| control(r) == w.id).map(|r| r.def().id.to_string()));
        }
        out
    }

    /// 聊天栏多出来的几行，取走。
    fn chat(&mut self) -> Vec<String> {
        self.c.game.cmd.chat.drain(..).map(|l| l.0).collect()
    }

    /// 发一行命令，返回聊天栏的几行。
    fn say(&mut self, line: &str) -> Vec<String> {
        match say(line, &mut self.c, &mut self.w, &tr) {
            Reply::Lines(l) => l.into_iter().map(|l| l.0).collect(),
            Reply::Builtin => panic!("`{line}` 不应当成写死的指令"),
        }
    }

    /// 世界的默认模式、玩家的模式。
    fn modes(&self) -> (GameMode, GameMode) {
        (self.c.game.lv.default_mode, self.c.game.player.mode)
    }

    /// 拿这个菜单操作打开着的世界 `o`。
    fn drive(&mut self, o: &mut Opened, f: impl FnOnce(&mut Self)) {
        std::mem::swap(&mut self.c, &mut o.camera);
        f(self);
        std::mem::swap(&mut self.c, &mut o.camera);
    }
}

fn mode_label(key: &str, mode: &str) -> String {
    format!("{key}: selectWorld.gameMode.{mode}")
}

/// 默认游戏模式的按钮上写着 `mode`。
fn default_is(mode: &str) -> String {
    mode_label("options.worldOptions.game_mode", mode)
}

/// 个人游戏模式的按钮上写着 `mode`。
fn personal_is(mode: &str) -> String {
    mode_label("options.worldOptions.personal_game_mode", mode)
}

fn difficulty_is(d: &str) -> String {
    format!("options.difficulty: options.difficulty.{d}")
}

// ---------------- 存档的辅助（照 scenario_allow_commands.rs） ----------------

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

    /// 打开目录名是 `dir` 的世界；`new` 是新建一个不允许命令的超平坦生存世界。
    fn open(&mut self, dir: &str, new: bool) -> &mut Opened {
        assert!(self.o.is_none(), "已经有打开的世界");
        let new = new.then(|| NewWorld { name: dir.into(), seed: 7, creative: false, allow_commands: false, preset: "minecraft:flat".into(), settings: None });
        if let Some(n) = &new {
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
        let o = session::open(&cfg, Some(l), new.as_ref(), dir).unwrap_or_else(|e| panic!("世界 {dir} 应能打开：{e}"));
        assert!(o.save.is_some(), "前提：这个世界应读写存档");
        self.o.insert(o)
    }

    /// 保存并关闭，等写完。
    fn close(&mut self) {
        let mut o = self.o.take().expect("世界没打开");
        session::close(&mut o.save, &mut o.streamer, &o.lod, &mut o.camera, Info { name: &o.name, seed: o.seed, bare: &o.bare });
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

// ---------------- 世界选项页 ----------------

// world-options / 世界选项页 / （补充）各项的次序和现在的值
#[test]
fn 各项的次序和现值() {
    let mut ui = Ui::new(SPECTATOR, CREATIVE, true);
    ui.c.game.lv.difficulty = Difficulty::Easy;
    ui.enter();
    let ids: Vec<String> = ui.all().into_iter().map(|w| w.id).filter(|id| id.starts_with("WorldOpt(") || id.starts_with("Open(")).collect();
    // 后三项是「多人游戏」一段（openspec 变更 open-to-lan）
    assert_eq!(ids, [DEFAULT_MODE, PERSONAL_MODE, ALLOW, DIFFICULTY, LOCK, RULES, LIMITS, "WorldOpt(Lan)", "WorldOpt(GuestCommands)", "WorldOpt(ForceMode)"]);
    assert_eq!(ui.label(DEFAULT_MODE), default_is("spectator"));
    assert_eq!(ui.label(PERSONAL_MODE), personal_is("creative"));
    assert_eq!(ui.label(ALLOW), "selectWorld.allowCommands: ON");
    assert_eq!(ui.label(DIFFICULTY), difficulty_is("easy"));
    assert_eq!(ui.label(APPLY), "menu.multiplayerOptions.applyChanges");
}

// world-options / 世界选项页 / 没改动时
#[test]
fn 没改动时不能应用() {
    let mut ui = Ui::world(true);
    assert!(!ui.active(APPLY), "刚打开时");
    ui.click(APPLY);
    assert!(ui.m.page() == Page::World && ui.applied == 0, "灰的点了没反应");
    // 每一项都是：改一次能点，再点到原来的值又不能点
    for (id, n) in [(DIFFICULTY, 4), (DEFAULT_MODE, 3), (PERSONAL_MODE, 3), (LOCK, 2)] {
        let was = ui.label(id);
        for i in 1..=n {
            ui.click(id);
            assert_eq!(ui.active(APPLY), i < n, "{id} 点了 {i} 次");
        }
        assert_eq!(ui.label(id), was, "{id} 点了一圈回到原来的值");
    }
    ui.click(ALLOW);
    assert!(ui.active(APPLY), "关掉允许命令以后");
    ui.click(ALLOW);
    assert!(!ui.active(APPLY), "再打开以后");
}

// world-options / 世界选项页 / 应用
#[test]
fn 应用难度() {
    let mut ui = Ui::world(false);
    assert_eq!(ui.label(DIFFICULTY), difficulty_is("normal"));
    ui.click(DIFFICULTY);
    assert_eq!(ui.label(DIFFICULTY), difficulty_is("hard"));
    assert_eq!(ui.c.game.lv.difficulty, Difficulty::Normal, "没点应用时世界没变");
    ui.click(APPLY);
    assert_eq!(ui.c.game.lv.difficulty, Difficulty::Hard);
    assert!(ui.m.page() == Page::Pause, "应回到暂停菜单");
    assert_eq!((ui.modes(), ui.c.game.allow_commands, ui.c.game.lv.difficulty_locked), ((SURVIVAL, SURVIVAL), false, false), "别的都没变");
}

// world-options / 世界选项页 / 取消
#[test]
fn 取消丢掉改动() {
    for esc in [false, true] {
        let mut ui = Ui::world(false);
        ui.click(DIFFICULTY);
        assert_eq!(ui.label(DIFFICULTY), difficulty_is("hard"), "前提：点成了困难");
        if esc { ui.esc() } else { ui.click(BACK) }
        assert!(ui.m.page() == Page::Pause, "esc={esc}：应回到暂停菜单");
        assert_eq!((ui.c.game.lv.difficulty, ui.applied), (Difficulty::Normal, 0), "esc={esc}：世界没变");
        ui.enter();
        assert_eq!(ui.label(DIFFICULTY), difficulty_is("normal"), "esc={esc}：再打开是原来的难度");
        assert!(!ui.active(APPLY), "esc={esc}");
    }
}

// world-options / 世界选项页 / 按着 Shift 点
#[test]
fn 按着_shift_点是上一个() {
    let mut ui = Ui::world(true);
    ui.shift_click(DIFFICULTY);
    assert_eq!(ui.label(DIFFICULTY), difficulty_is("easy"));
    // 需求正文：别的按钮也是。第一个值的上一个是最后一个
    ui.shift_click(DEFAULT_MODE);
    assert_eq!(ui.label(DEFAULT_MODE), default_is("spectator"));
}

// world-options / 世界选项页 / 去别的页再回来
#[test]
fn 去别的页再回来改动还在() {
    let mut ui = Ui::world(true);
    ui.click(DIFFICULTY);
    for (page, id) in [(Page::Restrictions, LIMITS), (Page::GameRules, RULES)] {
        ui.click(id);
        assert!(ui.m.page() == page, "应打开 {page:?}");
        ui.click(BACK);
        assert!(ui.m.page() == Page::World, "应从 {page:?} 回到世界选项");
        assert_eq!(ui.label(DIFFICULTY), difficulty_is("hard"), "从 {page:?} 回来");
        assert!(ui.active(APPLY), "从 {page:?} 回来");
    }
    ui.click(APPLY);
    assert_eq!(ui.c.game.lv.difficulty, Difficulty::Hard, "攒着的改动照样应用得上");
}

// ---------------- 允许命令的开关 ----------------

// world-options / 允许命令的开关 / 打开
#[test]
fn 打开以后命令能用() {
    let mut ui = Ui::world(false);
    ui.c.game.time.set(5000.0);
    assert_eq!(ui.say("/time set day")[0], "<command.unknown.command>", "前提：没打开时当作没有这条命令");
    assert_eq!(ui.c.game.time.now(), 5000.0);
    ui.click(ALLOW);
    assert_eq!(ui.label(ALLOW), "selectWorld.allowCommands: ON");
    assert!(!ui.c.game.allow_commands, "没点应用时世界没变");
    ui.click(APPLY);
    assert!(ui.c.game.allow_commands);
    let out = ui.say("/time set day");
    assert!(!out.iter().any(|l| l.contains("command.unknown")), "应照常执行：{out:?}");
    assert_eq!(ui.c.game.time.now() % 24000.0, 1000.0, "时间应变成白天");
}

// world-options / 允许命令的开关 / 关掉时换回默认模式
#[test]
fn 关掉时换回默认模式() {
    let mut ui = Ui::new(SURVIVAL, CREATIVE, true);
    ui.enter();
    ui.click(ALLOW);
    assert_eq!(ui.modes(), (SURVIVAL, CREATIVE), "没点应用时世界没变");
    ui.click(APPLY);
    assert_eq!((ui.modes(), ui.c.game.allow_commands), ((SURVIVAL, SURVIVAL), false));
    assert_eq!(ui.say("/time set day")[0], "<command.unknown.command>");
}

// world-options / 允许命令的开关 / 页面上关掉
#[test]
fn 页面上关掉时两个模式按钮变灰() {
    let mut ui = Ui::new(SURVIVAL, SPECTATOR, true);
    ui.enter();
    ui.click(DEFAULT_MODE);
    assert_eq!((ui.label(DEFAULT_MODE), ui.label(PERSONAL_MODE)), (default_is("creative"), personal_is("spectator")), "前提");
    let off = "options.worldOptions.game_mode.disabled.operator.tooltip";
    for id in [DEFAULT_MODE, PERSONAL_MODE] {
        let w = ui.find(id);
        assert!(w.active && w.tip.as_deref() != Some(off), "对照：允许命令时 {id} 能点，提示不是这一句：{:?}", w.tip);
    }
    ui.click(ALLOW);
    assert_eq!((ui.label(DEFAULT_MODE), ui.label(PERSONAL_MODE)), (default_is("survival"), personal_is("survival")));
    for id in [DEFAULT_MODE, PERSONAL_MODE] {
        let w = ui.find(id);
        assert!(!w.active, "{id} 应是灰的");
        assert_eq!(w.tip.as_deref(), Some(off), "{id} 的提示");
        ui.click(id);
    }
    assert_eq!((ui.label(DEFAULT_MODE), ui.label(PERSONAL_MODE)), (default_is("survival"), personal_is("survival")), "灰的点了没反应");
}

// world-options / 允许命令的开关 / （补充）关掉再打开
#[test]
fn 关掉再打开只恢复能点() {
    let mut ui = Ui::new(SURVIVAL, SPECTATOR, true);
    ui.enter();
    ui.click(DEFAULT_MODE);
    ui.click(ALLOW);
    assert!(!ui.active(DEFAULT_MODE) && !ui.active(PERSONAL_MODE), "前提：关掉以后是灰的");
    ui.click(ALLOW);
    assert!(ui.active(DEFAULT_MODE) && ui.active(PERSONAL_MODE), "又能点了");
    assert_eq!((ui.label(DEFAULT_MODE), ui.label(PERSONAL_MODE)), (default_is("survival"), personal_is("survival")), "值不恢复");
    ui.click(PERSONAL_MODE);
    assert_eq!(ui.label(PERSONAL_MODE), personal_is("creative"));
}

// world-options / 允许命令的开关 / 随存档
#[test]
fn 允许命令随存档() {
    let mut rig = Rig::new("world-options-allow");
    let mut ui = Ui::new(SURVIVAL, SURVIVAL, false);
    // 第二个世界是对照：打开过页面，没有改
    for (name, on) in [("rmc-test-on", true), ("rmc-test-off", false)] {
        let o = rig.open(name, true);
        assert!(!o.camera.game.allow_commands, "前提：新世界不允许命令");
        ui.drive(o, |ui| {
            ui.enter();
            if on { ui.click(ALLOW) }
            ui.click(if on { APPLY } else { BACK });
            assert_eq!(ui.c.game.allow_commands, on);
        });
        rig.close();
        assert_eq!(rig.open(name, false).camera.game.allow_commands, on, "{name}：再打开以后");
        rig.close();
    }
}

// ---------------- 游戏模式的按钮 ----------------

// world-options / 游戏模式的按钮 / 改默认模式
#[test]
fn 改默认模式不动玩家() {
    let mut ui = Ui::new(SURVIVAL, CREATIVE, true);
    ui.enter();
    ui.click(DEFAULT_MODE);
    ui.click(DEFAULT_MODE);
    assert_eq!(ui.label(DEFAULT_MODE), default_is("spectator"));
    ui.click(APPLY);
    assert_eq!(ui.modes(), (SPECTATOR, CREATIVE));
}

// world-options / 游戏模式的按钮 / 改个人模式
#[test]
fn 改个人模式不动世界() {
    let mut ui = Ui::world(true);
    // 需求正文：按生存、创造、旁观的次序换
    for id in [PERSONAL_MODE, DEFAULT_MODE] {
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push(ui.label(id).rsplit('.').next().unwrap().to_string());
            ui.click(id);
        }
        assert_eq!(seen, ["survival", "creative", "spectator", "survival"], "{id}");
        ui.shift_click(id);
    }
    assert!(!ui.active(APPLY), "前提：都回到了原来的值");
    ui.click(PERSONAL_MODE);
    ui.click(APPLY);
    assert_eq!(ui.modes(), (SURVIVAL, CREATIVE));
}

// world-options / 游戏模式的按钮 / 一起改
#[test]
fn 打开允许命令的同时改个人模式() {
    let mut ui = Ui::world(false);
    ui.click(PERSONAL_MODE);
    assert!(!ui.active(PERSONAL_MODE) && !ui.active(DEFAULT_MODE), "没打开时两个按钮是灰的");
    assert_eq!(ui.label(PERSONAL_MODE), personal_is("survival"), "灰的点了没反应");
    ui.click(ALLOW);
    ui.click(PERSONAL_MODE);
    ui.click(APPLY);
    assert_eq!((ui.c.game.allow_commands, ui.modes()), (true, (SURVIVAL, CREATIVE)));
}

// ---------------- 难度锁 ----------------

/// 没锁的世界里点了锁、点了「应用更改」，弹窗开着。
fn popup() -> Ui {
    let mut ui = Ui::world(true);
    ui.click(LOCK);
    ui.click(APPLY);
    assert!(ui.m.page() == Page::LockDifficulty, "改了锁应先弹窗问");
    ui
}

// world-options / 难度锁 / 锁上
#[test]
fn 锁上难度() {
    let mut ui = Ui::world(false);
    ui.click(DIFFICULTY);
    ui.click(LOCK);
    ui.click(APPLY);
    assert!(ui.m.page() == Page::LockDifficulty, "应先弹窗问");
    assert!(ui.all().iter().any(|w| w.label == "LOCK options.difficulty.hard?"), "问的是要锁成的难度");
    assert_eq!((ui.c.game.lv.difficulty, ui.c.game.lv.difficulty_locked), (Difficulty::Normal, false), "没点「是」时什么都没改");
    ui.click("LockYes");
    assert_eq!((ui.c.game.lv.difficulty, ui.c.game.lv.difficulty_locked), (Difficulty::Hard, true));
    assert!(ui.m.page() == Page::Pause, "应回到暂停菜单");
    ui.enter();
    for id in [DIFFICULTY, LOCK] {
        assert!(!ui.active(id), "{id} 应点不了");
        ui.click(id);
    }
    assert_eq!(ui.label(DIFFICULTY), difficulty_is("hard"));
    assert!(!ui.active(APPLY), "点了灰的，没有改动");
}

// world-options / 难度锁 / 弹窗里点否（按 Esc 一样）
#[test]
fn 弹窗里点否() {
    for esc in [false, true] {
        let mut ui = popup();
        if esc { ui.esc() } else { ui.click(BACK) }
        assert!(ui.m.page() == Page::World, "esc={esc}：应回到世界选项");
        assert!(!ui.c.game.lv.difficulty_locked && ui.applied == 0, "esc={esc}：没有锁上");
        // 只改了锁，「应用更改」能点说明锁的按钮还是锁着的样子；再点一次锁就没有改动了
        assert!(ui.active(APPLY), "esc={esc}");
        ui.click(LOCK);
        assert!(!ui.active(APPLY), "esc={esc}：锁点回没锁的样子，就没有改动了");
    }
}

// world-options / 难度锁 / 锁了以后用命令改
#[test]
fn 锁了以后命令照样能改() {
    let mut ui = popup();
    ui.click("LockYes");
    assert!(ui.c.game.lv.difficulty_locked, "前提：锁上了");
    // 需求正文：改难度的请求不理
    let _ = ui.c.game.act(Action::ChangeDifficulty { difficulty: Difficulty::Easy }, &mut ui.w);
    assert_eq!(ui.c.game.lv.difficulty, Difficulty::Normal);
    ui.say("/difficulty peaceful");
    assert_eq!((ui.c.game.lv.difficulty, ui.c.game.lv.difficulty_locked), (Difficulty::Peaceful, true));
}

// world-options / 难度锁 / 随存档
#[test]
fn 难度锁随存档() {
    let mut rig = Rig::new("world-options-lock");
    let mut ui = Ui::new(SURVIVAL, SURVIVAL, false);
    // 第二个世界是对照：弹窗里点了「否」再取消
    for (name, yes) in [("rmc-test-locked", true), ("rmc-test-free", false)] {
        ui.drive(rig.open(name, true), |ui| {
            ui.enter();
            ui.click(LOCK);
            ui.click(APPLY);
            ui.click(if yes { "LockYes" } else { BACK });
            if !yes { ui.click(BACK) }
            assert_eq!(ui.c.game.lv.difficulty_locked, yes);
        });
        rig.close();
        ui.drive(rig.open(name, false), |ui| {
            assert_eq!(ui.c.game.lv.difficulty_locked, yes, "{name}：再打开以后");
            ui.enter();
            assert_eq!(ui.active(DIFFICULTY), !yes, "{name}：难度按钮");
            ui.click(BACK);
        });
        rig.close();
    }
}

// world-options / 难度锁 / （补充）锁着时的提示
#[test]
fn 锁着时难度按钮有提示() {
    let tip = "options.worldOptions.difficulty.disabled.locked.tooltip";
    for locked in [false, true] {
        let mut ui = Ui::new(SURVIVAL, SURVIVAL, true);
        ui.c.game.lv.difficulty_locked = locked;
        ui.enter();
        let w = ui.find(DIFFICULTY);
        assert_eq!((w.active, w.tip.as_deref() == Some(tip)), (!locked, locked), "locked={locked}：{:?}", w.tip);
        assert_eq!(ui.active(LOCK), !locked, "locked={locked}：锁的按钮");
    }
}

// world-options / 难度锁 / （补充）弹窗挡住下面那一页
#[test]
fn 弹窗开着时点不到下面() {
    let mut ui = popup();
    let below = ui.m.test_center(&mut ui.g, &ui.o, ALLOW);
    let was: Vec<TestWidget> = ui.all();
    ui.g.mouse = below;
    ui.press_here(false);
    assert!(ui.m.page() == Page::LockDifficulty, "弹窗还开着");
    assert_eq!(ui.all(), was, "什么都没变");
    ui.click(BACK);
    assert_eq!(ui.label(ALLOW), "selectWorld.allowCommands: ON");
    // 对照：没有弹窗时，同一个位置点得到
    ui.g.mouse = below;
    ui.press_here(false);
    assert_eq!(ui.label(ALLOW), "selectWorld.allowCommands: OFF");
}

// world-options / 难度锁 / （补充）弹窗里的 Tab
#[test]
fn 弹窗里_tab_只走两个按钮() {
    // 按几次 Tab（负数是 Shift+Tab）以后回车点到的是不是「是」
    for (n, yes) in [(1, true), (2, false), (3, true), (4, false), (-1, false), (-2, true), (-3, false)] {
        let mut ui = popup();
        for _ in 0..i32::abs(n) {
            ui.key(KeyCode::Tab, None, n < 0, false);
        }
        ui.key(KeyCode::Enter, None, false, false);
        assert_eq!(ui.c.game.lv.difficulty_locked, yes, "Tab {n} 次");
        assert!(ui.m.page() == if yes { Page::Pause } else { Page::World }, "Tab {n} 次：到了 {:?}", ui.m.page());
    }
}

// ---------------- 游戏规则页 ----------------

// world-options / 游戏规则页 / 改两条
#[test]
fn 改两条规则() {
    let mut ui = Ui::rules();
    let mut want = ui.c.game.lv.game_rules.clone();
    assert!(!want.on(Rule::KEEP_INVENTORY) && want.get(Rule::RANDOM_TICK_SPEED) == 3, "前提：都是默认值");
    ui.click(&toggle(Rule::KEEP_INVENTORY));
    assert_eq!(ui.label(&toggle(Rule::KEEP_INVENTORY)), "ON");
    ui.write(&field(Rule::RANDOM_TICK_SPEED), "7");
    assert_eq!(ui.c.game.lv.game_rules, want, "没点完成时世界没变");
    ui.click(DONE);
    want.set(Rule::KEEP_INVENTORY, 1);
    want.set(Rule::RANDOM_TICK_SPEED, 7);
    assert_eq!(ui.c.game.lv.game_rules, want, "只有这两条变了");
    let mut chat = ui.chat();
    chat.sort();
    assert_eq!(chat, ["SET keep_inventory=true", "SET random_tick_speed=7"]);
    assert!(ui.m.page() == Page::World, "应回到世界选项");
}

// world-options / 游戏规则页 / 写错
#[test]
fn 写错时变红() {
    const RED: u32 = 0xFFFF_0000;
    let mut ui = Ui::rules();
    let id = field(Rule::MAX_SNOW_ACCUMULATION_HEIGHT);
    ui.aim(&id);
    assert!(ui.drawn(RED) == 0 && ui.active(DONE), "前提：没写错时没有红字，「完成」能点");
    for bad in ["9", "-1", "x", ""] {
        ui.write(&id, bad);
        assert_eq!(ui.drawn(RED) > 0, !bad.is_empty(), "写着「{bad}」时的红字");
        assert!(!ui.active(DONE), "写着「{bad}」时「完成」点不了");
        ui.click(DONE);
        assert!(ui.m.page() == Page::GameRules, "灰的点了没反应");
        ui.write(&id, "8");
        assert!(ui.drawn(RED) == 0 && ui.active(DONE), "从「{bad}」改成 8 以后恢复");
    }
    ui.click(DONE);
    assert_eq!(ui.sent, [vec![(Rule::MAX_SNOW_ACCUMULATION_HEIGHT, 8)]]);
}

// world-options / 游戏规则页 / 搜索
#[test]
fn 搜索不分大小写() {
    let mut ui = Ui::rules();
    assert!(ui.listed().len() > 2, "前提：没搜索时有很多条");
    ui.write(SEARCH, "KEEP_INV");
    assert_eq!(ui.listed(), ["#gamerule.category.minecraft.player", "keep_inventory"]);
}

// world-options / 游戏规则页 / 不允许命令
#[test]
fn 不允许命令时规则页打不开() {
    let mut ui = Ui::world(false);
    for step in ["刚打开", "点开了允许命令，没有应用"] {
        let w = ui.find(RULES);
        assert!(!w.active, "{step}：应是灰的");
        assert_eq!(w.tip.as_deref(), Some("editGamerule.inGame.disabled.tooltip"), "{step}");
        ui.click(RULES);
        assert!(ui.m.page() == Page::World, "{step}：点了没反应");
        ui.click(ALLOW);
    }
    // 对照：应用以后再打开就能点，也没有这个提示
    ui.click(ALLOW);
    ui.click(APPLY);
    ui.enter();
    let w = ui.find(RULES);
    assert!(w.active && w.tip.is_none(), "{:?}", w.tip);
    // 需求正文：看的是现在的权限，在页面上关掉、没有应用时还能点
    ui.click(ALLOW);
    assert!(ui.active(RULES));
}

// world-options / 游戏规则页 / （补充）全部规则，按语言键的次序
#[test]
fn 列出全部规则() {
    let mut ui = Ui::rules();
    let got = ui.listed();
    let mut rules: Vec<(String, String, Rule)> = Rule::all().map(|r| (format!("gamerule.category.minecraft.{}", r.category()), format!("gamerule.minecraft.{}", r.def().id), r)).collect();
    rules.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let mut want = Vec::new();
    let mut last = String::new();
    for (category, _, r) in rules {
        if category != last {
            want.push(format!("#{}", ui.g.tr(&category)));
            last = category;
        }
        want.push(r.def().id.to_string());
    }
    assert_eq!(got, want);
    assert_eq!(got.iter().filter(|s| !s.starts_with('#')).count(), Rule::all().count(), "一条不少");
    // 译名是 zz 开头的「聊天」照样在最前面：按键排，不按译名
    let heads: Vec<&str> = got.iter().filter_map(|s| s.strip_prefix('#')).collect();
    let key = |c: &str| format!("gamerule.category.minecraft.{c}");
    assert_eq!(heads, ["zz聊天类", &key("drops"), &key("misc"), &key("mobs"), &key("player"), "刷怪类", &key("updates")]);
    // 布尔写着开关，整数框里是现在的值
    for r in Rule::all() {
        let v = if r.def().kind == Kind::Bool { ui.label(&toggle(r)) } else { ui.typed(&field(r)) };
        let want = match r.def().kind {
            Kind::Bool => ["OFF", "ON"][r.def().default as usize].to_string(),
            Kind::Int(..) => r.def().default.to_string(),
        };
        assert_eq!(v, want, "{}", r.def().id);
    }
}

// world-options / 游戏规则页 / （补充）悬停提示
#[test]
fn 提示里有名字说明默认值() {
    let mut ui = Ui::rules();
    let tip = ui.find(&toggle(Rule::PVP)).tip.expect("应有提示");
    let lines: Vec<&str> = tip.split('\n').collect();
    let [name, text @ .., default] = &lines[..] else { panic!("提示应有好几行：{tip:?}") };
    assert_eq!((*name, *default), ("§epvp", "§7DEFAULT true"));
    assert!(text.len() > 1, "说明应折行：{text:?}");
    assert_eq!(text.join(" "), PVP_TEXT);
    for l in text {
        assert!(ui.g.text_width(l) <= 150.0, "一行不超过 150 宽：{l}");
    }
    // 没有说明的只有名字和默认值；整数规则也有
    let tip = ui.find(&field(Rule::RANDOM_TICK_SPEED)).tip;
    assert_eq!(tip.as_deref(), Some("§erandom_tick_speed\n§7DEFAULT 3"));
}

// world-options / 游戏规则页 / （补充）写错以后改搜索
//
// 原版就这样：搜索会重新建一遍框，写错的那个框没有了，再也改不对，「完成」一直灰（`AbstractGameRulesScreen.invalidEntries`）。
#[test]
fn 写错以后改搜索就一直灰() {
    for wrong in [false, true] {
        let mut ui = Ui::rules();
        let id = field(Rule::MAX_SNOW_ACCUMULATION_HEIGHT);
        ui.write(&id, if wrong { "9" } else { "5" });
        ui.write(SEARCH, "snow");
        assert_eq!(ui.typed(&id), if wrong { "1" } else { "5" }, "wrong={wrong}：框里是最后一次写对的值");
        assert_eq!(ui.active(DONE), !wrong, "wrong={wrong}：改了搜索以后");
        ui.write(&id, "8");
        ui.write(SEARCH, "");
        assert_eq!(ui.active(DONE), !wrong, "wrong={wrong}：改对、清掉搜索以后");
    }
}

// world-options / 游戏规则页 / （补充）按译名、类别名、说明搜索
#[test]
fn 搜索译名类别说明() {
    let mut ui = Ui::rules();
    let player = "#gamerule.category.minecraft.player";
    ui.write(SEARCH, "不掉落");
    assert_eq!(ui.listed(), [player, "keep_inventory"], "译名");
    ui.write(SEARCH, "TRIDENTS");
    assert_eq!(ui.listed(), [player, "pvp"], "说明");
    ui.write(SEARCH, "刷怪类");
    assert_eq!(ui.listed(), ["#刷怪类", "spawn_mobs", "spawn_monsters", "spawn_patrols", "spawn_phantoms", "spawn_wandering_traders", "spawn_wardens"], "类别名");
    ui.write(SEARCH, "没有这样的规则");
    assert!(ui.listed().is_empty(), "都不合时一条不剩，标题也没有");
    // 搜索时改的，清掉搜索以后还在
    ui.write(SEARCH, "不掉落");
    ui.click(&toggle(Rule::KEEP_INVENTORY));
    ui.write(SEARCH, "");
    assert_eq!(ui.label(&toggle(Rule::KEEP_INVENTORY)), "ON");
}

// world-options / 游戏规则页 / （补充）没改动时按完成
#[test]
fn 没改动时完成不交规则() {
    for change in [false, true] {
        let mut ui = Ui::rules();
        // 改了又改回去的不算改动
        ui.write(&field(Rule::RANDOM_TICK_SPEED), "7");
        ui.write(&field(Rule::RANDOM_TICK_SPEED), "3");
        if change { ui.click(&toggle(Rule::PVP)) }
        ui.click(DONE);
        assert!(ui.m.page() == Page::World);
        assert_eq!(ui.sent, if change { vec![vec![(Rule::PVP, 0)]] } else { vec![] }, "change={change}");
        assert_eq!(ui.chat().len(), change as usize, "change={change}：聊天栏");
    }
}

// ---------------- 丢弃规则改动要确认 ----------------

/// 规则页上把 `keep_inventory` 点成开，再按 Esc 或「取消」，确认页开着。
fn discarding(esc: bool) -> Ui {
    let mut ui = Ui::rules();
    ui.click(&toggle(Rule::KEEP_INVENTORY));
    if esc { ui.esc() } else { ui.click(BACK) }
    assert!(ui.m.page() == Page::DiscardRules, "esc={esc}：有改动应先问");
    assert!(ui.all().iter().any(|w| w.label == "editGamerule.inGame.discardChanges.title"), "esc={esc}：问的是要不要丢掉改动");
    ui
}

// world-options / 丢弃规则改动要确认 / 确认丢弃
#[test]
fn 确认丢弃() {
    for esc in [true, false] {
        let mut ui = discarding(esc);
        let was = ui.c.game.lv.game_rules.clone();
        ui.click("DiscardYes");
        assert!(ui.m.page() == Page::World, "esc={esc}：应回到世界选项");
        assert_eq!(ui.c.game.lv.game_rules, was, "esc={esc}：规则没变");
        assert!(ui.sent.is_empty() && ui.chat().is_empty(), "esc={esc}：聊天栏没有新的行");
        ui.click(RULES);
        assert_eq!(ui.label(&toggle(Rule::KEEP_INVENTORY)), "OFF", "esc={esc}：再打开是原来的值");
    }
}

// world-options / 丢弃规则改动要确认 / 接着改
#[test]
fn 接着改() {
    for esc in [true, false] {
        let mut ui = discarding(true);
        if esc { ui.esc() } else { ui.click(BACK) }
        assert!(ui.m.page() == Page::GameRules, "esc={esc}：应回到游戏规则页");
        assert_eq!(ui.label(&toggle(Rule::KEEP_INVENTORY)), "ON", "esc={esc}");
        // 改动还在：点完成照样交
        ui.click(DONE);
        assert!(ui.c.game.lv.game_rules.on(Rule::KEEP_INVENTORY), "esc={esc}");
    }
}

// world-options / 丢弃规则改动要确认 / 改回去了
#[test]
fn 改回去了不用问() {
    let mut ui = Ui::rules();
    ui.click(&toggle(Rule::KEEP_INVENTORY));
    ui.click(&toggle(Rule::KEEP_INVENTORY));
    ui.esc();
    assert!(ui.m.page() == Page::World);
    assert!(ui.sent.is_empty());
}

// ---------------- 限制页 ----------------

// world-options / 限制页 / 单人
#[test]
fn 限制页四项都允许() {
    let mut ui = Ui::world(false);
    ui.click(LIMITS);
    assert!(ui.m.page() == Page::Restrictions);
    let rows: Vec<String> = ui.all().into_iter().map(|w| w.label).filter(|l| l.contains(".permission.")).collect();
    let want = ["send_messages", "send_commands", "receive_system_messages", "receive_player_messages"].map(|k| format!("restrictions_screen.permission.{k}.allowed"));
    assert_eq!(rows, want);
    // 绿字：一个字两个三角形，六个顶点
    let letters: usize = want.iter().map(|s| s.chars().count()).sum();
    assert_eq!(ui.drawn(0xFF55_FF55), letters * 6, "四行都是绿的");
}

// ---------------- 昼夜 ----------------

// world-options / 世界选项页 / （补充）昼夜两条滑条还在，马上生效
#[test]
fn 昼夜滑条马上生效() {
    let mut ui = Ui::world(false);
    for i in 0..2 {
        let id = format!("Opt(DaySpeed({i}))");
        ui.aim(&id);
        let (r, y) = (ui.find(&id).r, ui.g.mouse.1);
        let was = ui.o.day_speed;
        ui.changed.clear();
        ui.before();
        ui.m.mouse_down(&mut ui.g, &mut ui.o, 0, false);
        ui.after();
        ui.changed.clear();
        ui.g.mouse = (r[0] + r[2] + 50.0, y);
        ui.before();
        ui.m.mouse_move(&mut ui.g, &mut ui.o, 0.0);
        ui.after();
        // 还没松手
        assert_eq!(ui.changed, [Opt::DaySpeed(i)], "拖一下就交出去");
        let mut want = was;
        want[i] = 400;
        assert_eq!(ui.o.day_speed, want, "拖到最右是最大值，另一条不动");
        ui.before();
        ui.m.mouse_up();
        ui.after();
    }
    assert!(!ui.active(APPLY), "昼夜不算攒着的改动");
}

// ---------------- 语言文件改名 ----------------

const OLD_LANG: &str = r#"{
    "gamerule.keepInventory": "死亡不掉落",
    "x.gone": "该去掉的",
    "x.new": "旧键不存在，这个也去掉",
    "x.keep": "不相干的"
}"#;

const DEPRECATED: &str = r#"{
    "removed": ["x.gone"],
    "renamed": { "gamerule.keepInventory": "gamerule.minecraft.keep_inventory", "x.old": "x.new" }
}"#;

// world-options / 改过名的译文 / 规则的译名（连需求正文：去掉的键、旧键不存在时、没有这个文件时）
#[test]
fn 语言文件的旧键改名() {
    let lang = ("assets/minecraft/lang/en_us.json", OLD_LANG);
    let (g, _tmp) = gui(&[lang, ("assets/minecraft/lang/deprecated.json", DEPRECATED)]);
    assert_eq!(g.tr("gamerule.minecraft.keep_inventory"), "死亡不掉落");
    for k in ["gamerule.keepInventory", "x.gone", "x.old", "x.new"] {
        assert_eq!(g.tr(k), k, "{k} 应没有了");
    }
    assert_eq!(g.tr("x.keep"), "不相干的");

    // 对照：jar 里没有 deprecated.json 时都照旧
    let (g, _tmp) = gui(&[lang]);
    assert_eq!(g.tr("gamerule.keepInventory"), "死亡不掉落");
    assert_eq!(g.tr("x.gone"), "该去掉的");
    assert_eq!(g.tr("x.new"), "旧键不存在，这个也去掉");
    assert_eq!(g.tr("gamerule.minecraft.keep_inventory"), "gamerule.minecraft.keep_inventory");
}

// ---------------- 窗口大小 ----------------

// world-options / 世界选项页 / （补充）小窗口里按钮都在屏幕里
#[test]
fn 按钮都在屏幕里() {
    for (w, h) in [(320, 240), (1280, 720)] {
        let mut ui = Ui::new(SURVIVAL, SURVIVAL, true);
        ui.g.resize(w, h);
        #[track_caller]
        fn inside(ui: &mut Ui, ids: &[&str]) {
            let (page, size) = (ui.m.page(), ui.g.size);
            for id in ids {
                let r = ui.find(id).r;
                assert!(r[0] >= 0.0 && r[1] >= 0.0 && r[0] + r[2] <= size.0 && r[1] + r[3] <= size.1, "{page:?} 的 {id} 在 {r:?}，屏幕是 {size:?}");
            }
        }
        ui.enter();
        inside(&mut ui, &[APPLY, BACK]);
        ui.click(LIMITS);
        inside(&mut ui, &[BACK]);
        ui.click(BACK);
        ui.click(RULES);
        inside(&mut ui, &[DONE, BACK, SEARCH]);
        ui.click(&toggle(Rule::KEEP_INVENTORY));
        ui.click(BACK);
        inside(&mut ui, &["DiscardYes", BACK]);
        ui.click("DiscardYes");
        ui.click(LOCK);
        ui.click(APPLY);
        inside(&mut ui, &["LockYes", BACK]);
        ui.click("LockYes");
        assert!(ui.c.game.lv.difficulty_locked, "{w}×{h}：一路点得到");
    }
}
