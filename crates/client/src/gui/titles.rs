//! `title` 命令的大字、小字和快捷栏上方的一行（原版 26.3 `client/gui/Hud.java` 的 `extractTitle`、`extractOverlayMessage`）。

use super::Gui;
use super::canvas::Canvas;
use sim::commands::TitleCmd;

/// 淡入、停留、淡出（`Hud.resetTitleTimes`）。
const TIMES: [i32; 3] = [10, 70, 20];

type Line = Option<(String, Option<u32>)>;

pub struct Titles {
    title: Line,
    subtitle: Line,
    times: [i32; 3],
    /// 标题还剩几刻。
    left: i32,
    bar: Line,
    bar_left: i32,
}

impl Default for Titles {
    fn default() -> Self {
        Self { title: None, subtitle: None, times: TIMES, left: 0, bar: None, bar_left: 0 }
    }
}

impl Titles {
    pub fn apply(&mut self, t: TitleCmd) {
        match t {
            TitleCmd::Title(s, c) => (self.title, self.left) = (Some((s, c)), self.times.iter().sum()),
            TitleCmd::Subtitle(s, c) => self.subtitle = Some((s, c)),
            TitleCmd::Actionbar(s, c) => (self.bar, self.bar_left) = (Some((s, c)), 60),
            TitleCmd::Times(a, b, c) => {
                self.times = [a, b, c];
                if self.left > 0 {
                    self.left = a + b + c;
                }
            }
            TitleCmd::Clear => self.clear(),
            TitleCmd::Reset => {
                self.clear();
                self.times = TIMES;
            }
        }
    }

    fn clear(&mut self) {
        (self.title, self.subtitle, self.left) = (None, None, 0);
    }

    /// 每刻一次（`Hud.tick`）。
    pub fn tick(&mut self) {
        self.bar_left = (self.bar_left - 1).max(0);
        if self.left > 0 {
            self.left -= 1;
            if self.left == 0 {
                self.clear();
            }
        }
    }

    /// 标题这时的不透明度 0..=255。
    fn alpha(&self, pt: f32) -> u32 {
        let [fade_in, stay, fade_out] = self.times;
        let t = self.left as f32 - pt;
        let a = if self.left <= fade_out {
            t * 255.0 / fade_out as f32
        } else if self.left > fade_out + stay {
            ((fade_in + stay + fade_out) as f32 - t) * 255.0 / fade_in as f32
        } else {
            255.0
        };
        a.clamp(0.0, 255.0) as u32
    }

    pub fn draw(&self, g: &mut Gui, cv: &mut Canvas, pt: f32) {
        let [w, h] = [g.size.0, g.size.1].map(|v| (v / 2.0).floor());
        if let Some(bar) = self.bar.as_ref().filter(|_| self.bar_left > 0) {
            let a = ((self.bar_left as f32 - pt) * 255.0 / 20.0).clamp(0.0, 255.0) as u32;
            centered(g, cv, bar, 1.0, [w, g.size.1 - 68.0], -4.0, a);
        }
        let Some(title) = self.title.as_ref().filter(|_| self.left > 0) else { return };
        let a = self.alpha(pt);
        centered(g, cv, title, 4.0, [w, h], -10.0, a);
        if let Some(s) = &self.subtitle {
            centered(g, cv, s, 2.0, [w, h], 5.0, a);
        }
    }
}

impl Gui {
    pub fn hud_titles(&mut self, cv: &mut Canvas, pt: f32) {
        let t = std::mem::take(&mut self.titles);
        t.draw(self, cv, pt);
        self.titles = t;
    }
}

/// 一行字横着居中在 `at`，放大 `k` 倍，`y` 是放大以前往下多少。
fn centered(g: &mut Gui, cv: &mut Canvas, (s, color): &(String, Option<u32>), k: f32, at: [f32; 2], y: f32, a: u32) {
    if a == 0 {
        return;
    }
    let scale = cv.scale;
    cv.scale = scale * k;
    let w = g.coded_width(s);
    let x = at[0] / k - (w / 2.0).floor();
    g.backdrop(cv, x, at[1] / k + y, w, a);
    g.coded(cv, s, x, at[1] / k + y, a << 24 | color.unwrap_or(0xFF_FFFF), true);
    cv.scale = scale;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_in_and_out() {
        let mut t = Titles::default();
        t.apply(TitleCmd::Times(10, 20, 10));
        t.apply(TitleCmd::Title("a".into(), None));
        assert_eq!((t.left, t.alpha(0.0)), (40, 0));
        (0..5).for_each(|_| t.tick());
        assert_eq!(t.alpha(0.0), 127);
        (0..10).for_each(|_| t.tick());
        assert_eq!(t.alpha(0.0), 255);
        (0..20).for_each(|_| t.tick());
        assert_eq!((t.left, t.alpha(0.0)), (5, 127));
        t.apply(TitleCmd::Subtitle("b".into(), None));
        (0..5).for_each(|_| t.tick());
        assert!(t.title.is_none() && t.subtitle.is_none());
        t.apply(TitleCmd::Reset);
        assert_eq!(t.times, TIMES);
    }
}
