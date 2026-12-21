//! 沉浸原油的投影仪：选择界面（ProjectorScreen）、世界里的投影（ProjectorItem.ClientRenderHandler）、
//! 潜行滚轮转向和 M 键镜像（ClientInputHandler）、提示文字（appendHoverText）。

use std::cell::RefCell;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use glam::{DVec3, IVec3, Mat4, Vec3};
use sim::tech::projector::{self, Settings, Structure};
use winit::keyboard::KeyCode;

use crate::blockitem::Verts;
use crate::gui::Gui;
use crate::gui::atlas::Rect;
use crate::gui::canvas::Canvas;
use crate::gui::menu::edit::{Edit, Reply};
use crate::gui::screen::tooltip;
use crate::guns::ui::{In, Out};
use crate::inventory::{Inventory, Stack};

const TEX: &str = "ip/gui/projector";
const X_SIZE: f32 = 256.0;
const Y_SIZE: f32 = 166.0;
/// GuiReactiveList(guiLeft + 15, guiTop + 29, 89, 127)，四边各空 1。
const LIST: [f32; 4] = [15.0, 29.0, 89.0, 127.0];
const PAD: f32 = 1.0;
const PER_PAGE: usize = ((127.0 - 2.0 * PAD) / 9.0) as usize;

/// 名字（getDisplayName().getString()）。
pub fn title(g: &Gui, s: &Structure) -> String {
    s.titles.iter().map(|&b| g.item_name(b)).collect::<Vec<_>>().join(", ")
}

/// UnionMBManualData / BasicClientProperties：成形后的样子。
fn formed(s: &Structure) -> Vec<(String, IVec3, f32)> {
    if s.name == "excavator_demo" {
        vec![("excavator".into(), IVec3::new(0, 2, 3), 0.0), ("bucket_wheel".into(), IVec3::new(1, 0, 7), 90.0)]
    } else {
        vec![(s.name.clone(), IVec3::ZERO, 0.0)]
    }
}

fn half(s: &Structure) -> f32 {
    (s.scale * s.size.as_vec3().length() / 2.0).ceil() + 1.0
}

thread_local! {
    /// 预览图在图集里的位置（按最大的多方块分一块，所有投影仪界面共用）：(界面缩放, 边长, 位置)。
    static PREVIEW: RefCell<Option<(u32, u32, Rect)>> = const { RefCell::new(None) };
}

pub struct ProjectorPage {
    /// 拿在副手。
    off: bool,
    settings: Settings,
    search: Edit,
    focused: bool,
    offset: usize,
    target: Option<usize>,
    hover: u32,
    /// 上面那条名字滑出来（0..20）。
    mv: f32,
    last: Instant,
    /// 搜索框（打字时输入法框放这）。
    field: [f32; 4],
}

impl ProjectorPage {
    pub fn new(off: bool, s: Stack) -> Self {
        let settings = Settings::of(s.tag);
        let mv = if settings.structure().is_some() { 20.0 } else { 0.0 };
        let mut search = Edit::new("", 50);
        search.color = 0xFFFF_FFFF;
        Self { off, settings, search, focused: false, offset: 0, target: None, hover: 0, mv, last: Instant::now(), field: [0.0; 4] }
    }

    fn origin(g: &Gui) -> (f32, f32) {
        let (sw, sh) = (g.size.0.floor(), g.size.1.floor());
        (((sw - X_SIZE) / 2.0).trunc(), ((sh - Y_SIZE) / 2.0).trunc())
    }

