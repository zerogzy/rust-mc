//! 玩家拉弓的样子：弓的三张贴图、第一人称往后拉、第三人称两臂举弓。
//!
//! 照抄原版 26.3 net/minecraft/client/renderer/FirstPersonHandsAndItemsRenderer.java（`case BOW`）、
//! net/minecraft/client/model/HumanoidModel.java（`BOW_AND_ARROW`）；贴图的分界照官方 jar 的 assets/minecraft/items/bow.json

use super::RAD;
use glam::{Mat4, Vec3};
use modapi::client::item_model::{ItemLook, ItemModel, ItemModelRegistrar, ModelPart};
use modapi::client::render::{HumanoidPose, HumanoidRenderState, InteractionHand, ItemDisplayContext, RenderHand, RenderRegistrar, WorldGraphics};
use modapi::{ItemKey, Registrar, Stack};
use std::f32::consts::FRAC_PI_2;

struct BowModel;

impl ItemModel for BowModel {
    fn models(&self) -> Vec<String> {
        ["bow", "bow_pulling_0", "bow_pulling_1", "bow_pulling_2"].map(|n| format!("minecraft:item/{n}")).into()
    }

    fn look(&self, _: &Stack, _: bool) -> ItemLook {
        one(0)
    }

    fn look_using(&self, _: &Stack, ticks: u32) -> Option<ItemLook> {
        Some(one(frame(ticks)))
    }
}

pub(super) fn one(model: usize) -> ItemLook {
    ItemLook { parts: vec![ModelPart::new(model, [0xFF_FFFF; 2])], ..ItemLook::default() }
}

/// 拉了几刻画第几张：`use_duration` 乘 0.05，到 0.65、0.9 换。
pub fn frame(ticks: u32) -> usize {
    match ticks as f32 * 0.05 {
        t if t >= 0.9 => 3,
        t if t >= 0.65 => 2,
        _ => 1,
    }
}

fn is_bow(s: Option<Stack>) -> bool {
    s.is_some_and(|s| s.name() == "bow")
}

fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

fn first_person(ev: &mut RenderHand, g: &mut dyn WorldGraphics) {
    let off = ev.hand == InteractionHand::OffHand;
    let Some((_, used)) = ev.state.player.using_item().filter(|u| u.0 == off) else { return };
    let Some(stack) = ev.stack.clone().filter(|s| is_bow(Some(s.clone()))) else { return };
    let left = off != ev.state.player.left_handed();
    let i = if left { -1.0 } else { 1.0 };
    let m = shift(i * 0.56, -0.52, -0.72) * pull(i, used as f32 + ev.partial_tick - 1.0);
    let at = if left { ItemDisplayContext::FirstPersonLeftHand } else { ItemDisplayContext::FirstPersonRightHand };
    g.item(&stack, at, ev.pose * m, ev.light);
    ev.cancel();
}

/// `case BOW`；`i` 右手 1、左手 -1，`t` 是拉了几刻（带小数）。
fn pull(i: f32, t: f32) -> Mat4 {
    let p = t / 20.0;
    let pow = ((p * p + p * 2.0) / 3.0).min(1.0);
    let shake = if pow > 0.1 { ((t - 0.1) * 1.3).sin() * (pow - 0.1) * 0.004 } else { 0.0 };
    shift(i * -0.278_568_2, 0.183_443_87, 0.157_315_31)
        * Mat4::from_rotation_x(-13.935 * RAD)
        * Mat4::from_rotation_y(i * 35.3 * RAD)
        * Mat4::from_rotation_z(i * -9.785 * RAD)
        * shift(0.0, shake, 0.0)
        * shift(0.0, 0.0, pow * 0.04)
        * Mat4::from_scale(Vec3::new(1.0, 1.0, 1.0 + pow * 0.2))
        * Mat4::from_rotation_y(-i * 45.0 * RAD)
}

/// `BOW_AND_ARROW`
fn arms(p: &mut HumanoidPose, s: &HumanoidRenderState) {
    let Some((off, _)) = s.player.using_item() else { return };
    if !is_bow(if off { s.player.off_hand() } else { s.player.main_hand() }) {
        return;
    }
    let (y, x) = (p.head.y_rot, p.head.x_rot - FRAC_PI_2);
    let (right, left) = if off != s.player.left_handed() { (-0.5, 0.1) } else { (-0.1, 0.5) };
    (p.right_arm.y_rot, p.right_arm.x_rot) = (y + right, x);
    (p.left_arm.y_rot, p.left_arm.x_rot) = (y + left, x);
}

pub fn register(r: &mut Registrar, bow: ItemKey) {
    r.register_item_model(bow, BowModel);
    r.on_render_hand(first_person);
    r.on_humanoid_setup_anim(arms);
}

#[cfg(test)]
mod tests {
    use super::*;

    // player-bow / 拉弓的样子 / 三张贴图
    #[test]
    fn frames_change_at_13_and_18() {
        assert_eq!([1, 12, 13, 17, 18, 60].map(frame), [1, 1, 2, 2, 3, 3]);
    }
}
