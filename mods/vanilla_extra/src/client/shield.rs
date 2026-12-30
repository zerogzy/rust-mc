//! 盾牌的样子：板子和把手，装饰过的贴底色和图案；举着时换一套摆法。
//!
//! 照抄原版 26.3 net/minecraft/client/renderer/special/ShieldSpecialRenderer.java、
//! model/object/equipment/ShieldModel.java；摆法照官方 jar 的 assets/minecraft/items/shield.json
//! 改动：图案层交给引擎叠成一张贴图，和旗帜一样；手臂和第一人称的动作在引擎里，照组件认，不只盾牌有。

use super::banner::{Textures, cube};
use super::bow::one;
use crate::banner::layers;
use crate::shield::base_color;
use modapi::client::baked::BakedRegistrar;
use modapi::client::item_model::{ItemLook, ItemModel, ItemModelRegistrar};
use modapi::client::special_model::{SpecialFace, SpecialModel, SpecialModelRegistrar};
use modapi::{ItemKey, Registrar, Stack};

/// 只用来定怎么摆：平时的、举着的。
struct ShieldModel;

impl ItemModel for ShieldModel {
    fn models(&self) -> Vec<String> {
        ["shield", "shield_blocking"].map(|n| format!("minecraft:item/{n}")).into()
    }

    fn look(&self, _: &Stack, _: bool) -> ItemLook {
        one(0)
    }

    fn look_using(&self, _: &Stack, _: u32) -> Option<ItemLook> {
        Some(one(1))
    }
}

/// `ShieldModel.createLayer`，再照 `ShieldSpecialRenderer.DEFAULT_TRANSFORMATION` 翻过来；单位是格。
fn faces(layered: bool) -> Vec<SpecialFace> {
    let plate = cube([0, 0], [-6.0, -11.0, -2.0], [12.0, 22.0, 1.0]);
    let handle = cube([26, 0], [-1.0, -3.0, -1.0], [2.0, 6.0, 6.0]);
    plate.into_iter().chain(handle).map(|(c, uv)| SpecialFace { corners: c.map(|p| [p.x / 16.0, -p.y / 16.0, -p.z / 16.0]), uv, layered }).collect()
}

pub fn register(r: &mut Registrar, shield: ItemKey) {
    let patterned = Textures::register(r, "shield", "shield_base");
    let plain = r.register_world_texture("entity/shield/shield_base_nopattern");
    r.register_item_model(shield, ShieldModel);
    let [bare, painted] = [false, true].map(faces);
    r.register_special_model(shield, move |s| {
        let (color, layers) = (base_color(s), layers(s));
        if color.is_none() && layers.is_empty() {
            return Some(SpecialModel { faces: bare.clone(), base: plain, layers: Vec::new() });
        }
        // 只有图案没有底色的当白底
        Some(SpecialModel { faces: painted.clone(), base: patterned.base, layers: patterned.layers(color.unwrap_or(0), &layers) })
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    // vanilla-extra-shields / 盾牌的样子：12×22×1 的板子，2×6×6 的把手
    #[test]
    fn plate_and_handle() {
        let all = faces(false);
        assert_eq!(all.len(), 12);
        let bounds = |f: &[SpecialFace]| {
            let at = |i: usize| f.iter().flat_map(|f| f.corners).map(move |c| c[i] * 16.0);
            [0, 1, 2].map(|i| (at(i).fold(f32::MAX, f32::min), at(i).fold(f32::MIN, f32::max)))
        };
        assert_eq!(bounds(&all[..6]), [(-6.0, 6.0), (-11.0, 11.0), (1.0, 2.0)]);
        assert_eq!(bounds(&all[6..]), [(-1.0, 1.0), (-3.0, 3.0), (-5.0, 1.0)]);
    }
}
