//! 经验条和等级（openspec 变更 commands-experience），照抄原版 26.3 `ExperienceBar`、`ContextualBar.extractExperienceLevel`。

use super::Gui;
use super::canvas::Canvas;
use sim::experience::Xp;
use sim::player::{GameMode, Player};

/// 条的宽、高。
const BAR: [f32; 2] = [182.0, 5.0];
/// 经验变了以后，有定位栏时也先画这么多刻经验条（`Hud.willPrioritizeExperienceInfo`）。
const PRIORITY: u32 = 100;

/// 经验条里的进度是不是刚变过（`LocalPlayer.experienceDisplayStartTick`、`setExperienceValues`）。
#[derive(Default)]
pub struct Recent {
    progress: f32,
    /// 变过一次了。第一次不算：原版刚进世界、刚重生时服务端发来的就是第一次。
    seen: bool,
    dead: bool,
    /// 还要先画几刻。
    left: u32,
}

impl Recent {
    /// 每刻一次。只看进度，正好加整级的不算，和原版一样。
    pub fn tick(&mut self, p: &Player) {
        let dead = !p.alive();
        if self.dead && !dead {
            // 重生的是一个新的玩家
            *self = Self::default();
        }
        self.dead = dead;
        self.left = self.left.saturating_sub(1);
        if p.xp.progress != self.progress {
            self.progress = p.xp.progress;
            if std::mem::replace(&mut self.seen, true) {
                self.left = PRIORITY;
            }
        }
    }
}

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

    /// 这个位置画经验条，不画定位栏（`Hud.nextContextualInfoState`；跳跃条等有了马）。
    fn experience_wins(&self, p: &Player) -> bool {
        p.mode == GameMode::Survival && (self.bars.dots.is_none() || self.bars.recent.left > 0)
    }

    pub(super) fn contextual_back(&mut self, cv: &mut Canvas, p: &Player) {
        if self.experience_wins(p) { self.experience_bar(cv, &p.xp) } else { self.hud_locator_back(cv) }
    }

    pub(super) fn contextual_front(&mut self, cv: &mut Canvas, p: &Player) {
        if !self.experience_wins(p) {
            self.hud_locator(cv);
        }
    }

    /// 等级：生存就画，不看下面是哪一条。
    pub(super) fn experience_level(&mut self, cv: &mut Canvas, p: &Player) {
        let Some(n) = shown(&p.xp).filter(|_| p.mode == GameMode::Survival) else { return };
        let s = self.tr("gui.experience.level").replace("%s", &n);
        let x = ((self.size.0 - self.text_width(&s)) / 2.0).trunc();
        let y = self.size.1 - 35.0;
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            self.text(cv, &s, x + dx, y + dy, 0xFF00_0000, false);
        }
        self.text(cv, &s, x, y, 0xFF80_FF20, false);
    }

    /// 不逐层画 HUD 时用：条、等级、条上的点依次画。
    pub fn contextual(&mut self, cv: &mut Canvas, p: &Player) {
        self.contextual_back(cv, p);
        self.experience_level(cv, p);
        self.contextual_front(cv, p);
    }
}