    /// 列表：名字里有搜索的字，按名字排（不分大小写）。
    fn entries(&self, g: &Gui) -> Vec<(&'static Structure, String)> {
        let q = self.search.text().to_lowercase();
        let mut v: Vec<(&'static Structure, String)> = projector::structures().iter().map(|s| (s, title(g, s))).filter(|(_, n)| n.to_lowercase().contains(&q)).collect();
        v.sort_by_key(|a| a.1.to_lowercase());
        v
    }

    pub fn typing(&self) -> Option<[f32; 4]> {
        Some(self.field)
    }

    fn buttons(l: f32, t: f32) -> [(f32, f32, f32); 5] {
        // (x, y, 图标 u)：确认、取消、镜像、逆时针、顺时针
        [(l + 115.0, t + 10.0, 0.0), (l + 115.0, t + 34.0, 10.0), (l + 115.0, t + 58.0, 20.0), (l + 115.0, t + 106.0, 30.0), (l + 115.0, t + 130.0, 40.0)]
    }

    pub fn input(&mut self, g: &mut Gui, inv: &mut Inventory, e: In, paste: &mut dyn FnMut() -> Option<String>, out: &mut Vec<Out>) {
        let (l, t) = Self::origin(g);
        let (mx, my) = (g.mouse.0, g.mouse.1);
        match e {
            In::Down(0, _) => {
                let f = [l + 25.0, t + 13.0];
                self.focused = mx >= f[0] && mx < f[0] + 60.0 && my >= f[1] && my < f[1] + 14.0;
                if self.focused {
                    self.search.focus();
                }
                for (i, (x, y, _)) in Self::buttons(l, t).into_iter().enumerate() {
                    if mx >= x && mx < x + 10.0 && my >= y && my < y + 10.0 {
                        out.push(Out::Sound("ui.button.click"));
                        match i {
                            0 => {
                                self.settings.mode = 1;
                                if let Some(s) = *inv.hand(self.off) {
                                    *inv.hand(self.off) = Some(Stack { tag: self.settings.tag(), ..s });
                                }
                                out.push(Out::Close);
                                out.push(Out::Say(self.settings.mode_key()));
                            }
                            1 => out.push(Out::Close),
                            2 => self.settings.mirror = !self.settings.mirror,
                            3 => self.settings.rotate_ccw(),
                            _ => self.settings.rotate_cw(),
                        }
                        return;
                    }
                }
                // GuiReactiveList.mouseClicked → listaction
                let (x, y) = (l + LIST[0], t + LIST[1]);
                if mx >= x && mx < x + LIST[2] && my >= y && my < y + LIST[3] {
                    out.push(Out::Sound("ui.button.click"));
                    let list = self.entries(g);
                    let mmy = my - y;
                    let sel = (0..PER_PAGE.min(list.len())).find(|&i| mmy >= i as f32 * 9.0 && mmy < (i + 1) as f32 * 9.0).map(|i| self.offset + i);
                    if let Some((s, _)) = sel.and_then(|i| list.get(i)) {
                        self.settings.mb = Some(s.name.clone());
                    }
                }
            }
            In::Wheel(d) => {
                let max = self.entries(g).len().saturating_sub(PER_PAGE);
                if d < 0.0 && self.offset < max {
                    self.offset += 1;
                } else if d > 0.0 && self.offset > 0 {
                    self.offset -= 1;
                }
            }
            In::Key(code, text, shift, ctrl) => {
                if code == KeyCode::Escape {
                    out.push(Out::Close);
                    return;
                }
                // SearchField.charTyped：打字就先拿到焦点
                if text.is_some_and(|s| s.chars().any(|c| !c.is_control())) && !ctrl {
                    self.focused = true;
                }
                if self.focused {
                    match self.search.key(code, text, shift, ctrl, paste) {
                        Reply::Copy(t) => out.push(Out::Copy(t)),
                        Reply::Cut(t) => out.push(Out::Copy(t)),
                        _ => {}
                    }
                }
            }
            In::Commit(s) => {
                self.focused = true;
                self.search.insert(s);
                self.search.preedit.clear();
            }
            In::Preedit(s) => self.search.preedit = s.into(),
            _ => {}
        }
    }

    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas) {
        let (l, t) = Self::origin(g);
        self.field = [l + 25.0, t + 13.0, 60.0, 14.0];
        let (mx, my) = (g.mouse.0.floor(), g.mouse.1.floor());
        let dt = self.last.elapsed().as_secs_f32();
        self.last = Instant::now();
        let Some(tex) = g.tex(TEX) else { return };
        let blit = |cv: &mut Canvas, x: f32, y: f32, u: f32, v: f32, w: f32, h: f32| cv.blit_sub(tex, x, y, w, h, u, v, w, h, 0xFFFF_FFFF);
        let mb = self.settings.structure();
        // renderBackground：选了多方块，上面滑出一条名字
        if let Some(s) = mb {
            let x = l + 28.0;
            let y = t - (15.0 * (self.mv / 20.0)).trunc();
            if self.mv < 20.0 {
                self.mv = (self.mv + 0.5 * dt * 20.0).min(20.0);
            }
            blit(cv, x, y, 0.0, 166.0, 200.0, 13.0);
            let name = title(g, s);
            let w = g.text_width(&name).trunc();
            g.text(cv, &name, x + 100.0 - (w / 2.0).trunc(), y + 3.0, 0xFF3F_3F3F, false);
        }
        blit(cv, l, t, 0.0, 0.0, X_SIZE, Y_SIZE);
        // 搜索框（不带边框：字就在 (x, y)）
        self.search.draw_bare(g, cv, [l + 25.0 - 4.0, t + 13.0, 68.0, 8.0], self.focused, "");
        // 按钮：指着先铺一层淡蓝，再画图标；镜像按钮镜像时换下面那个
        for (i, (x, y, u)) in Self::buttons(l, t).into_iter().enumerate() {
            if mx >= x && mx < x + 10.0 && my >= y && my < y + 10.0 {
                cv.fill(x, y + 1.0, x + 10.0, y + 9.0, 0xAF7F_7FFF);
            }
            let v = if i == 2 && self.settings.mirror { 189.0 } else { 179.0 };
            blit(cv, x, y, u, v, 10.0, 10.0);
        }
        self.draw_list(g, cv, l + LIST[0], t + LIST[1], mx, my);
        // renderDirectionDisplay
        let (x, y) = (l + 115.0, t + 82.0);
        let dir = self.settings.dir_name();
        let letter = dir[..1].to_uppercase();
        let w = g.text_width(&letter);
        g.text(cv, &letter, x + 5.0 - (w / 2.0).trunc(), y + 1.0, 0xFFFF_FFFF, true);
        // 预览：转着的成形多方块
        if let Some(s) = mb {
            self.preview(g, cv, s, l, t);
        }
        if mx > x && mx < x + 10.0 && my > y && my < y + 10.0 {
            let tip = g.tr(&format!("desc.immersivepetroleum.info.projector.rotated.{dir}"));
            tooltip(g, cv, &[(tip, 0xFFFF_FFFF)], mx, my, false);
        }
    }

