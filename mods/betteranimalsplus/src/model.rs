//! `data/models.txt`：每个模型的零件树、方块和成套的姿势（坐、开屏）。
//!
//! 一行一条：
//! - `layer <名字> <贴图宽> <贴图高>`：下面都是这一种的
//! - `part <名字> <父零件，根是 -> <x y z> <x y z 转角，弧度>`：父零件写在前面
//! - `box <u> <v> <x y z> <宽 高 深> <放大> <镜像 0/1>`：上一个零件的方块
//! - `pose <名字>`、`rot <零件> <x y z 转角>`：这套姿势里要改的零件

use modapi::client::model::{CubeDefinition, LayerDefinition, MeshDefinition, PartDefinition, PartPose};
use std::sync::LazyLock;

static TEXT: &str = include_str!("../data/models.txt");

struct Part {
    name: &'static str,
    parent: Option<usize>,
    pose: PartPose,
    cubes: Vec<CubeDefinition>,
}

/// 一套姿势：零件和它的转角。
pub type Rotations = Vec<(&'static str, [f32; 3])>;

/// 一个模型。
pub struct Source {
    pub name: &'static str,
    tex: [u32; 2],
    parts: Vec<Part>,
    pub poses: Vec<(&'static str, Rotations)>,
}

fn nums<const N: usize>(w: &[&str]) -> [f32; N] {
    assert_eq!(w.len(), N, "models.txt 这一行的数不对：{w:?}");
    std::array::from_fn(|i| w[i].parse().expect("models.txt 里应是数"))
}

static ALL: LazyLock<Vec<Source>> = LazyLock::new(|| {
    let mut all: Vec<Source> = Vec::new();
    for line in TEXT.lines().filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let w: Vec<&'static str> = line.split(' ').collect();
        if w[0] == "layer" {
            let [tw, th] = nums(&w[2..]);
            all.push(Source { name: w[1], tex: [tw as u32, th as u32], parts: Vec::new(), poses: Vec::new() });
            continue;
        }
        let s = all.last_mut().expect("models.txt 开头应是 layer");
        match w[0] {
            "part" => {
                let [x, y, z, rx, ry, rz] = nums(&w[3..]);
                let parent = (w[2] != "-").then(|| s.parts.iter().position(|p| p.name == w[2]).expect("父零件写在前面"));
                s.parts.push(Part { name: w[1], parent, pose: PartPose::offset_and_rotation(x, y, z, rx, ry, rz), cubes: Vec::new() });
            }
            "box" => {
                let [u, v, x, y, z, w, h, d, grow, mirror] = nums(&w[1..]);
                let c = CubeDefinition { tex: [u as i32, v as i32], origin: [x, y, z], size: [w, h, d], grow: [grow; 3], mirror: mirror != 0.0 };
                s.parts.last_mut().expect("方块前面应有零件").cubes.push(c);
            }
            "pose" => s.poses.push((w[1], Vec::new())),
            "rot" => s.poses.last_mut().expect("转角前面应有姿势").1.push((w[1], nums(&w[2..]))),
            k => panic!("models.txt 里认不得的一行：{k}"),
        }
    }
    all
});

/// 按名字取一个（`deer`、`boar`、…）。
pub fn source(name: &str) -> &'static Source {
    ALL.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("models.txt 里没有 {name}"))
}

impl Source {
    /// `Model*.createBodyLayer`。
    pub fn layer(&self) -> LayerDefinition {
        let mut mesh = MeshDefinition::new();
        self.children(None, mesh.get_root());
        LayerDefinition::create(mesh, self.tex[0], self.tex[1])
    }

    fn children(&self, of: Option<usize>, out: &mut PartDefinition) {
        for (i, p) in self.parts.iter().enumerate().filter(|(_, p)| p.parent == of) {
            let child = out.add_or_replace(p.name, PartDefinition::new(p.cubes.clone(), p.pose));
            self.children(Some(i), child);
        }
    }
}

/// 全部模型的名字。
pub fn names() -> impl Iterator<Item = &'static str> {
    ALL.iter().map(|s| s.name)
}
