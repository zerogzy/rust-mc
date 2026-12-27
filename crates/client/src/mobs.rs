//! 把动物摆成姿势：每帧给看得见的动物算骨头矩阵，按模型分组交给 gfx::mobs 一次画完。
//! 模型和动作照 Better Animal Models / Better Animals Plus 的 Model 类（数据由 tools\生物导出 生成）。

use gfx::{MobDraw, MobFrame, MobInstance, MobModels};
use glam::{DVec3, EulerRot, Mat4, Quat, Vec3};
use sim::mob::{Kind, Mob, flag};
use std::collections::HashMap;

use crate::clips::*;

/// 画多远、影子画多远（格）。
const FAR: f32 = 160.0;
const SHADOW: f32 = 48.0;
const MAX_JOINTS: usize = 40;

/// 动作里用得到的骨头，每种模型里叫法不同。
#[derive(Clone, Copy)]
enum B {
    LLeg,
    RLeg,
    LArm,
    RArm,
    Head,
    Neck,
    Body,
    Tail,
    Jaw,
    LWing,
    RWing,
    LFeather,
    RFeather,
    Teeth,
    Snout,
    LFang,
    RFang,
    LPaw,
    RPaw,
}

const NAMES: [&[&str]; 19] = [
    &["lHindLeg01", "lLeg01", "lLeg"],
    &["rHindLeg01", "rLeg01", "rLeg"],
    &["lForeleg01", "lArm01", "lArm"],
    &["rForeleg01", "rArm01", "rArm"],
    &["head"],
    &["neck", "neck01", "lowerNeck"],
    &["chest", "body", "lowerBody"],
    &["tail01", "tail"],
    &["lowerJaw", "jawLower", "lowerJawBack"],
    &["lWing01", "lWing"],
    &["rWing01", "rWing"],
    &["lWingFeathers"],
    &["rWingFeathers"],
    &["upperTeeth"],
    &["snout"],
    &["lUpperFang_r1"],
    &["rUpperFang_r1"],
    &["lForePaw"],
    &["rForePaw"],
];

/// 一段关键帧动作（原版 AnimationDefinition，都是循环的）：转多少度、挪多少像素，加在默认姿势上。
pub struct Clip {
    pub len: f32,
    pub tracks: &'static [Track],
}

pub struct Track {
    pub bone: &'static str,
    /// 挪；false = 转。
    pub shift: bool,
    /// CATMULLROM；false = 直线。
    pub smooth: bool,
    pub keys: &'static [(f32, [f32; 3])],
}

impl Track {
    /// KeyframeAnimations.animate：第 t 秒是多少。
    fn at(&self, t: f32) -> Vec3 {
        let k = self.keys;
        let i = k.partition_point(|p| p.0 < t).saturating_sub(1);
        let j = (i + 1).min(k.len() - 1);
        let f = if j == i { 0.0 } else { ((t - k[i].0) / (k[j].0 - k[i].0)).clamp(0.0, 1.0) };
        let v = |n: usize| Vec3::from(k[n].1);
        if !self.smooth {
            return v(i).lerp(v(j), f);
        }
        let (a, b, c, d) = (v(i.saturating_sub(1)), v(i), v(j), v((j + 1).min(k.len() - 1)));
        0.5 * (2.0 * b + (c - a) * f + (2.0 * a - 5.0 * b + 4.0 * c - d) * f * f + (3.0 * b - a - 3.0 * c + d) * f * f * f)
    }
}

struct Joint {
    name: String,
    parent: u8,
    /// 平移已经换成格。
    pre: Mat4,
    rest: Vec3,
    /// pre · 默认旋转，不动的骨头直接用。
    still: Mat4,
}

struct Rig {
    name: &'static str,
    joints: Vec<Joint>,
    roles: [u8; NAMES.len()],
    poses: Vec<(String, Vec<(u8, Vec3)>)>,
    first_quad: u32,
    quads: u32,
}

fn turn(r: Vec3) -> Mat4 {
    Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, r.z, r.y, r.x))
}

/// 一只动物这一帧的姿势。
struct Pose<'a> {
    rig: &'a Rig,
    rot: [Vec3; MAX_JOINTS],
    off: [Vec3; MAX_JOINTS],
    moved: u64,
    hidden: u64,
}

impl<'a> Pose<'a> {
    fn new(rig: &'a Rig) -> Self {
        let mut rot = [Vec3::ZERO; MAX_JOINTS];
        for (r, j) in rot.iter_mut().zip(&rig.joints) {
            *r = j.rest;
        }
        Self { rig, rot, off: [Vec3::ZERO; MAX_JOINTS], moved: 0, hidden: 0 }
    }

    /// 改一根骨头的旋转；这种模型没有就算了。
    fn at(&mut self, b: B, f: impl FnOnce(&mut Vec3)) {
        let i = self.rig.roles[b as usize] as usize;
        if i < MAX_JOINTS {
            self.moved |= 1 << i;
            f(&mut self.rot[i]);
        }
    }
    /// 挪一下（像素）。
    fn shift(&mut self, b: B, d: Vec3) {
        let i = self.rig.roles[b as usize] as usize;
        if i < MAX_JOINTS {
            self.moved |= 1 << i;
            self.off[i] += d / 16.0;
        }
    }
    fn hide(&mut self, b: B) {
        let i = self.rig.roles[b as usize] as usize;
        if i < MAX_JOINTS {
            self.hidden |= 1 << i;
        }
    }
    fn rest(&self, b: B) -> Vec3 {
        self.rig.joints.get(self.rig.roles[b as usize] as usize).map_or(Vec3::ZERO, |j| j.rest)
    }
    /// 整套姿势（坐、睡、开屏）。
    fn preset(&mut self, name: &str) {
        for (i, r) in self.rig.poses.iter().find(|p| p.0 == name).map_or(&[][..], |p| &p.1) {
            self.rot[*i as usize] = *r;
            self.moved |= 1 << i;
        }
    }