    /// GuiReactiveList.renderWidget（字黑色、指着 0x7F7FFF、不带影子）。
    fn draw_list(&mut self, g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, mx: f32, my: f32) {
        let list = self.entries(g);
        let (w, h) = (LIST[2], LIST[3]);
        let slider = PER_PAGE < list.len();
        let max = list.len().saturating_sub(PER_PAGE);
        self.offset = if slider { self.offset.min(max) } else { 0 };
        if slider {
            let sp = |g: &mut Gui, cv: &mut Canvas, n: &str, x: f32, y: f32, w: f32, h: f32| {
                if let Some(s) = g.tex(&format!("ie/gui/sprites/slider_vertical/{n}")) {
                    cv.blit_sub(s, x, y, w, h, 0.0, 0.0, w, h, 0xFFFF_FFFF);
                }
            };
            let sx = x + w - 6.0;
            sp(g, cv, "top", sx, y, 6.0, 4.0);
            sp(g, cv, "bottom", sx, y + h - 4.0, 6.0, 4.0);
            let mut i = 0.0;
            while i < h - 8.0 {
                sp(g, cv, "center", sx, y + 4.0 + i, 6.0, 2.0);
                i += 2.0;
            }
            let size = (h - max as f32 * 9.0).max(6.0);
            let shift = (h - size) / max as f32 * self.offset as f32;
            sp(g, cv, "button_top", x + w - 5.0, (y + shift + 1.0).trunc(), 4.0, 2.0);
            sp(g, cv, "button_bottom", x + w - 5.0, (y + shift + size - 4.0).trunc(), 4.0, 3.0);
            for k in 0..(size as i32 - 7).max(0) {
                sp(g, cv, "button_center", x + w - 5.0, (y + shift + 3.0 + k as f32).trunc(), 4.0, 1.0);
            }
        }
        let over = mx >= x && mx < x + w && my >= y && my < y + h;
        let sw = w - 2.0 * PAD - if slider { 6.0 } else { 0.0 };
        let mmy = my - y;
        let mut has = false;
        for i in 0..PER_PAGE.min(list.len()) {
            let mut j = self.offset + i;
            let hov = over && mmy >= i as f32 * 9.0 && mmy < (i + 1) as f32 * 9.0;
            if hov {
                has = true;
                if self.target != Some(j) {
                    self.target = Some(j);
                    self.hover = 0;
                } else {
                    self.hover += 1;
                }
            }
            j = j.min(list.len() - 1);
            let mut s = list[j].1.clone();
            if g.text_width(&s) > sw {
                if hov && self.hover > 20 {
                    let c: Vec<char> = s.chars().collect();
                    let o = (self.hover / 10) as usize % c.len();
                    s = c[o..].iter().collect::<String>() + " " + &c[..o].iter().collect::<String>();
                }
                while !s.is_empty() && g.text_width(&s) > sw {
                    s.pop();
                }
            }
            g.text(cv, &s, x + PAD, y + PAD + 9.0 * i as f32, if hov { 0xFF7F_7FFF } else { 0xFF00_0000 }, false);
        }
        if !has {
            self.target = None;
            self.hover = 0;
        }
    }

