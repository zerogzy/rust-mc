//! 真实第一人称：镜头长在玩家头上，低头能看到自己的身体。
//! 移植自 Real Camera（xTracr，MIT，许可证在 data/LICENSE-RealCamera.txt）。
//!
//! 原模组为了认各种改过的玩家模型，每帧把模型画一遍、按贴图坐标找脸在哪；这里只有一种模型，
//! 直接用算好的头部矩阵（和它默认配置选的是同一个点：脸正面中间偏下），所以没有那个选点界面。

use glam::{DVec3, EulerRot, Mat3, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use sim::collide::{Blocks, raycast};
use sim::player::{GameMode, Player};

use crate::blockitem::Verts;
use crate::interact::Look;

/// 镜头跟着头的哪些部分走，再偏多少（BindTarget + OffsetConfig）。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Target {
    pub bind_x: bool,
    pub bind_y: bool,
    pub bind_z: bool,
    pub bind_rotation: bool,
    pub scale: f32,
    /// 前、上、左。
    pub offset: [f32; 3],
    /// 俯仰、偏航、翻滚（度）。
    pub angle: [f32; 3],
    /// 离镜头平面比这还近的面不画。
    pub depth: f32,
}

impl Default for Target {
    fn default() -> Self {
        Self { bind_x: false, bind_y: true, bind_z: false, bind_rotation: false, scale: 1.0, offset: [-0.1, 0.0, 0.0], angle: [0.0; 3], depth: 0.2 }
    }
}

/// 什么时候先不用。
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Off {
    pub sneaking: bool,
    pub crawling: bool,
    pub gliding: bool,
    /// 爬完以后再等几刻。
    pub exit_tick: u32,
}

