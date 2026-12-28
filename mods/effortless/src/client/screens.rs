//! 轻松建造的整页界面（AbstractPanelScreen 一族）：设置 → 建造者设置 → 物品随机器预设；图案 → 选模板 → 编辑转换器 / 随机器 → 挑物品；
//! 剪贴板 → 历史。一层叠一层，只画最上面那层；Esc 退一层。
//! 原版的“通用设置”（服务器管理员限制）和“分享给在线玩家”没搬：单人游戏里没有这两样东西。

use glam::DVec3;
use modapi::Stack;
use modapi::building::world;
use modapi::client::GuiGraphics;
use modapi::client::key::KeyInput;
use modapi::client::screen::{Screen as ModScreen, ScreenCtx, Screens};
use std::time::Instant;
use world::BlockId;
use world::blocks::reg;

use super::app::Shared;
use super::pattern::{Axis, Order, Pattern, Source, Target, Transformer};
use super::ui::{Canvas, Clip as Scissor, Edit, Gui, Pen, is_shift};
use super::{Config, Snapshot};

const TITLE: u32 = 0xFF40_4040;
const SLOT: u32 = 0x9F6C_6C6C;
const LIST_BG: u32 = 0xDC00_0000;
const WHITE: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xAAAAAA;
const DARK: u32 = 0x555555;
const GOLD: u32 = 0xFFAA00;

/// 界面改了什么，交给游戏。
pub enum Apply {
    Config(Box<Config>),
    Pattern(Pattern),
    Clip(bool, Snapshot),
}

/// 一次输入。画界面时才拿得到画图接口（量字、翻译），所以先排着，画之前按顺序处理。
pub enum In {
    /// 按着左键拖。
    Move,
    /// 左键按下。
    Down,
    Up,
    Wheel(f32),
    /// 带着按下那时剪贴板里的字（只有 Ctrl+V 才读）。
    Key(KeyInput, Option<String>),
    Release(KeyInput),
    /// 打进来的字。
    Text(String),
    Preedit(String),
}

/// 处理完输入以后要外面做的。
enum Out {
    Click,
    Copy(String),
    Eff(Box<Apply>),
}

/// 子界面关掉时交回给上一层的。
enum Ret {
    /// 选了个模板（还要编辑）。
    Template(Transformer),
    /// 编辑完的转换器。
    Edited(Transformer),
    Item(String),
    Presets(Vec<Transformer>),
    Snapshot(Snapshot),
}

enum Step {
    Stay,
    Push(Panel),
    Back(Option<Ret>),
    All,
}

// ---------------- 小零件 ----------------

/// Button.setBoundsGrid：从下往上第 row 排，横向从 col 开始占 size 宽。
fn grid([l, t, w, h]: [f32; 4], row: f32, col: f32, size: f32) -> [f32; 4] {
    let bw = ((w - (1.0 / size - 1.0) * 4.0 - 12.0) * size).floor();
    let index = (col / size).round();
    [l + index * (bw + 4.0) + 6.0, t + h - row * 24.0 - 26.0, bw, 20.0]
}

fn inside([x, y, w, h]: [f32; 4], (mx, my): (f32, f32)) -> bool {
    mx >= x && my >= y && mx < x + w && my < y + h
}

/// DecimalFormat：最多三位小数，不分组。
fn fmt(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{v:.3}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// formatDouble（#.#）。
fn fmt1(v: f64) -> String {
    let r = (v * 10.0).round() / 10.0;
    if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r:.1}") }
}

fn round_half(v: f64) -> f64 {
    (v * 2.0).round() / 2.0
}

/// roundAllHalf：三个都落在整数上就取整，否则都放到格子中心。
fn round_all_half(p: DVec3) -> [f64; 3] {
    let whole = p.to_array().iter().all(|&v| round_half(v) % 1.0 == 0.0);
    p.to_array().map(|v| if whole { v.round() } else { v.floor() + 0.5 })
}

/// roundHalf(Vector3d)：在格点上就挪到格子中心，否则挪到格点（“移到中心 / 角上”）。
fn swap_center(p: [f64; 3]) -> [f64; 3] {
    let whole = p.iter().all(|&v| round_half(v) % 1.0 == 0.0);
    p.map(|v| if whole { v.floor() + 0.5 } else { v.floor() })
}

/// 原版按钮；不能点的画成灰的。
fn button(g: &mut Gui, cv: &mut Canvas, label: &str, r: [f32; 4], active: bool, color: u32) {
    let [x, y, w, h] = r;
    let over = active && inside(r, g.mouse);
    let sprite = if !active { "minecraft:widget/button_disabled" } else if over { "minecraft:widget/button_highlighted" } else { "minecraft:widget/button" };
    cv.nine_slice(sprite, x, y, w, h, 3.0);
    let tw = g.text_width(label);
    let c = if active { color } else { 0xFFA0_A0A0 };
    let old = cv.clip(x + 2.0, y, x + w - 2.0, y + h);
    g.text(cv, label, x + ((w - tw) / 2.0).floor().max(2.0), y + ((h - 8.0) / 2.0).floor(), c, true);
    cv.unclip(old);
}

/// 放大 k 倍画字（左上角 x, y）。
#[allow(clippy::too_many_arguments)]
fn text_scaled(g: &mut Gui, cv: &mut Canvas, s: &str, x: f32, y: f32, k: f32, color: u32, shadow: bool) {
    cv.push_scale(x, y, k);
    g.text(cv, s, x, y, color, shadow);
    cv.pop();
}

/// 原版的浅灰面板（demo_background：黑描边、左上白高光、右下深灰阴影，圆角一格）。
fn panel(cv: &mut Canvas, x: f32, y: f32, w: f32, h: f32) {
    let (r, b) = (x + w, y + h);
    const K: u32 = 0xFF00_0000;
    const W: u32 = 0xFFFF_FFFF;
    const C: u32 = 0xFFC6_C6C6;
    const S: u32 = 0xFF55_5555;
    // 描边
    cv.fill(x + 2.0, y, r - 3.0, y + 1.0, K);
    cv.fill(x, y + 2.0, x + 1.0, b - 3.0, K);
    cv.fill(x + 3.0, b - 1.0, r - 2.0, b, K);
    cv.fill(r - 1.0, y + 3.0, r, b - 2.0, K);
    cv.fill(x + 1.0, y + 1.0, x + 2.0, y + 2.0, K);
    cv.fill(r - 3.0, y + 1.0, r - 2.0, y + 2.0, K);
    cv.fill(r - 2.0, y + 2.0, r - 1.0, y + 3.0, K);
    cv.fill(x + 1.0, b - 3.0, x + 2.0, b - 2.0, K);
    cv.fill(x + 2.0, b - 2.0, x + 3.0, b - 1.0, K);
    cv.fill(r - 2.0, b - 2.0, r - 1.0, b - 1.0, K);
    // 底色
    cv.fill(x + 1.0, y + 2.0, r - 1.0, b - 3.0, C);
    cv.fill(x + 2.0, y + 1.0, r - 3.0, b - 1.0, C);
    cv.fill(r - 3.0, y + 3.0, r - 1.0, b - 2.0, C);
    cv.fill(x + 3.0, b - 3.0, r - 2.0, b - 1.0, C);
    // 高光、阴影
    cv.fill(x + 2.0, y + 1.0, r - 4.0, y + 3.0, W);
    cv.fill(x + 1.0, y + 2.0, x + 3.0, b - 4.0, W);
    cv.fill(x + 3.0, y + 3.0, x + 4.0, y + 4.0, W);
    cv.fill(x + 4.0, b - 3.0, r - 2.0, b - 1.0, S);
    cv.fill(r - 3.0, y + 4.0, r - 1.0, b - 2.0, S);
    cv.fill(r - 4.0, b - 4.0, r - 3.0, b - 3.0, S);
}

/// TextSlot：底色块、正中一个大写字母（2 倍、灰）、右下角的字（白带影）。
fn text_slot(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, size: f32, message: &str, symbol: Option<&str>) -> f32 {
    let k = size / 18.0;
    let full = if message.is_empty() { size } else { (g.text_width(message) + 3.0).max(size) };
    cv.fill(x, y, x + full, y + size, SLOT);
    let ox = x + full - size;
    if let Some(sym) = symbol {
        let sym: String = sym.chars().take(1).collect::<String>().to_uppercase();
        let w = g.text_width(&sym) * 2.0 * k;
        text_scaled(g, cv, &sym, ox + 9.5 * k - w / 2.0, y + k, 2.0 * k, 0xFF6C_6C6C, false);
    }
    if !message.is_empty() {
        let w = g.text_width(message) * k;
        text_scaled(g, cv, message, ox + 17.0 * k - w, y + 9.0 * k, k, WHITE, true);
    }
    full
}

/// ItemSlot：底色块 + 物品 + 右下角的字。
fn item_slot(g: &mut Gui, cv: &mut Canvas, id: BlockId, x: f32, y: f32, message: &str) {
    cv.fill(x, y, x + 18.0, y + 18.0, SLOT);
    if id != world::AIR {
        g.item(cv, Stack::new(id, 1), x, y);
    }
    if !message.is_empty() {
        let w = g.text_width(message);
        g.text(cv, message, x + 17.0 - w, y + 9.0, WHITE, true);
    }
}

/// 物品名 → 编号（air 也算，随机器里表示“空着”）。
fn item_named(n: &str) -> BlockId {
    reg().item(n).unwrap_or(world::AIR)
}

fn item_title(g: &Gui, n: &str) -> String {
    if n == "air" {
        return g.tr("block.minecraft.air");
    }
    g.item_name(item_named(n))
}

fn summary(g: &mut Gui, title: String, msg: &str) -> Vec<(String, u32)> {
    let mut out = vec![(title, 0xFFFFFF)];
    let shift = g.tr("key.keyboard.left.shift");
    out.push((g.fill("effortless.tooltip.hold_for_summary", &[&shift]), DARK));
    if g.shift {
        out.push((String::new(), 0xFFFFFF));
        out.extend(g.wrap(msg, 200.0).into_iter().map(|l| (l, GRAY)));
    }
    out
}

// ---------------- 数字框（NumberField） ----------------

struct Num {
    edit: Edit,
    min: f64,
    max: f64,
    double: bool,
    step: f64,
}

impl Num {
    fn new(v: f64, min: f64, max: f64, double: bool) -> Self {
        Self { edit: Edit::new(&fmt(v.clamp(min, max)), 32), min, max, double, step: 1.0 }
    }
    fn value(&self) -> f64 {
        self.edit.text().parse().unwrap_or(0.0)
    }
    fn set(&mut self, v: f64) {
        self.edit = Edit::new(&fmt(v.clamp(self.min, self.max)), 32);
    }
    /// 打字以后的过滤（setFilter）：超范围就顶到边上，不是数就退回去。
    fn check(&mut self, before: &str) {
        let t = self.edit.text();
        if t.is_empty() || t == "-" {
            return;
        }
        match t.parse::<f64>() {
            Ok(v) if v < self.min => self.set(self.min),
            Ok(v) if v > self.max => self.set(self.max),
            Ok(_) if !self.double && t.contains('.') => self.edit = Edit::new(before, 32),
            Ok(v) if self.double && (v * 1000.0).fract() != 0.0 => self.edit = Edit::new(before, 32),
            Ok(_) => {}
            Err(_) => self.edit = Edit::new(before, 32),
        }
    }
    fn parts([x, y, w, h]: [f32; 4]) -> [[f32; 4]; 3] {
        [[x, y, 10.0, h], [x + 10.0, y + 1.0, w - 20.0, h - 2.0], [x + w - 10.0, y, 10.0, h]]
    }
    fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, r: [f32; 4], focused: bool) {
        let [minus, field, plus] = Self::parts(r);
        button(g, cv, "-", minus, true, WHITE);
        self.edit.draw(g, field, focused, "");
        button(g, cv, "+", plus, true, WHITE);
    }
    /// 点了：返回 true = 点在输入框上（要拿焦点）。
    fn click(&mut self, g: &mut Gui, r: [f32; 4], m: &Mods) -> Option<bool> {
        let [minus, field, plus] = Self::parts(r);
        let k = if m.shift { 10.0 } else if m.ctrl { 5.0 } else { 1.0 } * self.step;
        if inside(minus, g.mouse) {
            self.set(self.value() - k);
            Some(false)
        } else if inside(plus, g.mouse) {
            self.set(self.value() + k);
            Some(false)
        } else if inside(field, g.mouse) {
            self.edit.click(g, g.mouse.0 - field[0]);
            self.edit.focus();
            Some(true)
        } else {
            None
        }
    }
    fn key(&mut self, k: &KeyInput, paste: Option<&str>, out: &mut Vec<Out>) {
        let before = self.edit.text();
        out.extend(self.edit.key(k, paste).map(Out::Copy));
        self.check(&before);
    }
    fn commit(&mut self, s: &str) {
        let before = self.edit.text();
        self.edit.insert(s);
        self.check(&before);
    }
}

