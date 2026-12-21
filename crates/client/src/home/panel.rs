//! 家具机器的界面：发电机、冷冻室、微波炉、炉灶、回收桶、工作站、邮筒。格子照样归 gui/screen.rs 管，这里管格子以外的：
//! 开关、进度、配方列表、收件人列表和留言框。机器里的数据每帧从 Level 抄一份（sync）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Instant;

use glam::IVec3;
use sim::furniture::Home;
use sim::furniture::bench::consumed;
use sim::furniture::power::MAX_NODES;
use sim::level::{Kind, kind};
use sim::place::Edits;
use sim::rules::rules;
use winit::keyboard::KeyCode;
use world::BlockId;

use super::note::Note;
use super::{Do, icon, inside};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::Edit;
use crate::gui::screen::{SlotRef, stack_lines, tooltip};
use crate::inventory::{Inventory, Slot, Stack, max_stack};

const WHITE: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xFFAA_AAAA;
const DARK: u32 = 0xFF40_4040;
const SWITCH: [f32; 4] = [148.0, 5.0, 22.0, 12.0];
const WIDGETS: &str = "furniture/gui/widgets";

/// 工作站：配方窗口、两个按钮、说明、分类。
const LIST: [f32; 4] = [46.0, 18.0, 120.0, 88.0];
const FILTER: [f32; 4] = [184.0, 44.0, 26.0, 16.0];
const NEAR: [f32; 4] = [184.0, 62.0, 26.0, 16.0];
const HELP: [f32; 4] = [199.0, 5.0, 10.0, 10.0];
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

/// “只看做得出来的”：关了界面再开还在。
static ONLY: AtomicBool = AtomicBool::new(false);

pub struct Panel {
    pub kind: Kind,
    pub pos: IVec3,
    home: Home,
    /// 工作站：手头的材料、每条配方够不够、做得出来的东西。
    stock: HashMap<BlockId, u32>,
    able: Vec<bool>,
    out: Slot,
    cat: usize,
    /// 现在列出来的配方。
    list: Vec<usize>,
    scroll: f32,
    drag: bool,
    mails: Vec<(IVec3, String)>,
    find: Edit,
    finding: bool,
    note: Note,
    to: Option<IVec3>,
    answer: Option<(bool, String, Instant)>,
    /// 农夫乐事厨锅：底下有火。
    hot: bool,
    /// 森罗烧烤厨具架：架子里的东西和过滤（每帧从 Level 抄）；鼠标上有没有拿着东西（点空格子清过滤要空手）。
    rack: Vec<Slot>,
    pub carrying: bool,
    /// 沉浸工程的机器界面。
    ie: Option<super::ie::IeGui>,
    /// 通用机械的界面。
    mek: Option<super::mek::MekGui>,
}

/// AdvancedRackMenu 的仓位：上排 5 格调料、下排 4 格厨具（相对界面左上角）。
const RACK_SLOTS: [[f32; 2]; 9] = [[26.0, 29.0], [59.0, 29.0], [90.0, 29.0], [121.0, 29.0], [153.0, 29.0], [24.0, 110.0], [60.0, 110.0], [108.0, 110.0], [144.0, 110.0]];
const DEPOSIT: [f32; 4] = [89.0, 65.0, 16.0, 16.0];

impl Panel {
    pub fn new(pos: IVec3, id: BlockId) -> Self {
        Self {
            kind: kind(id),
            pos,
            home: Home::default(),
            stock: HashMap::new(),
            able: Vec::new(),
            out: None,
            cat: 0,
            list: Vec::new(),
            scroll: 0.0,
            drag: false,
            mails: Vec::new(),
            find: Edit::new("", 64),
            finding: false,
            note: Note::new(NOTE[2] - 8.0),
            to: None,
            answer: None,
            hot: false,
            rack: Vec::new(),
            carrying: false,
            ie: (kind(id) == Kind::IeMultiblock || sim::tech::tk(id) == sim::tech::Tk::Desk || sim::tech::crates::is_crate(id) || matches!(sim::tech::tk(id), sim::tech::Tk::Sorter | sim::tech::Tk::FluidSorter | sim::tech::Tk::Batcher | sim::tech::Tk::LogicUnit | sim::tech::Tk::CircuitTable | sim::tech::Tk::Cloche | sim::tech::Tk::Toolbox | sim::tech::Tk::CraftTable)).then(|| super::ie::IeGui::new(pos, id)).flatten(),
            mek: super::mek::MekGui::new(pos, id),
        }
    }

