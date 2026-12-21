//! Java 代码写的盒子模型（ModelPart / CubeListBuilder）：食物模组的石磨、冷切火腿、茶壶、酒桶、动物头……
//! 数据是 tools\食物导出 从各模组 createBodyLayer 抄出来的 data/food_boxes.json；画法照原版 ModelPart.Cube / Polygon。

use gfx::EntityVertex;
use glam::{EulerRot, Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::sync::LazyLock;

pub struct Cube {
    uv: [f32; 2],
    from: Vec3,
    size: Vec3,
    grow: Vec3,
    mirror: bool,
}

pub struct Part {
    pub name: String,
    parent: Option<usize>,
    pivot: Vec3,
    rot: Vec3,
    cubes: Vec<Cube>,
}

pub struct BoxModel {
    tex: [f32; 2],
    pub parts: Vec<Part>,
}

static MODELS: LazyLock<HashMap<String, BoxModel>> = LazyLock::new(|| {
    let j: serde_json::Value = serde_json::from_str(include_str!("../data/food_boxes.json")).expect("food_boxes.json 坏了");
    let f = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0) as f32;
    let v3 = |v: &serde_json::Value| Vec3::new(f(&v[0]), f(&v[1]), f(&v[2]));
    j.as_object()
        .unwrap()
        .iter()
        .map(|(k, m)| {
            let mut names: Vec<String> = Vec::new();
            let parts = m["parts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| {
                    let name = p[0].as_str().unwrap_or("").to_string();
                    let parent = p[1].as_str().filter(|s| !s.is_empty()).and_then(|s| names.iter().position(|n| n == s));
                    names.push(name.clone());
                    let cubes = p[4]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|c| Cube {
                            uv: [f(&c[0]), f(&c[1])],
                            from: Vec3::new(f(&c[2]), f(&c[3]), f(&c[4])),
                            size: Vec3::new(f(&c[5]), f(&c[6]), f(&c[7])),
                            grow: v3(&c[8]),
                            mirror: c[9].as_bool().unwrap_or(false),
                        })
                        .collect();
                    Part { name, parent, pivot: v3(&p[2]), rot: v3(&p[3]), cubes }
                })
                .collect();
            (k.clone(), BoxModel { tex: [f(&m["tex"][0]), f(&m["tex"][1])], parts })
        })
        .collect()
});

impl BoxModel {
    /// 代码里现拼的盒子模型（每个部件：名字、父部件、轴心像素、旋转弧度、[(贴图偏移, 起点, 大小)]）。
    #[allow(clippy::type_complexity)]
    pub fn build(tex: [f32; 2], parts: Vec<(&str, Option<usize>, Vec3, Vec3, Vec<([f32; 2], Vec3, Vec3)>)>) -> Self {
        let parts = parts
            .into_iter()
            .map(|(name, parent, pivot, rot, cubes)| Part {
                name: name.to_string(),
                parent,
                pivot,
                rot,
                cubes: cubes.into_iter().map(|(uv, from, size)| Cube { uv, from, size, grow: Vec3::ZERO, mirror: false }).collect(),
            })
            .collect();
        Self { tex, parts }
    }
}

pub fn model(name: &str) -> Option<&'static BoxModel> {
    MODELS.get(name)
}

/// 整张贴图在贴图数组里：(EntityVertex.info 前两项, U 范围, V 范围)。从导出时配的 kc/extra/tex_… 平面模型里取。
pub fn texture(name: &str) -> Option<([u32; 2], [f32; 2], [f32; 2])> {
    let look = world::food::model_alt(&format!("tex_{name}")).and_then(|a| world::visual::visuals().alts.get(a))?;
    let q = crate::blockitem::quads(look).next()?;
    let (mut u, mut v) = ([f32::MAX, f32::MIN], [f32::MAX, f32::MIN]);
    for t in q.uv {
        u = [u[0].min(t[0]), u[1].max(t[0])];
        v = [v[0].min(t[1]), v[1].max(t[1])];
    }
    Some((crate::blockitem::tex_info(q.layer), u, v))
}

impl BoxModel {
    /// 画出来。at = 模型原点（像素单位已经换成格之前的那一层，即 ModelPart 的根）→ 相对相机；
    /// pose(部件名) 给这一帧的旋转（弧度，替换默认值，和原版渲染器改 xRot/yRot/zRot 一样）；hide(部件名) = 不画（连子部件）。
    pub fn emit(&self, out: &mut Vec<EntityVertex>, at: Mat4, tex: ([u32; 2], [f32; 2], [f32; 2]), light: [f32; 2], pose: &dyn Fn(&str) -> Option<Vec3>, hide: &dyn Fn(&str) -> bool) {
        self.emit_moved(out, at, tex, light, pose, &Pose::default(), hide);
    }

