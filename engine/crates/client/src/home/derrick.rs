//! 沉浸原油钻井架的界面（IPContainerScreen_Derrick + StatusConsole）和管道布置（IPContainerScreen_DerrickSettingsScreen + PipeConfig）。
//! 部件贴图 ip/gui/sprites/parts（128×128，TexCoords）。

use glam::IVec3;
use sim::place::Edits;
use sim::tech::fluid::Tank;
use sim::tech::petroleum::{self as pe, GRID, PIPE_NORMAL, PIPE_PERFORATED, PIPE_PERFORATED_FIXED};
use world::blocks::reg;

use super::inside;
use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use crate::gui::screen::{SlotRef, tooltip};

const WHITE: u32 = 0xFFFF_FFFF;
const GRAY: u32 = 0xFFAA_AAAA;
/// IPClientConfig：控制台文字、管子颜色（默认值）。
const TEXT_NORMAL: u32 = 0xFFFF_9900;
const TEXT_ERROR: u32 = 0xFFEF_0000;
const PIPE_COLORS: [u32; 3] = [0xA5A5A5, 0x54FF54, 0xFF515A];
const SCALE: f32 = 2.0;
/// 配置按钮 (8,61) 50×20；布置界面三个按钮（宽 158、高 176：79−65 / 79−20 / 79+25，176−25）。
const CFG_BTN: [f32; 4] = [8.0, 61.0, 50.0, 20.0];
const SET_BTNS: [(&str, f32); 3] = [("set", 14.0), ("reset", 59.0), ("close", 104.0)];

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
}

/// 布置界面。
struct Settings {
    grid: Vec<u8>,
    /// 空格子底下的地面颜色（updateTexture 的 EMPTY 分支，打开时算一次）。
    ground: Vec<u32>,
    ready: bool,
}

pub struct DerrickGui {
    pos: IVec3,
    tank: Tank,
    energy: i64,
    flags: i32,
    /// 油井：（已钻、最长、剩的管子、y）。
    well: Option<(i32, i32, i32, i32)>,
    slot_empty: bool,
    stored: Vec<i32>,
    settings: Option<Settings>,
    mouse: [f32; 2],
}

fn parts(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, [u, v, w, h]: [f32; 4]) {
    if let Some(r) = g.tex("ip/gui/sprites/parts") {
        cv.blit_sub(r, x, y, w, h, u, v, w, h, WHITE);
    }
}

impl DerrickGui {
    pub fn new(pos: IVec3) -> Self {
        Self { pos, tank: Tank::default(), energy: 0, flags: 0, well: None, slot_empty: true, stored: Vec::new(), settings: None, mouse: [-1.0; 2] }
    }

    pub fn layout(&self) -> (f32, f32, Vec<(SlotRef, f32, f32)>, [f32; 2]) {
        if self.settings.is_some() {
            return (158.0, 176.0, vec![], [-4000.0, -4000.0]);
        }
        (200.0, 172.0, vec![(SlotRef::Box(0), 37.0, 27.0)], [20.0, 90.0])
    }

    pub fn sync(&mut self, e: &Edits) {
        let m = self.pos;
        let be = e.lv.entities.get(&m);
        let t = be.and_then(|b| b.tech.as_ref());
        self.tank = t.and_then(|t| t.tanks.first().copied()).unwrap_or_default();
        self.energy = t.map_or(0, |t| t.energy);
        self.flags = t.map_or(0, |t| t.v[1]);
        self.stored = t.map_or_else(Vec::new, |t| t.ext.clone());
        self.slot_empty = be.is_none_or(|b| b.items.first().is_none_or(|s| s.is_none()));
        let cached = t.map_or(0, |t| t.v[4]);
        let wp = (cached > 0).then(|| IVec3::new(m.x, cached - 1, m.z)).filter(|&q| reg().block(e.get(q)).name == "well");
        self.well = wp.map(|q| {
            let w = e.well_load(q);
            (w.len, w.max_len(), w.pipes, q.y)
        });
        if let Some(s) = &mut self.settings
            && !s.ready
        {
            s.ground = ground(e, m);
            s.ready = true;
        }
    }

    pub fn hover(&mut self, x: f32, y: f32) {
        self.mouse = [x, y];
    }