#[derive(Default, Clone, Copy)]
struct Mods {
    shift: bool,
    ctrl: bool,
    alt: bool,
}

// ---------------- 列表（AbstractEntryList） ----------------

#[derive(Default)]
struct List {
    sel: Option<usize>,
    scroll: f32,
    last: Option<(Instant, usize)>,
    double: bool,
    drag: bool,
}

impl List {
    fn entry_w(r: [f32; 4]) -> f32 {
        (r[2] - 8.0).min(282.0)
    }
    /// 每一项的框。
    fn rows(&self, heights: &[f32], r: [f32; 4]) -> Vec<[f32; 4]> {
        let ew = Self::entry_w(r);
        let x = (r[0] + r[2] / 2.0 - ew / 2.0).floor();
        let mut y = r[1] + 4.0 - self.scroll.floor();
        heights
            .iter()
            .map(|&h| {
                let b = [x, y, ew, h];
                y += h;
                b
            })
            .collect()
    }
    fn max_scroll(heights: &[f32], r: [f32; 4]) -> f32 {
        (heights.iter().sum::<f32>() - (r[3] - 4.0)).max(0.0)
    }
    fn clamp(&mut self, heights: &[f32], r: [f32; 4]) {
        self.scroll = self.scroll.clamp(0.0, Self::max_scroll(heights, r));
    }
    fn wheel(&mut self, d: f32, heights: &[f32], r: [f32; 4]) {
        self.scroll -= d * 16.0;
        self.clamp(heights, r);
    }
    fn bar(r: [f32; 4]) -> [f32; 4] {
        [r[0] + r[2] + 2.0, r[1], 6.0, r[3]]
    }
    /// 点了一项：选中它，记下是不是双击（250 毫秒内点同一项）。
    fn click(&mut self, g: &Gui, heights: &[f32], r: [f32; 4]) -> Option<usize> {
        if inside(Self::bar(r), g.mouse) && Self::max_scroll(heights, r) > 0.0 {
            self.drag = true;
            return None;
        }
        if !inside(r, g.mouse) {
            return None;
        }
        let i = self.rows(heights, r).iter().position(|b| inside(*b, g.mouse))?;
        let now = Instant::now();
        self.double = self.last.is_some_and(|(t, j)| j == i && now.duration_since(t).as_millis() <= 250);
        self.last = Some((now, i));
        self.sel = Some(i);
        Some(i)
    }
    fn take_double(&mut self) -> bool {
        std::mem::take(&mut self.double)
    }
    fn drag_to(&mut self, g: &Gui, heights: &[f32], r: [f32; 4]) {
        if !self.drag {
            return;
        }
        let total: f32 = heights.iter().sum();
        let size = (r[3] * r[3] / total.max(1.0)).clamp(32.0, r[3] - 8.0);
        let k = (Self::max_scroll(heights, r)).max(1.0) / (r[3] - size).max(1.0);
        self.scroll = (g.mouse.1 - r[1] - size / 2.0) * k;
        self.clamp(heights, r);
    }
    fn hovered(&self, g: &Gui, heights: &[f32], r: [f32; 4]) -> Option<usize> {
        if !inside(r, g.mouse) {
            return None;
        }
        self.rows(heights, r).iter().position(|b| inside(*b, g.mouse))
    }
    /// 底色、悬停 / 选中的框。返回每项的框（画完内容要 finish）。
    fn begin(&self, g: &Gui, cv: &mut Canvas, heights: &[f32], r: [f32; 4], selection: bool) -> (Vec<[f32; 4]>, Scissor) {
        let [x, y, w, h] = r;
        cv.gradient(x, y, x + w, y + h, LIST_BG, LIST_BG);
        let old = cv.clip(x, y, x + w, y + h);
        let rows = self.rows(heights, r);
        if selection {
            let frame = |cv: &mut Canvas, b: [f32; 4], outer: u32| {
                cv.fill(b[0] - 2.0, b[1] - 2.0, b[0] + b[2] + 2.0, b[1] + b[3] - 2.0, outer);
                cv.fill(b[0] - 1.0, b[1] - 1.0, b[0] + b[2] + 1.0, b[1] + b[3] - 3.0, 0xFF00_0000);
            };
            if let Some(i) = self.hovered(g, heights, r) {
                frame(cv, rows[i], 0xFF80_8080);
            }
            if let Some(i) = self.sel.filter(|&i| i < rows.len()) {
                frame(cv, rows[i], WHITE);
            }
        }
        (rows, old)
    }
    /// 上下的阴影、滚动条。
    fn finish(&self, cv: &mut Canvas, heights: &[f32], r: [f32; 4], old: Scissor, bar: bool) {
        cv.unclip(old);
        let [x, y, w, h] = r;
        cv.gradient(x, y, x + w, y + 4.0, 0xFF00_0000, 0);
        cv.gradient(x, y + h - 4.0, x + w, y + h, 0, 0xFF00_0000);
        if !bar {
            return;
        }
        let max = Self::max_scroll(heights, r);
        let total: f32 = heights.iter().sum::<f32>().max(1.0);
        let size = ((h * h / total).floor()).clamp(32.0, h);
        let top = if max == 0.0 { y } else { (self.scroll.floor() * (h - size) / max).floor() + y };
        let l = x + w + 2.0;
        cv.fill(l, y, l + 6.0, y + h, 0xFF00_0000);
        cv.fill(l, top, l + 6.0, top + size, 0xFF80_8080);
        cv.fill(l, top, l + 5.0, top + size - 1.0, 0xFFC0_C0C0);
    }
    fn move_sel(&mut self, v: &mut [impl Sized], up: bool) {
        let Some(i) = self.sel else { return };
        let j = if up { i.checked_sub(1) } else { (i + 1 < v.len()).then_some(i + 1) };
        if let Some(j) = j {
            v.swap(i, j);
            self.sel = Some(j);
        }
    }
    fn delete<T>(&mut self, v: &mut Vec<T>) {
        let Some(i) = self.sel.filter(|&i| i < v.len()) else { return };
        v.remove(i);
        self.sel = (i < v.len()).then_some(i);
    }
    fn insert<T>(&mut self, v: &mut Vec<T>, t: T) {
        let i = self.sel.map_or(v.len(), |i| (i + 1).min(v.len()));
        v.insert(i, t);
        self.sel = Some(i);
    }
}

// ---------------- 转换器那一项（TransformerList.Entry） ----------------

const TF_H: f32 = 34.0;

fn tf_symbol(t: &Transformer) -> &'static str {
    match t {
        Transformer::Array { .. } => "AT",
        Transformer::Mirror { .. } => "MT",
        Transformer::Radial { .. } => "RT",
        Transformer::Randomizer { .. } => "IR",
    }
}

fn draw_tf(g: &mut Gui, cv: &mut Canvas, t: &Transformer, [x, y, w, _]: [f32; 4]) {
    let old = cv.clip(x, y, x + w, y + TF_H);
    let tr = |k: &str| g.tr(k);
    let title = t.title(&tr);
    g.text(cv, &title, x + 32.0, y + 2.0, WHITE, false);
    let mut dx = x + 32.0;
    let sy = y + 12.0;
    let axis = |a: &Axis| a.name().to_uppercase();
    let mut slots: Vec<(String, String)> = Vec::new();
    match t {
        Transformer::Array { offset, count, .. } => {
            for (i, a) in ["X", "Y", "Z"].iter().enumerate() {
                slots.push((fmt1(offset[i] as f64), a.to_string()));
            }
            slots.push((fmt1(*count as f64), "C".into()));
        }
        Transformer::Mirror { position, axis: ax, size, .. } => {
            for (i, a) in ["X", "Y", "Z"].iter().enumerate() {
                slots.push((fmt1(position[i]), a.to_string()));
            }
            slots.push((axis(ax), "A".into()));
            slots.push((fmt1(*size as f64), "S".into()));
        }
        Transformer::Radial { position, axis: ax, slices, radius, length, .. } => {
            for (i, a) in ["X", "Y", "Z"].iter().enumerate() {
                slots.push((fmt1(position[i]), a.to_string()));
            }
            slots.push((axis(ax), "A".into()));
            slots.push((fmt1(*slices as f64), "S".into()));
            slots.push((fmt1(*radius as f64), "R".into()));
            slots.push((fmt1(*length as f64), "L".into()));
        }
        Transformer::Randomizer { source, chances, .. } => {
            if *source == Source::Customize {
                for (n, c) in chances {
                    item_slot(g, cv, item_named(n), dx, sy, &c.to_string());
                    dx += 20.0;
                }
            }
        }
    }
    for (v, s) in &slots {
        dx += text_slot(g, cv, dx, sy, 18.0, v, Some(s)) + 2.0;
    }
    cv.unclip(old);
    // 30×30 的种类方块放大画，不受裁剪（裁剪框不跟着缩放）
    text_slot(g, cv, x, y, 30.0, tf_symbol(t), None);
}

/// 只显示一项、不能选、没有滚动条的那个小列表（编辑界面顶上）。
fn draw_tf_head(g: &mut Gui, cv: &mut Canvas, t: &Transformer, l: f32, top: f32, w: f32) {
    let r = [l + 6.0, top + 18.0, w - 12.0, 38.0];
    let list = List::default();
    let (rows, old) = list.begin(g, cv, &[TF_H], r, false);
    draw_tf(g, cv, t, rows[0]);
    list.finish(cv, &[TF_H], r, old, false);
}

// ---------------- 设置项（SettingOptionsList） ----------------

enum Kind {
    Switch(bool),
    Int(Num),
    Pos(Num),
    Axis(Axis),
    /// 点了开子界面的按钮（字）。
    Tab(String),
}

struct Row {
    title: String,
    symbol: Option<&'static str>,
    kind: Kind,
}

struct Opts {
    rows: Vec<Row>,
    list: List,
    icon: bool,
    focus: Option<usize>,
}

enum OptHit {
    Changed,
    Tab,
}

