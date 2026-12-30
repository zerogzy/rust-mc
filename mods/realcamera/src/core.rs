//! 镜头摆在哪（原件 `RealCameraCore`、`BindingContext`、`DisableHelper`、`MathUtil`）。

use modapi::client::camera::{CameraBody, CameraScene, CameraView, EulerRot, Mat3, Mat4, Quat, Vec3};
use modapi::{DVec3, Stack};

use crate::config::{Config, Target};

/// 物品名字对不对得上一条规则：* 是通配，# 开头是标签。
fn matches(item: &Stack, rule: &str) -> bool {
    if let Some(tag) = rule.strip_prefix('#') {
        return modapi::item_tag(item, tag);
    }
    let name = format!("minecraft:{}", item.name());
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

#[derive(Default)]
pub struct State {
    pub cfg: Config,
    smooth: Option<Frame>,
    /// 最后一次在爬的时刻。
    crawled: Option<u32>,
}

/// 原版第一人称相机的朝向。
fn facing(y_rot: f32, x_rot: f32, roll: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, std::f32::consts::PI - y_rot.to_radians(), -x_rot.to_radians(), -roll.to_radians())
}

fn holding(rules: &[String], s: &CameraScene) -> bool {
    s.held.iter().flatten().any(|i| rules.iter().any(|r| matches(i, r)))
}

impl State {
    /// DisableHelper.MAIN_FEATURE。
    fn blocked(&mut self, s: &CameraScene) -> bool {
        let off = self.cfg.off().clone();
        if s.spectator || off.sneaking && s.crouching {
            return true;
        }
        if off.crawling {
            if s.crawling {
                self.crawled = Some(s.tick_count);
            }
            if self.crawled.is_some_and(|t| s.tick_count.wrapping_sub(t) <= off.exit_tick) {
                return true;
            }
            self.crawled = None;
        }
        !self.cfg.is_classic && (off.gliding && s.gliding || holding(&self.cfg.off_items, s))
    }

    pub fn reset(&mut self) {
        self.smooth = None;
    }

    /// 每帧算一次（物理跑完、画之前）。
    pub fn update(&mut self, s: &CameraScene) -> Option<CameraView> {
        if !self.cfg.enabled || self.blocked(s) {
            self.reset();
            return None;
        }
        let eye = Vec3::new(0.0, s.eye_height, 0.0);
        let draw = self.cfg.render_model;
        let aim_from_eye = self.cfg.dynamic_crosshair;
        if self.cfg.is_classic {
            self.smooth = None;
            let c = &self.cfg.classic;
            // Camera.move(前, 上, 右)；配置里第三个数是往左
            let step = |v: [f32; 3]| Vec3::new(-v[2], v[1], -v[0]) * c.scale;
            let [pitch, yaw, roll] = c.angle;
            let center = eye + facing(s.y_rot, 0.0, 0.0) * step(c.center);
            let (y, x) = (s.y_rot - yaw, s.x_rot + pitch);
            let at = clip(s, eye, center + facing(y, x, 0.0) * step(c.camera));
            let body = if draw { CameraBody::Whole } else { CameraBody::Hands };
            return Some(CameraView { shift: at - eye, rotation: facing(y, x, roll), aim_from_eye, aim_along_camera: true, body });
        }
        let t = self.cfg.target();
        let last = Frame::on_head(&s.head).offset(t);
        let now = self.smooth.map_or(last, |f| f.toward(last, 1.0 - self.cfg.move_smooth, 1.0 - self.cfg.turn_smooth));
        self.smooth = Some(now);
        let pick = |on: bool, a: f32, b: f32| if on { a } else { b };
        let raw = Vec3::new(pick(t.bind_x, now.at.x, eye.x), pick(t.bind_y, now.at.y, eye.y), pick(t.bind_z, now.at.z, eye.z));
        let start = eye.with_y(raw.y.clamp(0.1, (s.bb_height - 0.1).max(0.1)));
        let at = clip(s, start, raw);
        let q = if t.bind_rotation { now.camera() } else { facing(s.y_rot, s.x_rot, 0.0) };
        // 身体按没平滑过的头摆，所以相对镜头不会晃
        let body = if draw && !holding(&self.cfg.hand_items, s) {
            CameraBody::Bound { place: Mat4::from_quat(q * last.camera().conjugate()) * Mat4::from_translation(-last.at), back: q * Vec3::Z, depth: t.depth }
        } else {
            CameraBody::Hands
        };
        Some(CameraView { shift: at - eye, rotation: q, aim_from_eye, aim_along_camera: t.bind_rotation, body })
    }
}

