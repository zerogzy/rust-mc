//! 电脑里的乒乓（PaddleBall）：和电脑打（HARD 难度），先得 7 分的赢。一秒 20 步，画的时候在两步之间插值。
//! 和别人打要等联机做好，按钮是灰的（原版单人时也是灰的）。

use super::computer::{PLAIN, button, scaled};
use super::inside;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::guns::ui::Out;

const W: f32 = 200.0;
const H: f32 = 100.0;
const PW: f32 = 4.0;
const PH: f32 = 28.0;
const SPEED: f32 = 4.0;
const PAUSE: u32 = 40;
const WIN: u32 = 7;
/// 电脑的手速、反应不过来的范围、球能飞多斜。
const HARD: [f32; 3] = [5.0, 15.0, 8.0];
const TEXTURE: &str = "furniture/gui/program/paddle_ball";
const VS_AI: [f32; 4] = [50.0, 45.0, 100.0, 16.0];
const VS_HUMAN: [f32; 4] = [50.0, 65.0, 100.0, 16.0];
const BACK: [f32; 4] = [50.0, 60.0, 100.0, 16.0];
const GRAY: u32 = 0xFF2F_2F33;

/// 左右两块拍子的横坐标。
const SIDES: [f32; 2] = [PW, W - PW * 2.0];

#[derive(Clone, Copy, Default)]
struct Field {
    ball: [f32; 2],
    /// 我的、电脑的拍子上沿。
    paddles: [f32; 2],
}

#[derive(Default)]
pub struct Paddle {
    /// 正按着上、下。
    pub hold: [bool; 2],
    playing: bool,
    won: Option<bool>,
    now: Field,
    last: Field,
    vel: [f32; 2],
    score: [u32; 2],
    /// 还要等几刻发球。
    wait: u32,
    /// 谁刚得分（边上闪几下）、还闪几刻。
    flash: (usize, u32),
    left: f64,
    seed: u32,
}

/// 两条线（各过两个点）交在哪。
fn cross(a: [f32; 4], b: [f32; 4]) -> Option<[f32; 2]> {
    let [x1, y1, x2, y2] = a;
    let [x3, y3, x4, y4] = b;
    let det = (x1 - x2) * (y3 - y4) - (y1 - y2) * (x3 - x4);
    if det == 0.0 {
        return None;
    }
    let (p, q) = (x1 * y2 - y1 * x2, x3 * y4 - y3 * x4);
    Some([(p * (x3 - x4) - q * (x1 - x2)) / det, (p * (y3 - y4) - q * (y1 - y2)) / det])
}

impl Paddle {
    fn start(&mut self) {
        let seed = super::millis() as u32 | 1;
        *self = Self { hold: self.hold, playing: true, wait: PAUSE, seed, ..Default::default() };
        self.center();
        self.last = self.now;
    }

    fn center(&mut self) {
        self.now = Field { ball: [W / 2.0, (H - 4.0) / 2.0], paddles: [(H - PH) / 2.0; 2] };
        self.vel = [0.0; 2];
    }

    /// 打在拍子的哪里，弹出去就有多斜。
    fn reflect(&mut self, hit: f32) {
        self.vel[1] = HARD[2] * (hit.clamp(0.0, 1.0) - 0.5) * 2.0;
    }

    pub fn frame(&mut self, dt: f64, out: &mut Vec<Out>) {
        self.left = (self.left + dt * 20.0).min(5.0);
        while self.left >= 1.0 {
            self.left -= 1.0;
            self.tick(out);
        }
    }

