//! 骨骼模型和关键帧动画，按 GeckoLib 4.9.3（MIT）的规则重写：
//! 读 Blockbench 的 geo.json / animation.json，控制器带过渡、缓动、声音帧。
//! 骨头全部用编号，运行时不查名字、不分配。

mod anim;
mod control;
mod ease;
mod layers;
mod model;
mod molang;

pub use anim::{Anim, AnimSet, Event, Loop, What};
pub use control::{Controller, Play, Stage, State, Transition};
pub use ease::Ease;
pub use layers::{Points, Rigged};
pub use model::{Bone, Cube, Model, Vertex};

use glam::{EulerRot, Mat4, Quat, Vec3};

/// 一根骨头的姿势：转（弧度）、挪（像素）、缩放。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub rot: Vec3,
    pub pos: Vec3,
    pub scale: Vec3,
}

impl Pose {
    pub fn rest(rot: Vec3) -> Self {
        Self { rot, pos: Vec3::ZERO, scale: Vec3::ONE }
    }

    /// RenderUtil.prepMatrixForBone：绕枢轴转（顶点是模型里的绝对坐标，单位格）。
    pub fn matrix(&self, pivot: Vec3) -> Mat4 {
        let p = pivot / 16.0;
        Mat4::from_translation(Vec3::new(-self.pos.x, self.pos.y, self.pos.z) / 16.0 + p) * turn(self.rot) * Mat4::from_scale(self.scale) * Mat4::from_translation(-p)
    }
}

/// 先 X 再 Y 再 Z。
pub fn turn(r: Vec3) -> Mat4 {
    Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, r.z, r.y, r.x))
}

#[cfg(test)]
mod tests;