    /// 按名字找骨头（老鼠、麻雀的动作用原名）。
    fn bone(&mut self, name: &str, turn: Vec3, shift: Vec3) {
        if let Some(i) = self.rig.joints.iter().position(|j| j.name == name) {
            self.moved |= 1 << i;
            self.rot[i] += turn;
            self.off[i] += shift / 16.0;
        }
    }
    /// 放一段动作：第 t 秒，幅度 k。
    fn play(&mut self, c: &Clip, t: f32, k: f32) {
        let t = t.rem_euclid(c.len);
        for tr in c.tracks {
            let v = tr.at(t) * k;
            if tr.shift {
                self.bone(tr.bone, Vec3::ZERO, Vec3::new(v.x, -v.y, v.z));
            } else {
                self.bone(tr.bone, v * (std::f32::consts::PI / 180.0), Vec3::ZERO);
            }
        }
    }

    /// ModelBAP.quadriped：四条腿交替。
    fn legs(&mut self, s: f32, a: f32) {
        let pi = std::f32::consts::PI;
        self.at(B::LArm, |r| r.x += s.cos() * a);
        self.at(B::RArm, |r| r.x += (s + pi).cos() * a);
        self.at(B::RLeg, |r| r.x += s.cos() * a);
        self.at(B::LLeg, |r| r.x += (s + pi).cos() * a);
    }
    /// 猫狐狸跑起来：前后腿各一对。
    fn gallop(&mut self, s: f32, a: f32) {
        let pi = std::f32::consts::PI;
        self.at(B::LLeg, |r| r.x += s.cos() * a);
        self.at(B::RLeg, |r| r.x += (s + 0.3).cos() * a);
        self.at(B::LArm, |r| r.x += (s + pi + 0.3).cos() * a);
        self.at(B::RArm, |r| r.x += (s + pi).cos() * a);
    }
    fn biped(&mut self, s: f32, a: f32) {
        self.at(B::RLeg, |r| r.x += s.cos() * a);
        self.at(B::LLeg, |r| r.x += (s + std::f32::consts::PI).cos() * a);
    }

    fn bones(&self, out: &mut Vec<[[f32; 4]; 3]>) {
        out.extend(self.mats()[..self.rig.joints.len()].iter().map(rows));
    }

    fn mats(&self) -> [Mat4; MAX_JOINTS] {
        let mut m = [Mat4::IDENTITY; MAX_JOINTS];
        for (i, j) in self.rig.joints.iter().enumerate() {
            let own = if self.hidden >> i & 1 != 0 {
                Mat4::from_scale(Vec3::ZERO)
            } else if self.moved >> i & 1 != 0 {
                j.pre * Mat4::from_translation(self.off[i]) * turn(self.rot[i])
            } else {
                j.still
            };
            m[i] = if j.parent == 255 { own } else { m[j.parent as usize] * own };
        }
        m
    }
}

fn rows(m: &Mat4) -> [[f32; 4]; 3] {
    let t = m.transpose();
    [t.x_axis.to_array(), t.y_axis.to_array(), t.z_axis.to_array()]
}

pub struct Herd {
    rigs: Vec<Rig>,
    names: HashMap<String, usize>,
    skins: HashMap<String, [f32; 2]>,
    /// 每种模型这一帧要画的：[近的（也投影子）, 远的]。
    buckets: Vec<[Vec<MobInstance>; 2]>,
    /// 走到第几刻（带小数）：站着不动也在动的动作用。
    pub clock: f32,
    /// 鸡笼界面里的那只鸡：自己的面（和传给显卡的一样）、皮（宽、高、像素）。
    hen: (&'static [u8], (u32, u32, Vec<u8>)),
    /// 模组生物（mod-entities design.md D10）；没有模组登记时是 None。
    modded: Option<crate::modmobs::ModMobs>,
}

/// 顺着读二进制。
struct Reader<'a>(&'a [u8]);

fn f32_at(b: &[u8], i: usize) -> f32 {
    f32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        a
    }
    fn u8(&mut self) -> u8 {
        self.take(1)[0]
    }
    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.take(2).try_into().unwrap())
    }
    fn f32(&mut self) -> f32 {
        f32::from_le_bytes(self.take(4).try_into().unwrap())
    }
    fn vec3(&mut self) -> Vec3 {
        Vec3::new(self.f32(), self.f32(), self.f32())
    }
    fn text(&mut self) -> String {
        let n = self.u8() as usize;
        String::from_utf8_lossy(self.take(n)).into_owned()
    }
}

impl Herd {
    /// 用 `hooks::shared()` 里模组登记的层和渲染器加载（mod-entities design.md D10）。
    pub fn load_shared() -> (Self, MobModels) {
        let h = crate::hooks::shared();
        Self::load(modapi::client::entity::EntityRenderContent::of(&h))
    }

    /// 牛猪羊鸡狼狐猫照原版画（没装 `betteranimalmodels`）。
    pub fn vanilla() -> bool {
        !world::old::on("betteranimalmodels")
    }

    /// 读内置模型和图集；`content` 有模组登记的层和渲染器时接在后面（没有时和原来一样）。
    pub fn load(content: Option<&modapi::client::entity::EntityRenderContent>) -> (Self, MobModels) {
        let jar = Self::vanilla().then(crate::paths::jar).flatten();
        Self::load_from(content, jar.and_then(|p| assets::Jar::open(&p).ok()).as_mut())
    }