    /// 同 emit，再叠上关键帧动画（KeyframeAnimations：offsetPos 像素、offsetRotation 弧度，都是加在默认姿势上）。
    #[allow(clippy::too_many_arguments)]
    pub fn emit_moved(&self, out: &mut Vec<EntityVertex>, at: Mat4, tex: ([u32; 2], [f32; 2], [f32; 2]), light: [f32; 2], pose: &dyn Fn(&str) -> Option<Vec3>, moved: &Pose, hide: &dyn Fn(&str) -> bool) {
        let mut mats: Vec<Mat4> = Vec::with_capacity(self.parts.len());
        let mut hidden: Vec<bool> = Vec::with_capacity(self.parts.len());
        let ([arr, layer], us, vs) = tex;
        let info = [arr, layer, 1, 0];
        let map = |u: f32, v: f32| [us[0] + u / self.tex[0] * (us[1] - us[0]), vs[0] + v / self.tex[1] * (vs[1] - vs[0])];
        for p in &self.parts {
            let parent = p.parent.map_or(at, |i| mats[i]);
            let off = p.parent.is_some_and(|i| hidden[i]) || hide(&p.name);
            let [dr, dp] = moved.of(&p.name);
            let r = pose(&p.name).unwrap_or(p.rot) + dr;
            // ModelPart.translateAndRotate：平移（像素 / 16），再 rotationZYX(z, y, x)
            let m = parent * Mat4::from_translation((p.pivot + dp) / 16.0) * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, r.z, r.y, r.x));
            mats.push(m);
            hidden.push(off);
            if off {
                continue;
            }
            for c in &p.cubes {
                cube(out, c, &m, light, info, &map);
            }
        }
    }
}

impl BoxModel {
    /// HumanoidArmorLayer：顶层部件直接用身上对应部位的变换（copyPropertiesTo 抄位置和旋转），子部件照常挂在上面；
    /// on(部件名) = 那个部位的矩阵（None = 不画）。
    pub fn emit_on(&self, out: &mut Vec<EntityVertex>, on: &dyn Fn(&str) -> Option<Mat4>, tex: ([u32; 2], [f32; 2], [f32; 2]), light: [f32; 2]) {
        let mut mats: Vec<Option<Mat4>> = Vec::with_capacity(self.parts.len());
        let ([arr, layer], us, vs) = tex;
        let info = [arr, layer, 1, 0];
        let map = |u: f32, v: f32| [us[0] + u / self.tex[0] * (us[1] - us[0]), vs[0] + v / self.tex[1] * (vs[1] - vs[0])];
        for p in &self.parts {
            let m = match p.parent {
                None => on(&p.name),
                Some(i) => mats[i].map(|parent| parent * Mat4::from_translation(p.pivot / 16.0) * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, p.rot.z, p.rot.y, p.rot.x))),
            };
            mats.push(m);
            let Some(m) = m else { continue };
            for c in &p.cubes {
                cube(out, c, &m, light, info, &map);
            }
        }
    }
}

/// 一条关键帧动画（AnimationDefinition，数据是 tools\食物导出 抄出来的 data/food_anims.json）。
pub struct Anim {
    len: f32,
    looping: bool,
    /// 部件、0 = 旋转 1 = 位移、关键帧（时刻秒, 值, CATMULLROM?）。缩放没用到，导出时就丢了。
    ch: Vec<(String, u8, Vec<(f32, Vec3, bool)>)>,
}

static ANIMS: LazyLock<HashMap<String, Anim>> = LazyLock::new(|| {
    let j: serde_json::Value = serde_json::from_str(include_str!("../data/food_anims.json")).expect("food_anims.json 坏了");
    let f = |v: &serde_json::Value| v.as_f64().unwrap_or(0.0) as f32;
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    j.as_object()
        .unwrap()
        .iter()
        .map(|(k, a)| {
            let ch = list(&a["ch"])
                .iter()
                .filter_map(|c| {
                    let t = match c[1].as_str()? {
                        "rotation" => 0,
                        "position" => 1,
                        _ => return None,
                    };
                    let keys = list(&c[2]).iter().map(|k| (f(&k[0]), Vec3::new(f(&k[1][0]), f(&k[1][1]), f(&k[1][2])), k[2].as_u64() == Some(1))).collect();
                    Some((c[0].as_str()?.to_string(), t, keys))
                })
                .collect();
            (k.clone(), Anim { len: f(&a["len"]), looping: a["loop"].as_bool().unwrap_or(false), ch })
        })
        .collect()
});