impl Default for Off {
    fn default() -> Self {
        Self { sneaking: false, crawling: false, gliding: false, exit_tick: 13 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Classic {
    pub off: Off,
    pub scale: f32,
    pub camera: [f32; 3],
    pub center: [f32; 3],
    pub angle: [f32; 3],
    /// 调整键调哪个：0 镜头 1 旋转中心 2 角度。
    pub adjust: u8,
}

impl Default for Classic {
    fn default() -> Self {
        Self { off: Off::default(), scale: 8.0, camera: [-0.5, 0.04, -0.15], center: [0.0; 3], angle: [0.0, 18.0, 0.0], adjust: 0 }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    pub enabled: bool,
    pub is_classic: bool,
    pub dynamic_crosshair: bool,
    pub render_model: bool,
    pub adjust_step: f32,
    pub off: Off,
    /// 调整键调偏移（否则调角度）。
    pub adjust_offset: bool,
    /// 0 = 自动（优先级最高的，也就是第一个）。
    pub index: usize,
    pub move_smooth: f32,
    pub turn_smooth: f32,
    pub targets: [Target; 2],
    pub classic: Classic,
    /// 拿着这些东西时整个不用 / 不画身体（支持 * 通配和 #标签）。
    pub off_items: Vec<String>,
    pub hand_items: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            is_classic: false,
            dynamic_crosshair: false,
            render_model: true,
            adjust_step: 0.01,
            off: Off::default(),
            adjust_offset: true,
            index: 0,
            move_smooth: 0.4,
            turn_smooth: 0.4,
            targets: [Target::default(), Target { bind_x: true, bind_z: true, bind_rotation: true, ..Target::default() }],
            classic: Classic::default(),
            off_items: Vec::new(),
            hand_items: vec!["minecraft:filled_map".into()],
        }
    }
}

fn degrees(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

impl Config {
    pub fn target(&self) -> &Target {
        &self.targets[self.index.saturating_sub(1).min(1)]
    }

    fn target_mut(&mut self) -> &mut Target {
        &mut self.targets[self.index.saturating_sub(1).min(1)]
    }

    fn off(&self) -> &Off {
        if self.is_classic { &self.classic.off } else { &self.off }
    }

    fn off_mut(&mut self) -> &mut Off {
        if self.is_classic { &mut self.classic.off } else { &mut self.off }
    }

    /// 读进来的、调过的数都收回到范围里。
    pub fn clamp(&mut self) {
        self.adjust_step = self.adjust_step.clamp(0.0, 1.0);
        self.index = self.index.min(2);
        self.move_smooth = self.move_smooth.clamp(0.0, 0.9);
        self.turn_smooth = self.turn_smooth.clamp(0.0, 0.9);
        for o in [&mut self.off, &mut self.classic.off] {
            o.exit_tick = o.exit_tick.min(40);
        }
        for t in &mut self.targets {
            t.offset = t.offset.map(|v| v.clamp(-1.0, 1.0));
            t.angle = t.angle.map(degrees);
            t.scale = t.scale.clamp(0.0, 64.0);
            t.depth = t.depth.clamp(0.0, 1.0);
        }
        let c = &mut self.classic;
        c.scale = c.scale.clamp(0.0, 64.0);
        c.camera = c.camera.map(|v| v.clamp(-1.0, 1.0));
        c.center = c.center.map(|v| v.clamp(-1.0, 1.0));
        c.angle = c.angle.map(degrees);
        c.adjust = c.adjust.min(2);
    }

    /// 调整键：axis 0 前后 1 上下 2 左右，dir = ±1。
    pub fn adjust(&mut self, axis: usize, dir: f32) {
        let step = self.adjust_step * dir;
        // 调角度时：前后 = 翻滚，上下 = 偏航，左右 = 俯仰（和原模组一样）
        let turn = [2, 1, 0][axis];
        if self.is_classic {
            let c = &mut self.classic;
            match c.adjust {
                1 => c.center[axis] += step,
                2 => c.angle[turn] += step * 100.0,
                _ => c.camera[axis] += step,
            }
        } else if self.adjust_offset {
            self.target_mut().offset[axis] += step;
        } else {
            self.target_mut().angle[turn] += step * 100.0;
        }
        self.clamp();
    }

    pub fn cycle_adjust(&mut self) {
        if self.is_classic {
            self.classic.adjust = (self.classic.adjust + 1) % 3;
        } else {
            self.adjust_offset = !self.adjust_offset;
        }
    }
}

/// 物品名字对不对得上一条规则：* 是通配，# 开头是标签。
fn matches(id: world::BlockId, rule: &str) -> bool {
    if let Some(tag) = rule.strip_prefix('#') {
        return world::blocks::reg().tag(id, tag.strip_prefix("minecraft:").unwrap_or(tag));
    }
    let name = format!("minecraft:{}", sim::item::name(id));
    let mut parts = rule.split('*');
    let Some(mut rest) = name.strip_prefix(parts.next().unwrap_or("")) else { return false };
    let parts: Vec<&str> = parts.collect();
    let Some((last, mid)) = parts.split_last() else { return rest.is_empty() };
    for m in mid {
        match rest.find(m) {
            Some(i) => rest = &rest[i + m.len()..],
            None => return false,
        }
    }
    rest.ends_with(last)
}

/// 位置 + 朝向（ReferenceFrame）：三根轴是左、上、前；位置相对玩家脚底。
#[derive(Clone, Copy, Debug)]
struct Frame {
    at: Vec3,
    q: Quat,
}

impl Frame {
    /// 脸上的那个点：原模组默认选的贴图坐标 (0.1875, 0.2)，脸正中、从头顶往下 4.8 像素。
    fn on_head(head: &Mat4) -> Self {
        let at = head.transform_point3(Vec3::new(0.0, -3.2, -4.0) / 16.0);
        let f = head.transform_vector3(Vec3::NEG_Z).normalize();
        let x = head.transform_vector3(Vec3::NEG_Y).cross(f).normalize();
        Self { at, q: Quat::from_mat3(&Mat3::from_cols(x, f.cross(x), f)) }
    }

    fn offset(self, t: &Target) -> Self {
        let [x, y, z] = t.offset;
        let [pitch, yaw, roll] = t.angle.map(f32::to_radians);
        Self { at: self.at + self.q * (Vec3::new(z, y, x) * t.scale), q: (self.q * Quat::from_euler(EulerRot::YXZ, yaw, pitch, roll)).normalize() }
    }

    fn toward(self, to: Self, move_k: f32, turn_k: f32) -> Self {
        Self { at: self.at.lerp(to.at, move_k), q: self.q.slerp(to.q, turn_k).normalize() }
    }

    /// 相机的轴是右、上、后。
    fn camera(&self) -> Quat {
        self.q * Quat::from_rotation_y(std::f32::consts::PI)
    }
}

/// 第一人称时身体怎么画。
#[derive(Clone, Copy)]
pub enum Body {
    /// 不画身体，照旧画手。
    Hands,
    /// 绑在镜头上：玩家脚底坐标 → 相机坐标；比 depth 还近的面不画；不画头。
    Bound { place: Mat4, back: Vec3, depth: f32 },
    /// 经典模式：整个人照常画。
    Whole,
}

/// 这一帧的镜头。
#[derive(Clone, Copy)]
pub struct View {
    /// 相机比原版眼睛挪了多少。
    pub shift: Vec3,
    pub q: Quat,
    /// 镜头方向不是玩家自己的视线（绑了旋转，或者经典模式）。
    turned: bool,
    pub body: Body,
}

/// 画一帧要知道的。
pub struct Scene<'a> {
    pub player: &'a Player,
    pub pt: f32,
    pub attack: f32,
    /// 主手、副手。
    pub held: [Option<world::BlockId>; 2],
    /// 视角（度）。
    pub fov: f32,
}

#[derive(Default)]
pub struct State {
    pub cfg: Config,
    pub view: Option<View>,
    smooth: Option<Frame>,
    /// 最后一次在爬的时刻。
    crawled: Option<u32>,
}

/// 原版第一人称相机的朝向。
fn facing(y_rot: f32, x_rot: f32, roll: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, std::f32::consts::PI - y_rot.to_radians(), -x_rot.to_radians(), -roll.to_radians())
}

fn holding(rules: &[String], s: &Scene) -> bool {
    s.held.iter().flatten().any(|&id| rules.iter().any(|r| matches(id, r)))
}

impl State {
    /// DisableHelper.MAIN_FEATURE。
    fn blocked(&mut self, s: &Scene) -> bool {
        let (p, off) = (s.player, self.cfg.off().clone());
        if p.mode == GameMode::Spectator || off.sneaking && p.is_crouching_pose() {
            return true;
        }
        if off.crawling {
            if p.is_crawling_pose() {
                self.crawled = Some(p.tick_count);
            }
            if self.crawled.is_some_and(|t| p.tick_count.wrapping_sub(t) <= off.exit_tick) {
                return true;
            }
            self.crawled = None;
        }
        !self.cfg.is_classic && (off.gliding && p.gliding > 0 || holding(&self.cfg.off_items, s))
    }