    fn cfg_active(&self) -> bool {
        self.well.is_none_or(|w| w.0 <= 0)
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        if self.settings.is_some() {
            return self.draw_settings(g, cv, l, t);
        }
        if let Some(bg) = g.tex("ip/gui/derrick") {
            cv.blit_sub(bg, l, t, 200.0, 172.0, 0.0, 0.0, 200.0, 172.0, WHITE);
        }
        // FluidDisplay (8,8)：底 (0,0,20,51)、液体 (10,10,16,47)、刻度 (20,0,20,51)
        parts(g, cv, l + 8.0, t + 8.0, [0.0, 0.0, 20.0, 51.0]);
        if self.tank.amount > 0 {
            let h = (47.0 * (self.tank.amount as f32 / pe::DERRICK_TANK as f32)) as i32 as f32;
            super::ie::draw_fluid(g, cv, self.tank.fluid, l + 10.0, t + 10.0 + 47.0 - h, 16.0, h);
        }
        parts(g, cv, l + 8.0, t + 8.0, [20.0, 0.0, 20.0, 51.0]);
        // PipeItemSlot (36,26)
        parts(g, cv, l + 36.0, t + 26.0, [60.0, 18.0, 18.0, 18.0]);
        // EnergyDisplay.Normal (181,31)：底 (78,1,11,50)、条 (89,3,7,46)
        parts(g, cv, l + 181.0, t + 31.0, [78.0, 1.0, 11.0, 50.0]);
        let f = self.energy as f32 / pe::ENERGY as f32;
        if f > 0.0 {
            let cut = (46.0 * (1.0 - f)) as i32 as f32;
            parts(g, cv, l + 183.0, t + 33.0 + cut, [89.0, 3.0 + cut, 7.0, 46.0 - cut]);
        }
        self.draw_console(g, cv, l + 60.0, t + 8.0);
        // 配置按钮（打了井就灰掉：set_in_stone）
        let [bx, by, bw, bh] = CFG_BTN;
        if self.cfg_active() {
            g.button(cv, &g.tr("gui.immersivepetroleum.derrick.msg.config"), [l + bx, t + by, bw, bh]);
        } else {
            if let Some(r) = g.sprite("widget/button_disabled") {
                cv.nine_slice(r, l + bx, t + by, bw, bh, [3.0; 4], WHITE, false);
            }
            let s = g.tr("gui.immersivepetroleum.derrick.msg.config");
            let tw = g.text_width(&s);
            g.text(cv, &s, l + bx + ((bw - tw) / 2.0).floor(), t + by + 6.0, 0xFFA0_A0A0, true);
        }
    }

    /// StatusConsole：7 行，后加的在上面（Console.add 往上挤、forEachLine 倒着排）。
    fn console_lines(&self, g: &mut Gui) -> Vec<Option<(Align, String, u32)>> {
        type Line = Option<(Align, String, u32)>;
        let mut lines: Vec<Line> = vec![None; 7];
        fn add(lines: &mut Vec<Line>, l: Line) {
            lines.remove(0);
            lines.push(l);
        }
        fn multiline(lines: &mut Vec<Line>, s: String, c: u32) {
            let parts: Vec<&str> = s.split("<br>").collect();
            for p in parts.iter().take(7).rev() {
                add(lines, Some((Align::Center, p.chars().take(25).collect(), c)));
            }
            add(lines, None);
        }
        let l = &mut lines;
        if self.pos.y < pe::SEA_LEVEL {
            multiline(l, g.tr("gui.immersivepetroleum.derrick.msg.water_table"), TEXT_ERROR);
        } else if self.flags & 4 != 0 {
            add(l, Some((Align::Left, g.tr("gui.immersivepetroleum.derrick.msg.disabled"), TEXT_ERROR)));
        } else if let Some((len, max, pipes, wy)) = self.well {
            if len < max {
                if self.flags & 1 != 0 {
                    let pct = format!("({}%)", (100.0 * len as f32 / max as f32) as i32);
                    add(l, Some((Align::Center, g.fill("gui.immersivepetroleum.derrick.msg.drilling", &[&pct]), TEXT_NORMAL)));
                } else {
                    if pipes <= 0 && self.slot_empty {
                        add(l, Some((Align::Left, g.tr("gui.immersivepetroleum.derrick.msg.out_of_pipes"), TEXT_NORMAL)));
                    }
                    if self.energy < pe::DERRICK_CONSUMPTION as i64 {
                        add(l, Some((Align::Left, g.tr("gui.immersivepetroleum.derrick.msg.not_enough_power"), TEXT_NORMAL)));
                    }
                    if self.tank.amount <= 0 {
                        let real = (self.pos.y - 1) - wy;
                        let concrete = pe::REQUIRED_CONCRETE * (real - len);
                        let (fl, need) = if concrete > 0 { ("immersiveengineering:concrete", concrete) } else { ("minecraft:water", pe::REQUIRED_WATER * (max - len)) };
                        if need > 0 {
                            add(l, Some((Align::Left, g.fill("gui.immersivepetroleum.derrick.msg.missing", &[&format!("{}mB", grouped(need))]), TEXT_NORMAL)));
                            let name = super::ie::fluid_title(g, sim::tech::fluid::fluid(fl));
                            add(l, Some((Align::Left, name, TEXT_NORMAL)));
                        }
                    }
                }
            } else if self.flags & 2 != 0 {
                multiline(l, g.tr("gui.immersivepetroleum.derrick.msg.safety_valve"), TEXT_ERROR);
            } else {
                multiline(l, g.tr("gui.immersivepetroleum.derrick.msg.completed"), TEXT_NORMAL);
            }
        }
        lines
    }