impl Opts {
    fn new(rows: Vec<Row>, icon: bool) -> Self {
        Self { rows, list: List::default(), icon, focus: None }
    }
    fn heights(&self) -> Vec<f32> {
        vec![24.0; self.rows.len()]
    }
    /// 右边控件的框（数字框 / 按钮），位置项另有“.0/.5”按钮。
    fn control(b: [f32; 4], pos: bool) -> ([f32; 4], [f32; 4]) {
        let right = b[0] + b[2];
        if pos { ([right - 92.0, b[1], 72.0, 20.0], [right - 20.0, b[1], 20.0, 20.0]) } else { ([right - 72.0, b[1], 72.0, 20.0], [0.0; 4]) }
    }
    fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, r: [f32; 4]) {
        let hs = self.heights();
        let (rows, old) = self.list.begin(g, cv, &hs, r, false);
        for (i, (row, b)) in self.rows.iter_mut().zip(rows).enumerate() {
            if b[1] + 24.0 < r[1] || b[1] > r[1] + r[3] {
                continue;
            }
            let inner = if self.icon { b[0] + 20.0 } else { b[0] };
            if self.icon {
                text_slot(g, cv, b[0] + 1.0, b[1] + 1.0, 18.0, "", row.symbol);
            }
            let (c, round) = Self::control(b, matches!(row.kind, Kind::Pos(_)));
            let tw = c[0] - inner - 8.0;
            let o2 = cv.clip(inner + 4.0, b[1], inner + 4.0 + tw, b[1] + 24.0);
            g.text(cv, &row.title, inner + 4.0, b[1] + 6.0, WHITE, true);
            cv.unclip(o2);
            match &mut row.kind {
                Kind::Switch(v) => {
                    let (s, col) = if *v { (g.tr("effortless.option.on"), 0xFF55_FF55) } else { (g.tr("effortless.option.off"), 0xFFFF_5555) };
                    button(g, cv, &s, c, true, col);
                }
                Kind::Int(n) => n.draw(g, cv, c, self.focus == Some(i)),
                Kind::Pos(n) => {
                    n.draw(g, cv, c, self.focus == Some(i));
                    let s = if round_half(n.value()) % 1.0 == 0.0 { ".0" } else { ".5" };
                    button(g, cv, s, round, true, WHITE);
                }
                Kind::Axis(a) => button(g, cv, &a.name().to_uppercase(), c, true, WHITE),
                Kind::Tab(s) => {
                    let s = s.clone();
                    button(g, cv, &s, c, true, WHITE);
                }
            }
        }
        self.list.finish(cv, &hs, r, old, true);
    }
    fn click(&mut self, g: &mut Gui, r: [f32; 4], m: &Mods) -> Option<OptHit> {
        let hs = self.heights();
        if !inside(r, g.mouse) {
            self.list.click(g, &hs, r);
            return None;
        }
        let rows = self.list.rows(&hs, r);
        let i = rows.iter().position(|b| inside(*b, g.mouse))?;
        let b = rows[i];
        let (c, round) = Self::control(b, matches!(self.rows[i].kind, Kind::Pos(_)));
        self.focus = None;
        match &mut self.rows[i].kind {
            Kind::Switch(v) if inside(c, g.mouse) => *v = !*v,
            Kind::Axis(a) if inside(c, g.mouse) => *a = a.next(),
            Kind::Tab(_) if inside(c, g.mouse) => return Some(OptHit::Tab),
            Kind::Pos(n) if inside(round, g.mouse) => {
                let v = n.value();
                n.set(if round_half(v) % 1.0 == 0.0 { v.floor() + 0.5 } else { v.floor() });
            }
            Kind::Int(n) | Kind::Pos(n) => match n.click(g, c, m) {
                Some(true) => self.focus = Some(i),
                Some(false) => {}
                None => return None,
            },
            _ => return None,
        }
        Some(OptHit::Changed)
    }
    fn field(&mut self) -> Option<&mut Num> {
        match &mut self.rows.get_mut(self.focus?)?.kind {
            Kind::Int(n) | Kind::Pos(n) => Some(n),
            _ => None,
        }
    }
    fn field_rect(&self, r: [f32; 4]) -> Option<[f32; 4]> {
        let i = self.focus?;
        let b = *self.list.rows(&self.heights(), r).get(i)?;
        let (c, _) = Self::control(b, matches!(self.rows[i].kind, Kind::Pos(_)));
        Some(Num::parts(c)[1])
    }
    fn int(&self, i: usize) -> i32 {
        match &self.rows[i].kind {
            Kind::Int(n) | Kind::Pos(n) => n.value() as i32,
            _ => 0,
        }
    }
    fn real(&self, i: usize) -> f64 {
        match &self.rows[i].kind {
            Kind::Int(n) | Kind::Pos(n) => n.value(),
            _ => 0.0,
        }
    }
    fn flag(&self, i: usize) -> bool {
        matches!(self.rows[i].kind, Kind::Switch(true))
    }
    fn axis(&self, i: usize) -> Axis {
        match self.rows[i].kind {
            Kind::Axis(a) => a,
            _ => Axis::Y,
        }
    }
}

fn int_row(g: &Gui, title: &str, symbol: Option<&'static str>, v: i32, min: i32, max: i32) -> Row {
    Row { title: g.tr(title), symbol, kind: Kind::Int(Num::new(v as f64, min as f64, max as f64, false)) }
}

// ---------------- 各个界面 ----------------

enum Panel {
    Settings,
    Builder(Builder),
    Presets(Presets),
    Pattern(PatternPanel),
    Select(Select),
    Edit(EditTf),
    Random(Random),
    Picker(Picker),
    Clip(Clip),
    History(History),
}

struct Builder {
    cfg: Config,
    opts: Opts,
}

struct Presets {
    list: List,
    items: Vec<Transformer>,
    editing: bool,
}

struct PatternPanel {
    pattern: Pattern,
    list: List,
    editing: Option<usize>,
}

struct Select {
    tab: usize,
    list: List,
    all: Vec<Transformer>,
}

struct EditTf {
    t: Transformer,
    opts: Opts,
}

struct Random {
    t: Transformer,
    list: List,
    nums: Vec<Num>,
    focus: Option<usize>,
}

struct Picker {
    search: Edit,
    list: List,
    items: Vec<String>,
}

struct Clip {
    on: bool,
    snapshot: Snapshot,
}

struct History {
    list: List,
}

const TYPES: [&str; 4] = ["array", "mirror", "radial", "randomizer"];

fn built_in(t: &Transformer) -> bool {
    t.name().starts_with("effortless.")
}

fn randomizer_parts(t: &Transformer) -> (Order, Target, Source, Vec<(String, u8)>) {
    match t {
        Transformer::Randomizer { order, target, source, chances, .. } => (*order, *target, *source, chances.clone()),
        _ => (Order::Sequence, Target::Single, Source::Customize, Vec::new()),
    }
}

impl Panel {
    fn size(&self) -> (f32, f32) {
        match self {
            Panel::Settings => (192.0, 72.0),
            Panel::Pattern(p) if !p.pattern.enabled => (192.0, 72.0),
            Panel::Random(r) if randomizer_parts(&r.t).2 != Source::Customize => (264.0, 134.0),
            _ => (264.0, 238.0),
        }
    }

    fn title(&self) -> &'static str {
        match self {
            Panel::Settings => "effortless.settings.title",
            Panel::Builder(_) => "effortless.builder_settings.title",
            Panel::Presets(_) => "effortless.transformer_presets.title",
            Panel::Pattern(_) => "effortless.pattern.title",
            Panel::Select(_) => "effortless.transformer.template_select.title",
            Panel::Edit(_) => "effortless.transformer.edit.title",
            Panel::Random(_) => "effortless.transformer.randomizer.edit.title",
            Panel::Picker(_) => "effortless.item.picker.title",
            Panel::Clip(_) => "effortless.clipboard.edit.title",
            Panel::History(_) => "effortless.structure_snapshots_history.title",
        }
    }

    fn builder(g: &Gui, cfg: &Config) -> Self {
        let n = cfg.presets.iter().filter(|t| matches!(t, Transformer::Randomizer { .. })).count();
        let rows = vec![
            Row { title: g.tr("effortless.render_settings.show_block_preview"), symbol: None, kind: Kind::Switch(cfg.preview) },
            int_row(g, "effortless.render_settings.max_render_volume", None, cfg.max_render as i32, 0, 4096),
            int_row(g, "effortless.builder_settings.reserved_tool_durability", None, cfg.reserved as i32, 0, 32),
            Row { title: g.tr("effortless.builder_settings.passive_mode"), symbol: None, kind: Kind::Switch(cfg.passive) },
            Row { title: g.tr("effortless.pattern_settings.item_randomizer_presets"), symbol: None, kind: Kind::Tab(g.fill("effortless.pattern_settings.presets", &[&n.to_string()])) },
        ];
        Panel::Builder(Builder { cfg: cfg.clone(), opts: Opts::new(rows, false) })
    }

    fn edit(g: &Gui, t: Transformer) -> Self {
        if matches!(t, Transformer::Randomizer { .. }) {
            let nums = randomizer_parts(&t).3.iter().map(|(_, c)| Num::new(*c as f64, 0.0, 127.0, false)).collect();
            return Panel::Random(Random { t, list: List::default(), nums, focus: None });
        }
        let pos = |p: &[f64; 3]| -> Vec<Row> {
            ["x", "y", "z"]
                .iter()
                .zip(["X", "Y", "Z"])
                .enumerate()
                .map(|(i, (a, s))| Row { title: g.tr(&format!("effortless.position.{a}")), symbol: Some(s), kind: Kind::Pos(Num::new(p[i], -3e7, 3e7, true)) })
                .collect()
        };
        let rows = match &t {
            Transformer::Array { offset, count, .. } => vec![
                int_row(g, "effortless.transformer.array.offset.x", Some("X"), offset[0], i32::MIN, i32::MAX),
                int_row(g, "effortless.transformer.array.offset.y", Some("Y"), offset[1], i32::MIN, i32::MAX),
                int_row(g, "effortless.transformer.array.offset.z", Some("Z"), offset[2], i32::MIN, i32::MAX),
                int_row(g, "effortless.transformer.array.count", Some("C"), *count, 1, 32767),
            ],
            Transformer::Mirror { position, axis, size, .. } => {
                let mut v = pos(position);
                v.push(Row { title: g.tr("effortless.transformer.mirror.axis"), symbol: Some("A"), kind: Kind::Axis(*axis) });
                v.push(int_row(g, "effortless.transformer.mirror.size", Some("S"), *size, 1, 1024));
                v
            }
            Transformer::Radial { position, axis, slices, radius, length, .. } => {
                let mut v = pos(position);
                v.push(Row { title: g.tr("effortless.transformer.radial.axis"), symbol: Some("A"), kind: Kind::Axis(*axis) });
                v.push(int_row(g, "effortless.transformer.radial.slices", Some("S"), *slices, 2, 2880));
                v.push(int_row(g, "effortless.transformer.radial.radius", Some("R"), *radius, 1, 1024));
                v.push(int_row(g, "effortless.transformer.radial.length", Some("L"), *length, 1, 1024));
                v
            }
            Transformer::Randomizer { .. } => unreachable!(),
        };
        Panel::Edit(EditTf { t, opts: Opts::new(rows, true) })
    }

    fn picker(g: &Gui) -> Self {
        let mut p = Picker { search: Edit::new("", 255), list: List::default(), items: Vec::new() };
        p.refresh(g);
        Panel::Picker(p)
    }
}

impl EditTf {
    fn positional(&self) -> bool {
        matches!(self.t, Transformer::Mirror { .. } | Transformer::Radial { .. })
    }
    /// 设置项 → 转换器；没在打字的位置框规整到半格。
    fn sync(&mut self) {
        let o = &self.opts;
        let p = |o: &Opts| [0, 1, 2].map(|i| round_half(o.real(i)));
        match &mut self.t {
            Transformer::Array { offset, count, .. } => {
                *offset = [o.int(0), o.int(1), o.int(2)];
                *count = o.int(3);
            }
            Transformer::Mirror { position, axis, size, .. } => {
                *position = p(o);
                *axis = o.axis(3);
                *size = o.int(4);
            }
            Transformer::Radial { position, axis, slices, radius, length, .. } => {
                *position = p(o);
                *axis = o.axis(3);
                *slices = o.int(4);
                *radius = o.int(5);
                *length = o.int(6);
            }
            Transformer::Randomizer { .. } => {}
        }
        let focus = self.opts.focus;
        for (i, row) in self.opts.rows.iter_mut().enumerate() {
            if let Kind::Pos(n) = &mut row.kind
                && focus != Some(i)
                && n.value() != round_half(n.value())
            {
                let v = round_half(n.value());
                n.set(v);
            }
        }
    }
    fn set_position(&mut self, p: [f64; 3]) {
        for i in 0..3 {
            if let Kind::Pos(n) = &mut self.opts.rows[i].kind {
                n.set(p[i]);
            }
        }
        self.sync();
    }
    fn position(&self) -> [f64; 3] {
        match &self.t {
            Transformer::Mirror { position, .. } | Transformer::Radial { position, .. } => *position,
            _ => [0.0; 3],
        }
    }
    fn list_rect(&self, [l, t, w, h]: [f32; 4]) -> [f32; 4] {
        let rows = if self.positional() { 54.0 } else { 30.0 };
        [l + 6.0, t + 18.0 + 38.0 + 4.0, w - 20.0, h - 18.0 - 38.0 - 4.0 - rows]
    }
}

