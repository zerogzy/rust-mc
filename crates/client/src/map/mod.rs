//! 世界地图和小地图：远处是整个世界的底图，近处是 Diorama 的斜看小模型。
//! 图块在后台算（bake），显存里放多少、缺了拿什么顶着归 tiles 管；screen 是大地图的界面。
//! 地图关着、小地图也关着时什么都不做。

pub mod bake;
pub mod looks;
pub mod pins;
pub mod places;
pub mod screen;
pub mod tiles;
pub mod tool;
pub mod waypoints;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;
use bake::{BASE, Baker, K};
use glam::{Affine2, DVec3, Vec2};
use screen::Screen;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use tiles::{Tiles, View};
use waypoints::Points;
use world::stream::Streamer;

#[cfg(test)]
pub(crate) use bake::tint_grid;
pub use pins::picture;

/// 记在 options.json 里的。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub minimap: bool,
    /// 边长（GUI 像素）。
    pub size: u32,
    /// 一格多少 GUI 像素 = 2^zoom。
    pub zoom: i32,
    /// 小地图下面写坐标。
    pub coords: bool,
    /// 0 没有 1 经典 2 像素。
    pub frame: u8,
    /// 世界里显示路标。
    pub pins: bool,
    /// 大地图上写地名。
    pub places: bool,
    /// 死亡时自动加路标。
    pub deaths: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { minimap: true, size: 100, zoom: 0, coords: true, frame: 1, pins: true, places: true, deaths: true }
    }
}

impl Config {
    pub const SIZES: [(u32, &'static str); 4] = [(70, "小"), (100, "中"), (130, "大"), (160, "特大")];
    pub const ZOOMS: std::ops::RangeInclusive<i32> = -6..=2;

    pub fn zoom_by(&mut self, d: i32) {
        self.zoom = (self.zoom + d).clamp(*Self::ZOOMS.start(), *Self::ZOOMS.end());
    }
}

/// 画图要用的世界状态。
pub struct Scene<'a> {
    pub pos: DVec3,
    /// 玩家朝向（原版偏航：0 朝南）。
    pub yaw: f32,
    pub creative: bool,
    pub dt: f32,
    pub config: &'a mut Config,
    /// 世界的相机，画远处的路标用；None = 不画。
    pub camera: Option<&'a gfx::Camera>,
    /// 视距内还在加载：后台少用点。
    pub busy: bool,
}

/// 大地图的操作要动的东西。
pub struct Parts<'a> {
    pub points: &'a mut Points,
    pub config: &'a mut Config,
    pub tiles: Option<&'a Tiles>,
}

#[derive(Default)]
pub struct Map {
    tiles: Option<Tiles>,
    pub points: Points,
    pub screen: Option<Screen>,
    /// 上次大地图的缩放，再打开时接着用。
    zoom: Option<f64>,
}

impl Map {
    /// 换世界。dir = 存档目录。
    pub fn reset(&mut self, dir: Option<&Path>) {
        *self = Self { points: Points::load(dir), ..Default::default() };
    }

    /// 方块外观换了（换资源包）：图块全部重画，路标、开着的地图留着。
    pub fn looks_changed(&mut self) {
        self.tiles = None;
    }

    /// 这一帧要不要画地图（显存第一次要用时才开）。
    pub fn wanted(&self, c: &Config, hide: bool) -> bool {
        self.screen.is_some() || c.minimap && !hide
    }

    pub fn open(&mut self, pos: DVec3, w: f32) -> &mut Screen {
        let zoom = self.zoom.unwrap_or(w as f64 / 500.0);
        self.screen.insert(Screen::new(pos, zoom))
    }

    /// 给这个位置加路标（先填名字）。
    pub fn new_point(&mut self, pos: [i32; 3]) {
        if let Some(s) = &mut self.screen {
            s.new_point(&self.points, pos, "");
        }
    }

    pub fn close(&mut self) {
        if let Some(s) = self.screen.take() {
            self.zoom = Some(s.zoom());
            if s.changed {
                self.points.save();
            }
        }
    }

    pub fn input(&mut self, g: &mut Gui, config: &mut Config, e: screen::In) -> Vec<screen::Cmd> {
        let Some(s) = &mut self.screen else { return Vec::new() };
        s.input(g, &mut Parts { points: &mut self.points, config, tiles: self.tiles.as_ref() }, e)
    }

    /// 截图检查用：上一帧画的地图一块都不缺。
    pub fn complete(&self) -> bool {
        self.tiles.as_ref().is_some_and(|t| t.missing == 0)
    }

    /// 截图检查用：停在某个样子。
    pub fn test(&mut self, what: &str) {
        let n: Vec<f64> = what.split(',').filter_map(|v| v.parse().ok()).collect();
        let Some(s) = &mut self.screen else { return };
        match (what, &n[..]) {
            ("points", _) => s.show_points(),
            ("live", _) => s.look(0.0, 0.0, 14.0),
            ("", _) => {}
            (_, [a, b, zoom]) => s.look(*a, *b, *zoom),
            ("new", _) => s.new_point(&self.points, [1, 64, 2], "新家"),
            _ => s.test(what),
        }
    }

