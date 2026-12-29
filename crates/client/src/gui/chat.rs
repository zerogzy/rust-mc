//! 聊天栏（原版 ChatComponent）和输入框（ChatScreen + CommandSuggestions）。
//! 打的字和“/”开头的指令都发给服务端，显示的是收到的（见 chat_commands.rs、commands.rs）。

use std::collections::VecDeque;
use winit::keyboard::KeyCode;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::look::black;
use crate::gui::menu::edit::{Edit, Reply};

/// 原版的几种字色（ChatFormatting）。
pub const WHITE: u32 = 0xFFFF_FFFF;
#[cfg(test)]
pub const RED: u32 = 0xFFFF_5555;

/// 一行：(字, 颜色, 加进来时的刻)。字里可以有 § 码。
type Line = (String, u32, u64);

#[derive(Default)]
pub struct Chat {
    lines: VecDeque<Line>,
    /// 折成聊天栏那么宽的，画的是这些，新的在前（`trimmedMessages`）。
    rows: VecDeque<Line>,
    /// `lines` 前面几行还没折。
    fresh: usize,
    /// `rows` 是按多宽折的。
    width: f32,
    /// 发过的（上下键翻）。
    sent: Vec<String>,
    pub open: Option<Typing>,
    /// 打到一半被别的界面顶掉的那句（`latestDraft`）。
    draft: Option<String>,
    /// 聊天栏往上翻了几行（滚轮）。
    scroll: usize,
}

pub struct Typing {
    pub edit: Edit,
    /// 正在翻第几条发过的（None = 自己在打）。
    back: Option<usize>,
    /// 补全：候选、选中第几个、补的是从第几个字开始的那段。
    hints: Vec<String>,
    pick: usize,
    from: usize,
    /// 按过 Tab：再按就换下一个。
    cycling: bool,
}

/// 按键的结果。
pub enum Said {
    Nothing,
    Close,
    /// 发出去的一句（已经去掉首尾空格）。
    Send(String),
    Copy(String),
}

impl Chat {
    pub fn add(&mut self, text: impl Into<String>, color: u32, now: u64) {
        let text = text.into();
        for l in crate::gui::font::carry(text.lines()) {
            self.lines.push_front((l, color, now));
            self.fresh += 1;
        }
        self.lines.truncate(100);
        self.scroll = 0;
    }

    /// 把新加的折成 `width` 宽，最多留 100 行，接着上一行的前面空一格（`ChatComponent.addMessageToDisplayQueue`、
    /// `ComponentRenderUtils.wrapComponents`）；宽度变了全部重折（`rescaleChat`）。
    fn fold(&mut self, width: f32, wrap: &mut dyn FnMut(&str) -> Vec<String>) {
        if self.width != width {
            self.width = width;
            self.rows.clear();
            self.fresh = self.lines.len();
        }
        let n = std::mem::take(&mut self.fresh).min(self.lines.len());
        for (s, color, at) in self.lines.iter().take(n).rev() {
            for (i, l) in wrap(s).into_iter().enumerate() {
                self.rows.push_front((if i > 0 { format!(" {l}") } else { l }, *color, *at));
            }
        }
        self.rows.truncate(100);
    }

    /// 聊天栏里的几行，新的在前。
    pub fn said(&self) -> impl Iterator<Item = &str> {
        self.lines.iter().map(|l| l.0.as_str())
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.rows.clear();
        self.fresh = 0;
    }

    /// 打开输入框（T：空的，/：带一个斜杠）。
    pub fn start(&mut self, text: &str, names: &dyn Fn(&str) -> Vec<String>) {
        let mut edit = Edit::new(text, 256);
        edit.focus();
        let mut t = Typing { edit, back: None, hints: Vec::new(), pick: 0, from: 0, cycling: false };
        hint(&mut t, names);
        self.open = Some(t);
        self.scroll = 0;
    }

    /// 按聊天键、指令键打开：有草稿就填回来，指令键只要 `/` 开头的（`ChatComponent.createScreen`）。
    pub fn start_by_key(&mut self, command: bool, names: &dyn Fn(&str) -> Vec<String>) {
        let draft = self.draft.clone().filter(|d| !command || d.starts_with('/'));
        self.start(draft.as_deref().unwrap_or(if command { "/" } else { "" }), names);
        if let Some(t) = &mut self.open {
            t.edit.draft = draft.is_some();
        }
    }

