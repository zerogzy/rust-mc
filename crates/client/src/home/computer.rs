//! 电脑（ComputerScreen）：开机、桌面、窗口；智能家居开关电器，乒乓在 paddle.rs，另外两个程序还没上线（原模组也是）。

use glam::IVec3;
use sim::furniture::SWITCH;
use sim::furniture::power::Homes;
use sim::level::{Kind, kind};
use world::BlockId;

use super::page::center;
use super::paddle::Paddle;
use super::{Do, inside};
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::tooltip;
use crate::guns::ui::{In, Out};
use crate::replica::block_entity::BlockEntities;
use winit::keyboard::KeyCode;

const WHITE: u32 = 0xFFFF_FFFF;
const TEXTURE: &str = "furniture/gui/container/computer";
const PROGRAMS: [&str; 4] = ["paddle_ball", "home_control", "marketplace", "coin_miner"];
const CLICK: &str = "ui.button.click";
/// 开机要几秒。
const BOOT: f64 = 1.0;
/// 按钮的颜色：边、底、字、鼠标在上面时的底。
pub const PLAIN: [u32; 4] = [0xFF47_403E, 0xFF22_2225, 0xFF5B_5450, 0xFF47_403E];

struct Device {
    pos: IVec3,
    name: String,
    /// 没起过名：语言文件里的键。
    key: &'static str,
    on: bool,
}

enum Program {
    Paddle(Box<Paddle>),
    Home { info: bool, scroll: f32 },
    Soon(usize),
}

impl Program {
    fn index(&self) -> usize {
        match self {
            Program::Paddle(_) => 0,
            Program::Home { .. } => 1,
            Program::Soon(i) => *i,
        }
    }

    fn size(&self) -> [f32; 2] {
        if let Program::Soon(_) = self { [112.0, 54.0] } else { [200.0, 100.0] }
    }
}

pub struct Computer {
    pub pos: IVec3,
    boot: f64,
    clock: String,
    devices: Vec<Device>,
    program: Option<Program>,
}

impl Computer {
    pub fn new(pos: IVec3) -> Self {
        Self { pos, boot: 0.0, clock: String::new(), devices: Vec::new(), program: None }
    }

    /// 屏幕那块。
    fn display(g: &Gui) -> [f32; 4] {
        let [x, y] = center(g, 256.0, 150.0);
        [x + 15.0, y + 15.0, 226.0, 120.0]
    }

    /// 窗口的框、里面内容的左上角。
    fn window(g: &Gui, p: &Program) -> ([f32; 4], [f32; 2]) {
        let [dx, dy, dw, dh] = Self::display(g);
        let [w, h] = p.size().map(|v| v + 2.0);
        let h = h + 10.0;
        let (x, y) = (dx + ((dw - w) / 2.0).floor(), dy + ((dh - h) / 2.0).floor());
        ([x, y, w, h], [x + 1.0, y + 11.0])
    }

    fn shortcut(g: &Gui, i: usize) -> [f32; 4] {
        let [dx, dy, ..] = Self::display(g);
        [dx + 3.0 + i as f32 * 46.0, dy + 4.0, 42.0, 32.0]
    }

    /// 每帧：时钟、电器的状态、乒乓。
    pub fn frame(&mut self, seen: &BlockEntities, get: &dyn Fn(IVec3) -> BlockId, time: f64, dt: f64, out: &mut Vec<Out>) {
        self.boot += dt;
        let t = (time + 6000.0).rem_euclid(24000.0) as u32;
        self.clock = format!("{}:{:02}", t / 1000, t % 1000 * 60 / 1000);
        match &mut self.program {
            Some(Program::Home { .. }) => {
                self.devices = seen
                    .devices(self.pos)
                    .into_iter()
                    .filter_map(|p| {
                        let h = seen.home_at(p);
                        let key = match kind(get(p)) {
                            Kind::Freezer => "freezer",
                            Kind::Microwave => "microwave",
                            Kind::Recycle => "recycle_bin",
                            Kind::Stove => "stove",
                            _ if h.node == SWITCH => "lightswitch",
                            _ => return None,
                        };
                        let title = seen.get(p).map_or(0, |b| b.title);
                        let name = if title != 0 { sim::item::title_text(title).to_string() } else { h.name.clone() };
                        Some(Device { pos: p, name, key, on: h.enabled })
                    })
                    .collect();
                self.devices.sort_by(|a, b| (&a.name, a.key, a.pos.to_array()).cmp(&(&b.name, b.key, b.pos.to_array())));
            }
            Some(Program::Paddle(p)) => p.frame(dt, out),
            _ => {}
        }
    }