/// 从 start 挪到 at，路上有方块就停在前面（clipToSpace）。
fn clip(s: &CameraScene, start: Vec3, at: Vec3) -> Vec3 {
    let mut offset = (at - start).as_dvec3();
    let from = s.feet + start.as_dvec3();
    let depth = (0.05 + s.fov * (0.0001 + 0.000005 * s.fov)) as f64;
    for i in 0..8 {
        let o = DVec3::new(((i & 1) * 2 - 1) as f64, ((i >> 1 & 1) * 2 - 1) as f64, ((i >> 2 & 1) * 2 - 1) as f64) * depth;
        if let Some(hit) = (s.clip)(from + o, from + o + offset) {
            let (d, l) = (hit.distance(from + o), offset.length());
            if d < l {
                offset *= d / l;
            }
        }
    }
    start + offset.as_vec3()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(clip: &dyn Fn(DVec3, DVec3) -> Option<DVec3>) -> CameraScene<'_> {
        CameraScene {
            partial_tick: 1.0,
            tick_count: 0,
            feet: DVec3::new(0.5, 64.0, 0.5),
            eye_height: 1.62,
            bb_height: 1.8,
            x_rot: 0.0,
            y_rot: 90.0,
            head: Mat4::IDENTITY,
            spectator: false,
            crouching: false,
            crawling: false,
            gliding: false,
            held: [const { None }; 2],
            fov: 70.0,
            clip,
        }
    }

    fn on() -> State {
        State { cfg: Config { enabled: true, ..Default::default() }, ..Default::default() }
    }

    #[test]
    fn stays_out_of_walls() {
        let mut st = on();
        st.cfg.is_classic = true;
        st.cfg.classic.angle = [0.0; 3];
        // 朝西看：镜头往东退 4 格，x = 2 有墙
        let free = st.update(&scene(&|_, _| None)).unwrap().shift;
        let wall = |a: DVec3, b: DVec3| (a.x < 2.0 && b.x > 2.0).then(|| a.lerp(b, (2.0 - a.x) / (b.x - a.x)));
        let near = st.update(&scene(&wall)).unwrap().shift;
        assert!(free.x > 3.9 && near.x < 1.5 && near.x > 1.0, "{free} {near}");
    }

    #[test]
    fn rules() {
        let of = |n: &str| Stack::named(n, 1).unwrap();
        assert!(matches(&of("filled_map"), "minecraft:filled_map"));
        assert!(matches(&of("iron_sword"), "minecraft:*sword") && matches(&of("iron_sword"), "*") && matches(&of("iron_sword"), "minecraft:iron*"));
        assert!(!matches(&of("iron_sword"), "minecraft:*axe") && !matches(&of("iron_sword"), "minecraft:iron"));
        assert!(matches(&of("oak_planks"), "#minecraft:planks") && !matches(&of("iron_sword"), "#minecraft:planks"));
        // 不是方块的物品：物品标签 coals；方块标签 beds 只按方块查
        assert!(matches(&of("coal"), "#minecraft:coals") && matches(&of("coal"), "#coals") && !matches(&of("coal"), "#beds"));
        assert!(matches(&of("red_bed"), "#beds"));
    }

    #[test]
    fn crawling_delay() {
        let mut st = on();
        st.cfg.off.crawling = true;
        let none = |_: DVec3, _: DVec3| None;
        let mut at = |crawling, tick_count| st.update(&CameraScene { crawling, tick_count, ..scene(&none) }).is_some();
        assert!(!at(true, 100));
        assert!(!at(false, 113));
        assert!(at(false, 114));
    }

    #[test]
    fn off_when_told() {
        let none = |_: DVec3, _: DVec3| None;
        let mut st = on();
        assert!(st.update(&scene(&none)).is_some());
        assert!(st.update(&CameraScene { spectator: true, ..scene(&none) }).is_none());
        // 潜行、滑翔默认照用，配置了才不用
        for (s, off) in [(CameraScene { crouching: true, ..scene(&none) }, 0), (CameraScene { gliding: true, ..scene(&none) }, 1)] {
            st.cfg.off = Default::default();
            assert!(st.update(&s).is_some());
            *(if off == 0 { &mut st.cfg.off.sneaking } else { &mut st.cfg.off.gliding }) = true;
            assert!(st.update(&s).is_none());
        }
        // 拿着地图照旧画手；写进 off_items 就整个不用
        let map = CameraScene { held: [Stack::named("filled_map", 1), None], ..scene(&none) };
        assert_eq!(st.update(&map).unwrap().body, CameraBody::Hands);
        st.cfg.off_items.push("minecraft:filled_map".into());
        assert!(st.update(&map).is_none());
    }
}
