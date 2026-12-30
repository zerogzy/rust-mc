//! 方块实体怎么画（GrillRenderer、SeasoningBottleRenderer、BigVatRenderer、AdvancedRackRenderer、SkewerPlateRenderer、
//! SkewerRecipeBlockRenderer）。

use glam::{Mat4, Vec3};
use kaleidoscope_cookery::client::draw::{deg, rx, ry, rz, scale, shift};
use modapi::client::baked::{BakedRegistrar, StandaloneModel};
use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRendererRegistrar};
use modapi::client::render::{ItemDisplayContext, WorldGraphics};
use modapi::{IVec3, Registrar, Stack};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use crate::grill::Grill;
use crate::skewer::{cooked_of, own};
use crate::table::{LOOKS, NS};
use crate::{book, press};

/// SkewerPlateRenderer.LAYOUTS：一到五串在盘里怎么摆（x、y、z 像素，绕 y 转几度）。
const PLATE: [&[[f32; 4]]; 5] = [
    &[[8.0, 4.0, 6.3, 0.0]],
    &[[5.6, 4.15, 5.95, 0.0], [10.4, 4.2, 5.9, 0.0]],
    &[[5.6, 3.95, 6.35, 0.0], [10.4, 4.0, 6.3, 0.0], [8.0, 7.375, 7.65, -22.5]],
    &[[8.0, 3.95, 6.35, 0.0], [12.55, 4.0, 6.3, 0.0], [3.45, 4.0, 6.3, 0.0], [8.0, 7.325, 7.7, -45.0]],
    &[[8.0, 3.95, 6.35, 0.0], [12.55, 4.0, 6.3, 0.0], [3.45, 4.0, 6.3, 0.0], [10.4, 7.325, 7.4, -22.5], [5.7, 7.375, 7.35, -22.5]],
];

/// 盘里第 `i` 串（一共 `n` 串）的摆法；放在地上的（`block`）比端在手里的多转 180°。
pub fn plate_slot(n: usize, i: usize, block: bool) -> Option<Mat4> {
    let [x, y, z, turn] = *PLATE.get(n.checked_sub(1)?)?.get(i)?;
    let at = shift(x / 16.0, y / 16.0, z / 16.0) * ry(turn);
    Some(if block { at * rz(180.0) } else { at } * rx(90.0) * scale(0.8))
}

/// GrillBlockEntity.FlipAnimationData：看到翻面次数变了就记下时间，0.7 秒里把串抬起来转半圈。
struct Flip {
    seen: u16,
    at: Option<Instant>,
    heights: [f32; 3],
}

const FLIP: f32 = 0.7;

/// 第 `i` 根串抬多高、转多少度：`flips` 是翻过几次，`done` 是这一次翻到几成（1 = 停着）。
fn flip_pose(flips: u16, done: f32, height: f32) -> (f32, f32) {
    if flips == 0 || done >= 1.0 {
        return (0.0, flips as f32 * 180.0);
    }
    (height * (PI * done).sin(), (flips as f32 - 1.0 + done) * 180.0)
}

impl Flip {
    /// 现在翻到几成。
    fn see(&mut self, p: IVec3, flips: u16) -> f32 {
        if self.seen != flips {
            (self.seen, self.at) = (flips, Some(Instant::now()));
            let mut h = (p.x as i64).wrapping_mul(0x9E37_79B9) ^ (p.z as i64).wrapping_mul(0x85EB_CA6B) ^ p.y as i64 ^ flips as i64 * 341_873_128_712;
            for k in &mut self.heights {
                h = h.wrapping_mul(0x5DEE_CE66D).wrapping_add(11);
                *k = 0.28 + (h >> 24 & 0xFF_FFFF) as f32 / 16_777_216.0 * 0.1;
            }
        }
        self.at.map_or(1.0, |t| (t.elapsed().as_secs_f32() / FLIP).clamp(0.0, 1.0))
    }
}

/// 单独烘的模型，按整个名字查。
type Models = HashMap<String, StandaloneModel>;

/// 架上这根串画哪个模型：生的，翻过几次的，熟的，糊的。
fn on_grill(s: &Stack, g: Grill) -> Option<&'static str> {
    let cook = &LOOKS.skewers.get(own(s))?.cook;
    let at = |k: usize| cook.get(k).map(String::as_str);
    match g.phase {
        1 => at((g.flips as usize).min(3)),
        2 => None,
        3 => at(4),
        _ => None,
    }
}

fn grill(g: &mut dyn WorldGraphics, models: &Models, flips: &Mutex<HashMap<IVec3, Flip>>, c: &BlockEntityRenderCtx) {
    let now = Grill::of(c.numbers[0]);
    let mut all = flips.lock().unwrap_or_else(PoisonError::into_inner);
    // 走过的地方不一直记着
    if all.len() > 256 {
        all.retain(|_, f| f.at.is_some_and(|t| t.elapsed().as_secs_f32() < FLIP));
    }
    let f = all.entry(c.pos).or_insert(Flip { seen: now.flips, at: None, heights: [0.0; 3] });
    let done = f.see(c.pos, now.flips);
    // toYRot 是南 0、北 180；这里北是 0
    let at = c.pose * shift(0.5, 0.0, 0.5) * ry(180.0 - deg(c.state)) * shift(-0.5, 0.0, -0.5);
    for (i, s) in c.items.iter().take(3).enumerate() {
        let Some(s) = s else { continue };
        let (lift, turn) = flip_pose(now.flips, done, f.heights[i]);
        let m = at * shift((3.0 + i as f32 * 5.0) / 16.0, 0.3125 + lift, 0.390625) * rz(turn) * shift(0.0, 0.4375, 0.109375);
        if let Some(&model) = on_grill(s, now).and_then(|n| models.get(n)) {
            g.standalone(model, m * shift(-0.5, -0.5, -0.5), c.light);
            continue;
        }
        let shown = if now.phase == 2 { cooked_of(s.name()).and_then(|n| Stack::named(n, 1)).unwrap_or(s.clone()) } else { s.clone() };
        g.item(&shown, ItemDisplayContext::None, m, c.light);
    }
}

