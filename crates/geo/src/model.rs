//! geo.json → 骨头和四边形（BakedModelFactory）。

use glam::{Mat3, Mat4, Vec3};
use serde_json::Value;
use std::collections::HashMap;

pub struct Bone {
    pub name: String,
    /// 总排在孩子前面。
    pub parent: Option<u16>,
    /// 像素。
    pub pivot: Vec3,
    /// 默认旋转（弧度）。
    pub rot: Vec3,
    /// 自己的面：第几面起、几面。
    pub first: u32,
    pub quads: u32,
    /// 第一块方块（挂点、枪口、镜片都是拿它定位的）。
    pub cube: Option<Cube>,
}

/// 一块方块没转之前的样子（格）。
#[derive(Clone, Copy, Debug)]
pub struct Cube {
    pub lo: Vec3,
    pub hi: Vec3,
    /// 绕自己的轴转。
    pub turn: Mat4,
    spin: Mat4,
}

impl Cube {
    pub fn center(&self) -> Vec3 {
        (self.lo + self.hi) / 2.0
    }
    /// 西面第一个角，手臂拿它对齐。
    pub fn corner(&self) -> Vec3 {
        Vec3::new(self.lo.x, self.hi.y, self.hi.z)
    }
    /// 挂点：西面中心 + 方块的朝向（AttachmentModelInfo.getRefBoneMatrices）。
    pub fn anchor(&self) -> Mat4 {
        let c = self.center();
        Mat4::from_translation(Vec3::new(self.lo.x, c.y, c.z)) * self.spin
    }
    /// 朝南那一面：四个角、UV 左上起顺时针。
    pub fn south(&self) -> [Vec3; 4] {
        let (a, b) = (self.lo, self.hi);
        [Vec3::new(b.x, b.y, b.z), Vec3::new(a.x, b.y, b.z), Vec3::new(a.x, a.y, b.z), Vec3::new(b.x, a.y, b.z)]
    }
}

/// 坐标是模型里的绝对位置（格），四个一面。
#[derive(Clone, Copy, Debug)]
pub struct Vertex {
    pub pos: Vec3,
    /// 0..1。
    pub uv: [f32; 2],
    pub normal: Vec3,
}

#[derive(Default)]
pub struct Model {
    pub bones: Vec<Bone>,
    pub vertices: Vec<Vertex>,
    names: HashMap<String, u16>,
}

fn num(v: &Value) -> f32 {
    v.as_f64().unwrap_or(0.0) as f32
}

pub(crate) fn vec3(v: &Value) -> Vec3 {
    Vec3::new(num(&v[0]), num(&v[1]), num(&v[2]))
}

/// GeckoLib 的旋转：x、y 反过来。
fn angles(v: &Value) -> Vec3 {
    let r = vec3(v);
    Vec3::new(-r.x, -r.y, r.z) * (std::f32::consts::PI / 180.0)
}

fn pivot(v: &Value) -> Vec3 {
    let p = vec3(v);
    Vec3::new(-p.x, p.y, p.z)
}

impl Model {
    pub fn parse(json: &[u8]) -> Result<Self, String> {
        let v: Value = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        let g = &v["minecraft:geometry"][0];
        let d = &g["description"];
        let tex = [d["texture_width"].as_f64().unwrap_or(16.0) as f32, d["texture_height"].as_f64().unwrap_or(16.0) as f32];
        let list = g["bones"].as_array().ok_or("没有骨头")?;
        // 父在前、孩子在后，同一层照文件顺序。
        // 没有父的记成 None（有的模型真有名字是空串的骨头，不能和“没有父”混在一起，不然自己套自己）
        let mut kids: HashMap<Option<&str>, Vec<&Value>> = HashMap::new();
        for b in list {
            kids.entry(b["parent"].as_str()).or_default().push(b);
        }
        let mut m = Self::default();
        let mut todo: Vec<(&Value, Option<u16>)> = kids.get(&None).into_iter().flatten().rev().map(|b| (*b, None)).collect();
        while let Some((b, parent)) = todo.pop() {
            let name = b["name"].as_str().unwrap_or("").to_owned();
            let i = m.bones.len() as u16;
            let first = m.vertices.len() as u32 / 4;
            let mut cube = None;
            for c in b["cubes"].as_array().into_iter().flatten() {
                let c = m.cube(c, b["inflate"].as_f64().unwrap_or(0.0) as f32, tex);
                cube.get_or_insert(c);
            }
            // 同名骨头只展开第一根的孩子
            let seen = m.names.contains_key(&name);
            for k in kids.get(&Some(name.as_str())).into_iter().flatten().rev().filter(|_| !seen) {
                todo.push((k, Some(i)));
            }
            m.names.insert(name.clone(), i);
            m.bones.push(Bone { name, parent, pivot: pivot(&b["pivot"]), rot: angles(&b["rotation"]), first, quads: m.vertices.len() as u32 / 4 - first, cube });
        }
        Ok(m)
    }

