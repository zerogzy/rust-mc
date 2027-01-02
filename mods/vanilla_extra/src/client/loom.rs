//! 织布机的界面。
//!
//! 照抄原版 26.3 net/minecraft/client/gui/screens/inventory/LoomScreen.java、
//! client/gui/render/pip/GuiBannerResultRenderer.java
//! 改动：写成本项目的 `MenuPainter`；预览不画模型：旗面正对着看，就是每层贴图 (1, 1) 起 20×40 的一块按颜色叠上去，
//! `ITEMS_FLAT` 下正面的亮度是 1。

use super::banner::DIFFUSE;
use crate::banner::{COLORS, PATTERNS_IN_JAR, Pattern, base_color, layers};
use crate::loom::{dye_color, is_full, selectable};
use modapi::client::GuiGraphics;
use modapi::client::event::{ClientEvents, MouseDraggedPre, MouseReleasedPre};
use modapi::client::menu::{BlockMenuView, MenuClick, MenuPainter, MenuPart, MenuScreen, MenuScreenRegistrar};
use modapi::{MenuKey, Prio, Registrar, Slot};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

const BACKGROUND: &str = "minecraft:textures/gui/container/loom.png";
/// 三个原料格空着时的底图和位置。
const EMPTY: [(&str, i32, i32); 3] = [("minecraft:container/slot/banner", 13, 26), ("minecraft:container/slot/dye", 33, 26), ("minecraft:container/slot/banner_pattern", 23, 45)];
const SCROLLER: &str = "minecraft:container/loom/scroller";
const SCROLLER_DISABLED: &str = "minecraft:container/loom/scroller_disabled";
const PATTERN: &str = "minecraft:container/loom/pattern";
const PATTERN_SELECTED: &str = "minecraft:container/loom/pattern_selected";
const PATTERN_HIGHLIGHTED: &str = "minecraft:container/loom/pattern_highlighted";
const ERROR: &str = "minecraft:container/loom/error";
const SELECT: &str = "ui.loom.select_pattern";
const WHITE: u32 = 0xFFFF_FFFF;
const TEXT: u32 = 0xFF40_4040;
const GRAY: usize = 7;
/// 一屏几列几行，一个按钮多大。
const COLUMNS: usize = 4;
const ROWS: usize = 4;
const BUTTON: i32 = 14;
const PATTERNS_X: i32 = 60;
const PATTERNS_Y: i32 = 13;
const SCROLLER_X: i32 = 119;
const SCROLLER_FULL_HEIGHT: i32 = 56;

#[derive(Default)]
struct Seen {
    open: bool,
    left: i32,
    top: i32,
    inputs: [Slot; 3],
    result: Slot,
    selected: Option<usize>,
    list: &'static [&'static str],
    /// 旗上的图案满了。
    full: bool,
    offs: f32,
    scrolling: bool,
    start_row: usize,
    /// 鼠标指着哪个按钮，鼠标在哪：提示框画在格子上面。
    hovered: Option<(usize, (i32, i32))>,
}

impl Seen {
    /// `displayPatterns`
    fn shows(&self) -> bool {
        !self.list.is_empty() && !self.full
    }

    fn rows(&self) -> usize {
        self.list.len().div_ceil(COLUMNS)
    }

    /// 能往下滚几行；滚不动是 None。
    fn offscreen(&self) -> Option<f32> {
        (self.shows() && self.rows() > ROWS).then(|| (self.rows() - ROWS) as f32)
    }

    fn scroll_to(&mut self, offs: f32) {
        let Some(rows) = self.offscreen() else { return };
        self.offs = offs.clamp(0.0, 1.0);
        self.start_row = (self.offs * rows + 0.5) as usize;
    }

