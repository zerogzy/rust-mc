//! 交易界面。
//!
//! 照抄原版 26.3 net/minecraft/client/gui/screens/inventory/MerchantScreen.java
//! 改动：选哪一笔发按钮编号；手形的鼠标指针没有。

use crate::villager::menu::{self, Extra};
use modapi::client::GuiGraphics;
use modapi::client::menu::{EntityMenuView, MenuClick, MenuPainter, MenuPart, MenuScreen, MenuScreenRegistrar};
use modapi::trading::MerchantOffer;
use modapi::{Registrar, Slot, Stack};
use std::sync::{Arc, Mutex};

const WIDTH: i32 = 276;
const HEIGHT: i32 = 166;
/// 一页几笔（`NUMBER_OF_OFFER_BUTTONS`）。
const BUTTONS: usize = 7;
const WHITE: u32 = 0xFFFF_FFFF;
const LABEL: u32 = 0xFF40_4040;

#[derive(Default)]
struct State {
    left: i32,
    top: i32,
    mouse: (i32, i32),
    title: String,
    /// 上次读的原文，变了才重新读。
    raw: Vec<u8>,
    menu: Extra,
    shop_item: usize,
    scroll_off: usize,
    is_dragging: bool,
    /// 上次点的是第几个按钮：鼠标走了也亮着（`isHoveredOrFocused`），不跟着交易滚。
    focused: Option<usize>,
}

/// 滑块离顶多远（`extractScroller`）；不用滚的是 None。
pub fn scroller(offers: usize, scroll_off: usize) -> Option<i32> {
    let steps = offers as i32 + 1 - BUTTONS as i32;
    if steps <= 1 {
        return None;
    }
    let left_over = 139 - (27 + (steps - 1) * 139 / steps);
    let step_height = 1 + left_over / steps + 139 / steps;
    let off = scroll_off as i32;
    Some(if off == steps - 1 { 113 } else { (off * step_height).min(113) })
}

/// 拖到 `y`（相对滑道的顶）时从第几笔开始（`mouseDragged`）。
pub fn dragged(offers: usize, y: f32) -> usize {
    let max = offers.saturating_sub(BUTTONS);
    let scrolling = (y - 13.5) / (139.0 - 27.0);
    ((scrolling * max as f32 + 0.5) as i32).clamp(0, max as i32) as usize
}

impl State {
    fn can_scroll(&self) -> bool {
        self.menu.offers.0.len() > BUTTONS
    }
    fn hovering(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
        // AbstractContainerScreen.isHovering：四边各宽 1
        let (mx, my) = (self.mouse.0 - self.left, self.mouse.1 - self.top);
        mx >= x - 1 && mx < x + w + 1 && my >= y - 1 && my < y + h + 1
    }
    /// 鼠标在第几个按钮上。
    fn button_at(&self, (mx, my): (i32, i32)) -> Option<usize> {
        let (x, y) = (mx - self.left - 5, my - self.top - 18);
        let i = y.div_euclid(20) as usize;
        ((0..88).contains(&x) && y >= 0 && i < BUTTONS && i < self.menu.offers.0.len()).then_some(i)
    }

    fn below(&self, g: &mut dyn GuiGraphics) {
        let (l, t) = (self.left, self.top);
        g.blit("minecraft:textures/gui/container/villager.png", l, t, 0.0, 0.0, WIDTH, HEIGHT, 512, 256, WHITE);
        let offers = &self.menu.offers.0;
        let Some(selected) = offers.get(self.shop_item) else { return };
        if selected.is_out_of_stock() {
            g.blit_sprite("minecraft:container/villager/out_of_stock", l + 182, t + 35, 28, 21, WHITE);
        }
        let over = self.button_at(self.mouse);
        for i in 0..BUTTONS.min(offers.len()) {
            let sprite = if [over, self.focused].contains(&Some(i)) { "minecraft:widget/button_highlighted" } else { "minecraft:widget/button" };
            g.blit_sprite(sprite, l + 5, t + 18 + 20 * i as i32, 88, 20, WHITE);
        }
        match scroller(offers.len(), self.scroll_off) {
            Some(y) => g.blit_sprite("minecraft:container/villager/scroller", l + 94, t + 18 + y, 6, 27, WHITE),
            None => g.blit_sprite("minecraft:container/villager/scroller_disabled", l + 94, t + 18, 6, 27, WHITE),
        }
        for (i, o) in offers.iter().skip(self.scroll_off).take(BUTTONS).enumerate() {
            offer(g, o, l, t + 19 + 20 * i as i32);
        }
        if let Some((w, more)) = self.menu.progress() {
            let (x, y) = (l + 136, t + 16);
            g.blit_sprite("minecraft:container/villager/experience_bar_background", x, y, 102, 5, WHITE);
            let mut part = |sprite: &str, from: i32, width: i32| {
                if width > 0 {
                    g.enable_scissor(x + from, y, x + from + width, y + 5);
                    g.blit_sprite(sprite, x, y, 102, 5, WHITE);
                    g.disable_scissor();
                }
            };
            part("minecraft:container/villager/experience_bar_current", 0, w);
            part("minecraft:container/villager/experience_bar_result", w, more);
        }
    }

