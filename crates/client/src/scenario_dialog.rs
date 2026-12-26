//! 场景测试：能力 `commands-display`（openspec 变更 commands-display）「对话框界面」里界面的部分，不开窗口、不用显卡。
//! 命令和解析在 `crates/game/tests/scenario/commands_dialog.rs`，这里不重复。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写；规格场景之外的写「能力 / 需求 / （补充）……」。
//!
//! 约定：
//! - 期望值照原版 26.3 的 `client/gui/screens/dialog`、`server/dialog`、`ClientPacketListener.sendUnattendedCommand`、`PauseScreen`；
//! - 对话框用 `/dialog show` 的写法读进来，交给 [`Menu::show_dialog`]；鼠标、键盘走真实的 `mouse_down`、`mouse_up`、`mouse_move`、`wheel`、`key`；
//! - 菜单交出来的事照 main.rs 的 `menu_cmd` 办（[`Ui::after`]），办了什么按次序记在 [`Ui::did`] 里；
//! - 界面大小是 640×360。字来自假的原版 jar 里的语言表（[`LANG`]），表里没有的显示语言键本身；
//! - 打开网址的确认页不点"是"：那会真的打开浏览器。

use crate::camera::Controller;
use crate::gui::Gui;
use crate::gui::menu::{Cmd, Menu, Page, TestWidget};
use crate::options::Options;
use crate::save::testkit::temp_root;
use crate::testkit::Flat;
use ::game::command::RED;
use glam::DVec3;
use sim::commands::Commands;
use sim::commands::dialog::Dialog;
use sim::hooks::command::PermissionLevel;
use sim::hooks::{Env, build};
use sim::player::GameMode;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use winit::keyboard::KeyCode;

// ---------------- 辅助 ----------------

/// 假的原版 jar 里的语言表，字是测试自己定的。
const LANG: &str = r#"{
    "options.generic_value": "%s: %s",
    "multiplayer.confirm_command.parse_errors": "BROKEN %s",
    "multiplayer.confirm_command.permissions_required": "ELEVATED %s",
    "multiplayer.confirm_command.signature_required": "SIGNED %s",
    "gui.waitingForResponse.button.inactive": "WAIT %s"
}"#;

const INFO: &str = "DialogInfo";
const YES: &str = "Answer(Yes)";
const NO: &str = "Answer(No)";
const COPY: &str = "Answer(Copy)";
const WAITED: &str = "Waited";
const RUN_COMMAND: &str = "multiplayer.confirm_command.run_command";
const SUGGEST_COMMAND: &str = "multiplayer.confirm_command.suggest_command";

/// 第 `i` 个按钮：先是正文下面的，再是页脚的。
fn button(i: usize) -> String {
    format!("Dialog({i})")
}

/// 第 `i` 个输入：单行文字框以外的。
fn input(i: usize) -> String {
    format!("DialogInput({i})")
}

/// 第 `i` 个输入：单行文字框。
fn field(i: usize) -> String {
    format!("Field(Dialog({i}))")
}

/// 第 `i` 段正文的字。
fn text(i: usize) -> String {
    format!("DialogText({i})")
}

/// 假翻译。
fn tr(key: &str, args: &[String]) -> String {
    format!("{key}({})", args.join(","))
}

/// 临时目录，丢掉时删除。
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 只有语言表的假原版 jar 开出来的 `Gui`，语言是 en_us。
fn gui() -> (Gui, Temp) {
    let tmp = Temp(temp_root("dialog-jar"));
    let p = tmp.0.join("client.jar");
    let mut z = zip::ZipWriter::new(fs::File::create(&p).expect("建假的原版 jar"));
    let opt = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    z.start_file("assets/minecraft/lang/en_us.json", opt).expect("写 zip 条目");
    z.write_all(LANG.as_bytes()).expect("写 zip 条目");
    z.finish().expect("写完 zip");
    let jar = assets::Jar::open(&p).unwrap_or_else(|e| panic!("打不开假的原版 jar：{}", e.0));
    (Gui::new(Some(jar), None, "en_us"), tmp)
}

/// 菜单交出来、办掉了的事。点击声、存设置不记。
#[derive(Clone, Debug, PartialEq)]
enum Did {
    /// 查一行命令放不放心。
    Check(String),
    Run(String),
    /// 打开聊天框填上字。
    Suggest(String),
    Copy(String),
    /// 用浏览器打开。
    OpenUrl(String),
    /// 回游戏。
    Resume,
    /// 回标题画面。
    Quit,
}

fn check(s: &str) -> Did {
    Did::Check(s.into())
}

fn run(s: &str) -> Did {
    Did::Run(s.into())
}

fn copy(s: &str) -> Did {
    Did::Copy(s.into())
}

struct Ui {
    g: Gui,
    o: Options,
    m: Menu,
    c: Controller,
    w: Flat,
    did: Vec<Did>,
    /// 执行命令得到的几行（文字、颜色）。
    chat: Vec<(String, u32)>,
    /// 放假 jar 的目录。字段按次序丢掉：`g` 先关 jar，再删目录。
    _tmp: Temp,
}

