//! 场景测试：对着电脑的界面打字、点鼠标、粘贴、按 Ctrl+T；画出来的样子（`specs/cc-system-devices` 的「终端界面」）。

use crate::rig::{Rig, hid};
use modapi::client::screen::Screen;
use modtest::client::Recorded;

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

const CTRL: i32 = 224;

fn open() -> Rig {
    let mut r = Rig::new();
    r.write(0, "events.lua", EVENTS);
    // `events.lua` 放在 0 号的盘里
    assert_eq!(r.open(), 0);
    r
}

/// 跑 `events.lua`，等它开始收事件。
fn run_events(r: &mut Rig) {
    r.types("events");
    r.enter();
    r.line("go");
}

/// 第 `x` 列第 `y` 行（从 1 数）的字在哪。界面 351×199 居中，左上角在 (38, 20)；
/// 字从侧栏 17、边框 12、边距 2 以后开始，一个字 6×9。
fn cell(x: i32, y: i32) -> (f64, f64) {
    ((38 + 31 + (x - 1) * 6 + 3) as f64, (20 + 14 + (y - 1) * 9 + 4) as f64)
}

// cc-system-devices / 终端界面 / 打一行命令
#[test]
fn 打一行命令() {
    let mut r = open();
    r.types("type rom");
    r.line(TYPED);
    assert!(!r.rows().iter().any(|l| l == "directory"), "前提：还没有这一行");
    r.enter();
    r.line("directory");
}

// cc-system-devices / 终端界面 / 按键的事件：按下、打出的字、松开都到了程序里，次序不变
#[test]
fn 按键的事件() {
    let mut r = open();
    run_events(&mut r);
    r.key(hid('t'), Some('t'));
    r.line("key_up 84");
    let rows = r.rows();
    let at = |line: &str| rows.iter().position(|l| l == line).unwrap_or_else(|| panic!("没有 {line}：{rows:#?}"));
    assert!(at("key 84 false") < at("char t") && at("char t") < at("key_up 84"), "{rows:#?}");
}

// cc-system-devices / 终端界面 / 粘贴：剪贴板的第一行贴进去，换行后面的不要
#[test]
fn 粘贴() {
    let mut r = open();
    r.clipboard = Some("type rom\nreboot".into());
    r.press(hid('v'), true);
    // 按着 Ctrl 时系统给的字不要
    r.page().char_typed('v');
    r.release(hid('v'));
    r.line(TYPED);
    r.enter();
    r.line("directory");
}

// cc-system-devices / 终端界面 / 鼠标：点、拖、松开、滚轮，说的是第几个字
#[test]
fn 鼠标() {
    let mut r = open();
    run_events(&mut r);
    let (x, y) = cell(3, 4);
    r.page().mouse_clicked(x, y, 1);
    r.line("mouse_click 1 3 4");
    let (x, y) = cell(5, 6);
    r.page().mouse_dragged(x, y, 1, 0.0, 0.0);
    r.line("mouse_drag 1 5 6");
    r.page().mouse_released(x, y, 1);
    r.line("mouse_up 1 5 6");
    r.page().mouse_scrolled(x, y, -1.0);
    r.line("mouse_scroll 1 5 6");
    // 右键在电脑里是 2
    let (x, y) = cell(51, 19);
    r.page().mouse_clicked(x, y, 3);
    r.line("mouse_click 2 51 19");
}

// cc-system-devices / 终端界面 / 按住终止：Ctrl+T 半秒，正在跑的程序停下，回到命令行
#[test]
fn 按住终止() {
    let mut r = open();
    run_events(&mut r);
    r.press(CTRL, true);
    r.press(hid('t'), true);
    // 没按够不算
    for _ in 0..5 {
        r.tick();
    }
    r.release(hid('t'));
    r.line("key_up 84");
    assert!(!r.rows().iter().any(|l| l == "Terminated"), "只按了四分之一秒：{:#?}", r.rows());

    r.press(hid('t'), true);
    r.line("Terminated");
    r.release(hid('t'));
    r.release(CTRL);
    // 停的是程序，电脑还开着，接着能用
    assert!(r.on());
    r.types("type rom");
    r.enter();
    r.line("directory");
}

// cc-system-devices / 终端界面 / 侧栏的开关
#[test]
fn 侧栏的开关() {
    let mut r = open();
    // 按钮在侧栏里 (4, 17)，12 见方
    let (x, y) = ((38 + 4 + 6) as f64, (20 + 17 + 6) as f64);
    r.app.screens().take_sounds();
    r.page().mouse_clicked(x, y, 1);
    assert_eq!(r.app.screens().take_sounds(), 1, "按钮响一声");
    r.shows("关机", |r| !r.on());
    r.page().mouse_clicked(x, y, 1);
    r.shows("又开好机", |r| r.on() && r.rows().iter().any(|l| l == ">"));
}

// cc-system-devices / 终端界面 / 中文：两格一个字，用平滑字体画
#[test]
fn 中文() {
    let mut r = Rig::new();
    r.write(0, "startup.lua", "uterm.print('你好')");
    r.open();
    let mut g = Recorded::new(427, 240);
    r.page().render(&mut g, 0, 0, 0.0);
    let smooth: Vec<_> = g.calls.iter().filter(|c| c.name.starts_with("cc_system_devices:")).map(|c| c.name.rsplit('/').next().unwrap().to_string()).collect();
    assert_eq!(smooth, ['你', '好'].map(|c| (c as u32).to_string()));
    assert!(!g.using("computercraft:textures/gui/term_font.png").is_empty(), "别的字照旧");
    let name = g.calls.iter().find(|c| c.name.starts_with("cc_system_devices:")).unwrap().name.strip_prefix("cc_system_devices:").unwrap();
    let img = cc_system_devices::client::font::texture(name, &|_| None).expect("画得出这个字");
    assert!(img.width > 4 && img.pixels.chunks(4).any(|p| p[3] > 200), "不是空的");
}
