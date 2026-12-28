//! 灶上、锅里、砧板上的东西（DefaultStoveRenderer、SkilletRenderer、CuttingBoardRenderer）。

use glam::{Mat4, Vec3};
use modapi::{BlockId, Registrar};
use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRendererRegistrar};
use modapi::client::render::{ItemDisplayContext, WorldGraphics};
use modapi::dir::*;

use super::smoke::SPOTS;
use crate::items::thick;
use crate::kitchen::Board;

fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

/// 绕 y 转到朝 `f`（Direction.toYRot 取负）；`half` 再多转半圈。
fn yaw(f: usize, half: bool) -> Mat4 {
    let a: f32 = match f {
        S => 0.0,
        W => 90.0,
        N => 180.0,
        _ => 270.0,
    };
    Mat4::from_rotation_y(-(a + if half { 180.0 } else { 0.0 }).to_radians())
}

fn flat() -> Mat4 {
    Mat4::from_rotation_x(90f32.to_radians())
}

fn size(k: f32) -> Mat4 {
    Mat4::from_scale(Vec3::splat(k))
}

fn stove(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let base = c.pose * shift(0.5, 1.02, 0.5) * yaw(facing_of(c.state), true) * flat();
    for (s, (x, y)) in c.items.iter().zip(SPOTS) {
        if let Some(s) = s {
            g.item(s, ItemDisplayContext::Fixed, base * shift(x, y, 0.0) * size(0.375), c.light);
        }
    }
}

/// 一摞画几个。
fn pile(count: u8, max: u8) -> usize {
    if count > 1 { 1 + (count as f32 / max.max(1) as f32 * 4.0).ceil() as usize } else { 1 }
}

/// 一摞里每个歪一点，同一样东西总是歪得一样。
fn jitter(id: BlockId) -> impl FnMut() -> f32 {
    let mut rng = (id as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(187);
    move || {
        rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (((rng >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0) * 0.075
    }
}

fn skillet(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let Some(Some(s)) = c.items.first() else { return };
    let mut near = jitter(s.id);
    for i in 0..pile(s.count, s.max()) {
        let (x, z) = (near(), near());
        let m = c.pose * shift(0.5 + x, 0.1 + 0.03 * (i + 1) as f32, 0.5 + z) * yaw(facing_of(c.state), false) * flat() * size(0.5);
        g.item(s, ItemDisplayContext::Fixed, m, c.light);
    }
}

fn board(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let Some(Some(s)) = c.items.first() else { return };
    let f = facing_of(c.state);
    if c.data::<Board>().is_some_and(|b| b.carved) {
        let tilt: f32 = match s.name() {
            n if n.ends_with("pickaxe") || n.ends_with("hoe") => 225.0,
            "trident" => 135.0,
            _ => 180.0,
        };
        let m = c.pose * shift(0.5, 0.23, 0.5) * yaw(f, false) * Mat4::from_rotation_z(tilt.to_radians()) * size(0.6);
        return g.item(s, ItemDisplayContext::Fixed, m, c.light);
    }
    let n = pile(s.count, s.max());
    let mut near = jitter(s.id);
    for i in 0..n {
        let (x, z) = if n == 1 { (0.0, 0.0) } else { (near(), near()) };
        let h = 0.03 * (i + 1) as f32;
        let m = if thick(s) { shift(0.5 + x, 0.27 + h, 0.5 + z) * yaw(f, true) * size(0.8) } else { shift(0.5 + x, 0.08 + h, 0.5 + z) * yaw(f, true) * flat() * size(0.6) };
        g.item(s, ItemDisplayContext::Fixed, c.pose * m, c.light);
    }
}

pub fn register(r: &mut Registrar) {
    r.register_block_entity_renderer("farmersdelight:stove", stove);
    r.register_block_entity_renderer("farmersdelight:skillet", skillet);
    r.register_block_entity_renderer("farmersdelight:cutting_board", board);
}