impl Ui {
    /// 生存世界，允不允许命令是 `allow`；数据包里有这些文件：(`data/` 下的路径, 内容)。没有开着的界面。
    fn build(allow: bool, files: &[(&str, &str)]) -> Self {
        let (mut g, tmp) = gui();
        g.max_scale = 2;
        g.resize(1280, 720);
        assert_eq!(g.size, (640.0, 360.0), "前提：界面大小");
        assert_eq!(g.tr("gui.waitingForResponse.button.inactive"), "WAIT %s", "前提：用上了假 jar 里的语言表");
        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        c.game.lv.set_hooks(Arc::new(build(&[], &Env::default()).expect("没有模组的事件总线应建得起来")));
        c.game.allow_commands = allow;
        if !files.is_empty() {
            let dir = Temp(temp_root("dialog-packs"));
            let pack = dir.0.join("a");
            for (path, content) in files {
                let f = pack.join("data").join(path);
                fs::create_dir_all(f.parent().expect("有上级目录")).expect("建不了目录");
                fs::write(f, content).expect("写不了文件");
            }
            fs::write(pack.join("pack.mcmeta"), r#"{"pack":{"description":"","min_format":121,"max_format":121}}"#).expect("写不了 pack.mcmeta");
            c.game.cmd.engine = Commands::new(Some(dir.0.clone()), &c.game.lv.hooks);
        }
        let mut m = Menu::in_game();
        m.library = c.game.cmd.engine.dialogs().clone();
        Self { g, o: Options::default(), m, c, w: Flat::default(), did: Vec::new(), chat: Vec::new(), _tmp: tmp }
    }

    /// 允许命令的世界，从游戏里打开了这个对话框。
    #[track_caller]
    fn open(what: &str) -> Self {
        let mut ui = Self::build(true, &[]);
        ui.show(what);
        ui
    }

    /// 开着暂停菜单。
    fn pause(files: &[(&str, &str)]) -> Self {
        let mut ui = Self::build(true, files);
        let library = ui.m.library.clone();
        ui.m = Menu::pause();
        ui.m.library = library;
        ui
    }

    /// 读一个对话框：id 或者内容。
    #[track_caller]
    fn read(&mut self, what: &str) -> Arc<Dialog> {
        let out = self.c.game.execute(&format!("dialog show @s {what}"), PermissionLevel::Gamemasters, &mut self.w);
        assert!(out.error.is_none(), "前提：{what} 应读得懂：{:?}", out.error);
        self.c.game.cmd.dialogs.pop().flatten().unwrap_or_else(|| panic!("前提：{what} 应打开一个对话框"))
    }

    /// 命令打开对话框；不管现在开着什么。
    #[track_caller]
    fn push(&mut self, what: &str) {
        let d = self.read(what);
        self.m.show_dialog(&mut self.g, d);
    }

    /// 同上，打开以后最上面应是对话框。
    #[track_caller]
    fn show(&mut self, what: &str) {
        self.push(what);
        assert_eq!(self.m.page(), Page::Dialog, "对话框应打开：{what}");
    }

    /// 处理输入前：同 `menu_input` 开头。
    fn before(&mut self) {
        self.m.world = Some(self.c.game.world_options());
    }

    /// 处理输入后：照 `menu_input`、`menu_cmd` 把菜单要做的事办了，办一件可能又添几件。
    fn after(&mut self) {
        while !self.m.cmds.is_empty() {
            for c in std::mem::take(&mut self.m.cmds) {
                match c {
                    Cmd::Check { line, after } => {
                        let why = self.c.game.check_command(&line);
                        self.did.push(Did::Check(line.clone()));
                        self.m.command_checked(line, after, why);
                    }
                    Cmd::Run(line) => {
                        let lines = self.c.game.command(&format!("/{line}"), &mut self.w, &tr);
                        self.chat.extend(lines);
                        self.did.push(Did::Run(line));
                    }
                    Cmd::Suggest(s) => self.did.push(Did::Suggest(s)),
                    Cmd::Copy(s) => self.did.push(Did::Copy(s)),
                    Cmd::OpenUrl(s) => self.did.push(Did::OpenUrl(s)),
                    Cmd::Resume => self.did.push(Did::Resume),
                    Cmd::QuitToTitle => self.did.push(Did::Quit),
                    _ => {}
                }
            }
        }
    }

    /// 办过的事，取走。
    fn done(&mut self) -> Vec<Did> {
        std::mem::take(&mut self.did)
    }

    fn all(&mut self) -> Vec<TestWidget> {
        self.before();
        self.m.test_detail(&mut self.g, &self.o)
    }

    fn get(&mut self, id: &str) -> Option<TestWidget> {
        self.all().into_iter().find(|w| w.id == id)
    }

    #[track_caller]
    fn find(&mut self, id: &str) -> TestWidget {
        let ids: Vec<String> = self.all().into_iter().map(|w| w.id).collect();
        self.get(id).unwrap_or_else(|| panic!("这一页没有 {id}：{ids:?}"))
    }

    #[track_caller]
    fn label(&mut self, id: &str) -> String {
        self.find(id).label
    }

    /// 屏幕上有没有写着这些字的控件。
    fn has(&mut self, label: &str) -> bool {
        self.all().iter().any(|w| w.label == label)
    }

    /// 控件的中心现在在屏幕上哪里，算上滚动。
    #[track_caller]
    fn center(&mut self, id: &str) -> (f32, f32) {
        self.find(id);
        self.m.test_center(&mut self.g, &self.o, id)
    }

    fn point(&mut self, p: (f32, f32)) {
        self.all();
        self.g.mouse = p;
        self.m.mouse_move(&mut self.g, &mut self.o, 0.0);
    }

    fn down(&mut self, shift: bool) {
        self.before();
        self.m.mouse_down(&mut self.g, &mut self.o, 0, shift);
        self.after();
    }

    fn up(&mut self) {
        self.before();
        self.m.mouse_up();
        self.after();
    }

    /// 鼠标移到这里，按下、松开左键。
    fn press_at(&mut self, p: (f32, f32), shift: bool) {
        self.point(p);
        self.down(shift);
        self.up();
    }

    #[track_caller]
    fn click(&mut self, id: &str) {
        let p = self.center(id);
        self.press_at(p, false);
    }

    #[track_caller]
    fn shift_click(&mut self, id: &str) {
        let p = self.center(id);
        self.press_at(p, true);
    }

    /// `id` 那段字里 `word` 的中间在哪（没滚动时）：框里留 4 像素边，一行 9 像素，每行居中。
    #[track_caller]
    fn word(&mut self, id: &str, word: &str) -> (f32, f32) {
        let w = self.find(id);
        let found = w.label.lines().enumerate().find_map(|(i, l)| l.find(word).map(|at| (i, at, l.to_string())));
        let (row, at, line) = found.unwrap_or_else(|| panic!("{id} 里没有“{word}”：{:?}", w.label));
        let (full, before, own) = (self.g.text_width(&line), self.g.text_width(&line[..at]), self.g.text_width(word));
        let x = w.r[0] + (w.r[2] / 2.0).floor() - (full / 2.0).floor() + before + own / 2.0;
        (x, w.r[1] + 4.0 + row as f32 * 9.0 + 4.0)
    }

    #[track_caller]
    fn click_word(&mut self, id: &str, word: &str) {
        let p = self.word(id, word);
        self.press_at(p, false);
    }

    /// 滑条上 0 到 1 的位置在屏幕上哪里（`AbstractSliderButton.setValueFromMouse` 反过来）。
    #[track_caller]
    fn knob(&mut self, id: &str, at: f32) -> (f32, f32) {
        let r = self.find(id).r;
        (r[0] + 4.0 + at * (r[2] - 8.0), self.center(id).1)
    }

    /// 滑条拨到 `at`，返回上面的字。
    #[track_caller]
    fn slide(&mut self, id: &str, at: f32) -> String {
        let p = self.knob(id, at);
        self.press_at(p, false);
        self.label(id)
    }

    fn wheel(&mut self, dy: f32) {
        self.before();
        self.m.wheel(dy);
        self.after();
    }

    fn key_with(&mut self, code: KeyCode, text: Option<&str>, ctrl: bool, clip: Option<&str>) {
        self.before();
        self.m.key(&mut self.g, &mut self.o, code, text, false, ctrl, false, &mut || clip.map(str::to_string));
        self.after();
    }

    fn key(&mut self, code: KeyCode) {
        self.key_with(code, None, false, None);
    }

    fn esc(&mut self) {
        self.key(KeyCode::Escape);
    }

    /// 往选中的框里打字：英文、数字一个键一个字，别的从输入法来（同 `menu_input`）。
    fn type_in(&mut self, s: &str) {
        if s.is_ascii() {
            for c in s.chars() {
                self.key_with(KeyCode::KeyB, Some(c.encode_utf8(&mut [0; 4])), false, None);
            }
        } else if !self.m.ime_area(&mut self.g, s) {
            self.m.ime(s);
        }
    }

    /// 点进框里，全选，换成 `s`。
    #[track_caller]
    fn write(&mut self, id: &str, s: &str) {
        self.click(id);
        self.key_with(KeyCode::KeyA, None, true, None);
        self.key(KeyCode::Backspace);
        self.type_in(s);
    }

    fn ticks(&mut self, n: usize) {
        (0..n).for_each(|_| self.m.tick());
    }

    /// [`form`] 里的按钮按下以后代进命令的是什么。没有 probe 这条命令，会弹确认页，按 Esc 回来。
    #[track_caller]
    fn probe(&mut self) -> String {
        self.did.clear();
        self.click(&button(0));
        let did = self.done();
        let [Did::Check(line)] = &did[..] else { panic!("按钮应只要求查一行命令：{did:?}") };
        assert_eq!(self.m.page(), Page::DialogAsk, "前提：写错的命令先问");
        self.esc();
        assert_eq!(self.m.page(), Page::Dialog, "前提：不执行就回到对话框");
        line.strip_prefix("probe ").unwrap_or_else(|| panic!("命令不对：{line}")).to_string()
    }

    /// 物品栏里有几个石头。
    fn stones(&self) -> u32 {
        self.c.game.inv.items.iter().flatten().filter(|s| s.name() == "stone").map(|s| u32::from(s.count)).sum()
    }

    /// 对话框都关了，回到游戏。
    #[track_caller]
    fn in_game(&self, what: &str) {
        assert!(self.m.closed(), "{what}：应回到游戏，现在是 {:?}", self.m.page());
    }
}

/// 一个 `notice`，多写这几个键。
fn notice(more: &str) -> String {
    format!("{{type:notice,title:t,{more}}}")
}

/// 一个 `notice`，按钮的动作是这个，再多写几个键（开头带逗号）。
fn with_action(action: &str, more: &str) -> String {
    notice(&format!("action:{{label:go,action:{action}}}{more}"))
}

/// 按下以后留着的对话框要写的键：会暂停的不能是 `none`。
const STAY: &str = ",pause:0b,after_action:none";
const WAIT: &str = ",after_action:wait_for_response";

/// 带这些输入的 `notice`，按钮把 `template` 接在 `probe ` 后面当命令，见 [`Ui::probe`]。
fn form(inputs: &str, template: &str) -> String {
    with_action(&format!("{{type:\"dynamic/run_command\",template:\"probe {template}\"}}"), &format!(",inputs:[{inputs}]"))
}

/// 复制 `s` 的动作：不用查命令，做没做一看就知道。
fn copies(s: &str) -> String {
    format!("{{type:copy_to_clipboard,value:\"{s}\"}}")
}

// ---------------- 五种对话框 ----------------

// commands-display / 对话框界面 / （补充）notice：标题、默认的"确定"，按下就关
#[test]
fn notice_has_a_title_and_an_ok_button() {
    let mut ui = Ui::open("{type:notice,title:\"你好\"}");
    assert!(ui.has("你好"), "应写着标题");
    let ok = ui.find(&button(0));
    assert_eq!(ok.label, "gui.ok");
    // 页脚高 33，按钮居中
    assert_eq!(ok.r, [245.0, 333.0, 150.0, 20.0]);
    ui.click(&button(0));
    assert_eq!(ui.done(), [Did::Resume], "没有动作的按钮只是关掉");
    ui.in_game("按了确定");
}

// commands-display / 对话框界面 / （补充）confirmation：两个按钮并排在页脚，隔 8 像素
#[test]
fn confirmation_puts_both_buttons_in_the_footer() {
    let what = format!("{{type:confirmation,title:t,yes:{{label:y,width:100,tooltip:\"提示\",action:{}}},no:{{label:n,width:60,action:{}}}}}", copies("yes"), copies("no"));
    let mut ui = Ui::open(&what);
    let (yes, no) = (ui.find(&button(0)), ui.find(&button(1)));
    assert_eq!((yes.label.as_str(), yes.r), ("y", [236.0, 333.0, 100.0, 20.0]));
    assert_eq!((no.label.as_str(), no.r), ("n", [344.0, 333.0, 60.0, 20.0]));
    assert_eq!((yes.tip.as_deref(), no.tip), (Some("提示"), None));
    ui.click(&button(0));
    assert_eq!(ui.done(), [copy("yes"), Did::Resume]);
    let mut ui = Ui::open(&what);
    ui.click(&button(1));
    assert_eq!(ui.done(), [copy("no"), Did::Resume]);
}

// commands-display / 对话框界面 / （补充）multi_action：默认两列，排不满的一行居中（`packControlsIntoColumns`）
#[test]
fn multi_action_lays_out_columns() {
    let what = |more: &str| format!("{{type:multi_action,title:t,actions:[{{label:a}},{{label:b}},{{label:c}}]{more}}}");
    let spots = |more: &str| {
        let mut ui = Ui::open(&what(more));
        [0, 1, 2].map(|i| ui.find(&button(i)).r).map(|r| [r[0], r[1]])
    };
    assert_eq!(spots(""), [[169.0, 63.0], [321.0, 63.0], [245.0, 85.0]], "不写是两列");
    assert_eq!(spots(",columns:1"), [[245.0, 63.0], [245.0, 85.0], [245.0, 107.0]]);
    assert_eq!(spots(",columns:3"), [[93.0, 63.0], [245.0, 63.0], [397.0, 63.0]]);
    // 退出按钮另放在页脚；不写就没有
    let mut ui = Ui::open(&what(&format!(",exit_action:{{label:bye,action:{}}}", copies("bye"))));
    let exit = ui.find(&button(3));
    assert_eq!((exit.label.as_str(), exit.r), ("bye", [245.0, 333.0, 150.0, 20.0]));
    ui.click(&button(3));
    assert_eq!(ui.done(), [copy("bye"), Did::Resume]);
    assert_eq!(Ui::open(&what("")).get(&button(3)), None, "没写退出按钮");
}

// commands-display / 对话框界面 / （补充）dialog_list：按钮叫 external_title，没有就叫 title；宽和列数照写的；有退出按钮
#[test]
fn dialog_list_opens_the_listed_dialogs() {
    let what = "{type:dialog_list,title:list,button_width:100,columns:1,dialogs:[{type:notice,title:a,external_title:\"甲\"},{type:notice,title:b}],exit_action:{label:bye,width:80}}";
    let mut ui = Ui::open(what);
    let got: Vec<(String, [f32; 4])> = [0, 1, 2].map(|i| ui.find(&button(i))).map(|w| (w.label, w.r)).into();
    let want = [("甲", [270.0, 63.0, 100.0, 20.0]), ("b", [270.0, 85.0, 100.0, 20.0]), ("bye", [280.0, 333.0, 80.0, 20.0])];
    assert_eq!(got, want.map(|(l, r)| (l.to_string(), r)));
    ui.click(&button(0));
    assert_eq!(ui.m.page(), Page::Dialog);
    assert!(ui.has("a") && !ui.has("list"), "应换成列表里的那个");
    assert_eq!(ui.done(), [], "换对话框时不回游戏");
    // 列表的上一个界面就是新对话框的上一个界面（`existingDialog.previousScreen()`）
    ui.esc();
    assert_eq!(ui.done(), [Did::Resume]);
    ui.in_game("关掉从列表里打开的");
    let mut ui = Ui::open(what);
    ui.click(&button(2));
    assert_eq!(ui.done(), [Did::Resume]);
}

// commands-display / 对话框界面 / （补充）dialog_list：不写列数、按钮宽时是两列、宽 150
#[test]
fn dialog_list_defaults() {
    let mut ui = Ui::open("{type:dialog_list,title:list,dialogs:[{type:notice,title:a},{type:notice,title:b}]}");
    assert_eq!([0, 1].map(|i| ui.find(&button(i)).r), [[169.0, 63.0, 150.0, 20.0], [321.0, 63.0, 150.0, 20.0]]);
    assert_eq!(ui.get(&button(2)), None, "没写退出按钮");
}

// commands-display / 对话框界面 / （补充）server_links：单人没有服务器给的链接，只有退出按钮
#[test]
fn server_links_without_links_has_only_the_exit_button() {
    let mut ui = Ui::open(&format!("{{type:server_links,title:links,exit_action:{{label:bye,action:{}}}}}", copies("bye")));
    assert!(ui.has("links"));
    assert_eq!((ui.label(&button(0)).as_str(), ui.get(&button(1))), ("bye", None));
    ui.click(&button(0));
    assert_eq!(ui.done(), [copy("bye"), Did::Resume]);
}

// ---------------- 命令 ----------------

// commands-display / 对话框界面 / 带输入的命令
#[test]
fn template_command_takes_the_typed_text() {
    let what = |cmd: &str| with_action(&format!("{{type:\"dynamic/run_command\",template:\"{cmd} $(who)\"}}"), ",inputs:[{key:who,label:\"谁\",type:text}]");
    // `help` 谁都能用，也不用签名：直接执行
    let mut ui = Ui::open(&what("help"));
    ui.write(&field(0), "list");
    ui.click(&button(0));
    assert_eq!(ui.done(), [check("help list"), run("help list"), Did::Resume]);
    assert!(!ui.chat.is_empty() && ui.chat.iter().all(|l| l.1 != RED), "命令应执行成功：{:?}", ui.chat);
    ui.in_game("执行了命令");
    // `say` 要以玩家的名义说话，原版先问，再放进聊天框（`openSignedCommandSendConfirmationWindow`）
    let mut ui = Ui::open(&what("say"));
    ui.write(&field(0), "甲");
    ui.click(&button(0));
    assert_eq!(ui.done(), [check("say 甲")]);
    assert!(ui.has("SIGNED say 甲"), "应写明是哪条命令");
    ui.click(YES);
    assert_eq!(ui.done()[..1], [Did::Suggest("/say 甲".into())]);
    ui.in_game("放进聊天框以后");
}

// commands-display / 对话框界面 / 权限不够
#[test]
fn command_without_permission_asks_then_fails() {
    let mut ui = Ui::build(false, &[]);
    ui.show(&with_action("{type:run_command,command:\"give @s stone\"}", ""));
    ui.click(&button(0));
    assert_eq!(ui.done(), [check("give @s stone")], "没答应之前不执行");
    assert_eq!(ui.m.page(), Page::DialogAsk);
    // 玩家用不了的命令解析不过（`verifyCommand` 先按现在的权限解析）
    assert!(ui.has("multiplayer.confirm_command.title") && ui.has("BROKEN give @s stone"));
    assert_eq!((ui.label(YES).as_str(), ui.label(NO).as_str()), (RUN_COMMAND, "gui.back"));
    ui.click(YES);
    assert_eq!(ui.done()[..1], [run("give @s stone")]);
    assert!(!ui.chat.is_empty() && ui.chat.iter().all(|l| l.1 == RED), "命令应报错：{:?}", ui.chat);
    assert_eq!(ui.stones(), 0, "什么也没改");
    ui.in_game("执行了命令");
}

// commands-display / 对话框界面 / 要权限的命令先问
#[test]
fn elevated_command_asks_first() {
    let mut ui = Ui::open(&with_action("{type:run_command,command:\"/give @s stone 3\"}", ""));
    for back in ["按钮", "Esc"] {
        ui.click(&button(0));
        assert_eq!(ui.done(), [check("give @s stone 3")], "先问，不执行；命令不带斜杠");
        assert!(ui.has("ELEVATED give @s stone 3"));
        assert_eq!((ui.label(YES).as_str(), ui.label(NO).as_str()), (RUN_COMMAND, "gui.back"));
        if back == "Esc" { ui.esc() } else { ui.click(NO) }
        assert_eq!((ui.m.page(), ui.done(), ui.stones()), (Page::Dialog, vec![], 0), "{back}：选返回回到对话框，什么也没执行");
        assert!(ui.has("t"), "{back}：还是原来那个对话框");
    }
    ui.click(&button(0));
    ui.click(YES);
    assert_eq!(ui.done(), [check("give @s stone 3"), run("give @s stone 3"), Did::Resume]);
    assert_eq!(ui.stones(), 3);
    ui.in_game("执行了命令");
}

// commands-display / 对话框界面 / （补充）写错的命令先问；答应以后照 after_action 走
#[test]
fn broken_command_asks_then_follows_after_action() {
    for (more, page) in [(STAY, Page::Dialog), (WAIT, Page::Waiting(0))] {
        let mut ui = Ui::open(&with_action("{type:run_command,command:\"nonsense 1\"}", more));
        ui.click(&button(0));
        assert!(ui.has("BROKEN nonsense 1"), "{more}");
        ui.click(YES);
        assert_eq!(ui.done(), [check("nonsense 1"), run("nonsense 1")], "{more}");
        assert_eq!(ui.m.page(), page, "{more}");
    }
}

// commands-display / 对话框界面 / （补充）要签名的命令：答应以后回游戏的放进聊天框，回别的界面的复制下来
#[test]
fn signed_command_is_suggested_or_copied() {
    // 没有命令权限也能用 `/me`
    let mut ui = Ui::build(false, &[]);
    ui.show(&with_action("{type:run_command,command:\"me hi\"}", ""));
    ui.click(&button(0));
    assert!(ui.has("SIGNED me hi"));
    assert_eq!((ui.label(YES).as_str(), ui.label(NO).as_str()), (SUGGEST_COMMAND, "gui.back"));
    ui.click(YES);
    assert_eq!(ui.done()[..2], [check("me hi"), Did::Suggest("/me hi".into())]);

    for (more, page) in [(STAY, Page::Dialog), (WAIT, Page::Waiting(0)), ("", Page::Pause)] {
        let mut ui = Ui::pause(&[]);
        ui.show(&with_action("{type:run_command,command:\"me hi\"}", more));
        ui.click(&button(0));
        assert_eq!(ui.label(YES), "chat.copy", "{page:?}");
        ui.click(YES);
        assert_eq!(ui.done(), [check("me hi"), copy("/me hi")], "{page:?}");
        assert_eq!(ui.m.page(), page);
    }
}

// commands-display / 对话框界面 / （补充）命令开头的斜杠只去掉一个（`Commands.trimOptionalPrefix`）
#[test]
fn only_one_leading_slash_is_trimmed() {
    for (cmd, line) in [("help", "help"), ("/help", "help"), ("//help", "/help")] {
        let mut ui = Ui::open(&with_action(&format!("{{type:run_command,command:\"{cmd}\"}}"), ""));
        ui.click(&button(0));
        assert_eq!(ui.done()[..1], [check(line)], "{cmd}");
    }
}

// ---------------- after_action ----------------

// commands-display / 对话框界面 / 不关
#[test]
fn after_action_none_keeps_the_dialog_open() {
    let what = format!("{{type:multi_action,title:t,actions:[{{label:a}},{{label:b,action:{{type:run_command,command:help}}}},{{label:c,action:{}}}],inputs:[{{key:k,label:l,type:boolean}}]{STAY}}}", copies("c"));
    let mut ui = Ui::open(&what);
    ui.click(&input(0));
    for (i, did) in [(0, vec![]), (1, vec![check("help"), run("help")]), (2, vec![copy("c")]), (2, vec![copy("c")])] {
        ui.click(&button(i));
        assert_eq!((ui.done(), ui.m.page()), (did, Page::Dialog), "第 {i} 个按钮");
    }
    assert_eq!(ui.m.depth(), 1, "还是同一个，没有再叠一层");
}

// commands-display / 对话框界面 / （补充）wait_for_response：一秒后倒数，五秒后才能返回（`WaitingForResponseScreen`）
#[test]
fn wait_for_response_unlocks_after_five_seconds() {
    let waiting = || {
        let mut ui = Ui::open(&with_action("{type:run_command,command:help}", WAIT));
        ui.click(&button(0));
        assert_eq!(ui.done(), [check("help"), run("help")], "执行了命令，没回游戏");
        assert!(ui.has("gui.waitingForResponse.title"));
        ui
    };
    let mut ui = waiting();
    let mut at = 0;
    for (tick, label) in [(20, None), (21, Some("WAIT 4")), (40, Some("WAIT 4")), (41, Some("WAIT 3")), (61, Some("WAIT 2")), (81, Some("WAIT 1")), (100, Some("WAIT 1"))] {
        ui.ticks(tick - at);
        at = tick;
        let b = ui.get(WAITED);
        assert_eq!(b.as_ref().map(|b| (b.label.as_str(), b.active)), label.map(|l| (l, false)), "第 {tick} 刻");
        if b.is_some() {
            ui.click(WAITED);
        }
        ui.esc();
        assert!(matches!(ui.m.page(), Page::Waiting(_)) && ui.done().is_empty(), "第 {tick} 刻还不能返回");
    }
    ui.ticks(1);
    let b = ui.find(WAITED);
    assert_eq!((b.label.as_str(), b.active), ("gui.back", true));
    ui.click(WAITED);
    assert_eq!(ui.done(), [Did::Resume]);
    ui.in_game("点了返回");
    let mut ui = waiting();
    ui.ticks(500);
    ui.esc();
    assert_eq!(ui.done(), [Did::Resume], "等久了也还能按 Esc 返回");
}

// commands-display / 对话框界面 / （补充）等回应时来了新的对话框就换成它；关掉对话框的命令管不着等回应的界面
#[test]
fn new_dialog_replaces_the_waiting_screen() {
    let mut ui = Ui::pause(&[]);
    ui.show(&notice("after_action:wait_for_response"));
    ui.click(&button(0));
    ui.m.clear_dialog();
    assert_eq!(ui.m.page(), Page::Waiting(0), "`clearDialog` 只关对话框");
    ui.show("{type:notice,title:next}");
    assert!(ui.has("next"));
    ui.esc();
    assert_eq!((ui.m.page(), ui.done()), (Page::Pause, vec![]), "底下不该还有等回应的界面");
}

// ---------------- Esc ----------------

// commands-display / 对话框界面 / 按 Esc
#[test]
fn escape_runs_the_exit_action() {
    let act = copies("exit");
    for what in [
        with_action(&act, ""),
        format!("{{type:confirmation,title:t,yes:{{label:y,action:{}}},no:{{label:n,action:{act}}}}}", copies("yes")),
        format!("{{type:multi_action,title:t,actions:[{{label:a,action:{}}}],exit_action:{{label:x,action:{act}}}}}", copies("a")),
        format!("{{type:dialog_list,title:t,dialogs:[],exit_action:{{label:x,action:{act}}}}}"),
        format!("{{type:server_links,title:t,exit_action:{{label:x,action:{act}}}}}"),
    ] {
        let mut ui = Ui::open(&what);
        ui.esc();
        assert_eq!(ui.done(), [copy("exit"), Did::Resume], "{what}");
        ui.in_game(&what);
    }
}

// commands-display / 对话框界面 / 按 Esc（没有退出动作就只是关掉）
#[test]
fn escape_without_an_exit_action_just_closes() {
    for what in [
        "{type:notice,title:t}".to_string(),
        format!("{{type:confirmation,title:t,yes:{{label:y,action:{}}},no:{{label:n}}}}", copies("yes")),
        format!("{{type:multi_action,title:t,actions:[{{label:a,action:{}}}]}}", copies("a")),
        "{type:dialog_list,title:t,dialogs:[{type:notice,title:a}]}".to_string(),
    ] {
        let mut ui = Ui::open(&what);
        ui.esc();
        assert_eq!(ui.done(), [Did::Resume], "{what}");
        ui.in_game(&what);
    }
}

// commands-display / 对话框界面 / 按 Esc（`can_close_with_escape` 是 false）
#[test]
fn escape_does_nothing_when_disabled() {
    let mut ui = Ui::open(&with_action(&copies("exit"), ",can_close_with_escape:0b"));
    ui.esc();
    assert_eq!((ui.m.page(), ui.done()), (Page::Dialog, vec![]));
    ui.click(&button(0));
    assert_eq!(ui.done(), [copy("exit"), Did::Resume], "按钮照样能关");
}

// commands-display / 对话框界面 / 按 Esc（边界：总是关掉，不看 after_action；`DialogScreen.onClose`）
#[test]
fn escape_closes_whatever_after_action_says() {
    for more in [STAY, WAIT] {
        let mut ui = Ui::open(&with_action(&copies("exit"), more));
        ui.esc();
        assert_eq!(ui.done(), [copy("exit"), Did::Resume], "{more}");
        ui.in_game(more);
    }
}

// commands-display / 对话框界面 / 按 Esc（边界：退出动作里的命令也代入输入的值，也要先问）
#[test]
fn escape_fills_in_the_inputs() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:text}", "$(x)"));
    ui.write(&field(0), "甲");
    ui.esc();
    assert_eq!((ui.done(), ui.m.page()), (vec![check("probe 甲")], Page::DialogAsk));
    ui.esc();
    assert_eq!(ui.m.page(), Page::Dialog, "在确认页按 Esc 是不执行");
}

