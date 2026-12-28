//! 高级厨具架的两个界面：右键打开的（AdvancedRackScreen），和按住快捷键在准星旁边弹出来的（RackShortcutScreen）。

use modapi::client::key::KeyInput;
use modapi::client::menu::{MenuPainter, MenuPart, MenuView};
use modapi::client::screen::{InventoryKey, Screen, ScreenCtx, Screens};
use modapi::client::{ContainerScreen, GuiGraphics, KeyMapping, MouseButtonEvent};
use modapi::{IVec3, Payload, Slot, Stack};
use std::time::Instant;

use super::Shared;
use crate::net::Ask;
use crate::rack::{CELLS, RACK};

const WHITE: u32 = 0xFFFF_FFFF;
const SHADE: u32 = 0x8066_6666;

fn tex(n: &str) -> String {
    format!("kaleidoscope_grilling:textures/gui/{n}.png")
}

fn inside(m: (f32, f32), x: f32, y: f32) -> bool {
    m.0 >= x && m.0 < x + 16.0 && m.1 >= y && m.1 < y + 16.0
}

/// 回收按钮。
fn button(g: &mut dyn GuiGraphics, x: i32, y: i32, over: bool) {
    g.blit(&tex(if over { "advanced_rack_deposit_selected" } else { "advanced_rack_deposit" }), x, y, 0.0, 0.0, 16, 16, 16, 16, WHITE);
}

/// 空格子里原来放什么，盖一层暗的。
fn ghost(g: &mut dyn GuiGraphics, s: Stack, x: i32, y: i32, dark: u32) {
    g.item(&Stack { count: 1, ..s }, x, y);
    g.fill(x, y, x + 16, y + 16, dark);
}

fn count(g: &mut dyn GuiGraphics, n: u8, x: i32, y: i32) {
    let s = n.to_string();
    let w = g.text_width(&s);
    g.text(&s, x + 16 - w, y + 8, WHITE, true);
}

// ---------------- 右键打开的 ----------------

/// 开着的那个架子：在哪、界面左上角、里面的东西（前 9 格）和过滤（后 9 格）。
#[derive(Default)]
pub struct Panel {
    pos: IVec3,
    at: [i32; 2],
    items: Vec<Slot>,
    mouse: (i32, i32),
}

const SIZE: (i32, i32) = (194, 235);
const DEPOSIT: [i32; 2] = [89, 65];

pub struct Painter(pub Shared);

impl Panel {
    fn slot(&self, i: usize) -> Slot {
        self.items.get(i).copied().flatten()
    }

    fn over_deposit(&self, m: (f32, f32)) -> bool {
        inside(m, (self.at[0] + DEPOSIT[0]) as f32, (self.at[1] + DEPOSIT[1]) as f32)
    }
}

impl MenuPainter for Painter {
    fn open(&self) -> Option<(i32, i32)> {
        self.0.lock().panel = Some(Panel::default());
        Some(SIZE)
    }

    fn see(&self, pos: IVec3, view: &MenuView, _: &[Slot]) {
        if let Some(p) = &mut self.0.lock().panel {
            (p.pos, p.at) = (pos, [view.left, view.top]);
            p.items = view.items.to_vec();
        }
    }