    fn draw_console(&self, g: &mut Gui, cv: &mut Canvas, x0: f32, y0: f32) {
        let (w, h) = (120.0, 73.0);
        if let Some(r) = g.tex("ip/gui/sprites/text_box") {
            cv.nine_slice(r, x0, y0, w, h, [1.0; 4], WHITE, false);
        }
        let lines = self.console_lines(g);
        let n = lines.len();
        for (i, l) in lines.into_iter().enumerate() {
            let Some((align, s, c)) = l else { continue };
            let line = (n - i - 1) as f32;
            let sw = g.text_width(&s);
            let x = match align {
                Align::Left => x0 + 3.0,
                Align::Center => ((x0 + x0 + w) / 2.0 - sw / 2.0).trunc(),
            };
            let y = y0 + 3.0 + 10.0 * line;
            // 不是 old_school：八个方向描黑边
            for j in -1..=1 {
                for i in -1..=1 {
                    if i != 0 || j != 0 {
                        g.text(cv, &s, x + i as f32, y + j as f32, 0xFF00_0000, false);
                    }
                }
            }
            g.text(cv, &s, x, y, c, false);
        }
    }

    pub fn tooltip(&self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32, (mx, my): (f32, f32)) -> bool {
        let at = [mx - l, my - t];
        let mut v: Vec<(String, u32)> = Vec::new();
        if let Some(s) = &self.settings {
            return self.settings_tooltip(s, g, cv, at, (mx, my));
        }
        if inside([10.0, 10.0, 16.0, 47.0], at) {
            v.push((format!("§b{}", g.tr("gui.immersivepetroleum.tank.input")), WHITE));
            if self.tank.amount <= 0 {
                v.push((g.tr("gui.immersivepetroleum.empty"), WHITE));
            } else {
                v.push((super::ie::fluid_title(g, self.tank.fluid), WHITE));
            }
            v.push((format!("{}/{} mB", self.tank.amount, pe::DERRICK_TANK), GRAY));
        } else if inside([181.0, 31.0, 11.0, 50.0], at) {
            v.push((format!("{}/{} IF", self.energy, pe::ENERGY), WHITE));
        } else if inside([60.0, 8.0, 120.0, 73.0], at) {
            v.push((g.tr("gui.immersivepetroleum.derrick.status_console.desc"), GRAY));
        } else if !self.cfg_active() && inside(CFG_BTN, at) {
            v.push((g.tr("gui.immersivepetroleum.derrick.msg.set_in_stone"), WHITE));
        }
        if v.is_empty() {
            return false;
        }
        tooltip(g, cv, &v, mx, my, false);
        true
    }