// ---------------- 别的动作 ----------------

// commands-display / 对话框界面 / （补充）open_url 先问，答应了才打开；怎么答都去 after_action 说的地方
#[test]
fn open_url_asks_first() {
    let url = "https://example.com/a";
    let action = format!("{{type:open_url,url:\"{url}\"}}");
    for (more, page, end) in [("", None, vec![Did::Resume]), (STAY, Some(Page::Dialog), vec![])] {
        for (answer, first) in [(NO, None), (COPY, Some(copy(url))), (YES, Some(Did::OpenUrl(url.into())))] {
            let mut ui = Ui::open(&with_action(&action, more));
            ui.click(&button(0));
            assert_eq!((ui.m.page(), ui.done()), (Page::DialogAsk, vec![]), "先问，不打开");
            for label in ["chat.link.confirm", url, "chat.link.warning"] {
                assert!(ui.has(label), "确认页应写着 {label}");
            }
            assert_eq!([YES, COPY, NO].map(|id| ui.label(id)), ["gui.yes", "chat.copy", "gui.no"]);
            ui.click(answer);
            let want: Vec<Did> = first.into_iter().chain(end.clone()).collect();
            assert_eq!(ui.done(), want, "{answer} {more}");
            match page {
                Some(p) => assert_eq!(ui.m.page(), p, "{answer}"),
                None => ui.in_game(answer),
            }
        }
    }
}