    /// 每帧算一次（物理跑完、画之前）。first = 第一人称、没在睡觉。
    pub fn update(&mut self, first: bool, w: &impl Blocks, s: &Scene) {
        if !self.cfg.enabled || !first || self.blocked(s) {
            (self.view, self.smooth) = (None, None);
            return;
        }
        let p = s.player;
        let eye = Vec3::new(0.0, p.eye_height_at(s.pt), 0.0);
        let feet = p.pos_at(s.pt as f64);
        let draw = self.cfg.render_model;
        if self.cfg.is_classic {
            self.smooth = None;
            let c = &self.cfg.classic;
            // Camera.move(前, 上, 右)；配置里第三个数是往左
            let step = |v: [f32; 3]| Vec3::new(-v[2], v[1], -v[0]) * c.scale;
            let [pitch, yaw, roll] = c.angle;
            let center = eye + facing(p.y_rot, 0.0, 0.0) * step(c.center);
            let (y, x) = (p.y_rot - yaw, p.x_rot + pitch);
            let at = center + facing(y, x, 0.0) * step(c.camera);
            let at = clip(w, feet, eye, at, s.fov);
            self.view = Some(View { shift: at - eye, q: facing(y, x, roll), turned: true, body: if draw { Body::Whole } else { Body::Hands } });
            return;
        }
        let t = self.cfg.target();
        let last = Frame::on_head(&crate::player_model::pose(p, s.pt, s.attack, s.held[0].is_some(), false).head()).offset(t);
        let now = self.smooth.map_or(last, |f| f.toward(last, 1.0 - self.cfg.move_smooth, 1.0 - self.cfg.turn_smooth));
        self.smooth = Some(now);
        let pick = |on: bool, a: f32, b: f32| if on { a } else { b };
        let raw = Vec3::new(pick(t.bind_x, now.at.x, eye.x), pick(t.bind_y, now.at.y, eye.y), pick(t.bind_z, now.at.z, eye.z));
        let b = p.bbox();
        let start = eye.with_y(raw.y.clamp(0.1, ((b.max.y - b.min.y) as f32 - 0.1).max(0.1)));
        let at = clip(w, feet, start, raw, s.fov);
        let q = if t.bind_rotation { now.camera() } else { facing(p.y_rot, p.x_rot, 0.0) };
        // 身体按没平滑过的头摆，所以相对镜头不会晃
        let body = if draw && !holding(&self.cfg.hand_items, s) {
            Body::Bound { place: Mat4::from_quat(q * last.camera().conjugate()) * Mat4::from_translation(-last.at), back: q * Vec3::Z, depth: t.depth }
        } else {
            Body::Hands
        };
        self.view = Some(View { shift: at - eye, q, turned: t.bind_rotation, body });
    }

