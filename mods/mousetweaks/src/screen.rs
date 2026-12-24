//! 设置界面（openspec 变更 mod-client-events，design.md D10）。
//!
//! 照抄 Mouse Tweaks 2.31 `yalter/mousetweaks/ConfigScreen` 的字节码：控件的先后、位置、文字，打开时重读文件，改了马上生效，
//! 关掉时存文件。`MouseTweaksNeo` 用 `IConfigScreenFactory` 登记它。

use crate::config::{ScrollItemScaling, WheelScrollDirection, WheelSearchOrder};
use crate::{Shared, State, lock};
use modapi::client::screen::{Screen, ScreenCtx, Widget, WidgetText};

pub struct ConfigScreen(pub(crate) Shared);

impl ConfigScreen {
    /// 开关按钮，改了马上写进手势用的配置。
    #[allow(clippy::too_many_arguments)]
    fn on_off(&self, name: &str, on: bool, x: i32, y: i32, w: i32, set: impl Fn(&mut State, bool) + Send + 'static) -> Widget {
        let s = self.0.clone();
        Widget::on_off(name, on, x, y, w, 20, move |v| set(&mut lock(&s), v))
    }

    /// 选一个值的按钮，`values` 按 `ordinal` 排。
    fn choice(&self, name: &str, values: &[&str], at: usize, x: i32, y: i32, set: impl Fn(&mut State, i32) + Send + 'static) -> Widget {
        let s = self.0.clone();
        Widget::cycle(name, values.iter().map(|v| (*v).into()).collect(), at, x, y, 310, 20, move |i| set(&mut lock(&s), i as i32))
    }
}

impl Screen for ConfigScreen {
    fn id(&self) -> &str {
        "mousetweaks:config"
    }

    fn init(&mut self, cx: &mut ScreenCtx) {
        let c = {
            let mut s = lock(&self.0);
            s.reload();
            s.cfg.clone()
        };
        let title = "Mouse Tweaks Options";
        let tw = (cx.font_width)(title);
        cx.add(Widget::label(title, cx.width / 2 - tw / 2, 15));
        let (left, right, top) = (cx.width / 2 - 155, cx.width / 2 + 5, cx.height / 6);
        cx.add(self.on_off("RMB Tweak", c.rmb_tweak, left, top, 150, |s, v| s.cfg.rmb_tweak = v));
        cx.add(self.on_off("Wheel Tweak", c.wheel_tweak, left, top + 24, 150, |s, v| s.cfg.wheel_tweak = v));
        cx.add(self.on_off("LMB Tweak With Item", c.lmb_tweak_with_item, right, top, 150, |s, v| s.cfg.lmb_tweak_with_item = v));
        cx.add(self.on_off("LMB Tweak Without Item", c.lmb_tweak_without_item, right, top + 24, 150, |s, v| s.cfg.lmb_tweak_without_item = v));
        cx.add(self.choice("Wheel Tweak Search Order", &["First to Last", "Last to First"], c.wheel_search_order as usize, left, top + 48, |s, i| s.cfg.wheel_search_order = WheelSearchOrder::from_id(i)));
        let directions = ["Down to Push, Up to Pull", "Up to Push, Down to Pull", "Inventory Position Aware", "Inventory Position Aware, Inverted"];
        cx.add(self.choice("Scroll Direction", &directions, c.wheel_scroll_direction as usize, left, top + 72, |s, i| s.cfg.wheel_scroll_direction = WheelScrollDirection::from_id(i)));
        let scalings = ["Multiple Wheel Clicks Move Multiple Items", "Always Move One Item (macOS Compatibility)"];
        cx.add(self.choice("Scroll Scaling", &scalings, c.scroll_item_scaling as usize, left, top + 96, |s, i| s.cfg.scroll_item_scaling = ScrollItemScaling::from_id(i)));
        cx.add(self.on_off("Debug Mode", c.debug, left, top + 120, 310, |s, v| s.cfg.debug = v));
        let screens = cx.screens.clone();
        cx.add(Widget::button(WidgetText::Key("gui.done"), cx.width / 2 - 100, cx.height - 27, 200, 20, move || screens.close()));
    }

    fn removed(&mut self) {
        lock(&self.0).save();
    }
}