impl Random {
    fn chances(&self) -> Vec<(String, u8)> {
        randomizer_parts(&self.t).3
    }
    fn set_chances(&mut self, v: Vec<(String, u8)>) {
        if let Transformer::Randomizer { chances, .. } = &mut self.t {
            *chances = v;
        }
    }
    fn list_rect([l, t, w, h]: [f32; 4]) -> [f32; 4] {
        [l + 6.0, t + 52.0 + 38.0 + 18.0, w - 20.0, h - 18.0 - 52.0 - 38.0 - 54.0]
    }
    /// 数字框里的数写回概率。
    fn sync(&mut self) {
        let mut v = self.chances();
        for (c, n) in v.iter_mut().zip(&self.nums) {
            c.1 = n.value().clamp(0.0, 127.0) as u8;
        }
        self.set_chances(v);
    }
    fn customize(&self) -> bool {
        randomizer_parts(&self.t).2 == Source::Customize
    }
}

impl Picker {
    /// setSearchResult：# 开头按标签找，否则按名字（空气永远在最前面）。
    fn refresh(&mut self, g: &Gui) {
        let q = self.search.text().to_lowercase();
        let r = reg();
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        if !q.starts_with('#') && g.tr("block.minecraft.air").to_lowercase().contains(&q) {
            out.push("air".to_string());
        }
        for tab in r.tabs.iter() {
            for &i in tab {
                let it = &r.items[i as usize];
                if it.block.is_none() || !seen.insert(i) {
                    continue;
                }
                let ok = match q.strip_prefix('#') {
                    Some(tag) => r.tag(it.id, tag.trim()),
                    None => g.item_name(it.id).to_lowercase().contains(&q) || it.name.contains(&q),
                };
                if ok {
                    out.push(it.name.to_string());
                }
            }
        }
        self.items = out;
        self.list.sel = None;
        self.list.scroll = 0.0;
    }
    fn list_rect([l, t, w, h]: [f32; 4]) -> [f32; 4] {
        [l + 6.0, t + 42.0, w - 20.0, h - 72.0]
    }
}

// ---------------- 结构快照的小立体图（StructureSnapshotWidget） ----------------

/// 斜 45°、俯 30° 看过去，每格画它的物品图标（原版物品栏里方块图标就是这个角度），远的先画。
fn draw_snapshot(g: &mut Gui, cv: &mut Canvas, s: &Snapshot, [x, y, w, h]: [f32; 4], bg: u32) {
    cv.gradient(x, y, x + w, y + h, bg, bg);
    if s.ids.is_empty() {
        return;
    }
    let r = reg();
    let lo = s.ids.iter().fold(s.ids[0].0, |a, (p, _)| a.min(*p)).as_vec3();
    let hi = s.ids.iter().fold(s.ids[0].0, |a, (p, _)| a.max(*p)).as_vec3();
    let c = (lo + hi) / 2.0;
    let (s45, c30, s30) = (std::f32::consts::FRAC_1_SQRT_2, 0.866_025_4, 0.5);
    // 屏幕上：右 = (z − x)·cos45，上 = y·cos30 + (x + z)·sin45·sin30（单位：一格的边长）
    let mut cells: Vec<(f32, f32, f32, i32, BlockId)> = s
        .ids
        .iter()
        .filter_map(|(p, id)| {
            let item = r.item_id(*id)?;
            let d = p.as_vec3() - c;
            let sx = (d.z - d.x) * s45;
            let sy = d.y * c30 + (d.x + d.z) * s45 * s30;
            Some((sx, sy, d.x + d.z, p.y, item))
        })
        .collect();
    if cells.is_empty() {
        return;
    }
    // 远的（x+z 大）先画，同样远的低的先画
    cells.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.3.cmp(&b.3)));
    let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for (sx, sy, ..) in &cells {
        x0 = x0.min(*sx);
        x1 = x1.max(*sx);
        y0 = y0.min(*sy);
        y1 = y1.max(*sy);
    }
    // 一格边长 10 像素时图标 16 像素；整体缩到框里
    let span_x = (x1 - x0) * 10.0 + 16.0;
    let span_y = (y1 - y0) * 10.0 + 16.0;
    let k = (w / span_x).min(h / span_y).min(4.0);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    for (sx, sy, _, _, id) in cells {
        let px = cx + (sx - mx) * 10.0 * k - 8.0 * k;
        let py = cy - (sy - my) * 10.0 * k - 8.0 * k;
        cv.push_scale(px, py, k);
        g.item(cv, Stack::new(id, 1), px, py);
        cv.pop();
    }
}

/// getItems：每种物品几个。
fn snapshot_items(s: &Snapshot) -> Vec<(BlockId, u32)> {
    let mut out: Vec<(BlockId, u32)> = Vec::new();
    for (_, id) in &s.ids {
        let Some(item) = reg().item_id(*id) else { continue };
        match out.iter_mut().find(|e| e.0 == item) {
            Some(e) => e.1 += 1,
            None => out.push((item, 1)),
        }
    }
    out
}

fn snapshot_h(s: &Snapshot, selected: bool) -> f32 {
    if selected { 70.0 + ((snapshot_items(s).len() as f32 + 8.0) / 9.0).floor().max(2.0) * 20.0 - 40.0 } else { 72.0 }
}

/// 看着像 UUID 的一串（原版每次随机一个；这里按存的时间算，稳定些）。
fn fake_uuid(t: i64) -> String {
    let mut h = t as u64 ^ 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        h ^= h >> 33;
        h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        h ^= h >> 33;
        h
    };
    let (a, b) = (next(), next());
    format!("{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}", a >> 32, (a >> 16) & 0xFFFF, a & 0xFFF, (b >> 48) & 0x3FFF | 0x8000, b & 0xFFFF_FFFF_FFFF)
}

// ---------------- 接到引擎的界面上 ----------------

/// 打开着的一叠界面。
pub struct SettingsScreen {
    app: Shared,
    screens: Screens,
    inner: Screen,
    queue: Vec<((f32, f32), In)>,
    mouse: (f32, f32),
    last: Option<Instant>,
    /// 剪贴板历史看到第几次改动了。
    history: u32,
    /// 截图自测要摆的那一页，第一次画时换上。
    test: Option<String>,
}

impl SettingsScreen {
    pub fn new(app: Shared, screens: Screens, inner: Screen, history: u32) -> Self {
        Self { app, screens, inner, queue: Vec::new(), mouse: (0.0, 0.0), last: None, history, test: None }
    }
    pub(super) fn with_test(mut self, what: &str) -> Self {
        self.test = Some(what.to_owned());
        self
    }
    fn push(&mut self, e: In) -> bool {
        self.queue.push((self.mouse, e));
        true
    }
    fn at(&mut self, x: f64, y: f64) {
        self.mouse = (x as f32, y as f32);
    }
}

impl ModScreen for SettingsScreen {
    fn id(&self) -> &str {
        "effortless:settings"
    }
    fn init(&mut self, _: &mut ScreenCtx) {}
    fn is_pause_screen(&self) -> bool {
        false
    }
    fn render(&mut self, g: &mut dyn GuiGraphics, mx: i32, my: i32, _: f32) {
        let now = Instant::now();
        let dt = self.last.replace(now).map_or(0.0, |t| (now - t).as_secs_f64());
        {
            let a = self.app.lock();
            if a.history_version != self.history {
                self.history = a.history_version;
                self.inner.set_history(&a.cfg);
            }
        }
        let mut out = Vec::new();
        let pen = Pen::new(g);
        let (mut gui, mut cv) = pen.split((mx as f32, my as f32), self.inner.mods.shift);
        if let Some(what) = self.test.take() {
            let a = self.app.lock();
            self.inner = Screen::test(&gui, &what, &a.cfg, &a.eff.pattern, a.at);
        }
        let mouse = gui.mouse;
        for (at, e) in std::mem::take(&mut self.queue) {
            gui.mouse = at;
            self.inner.input(&mut gui, e, &mut out);
        }
        gui.mouse = mouse;
        if self.inner.frame(&gui, dt, &mut out) {
            self.screens.close();
        } else {
            self.inner.draw(&mut gui, &mut cv);
        }
        for o in out {
            match o {
                Out::Click => self.screens.play_down_sound(),
                Out::Copy(s) => self.screens.set_clipboard(s),
                Out::Eff(a) => self.app.lock().apply(*a),
            }
        }
    }
    fn key_pressed(&mut self, k: &KeyInput, cx: &mut ScreenCtx) -> bool {
        /// V 的键码。
        const V: i32 = 25;
        let paste = if k.mods.ctrl && k.key == V { (cx.clipboard)() } else { None };
        self.push(In::Key(*k, paste))
    }
    fn key_released(&mut self, k: &KeyInput) -> bool {
        self.push(In::Release(*k))
    }
    fn char_typed(&mut self, ch: char) -> bool {
        self.push(In::Text(ch.into()))
    }
    fn preedit(&mut self, text: &str) {
        self.push(In::Preedit(text.into()));
    }
    fn text_field(&self) -> Option<[i32; 4]> {
        self.inner.typing().map(|r| r.map(|v| v as i32))
    }
    fn mouse_clicked(&mut self, x: f64, y: f64, button: i32) -> bool {
        self.at(x, y);
        button == 1 && self.push(In::Down)
    }
    fn mouse_released(&mut self, x: f64, y: f64, _: i32) -> bool {
        self.at(x, y);
        self.push(In::Up)
    }
    fn mouse_dragged(&mut self, x: f64, y: f64, _: i32, _: f64, _: f64) -> bool {
        self.at(x, y);
        self.push(In::Move)
    }
    fn mouse_scrolled(&mut self, x: f64, y: f64, d: f64) -> bool {
        self.at(x, y);
        self.push(In::Wheel(d as f32))
    }
    /// Esc 先退一层，最底下一层才关。
    fn on_close(&mut self, screens: &Screens) {
        if !self.inner.back() {
            screens.close();
        }
    }
}

// ---------------- 整个界面 ----------------

struct Layer {
    panel: Panel,
    /// 打开动画（刻，0→4）。
    anim: f32,
    leaving: Option<Leave>,
}

enum Leave {
    Back(Option<Ret>),
    All,
}

pub struct Screen {
    stack: Vec<Layer>,
    cfg: Config,
    player: DVec3,
    mods: Mods,
    /// 上一帧的界面尺寸（输入法框位置用）。
    gsize: (f32, f32),
}

/// 一个按钮：框、字、字色、能不能点、提示。
struct B {
    r: [f32; 4],
    label: String,
    color: u32,
    active: bool,
    id: u8,
    tip: Vec<(String, u32)>,
}

fn b(r: [f32; 4], label: String, active: bool, id: u8) -> B {
    B { r, label, color: WHITE, active, id, tip: Vec::new() }
}

impl Screen {
    fn new(panel: Panel, cfg: &Config, player: DVec3) -> Self {
        Self { stack: vec![Layer { panel, anim: 0.0, leaving: None }], cfg: cfg.clone(), player, mods: Mods::default(), gsize: (0.0, 0.0) }
    }

    pub fn settings(cfg: &Config, player: DVec3) -> Self {
        Self::new(Panel::Settings, cfg, player)
    }

