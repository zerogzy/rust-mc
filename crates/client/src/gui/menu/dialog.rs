//! 对话框界面（openspec 变更 commands-display design.md D5），照原版 26.3 `client/gui/screens/dialog`、
//! `ClientCommonPacketListenerImpl.showDialog`、`ClientPacketListener.sendUnattendedCommand`。
//!
//! 原版每个界面记着上一个界面，这里就是菜单的页栈：对话框换成"上一个界面"就是去掉这一页，
//! 去到底了是回游戏。`Menu::shown`、`Menu::asks` 和栈里的对话框页、确认页一一对应。

use super::area::{Area, split};
use super::*;
use crate::commands::fill;
use ::game::command::Unattended;
use sim::commands::dialog::{Action, After, Body, Button, Control, Dialog, Dialogs, Input, Kind as Layout, Link, Range};
use sim::commands::nbt::Tag;
use sim::commands::{Line, clickable, shown};
use sim::item::Stack;
use std::ops;
use std::sync::Arc;

const HEADER: f32 = 33.0;
const ROW: f32 = 9.0;
/// 正文里各样东西隔多远。
const GAP: f32 = 10.0;
/// 文字离框边多远（`FocusableTextWidget`）。
const PAD: f32 = 4.0;
const CHECK: f32 = 17.0;
const WHITE: u32 = 0xFFFF_FFFF;
const LABEL: u32 = 0xFFE0_E0E0;

/// 折好行的字，和每行里点了有反应的几段。
struct Words {
    lines: Vec<Line>,
    clicks: Vec<Vec<(ops::Range<usize>, Action)>>,
    width: f32,
}

enum Part {
    Text(Words),
    Item { stack: Option<Stack>, size: [f32; 2], count: bool, tip: bool, text: Option<Words> },
}

enum Value {
    Text(Edit),
    Area(Area),
    Flag(bool),
    Pick(usize),
    Slide(f32),
}

struct Btn {
    label: Line,
    tip: Option<String>,
    width: f32,
    action: Option<Action>,
}

/// 开着的一个对话框。
pub(super) struct Open {
    dialog: Arc<Dialog>,
    title: (Line, f32),
    body: Vec<Part>,
    labels: Vec<(Line, f32)>,
    values: Vec<Value>,
    /// 正文下面的、页脚里的按钮。
    main: Vec<Btn>,
    foot: Vec<Btn>,
    columns: usize,
}

/// 要先问一句的（`ConfirmScreen`）。
pub(super) enum Ask {
    /// 命令，和答应以后去哪、哪里不放心。
    Command { line: String, after: After, why: Unattended },
    Link(String),
}

/// 确认页上的回答。
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Answer {
    Yes,
    No,
    /// 把网址复制下来。
    Copy,
}

pub(super) fn say(g: &Gui, t: &Tag) -> Line {
    shown(t, &|k, a| fill(g.tr(k), a))
}

fn plain(s: &str) -> Line {
    Line(vec![(s.to_string(), None)])
}

/// 翻译好的一句里按次序填上带颜色的字。
fn compose(pattern: &str, args: &[&Line]) -> Line {
    let mut out = Line::default();
    let (mut rest, mut next) = (pattern, 0);
    while let Some(i) = rest.find('%') {
        out.append(&plain(&rest[..i]));
        rest = &rest[i + 1..];
        let numbered = rest.find("$s").and_then(|k| Some((rest[..k].parse::<usize>().ok()?.checked_sub(1)?, k + 2)));
        let (at, used) = match (numbered, rest.as_bytes().first()) {
            (Some(n), _) => n,
            (_, Some(b's')) => {
                next += 1;
                (next - 1, 1)
            }
            (_, Some(b'%')) => {
                out.append(&plain("%"));
                rest = &rest[1..];
                continue;
            }
            _ => {
                out.append(&plain("%"));
                continue;
            }
        };
        if let Some(l) = args.get(at) {
            out.append(l);
        }
        rest = &rest[used..];
    }
    out.append(&plain(rest));
    out
}

/// 按宽度折行，颜色和点击都留着。
fn wrap(g: &mut Gui, line: &Line, clicks: &[(ops::Range<usize>, Action)], width: f32) -> Words {
    let all: Vec<(char, Option<u32>)> = line.0.iter().flat_map(|(s, c)| s.chars().map(|ch| (ch, *c))).collect();
    let chars: Vec<char> = all.iter().map(|c| c.0).collect();
    let rows = split(g, &chars, width);
    let one = |&(a, b): &(usize, usize)| {
        let mut l: Vec<(String, Option<u32>)> = Vec::new();
        for &(ch, color) in &all[a..b] {
            match l.last_mut() {
                Some(last) if last.1 == color => last.0.push(ch),
                _ => l.push((ch.to_string(), color)),
            }
        }
        Line(l)
    };
    let inside = |&(a, b): &(usize, usize)| {
        let cut = clicks.iter().map(|(r, act)| (r.start.max(a)..r.end.min(b), act));
        cut.filter(|(r, _)| r.start < r.end).map(|(r, act)| (r.start - a..r.end - a, act.clone())).collect()
    };
    Words { lines: rows.iter().map(one).collect(), clicks: rows.iter().map(inside).collect(), width }
}

