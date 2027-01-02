//! 老鼠、麻雀、稻草人的模型（`data/models.txt`，`mods/farmers_dislikes/tools/模型.py` 生成）和关键帧动作。
//!
//! 一行一条：
//! - `layer <名字> <贴图宽> <贴图高>`：下面都是这一种的
//! - `part <名字> <父零件，根是 -> <x y z> <x y z 转角，弧度>`：父零件写在前面
//! - `box <u> <v> <x y z> <宽 高 深> <放大> <镜像 0/1>`：上一个零件的方块

use modapi::Vec3;
use modapi::client::model::{CubeDefinition, LayerDefinition, MeshDefinition, ModelPart, PartDefinition, PartPose};

static TEXT: &str = include_str!("../../data/models.txt");

struct Part {
    name: &'static str,
    parent: &'static str,
    pose: PartPose,
    cubes: Vec<CubeDefinition>,
}

fn nums<const N: usize>(w: &[&str]) -> [f32; N] {
    assert_eq!(w.len(), N, "models.txt 这一行的数不对：{w:?}");
    std::array::from_fn(|i| w[i].parse().expect("models.txt 里应是数"))
}

/// `Model.createBodyLayer`。
pub fn layer(name: &str) -> LayerDefinition {
    let mut size = [0.0; 2];
    let (mut parts, mut on): (Vec<Part>, bool) = (Vec::new(), false);
    for line in TEXT.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let w: Vec<&'static str> = line.split(' ').collect();
        match w[0] {
            "layer" => {
                on = w[1] == name;
                if on {
                    size = nums(&w[2..]);
                }
            }
            _ if !on => {}
            "part" => {
                let [x, y, z, rx, ry, rz] = nums(&w[3..]);
                parts.push(Part { name: w[1], parent: w[2], pose: PartPose::offset_and_rotation(x, y, z, rx, ry, rz), cubes: Vec::new() });
            }
            "box" => {
                let [u, v, x, y, z, w, h, d, grow, mirror] = nums(&w[1..]);
                let c = CubeDefinition { tex: [u as i32, v as i32], origin: [x, y, z], size: [w, h, d], grow: [grow; 3], mirror: mirror != 0.0 };
                parts.last_mut().expect("方块前面应有零件").cubes.push(c);
            }
            k => panic!("models.txt 里认不得的一行：{k}"),
        }
    }
    assert!(!parts.is_empty(), "models.txt 里没有 {name}");
    let mut mesh = MeshDefinition::new();
    children(&parts, "-", mesh.get_root());
    LayerDefinition::create(mesh, size[0] as u32, size[1] as u32)
}

fn children(parts: &[Part], of: &str, out: &mut PartDefinition) {
    for p in parts.iter().filter(|p| p.parent == of) {
        children(parts, p.name, out.add_or_replace(p.name, PartDefinition::new(p.cubes.clone(), p.pose)));
    }
}

/// 按名字找零件，不管在第几层。
pub fn part<'a>(p: &'a mut ModelPart, name: &str) -> Option<&'a mut ModelPart> {
    for (n, c) in p.children_mut() {
        if n == name {
            return Some(c);
        }
        if let Some(x) = part(c, name) {
            return Some(x);
        }
    }
    None
}

/// 一段关键帧动作（原版 `AnimationDefinition`，都是循环的）：转多少度、挪多少像素，加在默认姿势上。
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
    /// `KeyframeAnimations.animate`：第 t 秒是多少。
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

/// 放一段动作：第 t 秒，幅度 k。
pub fn play(root: &mut ModelPart, c: &Clip, t: f32, k: f32) {
    let t = t.rem_euclid(c.len);
    for tr in c.tracks {
        let v = tr.at(t) * k;
        let Some(p) = part(root, tr.bone) else { continue };
        if tr.shift {
            (p.x, p.y, p.z) = (p.x + v.x, p.y - v.y, p.z + v.z);
        } else {
            let v = v * (std::f32::consts::PI / 180.0);
            (p.x_rot, p.y_rot, p.z_rot) = (p.x_rot + v.x, p.y_rot + v.y, p.z_rot + v.z);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::clips::*;

    /// farmers-dislikes / 老鼠和麻雀：动作里的零件模型上都有。
    #[test]
    fn clips_fit_the_models() {
        for (name, clips) in [("rat", vec![&RAT_IDLE, &RAT_RUN]), ("sparrow", vec![&SPARROW_IDLE, &SPARROW_PECK, &SPARROW_WALK, &SPARROW_FLY]), ("scarecrow", vec![])] {
            let mut root = layer(name).bake_root();
            for t in clips.iter().flat_map(|c| c.tracks) {
                // 原件跑动里有两条写给叫 rat 的零件，模型上没有这个名字，原件也是跳过
                if (name, t.bone) == ("rat", "rat") {
                    continue;
                }
                assert!(part(&mut root, t.bone).is_some(), "{name} 没有 {}", t.bone);
            }
        }
    }
}