// commands-display / 对话框界面 / （补充）copy_to_clipboard
#[test]
fn copy_to_clipboard_copies_and_closes() {
    let mut ui = Ui::open(&with_action(&copies("甲 乙"), ""));
    ui.click(&button(0));
    assert_eq!(ui.done(), [copy("甲 乙"), Did::Resume]);
    ui.in_game("复制以后");
}

// commands-display / 对话框界面 / （补充）suggest_command、翻页、自定义动作在单人里没有别的效果，只照 after_action 走
#[test]
fn actions_without_effect_still_follow_after_action() {
    for action in ["{type:suggest_command,command:\"say hi\"}", "{type:change_page,page:2}", "{type:custom,id:\"rmc:x\"}", "{type:\"dynamic/custom\",id:\"rmc:x\"}"] {
        let mut ui = Ui::open(&with_action(action, ""));
        ui.click(&button(0));
        assert_eq!(ui.done(), [Did::Resume], "{action}");
        ui.in_game(action);
        let mut ui = Ui::open(&with_action(action, STAY));
        ui.click(&button(0));
        assert_eq!((ui.m.page(), ui.done()), (Page::Dialog, vec![]), "{action}");
    }
}

// commands-display / 对话框界面 / （补充）show_dialog：换掉现在的，不管 after_action 是什么；按名字和写在里面的都行
#[test]
fn show_dialog_action_replaces_the_current_one() {
    let files = [("rmc/dialog/b.json", r#"{"type":"notice","title":"b"}"#)];
    for target in ["\"rmc:b\"", "{type:notice,title:b}"] {
        for more in ["", STAY, WAIT] {
            let mut ui = Ui::pause(&files);
            ui.show(&with_action(&format!("{{type:show_dialog,dialog:{target}}}"), more));
            ui.click(&button(0));
            assert_eq!(ui.m.page(), Page::Dialog, "{target} {more}");
            assert!(ui.has("b") && !ui.has("t"), "{target} {more}：应换成 b");
            ui.esc();
            assert_eq!((ui.m.page(), ui.done()), (Page::Pause, vec![]), "{target} {more}：底下是打开第一个之前的界面");
        }
    }
}

// ---------------- 叠页、关掉、提醒 ----------------

// commands-display / 对话框界面 / （补充）在别的界面上打开对话框，关掉以后回到那个界面
#[test]
fn dialog_returns_to_the_screen_below() {
    let mut ui = Ui::pause(&[]);
    ui.click("Open(Options)");
    assert_eq!(ui.m.page(), Page::Options, "前提：进了选项页");
    ui.show("{type:notice,title:a}");
    ui.show("{type:notice,title:b}");
    assert!(ui.has("b") && !ui.has("a"));
    ui.click(&button(0));
    assert_eq!((ui.m.page(), ui.m.depth()), (Page::Options, 2), "第二个换掉第一个，不是叠在上面");
    assert_eq!(ui.done(), [], "底下还有界面，不回游戏");
}

// commands-display / 对话框界面 / （补充）确认页开着时来了对话框：叠在确认页上，关掉以后接着问
#[test]
fn dialog_over_a_confirm_screen_keeps_the_question() {
    let mut ui = Ui::open(&with_action("{type:run_command,command:\"give @s stone\"}", ""));
    ui.click(&button(0));
    ui.show("{type:notice,title:next}");
    ui.esc();
    assert!(ui.m.page() == Page::DialogAsk && ui.has("ELEVATED give @s stone"));
    ui.m.clear_dialog();
    assert_eq!(ui.m.page(), Page::DialogAsk, "`clearDialog` 不管确认页");
    ui.done();
    ui.click(YES);
    assert_eq!(ui.done(), [run("give @s stone"), Did::Resume]);
}

// commands-display / 对话框命令 / 关掉
#[test]
fn clear_closes_the_dialog() {
    let mut ui = Ui::open(&with_action(&copies("exit"), ",can_close_with_escape:0b"));
    ui.m.clear_dialog();
    ui.after();
    ui.in_game("清掉以后");
    assert_eq!(ui.done(), [], "不执行退出动作");
    let mut ui = Ui::pause(&[]);
    ui.show("{type:notice,title:a}");
    ui.m.clear_dialog();
    assert_eq!(ui.m.page(), Page::Pause);
    ui.m.clear_dialog();
    assert_eq!(ui.m.page(), Page::Pause, "没有对话框时不关别的界面");
}

// commands-display / 对话框界面 / （补充）标题旁边的提醒按钮（`DialogScreen.WarningScreen`）
#[test]
fn warning_button_offers_to_leave() {
    let mut ui = Ui::open(&with_action(&copies("exit"), ",can_close_with_escape:0b"));
    assert_eq!(ui.find(INFO).tip.as_deref(), Some("menu.custom_screen_info.tooltip"));
    for back in ["按钮", "Esc"] {
        ui.click(INFO);
        assert_eq!(ui.m.page(), Page::DialogWarning);
        assert!(ui.has("menu.custom_screen_info.title") && ui.has("menu.custom_screen_info.contents"));
        assert_eq!((ui.label(YES).as_str(), ui.label(NO).as_str()), ("menu.returnToMenu", "gui.back"));
        if back == "Esc" { ui.esc() } else { ui.click(NO) }
        assert_eq!((ui.m.page(), ui.done()), (Page::Dialog, vec![]), "{back}：回到对话框");
    }
    ui.click(INFO);
    ui.click(YES);
    assert_eq!(ui.done(), [Did::Quit], "Esc 关不掉的对话框也能这样离开");
}

// commands-display / 对话框界面 / （补充）提醒开着时，打开、关掉的是它底下的对话框
#[test]
fn show_and_clear_act_under_the_warning() {
    let mut ui = Ui::open("{type:notice,title:a}");
    ui.click(INFO);
    ui.push("{type:notice,title:b}");
    assert_eq!(ui.m.page(), Page::DialogWarning, "提醒还在最上面");
    ui.click(NO);
    assert!(ui.m.page() == Page::Dialog && ui.has("b"));
    ui.click(INFO);
    ui.m.clear_dialog();
    assert_eq!(ui.m.page(), Page::DialogWarning, "提醒还在");
    ui.click(NO);
    assert_eq!(ui.done(), [Did::Resume], "底下的都关了，a 也不该还在");
    ui.in_game("提醒关掉以后");
}

// ---------------- 输入 ----------------

// commands-display / 对话框界面 / 开关的值
#[test]
fn checkbox_uses_its_own_words() {
    for (more, off, on) in [(",on_true:yes,on_false:no", "no", "yes"), ("", "false", "true")] {
        let mut ui = Ui::open(&form(&format!("{{key:x,label:\"开关\",type:boolean{more}}}"), "$(x)"));
        assert_eq!(ui.label(&input(0)), "开关");
        assert_eq!(ui.probe(), off, "不写 initial 是关着的");
        ui.click(&input(0));
        assert_eq!(ui.probe(), on);
        ui.click(&input(0));
        assert_eq!(ui.probe(), off);
    }
    let mut ui = Ui::open(&form("{key:x,label:l,type:boolean,initial:1b,on_true:yes}", "$(x)"));
    assert_eq!(ui.probe(), "yes");
}

// commands-display / 对话框界面 / （补充）单选：从 initial 开始，点一下换下一个，按着 Shift 换上一个，转圈
#[test]
fn single_option_cycles_from_the_initial_one() {
    let opts = r#"type:single_option,options:["a",{id:b,display:"乙",initial:1b},"c"]"#;
    let mut ui = Ui::open(&form(&format!("{{key:x,label:\"模式\",{opts}}}"), "$(x)"));
    assert_eq!(ui.find(&input(0)).r[2..], [200.0, 20.0]);
    assert_eq!((ui.label(&input(0)).as_str(), ui.probe().as_str()), ("模式: 乙", "b"), "写的是 display，代进去的是 id");
    for (label, id) in [("模式: c", "c"), ("模式: a", "a")] {
        ui.click(&input(0));
        assert_eq!((ui.label(&input(0)).as_str(), ui.probe().as_str()), (label, id));
    }
    ui.shift_click(&input(0));
    assert_eq!(ui.probe(), "c");
    // 不写标签的只写值；没写 initial 从第一个开始
    let mut ui = Ui::open(&form("{key:x,label:\"模式\",label_visible:0b,width:80,type:single_option,options:[one,two]}", "$(x)"));
    let w = ui.find(&input(0));
    assert_eq!((w.label.as_str(), w.r[2]), ("one", 80.0));
    assert_eq!(ui.probe(), "one");
}

// commands-display / 对话框界面 / （补充）数值：从 initial 起按 step 走，不出范围；整数不带小数点
#[test]
fn number_range_steps_from_the_initial_value() {
    let mut ui = Ui::open(&form("{key:x,label:\"音量\",type:number_range,start:0,end:10,initial:5,step:2,width:108}", "$(x)"));
    assert_eq!((ui.label(&input(0)).as_str(), ui.probe().as_str()), ("音量: 5", "5"));
    for (at, v) in [(0.0, "1"), (0.62, "7"), (1.0, "9"), (0.45, "5")] {
        assert_eq!(ui.slide(&input(0), at), format!("音量: {v}"), "拨到 {at}");
        assert_eq!(ui.probe(), v, "拨到 {at}");
    }
}

// commands-display / 对话框界面 / （补充）数值：不写 step 是连续的，不写 initial 在正中间；start 可以比 end 大
#[test]
fn number_range_without_step_is_continuous() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:number_range,start:0,end:1,width:108}", "$(x)"));
    assert_eq!(ui.probe(), "0.5");
    ui.slide(&input(0), 0.25);
    assert_eq!(ui.probe(), "0.25");
    ui.slide(&input(0), 1.0);
    assert_eq!(ui.probe(), "1");
    let mut ui = Ui::open(&form("{key:x,label:l,type:number_range,start:10,end:0,width:108}", "$(x)"));
    for (at, v) in [(0.0, "10"), (0.25, "7.5"), (1.0, "0")] {
        ui.slide(&input(0), at);
        assert_eq!(ui.probe(), v, "拨到 {at}");
    }
}

