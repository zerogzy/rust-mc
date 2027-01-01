//! 机器的界面：发电机、冷冻室、微波炉、炉灶、回收桶、工作站、邮筒。格子归引擎管，这里管格子以外的：开关、进度、配方列表、
//! 收件人列表和留言框。
//!
//! 引擎叫 [`Painter`] 画；点击、滚轮、按键从界面事件来（[`super::register`]），先排着，画的时候才有字宽可量，那时处理。

use modapi::client::GuiGraphics;
use modapi::client::key::KeyInput;
use modapi::client::menu::{MenuPainter, MenuPart, MenuView};
use modapi::{BlockId, IVec3, Slot, Stack, reg, rules};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

use super::note::{Note, keys};
use super::ui::{Canvas, Edit, Gui, Pen, Tex};
use super::{Shared, gui_tex, icon, inside, millis};
use crate::bench::consumed;
use crate::home::*;
use crate::menu::{MACHINES, size};
use crate::net::Ask;
use crate::power::MAX_NODES;
use crate::shape::slots;
use crate::table::recipes;

const WHITE: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xFFAA_AAAA;
const DARK: u32 = 0xFF40_4040;
const RED: u32 = 0xFFC3_3636;
const SWITCH: [f32; 4] = [148.0, 5.0, 22.0, 12.0];
const WIDGETS: Tex = gui_tex!("widgets", 64, 64);

/// 工作站：配方窗口、两个按钮、说明、分类、成品。
const LIST: [f32; 4] = [46.0, 18.0, 120.0, 88.0];
const FILTER: [f32; 4] = [184.0, 44.0, 26.0, 16.0];
const NEAR: [f32; 4] = [184.0, 62.0, 26.0, 16.0];
const HELP: [f32; 4] = [199.0, 5.0, 10.0, 10.0];
const RESULT: [f32; 4] = [188.0, 21.0, 16.0, 16.0];
const CATS: [&[&str]; 6] = [&[], &["general", "bedroom"], &["kitchen"], &["outdoors"], &["bathroom"], &["electronics"]];
fn cat(n: usize) -> [f32; 4] {
    [46.0 + n as f32 * 20.0, 108.0, 20.0, 16.0]
}

/// 邮筒：邮箱列表、搜索、留言框、寄出、说明。
const MAIL: [f32; 4] = [8.0, 34.0, 85.0, 130.0];
const FIND: [f32; 4] = [8.0, 18.0, 92.0, 12.0];
const NOTE: [f32; 4] = [118.0, 13.0, 116.0, 54.0];
const SEND: [f32; 4] = [284.0, 22.0, 18.0, 18.0];
const INFO: [f32; 4] = [91.0, 5.0, 10.0, 10.0];
const ROW: f32 = 14.0;

/// 隔多久问一次四周箱子里的材料。
const ASK_EVERY: u64 = 1000;

/// “只看做得出来的”：关了界面再开还在。
static ONLY: AtomicBool = AtomicBool::new(false);

/// 界面上发生的一件事，坐标相对界面左上角。
pub enum Act {
    Click([f32; 2], bool),
    Drag(f32),
    Release,
    Wheel(f32),
    Key(KeyInput, Option<String>),
    Text(char),
}

/// 一种机器的画家：状态都在 [`Shared`] 里，一次只开着一个。
pub struct Painter {
    pub kind: K,
    pub app: Shared,
}

impl MenuPainter for Painter {
    fn open(&self) -> Option<(i32, i32)> {
        self.app.lock().panel = Some(Panel::new(self.kind));
        let (w, h, _) = size(self.kind);
        Some((w, h))
    }

    fn see(&self, pos: IVec3, view: &MenuView, inventory: &[Slot]) {
        let mut a = self.app.lock();
        let a = &mut *a;
        if let (Some(p), Some(ask)) = (&mut a.panel, &a.ask) {
            p.see(pos, view, inventory, &mut |m| ask.send_to_server(m));
        }
    }