    /// 被别的界面顶掉：没发出去的留作草稿（`ChatScreen.removed`，INTERRUPTED）。返回原来开没开着。
    pub fn interrupt(&mut self) -> bool {
        let Some(t) = self.open.take() else { return false };
        self.draft = Some(t.edit.text()).filter(|s| !s.trim().is_empty());
        self.scroll = 0;
        true
    }

    /// 服务端回答了补全：重算候选。正用 Tab 换着的不动。
    pub fn refresh(&mut self, names: &dyn Fn(&str) -> Vec<String>) {
        if let Some(t) = self.open.as_mut().filter(|t| !t.cycling) {
            hint(t, names);
        }
    }

    /// 输入框里按键。names = 能补全的：(第一个词 → 后面能接什么)。
    pub fn key(&mut self, code: KeyCode, text: Option<&str>, shift: bool, ctrl: bool, paste: &mut dyn FnMut() -> Option<String>, names: &dyn Fn(&str) -> Vec<String>) -> Said {
        let Some(t) = &mut self.open else { return Said::Nothing };
        match code {
            KeyCode::Escape => {
                (self.open, self.draft) = (None, None);
                return Said::Close;
            }
            KeyCode::Backspace if t.edit.draft => {
                t.edit = Edit::new("", 256);
                t.edit.focus();
                t.cycling = false;
                hint(t, names);
                return Said::Nothing;
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                let s = t.edit.text().trim().to_string();
                (self.open, self.draft) = (None, None);
                if s.is_empty() {
                    return Said::Close;
                }
                if self.sent.last() != Some(&s) {
                    self.sent.push(s.clone());
                    if self.sent.len() > 100 {
                        self.sent.remove(0);
                    }
                }
                return Said::Send(s);
            }
            KeyCode::Tab => {
                if !t.cycling {
                    hint(t, names);
                    t.pick = 0;
                } else if !t.hints.is_empty() {
                    t.pick = (t.pick + if shift { t.hints.len() - 1 } else { 1 }) % t.hints.len();
                }
                if let Some(h) = t.hints.get(t.pick).cloned() {
                    let all = t.edit.text();
                    let head: String = all.chars().take(t.from).collect();
                    t.edit = Edit::new(&format!("{head}{h}"), 256);
                    t.edit.focus();
                    t.cycling = true;
                }
                return Said::Nothing;
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown if !t.hints.is_empty() && !t.cycling => {
                let n = t.hints.len();
                t.pick = (t.pick + if code == KeyCode::ArrowUp { n - 1 } else { 1 }) % n;
                return Said::Nothing;
            }
            KeyCode::ArrowUp | KeyCode::ArrowDown => {
                // ChatScreen.moveInHistory
                let n = self.sent.len();
                let at = t.back.unwrap_or(n) as i32 + if code == KeyCode::ArrowUp { -1 } else { 1 };
                if at < 0 || at as usize > n {
                    return Said::Nothing;
                }
                t.back = (at as usize != n).then_some(at as usize);
                let s = t.back.map_or("", |i| &self.sent[i]);
                t.edit = Edit::new(s, 256);
                t.edit.focus();
                hint(t, names);
                return Said::Nothing;
            }
            KeyCode::PageUp => {
                self.scroll = (self.scroll + 19).min(self.rows.len().saturating_sub(1));
                return Said::Nothing;
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_sub(19);
                return Said::Nothing;
            }
            _ => {}
        }
        let r = t.edit.key(code, text, shift, ctrl, paste);
        if matches!(r, Reply::Changed | Reply::Cut(_)) {
            (t.cycling, t.edit.draft) = (false, false);
            hint(t, names);
        }
        match r {
            Reply::Copy(s) | Reply::Cut(s) => Said::Copy(s),
            _ => Said::Nothing,
        }
    }

    pub fn ime(&mut self, s: &str, names: &dyn Fn(&str) -> Vec<String>) {
        if let Some(t) = &mut self.open {
            t.edit.preedit.clear();
            t.edit.insert(s);
            (t.cycling, t.edit.draft) = (false, false);
            hint(t, names);
        }
    }

    pub fn preedit(&mut self, s: &str) {
        if let Some(t) = &mut self.open {
            t.edit.preedit = s.to_string();
        }
    }

    pub fn wheel(&mut self, dy: f32) {
        if dy > 0.0 {
            self.scroll = (self.scroll + 1).min(self.rows.len().saturating_sub(1));
        } else if dy < 0.0 {
            self.scroll = self.scroll.saturating_sub(1);
        }
    }

    /// 聊天栏：没打开时只显示 10 秒内的、最多 10 行，打开时最多 20 行。
    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, now: u64, pt: f32) {
        let open = self.open.is_some();
        let (w, h) = g.size;
        let width = 320.0f32.min(w - 8.0);
        let rows = if open { 20 } else { 10 };
        let base = (h - 40.0).floor();
        self.fold(width, &mut |s| g.wrap_coded(s, width));
        let (high, up) = g.look.chat_line();
        for (i, (s, color, at)) in self.rows.iter().skip(self.scroll).take(rows).enumerate() {
            // ChatComponent.getTimeFactor
            let age = (now.saturating_sub(*at)) as f32 + pt;
            let f = if open { 1.0 } else { ((1.0 - age / 200.0) * 10.0).clamp(0.0, 1.0).powi(2) };
            if f <= 0.01 {
                continue;
            }
            let bottom = base - i as f32 * high;
            cv.fill(0.0, bottom - high, width + 8.0, bottom, black(f * g.look.background));
            let a = ((f * g.look.chat_text() * 255.0) as u32).max(4);
            g.coded(cv, s, 4.0, bottom - up, a << 24 | (color & 0xFF_FFFF), true);
        }
        let Some(t) = &mut self.open else { return };
        // ChatScreen.render：底下一条半透明黑底，字是 E0E0E0
        let back = if g.look.chat_only { 0x8000_0000 } else { black(g.look.background) };
        cv.fill(2.0, h - 14.0, w - 2.0, h - 2.0, back);
        t.edit.draw_bare(g, cv, [0.0, h - 14.0, w - 4.0, 12.0], true, "");
        if t.hints.is_empty() {
            return;
        }
        // CommandSuggestions.SuggestionsList：最多 10 条，选中的黄色
        let head: String = t.edit.text().chars().take(t.from).collect();
        let x = 4.0 + g.text_width(&head);
        let show = t.hints.len().min(10);
        let first = t.pick.saturating_sub(9).min(t.hints.len() - show);
        let bw = t.hints.iter().map(|s| g.text_width(s)).fold(0.0, f32::max) + 1.0;
        let top = h - 14.0 - 12.0 * show as f32 - 1.0;
        for k in 0..show {
            let i = first + k;
            let y = top + 12.0 * k as f32;
            cv.fill(x - 1.0, y, x + bw, y + 12.0, 0xD000_0000);
            let s = t.hints[i].clone();
            g.text(cv, &s, x, y + 2.0, if i == t.pick { 0xFFFF_FF00 } else { 0xFFAA_AAAA }, true);
        }
    }
}