    pub fn find(&self, name: &str) -> Option<u16> {
        self.names.get(name).copied()
    }

    fn cube(&mut self, c: &Value, inflate: f32, tex: [f32; 2]) -> Cube {
        let mirror = c["mirror"].as_bool().unwrap_or(false);
        let inflate = c["inflate"].as_f64().map_or(inflate, |i| i as f32) / 16.0;
        let (o, s) = (vec3(&c["origin"]), vec3(&c["size"]));
        let lo = Vec3::new(-(o.x + s.x), o.y, o.z) / 16.0 - inflate;
        let hi = Vec3::new(-o.x, o.y + s.y, o.z + s.z) / 16.0 + inflate;
        let about = pivot(&c["pivot"]) / 16.0;
        let full = super::turn(angles(&c["rotation"]));
        let spin = Mat3::from_mat4(full);
        // 西东北南上下：四个角（每位 = 取不取大的那头，xyz）、法线。
        const FACES: [([u8; 4], Vec3); 6] = [
            ([0b110, 0b010, 0b000, 0b100], Vec3::NEG_X),
            ([0b011, 0b111, 0b101, 0b001], Vec3::X),
            ([0b010, 0b011, 0b001, 0b000], Vec3::NEG_Z),
            ([0b111, 0b110, 0b100, 0b101], Vec3::Z),
            ([0b110, 0b111, 0b011, 0b010], Vec3::Y),
            ([0b000, 0b001, 0b101, 0b100], Vec3::NEG_Y),
        ];
        let uv = &c["uv"];
        let n = s.floor();
        for (i, name) in ["west", "east", "north", "south", "up", "down"].into_iter().enumerate() {
            let (u, v, du, dv, spun, corners);
            if uv.is_array() {
                let (a, b) = (num(&uv[0]), num(&uv[1]));
                [u, v, du, dv] = match i {
                    0 => [a + n.z + n.x, b + n.z, n.z, n.y],
                    1 => [a, b + n.z, n.z, n.y],
                    2 => [a + n.z, b + n.z, n.x, n.y],
                    3 => [a + n.z + n.x + n.z, b + n.z, n.x, n.y],
                    4 => [a + n.z, b, n.x, n.z],
                    _ => [a + n.z + n.x, b + n.z, n.x, -n.z],
                };
                spun = 0;
                corners = if mirror && i < 2 { 1 - i } else { i };
            } else {
                let f = &uv[name];
                if f.is_null() {
                    continue;
                }
                [u, v, du, dv] = [num(&f["uv"][0]), num(&f["uv"][1]), num(&f["uv_size"][0]), num(&f["uv_size"][1])];
                spun = (f["uv_rotation"].as_i64().unwrap_or(0) / 90).rem_euclid(4) as usize;
                corners = if mirror && !(2..4).contains(&i) { i ^ 1 } else { i };
            }
            let (mut u0, mut u1, v0, v1) = (u / tex[0], (u + du) / tex[0], v / tex[1], (v + dv) / tex[1]);
            let mut normal = FACES[i].1;
            if mirror {
                normal.x = -normal.x;
            } else {
                std::mem::swap(&mut u0, &mut u1);
            }
            let ring = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
            for (k, b) in FACES[corners].0.into_iter().enumerate() {
                let p = Vec3::new(if b & 1 != 0 { hi.x } else { lo.x }, if b & 2 != 0 { hi.y } else { lo.y }, if b & 4 != 0 { hi.z } else { lo.z });
                self.vertices.push(Vertex { pos: spin * (p - about) + about, uv: ring[(k + spun) % 4], normal: spin * normal });
            }
        }
        Cube { lo, hi, spin: full, turn: Mat4::from_translation(about) * full * Mat4::from_translation(-about) }
    }
}