    pub fn pattern(p: &Pattern, cfg: &Config, player: DVec3) -> Self {
        Self::new(Panel::Pattern(PatternPanel { pattern: p.clone(), list: List::default(), editing: None }), cfg, player)
    }

    pub fn clipboard(on: bool, s: &Snapshot, cfg: &Config, player: DVec3) -> Self {
        Self::new(Panel::Clip(Clip { on, snapshot: s.clone() }), cfg, player)
    }

    /// 历史有了新的（剪贴板复制了东西）。
    pub fn set_history(&mut self, cfg: &Config) {
        self.cfg.history = cfg.history.clone();
    }

    fn frame_of(&self, g: &Gui) -> [f32; 4] {
        self.frame_at(g.size)
    }

    fn frame_at(&self, size: (f32, f32)) -> [f32; 4] {
        let (w, h) = self.stack.last().map_or((0.0, 0.0), |l| l.panel.size());
        let l = (size.0 / 2.0).floor() - (w / 2.0).floor();
        let t = (size.1 / 2.0).floor() - (h / 2.0).floor();
        [l, t, w, h]
    }

    /// Esc：退一层；已经是最底下一层返回 false（整个关掉）。
    pub fn back(&mut self) -> bool {
        if self.stack.len() <= 1 {
            return false;
        }
        if let Some(l) = self.stack.last_mut() {
            l.leaving.get_or_insert(Leave::Back(None));
        }
        true
    }

    pub fn typing(&self) -> Option<[f32; 4]> {
        let f = self.frame_at(self.gsize);
        match &self.stack.last()?.panel {
            Panel::Builder(b) => b.opts.field_rect([f[0] + 6.0, f[1] + 18.0, f[2] - 20.0, f[3] - 48.0]),
            Panel::Edit(e) => e.opts.field_rect(e.list_rect(f)),
            Panel::Random(r) => {
                let i = r.focus?;
                let lr = Random::list_rect(f);
                let row = *r.list.rows(&vec![24.0; r.nums.len()], lr).get(i)?;
                Some(Num::parts([row[0] + row[2] - 48.0, row[1] + 1.0, 48.0, 18.0])[1])
            }
            Panel::Picker(_) => Some([f[0] + 6.0, f[1] + 18.0, f[2] - 12.0, 20.0]),
            _ => None,
        }
    }

    /// 每帧：开关动画。返回 true = 整个关掉。
    pub fn frame(&mut self, g: &Gui, dt: f64, out: &mut Vec<Out>) -> bool {
        let Some(top) = self.stack.last_mut() else { return true };
        let d = dt as f32 * 20.0;
        if top.leaving.is_some() {
            top.anim = (top.anim - d).max(0.0);
            if top.anim == 0.0 {
                let l = self.stack.pop().unwrap();
                match l.leaving.unwrap() {
                    Leave::All => return true,
                    Leave::Back(ret) => {
                        if self.stack.is_empty() {
                            return true;
                        }
                        if let Some(r) = ret {
                            let top = self.stack.last_mut().unwrap();
                            let step = receive(g, &mut top.panel, r, out);
                            self.step(step);
                        }
                    }
                }
            }
        } else {
            top.anim = (top.anim + d).min(4.0);
        }
        false
    }

    fn step(&mut self, s: Step) {
        match s {
            Step::Stay => {}
            Step::Push(p) => self.stack.push(Layer { panel: p, anim: 0.0, leaving: None }),
            Step::Back(r) => {
                if let Some(l) = self.stack.last_mut() {
                    l.leaving = Some(Leave::Back(r));
                }
            }
            Step::All => {
                if let Some(l) = self.stack.last_mut() {
                    l.leaving = Some(Leave::All);
                }
            }
        }
    }

    fn buttons(&self, g: &mut Gui, f: [f32; 4]) -> Vec<B> {
        let Some(top) = self.stack.last() else { return Vec::new() };
        let tr = |g: &Gui, k: &str| g.tr(k);
        match &top.panel {
            Panel::Settings => {
                let mut v = b(grid(f, 1.0, 0.0, 1.0), tr(g, "effortless.builder_settings.title"), true, 1);
                let msg = g.fill("effortless.builder_settings.tooltip", &["[options.json]"]);
                v.tip = summary(g, tr(g, "effortless.builder_settings.title"), &msg);
                vec![v, b(grid(f, 0.0, 0.0, 1.0), tr(g, "effortless.button.done"), true, 0)]
            }
            Panel::Builder(_) => vec![b(grid(f, 0.0, 0.0, 0.5), tr(g, "effortless.button.cancel"), true, 0), b(grid(f, 0.0, 0.5, 0.5), tr(g, "effortless.button.save"), true, 1)],
            Panel::Presets(p) => {
                let sel = p.list.sel.and_then(|i| p.items.get(i));
                let own = sel.is_some_and(|t| !built_in(t));
                let mut edit = b(grid(f, 1.0, 0.0, 0.25), tr(g, "effortless.button.edit"), own, 2);
                let mut del = b(grid(f, 1.0, 0.25, 0.25), tr(g, "effortless.button.delete"), own, 3);
                if sel.is_some_and(built_in) {
                    edit.tip = vec![(tr(g, "effortless.transformer.edit.tooltip.cannot_edit_built_in.title"), 0xFFFFFF)];
                    edit.tip.extend(g.wrap(&tr(g, "effortless.transformer.edit.tooltip.cannot_edit_built_in.message"), 200.0).into_iter().map(|l| (l, GRAY)));
                    del.tip = vec![(tr(g, "effortless.transformer.delete.tooltip.cannot_delete_built_in.title"), 0xFFFFFF)];
                    del.tip.extend(g.wrap(&tr(g, "effortless.transformer.delete.tooltip.cannot_delete_built_in.message"), 200.0).into_iter().map(|l| (l, GRAY)));
                }
                let mut add = b(grid(f, 1.0, 0.75, 0.25), tr(g, "effortless.button.add"), true, 5);
                add.tip = vec![(tr(g, "effortless.transformer.add.tooltip.random.title"), 0xFFFFFF)];
                add.tip.extend(g.wrap(&tr(g, "effortless.transformer.add.tooltip.random.message"), 200.0).into_iter().map(|l| (l, GRAY)));
                vec![
                    edit,
                    del,
                    b(grid(f, 1.0, 0.5, 0.25), tr(g, "effortless.button.clear"), true, 4),
                    add,
                    b(grid(f, 0.0, 0.0, 0.5), tr(g, "effortless.button.cancel"), true, 0),
                    b(grid(f, 0.0, 0.5, 0.5), tr(g, "effortless.button.save"), true, 1),
                ]
            }
            Panel::Pattern(p) => {
                let on = p.pattern.enabled;
                let head = [f[0], f[1], f[2], 48.0];
                let toggle = if on { "effortless.pattern.button.disable" } else { "effortless.pattern.button.enable" };
                let mut v = vec![b(grid(head, 0.0, 0.0, 1.0), tr(g, toggle), true, 1), b(grid(f, 0.0, 0.0, 1.0), tr(g, "effortless.button.done"), true, 0)];
                if on {
                    let n = p.pattern.transformers.len();
                    let sel = p.list.sel.filter(|&i| i < n);
                    if self.mods.alt {
                        v.push(b(grid(f, 1.0, 0.0, 0.25), tr(g, "effortless.button.up"), sel.is_some_and(|i| i > 0), 2));
                        v.push(b(grid(f, 1.0, 0.25, 0.25), tr(g, "effortless.button.down"), sel.is_some_and(|i| i + 1 < n), 3));
                    } else {
                        v.push(b(grid(f, 1.0, 0.0, 0.25), tr(g, "effortless.button.edit"), sel.is_some(), 4));
                        v.push(b(grid(f, 1.0, 0.25, 0.25), tr(g, "effortless.button.delete"), sel.is_some(), 5));
                    }
                    v.push(b(grid(f, 1.0, 0.5, 0.25), tr(g, "effortless.button.clear"), true, 6));
                    v.push(b(grid(f, 1.0, 0.75, 0.25), tr(g, "effortless.button.add"), n < 4, 7));
                }
                v
            }
            Panel::Select(s) => {
                let head = [f[0], f[1], f[2], 48.0];
                let mut v = vec![
                    b(grid(f, 0.0, 0.0, 0.5), tr(g, "effortless.button.cancel"), true, 0),
                    b(grid(f, 0.0, 0.5, 0.5), tr(g, "effortless.transformer.template_select.use_template"), s.list.sel.is_some(), 1),
                ];
                for (i, k) in TYPES.iter().enumerate() {
                    v.push(b(grid(head, 0.0, i as f32 / 4.0, 0.25), tr(g, &format!("effortless.transformer.{k}.title")), i != s.tab, 10 + i as u8));
                }
                v
            }
            Panel::Edit(e) => {
                let mut v = vec![b(grid(f, 0.0, 0.0, 0.5), tr(g, "effortless.transformer.edit.cancel"), true, 0), b(grid(f, 0.0, 0.5, 0.5), tr(g, "effortless.transformer.edit.save"), true, 1)];
                if e.positional() {
                    v.push(b(grid(f, 1.0, 0.0, 0.5), tr(g, "effortless.position.move_to_player"), true, 2));
                    v.push(b(grid(f, 1.0, 0.5, 0.5), tr(g, "effortless.position.move_to_center_or_corner"), true, 3));
                }
                v
            }
            Panel::Random(r) => {
                let (order, target, source, _) = randomizer_parts(&r.t);
                let head = [f[0], f[1], f[2], 18.0 + 38.0 + 54.0];
                let src = tr(g, &format!("effortless.transformer.randomizer.source.{}", source.name()));
                let ord = tr(g, &format!("effortless.transformer.randomizer.order.{}", if order == Order::Random { "random" } else { "sequence" }));
                let tgt = tr(g, &format!("effortless.transformer.randomizer.target.{}", if target == Target::Group { "group" } else { "single" }));
                let option_tip = |g: &mut Gui, kind: &str, cur: &str, names: &[(&str, &str)]| {
                    let mut out = vec![(g.tr(&format!("effortless.transformer.randomizer.edit.{kind}.tooltip.title")), 0xFFFFFF), (cur.to_string(), GOLD)];
                    out.push((String::new(), 0xFFFFFF));
                    let shift = g.tr("key.keyboard.left.shift");
                    out.push((g.fill("effortless.tooltip.hold_for_summary", &[&shift]), DARK));
                    if g.shift {
                        out.push((String::new(), 0xFFFFFF));
                        let msg = g.tr(&format!("effortless.transformer.randomizer.edit.{kind}.tooltip.message"));
                        out.extend(g.wrap(&msg, 200.0).into_iter().map(|l| (l, GRAY)));
                        for (key, name) in names {
                            out.push((String::new(), 0xFFFFFF));
                            out.push((g.tr(name), 0xFFFFFF));
                            let m = g.tr(&format!("effortless.transformer.randomizer.edit.{kind}.tooltip.{key}"));
                            out.extend(g.wrap(&m, 200.0).into_iter().map(|l| (l, GRAY)));
                        }
                    }
                    out
                };
                let mut s = b(grid(head, 1.0, 0.0, 1.0), g.fill("effortless.transformer.randomizer.edit.source", &[&src]), true, 2);
                let names: Vec<(&str, String)> = ["inventory", "hotbar", "hands", "customize"].iter().map(|k| (*k, format!("effortless.transformer.randomizer.source.{k}"))).collect();
                s.tip = option_tip(g, "source", &src, &names.iter().map(|(a, b)| (*a, b.as_str())).collect::<Vec<_>>());
                let mut o = b(grid(head, 0.0, 0.0, 0.5), g.fill("effortless.transformer.randomizer.edit.order", &[&ord]), true, 3);
                o.tip = option_tip(g, "order", &ord, &[("sequence", "effortless.transformer.randomizer.order.sequence"), ("random", "effortless.transformer.randomizer.order.random")]);
                let mut t = b(grid(head, 0.0, 0.5, 0.5), g.fill("effortless.transformer.randomizer.edit.target", &[&tgt]), true, 4);
                t.tip = option_tip(g, "target", &tgt, &[("single", "effortless.transformer.randomizer.target.single"), ("group", "effortless.transformer.randomizer.target.group")]);
                let mut v = vec![
                    s,
                    o,
                    t,
                    b(grid(f, 0.0, 0.0, 0.5), tr(g, "effortless.transformer.randomizer.edit.cancel"), true, 0),
                    b(grid(f, 0.0, 0.5, 0.5), tr(g, "effortless.transformer.randomizer.edit.save"), true, 1),
                ];
                if r.customize() {
                    let n = r.nums.len();
                    let sel = r.list.sel.filter(|&i| i < n);
                    v.push(b(grid(f, 1.0, 0.0, 0.25), tr(g, "effortless.transformer.randomizer.edit.up"), sel.is_some_and(|i| i > 0), 5));
                    v.push(b(grid(f, 1.0, 0.25, 0.25), tr(g, "effortless.transformer.randomizer.edit.down"), sel.is_some_and(|i| i + 1 < n), 6));
                    v.push(b(grid(f, 1.0, 0.5, 0.25), tr(g, "effortless.transformer.randomizer.edit.delete"), sel.is_some(), 7));
                    v.push(b(grid(f, 1.0, 0.75, 0.25), tr(g, "effortless.transformer.randomizer.edit.add"), n <= 36, 8));
                }
                v
            }
            Panel::Picker(p) => vec![
                b(grid(f, 0.0, 0.0, 0.5), tr(g, "effortless.item.picker.cancel"), true, 0),
                b(grid(f, 0.0, 0.5, 0.5), tr(g, "effortless.item.picker.add"), p.list.sel.is_some(), 1),
            ],
            Panel::Clip(c) => {
                let has = !c.snapshot.is_empty();
                let mut h = b(grid(f, 1.0, 0.0, 0.25), tr(g, "effortless.button.history"), true, 2);
                h.tip = summary(g, tr(g, "effortless.button.history"), &tr(g, "effortless.clipboard.history.tooltip"));
                let mut s = b(grid(f, 1.0, 0.25, 0.25), tr(g, "effortless.button.share"), false, 3);
                s.tip = summary(g, tr(g, "effortless.button.share"), &tr(g, "effortless.clipboard.share.tooltip"));
                let mut cl = b(grid(f, 1.0, 0.5, 0.25), tr(g, "effortless.button.clear"), has, 4);
                cl.tip = summary(g, tr(g, "effortless.button.clear"), &tr(g, "effortless.clipboard.clear.tooltip"));
                let mut e = b(grid(f, 1.0, 0.75, 0.25), tr(g, "effortless.button.edit"), false, 5);
                e.tip = summary(g, tr(g, "effortless.button.edit"), &tr(g, "effortless.clipboard.edit.tooltip"));
                let label = tr(g, if c.on { "effortless.clipboard.button.disable" } else { "effortless.clipboard.button.enable" });
                let mut en = b(grid(f, 0.0, 0.5, 0.5), label.clone(), true, 1);
                let (a, u) = (g.tr("key.mouse.left"), g.tr("key.mouse.right"));
                let msg = g.fill("effortless.clipboard.enable_clipboard.tooltip", &[&a, &u]);
                en.tip = summary(g, label, &msg);
                vec![h, s, cl, e, b(grid(f, 0.0, 0.0, 0.5), tr(g, "effortless.button.done"), true, 0), en]
            }
            Panel::History(h) => vec![
                b(grid(f, 0.0, 0.0, 0.5), tr(g, "effortless.button.done"), true, 0),
                b(grid(f, 0.0, 0.5, 0.5), tr(g, "effortless.button.use_in_clipboard"), h.list.sel.is_some(), 1),
            ],
        }
    }