/// 算补全候选：/ 后面第一个词补指令名，后面的词交给 names。
fn hint(t: &mut Typing, names: &dyn Fn(&str) -> Vec<String>) {
    t.hints.clear();
    let s = t.edit.text();
    let Some(cmd) = s.strip_prefix('/') else { return };
    let (from, word, all) = match cmd.rfind(' ') {
        None => (1, cmd, names("")),
        Some(i) => (i + 2, &cmd[i + 1..], names(&cmd[..i])),
    };
    t.from = s[..from].chars().count();
    let w = word.to_lowercase();
    t.hints = all.into_iter().filter(|n| n.to_lowercase().starts_with(&w) && n != word).collect();
    t.pick = t.pick.min(t.hints.len().saturating_sub(1));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 假的折行：每 `n` 个字一行。
    fn every(n: usize) -> impl FnMut(&str) -> Vec<String> {
        move |s| s.chars().collect::<Vec<_>>().chunks(n).map(|c| c.iter().collect()).collect()
    }

    fn rows(c: &Chat) -> Vec<&str> {
        c.rows.iter().map(|r| r.0.as_str()).collect()
    }

    // 补充：长的一行折开，接着的空一格，新的在前；没折过的只折一次
    #[test]
    fn long_lines_fold() {
        let mut c = Chat::default();
        c.add("abcdefg", WHITE, 0);
        c.fold(3.0, &mut every(3));
        assert_eq!(rows(&c), [" g", " def", "abc"]);
        c.add("xy", RED, 1);
        c.fold(3.0, &mut every(3));
        c.fold(3.0, &mut every(3));
        assert_eq!(rows(&c), ["xy", " g", " def", "abc"]);
        assert_eq!(c.said().collect::<Vec<_>>(), ["xy", "abcdefg"]);
    }

    // 补充：宽度变了全部重折；清空后什么都不剩
    #[test]
    fn refold_and_clear() {
        let mut c = Chat::default();
        c.add("abcdefg", WHITE, 0);
        c.fold(3.0, &mut every(3));
        c.fold(5.0, &mut every(5));
        assert_eq!(rows(&c), [" fg", "abcde"]);
        c.add("z", WHITE, 0);
        c.clear();
        c.fold(5.0, &mut every(5));
        assert!(c.rows.is_empty());
    }

    fn press(c: &mut Chat, code: KeyCode, text: Option<&str>) -> Said {
        c.key(code, text, false, false, &mut || None, &|_| Vec::new())
    }

    /// 打了 `text` 以后被死亡界面顶掉。
    fn interrupted(text: &str) -> Chat {
        let mut c = Chat::default();
        c.start_by_key(false, &|_| Vec::new());
        c.ime(text, &|_| Vec::new());
        assert!(c.interrupt() && c.open.is_none(), "应关掉");
        assert!(!c.interrupt(), "已经关了");
        c
    }

    /// 按键打开以后框里的字，和是不是草稿的样子。
    fn reopened(c: &mut Chat, command: bool) -> (String, bool) {
        c.start_by_key(command, &|_| Vec::new());
        let e = &c.open.as_ref().unwrap().edit;
        (e.text(), e.draft)
    }

    // commands-chat / 死的时候聊天框让给死亡界面 / 打字时死了（留草稿那半）；指令键只要指令草稿
    #[test]
    fn an_interrupted_line_comes_back() {
        let mut c = interrupted("hello");
        assert_eq!(reopened(&mut c, true), ("/".into(), false));
        let mut c = interrupted("hello");
        assert_eq!(reopened(&mut c, false), ("hello".into(), true));
        // 没动过又被顶掉，还在
        assert!(c.interrupt());
        assert_eq!(reopened(&mut c, false), ("hello".into(), true));
        // 移光标不算改；打一个字就不是草稿的样子了
        press(&mut c, KeyCode::ArrowLeft, None);
        assert!(c.open.as_ref().unwrap().edit.draft);
        press(&mut c, KeyCode::KeyA, Some("a"));
        let e = &c.open.as_ref().unwrap().edit;
        assert_eq!((e.text(), e.draft), ("hellao".into(), false));

        let mut c = interrupted("/time set");
        assert_eq!(reopened(&mut c, true), ("/time set".into(), true));
        press(&mut c, KeyCode::Backspace, None);
        let e = &c.open.as_ref().unwrap().edit;
        assert_eq!((e.text(), e.draft), (String::new(), false), "退格清掉整句");

        assert_eq!(reopened(&mut interrupted("  "), false), (String::new(), false), "空白的不留");
    }

    // commands-chat / 死的时候聊天框让给死亡界面 / 草稿什么时候没了
    #[test]
    fn closing_or_sending_drops_the_draft() {
        for code in [KeyCode::Escape, KeyCode::Enter] {
            let mut c = interrupted("hello");
            assert_eq!(reopened(&mut c, false).0, "hello");
            let said = press(&mut c, code, None);
            assert!(matches!(said, Said::Close) == (code == KeyCode::Escape));
            assert_eq!(reopened(&mut c, false), (String::new(), false), "{code:?}");
        }
    }

    // 补充：折完最多留 100 行，留新的
    #[test]
    fn folded_rows_are_capped() {
        let mut c = Chat::default();
        for i in 0..80 {
            c.add(format!("{i:06}"), WHITE, 0);
        }
        c.fold(3.0, &mut every(3));
        assert_eq!(c.rows.len(), 100);
        assert_eq!(c.rows[0].0, " 079");
    }
}