    /// 同 [`Self::load`]，原版动物的贴图从 `jar`（带着它选的资源包）读。
    pub fn load_from(content: Option<&modapi::client::entity::EntityRenderContent>, jar: Option<&mut assets::Jar>) -> (Self, MobModels) {
        // 原版的登记在前，模组给同一种动物登记了渲染器时用模组的
        let merged = Self::vanilla().then(|| {
            let mut all = crate::vanilla_mobs::content();
            if let Some(c) = content {
                all.layers.extend(c.layers.iter().cloned());
                all.renderers.extend(c.renderers.iter().cloned());
            }
            all
        });
        let content = merged.as_ref().or(content);
        let mut r = Reader(include_bytes!("../data/mobs.bin"));
        let mut skins = HashMap::new();
        let mut hen: (&'static [u8], [u32; 4]) = (&[], [0; 4]);
        for _ in 0..r.u16() {
            let name = r.text();
            let [x, y, w, h] = [r.u16(), r.u16(), r.u16(), r.u16()];
            if name == "chicken" {
                hen.1 = [x, y, w, h].map(|v| v as u32);
            }
            skins.insert(name, [x as f32, y as f32]);
        }
        let (mut rigs, mut names, mut vertices) = (Vec::new(), HashMap::new(), Vec::new());
        for k in 0..r.u16() {
            let name = r.text();
            let is_hen = name == "chicken";
            // 只在启动时读一次，留着不放
            let kept: &'static str = name.clone().leak();
            names.insert(name, k as usize);
            let mut bones = Vec::new();
            let mut joints = Vec::new();
            for _ in 0..r.u8() {
                bones.push(r.text());
                let parent = r.u8();
                let m: [f32; 12] = std::array::from_fn(|_| r.f32());
                let pre = Mat4::from_cols_array(&[m[0], m[4], m[8], 0.0, m[1], m[5], m[9], 0.0, m[2], m[6], m[10], 0.0, m[3] / 16.0, m[7] / 16.0, m[11] / 16.0, 1.0]);
                let rest = r.vec3();
                joints.push(Joint { name: bones.last().cloned().unwrap_or_default(), parent, pre, rest, still: pre * turn(rest) });
            }
            assert!(joints.len() <= MAX_JOINTS);
            let poses = (0..r.u8()).map(|_| (r.text(), (0..r.u8()).map(|_| (r.u8(), r.vec3())).collect())).collect();
            let quads = r.u16() as u32;
            let first_quad = (vertices.len() / 96) as u32;
            let faces = r.take(quads as usize * 96);
            vertices.extend_from_slice(faces);
            if is_hen {
                hen.0 = faces;
            }
            let roles = NAMES.map(|list| list.iter().find_map(|n| bones.iter().position(|b| b == n)).map_or(255, |i| i as u8));
            rigs.push(Rig { name: kept, joints, roles, poses, first_quad, quads });
        }
        let img = assets::decode_png(include_bytes!("../data/mobs.png")).expect("mobs.png 坏了");
        let buckets = rigs.iter().map(|_| Default::default()).collect();
        let [x, y, w, h] = hen.1;
        let skin = (y..y + h).flat_map(|y| (x..x + w).map(move |x| (x, y))).flat_map(|(x, y)| img.get(x, y)).collect();
        let mut models = MobModels { vertices, skins: gfx::Skin { width: img.width, height: img.height, pixels: img.pixels } };
        // 模组登记的层和渲染器接在内置的后面（mod-entities design.md D10）
        // 注册了类型却一个渲染器都没登记的，也要走一遍（给没有渲染器的类型写警告）
        let empty = modapi::client::entity::EntityRenderContent::default();
        let modded = (content.is_some() || Kind::all().any(|k| !k.is_builtin()))
            .then(|| crate::modmobs::ModMobs::load(content.unwrap_or(&empty), &mut models.vertices, &mut models.skins, jar).unwrap_or_else(|e| panic!("加载模组生物模型失败：{e}")));
        (Self { rigs, names, skins, buckets, clock: 0.0, hen: (hen.0, (w, h, skin)), modded }, models)
    }

    /// 这一帧要画的动物。
    /// held = 模组经世界画图接口画的动物（`Verts::beasts`）：动物和进 `EntityRenderer.submit` 时的变换（代替"挪到位置"，身体朝向照样转）。
    #[allow(clippy::too_many_arguments)]
    pub fn frame<'a>(&mut self, list: impl Iterator<Item = &'a Mob>, held: &'a [(Mob, Mat4)], cam_pos: DVec3, cam: &gfx::Camera, aspect: f32, pt: f32, night: bool, shadow: bool, light: impl Fn(i32, i32, i32) -> (u8, u8)) -> MobFrame {
        let mut out = MobFrame::default();
        for b in self.buckets.iter_mut().flatten() {
            b.clear();
        }
        let tan = (cam.fov_y * 0.5).tan();
        // 视锥侧面的法线长度，把半径换算到切线空间
        let (kx, ky) = ((1.0 + (tan * aspect).powi(2)).sqrt(), (1.0 + tan * tan).sqrt());
        let mut total = 0;
        for (m, place) in list.map(|m| (m, None)).chain(held.iter().map(|(m, t)| (m, Some(*t)))) {
            if m.kind == Kind::Bee && place.is_none() {
                continue; // 见 things.rs
            }
            if m.invisible() {
                continue;
            }
            let pos = m.at(pt as f64);
            let rel = (pos - cam_pos).as_vec3();
            let d2 = rel.length_squared();
            if d2 > FAR * FAR || total + 3 > gfx::MAX_MOBS || out.bones.len() + MAX_JOINTS > gfx::MAX_BONES {
                continue;
            }
            let near = shadow && d2 < SHADOW * SHADOW;
            if !near && place.is_none() {
                let h = m.height() as f32;
                let v = cam.view.transform_vector3(rel + Vec3::Y * h * 0.5);
                let r = h.max(m.width() as f32) * 1.2;
                let z = -v.z;
                if z < -r || v.x.abs() > z * tan * aspect + r * kx || v.y.abs() > z * tan + r * ky {
                    continue;
                }
            }
            let (s, b) = light(pos.x.floor() as i32, (pos.y + m.height() * 0.5).floor() as i32, pos.z.floor() as i32);
            if !m.kind.is_builtin() || self.modded.as_ref().is_some_and(|mm| mm.has_renderer(m.kind)) {
                // 模组生物和照原版画的动物走自己的模型和渲染器（mod-entities design.md D10）
                if let Some(mm) = &mut self.modded {
                    let light = if m.glowing() { [1.0, 1.0] } else { [s as f32 / 15.0, b as f32 / 15.0] };
                    total += mm.push(m, rel, place, pt, self.clock, near, light, &mut out.bones);
                }
                continue;
            }
            let look = look(m, night);
            let Some(&model) = self.names.get(look.model) else { continue };
            let rig = &self.rigs[model];
            let first_bone = out.bones.len() as u32;
            let mut pose = Pose::new(rig);
            let sink = animate(&mut pose, m, pt, night, self.clock);
            pose.bones(&mut out.bones);
            let body = m.yaw_o + wrap(m.yaw - m.yaw_o) * pt;
            let fall = if m.death > 0 { ((m.death as f32 + pt - 1.0) / 20.0 * 1.6).max(0.0).sqrt().min(1.0) } else { 0.0 };
            // LivingEntityRenderer.setupRotations：叫 Grumm 的（森罗酒馆“颠倒”）不在死的时候就头朝下
            let grumm = m.death == 0 && m.flags & sim::mob::flag::GRUMM != 0;
            let flip = if grumm { Mat4::from_translation(Vec3::Y * (m.height() as f32 + 0.1)) * Mat4::from_rotation_z(std::f32::consts::PI) } else { Mat4::IDENTITY };
            let root = place.unwrap_or_else(|| Mat4::from_translation(rel))
                * Mat4::from_rotation_y((180.0 - body).to_radians())
                * flip
                * Mat4::from_rotation_z((fall * 90.0).to_radians())
                * Mat4::from_scale(Vec3::new(-look.scale, -look.scale, look.scale))
                * Mat4::from_translation(Vec3::new(0.0, sink - 1.501, 0.0));
            let root = rows(&root);
            // 发光（发光效果、森罗酒馆“洞察”）：没有描边，画成全亮的
            let light = if m.glowing() { [1.0, 1.0] } else { [s as f32 / 15.0, b as f32 / 15.0] };
            let red = if m.hurt > 0 || m.death > 0 { 0.3 } else { 0.0 };
            let layers = std::iter::once((look.skin.as_str(), [1.0; 3], false)).chain(look.extra.iter().flatten().copied());
            for (skin, c, glow) in layers {
                let Some(&uv) = self.skins.get(skin) else {
                    debug_assert!(false, "没有皮肤 {skin}");
                    continue;
                };
                total += 1;
                self.buckets[model][!near as usize].push(MobInstance { root, uv, light, tint: [c[0], c[1], c[2], red], info: [first_bone, glow as u32, 0, 0] });
            }
        }
        for (rig, [near, far]) in self.rigs.iter().zip(&self.buckets) {
            if near.is_empty() && far.is_empty() {
                continue;
            }
            let first = out.mobs.len() as u32;
            out.mobs.extend_from_slice(near);
            out.mobs.extend_from_slice(far);
            let draw = MobDraw { name: rig.name, first_quad: rig.first_quad, quads: rig.quads, first, count: (near.len() + far.len()) as u32 };
            out.draws.push(draw);
            if !near.is_empty() {
                out.casters.push(MobDraw { count: near.len() as u32, ..draw });
            }
        }
        if let Some(mm) = &mut self.modded {
            mm.flush(&mut out);
        }
        out
    }