    /// 画世界里的路标、小地图、大地图；返回要传到显卡的图块。
    pub fn draw(&mut self, g: &mut Gui, cv: &mut Canvas, s: &mut Scene, streamer: &mut Streamer, pools: &Arc<jobs::Pools>, hide: bool) -> Vec<(u32, Vec<u8>)> {
        if s.config.pins
            && !hide
            && self.screen.is_none()
            && let Some(c) = s.camera
        {
            self.world_pins(g, cv, c);
        }
        if !self.wanted(s.config, hide) {
            return Vec::new();
        }
        let tiles = self.tiles.get_or_insert_with(|| {
            let hooks = g.mod_hooks.clone().unwrap_or_else(crate::hooks::shared);
            Tiles::new(Baker::new(streamer.terrain().clone(), &hooks, g.icons.textures(), Default::default()), pools.clone())
        });
        let open = self.screen.is_some();
        tiles.begin(streamer, open);
        match &mut self.screen {
            Some(sc) => sc.draw(g, cv, tiles, &mut self.points, s),
            None => minimap(g, cv, tiles, &self.points, s),
        }
        tiles.finish(if open { None } else { Some(if s.busy { 1 } else { 2 }) });
        std::mem::take(&mut tiles.uploads)
    }

    fn world_pins(&self, g: &mut Gui, cv: &mut Canvas, c: &gfx::Camera) {
        let (w, h) = g.size;
        let vp = c.view_proj(w / h.max(1.0));
        let eye = c.block.as_dvec3() + c.frac.as_dvec3();
        let mut far: Vec<(f64, &waypoints::Point)> = self.points.list.iter().filter(|p| !p.hidden).map(|p| ((p.center() - eye).length(), p)).filter(|p| p.0 > 6.0).collect();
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
            let b = p.draw(g, cv, x, y, false, if aimed { 1.0 } else { 0.7 }, if aimed { 1.0 } else { 0.8 });
            let t = if aimed { format!("{} · {}", p.name, distance(d)) } else { distance(d) };
            let tw = g.text_width(&t);
            let (tx, ty) = (x - (tw / 2.0).floor(), (b[1] + b[3] + 2.0).ceil());
            if aimed {
                cv.fill(tx - 2.0, ty - 1.0, tx + tw + 1.0, ty + 9.0, 0x8000_0000);
            }
            g.text(cv, &t, tx, ty, if aimed { 0xFFFF_FFFF } else { 0xC0FF_FFFF }, true);
        }
    }
}

pub fn distance(d: f64) -> String {
    if d < 10_000.0 { format!("{d:.0} 格") } else { format!("{:.1} 万格", d / 10_000.0).replace(".0 ", " ") }
}

/// 玩家的箭头，(x, y) 是屏幕像素。
pub fn arrow(g: &mut Gui, cv: &mut Canvas, x: f32, y: f32, yaw: f32, k: f32) {
    let Some(r) = g.tex("map/decorations/player") else { return };
    cv.xf = Some(Affine2::from_angle_translation((yaw + 180.0).to_radians(), Vec2::new(x, y)));
    cv.blit(r, -4.0 * k, -4.0 * k, 8.0 * k, 8.0 * k);
    cv.xf = None;
}

fn minimap(g: &mut Gui, cv: &mut Canvas, tiles: &mut Tiles, points: &Points, s: &Scene) {
    let n = (s.config.size as f32).min((g.size.1 * 0.5).floor());
    let (x0, y0) = (g.size.0 - n - 9.0, 9.0);
    let k = cv.scale;
    let view = View { u: s.pos.x, v: s.pos.z - K * (s.pos.y - BASE), zoom: k as f64 * (s.config.zoom as f64).exp2(), rect: [x0, y0, x0 + n, y0 + n].map(|v| v * k) };
    cv.fill(x0 - 1.0, y0 - 1.0, x0 + n + 1.0, y0 + n + 1.0, 0xFF10_1418);
    tiles.draw(cv, &view, false);
    // 路标：出了边就贴在边上（最近的几个）
    let mut near: Vec<(f64, &waypoints::Point)> = points.list.iter().filter(|p| !p.hidden).map(|p| ((p.center() - s.pos).length(), p)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, p) in near.into_iter().take(12).rev() {
        let [x, y] = view.project(p.center()).map(|v| v / k);
        let (cx, cy) = (x.clamp(x0 + 5.0, x0 + n - 5.0), y.clamp(y0 + 5.0, y0 + n - 5.0));
        let out = cx != x || cy != y;
        p.draw(g, cv, cx, cy, false, if out { 0.45 } else { 0.6 }, if out { 0.75 } else { 1.0 });
    }
    let [cx, cy] = view.to_screen(view.u, view.v);
    arrow(g, cv, cx, cy, s.yaw, 1.5);
    if s.config.frame > 0
        && let Some(r) = g.tex(if s.config.frame == 1 { "map/frame/classic" } else { "map/frame/pixel" })
    {
        frame(cv, r, x0 - 4.0, y0 - 4.0, n + 8.0);
    }
    let w = g.text_width("北");
    g.text(cv, "北", (x0 + (n - w) / 2.0).floor(), y0 + 2.0, 0xFFFF_FFFF, true);
    if s.config.coords {
        let p = s.pos.floor().as_ivec3();
        let t = format!("{} {} {}", p.x, p.y, p.z);
        let w = g.text_width(&t);
        g.text(cv, &t, (x0 + (n - w) / 2.0).min(g.size.0 - w - 3.0).floor(), y0 + n + 6.0, 0xFFFF_FFFF, true);
    }
}

/// 小地图的框：贴图的四角，边从每边正中往两头重复（MinimapFrames.square）。
fn frame(cv: &mut Canvas, r: crate::gui::atlas::Rect, x: f32, y: f32, w: f32) {
    const B: f32 = 16.0;
    const P: f32 = 128.0;
    let far = P - B;
    let (x1, y1, len, tile) = (x + w - B, y + w - B, w - 2.0 * B, P - 2.0 * B);
    let mut put = |x: f32, y: f32, w: f32, h: f32, u: f32, v: f32| cv.blit_sub(r, x, y, w, h, u, v, w, h, 0xFFFF_FFFF);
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
