//! 沉浸原油勘测结果的图（SeismicSurveyScreen）：65×65 的灰度图放大两倍、上下左右都翻过来，盖一层网格；
//! 指着的地方画个小框，提示世界坐标、是不是取样点、可能有油藏。

use sim::tech::reservoir::Survey;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::tooltip;

const SIZE: i32 = 65;
const W: f32 = 154.0;
const GRID: f32 = 2.0;

pub struct SurveyPage {
    x: i32,
    z: i32,
    data: Vec<u8>,
    found: Vec<u64>,
}

impl SurveyPage {
    pub fn new(s: &Survey) -> Option<Self> {
        match s {
            Survey::Scan { x, z, data, found } if data.len() == (SIZE * SIZE) as usize => Some(Self { x: *x, z: *z, data: data.clone(), found: found.clone() }),
            _ => None,
        }
    }

    fn scan(&self, x: i32, y: i32) -> i32 {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&y) {
            return -1;
        }
        self.data[(y * SIZE + x) as usize] as i32
    }

    fn reservoir(&self, x: i32, y: i32) -> bool {
        if !(0..SIZE).contains(&x) || !(0..SIZE).contains(&y) {
            return false;
        }
        let i = (y * SIZE + x) as usize;
        self.found.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 != 0)
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let (sw, sh) = (g.size.0.floor(), g.size.1.floor());
        let (l, t) = (((sw - W) / 2.0).trunc(), ((sh - W) / 2.0).trunc());
        if let Some(r) = g.tex("ip/gui/seismicsurvey_gui") {
            cv.blit_sub(r, l, t, W, W, 0.0, 0.0, W, W, 0xFFFF_FFFF);
        }
        let (sl, st) = (l + 12.0, t + 12.0);
        let span = SIZE as f32 * GRID;
        // UV 两个方向都翻：屏幕上第 (i, j) 格是数据的 (64−i, 64−j)
        for j in 0..SIZE {
            for i in 0..SIZE {
                let b = self.data[((SIZE - 1 - j) * SIZE + (SIZE - 1 - i)) as usize] as u32;
                let (x, y) = (sl + i as f32 * GRID, st + j as f32 * GRID);
                cv.fill(x, y, x + GRID, y + GRID, 0xFF00_0000 | b << 16 | b << 8 | b);
            }
        }
        if let Some(r) = g.tex("ip/gui/seismicsurvey_overlay") {
            cv.blit(r, sl, st, span, span);
        }
        let (mx, my) = (g.mouse.0.floor(), g.mouse.1.floor());
        let scan_x = (SIZE - 1) - ((mx - sl) as i32).div_euclid(GRID as i32);
        let scan_y = (SIZE - 1) - ((my - st) as i32).div_euclid(GRID as i32);
        let (cx, cy) = (scan_x - SIZE / 2, scan_y - SIZE / 2);
        let mut v: Vec<(String, u32)> = Vec::new();
        if mx >= l + 70.0 && mx <= l + 83.0 && my >= t + 4.0 && my <= t + 10.0 {
            v.push((format!("§b{}", g.tr("gui.immersivepetroleum.dirs.north")), 0xFFFF_FFFF));
        }
        if mx >= sl && mx < sl + span && my >= st && my < st + span {
            let d = self.scan(scan_x, scan_y);
            if d != -1 {
                // renderCursorBox：一格大、边粗 hoverSquareScale（0.5 − 界面缩放/10）格，跟着鼠标不对齐
                let c = 0xFF00_0000 | if d < 0x7F { 0xFF_FFFF } else { 0 };
                let s = (0.5 - g.scale as f32 / 10.0) * GRID;
                let (x0, y0, x1, y1) = (mx, my, mx + GRID, my + GRID);
                cv.fill(x0, y0, x1, y0 + s, c);
                cv.fill(x0, y1 - s, x1, y1, c);
                cv.fill(x0, y0, x0 + s, y1, c);
                cv.fill(x1 - s, y0, x1, y1, c);
            }
            let (wx, wz) = (self.x - cx, self.z - cy);
            let s = g.tr("gui.immersivepetroleum.seismicsurvey.worldcoords").replace("%1$d", &wx.to_string()).replace("%2$d", &wz.to_string());
            v.push((s, 0xFFFF_FFFF));
            if cx == 0 && cy == 0 {
                v.push((g.tr("gui.immersivepetroleum.seismicsurvey.takenhere"), 0xFFAA_AAAA));
            }
            if self.reservoir(scan_x, scan_y) {
                v.push((g.tr("gui.immersivepetroleum.seismicsurvey.possibility"), 0xFF55_5555));
            }
        }
        if !v.is_empty() {
            tooltip(g, cv, &v, g.mouse.0, g.mouse.1, false);
        }
    }
}