    /// 准星从镜头出去时用的（动态准星开着就还是从眼睛出去）。
    pub fn look(&self, p: &Player, pt: f32) -> Option<Look> {
        let v = self.view.filter(|_| !self.cfg.dynamic_crosshair)?;
        let shift = v.shift + Vec3::Y * (p.eye_height_at(pt) - p.eye_height_target());
        Some(Look { shift: shift.as_dvec3(), dir: if v.turned { v.q * Vec3::NEG_Z } else { p.look_vector() }.as_dvec3() })
    }
}

/// 从 start 挪到 at，路上有方块就停在前面（clipToSpace）。
fn clip(w: &impl Blocks, feet: DVec3, start: Vec3, at: Vec3, fov: f32) -> Vec3 {
    let mut offset = (at - start).as_dvec3();
    let from = feet + start.as_dvec3();
    let depth = (0.05 + fov * (0.0001 + 0.000005 * fov)) as f64;
    for i in 0..8 {
        let o = DVec3::new(((i & 1) * 2 - 1) as f64, ((i >> 1 & 1) * 2 - 1) as f64, ((i >> 2 & 1) * 2 - 1) as f64) * depth;
        if let Some(hit) = raycast(w, from + o, from + o + offset) {
            let (d, l) = (hit.distance(from + o), offset.length());
            if d < l {
                offset *= d / l;
            }
        }
    }
    start + offset.as_vec3()
}

/// 把脚底坐标里的身体摆到镜头前，整个面都贴着镜头的不画（RealCameraCore.renderCameraEntity）。
pub fn attach(body: Verts, out: &mut Verts, place: &Mat4, back: Vec3, depth: f32) {
    for (from, to) in [(body.solid, &mut out.solid), (body.glass, &mut out.glass)] {
        for face in from.chunks_exact(6) {
            let at: [Vec3; 6] = std::array::from_fn(|i| place.transform_point3(Vec3::from(face[i].pos)));
            if at.iter().all(|p| p.dot(back) > -depth) {
                continue;
            }
            for (v, p) in face.iter().zip(at) {
                to.push(gfx::EntityVertex { pos: p.to_array(), normal: place.transform_vector3(Vec3::from(v.normal)).to_array(), ..*v });
            }
        }
    }
    // 背着、挂着的枪
    // 护甲：贴着镜头的骨头不画（头盔）
    out.geos.extend(body.geos.into_iter().map(|g| {
        let mats: Vec<Mat4> = g.mats.iter().map(|m| *place * *m).collect();
        let show = g.show.iter().zip(&mats).map(|(s, m)| *s && m.w_axis.truncate().dot(back) <= -depth).collect();
        crate::blockitem::Geo { mats, show, ..g }
    }));
    out.solids.extend(body.solids.into_iter().map(|s| crate::blockitem::Solid { at: *place * s.at, ..s }).filter(|s| s.at.w_axis.truncate().dot(back) <= -depth));
}

// ---------- 设置界面 ----------

/// 设置页上的一项；绑定模式和经典模式各自的数共用一个名字，改的是当前模式那份。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Enabled,
    Classic,
    Dynamic,
    Model,
    Step,
    OffSneak,
    OffCrawl,
    OffGlide,
    ExitTick,
    Index,
    Adjust,
    MoveSmooth,
    TurnSmooth,
    BindX,
    BindY,
    BindZ,
    BindTurn,
    Scale,
    Offset(usize),
    Center(usize),
    Angle(usize),
    Depth,
}