    fn draw(&self, g: &mut dyn GuiGraphics, part: MenuPart) {
        let mut a = self.0.lock();
        let Some(p) = &mut a.panel else { return };
        let [l, t] = p.at;
        let cell = |i: usize| (l + CELLS[i][0] as i32, t + CELLS[i][1] as i32);
        match part {
            MenuPart::Below { mouse, .. } => {
                p.mouse = mouse;
                g.blit(&tex("advanced_rack_settings"), l, t, 0.0, 0.0, SIZE.0, SIZE.1, SIZE.0, SIZE.1, WHITE);
                for i in 0..RACK {
                    let (x, y) = cell(i);
                    g.fill(x, y, x + 16, y + 16, SHADE);
                    if let (None, Some(f)) = (p.slot(i), p.slot(RACK + i)) {
                        ghost(g, f, x, y, 0x6610_1418);
                    }
                }
                button(g, l + DEPOSIT[0], t + DEPOSIT[1], p.over_deposit((mouse.0 as f32, mouse.1 as f32)));
            }
            MenuPart::Above => {
                // 引擎只写两件以上的
                for i in 0..RACK {
                    if p.slot(i).is_some_and(|s| s.count == 1) {
                        let (x, y) = cell(i);
                        count(g, 1, x, y);
                    }
                }
                let m = (p.mouse.0 as f32, p.mouse.1 as f32);
                if p.over_deposit(m) {
                    let s = g.translate("gui.kaleidoscope_grilling.rack_deposit", &[]);
                    g.tooltip(&[(s, WHITE)], p.mouse.0, p.mouse.1);
                } else if let Some(f) = (0..RACK).filter(|&i| p.slot(i).is_none()).find(|&i| inside(m, cell(i).0 as f32, cell(i).1 as f32)).and_then(|i| p.slot(RACK + i)) {
                    g.item_tooltip(&f, p.mouse.0, p.mouse.1);
                }
            }
        }
    }

    fn close(&self) {
        self.0.lock().panel = None;
    }
}

/// 界面里按下鼠标：回收按钮；空着手点空格子，忘掉那格原来放什么。
pub fn clicked(app: &Shared, ask: &Payload<Ask>, ev: &mut MouseButtonEvent, s: &mut dyn ContainerScreen) {
    let a = app.lock();
    let Some(p) = &a.panel else { return };
    if ev.button != 1 {
        return;
    }
    if p.over_deposit((ev.x as f32, ev.y as f32)) {
        ask.send_to_server(Ask::Deposit(p.pos.to_array()));
        s.play_down_sound();
        ev.cancel();
        return;
    }
    if let Some(i) = s.slot_under_mouse(ev.x, ev.y).filter(|&i| i < RACK)
        && s.carried().is_none()
        && s.stack(i).is_none()
        && p.slot(RACK + i).is_some()
    {
        ask.send_to_server(Ask::Forget(p.pos.to_array(), i as u8));
        ev.cancel();
    }
}

/// 按着快捷键左键点背包里的一叠热菜：和鼠标上拿着的并到一起。
pub fn merge(app: &Shared, ask: &Payload<Ask>, ev: &mut MouseButtonEvent, s: &mut dyn ContainerScreen) {
    if ev.button != 1 || !app.lock().held {
        return;
    }
    let (Some(i), Some(from)) = (s.slot_under_mouse(ev.x, ev.y).filter(|&i| s.is_player_inventory(i)), s.carried()) else { return };
    let Some(to) = s.stack(i) else { return };
    if !crate::rec::hot_same(app.lock().now, &to, &from) {
        return;
    }
    if let Some(k) = bag_index(s.slot_count(), i) {
        ask.send_to_server(Ask::Merge(k));
        ev.cancel();
    }
}

/// 容器里第 `i` 格是背包第几格：打开箱子时背包排在最后 36 格（先 27 格包，再快捷栏）；自己的物品栏后面还有一格副手。
fn bag_index(count: usize, i: usize) -> Option<u8> {
    let first = if count == 46 { 9 } else { count.checked_sub(36)? };
    let k = i.checked_sub(first).filter(|&k| k < 36)?;
    Some(((k + 9) % 36) as u8)
}

// ---------------- 弹出来的 ----------------

const W: f32 = 194.0;
const H: f32 = 198.0;
/// 下面一排比大界面高两像素。
fn cell(i: usize) -> (f32, f32) {
    let [x, y] = CELLS[i];
    (x as f32, if y > 100 { 108.0 } else { y as f32 })
}
const POP_DEPOSIT: (f32, f32) = (89.0, 64.0);