    /// translate(guiLeft + 190, guiTop + 80) · scale(s, −s) · rotX 25° · rotY(45° − 每 20 毫秒 1°) · 居中。
    fn preview(&mut self, g: &mut Gui, cv: &mut Canvas, s: &Structure, l: f32, t: f32) {
        let k = g.scale;
        let big = projector::structures().iter().map(half).fold(0.0f32, f32::max);
        let side = (big * 2.0 * k as f32).ceil() as u32;
        let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let deg = 45.0 - ((millis / 20) % 360) as f32 - (millis % 20) as f32 / 20.0;
        let root = Mat4::from_scale(Vec3::new(k as f32, k as f32, 1.0))
            * Mat4::from_translation(Vec3::new(big, big, 0.0))
            * Mat4::from_scale(Vec3::new(s.scale, -s.scale, 1.0))
            * Mat4::from_rotation_x(25f32.to_radians())
            * Mat4::from_rotation_y(deg.to_radians())
            * Mat4::from_translation(s.size.as_vec3() / -2.0);
        let px = crate::manual::raster_formed(g, side, root, &formed(s));
        let r = PREVIEW.with(|p| {
            let mut p = p.borrow_mut();
            match *p {
                Some((kk, sd, r)) if kk == k && sd == side => {
                    g.atlas.update(r, px);
                    r
                }
                _ => {
                    let r = g.atlas.add_raw(side, side, px);
                    *p = Some((k, side, r));
                    r
                }
            }
        });
        cv.blit(r, l + 190.0 - big, t + 80.0 - big, big * 2.0, big * 2.0);
    }
}

// ---------------- 世界里的投影 ----------------

/// ClientRenderHandler.renderSchematic：快捷栏和副手上每个选了多方块的投影仪都画；
/// 手里那个还没放下的跟着准星（target = 准星对着的方块和面）。
#[allow(clippy::too_many_arguments)]
pub fn emit(out: &mut Verts, inv: &Inventory, get: &dyn Fn(IVec3) -> world::BlockId, target: Option<(IVec3, usize)>, yaw: f32, cam: DVec3, time: f32, rng: &mut dyn FnMut() -> f32) {
    let held_block = inv.selected_stack().map(|s| s.id);
    let slots: Vec<(Stack, bool)> = (0..9).filter_map(|i| inv.items[i].map(|s| (s, i == inv.selected))).chain(inv.offhand.map(|s| (s, true))).collect();
    for (s, moving) in slots {
        if s.name() != "projector" || s.tag == 0 {
            continue;
        }
        let st = Settings::of(s.tag);
        let Some(mb) = st.structure() else { continue };
        let (mut hit, placed) = match st.pos {
            Some(p) => (IVec3::from(p), true),
            None => {
                let Some((p, face)) = target.filter(|_| moving) else { continue };
                let h = if projector::replaceable(get(p)) || face != sim::place::UP { p } else { p + IVec3::Y };
                (projector::align_hit(h, yaw, mb.size, st.rot), false)
            }
        };
        if projector::sink(mb) {
            hit.y -= 2;
        }
        let infos = projector::projection(mb, st.rot, st.mirror);
        // 分层：放下以后只画第一层还没搭好的那层；搭对的数着，放错的标红
        let mut layer = 0;
        let (mut bad, mut good) = (0, 0);
        let mut all = Vec::new();
        let mut red = Vec::new();
        let (mut lo, mut hi) = (IVec3::MAX, IVec3::MIN);
        for i in &infos {
            if bad == 0 && i.layer > layer {
                layer = i.layer;
            } else if i.layer != layer {
                break;
            }
            if placed {
                let real = get(i.pos + hit);
                if real == i.state {
                    good += 1;
                    lo = lo.min(i.pos);
                    hi = hi.max(i.pos);
                    continue;
                } else if real != world::AIR {
                    red.push(i.pos);
                    continue;
                } else {
                    bad += 1;
                }
            }
            all.push(i);
        }
        let flicker = rng() / 2.0 + 0.25;
        let base = (hit.as_dvec3() - cam).as_vec3();
        for i in all {
            let held = held_block.is_some_and(|h| world::blocks::reg().item_of(i.raw).is_some_and(|it| world::blocks::reg().item_of(h).is_some_and(|hh| hh.name == it.name)));
            let alpha = if held { 1.0 } else { 0.5 };
            let at = base + i.pos.as_vec3();
            phantom(out, i.state, i.pos + hit, Mat4::from_translation(at), flicker * alpha, time);
            if held {
                outline(out, at, at + 1.0, 0xAFAFAF, flicker);
            }
        }
        for p in red {
            let at = base + p.as_vec3();
            outline(out, at, at + 1.0, 0xFF0000, flicker);
        }
        if good == infos.len() && good > 0 {
            outline(out, base + lo.as_vec3(), base + hi.as_vec3() + 1.0, 0x00BF00, flicker);
        }
    }
}

