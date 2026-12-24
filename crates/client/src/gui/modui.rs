//! 画模组界面的底纹和控件（openspec 变更 mod-client-events，design.md D5），样子照 26.3 `AbstractButton`、`CycleButton`、`StringWidget`。

use super::Gui;
use super::canvas::Canvas;
use super::menu::scrolling_text;
use crate::options::format;
use modapi::client::screen::{Widget, WidgetKind, WidgetText};

/// 菜单底纹（照 `Screen.extractMenuBackground`）；标题画面上的和世界里的是两张。
pub fn background(g: &mut Gui, cv: &mut Canvas, in_world: bool) {
    if let Some(r) = g.tex(if in_world { "gui/inworld_menu_background" } else { "gui/menu_background" }) {
        let (w, h) = g.size;
        cv.tile(r, 0.0, 0.0, w, h, 32.0, 32.0, 0.0);
    }
}

/// 语言键的译文；语言文件里没有时用英文写法。
fn tr(g: &Gui, t: &WidgetText) -> String {
    match t {
        WidgetText::Literal(s) => s.clone(),
        WidgetText::Key(k) => {
            let s = g.tr(k);
            if s != *k {
                return s;
            }
            match *k {
                "options.on" => "ON".into(),
                "options.off" => "OFF".into(),
                "gui.done" => "Done".into(),
                _ => s,
            }
        }
    }
}

/// 控件上显示的字；循环按钮是“名字: 值”（照 `CommonComponents.optionNameValue`）。
pub fn label(g: &Gui, w: &Widget) -> String {
    let name = tr(g, &w.message);
    match &w.kind {
        WidgetKind::Cycle { values, index, .. } => {
            let value = values.get(*index).map(|v| tr(g, v)).unwrap_or_default();
            let f = g.tr("options.generic_value");
            format(if f == "options.generic_value" { "%s: %s" } else { &f }, &[&name, &value])
        }
        _ => name,
    }
}

/// 按先后画控件；`focus` 是键盘选中的。
pub fn draw_all(g: &mut Gui, cv: &mut Canvas, widgets: &[Widget], focus: Option<usize>) {
    for (i, wd) in widgets.iter().enumerate() {
        let s = label(g, wd);
        let [x, y, w, h] = [wd.x, wd.y, wd.w, wd.h].map(|v| v as f32);
        if matches!(wd.kind, WidgetKind::Label) {
            g.text(cv, &s, x, y, 0xFFFF_FFFF, true);
            continue;
        }
        let lit = focus == Some(i) || wd.contains(g.mouse.0 as f64, g.mouse.1 as f64);
        let sprite = match (wd.active, lit) {
            (false, _) => "widget/button_disabled",
            (_, true) => "widget/button_highlighted",
            _ => "widget/button",
        };
        if let Some(r) = g.sprite(sprite) {
            cv.nine_slice(r, x, y, w, h, [3.0; 4], 0xFFFF_FFFF, false);
        }
        let color = if wd.active { 0xFFFF_FFFF } else { 0xFFA0_A0A0 };
        let t = crate::START.elapsed().as_secs_f64();
        scrolling_text(g, cv, &s, x + 2.0, x + w - 2.0, y + ((h - 9.0) / 2.0).floor() + 1.0, color, t);
    }
}
