//! 地图的状态：每帧收世界的样子，画小地图和世界里的路标，接大地图界面的输入。

use crate::bake::{BASE, Baker, K};
use crate::config::Config;
use crate::pen::Pen;
use crate::screen::{Cmd, In, Screen as Chart};
use crate::tiles::{Tiles, View};
use crate::waypoints::{Point, Points};
use crate::{Shared, lock};
use glam::{DVec3, Mat4, Vec2};
use modapi::client::frame::RenderFrame;
use modapi::client::key::KeyInput;
use modapi::client::screen::{Screen, ScreenCtx, Screens};
use modapi::client::{GuiGraphics, KeyMapping, MOUSE_LEFT, MOUSE_MIDDLE, MOUSE_RIGHT};
use modapi::mapping as world;
use std::path::{Path, PathBuf};

/// 这一帧画图要用的。
#[derive(Clone, Copy)]
pub struct Scene {
    pub pos: DVec3,
    /// 玩家朝向（原版偏航：0 朝南）。
    pub yaw: f32,
    /// 能不能传送。
    pub creative: bool,
    pub dt: f32,
    /// 世界的相机：位置，和“相机为原点的坐标 → 裁剪空间”；None = 不画世界里的路标。
    pub camera: Option<(DVec3, Mat4)>,
    /// 视距内还在加载：后台少用点。
    pub busy: bool,
}

/// 大地图的操作要动的东西。
pub struct Parts<'a> {
    pub points: &'a mut Points,
    pub config: &'a mut Config,
    pub tiles: Option<&'a Tiles>,
}

/// 打开大地图时先做什么。
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Start {
    #[default]
    Map,
    /// 在脚下新建路标（先填名字）。
    NewPoint,
    /// 打开路标列表。
    Points,
}

#[derive(Default)]
pub struct Map {
    tiles: Option<Tiles>,
    /// `tiles` 是照第几份方块外观画的（`world::visual::version`）。
    look: u32,
    points: Points,
    chart: Option<Chart>,
    /// 上次大地图的缩放，再打开时接着用。
    zoom: Option<f64>,
    config: Config,
    config_dir: Option<PathBuf>,
    /// 现在的世界；标题画面上是 None。
    scene: Option<Scene>,
    save_dir: Option<PathBuf>,
    dead: bool,
    start: Start,
    /// 下一帧传送到哪。
    teleport: Option<(f64, Option<f64>, f64)>,
}

impl Map {
    pub fn set_config_dir(&mut self, dir: &Path) {
        self.config = Config::load(dir);
        self.config_dir = Some(dir.to_owned());
    }

    fn save_config(&self) {
        if let Some(d) = &self.config_dir {
            self.config.save(d);
        }
    }

    pub fn zoom_by(&mut self, d: i32) {
        self.config.zoom_by(d);
        self.save_config();
    }

    /// 能不能打开大地图；界面第一次画的时候才建。
    pub fn open(&mut self, start: Start) -> bool {
        self.start = start;
        self.scene.is_some()
    }

    /// 这一帧要不要画地图（第一次要画时才开始算图块）。
    fn wanted(&self, hide: bool) -> bool {
        self.chart.is_some() || self.config.minimap && !hide
    }

    /// 换世界或者回标题画面。
    fn leave(&mut self) {
        self.close();
        (self.tiles, self.points, self.scene, self.dead, self.teleport) = (None, Points::default(), None, false, None);
    }