const AXES: [&str; 3] = ["X（前后）", "Y（上下）", "Z（左右）"];
const ANGLES: [&str; 3] = ["俯仰角", "偏航角", "翻滚角"];

impl Config {
    pub fn toggle(&mut self, i: Item) -> Option<&mut bool> {
        Some(match i {
            Item::Enabled => &mut self.enabled,
            Item::Classic => &mut self.is_classic,
            Item::Dynamic => &mut self.dynamic_crosshair,
            Item::Model => &mut self.render_model,
            Item::OffSneak => &mut self.off_mut().sneaking,
            Item::OffCrawl => &mut self.off_mut().crawling,
            Item::OffGlide => &mut self.off.gliding,
            Item::BindX => &mut self.target_mut().bind_x,
            Item::BindY => &mut self.target_mut().bind_y,
            Item::BindZ => &mut self.target_mut().bind_z,
            Item::BindTurn => &mut self.target_mut().bind_rotation,
            _ => return None,
        })
    }

    pub fn cycle(&mut self, i: Item, dir: i32) {
        match i {
            Item::Index => self.index = (self.index as i32 + dir).rem_euclid(3) as usize,
            Item::Adjust if self.is_classic && dir < 0 => self.classic.adjust = (self.classic.adjust + 2) % 3,
            Item::Adjust => self.cycle_adjust(),
            _ => {}
        }
    }

    /// 滑块管的数和 (最小, 最大, 一格)。
    fn number(&mut self, i: Item) -> Option<(&mut f32, [f32; 3])> {
        let classic = self.is_classic;
        Some(match i {
            Item::Step => (&mut self.adjust_step, [0.0, 1.0, 0.01]),
            Item::MoveSmooth => (&mut self.move_smooth, [0.0, 0.9, 0.01]),
            Item::TurnSmooth => (&mut self.turn_smooth, [0.0, 0.9, 0.01]),
            Item::Scale if classic => (&mut self.classic.scale, [0.0, 64.0, 0.5]),
            Item::Scale => (&mut self.target_mut().scale, [0.0, 4.0, 0.05]),
            Item::Offset(k) if classic => (&mut self.classic.camera[k], [-1.0, 1.0, 0.01]),
            Item::Offset(k) => (&mut self.target_mut().offset[k], [-1.0, 1.0, 0.01]),
            Item::Center(k) => (&mut self.classic.center[k], [-1.0, 1.0, 0.01]),
            Item::Angle(k) if classic => (&mut self.classic.angle[k], [-180.0, 180.0, 1.0]),
            Item::Angle(k) => (&mut self.target_mut().angle[k], [-180.0, 180.0, 1.0]),
            Item::Depth => (&mut self.target_mut().depth, [0.0, 1.0, 0.01]),
            _ => return None,
        })
    }

    pub fn slider(&self, i: Item) -> Option<f32> {
        if i == Item::ExitTick {
            return Some(self.off().exit_tick as f32 / 40.0);
        }
        self.clone().number(i).map(|(v, [a, b, _])| ((*v - a) / (b - a)).clamp(0.0, 1.0))
    }

