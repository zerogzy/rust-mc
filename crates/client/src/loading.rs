//! 打开单人世界时的加载画面。照 26.3 `LevelLoadingScreen`、`LevelLoadTracker`、`LevelLoadProgressTracker`。
//!
//! 世界在另一条线程上打开（[`App::open_beside`](crate::App)），窗口照常画；开好以后接着盖住画面，等到脚下那一列能画了才放人进去。

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use std::time::{Duration, Instant};

/// 玩家周围要等的区块：7×7，照 `LevelLoadProgressTracker.EXPECTED_PLAYER_CHUNKS`。
pub const AROUND: i32 = 3;
/// 打开世界那一段在进度里占多少，照 `PREPARE_SERVER_WEIGHT`。
const PREPARE: f32 = 10.0;
/// 小地图的半径（区块）：`max(5, 3) + RADIUS_AROUND_FULL_CHUNK（11）+ 1`，照 `Minecraft.doWorldLoad`。
pub const RADIUS: i32 = 17;
/// 新建的世界能进了以后再等这么久，照 `LEVEL_LOAD_CLOSE_DELAY_MS`。
const NEW_WORLD: Duration = Duration::from_millis(500);
/// 等区块最多多久，照 `CLIENT_WAIT_TIMEOUT_MS`；到了就放人进去。
const PATIENCE: Duration = Duration::from_secs(30);

/// 小地图上的一格。我们的区块一次生成完，没有原版中间那些步骤。
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Cell {
    /// 还没有。
    #[default]
    Missing,
    /// 方块有了，光照还没有：原版 `FEATURES` 的颜色。
    Built,
    /// 光照也有了：原版 `FULL` 的颜色。
    Full,
}

impl Cell {
    fn color(self) -> u32 {
        match self {
            Cell::Missing => 0xFF00_0000,
            Cell::Built => 0xFF00_0000 | 2213376,
            Cell::Full => 0xFF00_0000 | 16777215,
        }
    }
}

/// 画面上的样子。
#[derive(Default)]
pub struct Screen {
    /// 真的进度，0 到 1。
    progress: f32,
    /// 画出来的进度，每刻往真的那边挪两成。
    shown: f32,
    /// 不到一刻的零头，秒。
    rest: f32,
    /// 按 x、再按 z 排，一边 [`RADIUS`]×2+1 格；空的 = 一格都没有。
    cells: Vec<Cell>,
}

impl Screen {
    /// 世界开好了没有、玩家周围 7×7 里到了几列，加上小地图。
    pub fn set(&mut self, opened: bool, around: usize, cells: Vec<Cell>) {
        let expected = ((AROUND * 2 + 1) * (AROUND * 2 + 1)) as f32;
        self.progress = if opened { (PREPARE + around as f32) / (PREPARE + expected) } else { 0.0 };
        self.cells = cells;
    }

    pub fn advance(&mut self, dt: f32) {
        self.rest = (self.rest + dt * 20.0).min(20.0);
        while self.rest >= 1.0 {
            self.rest -= 1.0;
            self.shown += (self.progress - self.shown) * 0.2;
        }
    }

    pub fn draw(&self, g: &mut Gui, cv: &mut Canvas) {
        let (cx, cy) = ((g.size.0 / 2.0).floor(), (g.size.1 / 2.0).floor());
        let n = RADIUS * 2 + 1;
        // 原版是整数除法：一边 70，左上角在中心往左上 35
        let (x0, y0) = (cx - n as f32, cy - n as f32);
        for x in 0..n {
            for z in 0..n {
                let c = self.cells.get((x * n + z) as usize).copied().unwrap_or_default();
                let (x, y) = (x0 + (x * 2) as f32, y0 + (z * 2) as f32);
                cv.fill(x, y, x + 2.0, y + 2.0, c.color());
            }
        }
        let top = cy - (RADIUS * 2) as f32 - 27.0;
        let t = g.tr("multiplayer.downloadingTerrain");
        let half = (g.text_width(&t) / 2.0).floor();
        g.text(cv, &t, cx - half, top, 0xFFFF_FFFF, true);
        let (left, top) = (cx - 100.0, top + 12.0);
        cv.fill(left, top, left + 200.0, top + 2.0, 0xFF00_0000);
        cv.fill(left, top, left + (self.shown * 200.0).round(), top + 2.0, 0xFF00_FF00);
    }
}

/// 从世界开好到放人进去。
pub struct Wait {
    since: Instant,
    new: bool,
    ready: Option<Instant>,
}

