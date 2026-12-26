//! 多态合成（Polymorph，`polymorph`）：一种摆法能合出好几样时，在结果格上面点按钮挑一样
//! （openspec 变更 polymorph-mod，`specs/polymorph`）。
//!
//! 照抄 Polymorph 1.2.0（1.21.1）com/illusivesoulworks/polymorph/api/client/base/AbstractRecipesWidget.java、
//! api/client/widgets/children/{SelectionWidget,OutputWidget,OpenSelectionButton}.java、client/PolymorphClientEvents.java
//! 改动：
//! - 能合出哪几样、选哪一样走 [`modapi::client::ContainerScreen::crafting_results`]，不用 Mixin 和自己的网络包。
//! - 只有物品栏和工作台；熔炉、锻造台、合成器的没做（见变更的 debt.md）。

use modapi::client::{ClientRegistrar, ContainerScreen, CraftingResults, GuiGraphics, MOUSE_LEFT, MOUSE_RIGHT};
use modapi::{ModDef, Registrar};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// 多态合成。
pub static MOD: ModDef = ModDef { id: "polymorph", deps: &[], init };

macro_rules! sprites {
    ($($n:literal),*) => {
        &[$((concat!("assets/polymorph/textures/gui/sprites/", $n, ".png"), include_bytes!(concat!("../assets/polymorph/textures/gui/sprites/", $n, ".png")).as_slice())),*]
    };
}

/// 自带的贴图。
pub static RESOURCES: &[(&str, &[u8])] =
    sprites!("selector_button", "selector_button_highlighted", "output_button", "output_button_highlighted", "current_output", "current_output_highlighted");

/// 一个控件的位置和大小。
type Rect = [i32; 4];

fn over([x, y, w, h]: Rect, mx: f64, my: f64) -> bool {
    mx >= x as f64 && my >= y as f64 && mx < (x + w) as f64 && my < (y + h) as f64
}

/// 结果格上面的按钮（`BUTTON_Y_OFFSET`）。
fn open_button(c: &CraftingResults) -> Rect {
    [c.x, c.y - 22, 16, 16]
}

/// 展开以后的第 `k` 样（`WIDGET_X_OFFSET`、`WIDGET_Y_OFFSET`、`SelectionWidget.updateButtonPositions`）。
fn output(c: &CraftingResults, k: usize) -> Rect {
    let n = c.list.len() as i32;
    let left = -25 * (n / 2) + if n % 2 == 0 { 13 } else { 0 };
    [c.x - 4 + left + 25 * k as i32, c.y - 22 - 26, 25, 25]
}

fn render(g: &mut dyn GuiGraphics, c: &CraftingResults, active: bool, mx: i32, my: i32) {
    let on = |r| over(r, mx as f64, my as f64);
    let mut hovered = None;
    for (k, s) in c.list.iter().enumerate().filter(|_| active) {
        let r = output(c, k);
        let sprite = match (c.selected == Some(k), on(r)) {
            (false, false) => "polymorph:output_button",
            (false, true) => "polymorph:output_button_highlighted",
            (true, false) => "polymorph:current_output",
            (true, true) => "polymorph:current_output_highlighted",
        };
        g.blit_sprite(sprite, r[0], r[1], r[2], r[3], u32::MAX);
        g.item(s, r[0] + 4, r[1] + 4);
        if on(r) {
            hovered = Some(s);
        }
    }
    let b = open_button(c);
    g.blit_sprite(if on(b) { "polymorph:selector_button_highlighted" } else { "polymorph:selector_button" }, b[0], b[1], b[2], b[3], u32::MAX);
    // 原件的提示框 z 最高，盖在按钮上面
    if let Some(s) = hovered {
        g.item_tooltip(s, mx, my);
    }
}

/// `AbstractRecipesWidget.mouseClicked`，返回真 = 用掉了。
fn mouse_clicked(sc: &mut dyn ContainerScreen, c: &CraftingResults, active: &AtomicBool, x: f64, y: f64, button: i32) -> bool {
    let was = active.load(Relaxed);
    if button == MOUSE_LEFT && over(open_button(c), x, y) {
        sc.play_down_sound();
        active.store(!was, Relaxed);
        return true;
    }
    if !was {
        return false;
    }
    if matches!(button, MOUSE_LEFT | MOUSE_RIGHT)
        && let Some(k) = (0..c.list.len()).find(|&k| over(output(c, k), x, y))
    {
        sc.play_down_sound();
        sc.select_crafting_result(k);
    }
    active.store(false, Relaxed);
    true
}

fn init(r: &mut Registrar) {
    // 选项展开着没有（`SelectionWidget.active`）
    let active = Arc::new(AtomicBool::new(false));
    let a = active.clone();
    r.on_container_render(move |g, ev| match ev.crafting.as_ref().filter(|c| c.list.len() > 1) {
        Some(c) => render(g, c, a.load(Relaxed), ev.mouse_x, ev.mouse_y),
        None => a.store(false, Relaxed),
    });
    r.on_mouse_pressed(move |ev, sc| {
        if let Some(c) = sc.crafting_results().filter(|c| c.list.len() > 1)
            && mouse_clicked(sc, &c, &active, ev.x, ev.y, ev.button)
        {
            ev.cancel();
        }
    });
}
