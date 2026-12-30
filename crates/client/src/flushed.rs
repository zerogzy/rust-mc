//! 被冲走的掉落物（`Show::Flushed`，家具模组的马桶）：转着往下沉，沉完就没了。

use crate::blockitem::{self, Solid, Verts};
use glam::{DVec3, Mat4, Vec3};
use sim::item::Stack;
use world::visual::visuals;

/// 冲走一个要几刻。
const LIFE: u32 = 40;

pub struct Flushed {
    pub pos: DVec3,
    pub stack: Stack,
    pub age: u32,
}

pub fn tick(list: &mut Vec<Flushed>) {
    list.retain_mut(|f| {
        f.age += 1;
        f.age < LIFE
    });
}

pub fn emit(out: &mut Verts, list: &[Flushed], cam: DVec3, pt: f32, light: impl Fn(DVec3) -> [f32; 2]) {
    for f in list {
        let t = (f.age as f32 + pt) / LIFE as f32;
        let m = Mat4::from_translation((f.pos - cam).as_vec3() - Vec3::Y * (0.35 * t - 0.1)) * Mat4::from_rotation_y((t * t * 1080.0).to_radians());
        let lit = light(f.pos);
        if crate::modmodels::is_solid(f.stack.id) {
            out.solids.push(Solid { stack: f.stack.clone(), at: m * crate::modmodels::display(&f.stack, modapi::client::render::ItemDisplayContext::Fixed), light: lit });
        } else if let Some(look) = visuals().item(f.stack.id) {
            blockitem::emit(out, look, &(m * blockitem::display(&look.ground, false)), &Mat4::IDENTITY, lit, false);
        }
    }
}