/// 弹出来的界面看着的架子：每帧从世界里抄一份。
pub struct Seen {
    pub pos: IVec3,
    pub items: Vec<Slot>,
    /// 手上这格上次是从这个架子哪格拿的。
    pub remembered: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Over {
    Cell(usize),
    Deposit,
}

pub struct Shortcut {
    app: Shared,
    ask: Payload<Ask>,
    key: KeyMapping,
    screens: Screens,
    opened: Instant,
    size: (f32, f32),
    over: Option<Over>,
}

/// 9 刻里从 0.84 倍放大到 1 倍、从下面 10 像素升上来：先快后慢。
fn eased(secs: f32) -> f32 {
    1.0 - (1.0 - (secs * 20.0 / 9.0).clamp(0.0, 1.0)).powi(3)
}

fn corner((w, h): (f32, f32)) -> (f32, f32) {
    ((w / 2.0).floor() - W / 2.0, ((h / 2.0).floor() - 72.0).min(h - H).max(0.0))
}

/// 鼠标在没缩放的界面里的位置。
fn logical((w, h): (f32, f32), p: f32, (mx, my): (f32, f32)) -> (f32, f32) {
    let (s, cx, cy) = (0.84 + p * 0.16, w / 2.0, h / 2.0);
    (cx + (mx - cx) / s, cy + (my - cy - (1.0 - p) * 10.0) / s)
}

fn hit(size: (f32, f32), m: (f32, f32)) -> Option<Over> {
    let (l, t) = corner(size);
    if inside(m, l + POP_DEPOSIT.0, t + POP_DEPOSIT.1) {
        return Some(Over::Deposit);
    }
    (0..RACK).find(|&i| inside(m, l + cell(i).0, t + cell(i).1)).map(Over::Cell)
}

fn outline(g: &mut dyn GuiGraphics, x: i32, y: i32, c: u32) {
    g.fill(x, y, x + 18, y + 1, c);
    g.fill(x, y + 17, x + 18, y + 18, c);
    g.fill(x, y, x + 1, y + 18, c);
    g.fill(x + 17, y, x + 18, y + 18, c);
}

impl Shortcut {
    pub fn new(app: Shared, ask: Payload<Ask>, key: KeyMapping, screens: Screens) -> Self {
        Self { app, ask, key, screens, opened: Instant::now(), size: (0.0, 0.0), over: None }
    }

    fn progress(&self) -> f32 {
        eased(self.opened.elapsed().as_secs_f32())
    }

    fn point(&mut self, mx: f64, my: f64) {
        self.over = hit(self.size, logical(self.size, self.progress(), (mx as f32, my as f32)));
    }

    /// 拿指着的那格、按回收；指着空的什么也不做，返回做了没有。
    fn choose(&self, over: Option<Over>) -> bool {
        let a = self.app.lock();
        let Some(seen) = &a.seen else { return false };
        let ask = match over {
            Some(Over::Deposit) => Ask::Deposit(seen.pos.to_array()),
            Some(Over::Cell(i)) if seen.items.get(i).is_some_and(Option::is_some) => Ask::Swap(seen.pos.to_array(), i as u8),
            _ => return false,
        };
        drop(a);
        self.ask.send_to_server(ask);
        true
    }
}

impl Screen for Shortcut {
    fn id(&self) -> &str {
        "kaleidoscope_grilling:advanced_rack_shortcut"
    }

    fn init(&mut self, cx: &mut ScreenCtx) {
        self.size = (cx.width as f32, cx.height as f32);
    }

    fn draws_background(&self) -> bool {
        true
    }

    fn is_pause_screen(&self) -> bool {
        false
    }

    fn pointing(&self) -> bool {
        self.over.is_some()
    }

    fn tick(&mut self) {
        // 架子没了、走远了
        if self.app.lock().seen.is_none() {
            self.screens.close();
        }
    }

