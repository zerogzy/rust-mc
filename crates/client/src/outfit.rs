//! 身上各部分的姿势。模组的护甲由 `Registrar::register_worn_layer` 画。

use crate::player_model::PartPose;
use glam::{Mat4, Vec3};

/// 人形模型各部件现在的姿势（HumanoidModel：头、身子、右臂、左臂、右腿、左腿）和显示哪些。
pub struct Body {
    /// 模型坐标 → 画的坐标（LivingEntityRenderer 那套翻转、缩放都在里面）。
    pub root: Mat4,
    pub parts: [PartPose; 6],
    pub head: bool,
    pub body: bool,
}

/// 盔甲架（ArmorStandArmorModel 的默认姿势：右臂 −15°/10°、左臂 −10°/−10°、腿 ±1°，头往下 1 像素、腿在 11）。
pub fn stand_body(root: Mat4) -> Body {
    let d = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) * (std::f32::consts::PI / 180.0);
    let at = |x: f32, y: f32, r: Vec3| PartPose { x, y, z: 0.0, x_rot: r.x, y_rot: r.y, z_rot: r.z };
    Body {
        root,
        parts: [
            at(0.0, 1.0, Vec3::ZERO),
            at(0.0, 0.0, Vec3::ZERO),
            at(-5.0, 2.0, d(-15.0, 0.0, 10.0)),
            at(5.0, 2.0, d(-10.0, 0.0, -10.0)),
            at(-1.9, 11.0, d(1.0, 0.0, 1.0)),
            at(1.9, 11.0, d(-1.0, 0.0, -1.0)),
        ],
        head: true,
        body: true,
    }
}
