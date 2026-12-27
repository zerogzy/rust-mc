//! 血条和定位栏（openspec 变更 commands-display），照原版 26.3 `client/gui/components/BossHealthOverlay`、
//! `LerpingBossEvent`、`client/gui/contextualbar/LocatorBar`、`client/resources/WaypointStyle`。

use super::Gui;
use super::canvas::Canvas;
use crate::replica::Replica;
use crate::replica::waypoint::color;
use glam::DVec3;
use sim::commands::EntityId;
use sim::commands::display::{BAR_COLORS, BAR_STYLES, BossBar, bearing};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::time::Instant;

const WIDTH: f32 = 182.0;
const HEIGHT: f32 = 5.0;
/// 值变了以后滑多久（`LerpingBossEvent.LERP_MILLISECONDS`）。
const SLIDE: f32 = 100.0;
/// 定位栏的点（9×9）、左右各看多少度。
const DOT: f32 = 9.0;
const DEGREES: f64 = 60.0;

/// 一条正在滑的血条：从多少滑到多少，什么时候开始的（毫秒）。
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slide {
    from: f32,
    to: f32,
    since: f32,
}

impl Slide {
    fn at(&self, now: f32) -> f32 {
        self.from + (self.to - self.from) * ((now - self.since) / SLIDE).clamp(0.0, 1.0)
    }
}

/// `waypoint_style/*.json`：多近算近、多远算远，从近到远的贴图。
#[derive(Clone, serde::Deserialize)]
struct Style {
    #[serde(default = "near")]
    near_distance: i32,
    #[serde(default = "far")]
    far_distance: i32,
    sprites: Vec<String>,
}

fn near() -> i32 {
    128
}
fn far() -> i32 {
    332
}

impl Style {
    fn sound(&self) -> bool {
        !self.sprites.is_empty() && self.near_distance > 0 && self.near_distance < self.far_distance
    }

    /// `WaypointStyle.sprite`
    fn sprite(&self, distance: f32) -> &str {
        let (near, far) = (self.near_distance as f32, self.far_distance as f32);
        let last = self.sprites.len() - 1;
        let i = if distance < near {
            0
        } else if distance >= far {
            last
        } else {
            match self.sprites.len() {
                1 => 0,
                3 => 1,
                // Mth.lerpInt
                _ => 1 + ((distance - near) / (far - near) * (last as f32 - 1.0)).floor() as usize,
            }
        };
        &self.sprites[i]
    }
}

/// 定位栏上的一个点，这一帧的。
#[derive(Clone, Debug)]
pub struct Dot {
    /// 偏离正前方多少度，右边是正的。
    pub angle: f64,
    /// 在画面的上面、里面还是下面。
    pub side: Ordering,
    pub distance: f64,
    pub color: u32,
    pub style: String,
}

/// 从哪看：眼睛、朝向和上下的视角（度）。
#[derive(Clone, Copy)]
pub struct Eye {
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub fov: f32,
    /// 玩家自己在哪：距离从这里算（`cameraEntity`）。
    pub body: DVec3,
}

pub struct Bars {
    list: Vec<BossBar>,
    slides: HashMap<String, Slide>,
    start: Instant,
    /// 定位栏上这一帧的点，从远到近；None 是不画定位栏。
    pub(super) dots: Option<Vec<Dot>>,
    styles: HashMap<String, Option<Style>>,
    /// 经验是不是刚变过：和定位栏抢同一个位置。
    pub recent: super::experience::Recent,
}

impl Default for Bars {
    fn default() -> Self {
        Self { list: Vec::new(), slides: HashMap::new(), start: Instant::now(), dots: None, styles: HashMap::new(), recent: Default::default() }
    }
}

impl Bars {
    fn now(&self) -> f32 {
        self.start.elapsed().as_secs_f32() * 1000.0
    }