    pub fn click(&mut self, x: f32, y: f32, out: &mut Vec<super::Do>) -> bool {
        let at = [x, y];
        if let Some(s) = &mut self.settings {
            if inside([10.0, 10.0, 138.0, 138.0], at) {
                let gx = ((x - 10.0) / SCALE) as i32;
                let gy = ((y - 10.0) / SCALE) as i32;
                grid_click(&mut s.grid, gx, gy);
                return true;
            }
            for (name, bx) in SET_BTNS {
                if inside([bx, 151.0, 40.0, 20.0], at) {
                        match name {
                        "set" => {
                            let cells: Vec<(i32, u8)> = s.grid.iter().enumerate().filter(|c| *c.1 > 0).map(|(i, &t)| (i as i32, t)).collect();
                            out.push(super::Do::DerrickGrid(self.pos, cells));
                        }
                        "reset" => s.grid = load_grid(&self.stored),
                        _ => self.settings = None,
                    }
                    return true;
                }
            }
            return true;
        }
        if self.cfg_active() && inside(CFG_BTN, at) {
            self.settings = Some(Settings { grid: load_grid(&self.stored), ground: Vec::new(), ready: false });
            return true;
        }
        false
    }

    fn draw_settings(&mut self, g: &mut Gui, cv: &mut Canvas, l: f32, t: f32) {
        if let Some(bg) = g.tex("ip/gui/derrick_settings") {
            cv.blit_sub(bg, l, t, 158.0, 176.0, 0.0, 0.0, 158.0, 176.0, WHITE);
        }
        let s = self.settings.as_ref().unwrap();
        let (x0, y0) = (l + 10.0, t + 10.0);
        for gy in 0..GRID {
            for gx in 0..GRID {
                let i = (gy * GRID + gx) as usize;
                let c = match s.grid[i] {
                    0 => s.ground.get(i).copied().unwrap_or(0),
                    k => PIPE_COLORS[(k - 1) as usize],
                };
                let (x, y) = (x0 + gx as f32 * SCALE, y0 + gy as f32 * SCALE);
                cv.fill(x, y, x + SCALE, y + SCALE, 0xFF00_0000 | c);
            }
        }
        // 鼠标所在的格子提亮
        let at = [self.mouse[0] - l, self.mouse[1] - t];
        if inside([10.0, 10.0, 138.0, 138.0], at) {
            let (gx, gy) = (((at[0] - 10.0) / SCALE) as i32, ((at[1] - 10.0) / SCALE) as i32);
            let (x, y) = (x0 + gx as f32 * SCALE, y0 + gy as f32 * SCALE);
            cv.fill(x, y, x + SCALE, y + SCALE, 0x7FFF_FFFF);
        }
        for (name, bx) in SET_BTNS {
            g.button(cv, &g.tr(&format!("gui.immersivepetroleum.derrick.settings.button.{name}")), [l + bx, t + 151.0, 40.0, 20.0]);
        }
    }

    fn settings_tooltip(&self, s: &Settings, g: &mut Gui, cv: &mut Canvas, at: [f32; 2], (mx, my): (f32, f32)) -> bool {
        let mut v: Vec<(String, u32)> = Vec::new();
        for (name, bx) in SET_BTNS {
            if inside([bx, 151.0, 40.0, 20.0], at) {
                v.push((g.tr(&format!("gui.immersivepetroleum.derrick.settings.button.{name}.desc")), WHITE));
            }
        }
        if inside([10.0, 10.0, 138.0, 138.0], at) {
            let (x, y) = (((at[0] - 10.0) / SCALE) as i32, ((at[1] - 10.0) / SCALE) as i32);
            let (px, py) = (x - GRID / 2, y - GRID / 2);
            if (-2..=2).contains(&px) && (-2..=2).contains(&py) {
                v.push((g.tr("gui.immersivepetroleum.derrick.settings.derrickishere"), WHITE));
            } else {
                let mut d = String::new();
                if py < 0 {
                    d += &g.tr("gui.immersivepetroleum.dirs.north");
                } else if py > 0 {
                    d += &g.tr("gui.immersivepetroleum.dirs.south");
                }
                if px != 0 {
                    if py != 0 {
                        d += "-";
                    }
                    d += &g.tr(if px < 0 { "gui.immersivepetroleum.dirs.west" } else { "gui.immersivepetroleum.dirs.east" });
                }
                v.push((format!("§n{d}"), WHITE));
            }
            // 原版用的是界面那格在多方块里的位置（原点 = 0,0）
            v.push((format!("X: {} §7({})", px, px), WHITE));
            v.push((format!("Z: {} §7({})", py, py), WHITE));
            let k = match s.grid.get((y * GRID + x) as usize).copied().unwrap_or(0) {
                PIPE_NORMAL => "normal",
                PIPE_PERFORATED => "perforated",
                PIPE_PERFORATED_FIXED => "perforated_fixed",
                _ => "",
            };
            if !k.is_empty() {
                v.push((g.tr(&format!("gui.immersivepetroleum.derrick.settings.pipe.{k}")), WHITE));
            }
        }
        if v.is_empty() {
            return false;
        }
        tooltip(g, cv, &v, mx, my, false);
        true
    }
}