    /// 屏幕上的点在第几个按钮上；清单里没有那么多的不算。
    fn button_at(&self, (x, y): (i32, i32)) -> Option<usize> {
        let (x, y) = (x - self.left - PATTERNS_X, y - self.top - PATTERNS_Y);
        let on = self.shows() && (0..COLUMNS as i32 * BUTTON).contains(&x) && (0..ROWS as i32 * BUTTON).contains(&y);
        let i = on.then(|| (self.start_row + (y / BUTTON) as usize) * COLUMNS + (x / BUTTON) as usize)?;
        (i < self.list.len()).then_some(i)
    }

    /// `extractBackground`
    fn below(&mut self, g: &mut dyn GuiGraphics, mouse: (i32, i32)) {
        let (x, y) = (self.left, self.top);
        g.blit(BACKGROUND, x, y, 0.0, 0.0, 176, 166, 256, 256, WHITE);
        for (slot, (sprite, dx, dy)) in self.inputs.iter().zip(EMPTY) {
            if slot.is_none() {
                g.blit_sprite(sprite, x + dx, y + dy, 16, 16, WHITE);
            }
        }
        let sprite = if self.offscreen().is_some() { SCROLLER } else { SCROLLER_DISABLED };
        g.blit_sprite(sprite, x + SCROLLER_X, y + 13 + (41.0 * self.offs) as i32, 12, 15, WHITE);
        if self.full {
            g.blit_sprite(ERROR, x + 143 - 5, y + 57 - 5, 26, 26, WHITE);
        } else if let Some(s) = &self.result {
            self.preview(g, s);
        }
        self.hovered = self.button_at(mouse).filter(|i| self.selected != Some(*i)).map(|i| (i, mouse));
        if !self.shows() {
            return;
        }
        for (i, name) in self.list.iter().enumerate().skip(self.start_row * COLUMNS).take(ROWS * COLUMNS) {
            let (column, row) = (i % COLUMNS, i / COLUMNS - self.start_row);
            let (x, y) = (x + PATTERNS_X + column as i32 * BUTTON, y + PATTERNS_Y + row as i32 * BUTTON);
            let sprite = match i {
                _ if self.selected == Some(i) => PATTERN_SELECTED,
                _ if self.hovered.is_some_and(|h| h.0 == i) => PATTERN_HIGHLIGHTED,
                _ => PATTERN,
            };
            g.blit_sprite(sprite, x, y, BUTTON, BUTTON, WHITE);
            // extractBannerOnButton：贴图 (0, 1) 起 21×40 的一块缩成 5×10
            g.fill(x + 4, y + 2, x + 9, y + 12, 0xFF00_0000 | DIFFUSE[GRAY]);
            g.push_pose();
            g.pose_translate((x + 4) as f32, (y + 2) as f32);
            g.pose_scale(5.0 / 21.0, 10.0 / 40.0);
            g.blit(&texture(name), 0, 0, 0.0, 1.0, 21, 40, 64, 64, WHITE);
            g.pop_pose();
        }
    }

    /// 右边的预览（`GuiBannerResultRenderer`）：旗面、底色、各层图案。
    fn preview(&self, g: &mut dyn GuiGraphics, s: &modapi::Stack) {
        let Some(base) = base_color(s) else { return };
        let mut face = |texture: &str, color: u32| g.blit(texture, self.left + 141, self.top + 8, 1.0, 1.0, 20, 40, 64, 64, color);
        let dyed = |c: u8| 0xFF00_0000 | DIFFUSE[c as usize];
        face("minecraft:textures/entity/banner/banner_base.png", WHITE);
        face(&texture("base"), dyed(base));
        for l in layers(s) {
            let (Pattern::Id(id) | Pattern::Direct { asset_id: id, .. }) = &l.pattern;
            // 贴图没登记过的跳过，和世界里画的一样
            if let Some(name) = id.strip_prefix("minecraft:").filter(|n| PATTERNS_IN_JAR.contains(n)) {
                face(&texture(name), dyed(l.color));
            }
        }
    }