    pub fn set_slider(&mut self, i: Item, s: f32) {
        if i == Item::ExitTick {
            self.off_mut().exit_tick = (s * 40.0).round() as u32;
        } else if let Some((v, [a, b, step])) = self.number(i) {
            // 乘了再取整再除：存下来的是 0.04 而不是 0.0399999
            let n = (1.0 / step).round();
            *v = ((a + (b - a) * s) * n).round() / n;
        }
    }

    /// 滑块一格有多宽。
    pub fn notch(&self, i: Item) -> f32 {
        self.clone().number(i).map_or(1.0 / 40.0, |(_, [a, b, step])| step / (b - a))
    }

    /// (名字, 值)；开关的值由调用的地方翻译。
    pub fn label(&self, i: Item) -> (String, String) {
        let name = match i {
            Item::Enabled => "开启功能".into(),
            Item::Classic => "经典模式".into(),
            Item::Dynamic => "动态十字准心".into(),
            Item::Model => "渲染玩家模型".into(),
            Item::Step => "调整步长".into(),
            Item::OffSneak => "潜行时禁用".into(),
            Item::OffCrawl => "爬行时禁用".into(),
            Item::OffGlide => "滑翔时禁用".into(),
            Item::ExitTick => "退出延迟".into(),
            Item::Index => "当前配置".into(),
            Item::Adjust => "调整键调".into(),
            Item::MoveSmooth => "位移平滑系数".into(),
            Item::TurnSmooth => "旋转平滑系数".into(),
            Item::BindX => "绑定 X".into(),
            Item::BindY => "绑定 Y".into(),
            Item::BindZ => "绑定 Z".into(),
            Item::BindTurn => "绑定旋转".into(),
            Item::Scale => "缩放比例".into(),
            Item::Offset(k) | Item::Center(k) => AXES[k].into(),
            Item::Angle(k) => ANGLES[k].into(),
            Item::Depth => "贴脸不画距离".into(),
        };
        let value = match i {
            Item::ExitTick => format!("{} 刻", self.off().exit_tick),
            Item::Index => ["自动", "1 跟高度", "2 全跟随"][self.index.min(2)].into(),
            Item::Adjust if self.is_classic => ["镜头", "旋转中心", "角度"][self.classic.adjust.min(2) as usize].into(),
            Item::Adjust => if self.adjust_offset { "偏移" } else { "角度" }.into(),
            _ => self.clone().number(i).map_or(String::new(), |(v, r)| if r[2] >= 1.0 { format!("{v:.0}°") } else { format!("{v:.2}") }),
        };
        (name, value)
    }