    /// 加载好的模组生物（mod-entities design.md D10）；既没有模组类型、也没有模组登记层和渲染器时是 None。
    #[allow(dead_code)] // 场景测试用
    pub(crate) fn modded(&self) -> Option<&crate::modmobs::ModMobs> {
        self.modded.as_ref()
    }

    /// 鸡笼界面里跟着鼠标转的鸡（renderEntityInInventoryFollowsMouse，大小 29）：w×h 像素的图。look = 鼠标在左 / 上多少（atan 过的）。
    pub fn portrait(&self, w: u32, h: u32, scale: f32, [xa, ya]: [f32; 2]) -> Vec<u8> {
        use crate::gui::raster::{Canvas, Texture, V};
        const L: [Vec3; 2] = [Vec3::new(0.140_028, -0.700_140, 0.700_140), Vec3::new(-0.196_116, -0.980_581, 0.0)];
        let mut out = Canvas::new(w, h);
        let Some(rig) = self.names.get("chicken").map(|&i| &self.rigs[i]) else { return out.px };
        let mut m = Mob::default();
        (m.kind, m.on_ground, m.peck) = (Kind::Chicken, true, 200);
        (m.yaw, m.head, m.pitch) = (180.0 + xa * 20.0, 180.0 + xa * 40.0, -ya * 20.0);
        (m.yaw_o, m.head_o, m.pitch_o) = (m.yaw, m.head, m.pitch);
        m.health = m.max_hp();
        let mut pose = Pose::new(rig);
        animate(&mut pose, &m, 0.0, false, self.clock);
        let bones = pose.mats();
        let k = scale * 29.0;
        let root = Mat4::from_translation(Vec3::new(w as f32 / 2.0, h as f32 / 2.0, 0.0))
            * Mat4::from_scale(Vec3::new(k, k, -k))
            * Mat4::from_translation(Vec3::new(0.0, m.height() as f32 / 2.0 + 0.0625, 0.0))
            * Mat4::from_rotation_z(std::f32::consts::PI)
            * Mat4::from_rotation_x((ya * 20.0).to_radians())
            * Mat4::from_rotation_y((180.0 - m.yaw).to_radians())
            * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
            * Mat4::from_translation(Vec3::new(0.0, -1.501, 0.0));
        let (faces, (tw, th, px)) = &self.hen;
        let skin = Texture { w: *tw, h: *th, px };
        let mats: Vec<(Mat4, glam::Mat3)> = bones[..rig.joints.len()].iter().map(|b| (root * *b, glam::Mat3::from_mat4(root * *b).inverse().transpose())).collect();
        for q in faces.chunks_exact(96) {
            let v: [V; 4] = std::array::from_fn(|i| {
                let b = &q[i * 24..i * 24 + 24];
                let (m, nm) = &mats[b[23] as usize];
                let p = m.transform_point3(Vec3::new(f32_at(b, 0), f32_at(b, 4), f32_at(b, 8)) / 16.0);
                let n = (*nm * Vec3::new(b[20] as i8 as f32, b[21] as i8 as f32, b[22] as i8 as f32)).normalize_or_zero();
                let c = (L.iter().map(|l| l.dot(n).max(0.0)).sum::<f32>() * 0.6 + 0.4).min(1.0);
                V { x: p.x, y: p.y, z: p.z, u: f32_at(b, 12) / *tw as f32, v: f32_at(b, 16) / *th as f32, c: [c; 3] }
            });
            out.quad(&skin, v, false);
        }
        out.px
    }
}