    fn draw(&self, g: &mut dyn GuiGraphics, part: MenuPart) {
        let mut a = self.app.lock();
        let a = &mut *a;
        let Some(p) = &mut a.panel else { return };
        if let MenuPart::Below { mouse, .. } = part {
            p.mouse = (mouse.0 as f32, mouse.1 as f32);
        }
        let pen = Pen::new(g);
        let (gui, mut cv) = pen.split(p.mouse, a.shift, false);
        match part {
            MenuPart::Below { .. } => {
                for e in std::mem::take(&mut p.acts) {
                    p.act(&gui, e, &mut |m| {
                        if let Some(ask) = &a.ask {
                            ask.send_to_server(m);
                        }
                    });
                }
                p.draw(&gui, &mut cv);
            }
            MenuPart::Above => p.draw_above(&gui, &mut cv),
        }
    }

    fn typing(&self) -> Option<[i32; 4]> {
        self.app.lock().panel.as_ref()?.typing()
    }

    fn preedit(&self, text: &str) {
        if let Some(p) = &mut self.app.lock().panel {
            if p.note.on { p.note.preedit = text.into() } else { p.find.preedit(text.into()) }
        }
    }

    fn close(&self) {
        self.app.lock().panel = None;
    }
}

pub struct Panel {
    pub kind: K,
    pub pos: Option<IVec3>,
    pub at: [f32; 2],
    mouse: (f32, f32),
    pub acts: Vec<Act>,
    home: Home,
    /// 工作站：自己格子和身上的材料、四周箱子里的、加起来、每条配方够不够、做得出来的东西。
    own: HashMap<BlockId, u32>,
    around: HashMap<BlockId, u32>,
    stock: HashMap<BlockId, u32>,
    able: Vec<bool>,
    out: Slot,
    cat: usize,
    asked: Option<u64>,
    /// 现在列出来的配方。
    list: Vec<usize>,
    scroll: f32,
    drag: bool,
    boxes: Vec<(IVec3, String)>,
    /// 搜出来的是第几个。
    mails: Vec<usize>,
    find: Edit,
    finding: bool,
    note: Note,
    to: Option<IVec3>,
    answer: Option<(Result<(), String>, Instant)>,
}

fn add(n: &mut HashMap<BlockId, u32>, of: &[Slot]) {
    for s in of.iter().flatten().filter(|s| s.damage == 0) {
        *n.entry(s.id).or_default() += s.count as u32;
    }
}

fn key(k: &str) -> String {
    format!("gui.refurbished_furniture.{k}")
}

impl Panel {
    pub fn new(kind: K) -> Self {
        Self {
            kind,
            pos: None,
            at: [0.0; 2],
            mouse: (0.0, 0.0),
            acts: Vec::new(),
            home: Home::default(),
            own: HashMap::new(),
            around: HashMap::new(),
            stock: HashMap::new(),
            able: Vec::new(),
            out: None,
            cat: 0,
            asked: None,
            list: Vec::new(),
            scroll: 0.0,
            drag: false,
            boxes: Vec::new(),
            mails: Vec::new(),
            find: Edit::new("", 64),
            finding: false,
            note: Note::new(NOTE[2] - 8.0),
            to: None,
            answer: None,
        }
    }

    fn see(&mut self, pos: IVec3, view: &MenuView, inv: &[Slot], ask: &mut dyn FnMut(Ask)) {
        self.pos = Some(pos);
        self.at = [view.left as f32, view.top as f32];
        if let Some(h) = view.data::<Home>() {
            self.home.clone_from(h);
        }
        match self.kind {
            K::Workbench => {
                self.own.clear();
                add(&mut self.own, &view.items[..slots(K::Workbench).min(view.items.len())]);
                add(&mut self.own, inv);
                let now = millis();
                if !self.home.alone && self.asked.is_none_or(|t| now >= t + ASK_EVERY) {
                    self.asked = Some(now);
                    ask(Ask::Near { pos: pos.to_array(), seen: crate::net::mark(&self.around) });
                }
            }
            K::PostBox if self.asked.is_none() => {
                self.asked = Some(millis());
                ask(Ask::Boxes(pos.to_array()));
            }
            _ => {}
        }
    }

    /// 四周箱子里有什么。
    pub fn near(&mut self, l: Vec<(String, u32)>) {
        self.around = l.into_iter().filter_map(|(n, c)| Some((reg().item(&n)?, c))).collect();
    }

