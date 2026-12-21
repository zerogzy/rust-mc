//! 森罗烧烤高级厨具架的快捷界面（RackShortcutScreen）：按住 Caps Lock 弹出最近那个架子的九格，
//! 松开时鼠标指着哪格就把它换到手上（指着回收按钮 = 回收），也能直接点、按数字键。

use glam::{Affine2, IVec3, Vec2};
use sim::food::kg::RACK;
use sim::level::Level;
use winit::keyboard::KeyCode;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::{stack_lines, tooltip};
use crate::guns::ui::Out;
use crate::home::Do;
use crate::inventory::{Inventory, Slot, Stack};

/// 厨具架的键（Caps Lock）正按着：物品栏里左键点着合并热食（RackKeyHandler.capsHeld）。
pub static CAPS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// RackShortcutMenu 的仓位（相对界面左上角）。
const SLOTS: [[f32; 2]; 9] = [[26.0, 29.0], [59.0, 29.0], [90.0, 29.0], [121.0, 29.0], [153.0, 29.0], [24.0, 108.0], [60.0, 108.0], [108.0, 108.0], [144.0, 108.0]];
const DEPOSIT: [f32; 2] = [89.0, 64.0];
const W: f32 = 194.0;
const H: f32 = 198.0;

pub struct Shortcut {
    pub pos: IVec3,
    /// 按着的键（松开就选）。
    key: KeyCode,
    /// 架子里的东西、过滤（每帧从 Level 抄）。
    items: Vec<Slot>,
    /// 手上这格上次是从这个架子哪格拿的。
    remembered: Option<usize>,
    /// 开了多久（秒）。
    age: f32,
    hovered: Option<usize>,
    deposit: bool,
}

impl Shortcut {
    pub fn new(pos: IVec3, key: KeyCode) -> Self {
        Self { pos, key, items: vec![None; 2 * RACK], remembered: None, age: 0.0, hovered: None, deposit: false }
    }

    /// easedProgress：9 刻里从 0.84 倍放大到 1 倍、从下面 10 像素升上来。
    fn progress(&self) -> f32 {
        let p = (self.age * 20.0 / 9.0).clamp(0.0, 1.0);
        1.0 - (1.0 - p).powi(3)
    }

    fn corner(g: &Gui) -> (f32, f32) {
        let (w, h) = (g.size.0.floor(), g.size.1.floor());
        ((w / 2.0).floor() - 97.0, ((h / 2.0).floor() - 72.0).min(h - H).max(0.0))
    }

    /// 鼠标在没缩放的界面里的位置（logicalMouseX / Y）。
    fn logical(&self, g: &Gui) -> (f32, f32) {
        let p = self.progress();
        let s = 0.84 + p * 0.16;
        let (cx, cy) = (g.size.0.floor() / 2.0, g.size.1.floor() / 2.0);
        (cx + (g.mouse.0 - cx) / s, cy + (g.mouse.1 - cy - (1.0 - p) * 10.0) / s)
    }

    fn at(&self, g: &Gui, (mx, my): (f32, f32)) -> Option<usize> {
        let (l, t) = Self::corner(g);
        (0..RACK).find(|&i| {
            let (x, y) = (l + SLOTS[i][0], t + SLOTS[i][1]);
            mx >= x && mx < x + 16.0 && my >= y && my < y + 16.0
        })
    }

    fn on_deposit(g: &Gui, (mx, my): (f32, f32)) -> bool {
        let (l, t) = Self::corner(g);
        mx >= l + DEPOSIT[0] && mx < l + DEPOSIT[0] + 16.0 && my >= t + DEPOSIT[1] && my < t + DEPOSIT[1] + 16.0
    }

    fn hover(&mut self, g: &Gui) {
        let m = self.logical(g);
        self.hovered = self.at(g, m);
        self.deposit = Self::on_deposit(g, m);
    }

    /// 每帧：架子还在不在、在不在 8 格内；抄一份里面的东西。返回 false = 该关了。
    pub fn frame(&mut self, inv: &Inventory, lv: &Level, ok: bool, dt: f64) -> bool {
        self.age += dt as f32;
        let Some(be) = lv.entities.get(&self.pos).filter(|_| ok) else { return false };
        self.items.clone_from(&be.items);
        self.items.resize(2 * RACK, None);
        self.remembered = inv.rack.get(inv.selected).copied().flatten().filter(|m| m.0 == self.pos).map(|m| m.1 as usize);
        true
    }

    fn select(&self, k: usize, out: &mut Vec<Out>) {
        out.push(Out::Home(Do::RackSwap(self.pos, k)));
        out.push(Out::Close);
    }