    fn above(&self, g: &mut dyn GuiGraphics) {
        let (l, t) = (self.left, self.top);
        let title = if (1..=5).contains(&self.menu.level) {
            let level = g.translate(&format!("merchant.level.{}", self.menu.level), &[]);
            g.translate("merchant.title", &[&self.title, &level])
        } else {
            self.title.clone()
        };
        let x = 49 + WIDTH / 2 - g.text_width(&title) / 2;
        g.text(&title, l + x, t + 6, LABEL, false);
        let own = g.translate("container.inventory", &[]);
        g.text(&own, l + 107, t + HEIGHT - 94, LABEL, false);
        let trades = g.translate("merchant.trades", &[]);
        let x = 5 - g.text_width(&trades) / 2 + 48;
        g.text(&trades, l + x, t + 6, LABEL, false);
        let (mx, my) = self.mouse;
        if self.menu.offers.0.get(self.shop_item).is_some_and(MerchantOffer::is_out_of_stock) && self.hovering(186, 35, 22, 21) {
            let line = g.translate("merchant.deprecated", &[]);
            g.tooltip(&[(line, WHITE)], mx, my);
        }
        // TradeOfferButton.extractToolTip
        let Some(o) = self.button_at(self.mouse).and_then(|i| self.menu.offers.0.get(i + self.scroll_off)) else { return };
        let cost;
        let stack = match mx - l - 5 {
            x if x < 20 => {
                cost = o.cost_a();
                Some(&cost)
            }
            x if x > 30 && x < 50 => o.cost_b.as_ref().map(|c| &c.stack),
            x if x > 65 => Some(&o.result),
            _ => None,
        };
        if let Some(s) = stack {
            g.item_tooltip(s, mx, my);
        }
    }
}

/// 一笔：要付的、箭头、换来的。`y` 是这一行的顶加 1。
fn offer(g: &mut dyn GuiGraphics, o: &MerchantOffer, l: i32, y: i32) {
    let (cost, base) = (o.cost_a(), &o.base_cost_a.stack);
    if cost.count == base.count {
        g.item(&cost, l + 10, y);
    } else {
        // 打了折（或者涨了价）：原价划掉，现价写在右边，1 个的也写
        g.item(&Stack { count: 1, ..cost }, l + 10, y);
        for (n, x) in [(base.count, l + 10), (cost.count, l + 24)] {
            let n = n.to_string();
            let w = g.text_width(&n);
            g.text(&n, x + 17 - w, y + 9, WHITE, true);
        }
        g.blit_sprite("minecraft:container/villager/discount_strikethrough", l + 17, y + 12, 9, 2, WHITE);
    }
    if let Some(b) = &o.cost_b {
        g.item(&b.stack, l + 40, y);
    }
    let arrow = if o.is_out_of_stock() { "minecraft:container/villager/trade_arrow_out_of_stock" } else { "minecraft:container/villager/trade_arrow" };
    g.blit_sprite(arrow, l + 60, y + 3, 10, 9, WHITE);
    g.item(&o.result, l + 73, y);
}

struct Painter(Mutex<State>);