/// DecimalFormat("#,###.##")。
fn grouped(n: i32) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn load_grid(ext: &[i32]) -> Vec<u8> {
    let mut g = vec![0u8; (GRID * GRID) as usize];
    for &e in ext {
        if let Some(c) = g.get_mut((e >> 2) as usize) {
            *c = (e & 3) as u8;
        }
    }
    g
}

/// PipeConfig.onGridClick：点到管子在普通 / 打孔之间换（打孔最多 2 个）；点空地 = 清掉，从中心画一条直线过去，两头是固定的打孔管。
fn grid_click(grid: &mut [u8], x: i32, y: i32) {
    let get = |g: &[u8], x: i32, y: i32| g.get((y * GRID + x) as usize).copied().unwrap_or(0);
    let ty = get(grid, x, y);
    if ty == PIPE_NORMAL || ty == PIPE_PERFORATED {
        let perforated = grid.iter().filter(|&&c| c == PIPE_PERFORATED).count();
        let v = if ty == PIPE_NORMAL && perforated < 2 { PIPE_PERFORATED } else { PIPE_NORMAL };
        if let Some(c) = grid.get_mut((y * GRID + x) as usize) {
            *c = v;
        }
        return;
    }
    grid.iter_mut().for_each(|c| *c = 0);
    let cl = |v: i32| v.clamp(0, GRID - 1);
    let (xa, ya, xb, yb) = (cl(GRID / 2), cl(GRID / 2), cl(x), cl(y));
    let (dx, dy) = (xb - xa, yb - ya);
    let len = dx.abs().max(dy.abs());
    let (tx, ty) = (dx as f32 / len as f32, dy as f32 / len as f32);
    let (mut fx, mut fy) = (xa as f32, ya as f32);
    let (mut lx, mut ly) = (-1, -1);
    for _ in 1..=len {
        // Math.round
        let (cx, cy) = ((fx + 0.5).floor() as i32, (fy + 0.5).floor() as i32);
        if !(lx == cx && ly == cy) {
            if let Some(c) = grid.get_mut((cy * GRID + cx) as usize) {
                *c = PIPE_NORMAL;
            }
            (lx, ly) = (cx, cy);
        }
        fx += tx;
        fy += ty;
    }
    grid[((GRID / 2) * GRID + GRID / 2) as usize] = PIPE_PERFORATED_FIXED;
    grid[(cl(y) * GRID + cl(x)) as usize] = PIPE_PERFORATED_FIXED;
}

/// updateTexture 的空格子：中间 5×5 黑；别处是地面最高那格（MOTION_BLOCKING）的地图色，单双格深浅、每 1/4 一条暗线。
fn ground(e: &Edits, m: IVec3) -> Vec<u32> {
    let mut out = vec![0u32; (GRID * GRID) as usize];
    let c = GRID / 2;
    let (x4, y4) = (GRID / 4, GRID / 4);
    let mut a = 0;
    for gy in 0..GRID {
        for gx in 0..GRID {
            let i = (gy * GRID + gx) as usize;
            if !((gx >= c - 2 && gx <= c + 2) && (gy >= c - 2 && gy <= c + 2)) {
                let (wx, wz) = (m.x + gx - GRID / 2, m.z + gy - GRID / 2);
                let mut y = (m.y + 128).min(world::WORLD_HEIGHT - 1);
                let mut id = world::AIR;
                while y > 0 {
                    let s = e.get(IVec3::new(wx, y, wz));
                    if s != world::AIR && (!reg().collision(s).is_empty() || reg().state(s).fluid != 0) {
                        id = s;
                        break;
                    }
                    y -= 1;
                }
                let [r, g, b] = sim::map::base_rgb(id);
                let mut f = if a % 2 == 0 { 0.55 } else { 0.60 };
                if gx % x4 == 0 || gy % y4 == 0 {
                    f -= 0.15;
                }
                let k = |v: u8| (v as f32 * f) as u32;
                out[i] = k(r) << 16 | k(g) << 8 | k(b);
            }
            a += 1;
        }
    }
    out
}