    /// 标题比平常高 2（`titleLabelY -= 2`）。
    fn above(&self, g: &mut dyn GuiGraphics) {
        let title = g.translate("container.loom", &[]);
        g.text(&title, self.left + 8, self.top + 4, TEXT, false);
        let own = g.translate("container.inventory", &[]);
        g.text(&own, self.left + 8, self.top + 72, TEXT, false);
        if let Some((i, (x, y))) = self.hovered {
            let color = self.inputs[1].as_ref().and_then(dye_color).unwrap_or(0);
            let name = g.translate(&format!("block.minecraft.banner.{}.{}", self.list[i], COLORS[color as usize]), &[]);
            g.tooltip(&[(name, WHITE)], x, y);
        }
    }
}

fn texture(pattern: &str) -> String {
    format!("minecraft:textures/entity/banner/{pattern}.png")
}

#[derive(Default)]
struct Painter(Mutex<Seen>);

impl Painter {
    fn lock(&self) -> MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl MenuPainter for Painter {
    fn open(&self) -> Option<(i32, i32)> {
        *self.lock() = Seen { open: true, ..Seen::default() };
        Some((176, 166))
    }

    /// `containerChanged`：原料没变就不重算。
    fn see_block(&self, view: &BlockMenuView, _: &[Slot]) {
        let mut s = self.lock();
        (s.left, s.top, s.result) = (view.left, view.top, view.result.clone());
        let inputs = &view.inputs[..3];
        if s.inputs.as_slice() != inputs {
            (s.inputs, s.list, s.full) = ([inputs[0].clone(), inputs[1].clone(), inputs[2].clone()], selectable(inputs), is_full(&inputs[0]));
        }
        s.selected = view.extra.first().and_then(|b| usize::try_from(*b as i8).ok());
        if s.start_row >= s.rows() {
            (s.start_row, s.offs) = (0, 0.0);
        }
    }

    fn draw(&self, g: &mut dyn GuiGraphics, part: MenuPart) {
        let mut s = self.lock();
        match part {
            MenuPart::Below { mouse, .. } => s.below(g, mouse),
            MenuPart::Above => s.above(g),
        }
    }

    fn mouse_clicked(&self, mouse: (i32, i32), _: u8) -> MenuClick {
        let mut s = self.lock();
        if let Some(i) = s.button_at(mouse) {
            return MenuClick::ButtonWith(i as i32, SELECT);
        }
        // 原版就是从 9 开始算的，比画出来的高 4
        let (x, y) = (mouse.0 - s.left - SCROLLER_X, mouse.1 - s.top - 9);
        if s.shows() && (0..12).contains(&x) && (0..SCROLLER_FULL_HEIGHT).contains(&y) {
            s.scrolling = true;
        }
        MenuClick::Pass
    }

    /// 滚不滚得动都算用掉（`mouseScrolled` 总是返回 true）。
    fn mouse_scrolled(&self, _: (i32, i32), dy: f64) -> bool {
        let mut s = self.lock();
        if let Some(rows) = s.offscreen() {
            let to = s.offs - dy as f32 / rows;
            s.scroll_to(to);
        }
        s.open
    }

    fn close(&self) {
        *self.lock() = Seen::default();
    }
}

pub fn register(r: &mut Registrar, menu: MenuKey) {
    let painter = Arc::new(Painter::default());
    r.menu_screen(menu, MenuScreen::painted(painter.clone()));
    let p = painter.clone();
    r.on_client::<MouseDraggedPre>(Prio::Normal, move |ev| {
        let mut s = p.lock();
        if s.scrolling && s.offscreen().is_some() {
            let y = ev.y as f32 - (s.top + 13) as f32 - 7.5;
            s.scroll_to(y / (SCROLLER_FULL_HEIGHT as f32 - 15.0));
            ev.cancel();
        }
    });
    let p = painter;
    r.on_client::<MouseReleasedPre>(Prio::Normal, move |_| p.lock().scrolling = false);
}