impl Wait {
    /// `new` = 刚新建的世界。
    pub fn new(new: bool, now: Instant) -> Wait {
        Wait { since: now, new, ready: None }
    }

    /// 能不能放人进去了。`drawable` = 脚下那一列能画了（旁观、死了、在世界高度以外的不用等，由调用方算成真）。
    pub fn done(&mut self, drawable: bool, now: Instant) -> bool {
        if self.ready.is_none() {
            let late = now.duration_since(self.since) > PATIENCE;
            if late && !drawable {
                world::log::warn("等脚下的区块等得太久了，先进世界");
            }
            self.ready = (drawable || late).then_some(now);
        }
        let delay = if self.new { NEW_WORLD } else { Duration::ZERO };
        self.ready.is_some_and(|r| now.duration_since(r) >= delay)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // integrated-server / 开世界时画面照走 / 进度
    #[test]
    fn progress() {
        let mut s = Screen::default();
        s.set(false, 0, Vec::new());
        assert_eq!(s.progress, 0.0);
        s.set(true, 0, Vec::new());
        assert_eq!(s.progress, 10.0 / 59.0);
        s.set(true, 49, Vec::new());
        assert_eq!(s.progress, 1.0);
        s.advance(0.05);
        assert!((s.shown - 0.2).abs() < 1e-6, "一刻走两成：{}", s.shown);
        // 两个半刻凑成一刻
        s.advance(0.025);
        assert!((s.shown - 0.2).abs() < 1e-6);
        s.advance(0.026);
        assert!((s.shown - 0.36).abs() < 1e-6, "{}", s.shown);
    }

    // integrated-server / 开世界时画面照走 / 什么时候放人
    #[test]
    fn when_to_enter() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert!(Wait::new(false, t).done(true, t), "旧世界当场进");

        let mut new = Wait::new(true, t);
        assert!(!new.done(false, t));
        assert!(!new.done(true, t + ms(100)));
        assert!(!new.done(true, t + ms(599)), "从能画的那一下算起");
        assert!(new.done(true, t + ms(600)));

        let mut never = Wait::new(false, t);
        assert!(!never.done(false, t + ms(30_000)));
        assert!(never.done(false, t + ms(30_001)), "等够了就进");
    }

    /// 各样东西画在哪、什么颜色，数字照 `LevelLoadingScreen` 算好写在这里。
    #[test]
    fn layout() {
        let mut g = Gui::new(None, None, "zh_cn");
        g.resize(1280, 720);
        let (w, h) = g.size;
        let mut s = Screen::default();
        let n = (RADIUS * 2 + 1) as usize;
        let mut cells = vec![Cell::Missing; n * n];
        cells[0] = Cell::Full;
        cells[1] = Cell::Built;
        s.set(true, 49, cells);
        s.shown = 0.5;
        let mut cv = Canvas::new(1.0, g.atlas.white);
        s.draw(&mut g, &mut cv);
        let quads: Vec<([f32; 4], [f32; 4])> = cv
            .verts
            .chunks(6)
            .map(|q| {
                let at = |i: usize, f: fn(f32, f32) -> f32| q.iter().map(|v| v.pos[i]).reduce(f).unwrap();
                ([at(0, f32::min), at(1, f32::min), at(0, f32::max), at(1, f32::max)], q[0].color)
            })
            .collect();
        let (cx, cy) = ((w / 2.0).floor(), (h / 2.0).floor());
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        assert!(quads.len() > n * n + 2, "前提：小地图、文字和进度条都画了");
        // 35×35 格，每格 2 像素；先走 z
        let rgb = |c: u32| [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0];
        for (i, x, y, c) in [(0, 0.0, 0.0, 0xFF_FFFF), (1, 0.0, 2.0, 2213376), (n, 2.0, 0.0, 0), (n * n - 1, 68.0, 68.0, 0)] {
            let (r, color) = quads[i];
            assert!(near(r, [cx - 35.0 + x, cy - 35.0 + y, cx - 33.0 + x, cy - 33.0 + y]), "第 {i} 格在 {r:?}");
            assert!(near(color, rgb(c)), "第 {i} 格的颜色是 {color:?}");
        }
        // 文字在中心往上 34+27，进度条再往下 12
        let top = cy - 61.0 + 12.0;
        let [back, green] = quads[quads.len() - 2..] else { unreachable!() };
        assert!(near(back.0, [cx - 100.0, top, cx + 100.0, top + 2.0]) && near(back.1, rgb(0)), "{back:?}");
        assert!(near(green.0, [cx - 100.0, top, cx, top + 2.0]) && near(green.1, rgb(0xFF00)), "{green:?}");
    }
}