// commands-display / 对话框界面 / （补充）数值上写的字照 label_format：第一个参数是标签，第二个是值
#[test]
fn number_range_label_format() {
    let mut ui = Ui::open(&form("{key:x,label:\"音量\",label_format:\"%2$s 是 %1$s\",type:number_range,start:0,end:10}", "$(x)"));
    assert_eq!(ui.label(&input(0)), "5 是 音量");
}

// commands-display / 对话框界面 / （补充）数值：按住拖，拖出去停在头上
#[test]
fn slider_follows_the_drag() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:number_range,start:0,end:100,step:1,width:108}", "$(x)"));
    let (from, to) = (ui.knob(&input(0), 0.1), ui.knob(&input(0), 0.8));
    ui.point(from);
    ui.down(false);
    assert_eq!(ui.label(&input(0)), "l: 10");
    ui.point(to);
    assert_eq!(ui.label(&input(0)), "l: 80");
    ui.point((639.0, 5.0));
    assert_eq!(ui.label(&input(0)), "l: 100");
    ui.up();
    ui.point(from);
    assert_eq!(ui.probe(), "100", "松手以后不再跟着走");
}

// commands-display / 对话框界面 / （补充）数值：鼠标点过的滑条马上能用左右键调，一下一个像素（`AbstractSliderButton.setFocused`、`keyPressed`）
#[test]
fn clicked_slider_takes_arrow_keys() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:number_range,start:0,end:100,step:1,width:108}", "$(x)"));
    assert_eq!(ui.slide(&input(0), 0.2), "l: 20");
    ui.key(KeyCode::ArrowRight);
    assert_eq!(ui.label(&input(0)), "l: 21");
    ui.key(KeyCode::ArrowLeft);
    ui.key(KeyCode::ArrowLeft);
    assert_eq!(ui.label(&input(0)), "l: 19");
}