/// renderPhantom：方块模型用投影着色器（贴图按像素加随机亮度、透明度 = 闪烁 × 透明、不做深度测试）。
fn phantom(out: &mut Verts, id: world::BlockId, pos: IVec3, at: Mat4, alpha: f32, time: f32) {
    let (a, b) = (out.solid.len(), out.glass.len());
    crate::live::block(out, id, pos, at, [1.0, 1.0], 0.0);
    let moved: Vec<_> = out.solid.drain(a..).collect();
    out.glass.extend(moved);
    for v in &mut out.glass[b..] {
        v.color[3] *= alpha;
        v.light = [1.0, time];
        v.info[3] = 2;
    }
}

/// renderBox：12 条边（往外放 0.01），颜色带透明度 0.25 + 0.5 × 闪烁，不做深度测试。
fn outline(out: &mut Verts, lo: Vec3, hi: Vec3, rgb: u32, flicker: f32) {
    let eps = 0.01;
    let (lo, hi) = (lo - eps, hi + eps);
    let a = 0.25 + 0.5 * flicker;
    let c = [((rgb >> 16) & 255) as f32 / 255.0, ((rgb >> 8) & 255) as f32 / 255.0, (rgb & 255) as f32 / 255.0, a];
    let corner = |b: u32| Vec3::new(if b & 4 != 0 { hi.x } else { lo.x }, if b & 2 != 0 { hi.y } else { lo.y }, if b & 1 != 0 { hi.z } else { lo.z });
    const EDGES: [(u32, u32); 12] = [(2, 6), (6, 7), (7, 3), (3, 2), (2, 0), (6, 4), (3, 1), (7, 5), (0, 4), (4, 5), (5, 1), (1, 0)];
    for (s, e) in EDGES {
        line(out, corner(s), corner(e), c);
    }
}

/// 一根细方柱当线（原版 3.5 像素宽的线；这里用世界里 1/32 格粗）。
fn line(out: &mut Verts, a: Vec3, b: Vec3, c: [f32; 4]) {
    let d = (b - a).normalize_or_zero();
    let side = if d.y.abs() > 0.9 { Vec3::X } else { Vec3::Y };
    let u = d.cross(side).normalize() * (1.0 / 64.0);
    let v = d.cross(u).normalize() * (1.0 / 64.0);
    let ring = [u + v, u - v, -u - v, -u + v];
    for k in 0..4 {
        let (p, q) = (ring[k], ring[(k + 1) % 4]);
        let quad = [a + p, b + p, b + q, a + q];
        let n = (p + q).normalize_or(Vec3::Y).to_array();
        for i in [0, 1, 2, 2, 3, 0] {
            out.glass.push(gfx::EntityVertex { pos: quad[i].to_array(), uv: [0.0, 0.0], normal: n, color: c, light: [1.0, 1.0], info: [4, 0, 2, 3] });
        }
    }
}

// ---------------- 按键 ----------------

/// onSneakScrolling：潜行滚轮转投影；转了回 true（滚轮不再换快捷栏）。
pub fn sneak_scroll(inv: &mut Inventory, dy: f32) -> Option<&'static str> {
    let main = inv.selected_stack().filter(|s| s.name() == "projector" && s.tag != 0);
    let off = inv.offhand.filter(|s| s.name() == "projector" && s.tag != 0);
    let (s, use_off) = match (main, off) {
        (Some(s), _) => (s, false),
        (None, Some(s)) => (s, true),
        _ => return None,
    };
    let mut st = Settings::of(s.tag);
    if dy > 0.0 {
        st.rotate_ccw();
    } else {
        st.rotate_cw();
    }
    *inv.hand(use_off) = Some(Stack { tag: st.tag(), ..s });
    Some(rotated_key(&st))
}

