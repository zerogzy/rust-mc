//! 场景测试：单人里对着 CC 电脑的界面打字、点鼠标、粘贴、按 Ctrl+T（`openspec/specs/net-computers/spec.md` 的「CC 电脑」）。
//!
//! 走 `App` 的同一条路：右键方块打开界面（`Controller::open`），键盘鼠标事件给 `CcPage::input`，每帧
//! `CcPage::frame` 加 `cc_send`；没有窗口，看的是界面要画的那块屏幕。联机的在 `scenario_net_computers.rs`。
//! Lua 跑在另一个线程里，屏幕上的字用有期限的循环等。ROM 编在程序里，不读本机的 jar。

use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use sim::player::GameMode;
use sim::uses::Menu;
use winit::keyboard::KeyCode;

use crate::camera::Controller;
use crate::gui::Gui;
use crate::guns::ui::{In, Out};
use crate::home::cc::CcPage;
use crate::interact::EditWorld;
use crate::scenario_net_screens::filled;
use crate::scenario_remote_world::{TempDir, nap};
use crate::testkit::Flat;

const AT: IVec3 = IVec3::new(0, 64, 2);

/// 命令行里打了 `type rom` 的样子。最后的 `/` 是 CraftOS 的补全提示（灰的），不是打进去的，回车不带它。
const TYPED: &str = "> type rom/";

/// 把收到的事件一行一个印出来的程序：`key 84 false`、`mouse_click 1 3 4`。
const EVENTS: &str = "print('go')
while true do
  local e = { os.pullEvent() }
  for i = 1, #e do e[i] = tostring(e[i]) end
  print(table.concat(e, ' '))
end
";

/// 开着电脑界面的单人玩家。
struct Rig {
    c: Controller,
    w: Flat,
    fx: crate::fx::Fx,
    g: Gui,
    page: CcPage,
    clipboard: Option<String>,
    /// 放在最后：电脑先关，再删它的文件。
    _dir: TempDir,
}

impl Rig {
    /// 右键 [`AT`] 的电脑打开界面，等它开好机。
    #[track_caller]
    fn open() -> Rig {
        let dir = TempDir::new();
        let own = dir.0.join("computer").join("0");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("events.lua"), EVENTS).unwrap();

        let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
        let (mut w, mut fx) = (Flat::default(), crate::fx::Fx::new(crate::sound::Sounds::without_device(None)));
        assert!(!c.remote(), "前提：单人");
        c.game.lv.cc_dir = Some(dir.0.clone());
        c.game.inv.items = [None; 36];
        let name = "system_computer[facing=north,state=off]";
        let id = world::id_of(name).unwrap();
        w.apply(&[(AT.to_array(), id)]);
        c.game.lv.restore(AT, sim::level::kind(id), filled(name, &[]));
        c.frame(0.05, &mut w, &mut fx);
        // 朝 +Z 往下看，对着那一格
        (c.game.player.y_rot, c.game.player.x_rot) = (0.0, 30.0);
        c.interact.press_use();
        c.frame(0.05, &mut w, &mut fx);
        let Some(Menu::Cc(at, id)) = c.open.take() else { panic!("右键没有打开电脑") };
        // `events.lua` 放在 0 号的盘里
        assert_eq!((at, id), (AT, 0));

        let mut g = Gui::new(None, None, "zh_cn");
        g.size = (427.0, 240.0);
        let page = CcPage::new(at, id, false, c.game.lv.cc_out(id));
        let mut r = Rig { c, w, fx, g, page, clipboard: None, _dir: dir };
        r.shows("开好机", |r| r.rows().iter().any(|l| l == ">"));
        r
    }

    /// `App` 的一帧，正好一刻。
    fn frame(&mut self) {
        self.c.frame(0.05, &mut self.w, &mut self.fx);
        self.page.frame(self.c.game.lv.cc_out(self.page.id), 0.05);
        crate::cc_send(&mut self.page, &mut self.c.game, &mut self.w);
    }

    /// 界面上的每一行，去掉行尾的空格。
    fn rows(&self) -> Vec<String> {
        let Some(o) = &self.page.out else { return Vec::new() };
        o.term.text.chunks(o.term.w).map(|r| String::from_utf8_lossy(r).trim_end().to_string()).collect()
    }

    fn on(&self) -> bool {
        self.page.out.as_ref().is_some_and(|o| o.on)
    }

    #[track_caller]
    fn shows(&mut self, what: &str, ok: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            self.frame();
            if ok(self) {
                return;
            }
            assert!(Instant::now() < end, "等不到：{what}\n开着 {}，屏幕：{:#?}", self.on(), self.rows());
            nap();
        }
    }

    #[track_caller]
    fn line(&mut self, line: &str) {
        self.shows(line, |r| r.rows().iter().any(|l| l == line));
    }

    /// 返回界面要做的事（按钮的声音）。
    fn input(&mut self, e: In) -> Vec<Out> {
        let mut out = Vec::new();
        let clipboard = self.clipboard.clone();
        self.page.input(&self.g, e, &mut || clipboard.clone(), &mut out);
        out
    }

    /// 按一下再松开，`text` 是系统给的字。
    fn key(&mut self, code: KeyCode, text: &str) {
        self.input(In::Key(code, Some(text), false, false));
        self.input(In::Release(code));
    }

    fn types(&mut self, text: &str) {
        for c in text.chars() {
            let code = match c {
                ' ' => KeyCode::Space,
                'e' => KeyCode::KeyE,
                'm' => KeyCode::KeyM,
                'n' => KeyCode::KeyN,
                'o' => KeyCode::KeyO,
                'p' => KeyCode::KeyP,
                'r' => KeyCode::KeyR,
                's' => KeyCode::KeyS,
                't' => KeyCode::KeyT,
                'v' => KeyCode::KeyV,
                'y' => KeyCode::KeyY,
                _ => panic!("没写 {c} 是哪个键"),
            };
            self.key(code, c.encode_utf8(&mut [0; 4]));
        }
    }

    fn enter(&mut self) {
        self.key(KeyCode::Enter, "\r");
    }

    /// 跑 `events.lua`，等它开始收事件。
    #[track_caller]
    fn run_events(&mut self) {
        self.types("events");
        self.enter();
        self.line("go");
    }

    /// 鼠标移到第 `x` 列第 `y` 行（从 1 数）的字上。界面 351×199 居中，左上角在 (38, 20)；
    /// 字从侧栏 17、边框 12、边距 2 以后开始，一个字 6×9。
    fn point(&mut self, x: i32, y: i32) {
        self.g.mouse = (38.0 + 31.0 + (x - 1) as f32 * 6.0 + 3.0, 20.0 + 14.0 + (y - 1) as f32 * 9.0 + 4.0);
        self.input(In::Move);
    }
}