    pub fn input(&mut self, g: &Gui, e: In, out: &mut Vec<Out>) {
        if self.boot < BOOT {
            return;
        }
        let at = [g.mouse.0, g.mouse.1];
        match e {
            In::Key(code @ (KeyCode::ArrowUp | KeyCode::ArrowDown), ..) | In::Release(code @ (KeyCode::ArrowUp | KeyCode::ArrowDown)) => {
                if let Some(Program::Paddle(p)) = &mut self.program {
                    p.hold[(code == KeyCode::ArrowDown) as usize] = matches!(e, In::Key(..));
                }
            }
            In::Wheel(y) => {
                if let Some(Program::Home { scroll, .. }) = &mut self.program {
                    let max = (self.devices.len() as f32 * 16.0 - 71.0).max(0.0);
                    *scroll = (*scroll - y * 10.0).clamp(0.0, max);
                }
            }
            In::Down(0, _) => {
                let Some(p) = &mut self.program else {
                    if let Some(i) = (0..PROGRAMS.len()).find(|&i| inside(Self::shortcut(g, i), at)) {
                        out.push(Out::Sound(CLICK));
                        self.program = Some(match i {
                            0 => Program::Paddle(Box::default()),
                            1 => Program::Home { info: false, scroll: 0.0 },
                            i => Program::Soon(i),
                        });
                    }
                    return;
                };
                let ([x, y, w, _], [cx, cy]) = Self::window(g, p);
                if inside([x + w - 10.0, y + 1.0, 9.0, 9.0], at) {
                    out.push(Out::Sound(CLICK));
                    self.program = None;
                    return;
                }
                let local = [at[0] - cx, at[1] - cy];
                match p {
                    Program::Paddle(p) => p.click(local, out),
                    Program::Home { info, scroll } => {
                        let hit = if *info {
                            inside(BACK, local).then(|| *info = false).is_some()
                        } else if inside(INFO, local) {
                            *info = true;
                            true
                        } else if inside(ALL_ON, local) || inside(ALL_OFF, local) {
                            let on = inside(ALL_ON, local);
                            out.extend(self.devices.iter().filter(|d| d.on != on).map(|d| Out::Home(Do::Toggle(d.pos))));
                            true
                        } else if let Some(d) = self.devices.iter().enumerate().find(|(i, _)| inside(row(*i, *scroll), local) && (25.0..95.0).contains(&local[1])) {
                            out.push(Out::Home(Do::Toggle(d.1.pos)));
                            true
                        } else {
                            false
                        };
                        if hit {
                            out.push(Out::Sound(CLICK));
                        }
                    }
                    Program::Soon(_) => {}
                }
            }
            _ => {}
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let at = [g.mouse.0, g.mouse.1];
        let [x, y] = center(g, 256.0, 150.0);
        let Some(tex) = g.tex(TEXTURE) else { return };
        cv.blit_sub(tex, x, y, 256.0, 150.0, 0.0, 0.0, 256.0, 150.0, WHITE);
        let d = Self::display(g);
        let [dx, dy, dw, dh] = d;
        let bottom = dy + dh;
        if self.boot < BOOT {
            let bar = dx + 63.0;
            cv.fill(bar - 1.0, bottom - 31.0, bar + 101.0, bottom - 23.0, 0xFF47_403E);
            cv.fill(bar, bottom - 30.0, bar + (100.0 * self.boot / BOOT).floor() as f32, bottom - 24.0, WHITE);
            let s = g.tr("furniture.booting");
            let w = g.text_width(&s);
            g.text(cv, &s, dx + ((dw - w) / 2.0).floor(), bottom - 42.0, WHITE, true);
            cv.blit_sub(tex, dx + 97.0, dy + 23.0, 32.0, 36.0, 0.0, 150.0, 16.0, 18.0, WHITE);
            return;
        }
        cv.fill(dx, dy, dx + dw, bottom, 0xFF26_2626);
        let Some(icons) = g.tex("furniture/gui/program_icons") else { return };
        for (i, name) in PROGRAMS.iter().enumerate() {
            let [x, y, w, h] = Self::shortcut(g, i);
            let over = self.program.is_none() && inside([x, y, w, h], at);
            cv.fill(x + 1.0, y, x + w - 1.0, y + h, 0xFF47_403E);
            cv.fill(x, y + 1.0, x + w, y + h - 1.0, 0xFF47_403E);
            cv.fill(x + 1.0, y + 1.0, x + w - 1.0, y + h - 1.0, if over { 0xFF47_403E } else { 0xFF22_2225 });
            cv.blit_sub(icons, x + 13.0, y + 4.0, 16.0, 16.0, i as f32 * 16.0, 0.0, 16.0, 16.0, WHITE);
            let s = g.tr(&format!("furniture.computer_program.{name}"));
            let tw = g.text_width(&s) * 0.666;
            scaled(g, cv, &s, (x + (w - tw) / 2.0).floor() + 1.0, y + h - 9.0, 0.666, if over { 0xFF22_2225 } else { 0xFF5B_5450 });
        }
        cv.fill(dx, bottom - 16.0, dx + dw, bottom, 0xFF5A_534F);
        cv.fill(dx, bottom - 14.0, dx + dw, bottom, 0xFF33_2E2D);
        let w = g.text_width(&self.clock);
        g.text(cv, &self.clock, dx + dw - w - 5.0, bottom - 11.0, WHITE, false);
        cv.blit_sub(tex, dx + 2.0, bottom - 15.0, 12.0, 13.5, 0.0, 150.0, 16.0, 18.0, WHITE);
        let Some(p) = &self.program else { return };
        let ([x, y, w, h], [cx, cy]) = Self::window(g, p);
        let [cw, ch] = p.size();
        cv.fill(x + 1.0, y, x + w - 1.0, y + h, 0xFF47_403E);
        cv.fill(x, y + 1.0, x + w, y + h - 1.0, 0xFF47_403E);
        cv.fill(x + 1.0, y + 1.0, x + w - 1.0, y + 10.0, 0xFF5B_5450);
        cv.fill(cx, cy, cx + cw, cy + ch, 0xFF22_2225);
        let s = g.tr(&format!("furniture.computer_program.{}", PROGRAMS[p.index()]));
        g.text(cv, &s, x + 6.0, y + 2.0, 0xFF22_2225, false);
        let close = [x + w - 10.0, y + 1.0, 9.0, 9.0];
        button(g, cv, close, "x", inside(close, at), [0xFF22_2225, 0xFF22_2225, 0xFF5B_5450, 0xFF22_2225]);
        let local = [at[0] - cx, at[1] - cy];
        match p {
            Program::Paddle(p) => {
                let old = cv.clip(cx, cy, cx + cw, cy + ch);
                let tip = p.draw(g, cv, [cx, cy], local);
                cv.unclip(old);
                if let Some(k) = tip {
                    let s = g.tr(k);
                    tooltip(g, cv, &[(s, WHITE)], at[0], at[1], false);
                }
            }
            Program::Home { info, scroll } => self.draw_home(g, cv, [cx, cy], local, *info, *scroll),
            Program::Soon(i) => {
                cv.blit_sub(icons, cx + 48.0, cy + 10.0, 16.0, 16.0, *i as f32 * 16.0, 0.0, 16.0, 16.0, WHITE);
                let s = "Coming Soon!";
                let w = g.text_width(s);
                g.text(cv, s, cx + ((cw - w) / 2.0).floor(), cy + 35.0, WHITE, true);
            }
        }
    }

    fn draw_home(&self, g: &mut Gui, cv: &mut Canvas, [ox, oy]: [f32; 2], local: [f32; 2], info: bool, scroll: f32) {
        let at = |r: [f32; 4]| [ox + r[0], oy + r[1], r[2], r[3]];
        cv.fill(ox, oy, ox + 200.0, oy + 20.0, 0xFF26_2626);
        if info {
            button(g, cv, at(BACK), "<", inside(BACK, local), PLAIN);
            let s = g.tr("furniture.computer_program.home_control.info");
            for (i, l) in g.wrap(&s, 190.0).iter().enumerate() {
                g.text(cv, l, ox + 5.0, oy + 25.0 + 9.0 * i as f32, 0xFF47_403E, false);
            }
            return;
        }
        let (a, b) = (g.tr("furniture.computer_program.home_control.turn_on_all"), g.tr("furniture.computer_program.home_control.turn_off_all"));
        button(g, cv, at(ALL_ON), &a, inside(ALL_ON, local), [0xFF22_2225, 0xFF22_2225, 0xFF37_6337, 0xFF33_2E2D]);
        button(g, cv, at(ALL_OFF), &b, inside(ALL_OFF, local), [0xFF22_2225, 0xFF22_2225, 0xFF65_3938, 0xFF33_2E2D]);
        button(g, cv, at(INFO), "i", inside(INFO, local), PLAIN);
        let old = cv.clip(ox + 5.0, oy + 25.0, ox + 195.0, oy + 95.0);
        for (i, d) in self.devices.iter().enumerate() {
            let r = row(i, scroll);
            let y = r[1] - 1.0;
            cv.fill(ox + 5.0, oy + y, ox + 195.0, oy + y + 15.0, 0xFF47_403E);
            let s = if d.name.is_empty() { g.tr(&format!("furniture.smart_device.{}", d.key)) } else { d.name.clone() };
            g.text(cv, &s, ox + 10.0, oy + y + 4.0, 0xFF22_2225, false);
            let s = g.tr(if d.on { "options.on" } else { "options.off" });
            button(g, cv, at(r), &s, inside(r, local), [0xFF47_403E, 0xFF22_2225, if d.on { 0xFF37_6337 } else { 0xFF65_3938 }, 0xFF33_2E2D]);
        }
        cv.unclip(old);
    }
}

const BACK: [f32; 4] = [5.0, 3.0, 14.0, 14.0];
const ALL_ON: [f32; 4] = [5.0, 3.0, 60.0, 14.0];
const ALL_OFF: [f32; 4] = [67.0, 3.0, 60.0, 14.0];
const INFO: [f32; 4] = [182.0, 3.0, 13.0, 14.0];

/// 第 i 个电器的开关。
fn row(i: usize, scroll: f32) -> [f32; 4] {
    [144.0, 26.0 + i as f32 * 16.0 - scroll, 50.0, 13.0]
}

/// 带边框的按钮，字居中。
pub fn button(g: &mut Gui, cv: &mut Canvas, [x, y, w, h]: [f32; 4], label: &str, over: bool, [edge, back, text, hover]: [u32; 4]) {
    cv.fill(x, y, x + w, y + h, edge);
    cv.fill(x + 1.0, y + 1.0, x + w - 1.0, y + h - 1.0, if over { hover } else { back });
    let tw = g.text_width(label);
    g.text(cv, label, x + ((w - tw) / 2.0).floor() + 1.0, y + ((h - 9.0) / 2.0).floor() + 1.0, text, false);
}

/// 放大、缩小的字（不能和裁剪一起用）。
pub fn scaled(g: &mut Gui, cv: &mut Canvas, s: &str, x: f32, y: f32, k: f32, color: u32) {
    let at = glam::Vec2::new(x, y) * cv.scale;
    cv.xf = Some(glam::Affine2::from_scale_angle_translation(glam::Vec2::splat(k), 0.0, at));
    g.text(cv, s, 0.0, 0.0, color, false);
    cv.xf = None;
}