    /// 数字键（快捷栏 1–9 的键）：直接拿那格。
    pub fn hotbar(&mut self, k: usize, out: &mut Vec<Out>) {
        if self.items.get(k).copied().flatten().is_some() {
            self.select(k, out);
        }
    }

    pub fn input(&mut self, g: &Gui, e: crate::guns::ui::In, out: &mut Vec<Out>) {
        use crate::guns::ui::In;
        self.hover(g);
        match e {
            In::Down(0, _) => {
                if self.deposit {
                    out.push(Out::Home(Do::RackDeposit(self.pos)));
                    out.push(Out::Close);
                } else if let Some(k) = self.hovered.filter(|&k| self.items[k].is_some()) {
                    self.select(k, out);
                }
            }
            // keyReleased：松开 Caps Lock = 选指着的那个
            In::Release(code) if code == self.key => {
                if self.deposit {
                    out.push(Out::Home(Do::RackDeposit(self.pos)));
                    out.push(Out::Close);
                } else if let Some(k) = self.hovered.filter(|&k| self.items[k].is_some()) {
                    self.select(k, out);
                } else {
                    out.push(Out::Close);
                }
            }
            _ => {}
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        self.hover(g);
        let p = self.progress();
        let s = 0.84 + p * 0.16;
        let (cx, cy) = (g.size.0.floor() / 2.0, g.size.1.floor() / 2.0);
        let k = cv.scale;
        let old = cv.xf;
        cv.xf = Some(Affine2::from_translation(Vec2::new(cx * k, (cy + (1.0 - p) * 10.0) * k)) * Affine2::from_scale(Vec2::splat(s)) * Affine2::from_translation(Vec2::new(-cx * k, -cy * k)));
        let (l, t) = Self::corner(g);
        if let Some(r) = g.tex("grilling/gui/advanced_rack_shortcut") {
            cv.blit_sub(r, l, t, W, H, 0.0, 0.0, W, H, 0xFFFF_FFFF);
        }
        for i in 0..RACK {
            let (x, y) = (l + SLOTS[i][0] - 1.0, t + SLOTS[i][1] - 1.0);
            cv.fill(x + 1.0, y + 1.0, x + 17.0, y + 17.0, 0x8066_6666);
            if self.hovered == Some(i) {
                outline(cv, x, y, 0xFFF0_B957);
            } else if self.remembered == Some(i) {
                outline(cv, x, y, 0xFF9A_7135);
            }
            if self.items[i].is_none()
                && let Some(f) = self.items[RACK + i]
            {
                g.item(cv, Stack { count: 1, ..f }, x + 1.0, y + 1.0, 0.0);
                cv.fill(x + 1.0, y + 1.0, x + 17.0, y + 17.0, 0x7710_1418);
            }
        }
        if let Some(r) = g.tex(if self.deposit { "grilling/gui/advanced_rack_deposit_selected" } else { "grilling/gui/advanced_rack_deposit" }) {
            cv.blit(r, l + DEPOSIT[0], t + DEPOSIT[1], 16.0, 16.0);
        }
        for i in 0..RACK {
            let (x, y) = (l + SLOTS[i][0], t + SLOTS[i][1]);
            if let Some(s) = self.items[i] {
                g.item(cv, Stack { count: 1, ..s }, x, y, 0.0);
            }
            // drawCount：有过滤或有东西就写数（空的写 0）
            if self.items[i].is_some() || self.items[RACK + i].is_some() {
                let n = self.items[i].map_or(0, |s| s.count).to_string();
                let w = g.text_width(&n);
                g.text(cv, &n, x + 16.0 - w, y + 8.0, 0xFFFF_FFFF, true);
            }
        }
        cv.xf = old;
        if p > 0.9 {
            let (mx, my) = g.mouse;
            let shown = self.hovered.and_then(|k| self.items[k].or(self.items[RACK + k]));
            if let Some(st) = shown {
                let lines = stack_lines(g, &st);
                tooltip(g, cv, &lines, mx, my, true);
            } else if self.deposit {
                let lines = vec![(g.tr("gui.kaleidoscope_grilling.rack_deposit"), 0xFFFF_FFFF)];
                tooltip(g, cv, &lines, mx, my, true);
            }
        }
    }
}

fn outline(cv: &mut Canvas, x: f32, y: f32, c: u32) {
    cv.fill(x, y, x + 18.0, y + 1.0, c);
    cv.fill(x, y + 17.0, x + 18.0, y + 18.0, c);
    cv.fill(x, y, x + 1.0, y + 18.0, c);
    cv.fill(x + 17.0, y, x + 18.0, y + 18.0, c);
}