/// 笼子里的鸡：画的时候当成站着不动的一只。
pub fn caged(seen: &crate::replica::block_entity::BlockEntities, get: impl Fn(glam::IVec3) -> world::BlockId, cam: DVec3) -> Vec<Mob> {
    let near = seen.iter().filter(|(p, b)| b.items.len() == 3 && b.data[1] > 0 && p.as_dvec3().distance_squared(cam) < 4096.0);
    let one = |p: glam::IVec3| {
        let id = get(p);
        if sim::level::kind(id) != sim::level::Kind::Cage || !world::blocks::reg().is(id, "occupied", "true") {
            return None;
        }
        let d = sim::place::vec(sim::place::facing_of(id));
        let pos = p.as_dvec3() + DVec3::new(0.5, 0.125, 0.5);
        let yaw = (-d.x as f32).atan2(d.z as f32).to_degrees();
        let mut m = Mob::default();
        (m.kind, m.id, m.on_ground, m.peck, m.health) = (Kind::Chicken, p.x as u32 ^ p.z as u32, true, 200, 4.0);
        (m.pos, m.old) = (pos, pos);
        m.stand = 1.0; // 鸡不会立起来，借来表示在笼里：这个模型比原版的高，不缩小会顶穿笼子
        (m.yaw, m.yaw_o, m.head, m.head_o) = (yaw, yaw, yaw, yaw);
        Some(m)
    };
    near.filter_map(|(p, _)| one(p)).collect()
}

fn wrap(a: f32) -> f32 {
    (a + 180.0).rem_euclid(360.0) - 180.0
}