    pub fn begin_frame(&mut self, f: &mut RenderFrame) {
        let Some(l) = f.level.as_deref_mut() else {
            if self.scene.is_some() {
                self.leave();
            }
            return;
        };
        let terrain = l.terrain();
        if self.scene.is_some() && self.save_dir.as_deref() != l.save_dir() {
            self.leave();
        }
        if self.scene.is_none() {
            self.save_dir = l.save_dir().map(Path::to_owned);
            self.points = Points::load(l.save_dir());
        }
        // 换了地形，或者换了资源包（贴图、方块外观的编号全变了）：图块全部重画，路标、开着的地图留着
        let look = world::visual::version();
        if std::mem::replace(&mut self.look, look) != look || self.tiles.as_ref().is_some_and(|t| !t.is_for(&terrain)) {
            self.tiles = None;
        }
        if let Some((x, y, z)) = self.teleport.take() {
            l.teleport(x, y, z);
        }
        let (pos, yaw) = l.player();
        let dead = l.player_dead();
        if dead && !std::mem::replace(&mut self.dead, dead) && self.config.deaths {
            self.points.died(pos, l.min_y());
        }
        self.dead = dead;
        self.scene = Some(Scene { pos, yaw, creative: l.may_teleport(), dt: f.dt, camera: l.camera(), busy: l.loading() });
        if self.wanted(f.hide_gui) {
            let open = self.chart.is_some();
            let tiles = self.tiles.get_or_insert_with(|| Tiles::new(Baker::new(terrain, l.map_source(), l.block_textures(), Default::default()), l.pools()));
            tiles.begin(l, open);
        }
    }

    pub fn end_frame(&mut self, f: &mut RenderFrame) {
        let (Some(s), true) = (&self.scene, self.wanted(f.hide_gui)) else { return };
        let few = if self.chart.is_some() { None } else { Some(if s.busy { 1 } else { 2 }) };
        if let Some(t) = &mut self.tiles {
            t.finish(few);
            f.map_tiles.append(&mut t.uploads);
        }
    }

    /// 世界里的路标、小地图；大地图开着时都不画。
    pub fn draw_hud(&mut self, g: &mut dyn GuiGraphics) {
        let Some(s) = self.scene.filter(|_| self.chart.is_none()) else { return };
        let mut p = Pen::new(g, (-1.0, -1.0));
        if self.config.pins
            && let Some((eye, vp)) = s.camera
        {
            world_pins(&mut p, &self.points, eye, vp);
        }
        if self.config.minimap
            && let Some(t) = &mut self.tiles
        {
            minimap(&mut p, t, &self.points, &s, &self.config);
        }
    }

    /// 大地图；图块要到下一帧才开始算。
    fn draw_chart(&mut self, g: &mut dyn GuiGraphics, mouse: (f32, f32)) {
        let Some(s) = self.scene else { return };
        let mut p = Pen::new(g, mouse);
        if self.chart.is_none() {
            let mut c = Chart::new(s.pos, self.zoom.unwrap_or((p.size.0 * p.scale) as f64 / 500.0));
            match std::mem::take(&mut self.start) {
                Start::Map => {}
                Start::NewPoint => c.new_point(&self.points, s.pos.floor().as_ivec3().to_array(), ""),
                Start::Points => c.show_points(),
            }
            self.chart = Some(c);
        }
        let (Some(c), Some(t)) = (&mut self.chart, &mut self.tiles) else { return };
        c.draw(&mut p, t, &mut self.points, &s, &self.config);
    }

    fn input(&mut self, e: In) -> Vec<Cmd> {
        let Some(c) = &mut self.chart else { return Vec::new() };
        c.input(&mut Parts { points: &mut self.points, config: &mut self.config, tiles: self.tiles.as_ref() }, e)
    }

    fn close(&mut self) {
        if let Some(c) = self.chart.take() {
            self.zoom = Some(c.zoom());
            if c.changed {
                self.points.save();
            }
        }
    }
}

/// 大地图的界面。
pub struct MapScreen {
    map: Shared,
    /// 打开地图的键，再按一次关掉。
    key: KeyMapping,
    screens: Screens,
    field: Option<[i32; 4]>,
    pointing: bool,
}

impl MapScreen {
    pub fn new(map: Shared, key: KeyMapping, screens: Screens) -> Self {
        Self { map, key, screens, field: None, pointing: false }
    }

    fn send(&self, e: In) {
        let mut map = lock(&self.map);
        for c in map.input(e) {
            match c {
                Cmd::Close => self.screens.close(),
                Cmd::Teleport(x, y, z) => {
                    map.teleport = Some((x, y, z));
                    self.screens.close();
                }
                Cmd::Copy(t) => self.screens.set_clipboard(t),
                Cmd::Click => self.screens.play_down_sound(),
                Cmd::SaveOptions => map.save_config(),
            }
        }
    }
}