    fn render(&mut self, g: &mut dyn GuiGraphics, mx: i32, my: i32, _: f32) {
        self.point(mx as f64, my as f64);
        let (p, (w, h)) = (self.progress(), self.size);
        let a = self.app.lock();
        let Some(seen) = &a.seen else { return };
        let at = |i: usize| seen.items.get(i).copied().flatten();
        let (cx, cy, s) = (w / 2.0, h / 2.0, 0.84 + p * 0.16);
        g.push_pose();
        g.pose_translate(cx, cy + (1.0 - p) * 10.0);
        g.pose_scale(s, s);
        g.pose_translate(-cx, -cy);
        let (l, t) = corner(self.size);
        let (l, t) = (l as i32, t as i32);
        g.blit(&tex("advanced_rack_shortcut"), l, t, 0.0, 0.0, W as i32, H as i32, W as i32, H as i32, WHITE);
        for i in 0..RACK {
            let (x, y) = (l + cell(i).0 as i32, t + cell(i).1 as i32);
            g.fill(x, y, x + 16, y + 16, SHADE);
            if self.over == Some(Over::Cell(i)) {
                outline(g, x - 1, y - 1, 0xFFF0_B957);
            } else if seen.remembered == Some(i) {
                outline(g, x - 1, y - 1, 0xFF9A_7135);
            }
            match (at(i), at(RACK + i)) {
                (Some(s), _) => {
                    g.item(&Stack { count: 1, ..s }, x, y);
                    count(g, s.count, x, y);
                }
                (None, Some(f)) => {
                    ghost(g, f, x, y, 0x7710_1418);
                    count(g, 0, x, y);
                }
                _ => {}
            }
        }
        button(g, l + POP_DEPOSIT.0 as i32, t + POP_DEPOSIT.1 as i32, self.over == Some(Over::Deposit));
        g.pop_pose();
        if p <= 0.9 {
            return;
        }
        match self.over {
            Some(Over::Cell(i)) => {
                if let Some(s) = at(i).or(at(RACK + i)) {
                    g.item_tooltip(&s, mx, my);
                }
            }
            Some(Over::Deposit) => {
                let s = g.translate("gui.kaleidoscope_grilling.rack_deposit", &[]);
                g.tooltip(&[(s, WHITE)], mx, my);
            }
            None => {}
        }
    }

    fn key_pressed(&mut self, _: &KeyInput, cx: &mut ScreenCtx) -> bool {
        let Some(InventoryKey::Hotbar(i)) = cx.inventory_key else { return false };
        if self.choose(Some(Over::Cell(i))) {
            self.screens.close();
        }
        true
    }

    /// 松开快捷键：拿指着的那格。
    fn key_released(&mut self, key: &KeyInput) -> bool {
        if !self.key.matches(key) {
            return false;
        }
        self.choose(self.over);
        self.screens.close();
        true
    }

    fn mouse_clicked(&mut self, x: f64, y: f64, button: i32) -> bool {
        self.point(x, y);
        if button == 1 && self.choose(self.over) {
            self.screens.close();
        }
        true
    }

    fn removed(&mut self) {
        let mut a = self.app.lock();
        (a.seen, a.watch) = (None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 背包的格子对得上() {
        // 自己的物品栏：9 起是包，36 起是快捷栏，45 是副手
        assert_eq!((bag_index(46, 9), bag_index(46, 35), bag_index(46, 36), bag_index(46, 44)), (Some(9), Some(35), Some(0), Some(8)));
        assert_eq!((bag_index(46, 8), bag_index(46, 45)), (None, None));
        // 27 格的箱子
        assert_eq!((bag_index(63, 26), bag_index(63, 27), bag_index(63, 54), bag_index(63, 62)), (None, Some(9), Some(0), Some(8)));
    }

    #[test]
    fn 弹出来的指得准() {
        let size = (480.0, 270.0);
        let (l, t) = corner(size);
        assert_eq!((l, t), (143.0, 63.0));
        assert_eq!(hit(size, (l + 27.0, t + 30.0)), Some(Over::Cell(0)));
        assert_eq!(hit(size, (l + 145.0, t + 109.0)), Some(Over::Cell(8)));
        assert_eq!(hit(size, (l + 90.0, t + 65.0)), Some(Over::Deposit));
        assert_eq!(hit(size, (l + 2.0, t + 2.0)), None);
        // 放大完鼠标在哪就是哪
        assert_eq!(logical(size, 1.0, (100.0, 50.0)), (100.0, 50.0));
        assert!(eased(0.0) == 0.0 && eased(0.45) == 1.0);
    }
}