// commands-display / 对话框界面 / （补充）单行文字：标签在上面，隔 4 像素；label_visible 是 false 就没有
#[test]
fn text_input_label_is_optional() {
    let mut ui = Ui::open(&form("{key:x,label:\"名字\",type:text}", "$(x)"));
    let label = ui.all().into_iter().find(|w| w.label == "名字").expect("应写着标签");
    assert_eq!(label.r[..2], [220.0, 63.0]);
    assert_eq!(ui.find(&field(0)).r, [220.0, 76.0, 200.0, 20.0]);
    let mut ui = Ui::open(&form("{key:x,label:\"名字\",label_visible:0b,width:100,type:text}", "$(x)"));
    assert!(!ui.has("名字"));
    assert_eq!(ui.find(&field(0)).r, [270.0, 63.0, 100.0, 20.0]);
}

// commands-display / 对话框界面 / （补充）单行文字：max_length，不写是 32；从 initial 开始；回到对话框时还在
#[test]
fn text_input_respects_max_length() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:text}", "$(x)"));
    assert_eq!(ui.probe(), "");
    ui.write(&field(0), &"x".repeat(40));
    assert_eq!(ui.probe(), "x".repeat(32));
    let mut ui = Ui::open(&form("{key:x,label:l,type:text,initial:ab,max_length:4}", "$(x)"));
    assert_eq!(ui.probe(), "ab");
    ui.click(&field(0));
    ui.key(KeyCode::End);
    ui.type_in("cde");
    assert_eq!(ui.probe(), "abcd");
    assert_eq!(ui.probe(), "abcd", "问过一次回来，写的字还在");
}