fn words(g: &mut Gui, (t, width): &(Tag, i32)) -> Words {
    let (line, clicks) = clickable(t, &|k, a| fill(g.tr(k), a));
    let mut w = wrap(g, &line, &clicks, *width as f32 - 2.0 * PAD);
    w.width = *width as f32;
    w
}

impl Words {
    fn size(&self) -> [f32; 2] {
        [self.width, self.lines.len() as f32 * ROW + 2.0 * PAD]
    }

    /// 点在 (x, y)（相对框的左上角）上的是什么。
    fn at(&self, g: &mut Gui, x: f32, y: f32) -> Option<&Action> {
        let i = ((y - PAD) / ROW).floor();
        let line = self.lines.get(i as usize).filter(|_| i >= 0.0)?;
        let mut cx = centered(self.width, g.line_width(line));
        let mut buf = [0; 4];
        for (n, c) in line.0.iter().flat_map(|r| r.0.chars()).enumerate() {
            let w = g.text_width(c.encode_utf8(&mut buf));
            if (cx..cx + w).contains(&x) {
                return self.clicks[i as usize].iter().find(|c| c.0.contains(&n)).map(|c| &c.1);
            }
            cx += w;
        }
        None
    }
}

fn centered(room: f32, w: f32) -> f32 {
    (room / 2.0).floor() - (w / 2.0).floor()
}

