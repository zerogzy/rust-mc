//! CC 电脑的界面能对电脑做的事（openspec 变更 net-computers D2）：照 CC:Tweaked 的 `KeyEventServerMessage`、
//! `MouseEventServerMessage`、`PasteEventComputerMessage`、`ComputerActionServerMessage`。

use computer::{Host, Kind, Val};
use serde::{Deserialize, Serialize};

/// 粘贴最多多少个字节（`StringUtil.MAX_PASTE_LENGTH`）。
const MAX_PASTE: usize = 512;

/// 坐标从 1 起。事件名写死在这里：让客户端自己写，就能冒充红石、网络的事件。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CcInput {
    /// GLFW 的键码；真 = 一直按着重复出来的。
    Key(i32, bool),
    KeyUp(i32),
    /// 打了一个字（终端的字符集）。
    Char(u8),
    Paste(Vec<u8>),
    Click { button: u8, x: i32, y: i32 },
    Up { button: u8, x: i32, y: i32 },
    Drag { button: u8, x: i32, y: i32 },
    /// `down` = 往下滚。
    Scroll { down: bool, x: i32, y: i32 },
    Terminate,
    TurnOn,
    Shutdown,
    Reboot,
}

/// 打得出来的字（`StringUtil.isTypableChar`）。
pub fn typable(c: u8) -> bool {
    !matches!(c, 0 | b'\r' | b'\n')
}

impl CcInput {
    /// 交给编号是 `id` 的那台。不对的字、鼠标键不办，坐标夹到屏幕里。
    pub fn run(self, host: &Host, id: u32, kind: Kind) {
        let (w, h) = kind.size();
        let mouse = |name: &str, button: u8, x: i32, y: i32| {
            if (1..=3).contains(&button) {
                host.queue(id, name, vec![Val::n(button), Val::n(x.clamp(1, w as i32)), Val::n(y.clamp(1, h as i32))]);
            }
        };
        match self {
            CcInput::Key(k, repeat) => host.queue(id, "key", vec![Val::n(k), Val::Bool(repeat)]),
            CcInput::KeyUp(k) => host.queue(id, "key_up", vec![Val::n(k)]),
            CcInput::Char(c) if typable(c) => host.queue(id, "char", vec![Val::Str(vec![c])]),
            CcInput::Char(_) => {}
            CcInput::Paste(text) => {
                let text: Vec<u8> = text.into_iter().take_while(|&c| typable(c)).take(MAX_PASTE).collect();
                if !text.is_empty() {
                    host.queue(id, "paste", vec![Val::Str(text)]);
                }
            }
            CcInput::Click { button, x, y } => mouse("mouse_click", button, x, y),
            CcInput::Up { button, x, y } => mouse("mouse_up", button, x, y),
            CcInput::Drag { button, x, y } => mouse("mouse_drag", button, x, y),
            CcInput::Scroll { down, x, y } => {
                host.queue(id, "mouse_scroll", vec![Val::n(if down { 1 } else { -1 }), Val::n(x.clamp(1, w as i32)), Val::n(y.clamp(1, h as i32))]);
            }
            CcInput::Terminate => host.queue(id, "terminate", Vec::new()),
            CcInput::TurnOn => host.turn_on(id, kind, None),
            CcInput::Shutdown => host.shutdown(id),
            CcInput::Reboot => host.reboot(id),
        }
    }
}
