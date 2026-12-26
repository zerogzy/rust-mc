//! 经验条和等级（openspec 变更 commands-experience），照抄原版 26.3 `ExperienceBar`、`ContextualBar.extractExperienceLevel`。

use super::Gui;
use super::canvas::Canvas;
use sim::experience::Xp;

/// 条的宽、高。
const BAR: [f32; 2] = [182.0, 5.0];

/// 条的左上角。
pub fn at(size: (f32, f32)) -> [f32; 2] {
    [((size.0 - BAR[0]) / 2.0).trunc(), size.1 - 29.0]
}

/// 亮的部分多宽。
pub fn filled(xp: &Xp) -> f32 {
    (xp.progress * 183.0).trunc()
}

/// 要写的等级；0 级不写。
pub fn shown(xp: &Xp) -> Option<String> {
    (xp.level > 0).then(|| xp.level.to_string())
}

impl Gui {
    pub(super) fn experience_bar(&mut self, cv: &mut Canvas, xp: &Xp) {
        // 等级大到要的点数溢出成负数，原版不画
        if xp.needed() <= 0 {
            return;
        }
        let [x, y] = at(self.size);
        if let Some(r) = self.sprite("hud/experience_bar_background") {
            cv.blit(r, x, y, BAR[0], BAR[1]);
        }
        let w = filled(xp);
        if w > 0.0
            && let Some(r) = self.sprite("hud/experience_bar_progress")
        {
            // 高清资源包的贴图更大，按比例取左边一段
            cv.blit_sub(r, x, y, w, BAR[1], 0.0, 0.0, r.w as f32 * w / BAR[0], r.h as f32, 0xFFFF_FFFF);
        }
    }

    pub(super) fn experience_level(&mut self, cv: &mut Canvas, xp: &Xp) {
        let Some(n) = shown(xp) else { return };
        let s = self.tr("gui.experience.level").replace("%s", &n);
        let x = ((self.size.0 - self.text_width(&s)) / 2.0).trunc();
        let y = self.size.1 - 35.0;
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            self.text(cv, &s, x + dx, y + dy, 0xFF00_0000, false);
        }
        self.text(cv, &s, x, y, 0xFF80_FF20, false);
    }

    /// 不逐层画 HUD 时用：条和等级一起画。
    pub fn experience(&mut self, cv: &mut Canvas, xp: &Xp) {
        self.experience_bar(cv, xp);
        self.experience_level(cv, xp);
    }
}