// commands-display / 对话框界面 / （补充）单行文字：max_length 数的是 UTF-16 单位，放不下半个字（`EditBox.insertText`）
#[test]
fn text_input_counts_utf16_units() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:text,max_length:3}", "$(x)"));
    ui.write(&field(0), "😀😀");
    assert_eq!(ui.probe(), "😀");
}

// commands-display / 对话框界面 / （补充）单行文字：粘贴进来的 § 和换行去掉（`StringUtil.filterText`）
#[test]
fn text_input_drops_disallowed_characters() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:text}", "$(x)"));
    ui.click(&field(0));
    ui.key_with(KeyCode::KeyV, None, true, Some("a§b\nc"));
    assert_eq!(ui.probe(), "abc");
}

// commands-display / 对话框界面 / （补充）代进命令的字转义引号和反斜杠（`StringTag.escapeWithoutQuotes`）
#[test]
fn text_is_escaped_in_the_command() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:text}", "$(x)"));
    ui.write(&field(0), r#"a"b'c\d"#);
    assert_eq!(ui.probe(), r#"a\"b\'c\\d"#);
}

// commands-display / 对话框界面 / （补充）多行文字：框的高，不写时按行数算，最高 512
#[test]
fn multiline_input_height() {
    for (more, h) in [("", 44.0), ("max_lines:2", 26.0), ("height:100", 100.0), ("max_lines:2,height:60", 60.0), ("max_lines:100", 512.0)] {
        let mut ui = Ui::open(&form(&format!("{{key:x,label:l,type:text,multiline:{{{more}}}}}"), "$(x)"));
        assert_eq!(ui.find(&input(0)).r[2..], [200.0, h], "{more}");
    }
}

// commands-display / 对话框界面 / （补充）多行文字：回车换行，代进命令写成 \n；行数、字数超了写不进
#[test]
fn multiline_input_respects_its_limits() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:text,initial:q,multiline:{max_lines:2}}", "$(x)"));
    assert_eq!(ui.probe(), "q");
    ui.write(&input(0), "a");
    ui.key(KeyCode::Enter);
    ui.type_in("b");
    ui.key(KeyCode::Enter);
    ui.type_in("甲");
    assert_eq!(ui.probe(), r"a\nb甲", "第三行写不进");
    let mut ui = Ui::open(&form("{key:x,label:l,type:text,max_length:3,multiline:{}}", "$(x)"));
    ui.write(&input(0), "abcd");
    assert_eq!(ui.probe(), "abc");
}

// commands-display / 对话框界面 / （补充）模板：没有的输入是空的，重名的后面的算，一个值能用几次
#[test]
fn template_values_by_key() {
    let mut ui = Ui::open(&form("{key:x,label:l,type:text,initial:one},{key:y,label:l,type:boolean},{key:x,label:l,type:text,initial:two}", "$(x)-$(y)-$(none)-$(x)"));
    assert_eq!(ui.probe(), "two-false--two");
}

// ---------------- 正文 ----------------

// commands-display / 对话框界面 / （补充）正文里可点的字：点到才做，做完照 after_action 走
#[test]
fn clickable_words_in_the_body() {
    let part = |action: &str| format!("[{{text:\"第一行\\n看 \"}},{{text:\"这里\",click_event:{action}}},{{text:\" 完\"}}]");
    let what = |action: &str, more: &str| notice(&format!("body:{{type:plain_message,contents:{}}}{more}", part(action)));
    let act = "{action:copy_to_clipboard,value:hit}";
    let mut ui = Ui::open(&what(act, STAY));
    let w = ui.find(&text(0));
    assert_eq!((w.label.as_str(), w.r), ("第一行\n看 这里 完", [220.0, 63.0, 200.0, 26.0]));
    for word in ["第一行", "看", "完"] {
        ui.click_word(&text(0), word);
        assert_eq!((ui.done(), ui.m.page()), (vec![], Page::Dialog), "“{word}”点了没反应");
    }
    ui.click_word(&text(0), "这里");
    assert_eq!((ui.done(), ui.m.page()), (vec![copy("hit")], Page::Dialog));
    let mut ui = Ui::open(&what(act, ""));
    ui.click_word(&text(0), "这里");
    assert_eq!(ui.done(), [copy("hit"), Did::Resume]);
    // 命令一样要先查
    let mut ui = Ui::open(&what("{action:run_command,command:\"/give @s stone\"}", ""));
    ui.click_word(&text(0), "这里");
    assert_eq!((ui.done(), ui.m.page()), (vec![check("give @s stone")], Page::DialogAsk));
}