    /// 换成现在看得见的这些血条。
    pub fn set<'a>(&mut self, bars: impl Iterator<Item = &'a BossBar>) {
        let now = self.now();
        self.set_at(bars, now);
    }

    fn set_at<'a>(&mut self, bars: impl Iterator<Item = &'a BossBar>, now: f32) {
        self.list = bars.cloned().collect();
        let list = &self.list;
        self.slides.retain(|id, _| list.iter().any(|b| b.id == *id));
        for b in list {
            let to = b.progress();
            match self.slides.get_mut(&b.id) {
                Some(s) if s.to != to => *s = Slide { from: s.at(now), to, since: now },
                Some(_) => {}
                None => {
                    self.slides.insert(b.id.clone(), Slide { from: to, to, since: now });
                }
            }
        }
    }

    /// 换成这一帧的点。`inside` = 镜头跟着谁，它自己的不画。
    pub fn track(&mut self, replica: &Replica, inside: Option<EntityId>, eye: Eye, pt: f64) {
        self.dots = (!replica.waypoints.is_empty()).then(|| {
            let others = replica.waypoints.iter().filter(|w| inside.is_none() || replica.marked(&w.id) != inside);
            let mut dots: Vec<Dot> = others.filter_map(|w| {
                let (at, distance) = replica.place(w, eye.pos, eye.body, pt)?;
                let (angle, side) = bearing(eye.pos, eye.yaw, eye.pitch, eye.fov, at);
                Some(Dot { angle, side, distance, color: color(w), style: w.icon.style.to_string() })
            }).collect();
            dots.sort_by(|a, b| b.distance.total_cmp(&a.distance));
            dots
        });
    }

    #[cfg(test)]
    pub fn dots(&self) -> &[Dot] {
        self.dots.as_deref().unwrap_or_default()
    }

    /// 屏幕有这么高时画前面几条、各在哪（`extractRenderState`）。
    fn rows(&self, height: f32) -> impl Iterator<Item = (&BossBar, f32)> {
        let shown = self.list.iter().enumerate().map(|(i, b)| (b, 12.0 + 19.0 * i as f32));
        let limit = (height / 3.0).floor();
        // 画完一条才看下一条放不放得下，所以第一条总画
        shown.take_while(move |(_, y)| *y == 12.0 || *y < limit)
    }
}

/// `Mth.lerpDiscrete(p, 0, 182)`
fn filled(p: f32) -> f32 {
    (p * (WIDTH - 1.0)).floor() + if p > 0.0 { 1.0 } else { 0.0 }
}

/// 点画在哪一列。
fn dot_x(width: f32, angle: f64) -> f32 {
    ((width - DOT) / 2.0).ceil() + (angle * 173.0 / 2.0 / DEGREES).floor() as f32
}

impl Gui {
    pub fn hud_boss_bars(&mut self, cv: &mut Canvas) {
        let b = std::mem::take(&mut self.bars);
        let now = b.now();
        let mid = (self.size.0 / 2.0).floor();
        for (bar, y) in b.rows(self.size.1) {
            let p = b.slides.get(&bar.id).map_or(0.0, |s| s.at(now));
            for (part, w) in [("background", WIDTH), ("progress", filled(p))] {
                let color = Some(BAR_COLORS[bar.color].0);
                let notches = (bar.style > 0).then(|| BAR_STYLES[bar.style]);
                for name in color.into_iter().chain(notches).filter(|_| w > 0.0) {
                    if let Some(r) = self.sprite(&format!("boss_bar/{name}_{part}")) {
                        let k = r.w as f32 / WIDTH;
                        cv.blit_sub(r, mid - 91.0, y, w, HEIGHT, 0.0, 0.0, w * k, r.h as f32, 0xFFFF_FFFF);
                    }
                }
            }
            let (name, color) = self.shown(&bar.name);
            let w = self.coded_width(&name);
            self.coded(cv, &name, mid - (w / 2.0).floor(), y - 9.0, color, true);
        }
        self.bars = b;
    }

    fn waypoint_style(&mut self, id: &str) -> Option<Style> {
        if let Some(s) = self.bars.styles.get(id) {
            return s.clone();
        }
        let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
        let json = self.jar.as_mut().and_then(|j| j.read(&format!("assets/{ns}/waypoint_style/{path}.json")).ok());
        let s = json.and_then(|b| serde_json::from_slice::<Style>(&b).ok()).filter(Style::sound);
        self.bars.styles.insert(id.into(), s.clone());
        s
    }

    /// 定位栏的底：在经验条的位置上。
    pub fn hud_locator_back(&mut self, cv: &mut Canvas) {
        if self.bars.dots.is_none() {
            return;
        }
        if let Some(r) = self.sprite("hud/locator_bar_background") {
            cv.nine_slice(r, ((self.size.0 - WIDTH) / 2.0).floor(), self.size.1 - 24.0 - HEIGHT, WIDTH, HEIGHT, [5.0, 1.0, 5.0, 1.0], 0xFFFF_FFFF, false);
        }
    }