/// 动画名是 类名.字段名，比如 TrashCanAnimation.PUT。
pub fn anim(name: &str) -> Option<&'static Anim> {
    ANIMS.get(name)
}

/// 这一帧各部件叠加的 [旋转, 位移]。
#[derive(Default)]
pub struct Pose(Vec<(&'static str, [Vec3; 2])>);

impl Pose {
    /// 直接给某个部件加 [旋转, 位移]（不是动画来的：比如抄别的模型的姿势）。
    pub fn set(&mut self, name: &'static str, rot: Vec3, pos: Vec3) {
        self.0.push((name, [rot, pos]));
    }

    fn of(&self, name: &str) -> [Vec3; 2] {
        self.0.iter().filter(|(n, _)| *n == name).fold([Vec3::ZERO; 2], |a, (_, d)| [a[0] + d[0], a[1] + d[1]])
    }
}

impl Anim {
    /// KeyframeAnimations.animate：放了 secs 秒；不循环的停在最后一帧。
    pub fn apply(&'static self, secs: f32, pose: &mut Pose) {
        let t = if self.looping { secs % self.len } else { secs };
        for (part, target, kf) in &self.ch {
            if kf.is_empty() {
                continue;
            }
            let n = kf.len();
            let i = kf.iter().position(|k| t <= k.0).unwrap_or(n).max(1) - 1;
            let j = (i + 1).min(n - 1);
            let a = if j != i { ((t - kf[i].0) / (kf[j].0 - kf[i].0)).clamp(0.0, 1.0) } else { 0.0 };
            // 插值方式看后一帧（Keyframe b.interpolation()）
            let v = if kf[j].2 {
                let (p0, p1, p2, p3) = (kf[i.saturating_sub(1)].1, kf[i].1, kf[j].1, kf[(j + 1).min(n - 1)].1);
                // Mth.catmullrom
                0.5 * (2.0 * p1 + (p2 - p0) * a + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * a * a + (3.0 * p1 - p0 - 3.0 * p2 + p3) * a * a * a)
            } else {
                kf[i].1.lerp(kf[j].1, a)
            };
            let mut d = [Vec3::ZERO; 2];
            d[*target as usize] = v;
            pose.0.push((part.as_str(), d));
        }
    }
}

/// ModelPart.Cube：六个面，箱式 UV。
fn cube(out: &mut Vec<EntityVertex>, c: &Cube, m: &Mat4, light: [f32; 2], info: [u32; 4], map: &dyn Fn(f32, f32) -> [f32; 2]) {
    let (mut x0, y0, z0) = (c.from.x - c.grow.x, c.from.y - c.grow.y, c.from.z - c.grow.z);
    let (mut x1, y1, z1) = (c.from.x + c.size.x + c.grow.x, c.from.y + c.size.y + c.grow.y, c.from.z + c.size.z + c.grow.z);
    if c.mirror {
        std::mem::swap(&mut x0, &mut x1);
    }
    let p = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(x, y, z) / 16.0);
    let (v7, v, v1, v2) = (p(x0, y0, z0), p(x1, y0, z0), p(x1, y1, z0), p(x0, y1, z0));
    let (v3, v4, v5, v6) = (p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1), p(x0, y1, z1));
    let (u, vv) = (c.uv[0], c.uv[1]);
    let (w, h, d) = (c.size.x, c.size.y, c.size.z);
    let (f4, f5, f6, f7, f8, f9) = (u, u + d, u + d + w, u + d + w + w, u + d + w + d, u + d + w + d + w);
    let (f10, f11, f12) = (vv, vv + d, vv + d + h);
    let faces = [
        ([v4, v3, v7, v], [f5, f10, f6, f11]),
        ([v1, v2, v6, v5], [f6, f11, f7, f10]),
        ([v7, v3, v6, v2], [f4, f11, f5, f12]),
        ([v, v7, v2, v1], [f5, f11, f6, f12]),
        ([v4, v, v1, v5], [f6, f11, f8, f12]),
        ([v3, v4, v5, v6], [f8, f11, f9, f12]),
    ];
    for (mut q, [ua, va, ub, vb]) in faces {
        // Polygon：0 → (u2, v1)，1 → (u1, v1)，2 → (u1, v2)，3 → (u2, v2)；镜像时顶点倒序
        let mut uv = [map(ub, va), map(ua, va), map(ua, vb), map(ub, vb)];
        if c.mirror {
            q.reverse();
            uv.reverse();
        }
        crate::home::draw::quad(out, q, uv, [1.0; 4], light, info);
    }
}