    fn tick(&mut self, out: &mut Vec<Out>) {
        self.last = self.now;
        self.flash.1 = self.flash.1.saturating_sub(1);
        if !self.playing || self.won.is_some() {
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
            if self.wait == 0 {
                self.center();
                self.last = self.now;
                self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                self.vel[0] = 8.0;
                self.reflect((self.seed >> 8) as f32 / (1 << 24) as f32);
            }
            return;
        }
        self.now.ball[0] += self.vel[0];
        self.now.ball[1] += self.vel[1];
        if self.collide() {
            out.push(Out::Retro("furniture.ui.paddle_ball.retro_hit"));
        }
        // 我的拍子
        let [up, down] = self.hold;
        let mine = &mut self.now.paddles[0];
        *mine = (*mine + SPEED * (down as i32 - up as i32) as f32).clamp(3.0, H - PH - 3.0);
        // 电脑的：球飞过来才动
        if self.vel[0] > 0.0 {
            let (y, b) = (self.now.paddles[1], self.now.ball[1]);
            let mid = y + PH / 2.0;
            let d = if b < mid - HARD[1] {
                -HARD[0].min(mid - b)
            } else if b > mid + HARD[1] {
                HARD[0].min(b - y + PH / 2.0)
            } else {
                0.0
            };
            self.now.paddles[1] = (y + d).clamp(3.0, H - PH - 3.0);
        }
        let x = self.now.ball[0];
        let who = if x - 2.0 <= 0.0 {
            1
        } else if x + 2.0 >= W {
            0
        } else {
            return;
        };
        self.score[who] += 1;
        self.flash = (1 - who, PAUSE);
        self.vel = [0.0; 2];
        let end = self.score[who] >= WIN;
        if end {
            self.won = Some(who == 0);
        }
        self.wait = PAUSE;
        out.push(Out::Retro(match (end, who) {
            (true, 0) => "furniture.ui.paddle_ball.retro_win",
            (true, _) => "furniture.ui.paddle_ball.retro_lose",
            (_, 0) => "furniture.ui.paddle_ball.retro_success",
            _ => "furniture.ui.paddle_ball.retro_fail",
        }));
    }

    /// 上下两边按来的方向弹回，碰到拍子按打中的位置弹回。
    fn collide(&mut self) -> bool {
        let mut hit = false;
        for (edge, s) in [(0.0, -1.0f32), (H, 1.0)] {
            let [x, y] = self.now.ball;
            let [vx, vy] = self.vel;
            let (bx, by) = (x + 2.0 * s, y + 2.0 * s);
            if vy * s > 0.0
                && (by - edge) * s > 0.0
                && let Some(p) = cross([-100.0, edge, W + 100.0, edge], [bx, by, bx - vx, by - vy])
            {
                self.now.ball = [p[0] - 2.0 * s, p[1] - 2.0 * s];
                self.vel[1] = -vy;
                hit = true;
            }
        }
        for (i, s) in [(0, -1.0f32), (1, 1.0)] {
            let [x, y] = self.now.ball;
            let [vx, vy] = self.vel;
            let face = if i == 0 { SIDES[0] + PW } else { SIDES[1] };
            let bx = x + 2.0 * s;
            if vx * s <= 0.0 || (bx - face) * s <= 0.0 {
                continue;
            }
            let top = self.now.paddles[i];
            for dy in [-2.0, 2.0] {
                let by = y + dy;
                if let Some(p) = cross([face, top, face, top + PH], [bx, by, bx - vx, by - vy])
                    && p[1] >= top
                    && p[1] <= top + PH
                {
                    self.now.ball = [p[0] - 2.0 * s, p[1] - dy];
                    self.vel[0] = -vx;
                    self.reflect((self.now.ball[1] - top) / PH);
                    hit = true;
                    break;
                }
            }
        }
        hit
    }

    pub fn click(&mut self, at: [f32; 2], out: &mut Vec<Out>) {
        if !self.playing && inside(VS_AI, at) {
            self.start();
        } else if self.won.is_some() && inside(BACK, at) {
            (self.playing, self.won) = (false, None);
        } else {
            return;
        }
        out.push(Out::Retro("furniture.ui.paddle_ball.retro_click"));
    }

    fn menu_button(g: &mut Gui, cv: &mut Canvas, [ox, oy]: [f32; 2], r: [f32; 4], key: &str, over: bool, colors: [u32; 4]) {
        let [x, y, w, h] = [ox + r[0], oy + r[1], r[2], r[3]];
        let s = g.tr(&format!("furniture.computer_program.paddle_ball.{key}"));
        button(g, cv, [x, y, w, h], &s, over, colors);
        if over && let Some(t) = g.tex(TEXTURE) {
            for x in [x - 6.0, x + w + 2.0] {
                cv.blit_sub(t, x, y + 6.0, 4.0, 4.0, 12.0, 0.0, 4.0, 4.0, 0xFFFF_FFFF);
            }
        }
    }