/// 一到四瓶按位置摆开。
fn bottles(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    const AT: [&[[f32; 2]]; 4] = [&[[0.0, 0.0]], &[[4.0, 3.0], [-3.0, -1.0]], &[[4.0, 4.0], [-3.0, 3.0], [3.0, -3.75]], &[[4.0, 5.0], [-3.0, 4.0], [3.5, -3.25], [-4.25, -3.25]]];
    let list: Vec<&Stack> = c.items.iter().flatten().collect();
    let Some(at) = list.len().checked_sub(1).and_then(|i| AT.get(i)) else { return };
    let mid = c.pose * shift(0.5, 0.5, 0.5) * ry(180.0 - deg(c.state));
    for (s, [x, z]) in list.into_iter().zip(*at) {
        g.item(s, ItemDisplayContext::None, mid * shift(x / 16.0, 0.0, z / 16.0), c.light);
    }
}

/// 大缸里的液面：装了几成分四档，颜色是液体的，熔岩辣椒油自己发光。
fn vat(g: &mut dyn WorldGraphics, water: StandaloneModel, lava: StandaloneModel, c: &BlockEntityRenderCtx) {
    const TINT: [u32; 6] = [0xFF_FFFF, 0x3F_76E4, 0xC0_8A24, 0xE0_4B2A, 0x9E_1B16, 0xFF_FFFF];
    let (amount, what) = (c.numbers[0] as u32, c.numbers[1] as usize);
    if amount == 0 || what == 0 || what >= press::VAT.len() {
        return;
    }
    let level = (amount * 4).div_ceil(press::ROOM as u32).clamp(1, 4);
    let at = c.pose * shift(0.0, (2.0 + level as f32 * 3.0) / 16.0 + 0.001, 0.0);
    let light = if what == 4 { [1.0, 1.0] } else { c.light };
    g.standalone_tinted(if what >= 4 { lava } else { water }, at, light, [TINT[what]; 2]);
}

/// 后 4 格的厨具挂在三个钩子上。
fn rack(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let at = c.pose * shift(0.5, 0.0, 0.5) * ry(-deg(c.state));
    for (s, x) in c.items.iter().skip(5).take(4).flatten().zip([-0.284, 0.0, 0.278]) {
        g.item(s, ItemDisplayContext::Fixed, at * shift(x, 0.0, -0.3) * scale(0.75) * rx(-180.0) * ry(25.0) * rz(-45.0), c.light);
    }
}

fn plate(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let list: Vec<&Stack> = c.items.iter().flatten().collect();
    let at = c.pose * shift(0.5, 0.0, 0.5) * ry(-deg(c.state)) * shift(-0.5, 0.0, -0.5);
    for (i, s) in list.iter().enumerate() {
        if let Some(slot) = plate_slot(list.len(), i, true) {
            g.item(s, ItemDisplayContext::Fixed, at * slot, c.light);
        }
    }
}

/// 挂墙串谱上画记的那串，压扁了贴在纸上。
fn recipe(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let Some(s) = c.items.first().and_then(|b| book::recorded(b.as_ref()?)) else { return };
    let m = c.pose * shift(0.5, 0.5, 0.5) * ry(-deg(c.state)) * shift(-0.5, -0.5, -0.5) * scale(0.5) * shift(1.0, 1.25, 0.01875) * rz(-55.0);
    g.item(&s, ItemDisplayContext::Fixed, m * Mat4::from_scale(Vec3::new(1.0, 1.0, 0.036_363_635)), c.light);
}

pub fn register(r: &mut Registrar) {
    let models: Models = LOOKS.skewers.values().flat_map(|l| &l.cook).map(|n| (n.clone(), r.register_standalone_model(n))).collect();
    let flips = Mutex::default();
    r.register_block_entity_renderer("kaleidoscope_grilling:grill", move |g, c| grill(g, &models, &flips, c));
    r.register_block_entity_renderer("kaleidoscope_grilling:seasoning_bottle", bottles);
    let [water, lava] = ["water", "lava"].map(|n| r.register_standalone_model(&format!("{NS}surface/{n}")));
    r.register_block_entity_renderer("kaleidoscope_grilling:big_vat", move |g, c| vat(g, water, lava, c));
    r.register_block_entity_renderer("kaleidoscope_grilling:advanced_rack", rack);
    r.register_block_entity_renderer("kaleidoscope_grilling:skewer_plate", plate);
    r.register_block_entity_renderer("kaleidoscope_grilling:skewer_recipe", recipe);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 翻面抬起来转半圈再落下() {
        assert_eq!(flip_pose(0, 1.0, 0.3), (0.0, 0.0));
        assert_eq!(flip_pose(2, 1.0, 0.3), (0.0, 360.0));
        let (lift, turn) = flip_pose(1, 0.5, 0.3);
        assert!((lift - 0.3).abs() < 1e-5 && (turn - 90.0).abs() < 1e-3);
    }

    #[test]
    fn 盘里最多五串() {
        assert!(plate_slot(0, 0, true).is_none() && plate_slot(5, 5, true).is_none() && plate_slot(6, 0, true).is_none());
        assert!((1..=5).all(|n| (0..n).all(|i| plate_slot(n, i, true).is_some())));
    }
}