    pub fn boxes(&mut self, l: Vec<([i32; 3], String)>) {
        self.boxes = l.into_iter().map(|(p, n)| (IVec3::from(p), n)).collect();
        self.boxes.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.to_array().cmp(&b.0.to_array())));
    }

    /// 寄出去了没有。
    pub fn answer(&mut self, r: Result<(), String>) {
        if r.is_ok() {
            self.note.clear();
        }
        self.answer = Some((r, Instant::now()));
    }

    /// 算出要画的。
    fn work(&mut self) {
        match self.kind {
            K::Workbench => {
                let mut stock = self.own.clone();
                if !self.home.alone {
                    for (id, n) in &self.around {
                        *stock.entry(*id).or_default() += n;
                    }
                }
                if stock != self.stock || self.able.is_empty() {
                    self.able = recipes().bench.iter().map(|b| consumed(b, &stock).0.iter().all(|&o| o)).collect();
                    self.stock = stock;
                }
                let on = self.home.powered;
                let r = (self.home.recipe as usize).checked_sub(1).filter(|&r| on && self.able.get(r) == Some(&true));
                self.out = r.map(|r| recipes().bench[r].out.clone());
                let only = ONLY.load(Relaxed);
                self.list = (0..recipes().bench.len())
                    .filter(|&i| {
                        let id = recipes().bench[i].out.id;
                        (self.cat == 0 || CATS[self.cat].iter().any(|t| rules().tag(&format!("{NS}{t}")).contains(&id))) && (!only || on && self.able[i])
                    })
                    .collect();
            }
            K::PostBox => {
                let q = self.find.text().to_lowercase();
                self.to = self.to.filter(|t| self.boxes.iter().any(|b| b.0 == *t));
                self.mails = (0..self.boxes.len()).filter(|&i| q.is_empty() || self.boxes[i].1.to_lowercase().contains(&q)).collect();
            }
            _ => {}
        }
        self.scroll = self.scroll.clamp(0.0, self.max());
    }

    /// 列表最多能往下滚多少像素。
    fn max(&self) -> f32 {
        match self.kind {
            K::Workbench if self.home.powered => (self.list.len().div_ceil(6) as f32 * 20.0 - LIST[3]).max(0.0),
            K::PostBox => (self.mails.len() as f32 * ROW - MAIL[3]).max(0.0),
            _ => 0.0,
        }
    }

    fn typing(&self) -> Option<[i32; 4]> {
        let r = if self.finding { FIND } else { self.note.on.then_some(NOTE)? };
        Some([self.at[0] + r[0], self.at[1] + r[1], r[2], r[3]].map(|v| v as i32))
    }

    pub fn is_typing(&self) -> bool {
        self.finding || self.note.on
    }

    /// 点这里是点在控件上，引擎不要管（相对界面左上角）。
    pub fn wants(&self, at: [f32; 2]) -> bool {
        match self.kind {
            K::Workbench => [FILTER, NEAR, LIST, RESULT, [169.0, 18.0, 12.0, 106.0]].iter().any(|r| inside(*r, at)) || (0..CATS.len()).any(|n| inside(cat(n), at)),
            K::PostBox => [FIND, NOTE, SEND, MAIL, [94.0, MAIL[1], 6.0, MAIL[3]]].iter().any(|r| inside(*r, at)),
            _ => inside(SWITCH, at),
        }
    }

    pub fn dragging(&self) -> bool {
        self.drag
    }

    fn act(&mut self, g: &Gui, e: Act, ask: &mut dyn FnMut(Ask)) {
        match e {
            Act::Click(at, shift) => self.click(g, at, shift, ask),
            Act::Drag(y) => self.slide(y),
            Act::Release => self.drag = false,
            Act::Wheel(dy) => self.scroll = (self.scroll - dy * 10.0).clamp(0.0, self.max()),
            Act::Key(k, paste) => {
                if self.note.on {
                    self.note.key(g, k.key, paste.as_deref());
                } else if self.finding {
                    self.find.key(&k, paste.as_deref());
                }
            }
            Act::Text(c) => {
                if self.note.on {
                    self.note.insert(g, &c.to_string());
                } else if self.finding {
                    self.find.insert(&c.to_string());
                }
            }
        }
    }

    /// 拖着滚动条。
    fn slide(&mut self, y: f32) {
        if self.drag {
            let (top, h, knob) = if self.kind == K::Workbench { (18.0, 106.0, 15.0) } else { (MAIL[1], MAIL[3], 27.0) };
            self.scroll = ((y - top - knob / 2.0) / (h - knob)).clamp(0.0, 1.0) * self.max();
        }
    }

    fn click(&mut self, g: &Gui, at: [f32; 2], shift: bool, ask: &mut dyn FnMut(Ask)) {
        let Some(pos) = self.pos.map(|p| p.to_array()) else { return };
        let [x, y] = at;
        match self.kind {
            K::Workbench => {
                if inside(FILTER, at) {
                    ONLY.fetch_xor(true, Relaxed);
                } else if inside(NEAR, at) {
                    self.asked = None;
                    ask(Ask::Alone(pos));
                } else if inside(RESULT, at) {
                    if self.out.is_some() {
                        self.asked = None;
                        ask(Ask::Make { pos, all: shift });
                    }
                } else if let Some(n) = (0..CATS.len()).find(|&n| inside(cat(n), at)) {
                    (self.cat, self.scroll) = (n, 0.0);
                } else if inside([169.0, 18.0, 12.0, 106.0], at) {
                    self.drag = self.max() > 0.0;
                    self.slide(y);
                } else if let Some(r) = self.over(at) {
                    ask(Ask::Pick { pos, recipe: r as u16 + 1 });
                }
            }
            K::PostBox => {
                let (f, n) = (inside(FIND, at), inside(NOTE, at));
                if f {
                    self.find.focus();
                    self.find.click(g, x - FIND[0] - 4.0);
                }
                if n {
                    self.note.click(g, x - NOTE[0] - 4.0, y - NOTE[1] - 4.0);
                }
                (self.finding, self.note.on) = (f, n);
                if inside([94.0, MAIL[1], 6.0, MAIL[3]], at) {
                    self.drag = self.max() > 0.0;
                    self.slide(y);
                } else if inside(MAIL, at) {
                    if let Some(&i) = self.mails.get(((y - MAIL[1] + self.scroll) / ROW) as usize) {
                        let p = self.boxes[i].0;
                        self.to = (self.to != Some(p)).then_some(p);
                    }
                } else if inside(SEND, at)
                    && let Some(to) = self.to
                {
                    ask(Ask::Mail { pos, to: to.to_array(), note: self.note.text() });
                }
            }
            _ if inside(SWITCH, at) => ask(Ask::Toggle { pos, by: None }),
            _ => {}
        }
    }

    /// 点在别处：输入框不再打字。
    pub fn blur(&mut self) {
        (self.finding, self.note.on) = (false, false);
    }

    /// 鼠标下面是哪条配方。
    fn over(&self, at: [f32; 2]) -> Option<usize> {
        if !self.home.powered || !inside(LIST, at) {
            return None;
        }
        let k = ((at[1] - LIST[1] + self.scroll) / 20.0) as usize * 6 + ((at[0] - LIST[0]) / 20.0) as usize;
        self.list.get(k).copied()
    }

    // ---------------- 画 ----------------

    fn draw(&mut self, g: &Gui, cv: &mut Canvas) {
        self.work();
        let [l, t] = self.at;
        let at = [self.mouse.0 - l, self.mouse.1 - t];
        let (w, h, [ix, iy]) = size(self.kind);
        let (w, h, ix, iy) = (w as f32, h as f32, ix as f32, iy as f32);
        let name = MACHINES.iter().find(|m| m.1 == self.kind).map_or("", |m| m.0);
        let tex = match self.kind {
            K::Generator => gui_tex!("container/electricity_generator", 256, 256),
            K::Freezer => gui_tex!("container/freezer", 256, 256),
            K::Microwave => gui_tex!("container/microwave", 256, 256),
            K::Stove => gui_tex!("container/stove", 256, 256),
            K::Recycle => gui_tex!("container/recycle_bin", 256, 256),
            K::Workbench => gui_tex!("container/workbench", 256, 256),
            _ => gui_tex!("container/post_box", 512, 256),
        };
        let own = g.tr("container.inventory");
        if self.kind == K::PostBox {
            cv.blit(tex, l, t, w + 25.0, h, 0.0, 0.0, WHITE);
            g.text(cv, &g.tr(&key("mailboxes")), l + 8.0, t + 6.0, 0xFFE0_E0E0, false);
            g.text(cv, &own, l + 113.0, t + h - 93.0, DARK, false);
        } else {
            cv.blit(tex, l, t, w, h, 0.0, 0.0, WHITE);
            g.text(cv, &g.tr(&format!("container.refurbished_furniture.{name}")), l + 8.0, t + 6.0, DARK, false);
            g.text(cv, &own, l + ix, t + iy - 12.0, DARK, false);
        }
        let part = |cv: &mut Canvas, [x, y, w, h]: [f32; 4], u: f32, v: f32| cv.blit(tex, l + x, t + y, w, h, u, v, WHITE);
        let home = &self.home;
        match self.kind {
            K::Generator => {
                if home.energy > 0 && home.total > 0 {
                    let v = (14.0 * home.energy as f32 / home.total as f32).ceil().min(14.0);
                    part(cv, [26.0, 25.0 + 14.0 - v, 14.0, v], 176.0, 14.0 - v);
                }
                let (word, color, uv) = if home.overloaded {
                    ("overloaded", 0xFFD6_9F2C, [30.0, 0.0])
                } else if home.enabled && home.powered {
                    ("online", 0xFF79_BB23, [50.0, 0.0])
                } else if home.enabled && home.energy == 0 {
                    ("no_fuel", 0xFFD6_9F2C, [10.0, 10.0])
                } else {
                    ("offline", RED, [40.0, 0.0])
                };
                icon(cv, l + 66.0, t + 29.0, uv);
                icon(cv, l + 66.0, t + 46.0, [0.0, 10.0]);
                g.text(cv, &g.tr(&key(&format!("status.{word}"))), l + 80.0, t + 30.0, color, true);
                let s = format!("{} / {MAX_NODES}", home.nodes);
                g.text(cv, &s, l + 80.0, t + 47.0, if home.nodes as usize > MAX_NODES { RED } else { WHITE }, true);
            }
            K::Freezer | K::Microwave if home.time > 0 && home.need > 0 => {
                part(cv, [71.0, 34.0, (25.0 * home.time as f32 / home.need as f32).ceil().min(25.0), 17.0], 176.0, 0.0);
            }
            K::Recycle => {
                // 原来装经验的格子和按钮：没有经验，盖掉
                cv.fill(l + 24.0, t + 52.0, l + 126.0, t + 72.0, 0xFFC6_C6C6);
                cv.fill(l + 113.0, t + 18.0, l + 160.0, t + 74.0, 0xFFC6_C6C6);
                if home.working {
                    part(cv, [85.0, 28.0, (25.0 * home.time as f32 / home.need.max(1) as f32).ceil().min(25.0), 17.0], 176.0, 0.0);
                }
            }
            K::Stove => {
                if home.powered && home.enabled {
                    part(cv, [32.0, 23.0, 40.0, 40.0], 176.0, 16.0 + 40.0 * (millis() / 100 % 3) as f32);
                }
                for (i, c) in home.cook[..3].iter().enumerate().filter(|c| c.1.time > 0 && c.1.total > 0) {
                    part(cv, [84.0 + 18.0 * i as f32, 36.0, 17.0, (16.0 * c.time as f32 / c.total as f32).ceil().min(16.0)], 190.0, 0.0);
                }
            }
            _ => {}
        }
        match self.kind {
            K::Workbench => self.draw_bench(g, cv, tex, at),
            K::PostBox => self.draw_post(g, cv, tex),
            _ => {
                cv.blit(WIDGETS, l + SWITCH[0], t + SWITCH[1], 22.0, 12.0, 0.0, if self.home.enabled { 12.0 } else { 0.0 }, WHITE);
                if self.kind != K::Generator && !self.home.powered {
                    self.banner(g, cv, t - 22.0);
                }
            }
        }
    }

    /// “缺少电力”的牌子摆在哪。
    fn banner_at(&self, g: &Gui, y: f32) -> [f32; 4] {
        let w = 23.0 + g.text_width(&g.tr(&key("no_power")));
        [self.at[0] + ((size(self.kind).0 as f32 - w) / 2.0).floor(), y, w, 18.0]
    }

    fn banner(&self, g: &Gui, cv: &mut Canvas, y: f32) {
        let [x, y, w, _] = self.banner_at(g, y);
        strip(cv, WIDGETS, [x, y, w], [0.0, 46.0]);
        icon(cv, x + 5.0, y + 4.0, [20.0, 20.0]);
        g.text(cv, &g.tr(&key("no_power")), x + 18.0, y + 5.0, WHITE, true);
    }

    fn draw_bench(&mut self, g: &Gui, cv: &mut Canvas, tex: Tex, at: [f32; 2]) {
        let [l, t] = self.at;
        let (max, on) = (self.max(), self.home.powered);
        let bar = if max > 0.0 { self.scroll / max * (106.0 - 15.0) } else { 0.0 };
        cv.blit(tex, l + 169.0, t + 18.0 + bar, 12.0, 15.0, if max > 0.0 { 216.0 } else { 228.0 }, 40.0, WHITE);
        let [x, y, w, h] = [l + LIST[0], t + LIST[1], LIST[2], LIST[3]];
        cv.clip(x, y, x + w, y + h);
        let first = (self.scroll / 20.0) as usize * 6;
        for (k, &i) in self.list.iter().enumerate().skip(first).take(36) {
            let (bx, by) = (x + (k % 6) as f32 * 20.0, y + (k / 6) as f32 * 20.0 - self.scroll);
            let (u, v) = (if on && self.able[i] { 216.0 } else { 236.0 }, if i + 1 == self.home.recipe as usize { 20.0 } else { 0.0 });
            cv.blit(tex, bx, by, 20.0, 20.0, u, v, WHITE);
            g.item(cv, recipes().bench[i].out.clone(), bx + 2.0, by + 2.0);
        }
        cv.unclip();
        if !on {
            cv.fill(x, y, x + w, y + h, 0xAA00_0000);
        }
        if let Some(s) = self.out.clone() {
            g.item(cv, s, l + RESULT[0], t + RESULT[1]);
        }
        if inside(RESULT, at) {
            cv.fill(l + RESULT[0], t + RESULT[1], l + RESULT[0] + 16.0, t + RESULT[1] + 16.0, 0x80FF_FFFF);
        }
        let n = format!("minecraft:recipe_book/filter_{}{}", if ONLY.load(Relaxed) { "enabled" } else { "disabled" }, if inside(FILTER, at) { "_highlighted" } else { "" });
        cv.sprite(&n, [l + FILTER[0], t + FILTER[1], 26.0, 16.0]);
        let n = format!("{NS}search_neighbours_{}{}", if self.home.alone { "unselected" } else { "selected" }, if inside(NEAR, at) { "_focused" } else { "" });
        cv.sprite(&n, [l + NEAR[0], t + NEAR[1], 26.0, 16.0]);
        for n in 0..CATS.len() {
            let r = cat(n);
            let v = if inside(r, at) { 87.0 } else if self.cat == n { 71.0 } else { 55.0 };
            cv.blit(tex, l + r[0], t + r[1], 20.0, 16.0, 216.0, v, WHITE);
            cv.blit(tex, l + r[0] + 3.0, t + r[1] + 1.0, 14.0, 14.0, 236.0, 55.0 + 14.0 * n as f32, WHITE);
        }
        if !on {
            self.banner(g, cv, t + 52.0);
        }
    }

    fn draw_post(&mut self, g: &Gui, cv: &mut Canvas, tex: Tex) {
        const FACE: Tex = Tex("minecraft:textures/entity/player/wide/steve.png", 64, 64);
        let [l, t] = self.at;
        let [x, y, w, h] = [l + MAIL[0], t + MAIL[1], MAIL[2], MAIL[3]];
        cv.clip(x, y, x + w, y + h);
        for (i, &k) in self.mails.iter().enumerate() {
            let (p, name) = &self.boxes[k];
            let ey = y + i as f32 * ROW - self.scroll;
            if ey + ROW < y || ey > y + h {
                continue;
            }
            let on = self.to == Some(*p);
            cv.blit(tex, x, ey, 85.0, 14.0, 0.0, if on { 172.0 } else { 186.0 }, WHITE);
            cv.blit(FACE, x + 3.0, ey + 3.0, 8.0, 8.0, 8.0, 8.0, WHITE);
            cv.blit(FACE, x + 3.0, ey + 3.0, 8.0, 8.0, 40.0, 8.0, WHITE);
            let s = if name.is_empty() { g.tr("container.refurbished_furniture.mailbox") } else { name.clone() };
            g.text(cv, &s, x + 15.0, ey + 3.0, if on { 0xFFFF_FF55 } else { WHITE }, true);
        }
        cv.unclip();
        let max = self.max();
        let bar = if max > 0.0 { self.scroll / max * (h - 27.0) } else { 0.0 };
        cv.sprite(if max > 0.0 { "minecraft:container/villager/scroller" } else { "minecraft:container/villager/scroller_disabled" }, [x + w + 1.0, y + bar, 6.0, 27.0]);
        let hint = g.tr(&key("search"));
        self.find.draw_bare(g, [l + FIND[0], t + FIND[1], FIND[2], FIND[3]], self.finding, &hint);
        self.note.draw(g, cv, l + NOTE[0] + 4.0, t + NOTE[1] + 4.0);
        let [x, y, w, h] = [l + SEND[0], t + SEND[1], SEND[2], SEND[3]];
        g.button(cv, "", [x, y, w, h], self.to.is_some());
        icon(cv, x + 4.0, y + 4.0, [20.0, 0.0]);
        if let Some((r, _)) = self.answer.as_ref().filter(|a| a.1.elapsed().as_secs() < 5) {
            let s = r.as_ref().map_or_else(|k| g.tr(&key(k)), |()| "已寄出".to_owned());
            let tw = g.text_width(&s) + 4.0;
            let left = l + (141.5 - (tw + 7.0) / 2.0).floor();
            strip(cv, tex, [left, t - 22.0, tw + 7.0], [if r.is_ok() { 8.0 } else { 0.0 }, 200.0]);
            g.text(cv, &s, left + 6.0, t - 17.0, WHITE, true);
        }
    }

    /// 鼠标停在控件上的说明。
    fn draw_above(&self, g: &Gui, cv: &mut Canvas) {
        let [l, t] = self.at;
        let at = [self.mouse.0 - l, self.mouse.1 - t];
        let mut v: Vec<(String, u32)> = Vec::new();
        let help = |k: &str| {
            let mut v = vec![(g.tr(&key("how_to")), WHITE)];
            v.extend(g.wrap(&g.tr(&key(k)), 170.0).into_iter().map(|s| (s, GRAY)));
            v
        };
        match self.kind {
            K::Workbench => {
                if let Some(r) = self.over(at) {
                    return self.recipe_tip(g, cv, r);
                }
                if inside(RESULT, at) {
                    v = self.out.clone().map_or_else(Vec::new, |s| g.lines(&s));
                } else if inside(HELP, at) {
                    v = help("workbench_info");
                } else if inside(FILTER, at) {
                    v.push((g.tr(if ONLY.load(Relaxed) { "gui.recipebook.toggleRecipes.craftable" } else { "gui.recipebook.toggleRecipes.all" }), WHITE));
                } else if inside(NEAR, at) {
                    v.push((g.tr(&key(if self.home.alone { "workbench.search_neighbours.off" } else { "workbench.search_neighbours.on" })), WHITE));
                } else if let Some(n) = (0..CATS.len()).find(|&n| inside(cat(n), at)) {
                    match CATS[n].first() {
                        None => v.push((g.tr(&key("show_all_categories")), WHITE)),
                        Some(c) => {
                            v.push((g.tr(&format!("filterCategory.refurbished_furniture.{c}")), WHITE));
                            v.push((g.tr(&format!("filterCategory.refurbished_furniture.{c}.desc")), GRAY));
                        }
                    }
                }
            }
            K::PostBox => {
                if inside(INFO, at) {
                    v = help("post_box_info");
                } else if inside(SEND, at) {
                    v.push((g.tr(&key("send")), WHITE));
                } else if inside(MAIL, at)
                    && let Some(&i) = self.mails.get(((at[1] - MAIL[1] + self.scroll) / ROW) as usize)
                {
                    let p = self.boxes[i].0;
                    v.push((format!("{}, {}, {}", p.x, p.y, p.z), WHITE));
                }
            }
            _ => {
                let home = &self.home;
                if inside(SWITCH, at) {
                    v.push((g.tr(if home.enabled { "options.on" } else { "options.off" }), WHITE));
                } else if matches!(self.kind, K::Freezer | K::Microwave) && home.time > 0 && inside([71.0, 34.0, 25.0, 17.0], at) {
                    v.push((format!("{} / {}", home.time, home.need), WHITE));
                } else if self.kind == K::Stove
                    && let Some((_, c)) = home.cook[..3].iter().enumerate().find(|(i, c)| c.time > 0 && inside([84.0 + 18.0 * *i as f32, 36.0, 17.0, 16.0], at))
                {
                    v.push((format!("{} / {}", c.time, c.total), WHITE));
                }
            }
        }
        if v.is_empty() && !self.home.powered && !matches!(self.kind, K::Generator | K::PostBox) {
            let y = if self.kind == K::Workbench { t + 52.0 } else { t - 22.0 };
            if inside(self.banner_at(g, y), [self.mouse.0, self.mouse.1]) {
                v.push((g.tr(&key("no_power")), WHITE));
                let s = g.fill(&key("connect_to_power"), &[&g.tr(&key("electricity_generator")), &g.tr("item.refurbished_furniture.wrench")]);
                v.extend(g.wrap(&s, 170.0).into_iter().map(|s| (s, GRAY)));
            }
        }
        g.tooltip(&v);
    }

    /// 配方要什么材料：打勾的是够了的。按住 Shift 一行写一种。
    fn recipe_tip(&self, g: &Gui, cv: &mut Canvas, r: usize) {
        const BENCH: Tex = gui_tex!("container/workbench", 256, 256);
        let b = &recipes().bench[r];
        let ok = consumed(b, &self.stock).0;
        let turn = (millis() / 1000) as usize;
        let rows: Vec<(Stack, String, bool)> = b
            .need
            .iter()
            .zip(ok)
            .filter(|((ids, _), _)| !ids.is_empty())
            .map(|((ids, n), ok)| {
                let s = Stack::new(ids[turn % ids.len()], 1);
                (Stack { count: (*n).min(s.max() as u32) as u8, ..s }, g.item_name(s.id), ok)
            })
            .collect();
        let name = g.stack_name(&b.out);
        let hold = g.fill(&key("hold_for_details"), &[&g.tr(&key("shift"))]);
        let mut w = g.text_width(&name);
        let h = if g.shift {
            for r in &rows {
                w = w.max(23.0 + g.text_width(&r.1));
            }
            10.0 + 18.0 * rows.len() as f32
        } else {
            w = w.max(rows.len() as f32 * 18.0).max(g.text_width(&hold));
            40.0
        };
        let ((gw, gh), (mx, my)) = (g.size, g.mouse);
        let (mut x, mut y) = (mx + 12.0, my - 12.0);
        if x + w > gw {
            x = (mx - 16.0 - w).max(4.0);
        }
        if y + h + 3.0 > gh {
            y = gh - h - 3.0;
        }
        let frame = [x - 12.0, y - 12.0, w + 24.0, h + 24.0];
        cv.nine_slice("minecraft:tooltip/background", frame, 9.0);
        cv.nine_slice("minecraft:tooltip/frame", frame, 10.0);
        g.text(cv, &name, x, y, WHITE, true);
        for (i, (s, label, ok)) in rows.iter().enumerate() {
            let (ax, ay) = if g.shift { (x, y + 12.0 + 18.0 * i as f32) } else { (x + 18.0 * i as f32, y + 12.0) };
            g.item(cv, s.clone(), ax, ay);
            cv.blit(BENCH, ax, ay, 6.0, 5.0, if *ok { 246.0 } else { 240.0 }, 40.0, WHITE);
            if g.shift {
                g.text(cv, label, ax + 23.0, ay + 4.0, GRAY, true);
            }
        }
        if !g.shift {
            g.text(cv, &hold, x, y + 32.0, GRAY, true);
        }
    }
}

/// 一条横幅：贴图里左边 4 像素、中间 1 像素拉长、右边 3 像素，高 18。
fn strip(cv: &mut Canvas, tex: Tex, [x, y, w]: [f32; 3], [u, v]: [f32; 2]) {
    cv.blit(tex, x, y, 4.0, 18.0, u, v, WHITE);
    cv.stretch(tex, x + 4.0, y, w - 7.0, 18.0, [u + 4.0, v, 1.0, 18.0]);
    cv.blit(tex, x + w - 3.0, y, 3.0, 18.0, u + 5.0, v, WHITE);
}

/// 打字时引擎不要管的键：带字的键留着（字从 `CharTypedPre` 来），Esc 照旧关界面。
pub fn eats(k: &KeyInput) -> bool {
    use keys::*;
    matches!(k.key, BACKSPACE | DELETE | LEFT | RIGHT | UP | DOWN | HOME | END | ENTER | NUMPAD_ENTER) || k.key == V && k.mods.ctrl
}