fn rotated_key(st: &Settings) -> &'static str {
    match st.dir_name() {
        "south" => "desc.immersivepetroleum.info.projector.rotated.south",
        "west" => "desc.immersivepetroleum.info.projector.rotated.west",
        "north" => "desc.immersivepetroleum.info.projector.rotated.north",
        _ => "desc.immersivepetroleum.info.projector.rotated.east",
    }
}

/// doAFlip（M 键）。
pub fn flip(inv: &mut Inventory) -> Option<&'static str> {
    let main = inv.selected_stack().filter(|s| s.name() == "projector" && s.tag != 0);
    let off = inv.offhand.filter(|s| s.name() == "projector" && s.tag != 0);
    let (s, use_off) = match (main, off) {
        (Some(s), _) => (s, false),
        (None, Some(s)) => (s, true),
        _ => return None,
    };
    let mut st = Settings::of(s.tag);
    st.mirror = !st.mirror;
    *inv.hand(use_off) = Some(Stack { tag: st.tag(), ..s });
    Some(if st.mirror { "desc.immersivepetroleum.info.projector.flipped.true" } else { "desc.immersivepetroleum.info.projector.flipped.false" })
}

// ---------------- 提示文字 ----------------

/// ProjectorItem.getName：金色；选了多方块是“投影仪：名字”。
pub fn name(g: &Gui, s: &Stack) -> Option<String> {
    let st = Settings::of(s.tag);
    st.structure().map(|m| g.fill("item.immersivepetroleum.projector.specific", &[&title(g, m)]))
}

/// ProjectorItem.appendHoverText。
pub fn lines(g: &Gui, s: &Stack, out: &mut Vec<(String, u32)>) {
    const GRAY: u32 = 0xFFAA_AAAA;
    const DARK_GRAY: u32 = 0xFF55_5555;
    const DARK_AQUA: u32 = 0xFF00_AAAA;
    const DARK_PURPLE: u32 = 0xFFAA_00AA;
    let st = Settings::of(s.tag);
    let Some(mb) = st.structure() else {
        out.push((g.tr("desc.immersivepetroleum.info.projector.noMultiblock"), GRAY));
        return;
    };
    out.push((g.tr("desc.immersivepetroleum.info.projector.build0"), GRAY));
    out.push((g.fill("desc.immersivepetroleum.info.projector.build1", &[&title(g, mb)]), GRAY));
    let ind = |t: String| format!("  {t}");
    if g.shift {
        out.push((g.tr("desc.immersivepetroleum.info.projector.holdshift.text"), DARK_AQUA));
        let sz = mb.size;
        let size = g.tr("desc.immersivepetroleum.info.projector.size").replacen("%d", &sz.x.to_string(), 1).replacen("%d", &sz.y.to_string(), 1).replacen("%d", &sz.z.to_string(), 1);
        out.push((ind(size), DARK_GRAY));
        if let Some(p) = st.pos {
            let c = g.tr("desc.immersivepetroleum.info.projector.center").replacen("%d", &p[0].to_string(), 1).replacen("%d", &p[1].to_string(), 1).replacen("%d", &p[2].to_string(), 1);
            out.push((ind(c), DARK_GRAY));
        }
        out.push((ind(g.tr(rotated_key(&st))), DARK_GRAY));
        out.push((ind(g.tr(if st.mirror { "desc.immersivepetroleum.info.projector.flipped.true" } else { "desc.immersivepetroleum.info.projector.flipped.false" })), DARK_GRAY));
    } else {
        out.push((format!("[{}] {}", g.tr("desc.immersivepetroleum.info.projector.holdshift"), g.tr("desc.immersivepetroleum.info.projector.holdshift.text")), DARK_AQUA));
    }
    if g.ctrl {
        out.push((g.tr("desc.immersivepetroleum.info.projector.holdctrl.text"), DARK_PURPLE));
        out.push((ind(g.tr("desc.immersivepetroleum.info.projector.control1")), DARK_GRAY));
        out.push((ind(g.fill("desc.immersivepetroleum.info.projector.control2", &["M"])), DARK_GRAY));
        out.push((ind(g.tr("desc.immersivepetroleum.info.projector.control3")), DARK_GRAY));
    } else {
        out.push((format!("[{}] {}", g.tr("desc.immersivepetroleum.info.projector.holdctrl"), g.tr("desc.immersivepetroleum.info.projector.holdctrl.text")), DARK_PURPLE));
    }
}