/// 盒子 UV 超出贴图的方块（贴图按 GL_REPEAT 重复）：每个面按贴图边界切开，每一块各自取 0..1 里的那段。
/// `tex` = 贴图在图集里的 U 范围、V 范围；`size` = 贴图多少像素。
pub fn tiled_cube(out: &mut Vec<EntityVertex>, from: Vec3, dim: Vec3, m: &Mat4, light: [f32; 2], info: [u32; 4], tex: ([f32; 2], [f32; 2]), size: [f32; 2]) {
    let (x0, y0, z0) = (from.x, from.y, from.z);
    let (x1, y1, z1) = (from.x + dim.x, from.y + dim.y, from.z + dim.z);
    let p = |x: f32, y: f32, z: f32| m.transform_point3(Vec3::new(x, y, z) / 16.0);
    let (v7, v, v1, v2) = (p(x0, y0, z0), p(x1, y0, z0), p(x1, y1, z0), p(x0, y1, z0));
    let (v3, v4, v5, v6) = (p(x0, y0, z1), p(x1, y0, z1), p(x1, y1, z1), p(x0, y1, z1));
    let (w, h, d) = (dim.x, dim.y, dim.z);
    let (f4, f5, f6, f7, f8, f9) = (0.0, d, d + w, d + w + w, d + w + d, d + w + d + w);
    let (f10, f11, f12) = (0.0, d, d + h);
    let faces = [
        ([v4, v3, v7, v], [f5, f10, f6, f11]),
        ([v1, v2, v6, v5], [f6, f11, f7, f10]),
        ([v7, v3, v6, v2], [f4, f11, f5, f12]),
        ([v, v7, v2, v1], [f5, f11, f6, f12]),
        ([v4, v, v1, v5], [f6, f11, f8, f12]),
        ([v3, v4, v5, v6], [f8, f11, f9, f12]),
    ];
    // 0..1 里按贴图边界切开的点
    let cuts = |a: f32, b: f32, n: f32| {
        let (lo, hi) = (a.min(b), a.max(b));
        let mut s = vec![0.0f32, 1.0];
        let mut k = (lo / n).floor() + 1.0;
        while k * n < hi - 1e-4 {
            s.push((k * n - a) / (b - a));
            k += 1.0;
        }
        s.sort_by(f32::total_cmp);
        s
    };
    for (q, [ua, va, ub, vb]) in faces {
        if (ub - ua).abs() < 1e-6 || (vb - va).abs() < 1e-6 {
            continue;
        }
        // q[1] = (ua, va)，q[0] - q[1] 沿 U，q[2] - q[1] 沿 V
        let (o, eu, ev) = (q[1], q[0] - q[1], q[2] - q[1]);
        let (su, sv) = (cuts(ua, ub, size[0]), cuts(va, vb, size[1]));
        for i in 0..su.len() - 1 {
            for j in 0..sv.len() - 1 {
                let (s0, s1, t0, t1) = (su[i], su[i + 1], sv[j], sv[j + 1]);
                let (u0, u1) = (ua + s0 * (ub - ua), ua + s1 * (ub - ua));
                let (w0, w1) = (va + t0 * (vb - va), va + t1 * (vb - va));
                let (bu, bv) = ((u0.min(u1) / size[0]).floor() * size[0], (w0.min(w1) / size[1]).floor() * size[1]);
                let at = |u: f32, v: f32| [tex.0[0] + (u - bu) / size[0] * (tex.0[1] - tex.0[0]), tex.1[0] + (v - bv) / size[1] * (tex.1[1] - tex.1[0])];
                let pt = |s: f32, t: f32| o + eu * s + ev * t;
                let quad = [pt(s1, t0), pt(s0, t0), pt(s0, t1), pt(s1, t1)];
                let uv = [at(u1, w0), at(u0, w0), at(u0, w1), at(u1, w1)];
                crate::home::draw::quad(out, quad, uv, [1.0; 4], light, info);
            }
        }
    }
}