// net-computers / 打一行命令（单人）
#[test]
fn 单人打一行命令() {
    let mut r = Rig::open();
    r.types("type rom");
    r.line(TYPED);
    r.enter();
    r.line("directory");
}

// net-computers / CC 电脑（单人）：按下、打出的字、松开都到了程序里，次序不变
#[test]
fn 按键的事件() {
    let mut r = Rig::open();
    r.run_events();
    r.key(KeyCode::KeyT, "t");
    r.line("key_up 84");
    let rows = r.rows();
    let at = |line: &str| rows.iter().position(|l| l == line).unwrap_or_else(|| panic!("没有 {line}：{rows:#?}"));
    assert!(at("key 84 false") < at("char t") && at("char t") < at("key_up 84"), "{rows:#?}");
}

// net-computers / CC 电脑（单人）：剪贴板的第一行贴进去，换行后面的不要
#[test]
fn 粘贴() {
    let mut r = Rig::open();
    r.clipboard = Some("type rom\nreboot".into());
    // 按着 Ctrl 时系统给的字是控制字符
    r.input(In::Key(KeyCode::KeyV, Some("\u{16}"), false, true));
    r.input(In::Release(KeyCode::KeyV));
    r.line(TYPED);
    r.enter();
    r.line("directory");
}

// net-computers / CC 电脑（单人）：点、拖、松开、滚轮，说的是第几个字
#[test]
fn 鼠标() {
    let mut r = Rig::open();
    r.run_events();
    r.point(3, 4);
    r.input(In::Down(0, false));
    r.line("mouse_click 1 3 4");
    r.point(5, 6);
    r.line("mouse_drag 1 5 6");
    r.input(In::Up(0));
    r.line("mouse_up 1 5 6");
    r.input(In::Wheel(-1.0));
    r.line("mouse_scroll 1 5 6");
    r.point(51, 19);
    r.input(In::Down(1, false));
    r.line("mouse_click 2 51 19");
}

// net-computers / CC 电脑（单人）：按住 Ctrl+T 半秒，正在跑的程序停下，回到命令行
#[test]
fn 按住终止() {
    let mut r = Rig::open();
    r.run_events();
    r.input(In::Key(KeyCode::ControlLeft, None, false, true));
    r.input(In::Key(KeyCode::KeyT, Some("\u{14}"), false, true));
    // 没按够不算
    for _ in 0..5 {
        r.frame();
    }
    r.input(In::Release(KeyCode::KeyT));
    r.line("key_up 84");
    assert!(!r.rows().iter().any(|l| l == "Terminated"), "只按了四分之一秒：{:#?}", r.rows());

    r.input(In::Key(KeyCode::KeyT, Some("\u{14}"), false, true));
    r.line("Terminated");
    r.input(In::Release(KeyCode::KeyT));
    r.input(In::Release(KeyCode::ControlLeft));
    // 停的是程序，电脑还开着，接着能用
    assert!(r.on());
    r.types("type rom");
    r.enter();
    r.line("directory");
}

// net-computers / CC 电脑（单人）：侧栏的开关
#[test]
fn 侧栏的开关() {
    let mut r = Rig::open();
    // 按钮在侧栏里 (4, 17)，12 见方
    r.g.mouse = (38.0 + 4.0 + 6.0, 20.0 + 17.0 + 6.0);
    assert!(matches!(r.input(In::Down(0, false))[..], [Out::Sound("ui.button.click")]));
    r.shows("关机", |r| !r.on());
    r.input(In::Down(0, false));
    r.shows("又开好机", |r| r.on() && r.rows().iter().any(|l| l == ">"));
}