    /// 宽、高、自己的格子、背包左上角。
    pub fn layout(&self) -> (f32, f32, Vec<(SlotRef, f32, f32)>, [f32; 2]) {
        if let Some(m) = &self.mek {
            return m.layout();
        }
        if let Some(ie) = &self.ie {
            return ie.layout();
        }
        let row = |n: usize, w: usize, x: f32, y: f32, o: usize| (0..n).map(move |i| (SlotRef::Box(i + o), x + (i % w) as f32 * 18.0, y + (i / w) as f32 * 18.0));
        match self.kind {
            Kind::Generator => (176.0, 166.0, row(1, 1, 26.0, 42.0, 0).collect(), [8.0, 84.0]),
            Kind::Stove => (176.0, 166.0, row(3, 3, 85.0, 18.0, 0).chain(row(3, 3, 85.0, 54.0, 3)).collect(), [8.0, 84.0]),
            Kind::Recycle => (176.0, 193.0, row(3, 3, 26.0, 29.0, 0).collect(), [8.0, 111.0]),
            Kind::Workbench => (216.0, 229.0, row(12, 2, 8.0, 18.0, 0).chain([(SlotRef::Result, 188.0, 21.0)]).collect(), [28.0, 147.0]),
            Kind::PostBox => (283.0, 172.0, row(6, 2, 235.0, 14.0, 0).collect(), [114.0, 90.0]),
            // CookingPotMenu：六格原料、盛好的饭、容器、出口
            Kind::FdPot => (
                176.0,
                166.0,
                row(6, 3, 30.0, 17.0, 0).chain([(SlotRef::Box(6), 124.0, 26.0), (SlotRef::Box(7), 92.0, 55.0), (SlotRef::Box(8), 124.0, 55.0)]).collect(),
                [8.0, 84.0],
            ),
            Kind::KgRack => (194.0, 235.0, RACK_SLOTS.iter().enumerate().map(|(i, &[x, y])| (SlotRef::Box(i), x, y)).collect(), [26.0, 153.0]),
            _ => (176.0, 166.0, vec![(SlotRef::Box(0), 48.0, 35.0), (SlotRef::Box(1), 108.0, 35.0)], [8.0, 84.0]),
        }
    }

    /// 快捷栏比背包低多少（原版 58；厨具架的界面是 57）。
    pub fn hotbar_gap(&self) -> f32 {
        if self.kind == Kind::KgRack { 57.0 } else { 58.0 }
    }

    /// 界面往左挪多少（AdvancedRackScreen.init：leftPos = width / 2 - 106）。
    pub fn nudge(&self) -> f32 {
        if self.kind == Kind::KgRack { -9.0 } else { 0.0 }
    }

    /// 这一格最多放几个（None = 照物品）。
    pub fn slot_max(&self, k: usize) -> Option<u8> {
        self.ie.as_ref().and_then(|ie| ie.slot_max(k))
    }

    /// 幽灵格（只记样子）。
    pub fn bp_out(&self, k: usize) -> Option<usize> {
        self.ie.as_ref().and_then(|ie| ie.bp_out(k))
    }

    pub fn ghost(&self, k: usize) -> bool {
        self.ie.as_ref().is_some_and(|ie| ie.ghost(k))
    }

    /// 格子里东西的名字后面接的字（电弧炉的进度）。
    pub fn slot_suffix(&self, k: usize) -> Option<String> {
        self.ie.as_ref().and_then(|ie| ie.slot_suffix(k))
    }

    pub fn may_place(&self, k: usize, id: BlockId) -> bool {
        if let Some(m) = &self.mek {
            return m.may_place(k, id);
        }
        if let Some(ie) = &self.ie {
            return ie.may_place(k, id);
        }
        match self.kind {
            Kind::Generator => rules().fuel(id) > 0,
            Kind::Freezer | Kind::Microwave => k == 0,
            Kind::Stove => k < 3,
            Kind::PostBox => Some(id) != world::blocks::reg().item("package"),
            Kind::FdPot => k < 6 || k == 7,
            Kind::KgRack => sim::food::kg::rack_may(&self.rack, k, id),
            _ => true,
        }
    }

    /// Shift 点背包里的东西，往哪几格放（左闭右开）。
    pub fn goes(&self, id: BlockId) -> Option<(usize, usize)> {
        if let Some(m) = &self.mek {
            return m.goes(id);
        }
        if let Some(ie) = &self.ie {
            return ie.goes(id);
        }
        let way = match self.kind {
            Kind::Generator => return (rules().fuel(id) > 0).then_some((0, 1)),
            Kind::Freezer => "freeze",
            Kind::Microwave => "microwave",
            Kind::Stove => return rules().bake("oven", id).map(|_| (0, 3)),
            Kind::Recycle => return Some((0, 3)),
            Kind::Workbench => return Some((0, 12)),
            Kind::FdPot => return Some(if sim::item::name(id) == self.home.vessel { (7, 8) } else { (0, 6) }),
            Kind::KgRack => return Some((0, sim::food::kg::RACK)),
            _ => return self.may_place(0, id).then_some((0, 6)),
        };
        rules().bake(way, id).map(|_| (0, 1))
    }