    fn input(&mut self, g: &mut Gui, e: In, out: &mut Vec<Out>) {
        // 左右 Alt、左右 Ctrl
        const ALT: [i32; 2] = [226, 230];
        const CTRL: [i32; 2] = [224, 228];
        match &e {
            In::Key(k, _) => self.mods = Mods { shift: k.mods.shift || is_shift(k.key), ctrl: k.mods.ctrl || CTRL.contains(&k.key), alt: k.mods.alt || ALT.contains(&k.key) },
            In::Release(k) => {
                self.mods.shift &= !is_shift(k.key);
                self.mods.ctrl &= !CTRL.contains(&k.key);
                self.mods.alt &= !ALT.contains(&k.key);
            }
            _ => {}
        }
        g.shift = self.mods.shift;
        if self.stack.last().is_none_or(|l| l.leaving.is_some()) {
            return;
        }
        let f = self.frame_of(g);
        let step = match e {
            In::Down => {
                let hit = self.buttons(g, f).into_iter().find(|b| b.active && inside(b.r, g.mouse)).map(|b| b.id);
                match hit {
                    Some(id) => {
                        out.push(Out::Click);
                        self.press(g, id, out)
                    }
                    None => self.click(g, f, out),
                }
            }
            In::Up => {
                self.each_list(|l| l.drag = false);
                Step::Stay
            }
            In::Move => {
                self.drag(g, f);
                Step::Stay
            }
            In::Wheel(d) => {
                self.wheel(f, d);
                Step::Stay
            }
            In::Key(k, paste) => self.key(g, &k, paste.as_deref(), out),
            In::Text(s) => {
                self.commit(g, &s);
                Step::Stay
            }
            In::Preedit(s) => {
                if let Some(Panel::Picker(p)) = self.stack.last_mut().map(|l| &mut l.panel) {
                    p.search.preedit(&s);
                }
                Step::Stay
            }
            In::Release(_) => Step::Stay,
        };
        self.step(step);
    }

    fn each_list(&mut self, f: impl Fn(&mut List)) {
        let Some(top) = self.stack.last_mut() else { return };
        match &mut top.panel {
            Panel::Builder(b) => f(&mut b.opts.list),
            Panel::Presets(p) => f(&mut p.list),
            Panel::Pattern(p) => f(&mut p.list),
            Panel::Select(s) => f(&mut s.list),
            Panel::Edit(e) => f(&mut e.opts.list),
            Panel::Random(r) => f(&mut r.list),
            Panel::Picker(p) => f(&mut p.list),
            Panel::History(h) => f(&mut h.list),
            Panel::Settings | Panel::Clip(_) => {}
        }
    }

    /// 每个界面的列表：框和每项高度。
    fn list_of(&self, f: [f32; 4]) -> Option<([f32; 4], Vec<f32>)> {
        let [l, t, w, h] = f;
        let top = self.stack.last()?;
        Some(match &top.panel {
            Panel::Builder(b) => ([l + 6.0, t + 18.0, w - 20.0, h - 48.0], b.opts.heights()),
            Panel::Presets(p) => ([l + 6.0, t + 18.0, w - 20.0, h - 72.0], vec![TF_H; p.items.len()]),
            Panel::Pattern(p) if p.pattern.enabled => ([l + 6.0, t + 46.0, w - 20.0, h - 100.0], vec![TF_H; p.pattern.transformers.len()]),
            Panel::Select(s) => ([l + 6.0, t + 46.0, w - 20.0, h - 76.0], vec![TF_H; s.shown().len()]),
            Panel::Edit(e) => (e.list_rect(f), e.opts.heights()),
            Panel::Random(r) if r.customize() => (Random::list_rect(f), vec![24.0; r.nums.len()]),
            Panel::Picker(p) => (Picker::list_rect(f), vec![24.0; p.items.len()]),
            Panel::History(hi) => {
                let hs = self.cfg.history.iter().enumerate().map(|(i, s)| snapshot_h(s, hi.list.sel == Some(i))).collect();
                ([l + 6.0, t + 18.0, w - 20.0, h - 48.0], hs)
            }
            _ => return None,
        })
    }

    fn drag(&mut self, g: &Gui, f: [f32; 4]) {
        if let Some((r, hs)) = self.list_of(f) {
            self.each_list(|l| l.drag_to(g, &hs, r));
        }
    }

    fn wheel(&mut self, f: [f32; 4], d: f32) {
        if let Some((r, hs)) = self.list_of(f) {
            self.each_list(|l| l.wheel(d, &hs, r));
        }
    }

    /// 点在按钮以外的地方：列表、数字框、开关。
    fn click(&mut self, g: &mut Gui, f: [f32; 4], out: &mut Vec<Out>) -> Step {
        let list = self.list_of(f);
        let mods = self.mods;
        let player = self.player;
        let Some(top) = self.stack.last_mut() else { return Step::Stay };
        match &mut top.panel {
            Panel::Builder(b) => {
                let (r, _) = list.unwrap();
                if let Some(OptHit::Tab) = b.opts.click(g, r, &mods) {
                    out.push(Out::Click);
                    let items = b.cfg.presets.iter().filter(|t| matches!(t, Transformer::Randomizer { .. })).cloned().collect();
                    return Step::Push(Panel::Presets(Presets { list: List::default(), items, editing: false }));
                }
            }
            Panel::Edit(e) => {
                let (r, _) = list.unwrap();
                if e.opts.click(g, r, &mods).is_some() {
                    e.sync();
                }
            }
            Panel::Random(rnd) => {
                if let Some((r, hs)) = list {
                    let rows = rnd.list.rows(&hs, r);
                    rnd.focus = None;
                    if inside(r, g.mouse)
                        && let Some(i) = rows.iter().position(|b| inside(*b, g.mouse))
                    {
                        let row = rows[i];
                        let nf = [row[0] + row[2] - 48.0, row[1] + 1.0, 48.0, 18.0];
                        if let Some(focus) = rnd.nums[i].click(g, nf, &mods) {
                            if focus {
                                rnd.focus = Some(i);
                            }
                            rnd.sync();
                        }
                    }
                    rnd.list.click(g, &hs, r);
                }
            }
            Panel::Presets(p) => {
                let (r, hs) = list.unwrap();
                p.list.click(g, &hs, r);
                if p.list.take_double()
                    && let Some(t) = p.list.sel.and_then(|i| p.items.get(i)).filter(|t| !built_in(t))
                {
                    p.editing = true;
                    return Step::Push(Panel::edit(g, t.clone()));
                }
            }
            Panel::Pattern(p) => {
                if let Some((r, hs)) = list {
                    p.list.click(g, &hs, r);
                    if p.list.take_double()
                        && let Some(t) = p.list.sel.and_then(|i| p.pattern.transformers.get(i))
                    {
                        p.editing = p.list.sel;
                        return Step::Push(Panel::edit(g, t.clone()));
                    }
                }
            }
            Panel::Select(s) => {
                let (r, hs) = list.unwrap();
                s.list.click(g, &hs, r);
                if s.list.take_double()
                    && let Some(t) = s.list.sel.and_then(|i| s.shown().get(i).cloned())
                {
                    return Step::Back(Some(Ret::Template(template(t, player))));
                }
            }
            Panel::Picker(p) => {
                let (r, hs) = list.unwrap();
                p.list.click(g, &hs, r);
                if p.list.take_double()
                    && let Some(n) = p.list.sel.and_then(|i| p.items.get(i))
                {
                    return Step::Back(Some(Ret::Item(n.clone())));
                }
            }
            Panel::History(h) => {
                let (r, hs) = list.unwrap();
                h.list.click(g, &hs, r);
                if h.list.take_double()
                    && let Some(s) = h.list.sel.and_then(|i| self.cfg.history.get(i))
                {
                    let mut s = s.clone();
                    s.load();
                    return Step::Back(Some(Ret::Snapshot(s)));
                }
            }
            Panel::Settings | Panel::Clip(_) => {}
        }
        Step::Stay
    }