    /// 定位栏上的点。
    pub fn hud_locator(&mut self, cv: &mut Canvas) {
        let Some(dots) = self.bars.dots.take() else { return };
        let top = self.size.1 - 24.0 - HEIGHT;
        // 箭头的动画：第一张 10 刻，第二张 4 刻
        let frame = if self.meters_tick() % 14 >= 10 { HEIGHT } else { 0.0 };
        for d in dots.iter().filter(|d| d.angle > -DEGREES && d.angle <= DEGREES) {
            let x = dot_x(self.size.0, d.angle);
            // 没有这种样式时原版画缺贴图的格子（`WaypointStyleManager.get` 给的是 `missing`）
            let sprite = self.waypoint_style(&d.style).map(|s| {
                let s = s.sprite(d.distance as f32);
                let (ns, path) = s.split_once(':').unwrap_or(("minecraft", s));
                (ns.to_string(), format!("hud/locator_bar_dot/{path}"))
            });
            let r = match &sprite {
                Some((ns, path)) if ns == "minecraft" => self.sprite(path),
                Some((ns, path)) => self.mod_sprite(&format!("{ns}:{path}")),
                None => None,
            };
            match r {
                Some(r) => cv.blit_c(r, x, top - 2.0, DOT, DOT, 0xFF00_0000 | d.color),
                None => missing(cv, x, top - 2.0),
            }
            let (arrow, dy) = match d.side {
                Ordering::Greater => ("hud/locator_bar_arrow_up", -6.0),
                Ordering::Less => ("hud/locator_bar_arrow_down", 6.0),
                Ordering::Equal => continue,
            };
            if let Some(r) = self.sprite(arrow) {
                cv.blit_sub(r, x + 1.0, top + dy, 7.0, HEIGHT, 0.0, frame, r.w as f32, HEIGHT, 0xFFFF_FFFF);
            }
        }
        self.bars.dots = Some(dots);
    }

    /// 资源包换了：样式重读。
    pub(super) fn forget_waypoint_styles(&mut self) {
        self.bars.styles.clear();
    }
}

/// 缺贴图的紫黑格子。
fn missing(cv: &mut Canvas, x: f32, y: f32) {
    let h = DOT / 2.0;
    for (i, c) in [0xFF00_0000, 0xFFF8_00F8, 0xFFF8_00F8, 0xFF00_0000].into_iter().enumerate() {
        let (x, y) = (x + (i % 2) as f32 * h, y + (i / 2) as f32 * h);
        cv.fill(x, y, x + h, y + h, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(id: &str, value: i32) -> BossBar {
        let json = format!(r#"{{"id":"{id}","name":[],"color":6,"style":0,"value":{value},"max":100,"visible":true,"players":[]}}"#);
        serde_json::from_str(&json).unwrap()
    }

    // commands-display / 画血条：值变了在 100 毫秒里滑到新的长度
    #[test]
    fn slides_to_the_new_value() {
        let mut b = Bars::default();
        b.set_at([bar("a", 0)].iter(), 0.0);
        b.set_at([bar("a", 100)].iter(), 1000.0);
        let at = |b: &Bars, t| b.slides["a"].at(t);
        assert_eq!([1000.0, 1050.0, 1100.0, 5000.0].map(|t| at(&b, t)), [0.0, 0.5, 1.0, 1.0]);
        // 滑到一半又变了：从现在的长度接着滑
        b.set_at([bar("a", 0)].iter(), 1050.0);
        assert_eq!([1050.0, 1100.0, 1150.0].map(|t| at(&b, t)), [0.5, 0.25, 0.0]);
        b.set_at([].iter(), 1200.0);
        assert!(b.slides.is_empty());
    }

    // commands-display / 画血条 / 太多条
    #[test]
    fn stops_at_a_third_of_the_screen() {
        let mut b = Bars::default();
        let many: Vec<BossBar> = (0..20).map(|i| bar(&format!("b{i}"), 1)).collect();
        b.set_at(many.iter(), 0.0);
        let rows = |h| b.rows(h).map(|r| r.1).collect::<Vec<_>>();
        // 240/3 = 80：12、31、50、69，下一条 88 不画
        assert_eq!(rows(240.0), [12.0, 31.0, 50.0, 69.0]);
        assert_eq!(rows(207.0), [12.0, 31.0, 50.0], "正好等于三分之一（69）的不画");
        assert_eq!(rows(30.0), [12.0], "再矮也画第一条");
    }

    #[test]
    fn filled_like_lerp_discrete() {
        assert_eq!([0.0, 0.001, 0.25, 0.5, 1.0].map(filled), [0.0, 1.0, 46.0, 91.0, 182.0]);
    }

    // commands-display / 定位栏 / 正前方
    #[test]
    fn dot_columns() {
        // 427 宽：(427-9)/2 = 209；栏从 (427-182)/2 = 122 起，正中就是 209
        assert_eq!(dot_x(427.0, 0.0), 209.0);
        assert_eq!((dot_x(427.0, 60.0), dot_x(427.0, -59.99)), (295.0, 122.0));
    }

    #[test]
    fn style_sprite_by_distance() {
        let s = |n: usize| Style { near_distance: 128, far_distance: 332, sprites: (0..n).map(|i| i.to_string()).collect() };
        let pick = |n, d| s(n).sprite(d).to_string();
        assert_eq!([0.0, 127.9, 128.0, 229.9, 230.1, 331.9, 332.0].map(|d| pick(4, d)), ["0", "0", "1", "1", "2", "2", "3"]);
        assert_eq!([0.0, 200.0, 400.0].map(|d| pick(3, d)), ["0", "1", "2"]);
        assert_eq!([0.0, 200.0, 400.0].map(|d| pick(1, d)), ["0", "0", "0"]);
    }
}