impl Painter {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl MenuPainter for Painter {
    fn open(&self) -> Option<(i32, i32)> {
        *self.state() = State::default();
        Some((WIDTH, HEIGHT))
    }
    fn see_entity(&self, view: &EntityMenuView, _inventory: &[Slot]) {
        let mut s = self.state();
        (s.left, s.top) = (view.left, view.top);
        if s.title != view.title {
            s.title = view.title.to_owned();
        }
        if s.raw != view.extra {
            s.raw = view.extra.to_vec();
            s.menu = Extra::read(view.extra).unwrap_or_default();
            s.scroll_off = s.scroll_off.min(s.menu.offers.0.len().saturating_sub(BUTTONS));
        }
    }
    fn draw(&self, g: &mut dyn GuiGraphics, part: MenuPart) {
        let mut s = self.state();
        match part {
            MenuPart::Below { mouse, .. } => {
                s.mouse = mouse;
                s.below(g);
            }
            MenuPart::Above => s.above(g),
        }
    }
    fn mouse_clicked(&self, mouse: (i32, i32), button: u8) -> MenuClick {
        let mut s = self.state();
        let (x, y) = (mouse.0 - s.left, mouse.1 - s.top);
        if s.can_scroll() && x > 94 && x < 100 && y > 18 && y <= 158 {
            s.is_dragging = true;
        }
        match s.button_at(mouse).filter(|_| button == 0) {
            Some(i) => {
                s.focused = Some(i);
                s.shop_item = i + s.scroll_off;
                MenuClick::Button(s.shop_item as i32)
            }
            None if s.is_dragging => MenuClick::Handled,
            None => MenuClick::Pass,
        }
    }
    fn mouse_dragged(&self, mouse: (i32, i32)) -> bool {
        let mut s = self.state();
        if s.is_dragging {
            s.scroll_off = dragged(s.menu.offers.0.len(), (mouse.1 - s.top - 18) as f32);
        }
        s.is_dragging
    }
    fn mouse_released(&self) {
        self.state().is_dragging = false;
    }
    fn mouse_scrolled(&self, _mouse: (i32, i32), dy: f64) -> bool {
        let mut s = self.state();
        if s.can_scroll() {
            let max = (s.menu.offers.0.len() - BUTTONS) as i32;
            s.scroll_off = ((s.scroll_off as f32 - dy as f32) as i32).clamp(0, max) as usize;
        }
        true
    }
    fn close(&self) {}
}

pub fn register(r: &mut Registrar) {
    r.menu_screen(menu::key(), MenuScreen::painted(Arc::new(Painter(Mutex::default()))));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scroller_reaches_the_bottom_on_the_last_step() {
        assert_eq!(scroller(7, 0), None);
        assert_eq!((scroller(10, 0), scroller(10, 1), scroller(10, 3)), (Some(0), Some(37), Some(113)));
    }

    #[test]
    fn dragging_covers_every_step() {
        assert_eq!((dragged(10, 0.0), dragged(10, 69.5), dragged(10, 139.0)), (0, 2, 3));
        assert_eq!(dragged(5, 139.0), 0);
    }

    /// 26.3 `AbstractButton`：`isHoveredOrFocused` 时用亮的那张。点过的一直亮着，列表滚了也还是那个位置的按钮。
    #[test]
    fn hovered_and_last_clicked_buttons_are_highlighted() {
        use modapi::trading::{ItemCost, MerchantOffers};
        use modtest::client::Recorded;
        modtest::install_test_mods_with(&[&crate::MOD]);
        let one = |n: &str| Stack::named(n, 1).unwrap();
        let offers = MerchantOffers(vec![MerchantOffer::new(ItemCost::new(one("wheat")), None, one("emerald"), 16, 2, 0.05); 9]);
        let extra = Extra { offers, level: 1, xp: 0, future_xp: 0 }.write();
        let p = Painter(Mutex::default());
        p.open();
        p.see_entity(&EntityMenuView { entity: 1, extra: &extra, inputs: &[None, None], result: None, title: "", left: 0, top: 0 }, &[]);
        let bright = |mouse: (i32, i32)| {
            let mut g = Recorded::new(427, 240);
            p.draw(&mut g, MenuPart::Below { mouse, partial: 0.0 });
            assert_eq!(g.using("minecraft:widget/button").len() + g.using("minecraft:widget/button_highlighted").len(), BUTTONS);
            g.using("minecraft:widget/button_highlighted").iter().map(|d| (d.y - 18) / 20).collect::<Vec<_>>()
        };
        assert_eq!(bright((200, 100)), [0; 0]);
        assert_eq!(bright((10, 18 + 45)), [2]);
        assert_eq!(p.mouse_clicked((10, 18 + 25), 0), MenuClick::Button(1));
        assert_eq!(bright((200, 100)), [1], "点过的鼠标走了也亮着");
        assert_eq!(bright((10, 18 + 45)), [1, 2]);
        p.mouse_scrolled((10, 30), -1.0);
        assert_eq!(bright((200, 100)), [1], "滚了还是那个按钮");
    }
}
