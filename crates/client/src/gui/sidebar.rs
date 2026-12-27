//! 屏幕右侧的记分板，照原版 26.3 `client/gui/Hud.java` 的 `displayScoreboardSidebar`。
//! 画什么由命令引擎算好（`sim::commands::Commands::sidebar`），这里只管摆。

use super::Gui;
use super::canvas::Canvas;
use ::game::command::fill;
use sim::commands::{Line, Sidebar};
use sim::text::Text;

/// 一行的高。
const ROW: f32 = 9.0;
/// `options.getBackgroundColor(0.4F)`、`(0.3F)`
const HEADER: u32 = 0x6600_0000;
const BACK: u32 = 0x4C00_0000;

/// 侧边栏摆在哪（`w`、`h` 是界面的大小，`widest` 是最宽的一行，`rows` 不算标题）。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    left: f32,
    right: f32,
    /// 第一行的上边。
    top: f32,
    bottom: f32,
}

fn place([w, h]: [f32; 2], widest: f32, rows: usize) -> Place {
    // 原版全是整数除法
    let height = rows as f32 * ROW;
    let bottom = (h / 2.0).floor() + (height / 3.0).floor();
    Place { left: w - widest - 3.0, right: w - 1.0, top: bottom - height, bottom }
}

impl Gui {
    pub(super) fn line_width(&mut self, l: &Line) -> f32 {
        l.0.iter().map(|r| self.text_width(&r.0)).sum()
    }

    /// 从 `x` 起画一行，没有颜色的是白色。
    pub(super) fn line(&mut self, cv: &mut Canvas, l: &Line, mut x: f32, y: f32, shadow: bool) {
        for (s, color) in &l.0 {
            self.text(cv, s, x, y, 0xFF00_0000 | color.unwrap_or(0xFF_FFFF), shadow);
            x += self.text_width(s);
        }
    }

    /// 带 § 码的字有多宽。
    pub(super) fn coded_width(&mut self, s: &str) -> f32 {
        self.font.width_fmt(s, &mut self.atlas, false)
    }

    /// 画带 § 码的字。
    #[allow(clippy::too_many_arguments)]
    pub(super) fn coded(&mut self, cv: &mut Canvas, s: &str, x: f32, y: f32, color: u32, shadow: bool) {
        self.font.draw_fmt(cv, &mut self.atlas, s, x, y, color, shadow, false);
    }

    /// 用现在的语言翻译好，变成要画的字和底色。
    pub(super) fn shown(&self, t: &Text) -> (String, u32) {
        crate::component::shown(t.clone(), &|key, args| fill(self.tr(key), args))
    }

    pub fn hud_sidebar(&mut self, cv: &mut Canvas) {
        let Some(Sidebar { title, lines }) = &self.sidebar.1 else { return };
        let title = self.shown(title);
        let lines: Vec<_> = lines.iter().map(|(name, score)| (self.shown(name), self.shown(score))).collect();
        let title_width = self.coded_width(&title.0);
        let spacer = self.text_width(": ");
        let widths: Vec<[f32; 2]> = lines.iter().map(|(name, score)| [self.coded_width(&name.0), self.coded_width(&score.0)]).collect();
        let widest = widths.iter().map(|[n, s]| n + if *s > 0.0 { spacer + s } else { 0.0 }).fold(title_width, f32::max);
        let p = place([self.size.0, self.size.1], widest, lines.len());
        cv.fill(p.left - 2.0, p.top - ROW - 1.0, p.right, p.top - 1.0, HEADER);
        cv.fill(p.left - 2.0, p.top - 1.0, p.right, p.bottom, BACK);
        self.coded(cv, &title.0, p.left + (widest / 2.0).floor() - (title_width / 2.0).floor(), p.top - ROW, title.1, false);
        for (i, ((name, score), [_, w])) in lines.iter().zip(widths).enumerate() {
            let y = p.top + i as f32 * ROW;
            self.coded(cv, &name.0, p.left, y, name.1, false);
            self.coded(cv, &score.0, p.right - w, y, score.1, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `displayScoreboardSidebar` 里的整数算式，代进 427×240 的界面、4 行、最宽 50。
    #[test]
    fn placed_like_vanilla() {
        // bottom = 240/2 + 36/3，left = 427-50-3，right = 427-3+2
        // 原版 headerY = bottom - 4*9
        assert_eq!(place([427.0, 240.0], 50.0, 4), Place { left: 374.0, right: 426.0, top: 96.0, bottom: 132.0 });
    }
}