    fn press(&mut self, g: &mut Gui, id: u8, out: &mut Vec<Out>) -> Step {
        let player = self.player;
        let cfg = &self.cfg;
        let Some(top) = self.stack.last_mut() else { return Step::Stay };
        match &mut top.panel {
            Panel::Settings => match id {
                1 => Step::Push(Panel::builder(g, cfg)),
                _ => Step::All,
            },
            Panel::Builder(b) => match id {
                1 => {
                    let o = &b.opts;
                    let mut c = b.cfg.clone();
                    c.preview = o.flag(0);
                    c.max_render = o.int(1) as i64;
                    c.reserved = o.int(2) as u16;
                    c.passive = o.flag(3);
                    self.cfg = c.clone();
                    out.push(Out::Eff(Box::new(Apply::Config(Box::new(c)))));
                    Step::All
                }
                _ => Step::Back(None),
            },
            Panel::Presets(p) => match id {
                1 => Step::Back(Some(Ret::Presets(p.items.clone()))),
                2 => match p.list.sel.and_then(|i| p.items.get(i)) {
                    Some(t) if !built_in(t) => {
                        p.editing = true;
                        Step::Push(Panel::edit(g, t.clone()))
                    }
                    _ => Step::Stay,
                },
                3 => {
                    if p.list.sel.and_then(|i| p.items.get(i)).is_some_and(|t| !built_in(t)) {
                        p.list.delete(&mut p.items);
                    }
                    Step::Stay
                }
                4 => {
                    p.items.retain(built_in);
                    p.list.sel = None;
                    Step::Stay
                }
                5 => {
                    p.editing = false;
                    Step::Push(Panel::edit(g, Transformer::randomizer()))
                }
                _ => Step::Back(None),
            },
            Panel::Pattern(p) => {
                let step = match id {
                    1 => {
                        p.pattern.enabled = !p.pattern.enabled;
                        Step::Stay
                    }
                    2 => {
                        p.list.move_sel(&mut p.pattern.transformers, true);
                        Step::Stay
                    }
                    3 => {
                        p.list.move_sel(&mut p.pattern.transformers, false);
                        Step::Stay
                    }
                    4 => match p.list.sel.and_then(|i| p.pattern.transformers.get(i)) {
                        Some(t) => {
                            p.editing = p.list.sel;
                            Step::Push(Panel::edit(g, t.clone()))
                        }
                        None => Step::Stay,
                    },
                    5 => {
                        p.list.delete(&mut p.pattern.transformers);
                        Step::Stay
                    }
                    6 => {
                        p.pattern.transformers.clear();
                        p.list.sel = None;
                        Step::Stay
                    }
                    7 => Step::Push(Panel::Select(Select { tab: 0, list: List::default(), all: cfg.presets.clone() })),
                    _ => Step::All,
                };
                out.push(Out::Eff(Box::new(Apply::Pattern(p.pattern.clone()))));
                step
            }
            Panel::Select(s) => match id {
                1 => match s.list.sel.and_then(|i| s.shown().get(i).cloned()) {
                    Some(t) => Step::Back(Some(Ret::Template(template(t, player)))),
                    None => Step::Stay,
                },
                10..=13 => {
                    s.tab = (id - 10) as usize;
                    s.list.sel = None;
                    s.list.scroll = 0.0;
                    Step::Stay
                }
                _ => Step::Back(None),
            },
            Panel::Edit(e) => match id {
                1 => {
                    e.sync();
                    Step::Back(Some(Ret::Edited(e.t.clone())))
                }
                2 => {
                    e.set_position(round_all_half(player));
                    Step::Stay
                }
                3 => {
                    let p = swap_center(e.position());
                    e.set_position(p);
                    Step::Stay
                }
                _ => Step::Back(None),
            },
            Panel::Random(r) => match id {
                1 => {
                    r.sync();
                    Step::Back(Some(Ret::Edited(r.t.clone())))
                }
                2..=4 => {
                    if let Transformer::Randomizer { source, order, target, .. } = &mut r.t {
                        match id {
                            2 => *source = source.next(),
                            3 => *order = if *order == Order::Random { Order::Sequence } else { Order::Random },
                            _ => *target = if *target == Target::Group { Target::Single } else { Target::Group },
                        }
                    }
                    Step::Stay
                }
                5 | 6 => {
                    r.sync();
                    let mut v = r.chances();
                    let sel = r.list.sel;
                    r.list.move_sel(&mut v, id == 5);
                    let mut l2 = List { sel, ..Default::default() };
                    l2.move_sel(&mut r.nums, id == 5);
                    r.set_chances(v);
                    Step::Stay
                }
                7 => {
                    let mut v = r.chances();
                    let sel = r.list.sel;
                    r.list.delete(&mut v);
                    let mut l2 = List { sel, ..Default::default() };
                    l2.delete(&mut r.nums);
                    r.set_chances(v);
                    r.focus = None;
                    Step::Stay
                }
                8 => Step::Push(Panel::picker(g)),
                _ => Step::Back(None),
            },
            Panel::Picker(p) => match id {
                1 => match p.list.sel.and_then(|i| p.items.get(i)) {
                    Some(n) => Step::Back(Some(Ret::Item(n.clone()))),
                    None => Step::Stay,
                },
                _ => Step::Back(None),
            },
            Panel::Clip(c) => {
                let step = match id {
                    1 => {
                        c.on = !c.on;
                        Step::Stay
                    }
                    2 => Step::Push(Panel::History(History { list: List::default() })),
                    4 => {
                        c.snapshot = Snapshot::default();
                        Step::Stay
                    }
                    0 => Step::All,
                    _ => Step::Stay,
                };
                out.push(Out::Eff(Box::new(Apply::Clip(c.on, c.snapshot.clone()))));
                step
            }
            Panel::History(h) => match id {
                1 => match h.list.sel.and_then(|i| cfg.history.get(i)) {
                    Some(s) => {
                        let mut s = s.clone();
                        s.load();
                        Step::Back(Some(Ret::Snapshot(s)))
                    }
                    None => Step::Stay,
                },
                _ => Step::Back(None),
            },
        }
    }

    fn key(&mut self, g: &mut Gui, k: &KeyInput, paste: Option<&str>, out: &mut Vec<Out>) -> Step {
        /// 回车、小键盘回车。
        const ENTER: [i32; 2] = [40, 88];
        let Some(top) = self.stack.last_mut() else { return Step::Stay };
        match &mut top.panel {
            Panel::Builder(b) => {
                if let Some(n) = b.opts.field() {
                    n.key(k, paste, out);
                }
            }
            Panel::Edit(e) => {
                if let Some(n) = e.opts.field() {
                    n.key(k, paste, out);
                    e.sync();
                }
            }
            Panel::Random(r) => {
                if let Some(n) = r.focus.and_then(|i| r.nums.get_mut(i)) {
                    n.key(k, paste, out);
                    r.sync();
                }
            }
            Panel::Picker(p) => {
                if ENTER.contains(&k.key)
                    && let Some(n) = p.list.sel.and_then(|i| p.items.get(i))
                {
                    return Step::Back(Some(Ret::Item(n.clone())));
                }
                let before = p.search.text();
                out.extend(p.search.key(k, paste).map(Out::Copy));
                if p.search.text() != before {
                    p.refresh(g);
                }
            }
            _ => {}
        }
        Step::Stay
    }