// commands-display / 对话框界面 / （补充）正文里可点的字：选中那段字按回车、空格，做第一个（`FocusableTextWidget.keyPressed`）
#[test]
fn selected_body_text_runs_its_first_click_event() {
    let contents = "[{text:\"看 \"},{text:\"这里\",click_event:{action:copy_to_clipboard,value:first}},{text:\"那里\",click_event:{action:copy_to_clipboard,value:second}}]";
    for code in [KeyCode::Enter, KeyCode::Space] {
        let mut ui = Ui::open(&notice(&format!("body:{{type:plain_message,contents:{contents}}}")));
        ui.click_word(&text(0), "看");
        assert_eq!(ui.done(), [], "前提：点没有动作的字只是选中");
        ui.key(code);
        assert_eq!(ui.done(), [copy("first"), Did::Resume], "{code:?}");
    }
}

// commands-display / 对话框界面 / （补充）正文的物品：大小照写的，说明在右边隔 2 像素、上下居中，里面的字也能点；几样东西隔 10 像素
#[test]
fn item_body_with_a_description() {
    let what = "body:[{type:item,item:{id:stone},width:32,height:24,description:{contents:{text:\"说明\",click_event:{action:copy_to_clipboard,value:hit}},width:100}},{type:item,item:{id:stone}},{type:plain_message,contents:x,width:50}]";
    let mut ui = Ui::open(&notice(what));
    // 32 + 2 + 100 = 134 宽
    assert_eq!(ui.find("DialogItem(0)").r, [253.0, 63.0, 32.0, 24.0]);
    assert_eq!(ui.find(&text(0)).r, [287.0, 66.0, 100.0, 17.0]);
    assert_eq!(ui.find("DialogItem(1)").r, [312.0, 97.0, 16.0, 16.0], "不写大小是 16");
    assert_eq!(ui.find(&text(2)).r, [295.0, 123.0, 50.0, 17.0]);
    ui.click("DialogItem(0)");
    assert_eq!((ui.done(), ui.m.page()), (vec![], Page::Dialog), "点物品没反应");
    ui.click_word(&text(0), "说明");
    assert_eq!(ui.done(), [copy("hit"), Did::Resume]);
}

/// `n` 个按钮排一列，按下第 i 个复制 i。
fn tall(n: usize, more: &str) -> String {
    let actions: Vec<String> = (0..n).map(|i| format!("{{label:\"{i}\",action:{}}}", copies(&i.to_string()))).collect();
    format!("{{type:multi_action,title:t,columns:1,actions:[{}]{more}}}", actions.join(","))
}

// commands-display / 对话框界面 / （补充）内容放不下时能滚动，一格 10 像素；页脚不动，滚出去的点不着
#[test]
fn long_content_scrolls() {
    let mut ui = Ui::open(&tall(20, ",exit_action:{label:bye}"));
    // 页头、页脚各 33：内容从 33 到 327，全长 438
    assert_eq!((ui.center(&button(0)).1, ui.center(&button(19)).1), (43.0, 461.0));
    ui.point((320.0, 200.0));
    ui.wheel(-1.0);
    assert_eq!(ui.center(&button(0)).1, 33.0);
    (0..9).for_each(|_| ui.wheel(-1.0));
    // 第 4 个按钮的中心滚到了页头里
    let hidden = ui.center(&button(4));
    assert_eq!(hidden.1, 31.0);
    ui.press_at(hidden, false);
    assert_eq!((ui.done(), ui.m.page()), (vec![], Page::Dialog), "滚出去的点不着");
    (0..20).for_each(|_| ui.wheel(-1.0));
    assert_eq!((ui.center(&button(19)).1, ui.center(&button(20)).1), (317.0, 343.0), "滚到底为止，页脚不动");
    ui.click(&button(19));
    assert_eq!(ui.done(), [copy("19"), Did::Resume]);
    // 放得下的不滚
    let mut ui = Ui::open(&tall(3, ""));
    ui.point((320.0, 80.0));
    ui.wheel(-1.0);
    assert_eq!(ui.center(&button(0)).1, 73.0);
}

// commands-display / 对话框界面 / （补充）指着多行文字框滚滚轮，滚的是整页：外面的滚动框自己收下滚轮（`AbstractContainerWidget` 继承的 `AbstractScrollArea.mouseScrolled`）
#[test]
fn wheel_over_a_multiline_input_scrolls_the_page() {
    let area = "{key:x,label:l,type:text,initial:\"1\\n2\\n3\\n4\\n5\\n6\\n7\\n8\",multiline:{height:40}}";
    let mut ui = Ui::open(&tall(20, &format!(",inputs:[{area}]")));
    let top = ui.center(&input(0));
    ui.point((5.0, 200.0));
    ui.wheel(-1.0);
    let now = ui.center(&input(0));
    assert_eq!(now.1, top.1 - 10.0, "前提：整页放不下，能滚");
    ui.point(now);
    ui.wheel(1.0);
    assert_eq!(ui.center(&input(0)), top);
}

// ---------------- 暂停界面 ----------------

const ONE: [(&str, &str); 2] = [
    ("rmc/dialog/a.json", r#"{"type":"notice","title":"a","external_title":"甲"}"#),
    ("minecraft/tags/dialog/pause_screen_additions.json", r#"{"values":["rmc:a"]}"#),
];

// commands-display / 对话框界面 / （补充）暂停界面：标签里只有一个时按钮叫它的 external_title，单独一行；关掉回暂停界面
#[test]
fn pause_screen_offers_the_added_dialog() {
    let mut ui = Ui::pause(&ONE);
    let b = ui.find("PauseDialog");
    assert_eq!((b.label.as_str(), b.r), ("甲", [218.0, 164.0, 204.0, 20.0]));
    assert_eq!(b.tip.as_deref(), Some("menu.custom_options.tooltip"));
    // 多一行 24 像素，整个网格仍按 0.25 对齐：上面的上移 6，下面的下移 18
    assert_eq!(["Resume", "Open(Options)", "QuitToTitle"].map(|id| ui.find(id).r[1]), [92.0, 188.0, 212.0]);
    ui.click("PauseDialog");
    assert_eq!(ui.m.page(), Page::Dialog);
    assert!(ui.has("a"), "开着的写自己的标题");
    ui.esc();
    assert_eq!((ui.m.page(), ui.done()), (Page::Pause, vec![]));
}

// commands-display / 对话框界面 / （补充）暂停界面：标签里没有对话框时布局不变
#[test]
fn pause_screen_without_additions_is_unchanged() {
    // 没有数据包；有对话框、没有标签
    for n in [0, 1] {
        let mut ui = Ui::pause(&ONE[..n]);
        assert_eq!(ui.get("PauseDialog"), None);
        assert_eq!(["Resume", "Open(Options)", "QuitToTitle"].map(|id| ui.find(id).r[1]), [98.0, 170.0, 194.0]);
    }
}

// commands-display / 对话框界面 / （补充）暂停界面：标签里不止一个时用 `minecraft:custom_options`
#[test]
fn pause_screen_lists_several_additions() {
    let mut ui = Ui::pause(&[
        ONE[0],
        ("rmc/dialog/b.json", r#"{"type":"notice","title":"b"}"#),
        ("minecraft/tags/dialog/pause_screen_additions.json", r#"{"values":["rmc:a","rmc:b"]}"#),
        ("minecraft/dialog/custom_options.json", r##"{"type":"dialog_list","title":"all","external_title":"更多","dialogs":"#minecraft:pause_screen_additions"}"##),
    ]);
    assert_eq!(ui.label("PauseDialog"), "更多");
    ui.click("PauseDialog");
    assert_eq!([0, 1].map(|i| ui.label(&button(i))), ["甲", "b"]);
}