    pub fn tooltip(i: Item) -> Option<&'static str> {
        Some(match i {
            Item::Enabled => "镜头长在头上，低头能看到自己的身体。",
            Item::Classic => "经典模式只对镜头的位置和旋转做简单的修改。",
            Item::Dynamic => "打开后十字准心会跟着玩家的视线移动，打到哪里和原版一样。",
            Item::Model => "在第一人称视角下画出玩家模型。",
            Item::Step => "每按一次调整键调多少（角度是它的 100 倍）。",
            Item::ExitTick => "停止爬行后过多久重新启用（1 刻 = 0.05 秒）。",
            Item::Index => "自动 = 1。1：只有高度跟着头走。2：位置和旋转全跟着头走，动作更真实也更晃。",
            Item::MoveSmooth => "镜头位移平滑系数，越大越平滑。",
            Item::TurnSmooth => "镜头旋转平滑系数，越大越平滑。",
            Item::BindX | Item::BindY | Item::BindZ | Item::BindTurn => "关掉以后镜头的这一项不跟着头走，保持原版。",
            Item::Scale => "控制偏移量的大小。",
            Item::Center(_) => "旋转中心相对头部的偏移。",
            Item::Depth => "离镜头比这还近的面不画。",
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use world::{AIR, BlockId, STONE};

    /// y < 64 是石头，x ≥ wall 也是。
    struct Room(i32);
    impl Blocks for Room {
        fn block(&self, x: i32, y: i32, _: i32) -> BlockId {
            if y < 64 || x >= self.0 { STONE } else { AIR }
        }
        fn column_loaded(&self, _: i32, _: i32) -> bool {
            true
        }
    }

    fn run(st: &mut State, w: &Room, p: &Player) -> View {
        st.update(true, w, &Scene { player: p, pt: 1.0, attack: 0.0, held: [None; 2], fov: 70.0 });
        st.view.unwrap()
    }

    fn on() -> State {
        State { cfg: Config { enabled: true, ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn sits_on_the_head() {
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let w = Room(1000);
        // 默认只跟高度：水平位置和朝向还是原版的
        let v = run(&mut on(), &w, &p);
        assert!(v.shift.x.abs() < 1e-5 && v.shift.z.abs() < 1e-5 && v.shift.y.abs() < 0.2, "{}", v.shift);
        // 全跟随：站着时朝向和原版一样，位置在脸前面一点
        let mut st = on();
        st.cfg.index = 2;
        for (yaw, pitch) in [(0.0, 0.0), (90.0, 0.0), (-135.0, 40.0)] {
            (p.y_rot, p.x_rot) = (yaw, pitch);
            (p.y_head_rot, p.y_head_rot_o, p.y_body_rot, p.y_body_rot_o) = (yaw, yaw, yaw, yaw);
            st.smooth = None;
            let v = run(&mut st, &w, &p);
            assert!(v.q.dot(facing(yaw, pitch, 0.0)).abs() > 0.9999, "{yaw} {pitch}");
            let ahead = v.shift.dot(v.q * Vec3::NEG_Z);
            assert!((-0.1..0.4).contains(&ahead), "{ahead}");
            // 身体在镜头下面
            let Body::Bound { place, .. } = v.body else { panic!() };
            assert!((-1.8..-1.3).contains(&place.transform_point3(Vec3::ZERO).y));
        }
    }

    #[test]
    fn stays_out_of_walls() {
        let mut st = on();
        st.cfg.is_classic = true;
        // 朝西看：镜头往东退 4 格，x = 2 有墙
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        (p.y_rot, st.cfg.classic.angle) = (90.0, [0.0; 3]);
        let free = run(&mut st, &Room(1000), &p).shift;
        let near = run(&mut st, &Room(2), &p).shift;
        assert!(free.x > 3.9 && near.x < 1.5 && near.x > 1.0, "{free} {near}");
    }

    #[test]
    fn rules() {
        let id = |n: &str| sim::item::Stack::named(n, 1).unwrap().id;
        assert!(matches(id("filled_map"), "minecraft:filled_map"));
        assert!(matches(id("iron_sword"), "minecraft:*sword") && matches(id("iron_sword"), "*") && matches(id("iron_sword"), "minecraft:iron*"));
        assert!(!matches(id("iron_sword"), "minecraft:*axe") && !matches(id("iron_sword"), "minecraft:iron"));
    }

    #[test]
    fn crawling_delay() {
        let mut st = on();
        st.cfg.off.crawling = true;
        let mut p = Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
        let s = |p: &Player, st: &mut State| st.blocked(&Scene { player: p, pt: 0.0, attack: 0.0, held: [None; 2], fov: 70.0 });
        p.pose = sim::player::Pose::Crawling;
        p.tick_count = 100;
        assert!(s(&p, &mut st));
        p.pose = sim::player::Pose::Standing;
        p.tick_count = 113;
        assert!(s(&p, &mut st));
        p.tick_count = 114;
        assert!(!s(&p, &mut st));
    }

    #[test]
    fn sliders_round_trip() {
        let mut c = Config::default();
        c.set_slider(Item::Offset(1), 0.52);
        assert_eq!(c.targets[0].offset[1], 0.04);
        c.adjust(0, 1.0);
        assert!((c.targets[0].offset[0] + 0.09).abs() < 1e-6);
        c.is_classic = true;
        (0..2).for_each(|_| c.cycle_adjust());
        c.adjust(1, -1.0);
        assert!((c.classic.angle[1] - 17.0).abs() < 1e-4);
    }
}