    /// 画；返回鼠标边上要显示的说明。
    pub fn draw(&self, g: &mut Gui, cv: &mut Canvas, o: [f32; 2], local: [f32; 2]) -> Option<&'static str> {
        let [ox, oy] = o;
        let tex = g.tex(TEXTURE)?;
        if !self.playing {
            cv.blit_sub(tex, ox + 36.0, oy + 10.0, 128.0, 24.0, 16.0, 0.0, 128.0, 24.0, 0xFFFF_FFFF);
            Self::menu_button(g, cv, o, VS_AI, "play_ai", inside(VS_AI, local), PLAIN);
            Self::menu_button(g, cv, o, VS_HUMAN, "play_vs", false, [0xFF33_2E2D, 0xFF47_403E, 0xFF33_2E2D, 0xFF47_403E]);
            return inside(VS_HUMAN, local).then_some("furniture.computer_program.paddle_ball.server_required");
        }
        let k = self.left as f32;
        let mix = |a: f32, b: f32| a + (b - a) * k;
        // 比分：两倍大的字
        let (a, b) = (self.score[0].to_string(), self.score[1].to_string());
        let w = g.text_width(&a);
        let dash = (w / 2.0).floor();
        let clip = cv.clip(f32::MIN, f32::MIN, f32::MAX, f32::MAX); // 大字不能裁
        cv.unclip(None);
        scaled(g, cv, &a, ox + W / 2.0 - w * 2.0 - 7.0, oy + 4.0, 2.0, GRAY);
        scaled(g, cv, "-", ox + W / 2.0 - dash * 2.0, oy + 4.0, 2.0, GRAY);
        scaled(g, cv, &b, ox + W / 2.0 + 7.0, oy + 4.0, 2.0, GRAY);
        cv.unclip(clip);
        let you = g.tr("furniture.computer_program.paddle_ball.you");
        g.text(cv, &you, ox + 5.0, oy + 5.0, GRAY, false);
        let w = g.text_width("AI");
        g.text(cv, "AI", ox + W - 5.0 - w, oy + 5.0, GRAY, false);
        for (i, (x, u)) in [(4.0, 0.0), (W - 10.0, 6.0)].into_iter().enumerate() {
            cv.blit_sub(tex, ox + x, oy + mix(self.last.paddles[i], self.now.paddles[i]), PW + 2.0, PH, u, 0.0, PW + 2.0, PH, 0xFFFF_FFFF);
        }
        let ball = [0, 1].map(|i| mix(self.last.ball[i], self.now.ball[i]) - 2.0);
        cv.blit_sub(tex, ox + ball[0], oy + ball[1], 4.0, 4.0, 12.0, 0.0, 4.0, 4.0, 0xFFFF_FFFF);
        if self.flash.1 > 0 && (self.flash.1 / 5).is_multiple_of(2) {
            let x = ox + (W - PW) * self.flash.0 as f32;
            cv.fill(x, oy, x + PW, oy + H, 0xFF65_3938);
        }
        if let Some(won) = self.won {
            let s = g.tr(if won { "furniture.computer_program.paddle_ball.win_game" } else { "furniture.computer_program.paddle_ball.lose_game" });
            let w = g.text_width(&s);
            g.text(cv, &s, ox + W / 2.0 - (w / 2.0).floor(), oy + 40.0, if won { 0xFF37_6337 } else { 0xFF65_3938 }, false);
            Self::menu_button(g, cv, o, BACK, "main_menu", inside(BACK, local), PLAIN);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 球一直弹来弹去，不穿过上下边；不动的话电脑会先得 7 分。
    #[test]
    fn plays_out() {
        let mut p = Paddle::default();
        p.start();
        let mut out = Vec::new();
        for _ in 0..200_000 {
            p.tick(&mut out);
            assert!((-0.01..=H + 0.01).contains(&p.now.ball[1]), "{:?}", p.now.ball);
            if p.won.is_some() {
                break;
            }
        }
        assert!(p.won.is_some(), "{:?}", p.score);
    }
}
