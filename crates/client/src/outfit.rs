//! 身上各部分的姿势，和还在引擎里的屠宰工艺衣服的画法。模组的护甲由 `Registrar::register_worn_layer` 画。

use crate::blockitem::Verts;
use crate::player_model::PartPose;
use glam::{Mat4, Vec3};
use world::BlockId;

/// 人形模型各部件现在的姿势（HumanoidModel：头、身子、右臂、左臂、右腿、左腿）和显示哪些。
pub struct Body {
    /// 模型坐标 → 画的坐标（LivingEntityRenderer 那套翻转、缩放都在里面）。
    pub root: Mat4,
    pub parts: [PartPose; 6],
    pub head: bool,
    pub body: bool,
}

/// 屠宰工艺的衣服（ButcherCraftArmorItem → HumanoidArmorLayer）：armor[k] = 第 k 个盔甲格穿的（0 脚 1 腿 2 胸 3 头）。
/// 哪个格子露哪几块照 setPartVisibility；头套还把身子那块也画出来（getHumanoidArmorModel 里 body.visible = true）。
pub fn butcher_worn(verts: &mut Verts, b: &Body, armor: [Option<BlockId>; 4], light: [f32; 2]) {
    for (k, id) in armor.iter().enumerate() {
        let Some(id) = *id else { continue };
        let Some((slot, model, tex)) = sim::food::bc::armor(id).filter(|a| a.0 == k) else { continue };
        let (Some(m), Some(t)) = (crate::boxes::model(&format!("BcArmor.{model}")), crate::boxes::texture(&format!("bc_armor_{tex}"))) else { continue };
        let hood = sim::food::bc::shows_body(id);
        let on = |n: &str| -> Option<Mat4> {
            let (i, shown) = match n {
                "head" | "hat" => (0, slot == 3),
                "body" => (1, slot == 2 || slot == 1 || hood),
                "right_arm" => (2, slot == 2),
                "left_arm" => (3, slot == 2),
                "right_leg" => (4, slot <= 1),
                "left_leg" => (5, slot <= 1),
                _ => return None,
            };
            let ok = shown && if i == 0 { b.head } else { b.body };
            ok.then(|| b.root * b.parts[i].matrix())
        };
        m.emit_on(&mut verts.solid, &on, t, light);
    }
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
