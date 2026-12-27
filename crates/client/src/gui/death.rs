//! 死亡界面（原版 DeathScreen 和它的确认页）。

use super::Gui;
use super::canvas::Canvas;

pub enum Choice {
    Respawn,
    Title,
}

pub struct Death {
    message: String,
    /// 死的时候的分数。
    score: i32,
    /// 按钮前 20 刻按不动，免得误点。
    pub ticks: u32,
    /// 点了“标题画面”，正在问“确定退出吗”。
    confirm: bool,
}

impl Death {
    pub fn new(message: String, score: i32) -> Self {
        Self { message, score, ticks: 0, confirm: false }
    }

    /// 两个按钮：(文字, 位置)。第一个是重生。
    fn buttons(&self, g: &Gui) -> [(&'static str, [f32; 4]); 2] {
        let (cx, h) = ((g.size.0 / 2.0).floor(), g.size.1);
        if self.confirm {
            let y = (h / 6.0).floor() + 96.0;
            return [("deathScreen.respawn", [cx + 5.0, y, 150.0, 20.0]), ("deathScreen.titleScreen", [cx - 155.0, y, 150.0, 20.0])];
        }
        let y = (h / 4.0).floor();
        [("deathScreen.respawn", [cx - 100.0, y + 72.0, 200.0, 20.0]), ("deathScreen.titleScreen", [cx - 100.0, y + 96.0, 200.0, 20.0])]
    }

    /// 点了一下。点中了返回 true，choice 里是要做的事。
    pub fn click(&mut self, g: &Gui, choice: &mut Option<Choice>) -> bool {
        if self.ticks < 20 {
            return false;
        }
        let (mx, my) = g.mouse;
        let hit = self.buttons(g).iter().position(|(_, [x, y, w, h])| mx >= *x && my >= *y && mx < x + w && my < y + h);
        match hit {
            Some(0) => *choice = Some(Choice::Respawn),
            Some(_) if self.confirm => *choice = Some(Choice::Title),
            Some(_) => (self.confirm, self.ticks) = (true, 0),
            None => return false,
        }
        true
    }

    /// 分数那一行（`deathScreen.score.value`）：(文字, 颜色)，数字是黄色。
    pub fn score_line(&self, g: &Gui) -> Vec<(String, u32)> {
        let t = g.tr("deathScreen.score.value");
        let (before, after) = t.split_once("%s").unwrap_or((&t, ""));
        vec![(before.to_string(), 0xFFFF_FFFF), (self.score.to_string(), 0xFFFF_FF55), (after.to_string(), 0xFFFF_FFFF)]
    }

    fn draw_score(&self, g: &mut Gui, cv: &mut Canvas) {
        let line = self.score_line(g);
        let w: f32 = line.iter().map(|(s, _)| g.text_width(s)).sum();
        let mut x = (g.size.0 / 2.0).floor() - (w / 2.0).floor();
        for (s, color) in &line {
            g.text(cv, s, x, 100.0, *color, true);
            x += g.text_width(s);
        }
    }

    pub fn draw(&self, g: &mut Gui, cv: &mut Canvas) {
        use glam::{Affine2, Vec2};
        let (w, h) = g.size;
        cv.gradient(0.0, 0.0, w, h, 0x6050_0000, 0xA080_3030);
        let cx = (w / 2.0).floor();
        let mut center = |g: &mut Gui, s: &str, y: f32| {
            let tw = g.text_width(s);
            g.text(cv, s, cx - (tw / 2.0).floor(), y, 0xFFFF_FFFF, true);
        };
        if self.confirm {
            let t = g.tr("deathScreen.quit.confirm");
            center(g, &t, (h / 6.0).floor() + 61.0);
        } else {
            center(g, &self.message, 85.0);
            let t = g.tr("deathScreen.title");
            let tw = g.text_width(&t);
            let s = cv.scale;
            cv.xf = Some(Affine2::from_scale_angle_translation(Vec2::splat(2.0), 0.0, Vec2::new((cx - tw) * s, 60.0 * s)));
            g.text(cv, &t, 0.0, 0.0, 0xFFFF_FFFF, true);
            cv.xf = None;
            self.draw_score(g, cv);
        }
        for (label, rect) in self.buttons(g) {
            let t = g.tr(label);
            if self.ticks >= 20 {
                g.button(cv, &t, rect);
                continue;
            }
            let [x, y, w, h] = rect;
            if let Some(r) = g.sprite("widget/button_disabled") {
                cv.nine_slice(r, x, y, w, h, [1.0; 4], 0xFFFF_FFFF, false);
            }
            let tw = g.text_width(&t);
            g.text(cv, &t, x + ((w - tw) / 2.0).floor(), y + 6.0, 0xFFA0_A0A0, true);
        }
    }
}