/// 用哪个模型、哪张皮、多大、外面再套几层（皮、颜色、发光）。
struct Look {
    model: &'static str,
    skin: String,
    scale: f32,
    extra: [Option<(&'static str, [f32; 3], bool)>; 2],
}

pub(crate) fn rgb(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0)
}

/// DyeColor.textureDiffuseColor。
pub(crate) const DYE: [u32; 16] = [
    0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432, 0x5E7C16, 0xB02E26, 0x1D1D21,
];

pub(crate) const CATS: [&str; 11] = ["tabby", "black", "red", "siamese", "british_shorthair", "calico", "persian", "ragdoll", "white", "jellie", "all_black"];
const FERAL: [&str; 6] = ["black", "snowy", "timber", "arctic", "brown", "red"];

fn look(m: &Mob, night: bool) -> Look {
    let (baby, tame, v) = (m.baby(), m.has(flag::TAME), m.variant as usize);
    let small = |a: f32, b: f32| if baby { b } else { a };
    let mut extra = [None, None];
    let collar = rgb(DYE[m.color as usize & 15]);
    let (model, skin, scale) = match m.kind {
        Kind::Cow => ("cow", "cow".into(), small(0.8, 0.4)),
        Kind::Bee => ("", String::new(), 1.0), // 见 things.rs
        Kind::Pig => ("pig", "pig".into(), small(1.0, 0.5)),
        Kind::Chicken => ("chicken", "chicken".into(), small(1.0 - 0.3 * m.stand, 0.45)),
        Kind::Sheep => {
            if !m.has(flag::SHEARED) {
                // 羊毛比染料暗一点，白的是 E6E6E6
                let c = if m.color == 0 { rgb(0xE6E6E6) } else { collar.map(|x| x * 0.75) };
                extra[0] = Some(("sheep_fur", c, false));
            }
            ("sheep", if baby { "lamb" } else { "sheep" }.into(), small(1.0, 0.5))
        }
        Kind::Wolf => {
            if tame {
                extra[0] = Some(("wolf_tame_collar", collar, false));
            }
            ("wolf", if tame { "wolf_tame" } else if m.target != 0 { "wolf_angry" } else { "wolf" }.into(), small(0.8, 0.4))
        }
        Kind::Fox => ("fox", format!("{}fox{}", if v == 1 { "snow_" } else { "" }, if m.has(flag::SLEEP) { "_sleep" } else { "" }), small(1.0, 0.5)),
        Kind::Cat => {
            if tame {
                extra[0] = Some(("cat_collar", collar, false));
            }
            ("cat", format!("cat_{}", CATS[v % 11]), small(0.8, 0.4) * if tame { 0.9 } else { 1.0 })
        }
        Kind::Deer => ("deer", if baby { "deer_baby".into() } else { format!("deer_{}", v % 4 + 1) }, small(1.0, 0.6)),
        Kind::Reindeer => ("reindeer", format!("reindeer_{}", v % 4 + 1), small(1.3, 0.7)),
        Kind::Gazelle => {
            let (model, skin) = [("blackbuck", "blackbuck_dark"), ("blackbuck", "blackbuck_light"), ("chinkara", "chinkara"), ("erlanger", "erlanger"), ("springbok", "springbok")][v % 5];
            (model, format!("gazelle_{skin}"), small(1.0, 0.6))
        }
        Kind::Boar => ("boar", if baby { "boar_baby".into() } else { format!("boar_{}", ["dark_brown", "gray", "light_brown"][v % 3]) }, small(1.0, 0.6)),
        Kind::BrownBear => ("brownbear", if baby { "brownbear_baby" } else { "brownbear" }.into(), small(1.0, 0.5)),
        Kind::BlackBear => ("blackbear", format!("blackbear_{}{}", ["black", "kermode"][v % 2], if baby { "_baby" } else { "" }), small(1.0, 0.5)),
        Kind::FeralWolf => {
            if !tame {
                extra[0] = Some(("feralwolf_eyes", [1.0; 3], true));
            }
            ("feralwolf", format!("feralwolf_{}{}", FERAL[v % 6], if tame { "_neutral" } else { "" }), small(1.0, 0.5))
        }
        Kind::Coyote => {
            let wild = !tame && night;
            if wild {
                extra[0] = Some(("coyote_hostile_eyes", [1.0; 3], true));
            }
            ("coyote", if wild { "coyote_hostile" } else { "coyote" }.into(), small(1.0, 0.5))
        }
        Kind::Badger => ("badger", format!("badger_{}", ["american", "european", "honey"][v % 3]), small(0.7, 0.35)),
        Kind::Squirrel => ("squirrel", format!("squirrel_{}", ["gray", "red", "albino"][v % 3]), small(0.5, 0.35)),
        Kind::Pheasant => ("pheasant", if baby { "pheasant_baby".into() } else { format!("pheasant_{}", v % 2 + 1) }, small(1.0, 0.5)),
        Kind::Rat => ("rat", "rat".into(), 1.0),
        Kind::Sparrow => ("sparrow", "sparrow".into(), 1.0),
        Kind::Scarecrow => ("scarecrow", "scarecrow".into(), 1.0),
        Kind::Turkey => ("turkey", if baby { "turkey_baby".into() } else { format!("turkey_{}", v % 4 + 1) }, small(0.8, 0.5)),
        // 模组类型在 frame 里走 modmobs，到不了这里（mod-entities design.md D10）
        _ => ("", String::new(), 1.0),
    };
    Look { model, skin, scale, extra }
}

/// 摆姿势。返回整个模型往下沉多少（格，模型空间）。
fn animate(p: &mut Pose, m: &Mob, pt: f32, night: bool, clock: f32) -> f32 {
    let rad = f32::to_radians;
    let mix = |a: f32, b: f32, k: f32| a + (b - a) * k;
    let a = mix(m.stride_o, m.stride, pt);
    let s = m.walk - m.stride * (1.0 - pt);
    let body = m.yaw_o + wrap(m.yaw - m.yaw_o) * pt;
    let head = m.head_o + wrap(m.head - m.head_o) * pt;
    let yaw = rad(wrap(head - body).clamp(-85.0, 85.0));
    let pitch = rad(mix(m.pitch_o, m.pitch, pt));
    let age = m.id.wrapping_mul(977) as f32 % 10_000.0 + m.walk + pt; // 站着不动的小晃动不重要
    let (sit, tame) = (m.has(flag::SIT), m.has(flag::TAME));
    // 低头吃草：起落各 4 刻
    let bite = if m.kind == Kind::Sheep { m.eat.max(m.care.anim) } else { m.eat };
    let left = (bite as f32 - pt).max(0.0);
    let eat = if bite == 0 { 0.0 } else { (left / 4.0).min((40.0 - left) / 4.0).clamp(0.0, 1.0) };
    let chew = rad(left % 20.0) + 0.1;
    let flap = (mix(m.flap_o, m.flap, pt).sin() + 1.0) * mix(m.spread_o, m.spread, pt);
    let hp = m.max_hp() - m.health;
    let peck = m.peck as f32;
    match m.kind {
        Kind::Cow | Kind::Pig => {
            let cow = m.kind == Kind::Cow;
            p.legs(s * 0.8665, a * if cow { 0.7 } else { 0.9 });
            // 吃东西：头低下去一上一下，起落各 10 刻（CowEatingRenderState）
            let left = (m.care.anim as f32 - pt).max(0.0);
            let k = if m.care.anim == 0 { 0.0 } else { (left / 10.0).min((40.0 - left) / 10.0).clamp(0.0, 1.0) };
            p.at(B::Head, |r| r.x += mix(pitch, 0.8 + (clock * 1.2).sin() * 0.08, k));
            if k > 0.0 {
                p.shift(B::Head, Vec3::Y * (1.5 + (clock * 0.6).sin() * 0.15) * k * if m.baby() { 0.5 } else { 1.0 });
            }
            p.at(if cow { B::Neck } else { B::Head }, |r| r.y += yaw);
        }
        Kind::Scarecrow => {}
        Kind::Rat => {
            if a > 0.02 {
                p.play(&RAT_RUN, s * 0.05, (a * 2.5).min(1.0));
            } else {
                p.play(&RAT_IDLE, (clock + age % 80.0) / 20.0, 1.0);
            }
            p.bone("head", Vec3::new(pitch.clamp(-rad(30.0), rad(30.0)) * 0.5, yaw.clamp(-rad(45.0), rad(45.0)), 0.0), Vec3::ZERO);
        }
        Kind::Sparrow => {
            if m.peck > 0 {
                p.play(&SPARROW_PECK, (60.0 - peck + pt).max(0.0) / 20.0, 1.0);
            } else if m.has(flag::FLY) {
                p.play(&SPARROW_FLY, clock / 20.0, 1.0);
            } else if a > 0.02 {
                p.play(&SPARROW_WALK, s * 0.05 * 1.5, a.min(1.0));
            } else {
                p.play(&SPARROW_IDLE, (clock + age % 80.0) / 20.0, 1.0);
            }
            let (yaw, pitch) = (yaw.clamp(-rad(45.0), rad(45.0)), pitch.clamp(-rad(30.0), rad(30.0)));
            let t = yaw / rad(45.0);
            let curve = |n: f32, c: f32, q: f32| if t < 0.0 { mix(c, n, -t) } else { mix(c, q, t) };
            let z = |v: f32| Vec3::new(0.0, 0.0, v);
            p.bone("bird", Vec3::new(pitch * 0.08, yaw * 0.18, 0.0), Vec3::ZERO);
            p.bone("head", Vec3::new(pitch * 0.27, yaw * 0.82, 0.0), Vec3::ZERO);
            p.bone("tail", Vec3::new(0.0, -yaw * 0.08, 0.0), Vec3::ZERO);
            p.bone("body", z(rad(curve(-5.0, 2.375, 9.75))), Vec3::ZERO);
            p.bone("left_wing", Vec3::ZERO, z(-1.0));
            p.bone("right_wing", Vec3::ZERO, z(curve(-1.0, -0.5, 0.0)));
            p.bone("left_leg", Vec3::ZERO, z(curve(-0.425, 0.0, 0.0)));
            p.bone("right_leg", Vec3::ZERO, z(curve(0.0, 0.0, -0.3)));
        }
        Kind::Sheep => {
            p.legs(s * 0.8665, a * 0.9);
            p.at(B::Neck, |r| (r.x, r.y) = (mix(r.x, rad(40.0), eat), r.y + yaw));
            p.at(B::Head, |r| r.x = mix(r.x + pitch, rad(-65.0) + 0.9599, eat));
            p.at(B::Jaw, |r| r.x = chew * eat);
            if m.has(flag::SHEARED) || m.baby() {
                p.hide(B::Tail);
            }
        }
        Kind::Chicken => {
            p.biped(s * 0.6662, a * 1.5);
            let dip = if peck <= 60.0 && peck > 0.0 { rad(peck % (60.0 / peck)) * 6.0 } else { 0.0 };
            p.at(B::Head, |r| *r = Vec3::new(pitch + dip, r.y, yaw * 0.25));
            p.at(B::Neck, |r| r.z = yaw * 0.5);
            p.at(B::LWing, |r| r.z = -flap);
            p.at(B::RWing, |r| r.z = flap);
        }
        Kind::Wolf | Kind::FeralWolf => {
            if sit {
                p.preset("sit");
            } else {
                p.legs(s * 0.8665, a * 0.9);
            }
            p.at(B::Head, |r| *r += Vec3::new(pitch, yaw, 0.0));
            let x = if m.kind == Kind::Wolf {
                // Wolf.getTailAngle
                0.698
                    + if m.target != 0 && !tame {
                        1.539
                    } else if tame {
                        (0.55 - hp / m.max_hp() * 0.4) * std::f32::consts::PI - 0.4
                    } else {
                        std::f32::consts::PI / 5.0
                    }
            } else {
                (if sit { 1.745 } else { 0.698 }) + if tame { 0.25 - hp * 0.04 } else { -0.15 }
            };
            p.at(B::Tail, |r| (r.x, r.y) = (x, if tame { (s * 0.6662).cos() * 1.4 * a } else { 0.0 }));
        }
        Kind::Fox => {
            if m.has(flag::SLEEP) {
                p.preset("sleep");
                p.at(B::Head, |r| (r.x, r.z) = (0.0, (age * 0.027).cos() / 22.0));
                return 0.5;
            }
            p.gallop(s * 0.6662, a);
            if m.has(flag::CROUCH) {
                p.shift(B::Body, Vec3::Y);
                for b in [B::LLeg, B::RLeg, B::LArm, B::RArm] {
                    p.shift(b, Vec3::NEG_Y);
                }
            } else {
                p.at(B::Head, |r| (r.x, r.y) = (pitch, yaw));
            }
            if sit {
                p.preset("sit");
                p.at(B::Head, |r| (r.x, r.y) = (pitch - rad(20.0), yaw));
                return 0.2;
            }
        }
        Kind::Cat => {
            if m.has(flag::LIE) {
                p.preset("lie");
                return 0.0;
            }
            if sit {
                p.preset("sit");
                p.at(B::Head, |r| *r += Vec3::new(pitch, yaw, 0.0));
                return 0.0;
            }
            let run = m.has(flag::RUN);
            if run {
                p.gallop(s * 0.6662, a);
            } else {
                p.legs(s * 0.6662, a);
            }
            p.at(B::Head, |r| *r += Vec3::new(pitch, yaw, 0.0));
            p.at(B::Tail, |r| r.x += std::f32::consts::PI / if run { 10.0 } else { 4.0 } * s.cos() * a);
        }
        Kind::Deer | Kind::Gazelle => {
            p.legs(s * 0.666, a * 1.4);
            p.at(B::Body, |r| r.x = mix(r.x, rad(15.0), eat));
            p.at(B::Neck, |r| r.x = mix(r.x, rad(40.0), eat));
            p.at(B::Head, |r| (r.x, r.y) = (mix(r.x + pitch, rad(-65.0), eat), r.y + yaw * 0.5));
            p.at(B::Jaw, |r| r.x = chew * eat);
            if m.kind == Kind::Gazelle {
                p.at(B::Tail, |r| r.x = (age * 0.0135).cos() * 0.0375 + 0.576);
            }
        }
        Kind::Reindeer => {
            let (turn, tilt) = (rad(wrap(head - body).clamp(-20.0, 20.0)), pitch + if a > 0.2 { (s * 0.4).cos() * 0.15 * a } else { 0.0 });
            // 跳起来时身子仰
            let rear = if m.on_ground { 0.0 } else { (m.vel.y as f32 * 1.6).clamp(0.0, 0.6) };
            let calm = 1.0 - rear;
            p.at(B::Body, |r| r.x = rear * -std::f32::consts::FRAC_PI_4 * 0.65);
            let free = 1.0 - rear.max(eat);
            p.at(B::Neck, |r| (r.x, r.y) = (rear * (0.261_8 + tilt) + eat * 2.181_7 + free * (0.523_6 + tilt) - rad(55.0), rear * turn + free * turn));
            let open = eat * (left * 0.6).sin().abs();
            p.at(B::Snout, |r| r.x = -0.094_2 * open + r.x * (1.0 - eat));
            p.at(B::Jaw, |r| r.x = 0.157 * open);
            let k = (s * 0.6662 + std::f32::consts::PI).cos();
            let fore = k * 0.8 * a * calm;
            p.at(B::LLeg, |r| r.x += 0.261_8 * rear - k * 0.5 * a * calm);
            p.at(B::RLeg, |r| r.x += 0.261_8 * rear + k * 0.5 * a * calm);
            p.at(B::LArm, |r| r.x += (-1.047_2 * rear + fore) * 0.8);
            p.at(B::RArm, |r| r.x += (-1.047_2 * rear - fore) * 0.8);
        }
        Kind::Boar => {
            p.legs(s * 0.666, a * 1.4);
            p.at(B::Head, |r| *r += Vec3::new(pitch, yaw, 0.0));
        }
        Kind::BrownBear | Kind::BlackBear => {
            // 立起来是慢慢抬的（原模型是一下子切过去）
            let k = mix(m.stand_o, m.stand, pt);
            p.legs(s * 0.666, a * (1.0 - k));
            p.at(B::Neck, |r| *r += Vec3::new(pitch, yaw, 0.0));
            if k > 0.0 {
                let brown = m.kind == Kind::BrownBear;
                let wave = ((m.id as f32 + m.cooldown as f32 - pt) * 0.5).sin() * 0.9 * k;
                p.at(B::Body, |r| r.x -= rad(if brown { 70.0 } else { 60.0 }) * k);
                p.shift(B::Body, Vec3::new(0.0, -2.0 * k, 0.0));
                p.at(B::Neck, |r| r.x += rad(if brown { 45.0 } else { 60.0 }) * k);
                p.at(B::LArm, |r| r.x += wave);
                p.at(B::RArm, |r| r.x -= wave);
                p.at(B::Jaw, |r| r.x += rad(45.0) * k);
                if brown {
                    p.at(B::Head, |r| r.x += rad(42.5) * k);
                }
            } else {
                p.hide(B::Teeth);
            }
        }
        Kind::Coyote => {
            let wild = !tame && night;
            p.at(B::Head, |r| *r += Vec3::new(pitch, yaw, 0.0));
            if wild {
                p.at(B::Jaw, |r| r.x = rad(45.0));
            } else {
                p.hide(B::LFang);
                p.hide(B::RFang);
            }
            let tail = if tame { 0.25 - hp * 0.04 } else { -0.15 };
            if sit {
                p.preset("sit");
                p.shift(B::Body, Vec3::new(0.0, 2.25, 0.0));
                p.shift(B::LPaw, Vec3::new(0.0, -0.5, 0.0));
                p.shift(B::RPaw, Vec3::new(0.0, -0.5, 0.0));
                p.at(B::Head, |r| *r += Vec3::new(rad(10.0) + pitch, yaw, 0.0));
            } else {
                p.legs(s * 0.8665, a * 0.9);
            }
            p.at(B::Tail, |r| r.x = tail + if sit { 2.66 } else { 0.698 });
        }
        Kind::Badger => p.legs(s * 0.8665, a * 1.5),
        Kind::Squirrel => {
            p.legs(s * 0.666, a * 1.4);
            p.at(B::Tail, |r| r.x = (s * 0.2).sin() * a - rad(30.0));
            p.at(B::Head, |r| *r += Vec3::new(pitch, yaw * 0.5, 0.0));
            if m.has(flag::CLIMB) {
                p.at(B::Body, |r| r.x = rad(-90.0));
            }
        }
        Kind::Bee => {}
        Kind::Pheasant | Kind::Turkey => {
            p.biped(s * 0.6662, a * 1.4);
            let turkey = m.kind == Kind::Turkey;
            let dip = (peck <= 60.0 && peck > 0.0).then(|| rad(peck % (60.0 / peck)) * 6.0);
            let fan = turkey && (m.target != 0 || m.love > 0);
            if fan {
                p.preset("fan");
            }
            if turkey {
                let rest = p.rest(B::Neck).x;
                p.at(B::Neck, |r| r.x = dip.map_or(rest, |d| d + rad(80.0)));
                p.at(B::Head, |r| *r += Vec3::new(pitch, if dip.is_some() { 0.0 } else { yaw }, 0.0));
            } else {
                p.at(B::Neck, |r| *r = Vec3::new(dip.map_or(r.x + pitch, |d| d + rad(30.0)), r.y + yaw, r.z));
            }
            let open = flap > 0.0;
            let fold = if open { 0.0 } else if turkey { 1.1345 } else { 1.3526 };
            p.at(B::RWing, |r| (r.y, r.z) = (fold, flap - 0.4));
            p.at(B::LWing, |r| (r.y, r.z) = (-fold, 0.4 - flap));
            if !open && !fan {
                p.hide(B::LFeather);
                p.hide(B::RFeather);
            }
        }
        // 模组类型在 frame 里走 modmobs，到不了这里（mod-entities design.md D10）
        _ => {}
    }
    0.0
}

/// 扔在空中的蛋、土块（ThrownItemRenderer：朝着相机）。
pub fn shots(out: &mut crate::blockitem::Verts, list: &[sim::mob::Shot], cam_pos: DVec3, cam_q: Quat, pt: f32, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    for s in list {
        let Some(look) = world::visual::visuals().item(s.item) else { continue };
        let p = s.old.lerp(s.pos, pt as f64);
        let (a, b) = light(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
        let m = Mat4::from_translation((p - cam_pos).as_vec3()) * Mat4::from_quat(cam_q) * crate::blockitem::display(&look.ground, false);
        crate::blockitem::emit(out, look, &m, &Mat4::IDENTITY, [a as f32 / 15.0, b as f32 / 15.0], false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每种动物、每个花色都有模型和皮肤，脚都在地上。
    #[test]
    fn every_look_exists() {
        let (mut herd, _) = Herd::load(None);
        let cam = gfx::Camera { block: Default::default(), frac: Vec3::ZERO, view: Mat4::IDENTITY, fov_y: 1.2 };
        for kind in sim::mob::kind::ALL.into_iter().filter(|k| *k != Kind::Bee) {
            for variant in 0..kind.spec().variants {
                for (age, flags) in [(0, 0), (-5, 0), (0, flag::TAME), (0, flag::TAME | flag::SIT), (0, flag::SHEARED), (0, flag::SLEEP)] {
                    let mut m = Mob::default();
                    (m.kind, m.variant, m.age, m.flags) = (kind, variant, age, flags);
                    (m.health, m.peck, m.id, m.on_ground) = (5.0, 100, 1, true);
                    for night in [false, true] {
                        let l = look(&m, night);
                        assert!(herd.names.contains_key(l.model) && herd.skins.contains_key(&l.skin), "{} {}", l.model, l.skin);
                        assert!(l.extra.iter().flatten().all(|e| herd.skins.contains_key(e.0)));
                        let f = herd.frame(std::iter::once(&m), &[], DVec3::ZERO, &cam, 1.0, 0.0, night, true, |_, _, _| (15, 0));
                        assert!(f.draws.len() == 1 && f.bones.iter().flatten().flatten().all(|x| x.is_finite()));
                    }
                }
            }
        }
    }
}