impl Screen for MapScreen {
    fn id(&self) -> &str {
        "diorama:world_map"
    }

    fn init(&mut self, _cx: &mut ScreenCtx) {}

    fn render(&mut self, g: &mut dyn GuiGraphics, mouse_x: i32, mouse_y: i32, _partial_tick: f32) {
        let mut map = lock(&self.map);
        let mouse = (mouse_x as f32 + 0.5, mouse_y as f32 + 0.5);
        map.draw_chart(g, mouse);
        (self.field, self.pointing) = map.chart.as_ref().map_or((None, false), |c| (c.typing().map(|r| r.map(|v| v as i32)), c.pointing()));
    }

    fn key_pressed(&mut self, key: &KeyInput, cx: &mut ScreenCtx) -> bool {
        let busy = lock(&self.map).chart.as_ref().is_some_and(|c| c.busy());
        if !busy && !key.repeat && self.key.matches(key) {
            self.screens.close();
        } else {
            self.send(In::Key(key, cx));
        }
        true
    }

    fn char_typed(&mut self, ch: char) -> bool {
        self.send(In::Char(ch));
        true
    }

    fn preedit(&mut self, text: &str) {
        self.send(In::Preedit(text));
    }

    fn text_field(&self) -> Option<[i32; 4]> {
        self.field
    }

    fn pointing(&self) -> bool {
        self.pointing
    }

    fn mouse_clicked(&mut self, x: f64, y: f64, button: i32) -> bool {
        let b = match button {
            MOUSE_LEFT => 0,
            MOUSE_RIGHT => 1,
            MOUSE_MIDDLE => 2,
            _ => return false,
        };
        self.send(In::Down(b, (x as f32, y as f32)));
        true
    }

    fn mouse_released(&mut self, _x: f64, _y: f64, _button: i32) -> bool {
        self.send(In::Up);
        true
    }

    fn mouse_dragged(&mut self, x: f64, y: f64, _button: i32, _dx: f64, _dy: f64) -> bool {
        self.send(In::Move((x as f32, y as f32)));
        true
    }

    fn mouse_scrolled(&mut self, x: f64, y: f64, scroll_y: f64) -> bool {
        self.send(In::Wheel(scroll_y, (x as f32, y as f32)));
        true
    }

    fn removed(&mut self) {
        lock(&self.map).close();
    }

    fn is_pause_screen(&self) -> bool {
        false
    }

    /// Esc 先关里面开着的面板、对话框。
    fn should_close_on_esc(&self) -> bool {
        false
    }
}

fn world_pins(g: &mut Pen, points: &Points, eye: DVec3, vp: Mat4) {
    let (w, h) = g.size;
    let mut far: Vec<(f64, &Point)> = points.list.iter().filter(|p| !p.hidden).map(|p| ((p.center() - eye).length(), p)).filter(|p| p.0 > 6.0).collect();
    far.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (d, p) in far {
        let r = (p.center() + DVec3::Y * 1.2 - eye).as_vec3();
        let q = vp * r.extend(1.0);
        if q.w <= 0.0 {
            continue;
        }
        let (x, y) = ((q.x / q.w * 0.5 + 0.5) * w, (0.5 - q.y / q.w * 0.5) * h);
        if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
            continue;
        }
        let aimed = (x - w / 2.0).hypot(y - h / 2.0) < 24.0;
        let (x, y) = (x.round(), y.round());
        let b = p.draw(g, x, y, false, if aimed { 1.0 } else { 0.7 }, if aimed { 1.0 } else { 0.8 });
        let t = if aimed { format!("{} · {}", p.name, distance(d)) } else { distance(d) };
        let tw = g.text_width(&t);
        let (tx, ty) = (x - (tw / 2.0).floor(), (b[1] + b[3] + 2.0).ceil());
        if aimed {
            g.fill(tx - 2.0, ty - 1.0, tx + tw + 1.0, ty + 9.0, 0x8000_0000);
        }
        g.text(&t, tx, ty, if aimed { 0xFFFF_FFFF } else { 0xC0FF_FFFF }, true);
    }
}