/// `StringTag.escapeWithoutQuotes`
fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '"' | '\'' | '\\' => out.extend(['\\', c]),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if c < ' ' => out.push_str(&format!("\\x{:02X}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// 按钮排成几列（`packControlsIntoColumns`）：各自的位置和整块的大小。
fn grid(widths: &[f32], columns: usize) -> (Vec<[f32; 2]>, [f32; 2]) {
    const SPACE: f32 = 2.0;
    const STEP: f32 = 22.0;
    if widths.is_empty() {
        return (Vec::new(), [0.0; 2]);
    }
    let full = widths.len() / columns;
    let (rows, last) = widths.split_at(full * columns);
    let last_width = last.iter().sum::<f32>() + SPACE * last.len().saturating_sub(1) as f32;
    // 一行都排不满时只有最后那一行，多少列看不出来
    let mut cols = vec![0.0f32; if full > 0 { columns } else { 0 }];
    rows.iter().enumerate().for_each(|(i, w)| cols[i % columns] = cols[i % columns].max(*w));
    if !last.is_empty() && full > 0 {
        // 跨整行的那一格把宽度平分给各列（`Divisor`）
        let room = (last_width - SPACE * (columns - 1) as f32).max(0.0) as usize;
        cols.iter_mut().enumerate().for_each(|(i, w)| *w = w.max(((i + 1) * room / columns - i * room / columns) as f32));
    }
    let total = if full > 0 { cols.iter().sum::<f32>() + SPACE * (columns - 1) as f32 } else { last_width };
    let mut at = Vec::with_capacity(widths.len());
    for (i, w) in rows.iter().enumerate() {
        let c = i % columns;
        let x = cols[..c].iter().sum::<f32>() + SPACE * c as f32;
        at.push([x + ((cols[c] - w) / 2.0).floor(), (i / columns) as f32 * STEP]);
    }
    let mut x = ((total - last_width) / 2.0).floor();
    for w in last {
        at.push([x, full as f32 * STEP]);
        x += w + SPACE;
    }
    let lines = full + !last.is_empty() as usize;
    (at, [total, lines as f32 * STEP - SPACE])
}

impl Btn {
    fn new(g: &Gui, b: &Button) -> Self {
        Self { label: say(g, &b.label), tip: b.tooltip.as_ref().map(|t| say(g, t).to_string()), width: b.width as f32, action: b.action.clone() }
    }
}

impl Value {
    fn new(g: &mut Gui, c: &Control) -> Self {
        match c {
            Control::Text { width, initial, max, lines: Some((rows, height)), .. } => {
                let h = height.unwrap_or_else(|| rows.unwrap_or(4).saturating_mul(9).saturating_add(8).min(512));
                Value::Area(Area::new(g, initial, *max, rows.map(|n| n as usize), [*width as f32, h as f32]))
            }
            Control::Text { initial, max, .. } => Value::Text(Edit::new(initial, *max)),
            Control::Boolean { initial, .. } => Value::Flag(*initial),
            Control::Options { initial, .. } => Value::Pick(*initial),
            Control::Range(r) => Value::Slide(r.slider()),
        }
    }

    /// 代进命令模板里的字（`ValueGetter.asTemplateSubstitution`）。
    fn text(&self, c: &Control) -> String {
        match (self, c) {
            (Value::Text(e), _) => escape(&e.text()),
            (Value::Area(a), _) => escape(&a.text()),
            (Value::Flag(on), Control::Boolean { on_true, on_false, .. }) => if *on { on_true } else { on_false }.clone(),
            (Value::Pick(i), Control::Options { entries, .. }) => entries[*i].id.clone(),
            (Value::Slide(at), Control::Range(r)) => r.shown(*at),
            _ => String::new(),
        }
    }
}

impl Open {
    fn new(g: &mut Gui, lib: &Dialogs, dialog: Arc<Dialog>) -> Self {
        let d = &dialog;
        let title = say(g, &d.title);
        let title = (title.clone(), g.line_width(&title));
        let part = |g: &mut Gui, b: &Body| match b {
            Body::Message { text, width } => Part::Text(words(g, &(text.clone(), *width))),
            Body::Item { item, text, count, tooltip, size } => {
                Part::Item { stack: item.clone(), size: size.map(|v| v as f32), count: *count, tip: *tooltip, text: text.as_ref().map(|t| words(g, t)) }
            }
        };
        let body = d.body.iter().map(|b| part(g, b)).collect();
        let mut labels = Vec::new();
        for i in &d.inputs {
            let l = say(g, &i.label);
            let w = g.line_width(&l);
            labels.push((l, w));
        }
        let values = d.inputs.iter().map(|i| Value::new(g, &i.control)).collect();
        let g = &*g;
        let one = |b: &Button| Btn::new(g, b);
        let (main, foot, columns): (Vec<Btn>, Vec<Btn>, usize) = match &d.kind {
            Layout::Notice(b) => (Vec::new(), vec![one(b)], 1),
            Layout::Confirmation(yes, no) => (Vec::new(), vec![one(yes), one(no)], 1),
            Layout::MultiAction { actions, exit, columns } => (actions.iter().map(one).collect(), exit.iter().map(one).collect(), *columns),
            Layout::List { dialogs, exit, columns, width } => {
                let open = |d: Arc<Dialog>| Btn { label: say(g, d.outside_title()), tip: None, width: *width as f32, action: Some(Action::ShowDialog(Link::Inline(d))) };
                (lib.listed(dialogs).into_iter().map(open).collect(), exit.iter().map(one).collect(), *columns)
            }
            // 单人里没有服务器给的链接
            Layout::ServerLinks { exit, columns, .. } => (Vec::new(), exit.iter().map(one).collect(), *columns),
        };
        Self { title, body, labels, values, main, foot, columns, dialog }
    }

    /// 有没有正文下面那一块按钮，空的也占一格。
    fn listed(&self) -> bool {
        !matches!(self.dialog.kind, Layout::Notice(_) | Layout::Confirmation(..))
    }

    fn input(&self, i: usize) -> &Input {
        &self.dialog.inputs[i]
    }

    /// 输入控件的大小，不算上面的标签。
    fn control(&self, i: usize) -> [f32; 2] {
        match (&self.input(i).control, &self.values[i]) {
            (_, Value::Area(a)) => a.size(),
            (Control::Boolean { .. }, _) => [CHECK + 4.0 + self.labels[i].1, CHECK],
            (Control::Text { width, .. } | Control::Options { width, .. } | Control::Range(Range { width, .. }), _) => [*width as f32, 20.0],
        }
    }

    fn labelled(&self, i: usize) -> bool {
        matches!(self.input(i).control, Control::Text { labelled: true, .. })
    }

    /// 控件上写的字。
    fn caption(&self, g: &Gui, i: usize) -> Line {
        let label = &self.labels[i].0;
        match (&self.input(i).control, &self.values[i]) {
            (Control::Options { entries, labelled, .. }, Value::Pick(k)) => {
                let e = &entries[*k];
                let v = e.display.as_ref().map_or_else(|| plain(&e.id), |t| say(g, t));
                if *labelled { compose(&g.tr("options.generic_value"), &[label, &v]) } else { v }
            }
            (Control::Range(r), Value::Slide(at)) => compose(&g.tr(&r.format), &[label, &plain(&r.shown(*at))]),
            _ => label.clone(),
        }
    }

    /// 输入叫 `key` 的现在写着什么；重名的后来的算。
    fn value(&self, key: &str) -> Option<String> {
        let i = self.dialog.inputs.iter().rposition(|i| i.key == key)?;
        Some(self.values[i].text(&self.input(i).control))
    }

    /// 代入输入以后的动作。
    fn filled(&self, a: Option<&Action>) -> Option<Action> {
        a.map(|a| a.fill(&|k| self.value(k)))
    }

    fn button(&self, i: usize) -> Option<&Btn> {
        self.main.iter().chain(&self.foot).nth(i)
    }

    fn words(&self, i: usize) -> Option<&Words> {
        match self.body.get(i)? {
            Part::Text(w) | Part::Item { text: Some(w), .. } => Some(w),
            _ => None,
        }
    }
}

/// 摆一页控件。
#[derive(Default)]
struct Pen {
    out: Vec<Widget>,
    list: bool,
}

impl Pen {
    fn put(&mut self, id: Do, kind: Kind, lines: Vec<Line>, r: [f32; 4]) -> &mut Widget {
        let label = lines.iter().map(Line::to_string).collect::<Vec<_>>().join("\n");
        self.out.push(Widget { id, kind, label, lines, aux: String::new(), r, active: true, tip: None, list: self.list, value: 0.0, ink: None });
        self.out.last_mut().expect("刚放进去的")
    }

    fn button(&mut self, id: Do, b: &Btn, x: f32, y: f32) {
        self.put(id, Kind::Button, vec![b.label.clone()], [x, y, b.width, 20.0]).tip = b.tip.clone();
    }
}

type Laid = (Vec<Widget>, Option<List>);

fn lay_dialog(o: &Open, g: &Gui, [w, h]: [f32; 2]) -> Laid {
    let mut p = Pen::default();
    // 页头：标题和提醒按钮并排居中，按钮出界了放回来
    let x = ((w - o.title.1 - 30.0) / 2.0).trunc();
    p.put(Do::None, Kind::Words(false), vec![o.title.0.clone()], [x, 12.0, o.title.1, ROW]);
    let mut at = [x + o.title.1 + 10.0, 6.0];
    if at[0] < 0.0 || at[0] > w - 20.0 || at[1] > h - 20.0 {
        at = [(w - 40.0).max(0.0), h.min(5.0)];
    }
    let info = p.put(Do::DialogInfo, Kind::Info, Vec::new(), [at[0], at[1], 20.0, 20.0]);
    info.tip = Some(g.tr("menu.custom_screen_info.tooltip"));

    let body = |b: &Part| match b {
        Part::Text(t) => t.size(),
        Part::Item { size, text: None, .. } => *size,
        Part::Item { size, text: Some(t), .. } => [size[0] + 2.0 + t.width, size[1].max(t.size()[1])],
    };
    let input = |i: usize| {
        let [cw, ch] = o.control(i);
        if o.labelled(i) { [cw.max(o.labels[i].1), ch + ROW + 4.0] } else { [cw, ch] }
    };
    let (spots, block) = grid(&o.main.iter().map(|b| b.width).collect::<Vec<_>>(), o.columns);
    let mut sizes: Vec<[f32; 2]> = o.body.iter().map(body).chain((0..o.values.len()).map(input)).collect();
    sizes.extend(o.listed().then_some(block));
    let widest = sizes.iter().map(|s| s[0]).fold(0.0, f32::max);
    let total = sizes.iter().map(|s| s[1]).sum::<f32>() + GAP * sizes.len().saturating_sub(1) as f32;
    let foot = if o.foot.is_empty() { 5.0 } else { HEADER };
    let view = total.min(h - HEADER - foot);
    let top = (HEADER + 30.0).min(h - foot - view);
    // 滚动条在内容右边 4 像素
    let list = List { y0: top, y1: top + view, right: ((w + widest) / 2.0).floor() - 4.0, content: total, rate: 10.0, plain: true };
    p.list = true;
    let mut y = top;
    for (i, [sw, sh]) in sizes.into_iter().enumerate() {
        let x = ((w - sw) / 2.0).trunc();
        if let Some(b) = o.body.get(i) {
            match b {
                Part::Text(t) => drop(p.put(Do::DialogText(i as u16), Kind::Words(true), t.lines.clone(), [x, y, sw, sh])),
                Part::Item { size: [iw, ih], text, .. } => {
                    p.put(Do::DialogItem(i as u16), Kind::Item, Vec::new(), [x, y + ((sh - ih) / 2.0).floor(), *iw, *ih]);
                    if let Some(t) = text {
                        let [tw, th] = t.size();
                        p.put(Do::DialogText(i as u16), Kind::Words(true), t.lines.clone(), [x + iw + 2.0, y + ((sh - th) / 2.0).floor(), tw, th]);
                    }
                }
            }
        } else if let Some(k) = Some(i - o.body.len()).filter(|k| *k < o.values.len()) {
            let mut y = y;
            if o.labelled(k) {
                p.put(Do::None, Kind::Words(false), vec![o.labels[k].0.clone()], [x, y, o.labels[k].1, ROW]);
                y += ROW + 4.0;
            }
            let [cw, ch] = o.control(k);
            let n = k as u16;
            let (id, kind) = match &o.values[k] {
                Value::Text(_) => (Do::Field(Field::Dialog(n)), Kind::Edit(Field::Dialog(n))),
                Value::Area(_) => (Do::DialogInput(n), Kind::Area),
                Value::Flag(on) => (Do::DialogInput(n), Kind::Check(*on)),
                Value::Pick(_) => (Do::DialogInput(n), Kind::Button),
                Value::Slide(_) => (Do::DialogInput(n), Kind::Slide),
            };
            let caption = if matches!(kind, Kind::Edit(_) | Kind::Area) { Vec::new() } else { vec![o.caption(g, k)] };
            let wd = p.put(id, kind, caption, [x, y, cw, ch]);
            if let Value::Slide(at) = o.values[k] {
                wd.value = at;
            }
        } else {
            for (k, (b, [bx, by])) in o.main.iter().zip(&spots).enumerate() {
                p.button(Do::Dialog(k as u16), b, x + bx, y + by);
            }
        }
        y += sh + GAP;
    }
    p.list = false;
    let mut x = ((w - o.foot.iter().map(|b| b.width).sum::<f32>() - 8.0 * o.foot.len().saturating_sub(1) as f32) / 2.0).trunc();
    for (k, b) in o.foot.iter().enumerate() {
        p.button(Do::Dialog((o.main.len() + k) as u16), b, x, h - 27.0);
        x += b.width + 8.0;
    }
    (p.out, Some(list))
}

/// `ConfirmScreen`
fn lay_confirm(g: &mut Gui, [w, h]: [f32; 2], title: &str, body: &Line, warning: Option<&str>, buttons: &[(Answer, String)]) -> Laid {
    let mut p = Pen::default();
    let title = plain(&g.tr(title));
    let mut lines = wrap(g, body, &[], w - 50.0).lines;
    lines.truncate(15);
    let extra: Vec<Line> = warning.map(|k| Line(vec![(g.tr(k), Some(0xFF_CCCC))])).into_iter().collect();
    let rows = lines.len() as f32 * ROW;
    let total = ROW + 8.0 + rows + 8.0 + extra.len() as f32 * (ROW + 8.0) + 16.0 + 20.0;
    let mut y = ((h - total) / 2.0).trunc();
    for l in [vec![title], lines, extra].into_iter().filter(|l| !l.is_empty()) {
        let tall = l.len() as f32 * ROW;
        p.put(Do::None, Kind::Words(false), l, [0.0, y, w, tall]);
        y += tall + 8.0;
    }
    y += 16.0;
    let wide = if buttons.len() > 2 { 100.0 } else { 150.0 };
    let mut x = ((w - wide * buttons.len() as f32 - 4.0 * (buttons.len() - 1) as f32) / 2.0).trunc();
    for (a, t) in buttons {
        p.put(Do::Answer(*a), Kind::Button, vec![plain(t)], [x, y, wide, 20.0]);
        x += wide + 4.0;
    }
    (p.out, None)
}

/// 要不要装服务器的资源包（`ClientCommonPacketListenerImpl.PackConfirmScreen`）。
fn lay_pack(g: &mut Gui, size: [f32; 2]) -> Option<Laid> {
    let push = g.multiplayer.as_ref()?.asked_pack()?.clone();
    let (kind, color, yes, no) = match push.required {
        true => ("requiredTexturePrompt", Some(0xFF_FF55), "gui.proceed", "menu.disconnect"),
        false => ("texturePrompt", None, "gui.yes", "gui.no"),
    };
    let mut body = Line(vec![(g.tr(&format!("multiplayer.{kind}.line2")), color)]);
    if let Some(p) = &push.prompt {
        let tr = |key: &str, args: &[String]| fill(g.tr(key), args);
        let runs = server::chat::text(p).named(&tr).runs(&tr);
        let said = Line(runs.into_iter().map(|(s, style)| (s, style.color)).collect());
        body = compose(&g.tr("multiplayer.texturePrompt.serverPrompt"), &[&body, &said]);
    }
    let buttons = [(Answer::Yes, g.tr(yes)), (Answer::No, g.tr(no))];
    Some(lay_confirm(g, size, &format!("multiplayer.{kind}.line1"), &body, None, &buttons))
}

fn answer_pack(g: &mut Gui, a: Answer) {
    if let Some(mp) = &mut g.multiplayer {
        mp.answer_pack(a == Answer::Yes);
    }
}

/// 等回应的界面开了 `n` 刻：显示着几秒（`WaitingForResponseScreen.tick`）。
fn waited(n: u8) -> u8 {
    n.saturating_sub(1) / 20
}

impl Menu {
    /// 从游戏里直接打开对话框用的：底下没有别的页。
    pub fn in_game() -> Self {
        Self { pages: Vec::new(), ..Self::new(Page::Dialog, true) }
    }

    /// 一页都不剩了，该回游戏。
    pub fn closed(&self) -> bool {
        self.pages.is_empty()
    }

    fn top(&self) -> Option<Page> {
        self.pages.last().map(|p| p.0)
    }

    fn enter(&mut self, p: Page) {
        self.pages.push((p, 0.0));
        (self.focus, self.slider_edit, self.drag, self.last_click) = (None, false, None, None);
    }

    fn leave(&mut self) {
        match self.pages.pop() {
            Some((Page::Dialog, _)) => drop(self.shown.pop()),
            Some((Page::DialogAsk, _)) => drop(self.asks.pop()),
            _ => {}
        }
        (self.focus, self.slider_edit, self.drag, self.last_click) = (None, false, None, None);
    }

    /// 打开对话框。开着的对话框、等回应的界面让位给它；开着提醒时换的是提醒底下的。
    pub fn show_dialog(&mut self, g: &mut Gui, d: Arc<Dialog>) {
        let warned = self.top() == Some(Page::DialogWarning);
        if warned {
            self.leave();
        }
        if matches!(self.top(), Some(Page::Dialog | Page::Waiting(_))) {
            self.leave();
        }
        self.shown.push(Open::new(g, &self.library, d));
        self.enter(Page::Dialog);
        if warned {
            self.enter(Page::DialogWarning);
        }
    }

    /// 关掉对话框；开着提醒时关的是提醒底下的，别的界面开着不管。
    pub fn clear_dialog(&mut self) {
        let warned = self.top() == Some(Page::DialogWarning);
        if warned {
            self.leave();
        }
        if self.top() == Some(Page::Dialog) {
            self.leave();
        }
        if warned {
            self.enter(Page::DialogWarning);
        }
    }

    /// 每刻一次。
    pub fn tick(&mut self) {
        if let Some((Page::Waiting(n), _)) = self.pages.last_mut() {
            *n = n.saturating_add(1).min(101);
        }
    }

    /// 按了按钮以后去哪。
    fn settle(&mut self, after: After) {
        if after != After::None {
            self.leave();
        }
        if after == After::Wait {
            self.enter(Page::Waiting(0));
        }
    }

    /// 底下没有页了就回游戏。
    fn finish(&mut self) {
        if self.closed() {
            self.cmds.push(Cmd::Resume);
        }
    }

    /// `DialogScreen.runAction`
    fn run(&mut self, g: &mut Gui, action: Option<Action>, after: After) {
        match action {
            Some(Action::RunCommand(s)) => {
                let line = s.strip_prefix('/').unwrap_or(&s).to_string();
                return self.cmds.push(Cmd::Check { line, after });
            }
            Some(Action::ShowDialog(l)) => {
                self.settle(after);
                if let Some(d) = self.library.follow(&l) {
                    self.show_dialog(g, d);
                }
            }
            Some(Action::OpenUrl(url)) => {
                self.settle(after);
                self.asks.push(Ask::Link(url));
                self.enter(Page::DialogAsk);
            }
            Some(Action::CopyToClipboard(s)) => {
                self.cmds.push(Cmd::Copy(s));
                self.settle(after);
            }
            // 原版只往开着的聊天框里填字，按钮按下时聊天框不会开着
            Some(Action::SuggestCommand(_) | Action::Nothing | Action::Template(_)) | None => self.settle(after),
        }
        self.finish();
    }

    /// 命令查过了：放心的就执行，不放心的先问。
    pub fn command_checked(&mut self, line: String, after: After, why: Unattended) {
        if why == Unattended::Fine {
            self.settle(after);
            self.cmds.push(Cmd::Run(line));
            self.finish();
        } else {
            self.asks.push(Ask::Command { line, after, why });
            self.enter(Page::DialogAsk);
        }
    }

    fn answer(&mut self, a: Answer) {
        if self.top() == Some(Page::DialogWarning) {
            self.leave();
            if a == Answer::Yes {
                return self.cmds.push(Cmd::QuitToTitle);
            }
            return self.finish();
        }
        let Some(ask) = self.asks.pop() else { return };
        self.pages.pop();
        self.focus = None;
        match (ask, a) {
            (Ask::Command { line, after, why }, Answer::Yes) => {
                self.settle(after);
                match why {
                    Unattended::Signed if self.closed() => self.cmds.push(Cmd::Suggest(format!("/{line}"))),
                    Unattended::Signed => self.cmds.push(Cmd::Copy(format!("/{line}"))),
                    _ => self.cmds.push(Cmd::Run(line)),
                }
            }
            (Ask::Link(url), Answer::Yes) => self.cmds.push(Cmd::OpenUrl(url)),
            (Ask::Link(url), Answer::Copy) => self.cmds.push(Cmd::Copy(url)),
            _ => {}
        }
        self.finish();
    }

    /// Esc；不是这里的页返回 false。
    pub(super) fn dialog_escape(&mut self, g: &mut Gui) -> bool {
        match self.top() {
            Some(Page::Dialog) => {
                if let Some(o) = self.shown.last().filter(|o| o.dialog.escape) {
                    let a = o.filled(o.dialog.on_cancel());
                    self.run(g, a, After::Close);
                }
            }
            Some(Page::DialogWarning | Page::DialogAsk) => self.answer(Answer::No),
            Some(Page::ServerPack) => answer_pack(g, Answer::No),
            Some(Page::Waiting(n)) => {
                if waited(n) >= 5 {
                    self.leave();
                    self.finish();
                }
            }
            _ => return false,
        }
        true
    }

    /// 点了控件；不是这里的返回 false。
    pub(super) fn dialog_press(&mut self, g: &mut Gui, id: Do, shift: bool) -> bool {
        match id {
            Do::Dialog(i) => {
                if let Some(o) = self.shown.last() {
                    let (a, after) = (o.filled(o.button(i as usize).and_then(|b| b.action.as_ref())), o.dialog.after);
                    self.run(g, a, after);
                }
            }
            Do::DialogInput(i) => {
                let Some(o) = self.shown.last_mut() else { return true };
                match (&mut o.values[i as usize], &o.dialog.inputs[i as usize].control) {
                    (Value::Flag(on), _) => *on = !*on,
                    (Value::Pick(k), Control::Options { entries, .. }) => *k = (*k + if shift { entries.len() - 1 } else { 1 }) % entries.len(),
                    _ => {}
                }
            }
            Do::DialogInfo => self.enter(Page::DialogWarning),
            Do::Answer(a) if self.top() == Some(Page::ServerPack) => answer_pack(g, a),
            Do::Answer(a) => self.answer(a),
            Do::Waited => {
                self.leave();
                self.finish();
            }
            Do::PauseDialog => {
                if let Some(d) = self.library.pause_additions() {
                    self.show_dialog(g, d);
                }
            }
            Do::DialogText(_) | Do::DialogItem(_) => {}
            _ => return false,
        }
        true
    }

    /// 摆这里的几页；不是这里的页是 None。
    pub(super) fn dialog_layout(&self, g: &mut Gui) -> Option<Laid> {
        let size = [g.size.0, g.size.1];
        Some(match self.top()? {
            Page::Dialog => lay_dialog(self.shown.last()?, g, size),
            Page::DialogWarning => {
                let body = plain(&g.tr("menu.custom_screen_info.contents"));
                let buttons = [(Answer::Yes, g.tr("menu.returnToMenu")), (Answer::No, g.tr("gui.back"))];
                lay_confirm(g, size, "menu.custom_screen_info.title", &body, None, &buttons)
            }
            Page::ServerPack => lay_pack(g, size)?,
            Page::DialogAsk => match self.asks.last()? {
                Ask::Link(url) => {
                    let buttons = [(Answer::Yes, g.tr("gui.yes")), (Answer::Copy, g.tr("chat.copy")), (Answer::No, g.tr("gui.no"))];
                    lay_confirm(g, size, "chat.link.confirm", &plain(url), Some("chat.link.warning"), &buttons)
                }
                Ask::Command { line, after, why } => {
                    // 答应以后回到游戏的才能放进聊天框
                    let to_game = *after == After::Close && self.pages.len() == 2;
                    let (key, yes) = match why {
                        Unattended::Broken => ("parse_errors", "multiplayer.confirm_command.run_command"),
                        Unattended::Signed if to_game => ("signature_required", "multiplayer.confirm_command.suggest_command"),
                        Unattended::Signed => ("signature_required", "chat.copy"),
                        _ => ("permissions_required", "multiplayer.confirm_command.run_command"),
                    };
                    let body = compose(&g.tr(&format!("multiplayer.confirm_command.{key}")), &[&Line(vec![(line.clone(), Some(0xFF_FF55))])]);
                    let buttons = [(Answer::Yes, g.tr(yes)), (Answer::No, g.tr("gui.back"))];
                    lay_confirm(g, size, "multiplayer.confirm_command.title", &body, None, &buttons)
                }
            },
            Page::Waiting(n) => {
                let mut p = Pen::default();
                p.put(Do::None, Kind::Words(false), vec![plain(&g.tr("gui.waitingForResponse.title"))], [0.0, 12.0, size[0], ROW]);
                let s = waited(n);
                if s >= 1 {
                    let label = if s >= 5 { g.tr("gui.back") } else { g.fill("gui.waitingForResponse.button.inactive", &[&(5 - s).to_string()]) };
                    let y = 63f32.min(size[1] - 20.0);
                    p.put(Do::Waited, Kind::Button, vec![plain(&label)], [((size[0] - 200.0) / 2.0).trunc(), y, 200.0, 20.0]).active = s >= 5;
                }
                (p.out, None)
            }
            _ => return None,
        })
    }

    pub(super) fn dialog_edit(&mut self, i: u16) -> &mut Edit {
        match self.shown.last_mut().and_then(|o| o.values.get_mut(i as usize)) {
            Some(Value::Text(e)) => e,
            _ => unreachable!("这个输入框是按对话框的输入摆的"),
        }
    }

    pub(super) fn area(&mut self, i: u16) -> Option<&mut Area> {
        match self.shown.last_mut()?.values.get_mut(i as usize)? {
            Value::Area(a) => Some(a),
            _ => None,
        }
    }

    /// 正在打字的多行框。
    pub(super) fn focused_area(&mut self) -> Option<&mut Area> {
        match self.focus {
            Some(Do::DialogInput(i)) => self.area(i),
            _ => None,
        }
    }

    /// 拖动滑条到 0 到 1 的哪里。
    pub(super) fn dialog_slide(&mut self, i: u16, to: f32) {
        if let Some(Value::Slide(at)) = self.shown.last_mut().and_then(|o| o.values.get_mut(i as usize)) {
            *at = to.clamp(0.0, 1.0);
        }
    }

    /// 键盘调滑条：一下走一个像素。
    pub(super) fn dialog_nudge(&mut self, i: u16, dir: f32) {
        if let Some(o) = self.shown.last()
            && let Value::Slide(at) = o.values[i as usize]
        {
            let w = o.control(i as usize)[0];
            self.dialog_slide(i, at + dir / (w - 8.0));
        }
    }

    /// 点在文字的 `at`（相对框）上，点到有动作的地方就做；None 是选中了按回车，做第一个（`FocusableTextWidget.keyPressed`）。
    pub(super) fn dialog_text(&mut self, g: &mut Gui, i: u16, at: Option<(f32, f32)>) {
        let found = |w: &Words, g: &mut Gui| match at {
            Some((x, y)) => w.at(g, x, y).cloned(),
            None => w.clicks.iter().flatten().next().map(|c| c.1.clone()),
        };
        if let Some(o) = self.shown.last()
            && let Some(a) = o.words(i as usize).and_then(|w| found(w, g))
        {
            let after = o.dialog.after;
            self.run(g, Some(a), after);
        }
    }

    /// 指着的物品的提示。
    pub(super) fn dialog_tip(&self, g: &mut Gui, cv: &mut Canvas, id: Do) {
        if let Do::DialogItem(i) = id
            && let Some(Part::Item { stack: Some(s), tip: true, .. }) = self.shown.last().and_then(|o| o.body.get(i as usize))
        {
            let lines = crate::gui::screen::stack_lines(g, s);
            crate::gui::screen::item_tooltip(g, cv, s, &lines, g.mouse.0, g.mouse.1);
        }
    }

    pub(super) fn draw_dialog(&mut self, g: &mut Gui, cv: &mut Canvas, wd: &Widget, [x, y, w, h]: [f32; 4], hover: bool, focused: bool) {
        let t = self.opened.elapsed().as_secs_f64();
        match wd.kind {
            Kind::Words(boxed) => {
                if boxed && focused {
                    frame(cv, [x, y, w, h]);
                }
                let top = y + if boxed { PAD } else { 0.0 };
                for (i, l) in wd.lines.iter().enumerate() {
                    let lw = g.line_width(l);
                    g.line(cv, l, x + centered(w, lw), top + i as f32 * ROW, true);
                }
            }
            Kind::Info => {
                if let Some(s) = g.sprite(if hover || focused { "dialog/warning_button_highlighted" } else { "dialog/warning_button" }) {
                    cv.blit(s, x, y, w, h);
                }
            }
            Kind::Item => {
                if let Do::DialogItem(i) = wd.id
                    && let Some(Part::Item { stack: Some(s), count, .. }) = self.shown.last().and_then(|o| o.body.get(i as usize))
                {
                    // 不画个数、耐久条的，当它是全新的一个
                    let s = if *count { s.clone() } else { Stack { count: 1, damage: 0, ..s.clone() } };
                    g.item(cv, s, x, y, 0.0);
                }
                if focused {
                    frame(cv, [x, y, w, h]);
                }
            }
            Kind::Check(on) => {
                let name = format!("widget/checkbox{}{}", if on { "_selected" } else { "" }, if focused { "_highlighted" } else { "" });
                if let Some(s) = g.sprite(&name) {
                    cv.blit(s, x, y, CHECK, CHECK);
                }
                if let Some(l) = wd.lines.first() {
                    let mut l = l.clone();
                    l.0.iter_mut().for_each(|r| r.1 = r.1.or(Some(LABEL & 0xFF_FFFF)));
                    g.line(cv, &l, x + CHECK + 4.0, y + 4.0, true);
                }
            }
            Kind::Slide => {
                let dragged = matches!(wd.id, Do::DialogInput(i) if self.drag == Some(Drag::DialogSlide(i)));
                let edit = dragged || focused && self.slider_edit;
                if let Some(s) = g.sprite(if focused && !edit { "widget/slider_highlighted" } else { "widget/slider" }) {
                    cv.nine_slice(s, x, y, w, h, [1.0; 4], WHITE, false);
                }
                if let Some(s) = g.sprite(if hover || edit { "widget/slider_handle_highlighted" } else { "widget/slider_handle" }) {
                    cv.nine_slice(s, x + (wd.value * (w - 8.0)).floor(), y, 8.0, h, [2.0, 2.0, 2.0, 3.0], WHITE, false);
                }
                if let Some(l) = wd.lines.first() {
                    caption(g, cv, l, [x + 2.0, x + w - 2.0], y + 6.0, t);
                }
            }
            Kind::Area => {
                if let Do::DialogInput(i) = wd.id
                    && let Some(a) = self.area(i)
                {
                    a.draw(g, cv, x, y, focused);
                }
            }
            _ => {}
        }
    }
}

/// 白色的框。
fn frame(cv: &mut Canvas, [x, y, w, h]: [f32; 4]) {
    for [a, b, c, d] in [[x, y, x + w, y + 1.0], [x, y + h - 1.0, x + w, y + h], [x, y, x + 1.0, y + h], [x + w - 1.0, y, x + w, y + h]] {
        cv.fill(a, b, c, d, WHITE);
    }
}

/// 按钮、滑条上带颜色的字，居中；放不下就来回滚。
pub(super) fn caption(g: &mut Gui, cv: &mut Canvas, l: &Line, [x0, x1]: [f32; 2], y: f32, t: f64) {
    let (w, room) = (g.line_width(l), x1 - x0);
    if w <= room {
        return g.line(cv, l, ((x0 + x1) / 2.0 - w / 2.0).floor(), y, true);
    }
    let old = cv.clip(x0, y - 4.0, x1, y + 14.0);
    g.line(cv, l, x0 - scrolled(w - room, t), y, true);
    cv.unclip(old);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns() {
        assert_eq!(grid(&[], 2), (vec![], [0.0, 0.0]));
        // 三个排两列：最后一个居中
        assert_eq!(grid(&[100.0, 50.0, 60.0], 2), (vec![[0.0, 0.0], [102.0, 0.0], [46.0, 22.0]], [152.0, 42.0]));
        // 同一列里窄的居中
        assert_eq!(grid(&[100.0, 40.0], 1).0, [[0.0, 0.0], [30.0, 22.0]]);
        // 最后一行比上面宽：撑开各列
        assert_eq!(grid(&[10.0, 10.0, 10.0, 60.0, 60.0], 3), (vec![[14.0, 0.0], [55.0, 0.0], [97.0, 0.0], [0.0, 22.0], [62.0, 22.0]], [122.0, 42.0]));
        // 列数比按钮多得多
        assert_eq!(grid(&[10.0, 20.0], i32::MAX as usize), (vec![[0.0, 0.0], [12.0, 0.0]], [32.0, 20.0]));
    }

    #[test]
    fn fills_colored_arguments() {
        let red = Line(vec![("红".into(), Some(0xFF_0000))]);
        assert_eq!(compose("%s: %s%%", &[&red, &plain("1")]), Line(vec![("红".into(), Some(0xFF_0000)), (": 1%".into(), None)]));
        assert_eq!(compose("%2$s-%1$s", &[&plain("a"), &plain("b")]).to_string(), "b-a");
        assert_eq!(compose("100%", &[]).to_string(), "100%");
    }

    #[test]
    fn escapes_text_for_commands() {
        assert_eq!(escape("a\"b'c\\d\n\u{1}"), "a\\\"b\\'c\\\\d\\n\\x01");
    }

    #[test]
    fn waiting_counts_seconds() {
        assert_eq!([0, 1, 20, 21, 100, 101].map(waited), [0, 0, 0, 1, 4, 5]);
    }
}