    fn commit(&mut self, g: &Gui, s: &str) {
        let Some(top) = self.stack.last_mut() else { return };
        match &mut top.panel {
            Panel::Builder(b) => {
                if let Some(n) = b.opts.field() {
                    n.commit(s);
                }
            }
            Panel::Edit(e) => {
                if let Some(n) = e.opts.field() {
                    n.commit(s);
                    e.sync();
                }
            }
            Panel::Random(r) => {
                if let Some(n) = r.focus.and_then(|i| r.nums.get_mut(i)) {
                    n.commit(s);
                    r.sync();
                }
            }
            Panel::Picker(p) => {
                p.search.insert(s);
                p.refresh(g);
            }
            _ => {}
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let (sw, sh) = g.size;
        self.gsize = g.size;
        cv.gradient(0.0, 0.0, sw, sh, 0xC010_1010, 0xD010_1010);
        let f = self.frame_of(g);
        let [l, t, w, h] = f;
        let Some(top) = self.stack.last() else { return };
        // 开：1 − (1 − t/4)²；关：反过来
        let k = (top.anim / 4.0).clamp(0.0, 1.0);
        let fac = if top.leaving.is_some() { k * k } else { 1.0 - (1.0 - k) * (1.0 - k) };
        let scale = 0.92 + 0.08 * fac;
        cv.push_scale(l + w / 2.0, t + h / 2.0, scale);
        let old_a = cv.set_alpha(fac);
        // 原模组画的 demo_background.png，26.3 的资源里没有了，照样子画
        panel(cv, l, t, w, h);
        let title = g.tr(top.panel.title());
        let tw = g.text_width(&title);
        g.text(cv, &title, (l + w / 2.0 - tw / 2.0).floor(), t + 8.0, TITLE, false);
        self.draw_body(g, cv, f);
        let buttons = self.buttons(g, f);
        let mut tip = Vec::new();
        for bt in &buttons {
            button(g, cv, &bt.label, bt.r, bt.active, bt.color);
            if inside(bt.r, g.mouse) && !bt.tip.is_empty() {
                tip = bt.tip.clone();
            }
        }
        if tip.is_empty() {
            tip = self.hover_tip(g, f);
        }
        cv.pop();
        cv.set_alpha(old_a);
        if !tip.is_empty() {
            g.tooltip(&tip);
        }
    }

    /// 物品格子上的名字（按住 Alt 看随机器里的概率）。
    fn hover_tip(&self, g: &mut Gui, f: [f32; 4]) -> Vec<(String, u32)> {
        let Some((r, hs)) = self.list_of(f) else { return Vec::new() };
        let Some(top) = self.stack.last() else { return Vec::new() };
        match &top.panel {
            Panel::Random(rnd) => {
                let Some(i) = rnd.list.hovered(g, &hs, r) else { return Vec::new() };
                let row = rnd.list.rows(&hs, r)[i];
                let ch = rnd.chances();
                let total: u32 = ch.iter().map(|c| c.1 as u32).sum();
                let (n, c) = &ch[i];
                if !self.mods.alt || !inside([row[0] + 1.0, row[1] + 1.0, 18.0, 18.0], g.mouse) {
                    return Vec::new();
                }
                let pct = if total == 0 { 0.0 } else { 100.0 * *c as f64 / total as f64 };
                let s = format!("{pct:.2}% ({c}/{total})");
                vec![(item_title(g, n), 0xFFFFFF), (String::new(), 0xFFFFFF), (g.fill("effortless.transformer.randomizer.edit.total_probability", &[&s]), GRAY)]
            }
            Panel::Picker(p) => {
                let Some(i) = p.list.hovered(g, &hs, r) else { return Vec::new() };
                let row = p.list.rows(&hs, r)[i];
                if inside([row[0] + 1.0, row[1] + 1.0, 18.0, 18.0], g.mouse) { vec![(item_title(g, &p.items[i]), 0xFFFFFF)] } else { Vec::new() }
            }
            _ => Vec::new(),
        }
    }

    fn draw_body(&mut self, g: &mut Gui, cv: &mut Canvas, f: [f32; 4]) {
        let [l, t, w, h] = f;
        let list = self.list_of(f);
        let history = &self.cfg.history;
        let Some(top) = self.stack.last_mut() else { return };
        match &mut top.panel {
            Panel::Settings => {}
            Panel::Builder(b) => b.opts.draw(g, cv, list.unwrap().0),
            Panel::Edit(e) => {
                draw_tf_head(g, cv, &e.t, l, t, w);
                e.opts.draw(g, cv, list.unwrap().0);
            }
            Panel::Presets(p) => {
                let (r, hs) = list.unwrap();
                let (rows, old) = p.list.begin(g, cv, &hs, r, true);
                for (tf, b) in p.items.iter().zip(rows) {
                    if b[1] + TF_H >= r[1] && b[1] <= r[1] + r[3] {
                        draw_tf(g, cv, tf, b);
                    }
                }
                p.list.finish(cv, &hs, r, old, true);
            }
            Panel::Pattern(p) => {
                if let Some((r, hs)) = list {
                    let (rows, old) = p.list.begin(g, cv, &hs, r, true);
                    for (tf, b) in p.pattern.transformers.iter().zip(rows) {
                        draw_tf(g, cv, tf, b);
                    }
                    p.list.finish(cv, &hs, r, old, true);
                    if p.pattern.transformers.is_empty() {
                        let msg = g.tr("effortless.pattern.no_transformer");
                        message(g, cv, &msg, [l + 6.0, t + 46.0, w - 12.0, h - 100.0]);
                    }
                }
            }
            Panel::Select(s) => {
                let (r, hs) = list.unwrap();
                let shown = s.shown();
                let (rows, old) = s.list.begin(g, cv, &hs, r, true);
                for (tf, b) in shown.iter().zip(rows) {
                    if b[1] + TF_H >= r[1] && b[1] <= r[1] + r[3] {
                        draw_tf(g, cv, tf, b);
                    }
                }
                s.list.finish(cv, &hs, r, old, true);
            }
            Panel::Random(rnd) => {
                draw_tf_head(g, cv, &rnd.t, l, t, w);
                if let Some((r, hs)) = list {
                    let ch = rnd.chances();
                    let total: u32 = ch.iter().map(|c| c.1 as u32).sum();
                    let (rows, old) = rnd.list.begin(g, cv, &hs, r, true);
                    for (i, ((n, c), b)) in ch.iter().zip(rows).enumerate() {
                        if b[1] + 24.0 < r[1] || b[1] > r[1] + r[3] {
                            continue;
                        }
                        item_slot(g, cv, item_named(n), b[0] + 1.0, b[1] + 1.0, &c.to_string());
                        let pct = if total == 0 { "NaN%".to_string() } else { format!("{:.2}%", 100.0 * *c as f64 / total as f64) };
                        let pw = g.text_width(&pct);
                        let px = b[0] + b[2] - 48.0 - 4.0 - pw;
                        g.text(cv, &pct, px, b[1] + 6.0, WHITE, false);
                        let name = item_title(g, n);
                        let o2 = cv.clip(b[0] + 24.0, b[1], px - 4.0, b[1] + 24.0);
                        g.text(cv, &name, b[0] + 24.0, b[1] + 6.0, WHITE, false);
                        cv.unclip(o2);
                        let focus = rnd.focus == Some(i);
                        rnd.nums[i].draw(g, cv, [b[0] + b[2] - 48.0, b[1] + 1.0, 48.0, 18.0], focus);
                    }
                    rnd.list.finish(cv, &hs, r, old, true);
                }
            }
            Panel::Picker(p) => {
                let hint = g.tr("effortless.item.picker.search_hint");
                p.search.draw(g, [l + 6.0, t + 18.0, w - 12.0, 20.0], true, &hint);
                let (r, hs) = list.unwrap();
                let (rows, old) = p.list.begin(g, cv, &hs, r, true);
                for (n, b) in p.items.iter().zip(rows) {
                    if b[1] + 24.0 < r[1] || b[1] > r[1] + r[3] {
                        continue;
                    }
                    item_slot(g, cv, item_named(n), b[0] + 1.0, b[1] + 1.0, "");
                    let name = item_title(g, n);
                    g.text(cv, &name, b[0] + 24.0, b[1] + 6.0, WHITE, false);
                }
                p.list.finish(cv, &hs, r, old, true);
            }
            Panel::Clip(c) => {
                let r = [l + 6.0, t + 18.0, w - 12.0, h - 72.0];
                if c.snapshot.is_empty() {
                    let msg = g.tr("effortless.clipboard.no_structure");
                    message(g, cv, &msg, r);
                } else {
                    draw_snapshot(g, cv, &c.snapshot, r, LIST_BG);
                }
            }
            Panel::History(hi) => {
                let (r, hs) = list.unwrap();
                let (rows, old) = hi.list.begin(g, cv, &hs, r, true);
                for (i, (s, b)) in history.iter().zip(rows).enumerate() {
                    if b[1] + hs[i] < r[1] || b[1] > r[1] + r[3] {
                        continue;
                    }
                    let mut s = s.clone();
                    s.load();
                    draw_snapshot(g, cv, &s, [b[0] + 1.0, b[1] + 1.0, 66.0, 66.0], SLOT);
                    let o2 = cv.clip(b[0], b[1], b[0] + b[2], b[1] + hs[i]);
                    g.text(cv, "Structure Snapshot", b[0] + 72.0, b[1] + 4.0, WHITE, false);
                    g.text(cv, &fake_uuid(s.time), b[0] + 72.0, b[1] + 15.0, 0xFFAA_AAAA, false);
                    cv.unclip(o2);
                    let (mut dx, mut dy) = (0.0, 0.0);
                    for (id, n) in snapshot_items(&s) {
                        if b[1] + 26.0 + dy + 18.0 > b[1] + hs[i] {
                            break;
                        }
                        item_slot(g, cv, id, b[0] + 71.0 + dx, b[1] + 26.0 + dy, &n.to_string());
                        dx += 20.0;
                        if dx > b[2] - 66.0 - 5.0 - 20.0 {
                            dx = 0.0;
                            dy += 20.0;
                        }
                    }
                }
                hi.list.finish(cv, &hs, r, old, true);
            }
        }
    }
}

impl Select {
    /// 这一类的模板。
    fn shown(&self) -> Vec<Transformer> {
        self.all.iter().filter(|t| t.kind() == TYPES[self.tab]).cloned().collect()
    }
}

/// 选中模板以后（EffortlessPatternScreen 的 add）：镜像、径向挪到玩家那；其余名字清空。
fn template(t: Transformer, player: DVec3) -> Transformer {
    match t {
        Transformer::Mirror { name, axis, size, .. } => Transformer::Mirror { name, position: round_all_half(player), axis, size },
        Transformer::Radial { name, axis, slices, radius, length, .. } => Transformer::Radial { name, position: round_all_half(player), axis, slices, radius, length },
        Transformer::Array { offset, count, .. } => Transformer::Array { name: String::new(), offset, count },
        Transformer::Randomizer { order, target, source, chances, .. } => Transformer::Randomizer { name: String::new(), order, target, source, chances },
    }
}

fn clear_name(t: Transformer) -> Transformer {
    match t {
        Transformer::Randomizer { order, target, source, chances, .. } => Transformer::Randomizer { name: String::new(), order, target, source, chances },
        t => t,
    }
}

/// MessageTextWidget：黑底，字居中折行。
fn message(g: &mut Gui, cv: &mut Canvas, s: &str, [x, y, w, h]: [f32; 4]) {
    cv.gradient(x, y, x + w, y + h, 0xFF00_0000, 0xFF00_0000);
    let lines = g.wrap(s, w - 8.0);
    let y0 = (y + h / 2.0 - lines.len() as f32 * 9.0 / 2.0).floor();
    for (i, line) in lines.iter().enumerate() {
        let lw = g.text_width(line);
        g.text(cv, line, (x + w / 2.0 - lw / 2.0).floor(), y0 + i as f32 * 9.0, WHITE, false);
    }
}

/// 子界面交回来的东西。
fn receive(g: &Gui, p: &mut Panel, r: Ret, out: &mut Vec<Out>) -> Step {
    match (p, r) {
        (Panel::Pattern(p), Ret::Template(t)) => {
            // 新加的模板直接进编辑界面（编辑完再插到选中的后面）
            p.editing = None;
            return Step::Push(Panel::edit(g, t));
        }
        (Panel::Pattern(p), Ret::Edited(t)) => {
            match p.editing.take().filter(|&i| i < p.pattern.transformers.len()) {
                Some(i) => p.pattern.transformers[i] = t,
                None => p.list.insert(&mut p.pattern.transformers, t),
            }
            out.push(Out::Eff(Box::new(Apply::Pattern(p.pattern.clone()))));
        }
        (Panel::Presets(p), Ret::Edited(t)) => {
            let t = clear_name(t);
            match p.list.sel.filter(|&i| p.editing && i < p.items.len()) {
                Some(i) => p.items[i] = t,
                None => p.list.insert(&mut p.items, t),
            }
        }
        (Panel::Builder(b), Ret::Presets(v)) => {
            b.cfg.presets.retain(|t| !matches!(t, Transformer::Randomizer { .. }));
            let n = v.len();
            b.cfg.presets.extend(v);
            if let Some(row) = b.opts.rows.get_mut(4) {
                row.kind = Kind::Tab(g.fill("effortless.pattern_settings.presets", &[&n.to_string()]));
            }
        }
        (Panel::Random(r), Ret::Item(n)) => {
            r.sync();
            let mut v = r.chances();
            let sel = r.list.sel;
            r.list.insert(&mut v, (n, 1));
            let mut l2 = List { sel, ..Default::default() };
            l2.insert(&mut r.nums, Num::new(1.0, 0.0, 127.0, false));
            r.set_chances(v);
        }
        (Panel::Clip(c), Ret::Snapshot(s)) => {
            c.snapshot = s;
            out.push(Out::Eff(Box::new(Apply::Clip(c.on, c.snapshot.clone()))));
        }
        _ => {}
    }
    Step::Stay
}

impl Screen {
    /// 截图自测：一层层打开到指定界面。
    pub fn test(g: &Gui, what: &str, cfg: &Config, pattern: &Pattern, player: DVec3) -> Self {
        let mut s = match what {
            "pattern" | "add" | "mirror" | "random" | "picker" => Self::pattern(pattern, cfg, player),
            "clip" | "history" => {
                // 小房子：石砖地、橡木板墙、玻璃窗
                let r = reg();
                let mut ids = Vec::new();
                for x in 0..5 {
                    for z in 0..4 {
                        for y in 0..4 {
                            let edge = x == 0 || x == 4 || z == 0 || z == 3;
                            let name = match y {
                                0 => "stone_bricks",
                                3 => "oak_planks",
                                _ if edge && (x == 2 || z == 1) && y == 1 => "glass",
                                _ if edge => "oak_planks",
                                _ => continue,
                            };
                            if let Some(id) = r.item(name) {
                                ids.push((glam::IVec3::new(x, y, z), id));
                            }
                        }
                    }
                }
                let snap = Snapshot::new(String::new(), 1_700_000_000_000, ids);
                let mut c = cfg.clone();
                c.history = vec![snap.clone(), snap.clone()];
                let mut s = Self::clipboard(true, &snap, &c, player);
                s.cfg = c;
                s
            }
            _ => Self::settings(cfg, player),
        };
        let push = |s: &mut Self, p: Panel| s.stack.push(Layer { panel: p, anim: 4.0, leaving: None });
        if let Some(l) = s.stack.last_mut() {
            l.anim = 4.0;
        }
        match what {
            "builder" | "presets" => {
                push(&mut s, Panel::builder(g, cfg));
                if what == "presets" {
                    let items = cfg.presets.iter().filter(|t| matches!(t, Transformer::Randomizer { .. })).cloned().collect();
                    push(&mut s, Panel::Presets(Presets { list: List { sel: Some(1), ..Default::default() }, items, editing: false }));
                }
            }
            "add" => push(&mut s, Panel::Select(Select { tab: 1, list: List { sel: Some(0), ..Default::default() }, all: cfg.presets.clone() })),
            "mirror" => push(&mut s, Panel::edit(g, template(Transformer::mirror(Axis::X), player))),
            "random" | "picker" => {
                let t = cfg.presets.iter().find(|t| t.name().contains("all_ores")).cloned().unwrap_or_else(Transformer::randomizer);
                push(&mut s, Panel::edit(g, t));
                if what == "picker" {
                    push(&mut s, Panel::picker(g));
                }
            }
            "history" => push(&mut s, Panel::History(History { list: List { sel: Some(0), ..Default::default() } })),
            _ => {}
        }
        s
    }
}