pub fn distance(d: f64) -> String {
    if d < 10_000.0 { format!("{d:.0} 格") } else { format!("{:.1} 万格", d / 10_000.0).replace(".0 ", " ") }
}

fn minimap(g: &mut Pen, tiles: &mut Tiles, points: &Points, s: &Scene, c: &Config) {
    let n = (c.size as f32).min((g.size.1 * 0.5).floor());
    let (x0, y0) = (g.size.0 - n - 9.0, 9.0);
    let k = g.scale;
    let view = View { u: s.pos.x, v: s.pos.z - K * (s.pos.y - BASE), zoom: k as f64 * (c.zoom as f64).exp2(), rect: [x0, y0, x0 + n, y0 + n].map(|v| v * k) };
    g.fill(x0 - 1.0, y0 - 1.0, x0 + n + 1.0, y0 + n + 1.0, 0xFF10_1418);
    tiles.draw(g, &view, false);
    // 路标：出了边就贴在边上（最近的几个）
    let mut near: Vec<(f64, &Point)> = points.list.iter().filter(|p| !p.hidden).map(|p| ((p.center() - s.pos).length(), p)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, p) in near.into_iter().take(12).rev() {
        let [x, y] = view.project(p.center()).map(|v| v / k);
        let (cx, cy) = (x.clamp(x0 + 5.0, x0 + n - 5.0), y.clamp(y0 + 5.0, y0 + n - 5.0));
        let out = cx != x || cy != y;
        p.draw(g, cx, cy, false, if out { 0.45 } else { 0.6 }, if out { 0.75 } else { 1.0 });
    }
    let [cx, cy] = view.to_screen(view.u, view.v);
    g.arrow(cx, cy, s.yaw, 1.5);
    if c.frame > 0 {
        frame(g, if c.frame == 1 { "diorama:textures/frame/classic.png" } else { "diorama:textures/frame/pixel.png" }, x0 - 4.0, y0 - 4.0, n + 8.0);
    }
    let w = g.text_width("北");
    g.text("北", (x0 + (n - w) / 2.0).floor(), y0 + 2.0, 0xFFFF_FFFF, true);
    if c.coords {
        let p = s.pos.floor().as_ivec3();
        let t = format!("{} {} {}", p.x, p.y, p.z);
        let w = g.text_width(&t);
        g.text(&t, (x0 + (n - w) / 2.0).min(g.size.0 - w - 3.0).floor(), y0 + n + 6.0, 0xFFFF_FFFF, true);
    }
}

/// 小地图的框：贴图的四角，边从每边正中往两头重复（MinimapFrames.square）。
fn frame(g: &mut Pen, texture: &str, x: f32, y: f32, w: f32) {
    const B: f32 = 16.0;
    const P: f32 = 128.0;
    let far = P - B;
    let (x1, y1, len, tile) = (x + w - B, y + w - B, w - 2.0 * B, P - 2.0 * B);
    let mut put = |x: f32, y: f32, w: f32, h: f32, u: f32, v: f32| g.blit_part(texture, P as i32, Vec2::new(x, y), Vec2::new(u, v), w, h);
    for (px, py, u, v) in [(x, y, 0.0, 0.0), (x1, y, far, 0.0), (x, y1, 0.0, far), (x1, y1, far, far)] {
        put(px, py, B, B, u, v);
    }
    let n = (len / tile).ceil() as i32 | 1;
    let start = (len - n as f32 * tile) / 2.0;
    for i in 0..n {
        let s = start + i as f32 * tile;
        let (a, b) = (s.max(0.0), (s + tile).min(len));
        let at = B + a - s;
        put(x + B + a, y, b - a, B, at, 0.0);
        put(x + B + a, y1, b - a, B, at, far);
        put(x, y + B + a, B, b - a, 0.0, at);
        put(x1, y + B + a, B, b - a, far, at);
    }
}