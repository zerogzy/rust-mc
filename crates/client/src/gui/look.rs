//! 设置里管抬头显示和世界里的字怎么画的几项（原版 `Options.getBackgroundOpacity`、`getBackgroundColor` 和聊天的几项）。

use super::Gui;
use super::canvas::Canvas;
use crate::options::{MainHand, Options};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudLook {
    /// 字后面的底色多不透明。
    pub background: f32,
    /// 底色只有聊天照上面那个画，别处用各自的默认值。
    pub chat_only: bool,
    pub chat_opacity: f32,
    pub line_spacing: f32,
    /// 弹出的提示、物品名多留几倍时间。
    pub display_time: f32,
    /// 主手是左手：副手格在快捷栏右边。
    pub left_handed: bool,
    /// 画面扭曲多强；不到 1 时反胃另外盖一层图。
    pub screen_effect: f32,
}

impl Default for HudLook {
    fn default() -> Self {
        Self::from(&Options::default())
    }
}

impl From<&Options> for HudLook {
    fn from(o: &Options) -> Self {
        Self {
            background: o.text_background,
            chat_only: o.background_for_chat_only,
            chat_opacity: o.chat_opacity,
            line_spacing: o.chat_line_spacing,
            display_time: o.notification_time,
            left_handed: o.main_hand == MainHand::Left,
            screen_effect: o.screen_effect,
        }
    }
}

/// 不透明度是 `a` 的黑色（`ARGB.black`）。
pub fn black(a: f32) -> u32 {
    ((a.clamp(0.0, 1.0) * 255.0) as u32) << 24
}

impl HudLook {
    /// `Options.getBackgroundColor(float)`：`default` = 只有聊天有底色时这一处的不透明度。
    pub fn back(&self, default: f32) -> u32 {
        black(if self.chat_only { default } else { self.background })
    }

    /// 聊天一行多高、字从行底往上多少（`ChatComponent.extractRenderState` 的 `entryHeight`、`entryBottomToMessageY`）。
    pub fn chat_line(&self) -> (f32, f32) {
        let k = self.line_spacing as f64;
        ((9.0 * (k + 1.0)).floor() as f32, (8.0 * (k + 1.0) - 4.0 * k + 0.5).floor() as f32)
    }

    /// 聊天的字的不透明度。
    pub fn chat_text(&self) -> f32 {
        self.chat_opacity * 0.9 + 0.1
    }
}

impl Gui {
    /// 字后面的底（`GuiGraphicsExtractor.textWithBackdrop`）：宽 `w` 的字画在 (x, y)，`a` 是字的不透明度 0–255。默认没有底。
    pub(super) fn backdrop(&self, cv: &mut Canvas, x: f32, y: f32, w: f32, a: u32) {
        let back = (self.look.back(0.0) >> 24) * a / 255;
        if back != 0 {
            cv.fill(x - 2.0, y - 2.0, x + w + 2.0, y + 11.0, back << 24);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 数值是照 Options.java、ChatComponent.java 的式子算的
    #[test]
    fn colors_and_line_heights_like_vanilla() {
        let mut l = HudLook::default();
        assert_eq!([l.back(0.0), l.back(0.25), l.back(0.3), l.back(0.4)], [0, 0x3F00_0000, 0x4C00_0000, 0x6600_0000]);
        assert_eq!((l.chat_line(), l.chat_text()), ((9.0, 8.0), 1.0));
        (l.chat_only, l.background) = (false, 1.0);
        assert_eq!([l.back(0.0), l.back(0.4)], [0xFF00_0000; 2], "到处都有底色时各处一样");
        (l.line_spacing, l.chat_opacity) = (1.0, 0.0);
        assert_eq!(l.chat_line(), (18.0, 12.0));
        assert_eq!(l.chat_text(), 0.1);
        l.line_spacing = 0.5;
        assert_eq!(l.chat_line(), (13.0, 10.0));
    }
}
