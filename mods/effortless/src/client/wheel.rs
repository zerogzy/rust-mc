//! 建造模式轮盘（AbstractWheelScreen + EffortlessStructureScreen）：按住键出来，松开就收回去。
//! 中间一圈是 14 个模式；左边两排：替换 / 重做 / 撤销、剪贴板 / 图案 / 设置；右边是当前模式的各项选项。

use super::Strategy;
use super::app::Shared;
use super::pattern::Transformer;
use super::shape::{Feature, Features, MODES, Mode, tint};
use super::ui::{Canvas, Gui, Pen, is_shift};
use modapi::building::world;
use modapi::client::key::KeyInput;
use modapi::client::screen::{Screen, ScreenCtx, Screens};
use modapi::client::{GuiGraphics, KeyMapping};
use std::time::Instant;

/// 轮盘上要显示的现状（每帧从游戏里抄一份）。
#[derive(Clone, Debug, Default)]
pub struct View {
    pub mode: Mode,
    pub features: Features,
    pub strategy: Strategy,
    pub quick: bool,
    pub clip: bool,
    pub pattern: bool,
    pub passive: bool,
    pub transformers: Vec<Transformer>,
}

/// 点了什么（交给外面做）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Mode(Mode),
    Feature(Feature, u8),
    /// 左键换下一个策略，右键开关快速替换。
    NextStrategy,
    ToggleQuick,
    ToggleClip,
    EditClip,
    TogglePattern,
    EditPattern,
    Undo,
    Redo,
    Settings,
    /// 滚轮：上一个 / 下一个模式。
    Scroll(bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Btn {
    Replace,
    Redo,
    Undo,
    Clip,
    Pattern,
    Settings,
    Feature(Feature, u8),
}

/// 打开着的轮盘。输入都当场处理，只有点了什么要交给 [`Shared`]。
pub struct WheelScreen {
    app: Shared,
    /// 打开它的那个键（松开就收）。
    key: KeyMapping,
    screens: Screens,
    wheel: Wheel,
    last: Option<Instant>,
}

impl WheelScreen {
    /// 点一下就松开的，打开时键已经不按着了：出来就收。
    pub fn new(app: Shared, key: KeyMapping, screens: Screens, view: View) -> Self {
        let mut wheel = Wheel::new(view);
        wheel.detached = !key.is_down();
        Self { app, key, screens, wheel, last: None }
    }

    fn act(&mut self, d: Option<Do>) -> bool {
        if let Some(d) = d {
            self.app.act(d);
        }
        d.is_some()
    }
}

impl Screen for WheelScreen {
    fn id(&self) -> &str {
        "effortless:wheel"
    }
    fn init(&mut self, _: &mut ScreenCtx) {}
    fn is_pause_screen(&self) -> bool {
        false
    }
    fn render(&mut self, g: &mut dyn GuiGraphics, mx: i32, my: i32, _: f32) {
        let now = Instant::now();
        let dt = self.last.replace(now).map_or(0.0, |t| (now - t).as_secs_f64());
        if self.wheel.frame(dt) {
            self.screens.close();
            return;
        }
        self.wheel.view = self.app.lock().view();
        let pen = Pen::new(g);
        let (mut gui, mut cv) = pen.split((mx as f32, my as f32), self.wheel.shift);
        self.wheel.draw(&mut gui, &mut cv);
    }
    fn key_pressed(&mut self, k: &KeyInput, _: &mut ScreenCtx) -> bool {
        self.wheel.shift = k.mods.shift || is_shift(k.key);
        false
    }
    fn key_released(&mut self, k: &KeyInput) -> bool {
        if self.key.matches(k) {
            self.wheel.detached = true;
        }
        if is_shift(k.key) {
            self.wheel.shift = false;
        }
        false
    }
    fn mouse_clicked(&mut self, _: f64, _: f64, button: i32) -> bool {
        let d = self.wheel.click(button == 1);
        self.act(d)
    }
    fn mouse_scrolled(&mut self, _: f64, _: f64, y: f64) -> bool {
        let d = self.wheel.wheel(y as f32);
        self.act(d)
    }
}

pub struct Wheel {
    pub view: View,
    detached: bool,
    anim: f32,
    anim_scale: f32,
    scroll: f32,
    hovered_slot: Option<Mode>,
    hovered_btn: Option<Btn>,
    shift: bool,
}

const ANIM: f32 = 4.0;

const C_DEFAULT: [f32; 4] = [0.0, 0.0, 0.0, 0.42];
const C_HOVER: [f32; 4] = [0.24, 0.24, 0.24, 0.5];
const C_ACTIVE: [f32; 4] = [0.36, 0.36, 0.36, 0.64];
const C_ACTIVE_HOVER: [f32; 4] = [0.42, 0.42, 0.42, 0.64];

fn pack(c: [f32; 4]) -> u32 {
    let b = |v: f32| ((v * 255.0 + 0.5) as u32).min(255);
    b(c[3]) << 24 | b(c[0]) << 16 | b(c[1]) << 8 | b(c[2])
}

fn state_color(active: bool, hover: bool) -> u32 {
    pack(match (active, hover) {
        (true, true) => C_ACTIVE_HOVER,
        (false, true) => C_HOVER,
        (true, false) => C_ACTIVE,
        _ => C_DEFAULT,
    })
}

fn in_triangle(a: (f64, f64), b: (f64, f64), c: (f64, f64), p: (f64, f64)) -> bool {
    let ab = (a.0 - p.0) * (b.1 - p.1) - (b.0 - p.0) * (a.1 - p.1);
    let bc = (b.0 - p.0) * (c.1 - p.1) - (c.0 - p.0) * (b.1 - p.1);
    let ca = (c.0 - p.0) * (a.1 - p.1) - (a.0 - p.0) * (c.1 - p.1);
    ab.signum() == bc.signum() && bc.signum() == ca.signum()
}

impl Wheel {
    pub fn new(view: View) -> Self {
        Self { view, detached: false, anim: 0.0, anim_scale: 0.0, scroll: 0.0, hovered_slot: None, hovered_btn: None, shift: false }
    }

    fn factor(&self, t: f32) -> f32 {
        let fac = 1.0 - t.min(ANIM) / ANIM;
        if self.detached { 1.0 - (1.0 - fac) * (1.0 - fac) } else { 1.0 - fac * fac }
    }

    /// 每帧（onAnimateTick）：dt 秒。收完了返回 true（关掉）。
    pub fn frame(&mut self, dt: f64) -> bool {
        let d = (dt * 20.0) as f32 * if self.detached { -1.0 } else { 1.0 };
        self.anim = (self.anim + d).clamp(0.0, ANIM);
        self.anim_scale = (self.anim_scale + d).clamp(0.0, ANIM);
        self.detached && self.anim == 0.0
    }

    /// 鼠标点了：返回要做的事。left = 左键。
    pub fn click(&mut self, left: bool) -> Option<Do> {
        if let Some(m) = self.hovered_slot {
            self.anim_scale = 3.0;
            return Some(Do::Mode(m));
        }
        let b = self.hovered_btn?;
        self.anim_scale = 3.0;
        Some(match b {
            Btn::Replace if left => Do::NextStrategy,
            Btn::Replace => Do::ToggleQuick,
            Btn::Redo => Do::Redo,
            Btn::Undo => Do::Undo,
            Btn::Clip if left => Do::ToggleClip,
            Btn::Clip => Do::EditClip,
            Btn::Pattern if left => Do::TogglePattern,
            Btn::Pattern => Do::EditPattern,
            Btn::Settings => Do::Settings,
            Btn::Feature(f, v) => Do::Feature(f, v),
        })
    }

    /// 滚轮：攒够 2 格换一个模式。
    pub fn wheel(&mut self, amount: f32) -> Option<Do> {
        if self.scroll * amount < 0.0 {
            self.scroll = 0.0;
        }
        self.scroll += amount;
        if self.scroll > 2.0 {
            self.scroll = 0.0;
            return Some(Do::Scroll(false));
        }
        if self.scroll < -2.0 {
            self.scroll = 0.0;
            return Some(Do::Scroll(true));
        }
        None
    }

    fn left_sets() -> [[Btn; 3]; 2] {
        [[Btn::Replace, Btn::Redo, Btn::Undo], [Btn::Clip, Btn::Pattern, Btn::Settings]]
    }

    fn right_sets(&self) -> Vec<Vec<Btn>> {
        self.view.mode.features().iter().map(|&f| (0..f.names().len() as u8).map(|v| Btn::Feature(f, v)).collect()).collect()
    }

    /// (图标, 亮着没有)。
    fn btn_look(&self, b: Btn) -> (String, bool) {
        let v = &self.view;
        match b {
            Btn::Replace => (v.strategy.name().into(), v.strategy != Strategy::Disabled || v.quick),
            Btn::Redo => ("redo".into(), false),
            Btn::Undo => ("undo".into(), false),
            Btn::Clip => ((if v.clip { "clipboard_enabled" } else { "clipboard_disabled" }).into(), v.clip),
            Btn::Pattern => ((if v.pattern { "pattern_enabled" } else { "pattern_disabled" }).into(), v.pattern),
            Btn::Settings => ("settings".into(), false),
            Btn::Feature(f, i) => (f.names()[i as usize].into(), v.features.get(f) == i),
        }
    }

    /// 悬停提示的几行：分类（白）、名字（金）、说明……
    fn btn_tip(&self, g: &mut Gui, b: Btn) -> Vec<(String, u32)> {
        let v = &self.view;
        let left = g.tr("key.mouse.left");
        let right = g.tr("key.mouse.right");
        let (cat, name, tip_key, desc): (String, String, Option<String>, Vec<(String, u32)>) = match b {
            Btn::Replace => (
                format!("effortless.option.{}", if v.quick { "quick_replace" } else { "replace" }),
                format!("effortless.action.{}", v.strategy.name()),
                Some(format!("effortless.action.{}.tooltip", v.strategy.name())),
                vec![
                    (String::new(), 0xFFFFFF),
                    (g.fill("effortless.tooltip.click_to_switch_replace_strategy", &[&left]), 0x555555),
                    (g.fill("effortless.tooltip.click_to_toggle_quick_replace", &[&right]), 0x555555),
                ],
            ),
            Btn::Redo => ("effortless.option.history".into(), "effortless.action.redo".into(), None, vec![]),
            Btn::Undo => ("effortless.option.history".into(), "effortless.action.undo".into(), None, vec![]),
            Btn::Settings => ("effortless.option.misc".into(), "effortless.action.settings".into(), None, vec![]),
            Btn::Clip => {
                let n = if v.clip { "clipboard_enabled" } else { "clipboard_disabled" };
                (
                    "effortless.option.clipboard".into(),
                    format!("effortless.action.{n}"),
                    Some(format!("effortless.action.{n}.tooltip")),
                    vec![
                        (String::new(), 0xFFFFFF),
                        (g.fill("effortless.tooltip.click_to_toggle_on_off", &[&left]), 0x555555),
                        (g.fill("effortless.tooltip.click_to_edit_clipboard", &[&right]), 0x555555),
                    ],
                )
            }
            Btn::Pattern => {
                let n = if v.pattern { "pattern_enabled" } else { "pattern_disabled" };
                let mut d = Vec::new();
                if v.pattern {
                    if !v.transformers.is_empty() {
                        d.push((String::new(), 0xFFFFFF));
                    }
                    for t in &v.transformers {
                        d.push((t.title(&|k| g.tr(k)), 0xAAAAAA));
                        for l in t.lines(&|n| item_name(g, n)) {
                            d.push((format!(" {l}"), 0x555555));
                        }
                    }
                }
                d.push((String::new(), 0xFFFFFF));
                d.push((g.fill("effortless.tooltip.click_to_toggle_on_off", &[&left]), 0x555555));
                d.push((g.fill("effortless.tooltip.click_to_edit_pattern", &[&right]), 0x555555));
                ("effortless.option.pattern".into(), format!("effortless.action.{n}"), Some(format!("effortless.action.{n}.tooltip")), d)
            }
            Btn::Feature(f, i) => {
                let n = f.names()[i as usize];
                (format!("effortless.option.{}", f.category()), format!("effortless.action.{n}"), Some(format!("effortless.action.{n}.tooltip")), vec![])
            }
        };
        let mut out = vec![(g.tr(&cat), 0xFFFFFF), (g.tr(&name), 0xFFAA00)];
        out.extend(desc);
        let summary = tip_key.map(|k| g.tr(&k)).filter(|s| !s.starts_with("effortless."));
        if let Some(s) = summary {
            out.push((String::new(), 0xFFFFFF));
            let shift = g.tr("key.keyboard.left.shift");
            out.push((g.fill("effortless.tooltip.hold_for_summary", &[&shift]), 0x555555));
            if self.shift {
                out.push((String::new(), 0xFFFFFF));
                for l in g.wrap(&s, 200.0) {
                    out.push((l, 0xAAAAAA));
                }
            }
        }
        out
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let (w, h) = g.size;
        let f = self.factor(self.anim);
        let fs = self.factor(self.anim_scale);
        // 背景（renderGradientRect 0x101010）
        let a = |k: f32| ((k * f) as u32) << 24 | 0x10_1010;
        cv.gradient(0.0, 0.0, w, h, a(192.0), a(208.0));
        let (mx, my) = g.mouse;
        let (cx, cy) = ((w / 2.0) as f64, (h / 2.0) as f64);
        let (px, py) = (mx as f64 - cx, my as f64 - cy);
        cv.push_scale(w / 2.0, h / 2.0, 0.92 + (1.0 - 0.92) * fs);
        let old_alpha = cv.set_alpha(fs);
        self.hovered_slot = None;
        self.hovered_btn = None;
        // 两边的按钮
        let left: Vec<Vec<Btn>> = Self::left_sets().iter().map(|r| r.to_vec()).collect();
        let right = self.right_sets();
        for (sets, dir) in [(&left, -1.0), (&right, 1.0)] {
            let n = sets.len() as f64;
            for (row, set) in sets.iter().enumerate() {
                for (col, &b) in set.iter().enumerate() {
                    let x = (112.0 + 26.0 * col as f64) * dir;
                    let y = 26.0 * (row as f64 - (n - 1.0) / 2.0);
                    let (x1, y1, x2, y2) = (x - 11.0, y - 11.0, x + 11.0, y + 11.0);
                    let hover = x1 <= px && x2 >= px && y1 <= py && y2 >= py;
                    let (icon, active) = self.btn_look(b);
                    if hover {
                        self.hovered_btn = Some(b);
                    }
                    cv.fill((cx + x1) as i32 as f32, (cy + y1) as i32 as f32, (cx + x2) as i32 as f32, (cy + y2) as i32 as f32, state_color(active, hover));
                    cv.icon(&format!("option/{icon}"), (cx + x - 8.0).round() as f32, (cy + y - 8.0).round() as f32);
                }
            }
        }
        // 中间一圈
        let vis = 1.0f64;
        let inner = 23.04f32 as f64 + 32.0 * vis * 0.28f32 as f64;
        let outer = 48.240001916885376 + 67.0 * vis * 0.28f32 as f64;
        let cat_edge = 25.92000102996826 + 36.0 * vis * 0.28f32 as f64;
        let inner_gap = 0.02199114857512855;
        let outer_gap = inner_gap * inner / outer;
        let slots = MODES.len();
        let rad = std::f64::consts::TAU / slots.max(8) as f64;
        let mouse_rad = (py.atan2(px) + std::f64::consts::TAU) % std::f64::consts::TAU;
        let p = |a: f64, r: f64| (a.cos() * r, a.sin() * r);
        let at = |(x, y): (f64, f64)| ((cx + x) as i32 as f32, (cy + y) as i32 as f32);
        let mut label = None;
        for (i, &m) in MODES.iter().enumerate() {
            let l = (i as f64 - 0.5) * rad - std::f64::consts::FRAC_PI_2;
            let r = (i as f64 + 0.5) * rad - std::f64::consts::FRAC_PI_2;
            let (a1, a2) = (p(l + inner_gap, inner), p(r - inner_gap, inner));
            let (b1, b2) = (p(l + outer_gap, outer), p(r - outer_gap, outer));
            let in_quad = in_triangle(a1, b2, a2, (px, py)) || in_triangle(a1, b1, b2, (px, py));
            let hover = (l <= mouse_rad && mouse_rad <= r || l <= mouse_rad - std::f64::consts::TAU && mouse_rad - std::f64::consts::TAU <= r) && in_quad;
            let active = m == self.view.mode;
            if hover {
                self.hovered_slot = Some(m);
                let (x, y) = ((l.cos() + r.cos()) * 0.5, (l.sin() + r.sin()) * 0.5);
                label = Some((m, x, y));
            }
            cv.poly([at(a1), at(a2), at(b2), at(b1)], state_color(active, hover));
            let (c1, c2) = (p(l + inner_gap, cat_edge), p(r - inner_gap, cat_edge));
            cv.poly([at(a1), at(a2), at(c2), at(c1)], pack(tint(m)));
            let mid = (l.cos() + r.cos()) * 0.5;
            let mid_y = (l.sin() + r.sin()) * 0.5;
            let d = outer * 0.55 + 0.45 * inner;
            cv.icon(&format!("mode/{}", m.name()), (cx + mid * d - 8.0).round() as f32, (cy + mid_y * d - 8.0).round() as f32);
        }
        if let Some((m, x, y)) = label {
            let text = g.tr(&format!("effortless.mode.{}", m.name()));
            let tw = g.text_width(&text);
            let mut tx = (x * 84.0) as i32 as f32;
            let ty = (y * 84.0) as i32 as f32 - 4.0;
            if x <= -0.2 {
                tx -= tw;
            } else if x <= 0.2 {
                tx -= (tw / 2.0).floor();
            }
            g.text(cv, &text, cx as i32 as f32 + tx, cy as i32 as f32 + ty, 0xFFFF_FFFF, true);
        }
        cv.pop();
        cv.set_alpha(old_alpha);
        // 被动模式的字（右下角，右对齐）
        if self.view.passive {
            let t = g.tr("effortless.option.passive_mode");
            let tw = g.text_width(&t);
            g.text(cv, &t, w - 10.0 - tw, h - 18.0, 0xFFFF_FFFF, true);
        }
        if let Some(b) = self.hovered_btn {
            let lines = self.btn_tip(g, b);
            g.tooltip(&lines);
        }
    }
}

fn item_name(g: &Gui, name: &str) -> String {
    world::blocks::reg().item(name).map_or_else(|| name.to_string(), |id| g.item_name(id))
}