    /// 抄一份机器现在的样子。
    pub fn sync(&mut self, e: &Edits, inv: &Inventory) {
        if let Some(m) = &mut self.mek {
            return m.sync(e);
        }
        if let Some(ie) = &mut self.ie {
            ie.carrying = inv.carried.is_some();
            ie.carried = inv.carried;
            return ie.sync(e);
        }
        self.home = e.lv.home_at(self.pos).clone();
        self.hot = self.kind == Kind::FdPot && e.heated(self.pos, false);
        if self.kind == Kind::KgRack {
            self.rack = e.lv.entities.get(&self.pos).map_or_else(Vec::new, |b| b.items.clone());
            self.rack.resize(2 * sim::food::kg::RACK, None);
        }
        match self.kind {
            Kind::Workbench => {
                let stock = e.bench_stock(self.pos, &inv.items);
                if stock != self.stock || self.able.is_empty() {
                    self.able = rules().workbench.iter().map(|b| consumed(b, &stock).0.iter().all(|&o| o)).collect();
                    self.stock = stock;
                }
                let on = self.home.powered;
                let r = (self.home.recipe as usize).checked_sub(1).filter(|&r| on && self.able.get(r) == Some(&true));
                self.out = r.map(|r| rules().workbench[r].out);
                let only = ONLY.load(Relaxed);
                self.list = (0..rules().workbench.len())
                    .filter(|&i| {
                        let id = rules().workbench[i].out.id;
                        (self.cat == 0 || CATS[self.cat].iter().any(|t| rules().tag(t).contains(&id))) && (!only || on && self.able[i])
                    })
                    .collect();
            }
            Kind::PostBox => {
                let q = self.find.text().to_lowercase();
                self.to = self.to.filter(|t| e.lv.mailboxes().any(|(p, _)| p == *t));
                self.mails = e.lv.mailboxes().filter(|m| q.is_empty() || m.1.to_lowercase().contains(&q)).map(|(p, n)| (p, n.to_string())).collect();
                self.mails.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.to_array().cmp(&b.0.to_array())));
            }
            _ => {}
        }
        self.scroll = self.scroll.clamp(0.0, self.max());
    }

    /// 点了看配方的地方（JEI）。
    pub fn arrow(&self) -> Option<([f32; 4], Vec<&'static str>)> {
        Some(match self.kind {
            Kind::Generator => ([26.0, 25.0, 14.0, 14.0], vec!["smelting_fuel"]),
            Kind::Freezer => ([71.0, 34.0, 25.0, 17.0], vec!["freezer_solidifying"]),
            Kind::Microwave => ([71.0, 34.0, 25.0, 17.0], vec!["microwave_heating"]),
            Kind::Stove => ([84.0, 36.0, 54.0, 16.0], vec!["oven_baking"]),
            _ => return None,
        })
    }

    pub fn result(&self) -> Slot {
        self.out
    }

    /// 列表最多能往下滚多少像素。
    fn max(&self) -> f32 {
        match self.kind {
            Kind::Workbench if self.home.powered => (self.list.len().div_ceil(6) as f32 * 20.0 - LIST[3]).max(0.0),
            Kind::PostBox => (self.mails.len() as f32 * ROW - MAIL[3]).max(0.0),
            _ => 0.0,
        }
    }

    /// 正在打字的单行框；留言框另算（key、ime）。
    pub fn field(&mut self) -> Option<&mut Edit> {
        if let Some(ie) = &mut self.ie {
            return ie.field();
        }
        self.finding.then_some(&mut self.find)
    }

    /// 沉浸工程的界面（货架、木箱名字）。
    /// 格子提示整个换掉（分拣器开了标签的过滤格）。
    pub fn slot_lines(&self, g: &Gui, k: usize, s: &sim::item::Stack) -> Option<Vec<(String, u32)>> {
        self.ie.as_ref()?.slot_lines(g, k, s)
    }

    pub fn circuit_char(&mut self, g: &Gui, ch: char, out: &mut Vec<Do>) -> bool {
        self.ie.as_mut().is_some_and(|ie| ie.circuit_char(g, ch, out))
    }

    pub fn circuit_flush(&mut self, out: &mut Vec<Do>) {
        if let Some(m) = &mut self.mek {
            m.flush(out);
        }
        if let Some(ie) = &mut self.ie {
            ie.circuit_flush(out);
        }
    }

    /// 画在格子里的东西上面的（通用机械的窗口）。
    pub fn draw_over(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        if let Some(m) = &mut self.mek {
            m.draw_over(g, cv, l, t);
        }
    }

    /// 界面外面也算界面的地方（点了不扔东西）。
    pub fn covers(&self, x: f32, y: f32) -> bool {
        self.mek.as_ref().is_some_and(|m| m.covers(x, y))
    }

    /// 挡住下面格子的窗口。
    pub fn blocks(&self, x: f32, y: f32) -> bool {
        self.mek.as_ref().is_some_and(|m| m.window_covers(x, y))
    }

    /// 测试用：打开面配置窗口。
    pub fn mek_open_side(&mut self) {
        if let Some(m) = &mut self.mek {
            m.open_side();
        }
    }

    pub fn right_clicks(&self) -> bool {
        self.mek.is_some()
    }

    pub fn ie(&self) -> Option<&super::ie::IeGui> {
        self.ie.as_ref()
    }

    pub fn typing(&self) -> Option<[f32; 4]> {
        if let Some(ie) = &self.ie {
            return ie.typing();
        }
        if self.finding { Some(FIND) } else { self.note.on.then_some(NOTE) }
    }

    /// 留言框要的话就吃掉这个键。
    pub fn key(&mut self, g: &mut Gui, code: KeyCode, text: Option<&str>, ctrl: bool, paste: &mut dyn FnMut() -> Option<String>) -> bool {
        if self.mek.as_mut().is_some_and(|m| m.key(code, text)) {
            return true;
        }
        if self.note.on {
            self.note.key(g, code, text, ctrl, paste);
        }
        self.note.on
    }

    pub fn ime(&mut self, g: &mut Gui, t: &str, commit: bool) -> bool {
        if self.note.on {
            if commit { self.note.insert(g, t) } else { self.note.preedit = t.into() }
        }
        self.note.on
    }

    pub fn wheel(&mut self, dy: f32, out: &mut Vec<Do>) {
        if self.mek.as_mut().is_some_and(|m| m.wheel(dy)) {
            return;
        }
        if self.ie.as_mut().is_some_and(|ie| ie.wheel(dy, out)) {
            return;
        }
        self.scroll = (self.scroll - dy * 10.0).clamp(0.0, self.max());
    }

    /// 拖着滚动条。返回 true = 正在拖。
    pub fn slide(&mut self, y: f32) -> bool {
        if self.drag {
            let (top, h, knob) = if self.kind == Kind::Workbench { (18.0, 106.0, 15.0) } else { (MAIL[1], MAIL[3], 27.0) };
            self.scroll = ((y - top - knob / 2.0) / (h - knob)).clamp(0.0, 1.0) * self.max();
        }
        self.drag
    }

    pub fn release(&mut self) -> bool {
        let ie = self.ie.as_mut().is_some_and(|ie| std::mem::take(&mut ie.dragging));
        std::mem::take(&mut self.drag) || ie
    }

    /// 按着鼠标拖（无线电塔的频率条）。返回 true = 在拖。
    pub fn drag_ie(&mut self, x: f32, y: f32, out: &mut Vec<Do>) -> bool {
        self.ie.as_mut().is_some_and(|ie| ie.drag(x, y, out))
    }

    /// 左键点在 (x, y)（相对界面左上角）。返回 true = 点在控件上了。
    pub fn click(&mut self, g: &mut Gui, x: f32, y: f32, shift: bool, right: bool, out: &mut Vec<Do>) -> bool {
        let at = [x, y];
        if let Some(m) = &mut self.mek {
            return m.click(g, x, y, shift, right, out);
        }
        if right {
            return false;
        }
        if let Some(ie) = &mut self.ie {
            return ie.click(x, y, shift, out);
        }
        match self.kind {
            Kind::Workbench => {
                if inside(FILTER, at) {
                    ONLY.fetch_xor(true, Relaxed);
                } else if inside(NEAR, at) {
                    out.push(Do::Alone(self.pos));
                } else if let Some(n) = (0..CATS.len()).find(|&n| inside(cat(n), at)) {
                    (self.cat, self.scroll) = (n, 0.0);
                } else if inside([169.0, 18.0, 12.0, 106.0], at) {
                    self.drag = self.max() > 0.0;
                    self.slide(y);
                } else if inside(LIST, at) {
                    out.extend(self.over(at).map(|r| Do::Pick(self.pos, r as u16 + 1)));
                } else {
                    return false;
                }
            }
            Kind::PostBox => {
                let (f, n) = (inside(FIND, at), inside(NOTE, at));
                if f {
                    self.find.focus();
                    self.find.click(g, x - FIND[0] - 4.0, shift);
                }
                if n {
                    self.note.click(g, x - NOTE[0] - 4.0, y - NOTE[1] - 4.0);
                }
                (self.finding, self.note.on) = (f, n);
                if f || n {
                } else if inside([94.0, MAIL[1], 6.0, MAIL[3]], at) {
                    self.drag = self.max() > 0.0;
                    self.slide(y);
                } else if inside(MAIL, at) {
                    if let Some((p, _)) = self.mails.get(((y - MAIL[1] + self.scroll) / ROW) as usize) {
                        self.to = (self.to != Some(*p)).then_some(*p);
                    }
                } else if inside(SEND, at) {
                    out.extend(self.to.map(|to| Do::Mail(self.pos, to, self.note.text())));
                } else {
                    return false;
                }
            }
            // AdvancedRackScreen.mouseClicked：回收；AdvancedRackMenu.clicked：空手点空着、有过滤的格子 = 忘掉过滤
            Kind::KgRack => {
                if inside(DEPOSIT, at) {
                    out.push(Do::RackDeposit(self.pos));
                } else if let Some(k) = (0..sim::food::kg::RACK).find(|&k| inside([RACK_SLOTS[k][0] - 1.0, RACK_SLOTS[k][1] - 1.0, 18.0, 18.0], at))
                    && !self.carrying
                    && self.rack[k].is_none()
                    && self.rack[sim::food::kg::RACK + k].is_some()
                {
                    out.push(Do::RackForget(self.pos, k));
                } else {
                    return false;
                }
            }
            _ if inside(SWITCH, at) => out.push(Do::Toggle(self.pos)),
            _ => return false,
        }
        true
    }

    /// 寄出去了没有：Err 里是为什么（空的 = 里面没东西，不用说）。
    pub fn answer(&mut self, r: Result<(), &'static str>) {
        match r {
            Ok(()) => {
                self.note.clear();
                self.answer = Some((true, "已寄出".into(), Instant::now()));
            }
            Err("") => {}
            Err(e) => self.answer = Some((false, e.into(), Instant::now())),
        }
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

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, (mx, my): (f32, f32)) {
        if let Some(m) = &mut self.mek {
            m.hover(mx - l, my - t);
            return m.draw(g, cv, l, t);
        }
        if let Some(ie) = &mut self.ie {
            ie.hover(mx - l, my - t);
            return ie.draw(g, cv, l, t);
        }
        if self.kind == Kind::FdPot {
            return self.draw_pot(g, cv, l, t);
        }
        if self.kind == Kind::KgRack {
            return self.draw_rack(g, cv, l, t, [mx - l, my - t]);
        }
        let at = [mx - l, my - t];
        let (w, h, _, [ix, iy]) = self.layout();
        let name = match self.kind {
            Kind::Generator => "electricity_generator",
            Kind::Freezer => "freezer",
            Kind::Microwave => "microwave",
            Kind::Stove => "stove",
            Kind::Recycle => "recycle_bin",
            Kind::Workbench => "workbench",
            _ => "post_box",
        };
        let Some(tex) = g.tex(&format!("furniture/gui/container/{name}")) else { return };
        let own = g.tr("container.inventory");
        if self.kind == Kind::PostBox {
            cv.blit_sub(tex, l, t, w + 25.0, h, 0.0, 0.0, w + 25.0, h, WHITE);
            let s = g.tr("furniture.mailboxes");
            g.text(cv, &s, l + 8.0, t + 6.0, 0xFFE0_E0E0, false);
            g.text(cv, &own, l + 113.0, t + h - 93.0, DARK, false);
        } else {
            cv.blit_sub(tex, l, t, w, h, 0.0, 0.0, w, h, WHITE);
            let s = g.tr(&format!("furniture.container.{name}"));
            g.text(cv, &s, l + 8.0, t + 6.0, DARK, false);
            g.text(cv, &own, l + ix, t + iy - 12.0, DARK, false);
        }
        let part = |cv: &mut Canvas, [x, y, w, h]: [f32; 4], u: f32, v: f32| cv.blit_sub(tex, l + x, t + y, w, h, u, v, w, h, WHITE);
        let home = &self.home;
        match self.kind {
            Kind::Generator => {
                if home.energy > 0 && home.total > 0 {
                    let v = (14.0 * home.energy as f32 / home.total as f32).ceil();
                    part(cv, [26.0, 25.0 + 14.0 - v, 14.0, v], 176.0, 14.0 - v);
                }
                let (key, color, uv) = if home.overloaded {
                    ("overloaded", 0xFFD6_9F2C, [30.0, 0.0])
                } else if home.enabled && home.powered {
                    ("online", 0xFF79_BB23, [50.0, 0.0])
                } else if home.enabled && home.energy == 0 {
                    ("no_fuel", 0xFFD6_9F2C, [10.0, 10.0])
                } else {
                    ("offline", 0xFFC3_3636, [40.0, 0.0])
                };
                icon(g, cv, l + 66.0, t + 29.0, uv);
                icon(g, cv, l + 66.0, t + 46.0, [0.0, 10.0]);
                let s = g.tr(&format!("furniture.status.{key}"));
                g.text(cv, &s, l + 80.0, t + 30.0, color, true);
                let s = format!("{} / {MAX_NODES}", home.nodes);
                g.text(cv, &s, l + 80.0, t + 47.0, if home.nodes as usize > MAX_NODES { 0xFFC3_3636 } else { WHITE }, true);
            }
            Kind::Freezer | Kind::Microwave if home.time > 0 && home.need > 0 => {
                part(cv, [71.0, 34.0, (25.0 * home.time as f32 / home.need as f32).ceil(), 17.0], 176.0, 0.0);
            }
            Kind::Recycle => {
                // 原来装经验的格子和按钮：没有经验，盖掉
                cv.fill(l + 24.0, t + 52.0, l + 126.0, t + 72.0, 0xFFC6_C6C6);
                cv.fill(l + 113.0, t + 18.0, l + 160.0, t + 74.0, 0xFFC6_C6C6);
                if home.working {
                    part(cv, [85.0, 28.0, (25.0 * home.time as f32 / home.need.max(1) as f32).ceil(), 17.0], 176.0, 0.0);
                }
            }
            Kind::Stove => {
                if home.powered && home.enabled {
                    part(cv, [32.0, 23.0, 40.0, 40.0], 176.0, 16.0 + 40.0 * (super::millis() / 100 % 3) as f32);
                }
                for (i, c) in home.cook[..3].iter().enumerate().filter(|c| c.1.time > 0 && c.1.total > 0) {
                    part(cv, [84.0 + 18.0 * i as f32, 36.0, 17.0, (16.0 * c.time as f32 / c.total as f32).ceil()], 190.0, 0.0);
                }
            }
            _ => {}
        }
        match self.kind {
            Kind::Workbench => self.draw_bench(g, cv, l, t, at),
            Kind::PostBox => self.draw_post(g, cv, l, t),
            _ => {
                if let Some(r) = g.tex(WIDGETS) {
                    cv.blit_sub(r, l + SWITCH[0], t + SWITCH[1], 22.0, 12.0, 0.0, if self.home.enabled { 12.0 } else { 0.0 }, 22.0, 12.0, WHITE);
                }
                if self.kind != Kind::Generator && !self.home.powered {
                    self.banner(g, cv, l, t - 22.0);
                }
            }
        }
    }

    /// 农夫乐事厨锅（CookingPotScreen.renderBg / renderLabels）。
    fn draw_pot(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        let Some(tex) = g.tex("fd/gui/cooking_pot") else { return };
        cv.blit_sub(tex, l, t, 176.0, 166.0, 0.0, 0.0, 176.0, 166.0, WHITE);
        if self.hot {
            cv.blit_sub(tex, l + 47.0, t + 55.0, 17.0, 15.0, 176.0, 0.0, 17.0, 15.0, WHITE);
        }
        let (i, j) = (self.home.time as f32, self.home.need as f32);
        let w = if i > 0.0 && j > 0.0 { (i * 24.0 / j).floor() } else { 0.0 };
        cv.blit_sub(tex, l + 89.0, t + 25.0, w + 1.0, 17.0, 176.0, 15.0, w + 1.0, 17.0, WHITE);
        let s = g.tr("farmersdelight.container.cooking_pot");
        g.text(cv, &s, l + 28.0, t + 6.0, DARK, false);
        let own = g.tr("container.inventory");
        g.text(cv, &own, l + 8.0, t + 166.0 - 96.0 + 2.0, DARK, false);
    }

    /// 森罗烧烤高级厨具架（AdvancedRackScreen.renderBg）：底图、回收按钮、仓位底色、空格子上半透明的过滤。
    fn draw_rack(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, at: [f32; 2]) {
        if let Some(tex) = g.tex("grilling/gui/advanced_rack_settings") {
            cv.blit_sub(tex, l, t, 194.0, 235.0, 0.0, 0.0, 194.0, 235.0, WHITE);
        }
        let on = inside(DEPOSIT, at);
        if let Some(r) = g.tex(if on { "grilling/gui/advanced_rack_deposit_selected" } else { "grilling/gui/advanced_rack_deposit" }) {
            cv.blit(r, l + DEPOSIT[0], t + DEPOSIT[1], 16.0, 16.0);
        }
        for (k, &[x, y]) in RACK_SLOTS.iter().enumerate() {
            let (x, y) = (l + x, t + y);
            cv.fill(x, y, x + 16.0, y + 16.0, 0x8066_6666);
            if self.rack[k].is_none()
                && let Some(f) = self.rack[sim::food::kg::RACK + k]
            {
                g.item(cv, f, x, y, 0.0);
                cv.fill(x, y, x + 16.0, y + 16.0, 0x6610_1418);
            }
        }
    }

    /// 厨具架的数量（AdvancedRackScreen.drawCount：一件也写 1）。
    pub fn draw_rack_counts(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        for (k, &[x, y]) in RACK_SLOTS.iter().enumerate() {
            if let Some(s) = self.rack[k].filter(|s| s.count == 1) {
                let n = s.count.to_string();
                let w = g.text_width(&n);
                g.text(cv, &n, l + x + 16.0 - w, t + y + 8.0, WHITE, true);
            }
        }
    }

    /// “缺少电力”的牌子摆在哪。
    fn banner_at(&self, g: &mut Gui, l: f32, y: f32) -> [f32; 4] {
        let s = g.tr("furniture.no_power");
        let w = 23.0 + g.text_width(&s);
        [l + ((self.layout().0 - w) / 2.0).floor(), y, w, 18.0]
    }

    fn banner(&self, g: &mut Gui, cv: &mut Canvas, l: f32, y: f32) {
        let [x, y, w, _] = self.banner_at(g, l, y);
        if let Some(r) = g.tex(WIDGETS) {
            cv.blit_sub(r, x, y, 4.0, 18.0, 0.0, 46.0, 4.0, 18.0, WHITE);
            cv.blit_sub(r, x + 4.0, y, w - 7.0, 18.0, 4.0, 46.0, 1.0, 18.0, WHITE);
            cv.blit_sub(r, x + w - 3.0, y, 3.0, 18.0, 5.0, 46.0, 3.0, 18.0, WHITE);
        }
        icon(g, cv, x + 5.0, y + 4.0, [20.0, 20.0]);
        let s = g.tr("furniture.no_power");
        g.text(cv, &s, x + 18.0, y + 5.0, WHITE, true);
    }

    fn draw_bench(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, at: [f32; 2]) {
        let Some(tex) = g.tex("furniture/gui/container/workbench") else { return };
        let (max, on) = (self.max(), self.home.powered);
        let bar = if max > 0.0 { self.scroll / max * (106.0 - 15.0) } else { 0.0 };
        cv.blit_sub(tex, l + 169.0, t + 18.0 + bar, 12.0, 15.0, if max > 0.0 { 216.0 } else { 228.0 }, 40.0, 12.0, 15.0, WHITE);
        let [x, y, w, h] = [l + LIST[0], t + LIST[1], LIST[2], LIST[3]];
        let old = cv.clip(x, y, x + w, y + h);
        let first = (self.scroll / 20.0) as usize * 6;
        for (k, &i) in self.list.iter().enumerate().skip(first).take(36) {
            let (bx, by) = (x + (k % 6) as f32 * 20.0, y + (k / 6) as f32 * 20.0 - self.scroll);
            let (u, v) = (if on && self.able[i] { 216.0 } else { 236.0 }, if i + 1 == self.home.recipe as usize { 20.0 } else { 0.0 });
            cv.blit_sub(tex, bx, by, 20.0, 20.0, u, v, 20.0, 20.0, WHITE);
            g.item(cv, rules().workbench[i].out, bx + 2.0, by + 2.0, 0.0);
        }
        cv.unclip(old);
        if !on {
            cv.fill(x, y, x + w, y + h, 0xAA00_0000);
        }
        let n = format!("recipe_book/filter_{}{}", if ONLY.load(Relaxed) { "enabled" } else { "disabled" }, if inside(FILTER, at) { "_highlighted" } else { "" });
        if let Some(r) = g.sprite(&n) {
            cv.blit(r, l + FILTER[0], t + FILTER[1], 26.0, 16.0);
        }
        let n = format!("furniture/gui/sprites/search_neighbours_{}{}", if self.home.alone { "unselected" } else { "selected" }, if inside(NEAR, at) { "_focused" } else { "" });
        if let Some(r) = g.tex(&n) {
            cv.blit(r, l + NEAR[0], t + NEAR[1], 26.0, 16.0);
        }
        for n in 0..CATS.len() {
            let r = cat(n);
            let v = if inside(r, at) { 87.0 } else if self.cat == n { 71.0 } else { 55.0 };
            cv.blit_sub(tex, l + r[0], t + r[1], 20.0, 16.0, 216.0, v, 20.0, 16.0, WHITE);
            cv.blit_sub(tex, l + r[0] + 3.0, t + r[1] + 1.0, 14.0, 14.0, 236.0, 55.0 + 14.0 * n as f32, 14.0, 14.0, WHITE);
        }
        if !on {
            self.banner(g, cv, l, t + 52.0);
        }
    }

    fn draw_post(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        let Some(tex) = g.tex("furniture/gui/container/post_box") else { return };
        let [x, y, w, h] = [l + MAIL[0], t + MAIL[1], MAIL[2], MAIL[3]];
        let old = cv.clip(x, y, x + w, y + h);
        let face = g.tex("entity/player/wide/steve");
        for (i, (p, name)) in self.mails.iter().enumerate() {
            let ey = y + i as f32 * ROW - self.scroll;
            if ey + ROW < y || ey > y + h {
                continue;
            }
            let on = self.to == Some(*p);
            cv.blit_sub(tex, x, ey, 85.0, 14.0, 0.0, if on { 172.0 } else { 186.0 }, 85.0, 14.0, WHITE);
            if let Some(f) = face {
                cv.blit_sub(f, x + 3.0, ey + 3.0, 8.0, 8.0, 8.0, 8.0, 8.0, 8.0, WHITE);
                cv.blit_sub(f, x + 3.0, ey + 3.0, 8.0, 8.0, 40.0, 8.0, 8.0, 8.0, WHITE);
            }
            let s = if name.is_empty() { g.tr("furniture.container.mailbox") } else { name.clone() };
            g.text(cv, &s, x + 15.0, ey + 3.0, if on { 0xFFFF_FF55 } else { WHITE }, true);
        }
        cv.unclip(old);
        let max = self.max();
        let bar = if max > 0.0 { self.scroll / max * (h - 27.0) } else { 0.0 };
        if let Some(r) = g.sprite(if max > 0.0 { "container/villager/scroller" } else { "container/villager/scroller_disabled" }) {
            cv.blit(r, x + w + 1.0, y + bar, 6.0, 27.0);
        }
        let hint = g.tr("furniture.search");
        self.find.draw_bare(g, cv, [l + FIND[0], t + FIND[1], FIND[2], FIND[3]], self.finding, &hint);
        self.note.draw(g, cv, l + NOTE[0] + 4.0, t + NOTE[1] + 4.0);
        let [x, y, w, h] = [l + SEND[0], t + SEND[1], SEND[2], SEND[3]];
        if self.to.is_some() {
            g.button(cv, "", [x, y, w, h]);
        } else if let Some(r) = g.sprite("widget/button_disabled") {
            cv.nine_slice(r, x, y, w, h, [3.0; 4], WHITE, false);
        }
        icon(g, cv, x + 4.0, y + 4.0, [20.0, 0.0]);
        if let Some((ok, s, _)) = self.answer.as_ref().filter(|a| a.2.elapsed().as_secs() < 5) {
            let s = g.tr(s);
            let tw = g.text_width(&s) + 4.0;
            let left = l + (141.5 - (tw + 7.0) / 2.0).floor();
            let u = if *ok { 8.0 } else { 0.0 };
            cv.blit_sub(tex, left, t - 22.0, 4.0, 18.0, u, 200.0, 4.0, 18.0, WHITE);
            cv.blit_sub(tex, left + 4.0, t - 22.0, tw, 18.0, u + 4.0, 200.0, 1.0, 18.0, WHITE);
            cv.blit_sub(tex, left + 4.0 + tw, t - 22.0, 3.0, 18.0, u + 5.0, 200.0, 3.0, 18.0, WHITE);
            g.text(cv, &s, left + 6.0, t - 17.0, WHITE, true);
        }
    }

    /// 鼠标停在控件上的说明。
    pub fn tooltip(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, (mx, my): (f32, f32)) {
        if let Some(m) = &self.mek {
            m.tooltip(g, cv, l, t, (mx, my));
            return;
        }
        if let Some(ie) = &self.ie {
            ie.tooltip(g, cv, l, t, (mx, my));
            return;
        }
        let at = [mx - l, my - t];
        let mut v: Vec<(String, u32)> = Vec::new();
        let help = |g: &mut Gui, key: &str| {
            let s = g.tr(key);
            let mut v = vec![(g.tr("furniture.how_to"), WHITE)];
            v.extend(g.wrap(&s, 170.0).into_iter().map(|s| (s, GRAY)));
            v
        };
        match self.kind {
            // 空格子上显示过滤是什么；回收按钮
            Kind::KgRack => {
                if let Some(f) = (0..sim::food::kg::RACK).find(|&k| inside([RACK_SLOTS[k][0], RACK_SLOTS[k][1], 16.0, 16.0], at)).filter(|&k| self.rack[k].is_none()).and_then(|k| self.rack[sim::food::kg::RACK + k]) {
                    let lines = stack_lines(g, &f);
                    tooltip(g, cv, &lines, mx, my, true);
                } else if inside(DEPOSIT, at) {
                    v.push((g.tr("gui.kaleidoscope_grilling.rack_deposit"), WHITE));
                    tooltip(g, cv, &v, mx, my, true);
                }
                return;
            }
            Kind::FdPot => {
                if inside([47.0, 55.0, 17.0, 15.0], at) {
                    v.push((g.tr(if self.hot { "farmersdelight.container.cooking_pot.heated" } else { "farmersdelight.container.cooking_pot.not_heated" }), WHITE));
                }
                tooltip(g, cv, &v, mx, my, true);
                return;
            }
            Kind::Workbench => {
                if let Some(r) = self.over(at) {
                    return self.recipe_tip(g, cv, r, (mx, my));
                }
                if inside(HELP, at) {
                    v = help(g, "furniture.workbench_info");
                } else if inside(FILTER, at) {
                    v.push((g.tr(if ONLY.load(Relaxed) { "gui.recipebook.toggleRecipes.craftable" } else { "gui.recipebook.toggleRecipes.all" }), WHITE));
                } else if inside(NEAR, at) {
                    v.push((g.tr(if self.home.alone { "furniture.workbench.search_neighbours.off" } else { "furniture.workbench.search_neighbours.on" }), WHITE));
                } else if let Some(n) = (0..CATS.len()).find(|&n| inside(cat(n), at)) {
                    match CATS[n].first() {
                        None => v.push((g.tr("furniture.show_all_categories"), WHITE)),
                        Some(c) => {
                            v.push((g.tr(&format!("furniture.filterCategory.{c}")), WHITE));
                            v.push((g.tr(&format!("furniture.filterCategory.{c}.desc")), GRAY));
                        }
                    }
                }
            }
            Kind::PostBox => {
                if inside(INFO, at) {
                    v = help(g, "furniture.post_box_info");
                } else if inside(SEND, at) {
                    v.push((g.tr("furniture.send"), WHITE));
                } else if inside(MAIL, at)
                    && let Some((p, _)) = self.mails.get(((at[1] - MAIL[1] + self.scroll) / ROW) as usize)
                {
                    v.push((format!("{}, {}, {}", p.x, p.y, p.z), WHITE));
                }
            }
            _ => {
                let home = &self.home;
                if inside(SWITCH, at) {
                    v.push((g.tr(if home.enabled { "options.on" } else { "options.off" }), WHITE));
                } else if matches!(self.kind, Kind::Freezer | Kind::Microwave) && home.time > 0 && inside([71.0, 34.0, 25.0, 17.0], at) {
                    v.push((format!("{} / {}", home.time, home.need), WHITE));
                } else if self.kind == Kind::Stove
                    && let Some((_, c)) = home.cook[..3].iter().enumerate().find(|(i, c)| c.time > 0 && inside([84.0 + 18.0 * *i as f32, 36.0, 17.0, 16.0], at))
                {
                    v.push((format!("{} / {}", c.time, c.total), WHITE));
                }
            }
        }
        if v.is_empty() && !self.home.powered && !matches!(self.kind, Kind::Generator | Kind::PostBox) {
            let y = if self.kind == Kind::Workbench { t + 52.0 } else { t - 22.0 };
            if inside(self.banner_at(g, l, y), [mx, my]) {
                v.push((g.tr("furniture.no_power"), WHITE));
                let (a, b) = (g.tr("furniture.electricity_generator"), world::blocks::reg().item("wrench").map_or(String::new(), |i| g.item_name(i)));
                let s = g.fill("furniture.connect_to_power", &[&a, &b]);
                v.extend(g.wrap(&s, 170.0).into_iter().map(|s| (s, GRAY)));
            }
        }
        tooltip(g, cv, &v, mx, my, true);
    }

    /// 配方要什么材料：打勾的是够了的。按住 Shift 一行写一种。
    fn recipe_tip(&self, g: &mut Gui, cv: &mut Canvas, r: usize, (mx, my): (f32, f32)) {
        let b = &rules().workbench[r];
        let ok = consumed(b, &self.stock).0;
        let turn = (super::millis() / 1000) as usize;
        let rows: Vec<(Stack, String)> = b
            .need
            .iter()
            .filter(|(ids, _)| !ids.is_empty())
            .map(|(ids, n)| {
                let id = ids[turn % ids.len()];
                (Stack::new(id, (*n).min(max_stack(id))), g.item_name(id))
            })
            .collect();
        let name = stack_lines(g, &b.out)[0].0.clone();
        let shift = g.tr("furniture.shift");
        let hold = g.fill("furniture.hold_for_details", &[&shift]);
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
        let (gw, gh) = g.size;
        let (mut x, mut y) = (mx + 12.0, my - 12.0);
        if x + w > gw {
            x = (mx - 16.0 - w).max(4.0);
        }
        if y + h + 3.0 > gh {
            y = gh - h - 3.0;
        }
        if let Some(r) = g.sprite("tooltip/background") {
            cv.nine_slice(r, x - 12.0, y - 12.0, w + 24.0, h + 24.0, [9.0; 4], WHITE, false);
        }
        if let Some(r) = g.sprite("tooltip/frame") {
            cv.nine_slice(r, x - 12.0, y - 12.0, w + 24.0, h + 24.0, [10.0; 4], WHITE, true);
        }
        g.text(cv, &name, x, y, WHITE, true);
        let tex = g.tex("furniture/gui/container/workbench");
        for (i, ((s, label), ok)) in rows.iter().zip(&ok).enumerate() {
            let (ax, ay) = if g.shift { (x, y + 12.0 + 18.0 * i as f32) } else { (x + 18.0 * i as f32, y + 12.0) };
            g.item(cv, *s, ax, ay, 0.0);
            if let Some(tex) = tex {
                cv.blit_sub(tex, ax, ay, 6.0, 5.0, if *ok { 246.0 } else { 240.0 }, 40.0, 6.0, 5.0, WHITE);
            }
            if g.shift {
                g.text(cv, label, ax + 23.0, ay + 4.0, GRAY, true);
            }
        }
        if !g.shift {
            g.text(cv, &hold, x, y + 32.0, GRAY, true);
        }
    }
}
