//! 不在区块网格里的东西：告示牌上的字、营火和架子上的物品、下落的方块、点着的 TNT、活塞正在推的方块。

use glam::{DVec3, IVec3, Mat4, Vec3};
use sim::level::{Kind, Level, Sign, kind};
use sim::uses::sign_yaw;
use world::BlockId;
use world::blocks::reg;
use world::visual::{Look, qflag, visuals};

use crate::blockitem::{self, Verts};
use crate::gui::{Gui, canvas, sign::{DIM, text_color}};
use crate::replica::block_entity::BlockEntities;

/// 告示牌的字、小物件最远画到多少格（原版方块实体 64 格）。
const FAR: f64 = 64.0;

pub fn block(out: &mut Verts, id: BlockId, seed: IVec3, m: Mat4, light: [f32; 2], white: f32) {
    block_with(out, id, seed, m, light, white, |_| None);
}

/// 手上的方块（第一人称）：m = 方块角 → 相机空间，to_world = 相机空间 → 世界朝向。
pub fn block_hand(out: &mut Verts, id: BlockId, m: Mat4, to_world: &Mat4, light: [f32; 2]) {
    let (a, b) = (out.solid.len(), out.glass.len());
    block(out, id, IVec3::ZERO, m, light, 0.0);
    for v in out.solid[a..].iter_mut().chain(&mut out.glass[b..]) {
        v.normal = to_world.transform_vector3(Vec3::from(v.normal)).normalize_or_zero().to_array();
        v.info[3] = 1;
    }
}

/// 扔出去的物品：朝着相机（ThrownItemRenderer）；模组登记过的自己画。
pub fn thrown(out: &mut Verts, lv: &Level, cam: DVec3, pt: f32, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    let own = modapi::client::thrown::ThrownRenderers::of(&lv.hooks);
    for t in &lv.thrown {
        let pos = t.old.lerp(t.pos, pt as f64);
        // `ThrowableProjectile.shouldRenderAtSqrDistance`：刚出手的不挡在眼前，64 格外不画
        let far = t.pos.distance_squared(cam);
        if t.life < 2 && far < 12.25 || far >= 64.0 * 64.0 {
            continue;
        }
        let (s, b) = light(pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32);
        let lit = [s as f32 / 15.0, b as f32 / 15.0];
        let at = Mat4::from_translation((pos - cam).as_vec3());
        if let Some(f) = own.and_then(|o| o.get(t.item.name())) {
            let ctx = modapi::client::thrown::ThrownRenderCtx { item: t.item.clone(), age: t.life as f32 + pt, pose: at, rot: [0.0; 2], color: -1, shake: 0.0, light: lit };
            f(&mut crate::modworld::ModWorld { verts: out, mode: crate::modworld::Mode::Layer, cam_pos: cam }, &ctx);
            continue;
        }
        let Some(look) = blockitem::paint_stack(&t.item, false, blockitem::At::Ground) else { continue };
        let d = (cam - pos).normalize_or_zero();
        let m = at * Mat4::from_rotation_y(d.x.atan2(d.z) as f32) * Mat4::from_rotation_x(-(d.y.asin() as f32)) * blockitem::display(&look.ground, false);
        blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, lit, false);
    }
}

/// 把一个方块的模型画在 m（方块角，相对相机）。white = 往白色提多少（TNT 闪）；turn = 单独动的那几块。
pub fn block_with(out: &mut Verts, id: BlockId, seed: IVec3, m: Mat4, light: [f32; 2], white: f32, turn: impl Fn(&world::visual::Quad) -> Option<Mat4>) {
    let v = visuals();
    let mut quads: Vec<&world::visual::Quad> = Vec::new();
    // 摆在世界里只由渲染器画的（旗帜），单独画这个方块时还用烘好的（`BuiltInBlockModels`）
    let look = v.baked_look(id);
    match look {
        Look::None => return,
        Look::Cube(_) => {
            // 整块的方块没有四边形表，用物品模型（摆法一样）
            if let Some(look) = v.item(reg().block(id).base) {
                quads.extend(blockitem::quads(look));
            }
        }
        // 活塞推着的一段枝干：顺着长的方向两头接着自己
        Look::Branch => {
            let b = world::branch::of(id).unwrap();
            let mut nb = [world::AIR; 6];
            (nb[b.axis() * 2], nb[b.axis() * 2 + 1]) = (id, id);
            world::branch::mesh(b, nb, [false; 6], v.branches, |q| quads.push(&v.quads[q as usize]), |_| {});
        }
        Look::Parts { .. } => v.pick_models_of(look, id, seed.x, seed.y, seed.z, |k| quads.extend(v.models[k as usize].iter().map(|e| &v.quads[e.quad as usize]))),
    }
    for q in quads {
        let m = turn(q).map_or(m, |t| m * t);
        let nm = glam::Mat3::from_mat4(m).inverse().transpose();
        let n = (nm * Vec3::from(q.shade_normal())).normalize_or_zero().to_array();
        let [r, g, b] = q.tint_rgb().map(|c| c * (1.0 + white * 1.5));
        let emit = (q.flags >> qflag::EMIT & 15) as f32 / 15.0;
        let [tex, layer] = blockitem::tex_info(q.layer);
        let list = if q.flags & qflag::TRANSLUCENT != 0 { &mut out.glass } else { &mut out.solid };
        for i in [0, 1, 2, 2, 3, 0] {
            list.push(gfx::EntityVertex {
                pos: m.transform_point3(q.pos[i].into()).to_array(),
                uv: q.uv[i],
                normal: n,
                color: [r, g, b, 1.0],
                light: [light[0].max(emit), light[1].max(emit)],
                info: [tex, layer, 3, 0],
            });
        }
    }
}

/// 一面字（AbstractSignRenderer.submitSignText）。m = 文字空间（像素，y 向下）→ 相对相机。
/// `dim`：不发光的字调暗到几成；`drop`：往下挪几像素。
fn text(out: &mut Verts, gui: &mut Gui, s: &Sign, side: usize, m: Mat4, step: f32, light: [f32; 2], near: bool, dim: f32, drop: f32) {
    let (color, outline) = text_color(s, side, dim);
    let light = if s.glow[side] { [1.0, 1.0] } else { light };
    let normal = m.transform_vector3(Vec3::Z).normalize_or_zero().to_array();
    for (i, line) in s.text[side].iter().enumerate().filter(|l| !l.1.is_empty()) {
        let w = gui.text_width(line);
        let (x, y) = (-(w / 2.0).floor(), i as f32 * step - 2.0 * step + drop);
        let mut cv = canvas::Canvas::new(1.0, gui.atlas.white);
        let mut lift = Vec::new();
        if let Some(o) = outline.filter(|_| near || color == 0xFF00_0000) {
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                gui.text(&mut cv, line, x + dx as f32, y + dy as f32, o, false);
            }
        }
        lift.resize(cv.verts.len(), 0.0f32);
        gui.text(&mut cv, line, x, y, color, false);
        lift.resize(cv.verts.len(), 0.3);
        for (v, z) in cv.verts.iter().zip(lift) {
            out.solid.push(gfx::EntityVertex {
                pos: m.transform_point3(Vec3::new(v.pos[0], v.pos[1], z)).to_array(),
                uv: [v.uv[0] / gfx::ATLAS[0] as f32, v.uv[1] / gfx::ATLAS[1] as f32],
                normal,
                color: v.color,
                light,
                info: [3, 0, 2, 0],
            });
        }
    }
}

/// `seen` = 副本里的方块实体；别的（下落的方块、活塞、时间）还从 `lv` 读。
pub fn emit(out: &mut Verts, lv: &Level, seen: &BlockEntities, lids: &crate::lids::Lids, flushed: &[crate::flushed::Flushed], gui: &mut Gui, get: impl Fn(IVec3) -> BlockId, cam: DVec3, pt: f32, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    let l = |p: DVec3| {
        let (s, b) = light(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
        [s as f32 / 15.0, b as f32 / 15.0]
    };
    let place = |p: DVec3| Mat4::from_translation((p - cam).as_vec3());
    let turn = |yaw: f32| Mat4::from_rotation_y(yaw.to_radians());
    let shift = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    for (p, be) in seen.iter() {
        let full = be.sign.as_ref().is_some_and(|s| s.text.iter().flatten().any(|t| !t.is_empty()));
        let c = p.as_dvec3() + 0.5;
        let far = c.distance_squared(cam);
        if far > FAR * FAR {
            continue;
        }
        let id = get(p);
        // 空的方块实体不用画
        if !full && be.items.iter().all(|s| s.is_none()) && !matches!(kind(id), Kind::IeMultiblock | Kind::Tech) {
            continue;
        }
        let base = place(p.as_dvec3());
        match kind(id) {
            Kind::IeMultiblock => crate::iedyn::emit(out, gui, &get, p, id, be, base, l(c), pt, far),
            Kind::Tech if matches!(sim::tech::tk(id), sim::tech::Tk::Mek(_)) => crate::mekdyn::emit(out, gui, p, id, be, base, l(c), pt),
            Kind::Tech => {
                let v0 = |q: IVec3| seen.get(q).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.v[0]);
                let around = crate::conveyor::Around { get: &get, v0: &v0 };
                crate::iedyn::emit_tech(out, p, id, be, base, l(c), pt, &around, far)
            }
            Kind::Sign => {
                let Some(s) = &be.sign else { continue };
                let n = reg().block(id).name;
                let lit = l(c);
                let yaw = sign_yaw(id);
                let style = sim::behavior::sign_style(id);
                let dim = style.map_or(DIM, |s| s.dim);
                for side in 0..2 {
                    let back = if side == 1 { turn(180.0) } else { Mat4::IDENTITY };
                    if n.contains("hanging") {
                        let k = style.map_or(0.0140625, |s| s.hanging_scale);
                        let m = base * shift(0.5, 0.9375, 0.5) * turn(-yaw) * shift(0.0, -0.3125, 0.0) * back * shift(0.0, -0.32, 0.073) * Mat4::from_scale(Vec3::new(k, -k, k));
                        text(out, gui, s, side, m, 9.0, lit, far < 256.0, dim, 0.0);
                    } else {
                        let k = 0.010416667;
                        let wall = if n.contains("wall") { shift(0.0, -0.3125, -0.4375) } else { Mat4::IDENTITY };
                        let m = base * shift(0.5, 0.5, 0.5) * turn(-yaw) * wall * back * shift(0.0, 0.33333334, 0.046666667) * Mat4::from_scale(Vec3::new(k, -k, k));
                        text(out, gui, s, side, m, 10.0, lit, far < 256.0, dim, style.map_or(0.0, |s| s.drop));
                    }
                }
            }
            Kind::Campfire => {
                let lit = l(c);
                let q = (sign_yaw(id) / 90.0) as usize;
                for (i, s) in be.items.iter().enumerate() {
                    let Some(look) = s.clone().and_then(|s| visuals().item(s.id)) else { continue };
                    let yaw = ((i + q) % 4) as f32 * 90.0;
                    let m = base * shift(0.5, 0.449_218_75, 0.5) * turn(-yaw) * Mat4::from_rotation_x(90f32.to_radians()) * shift(-0.3125, -0.3125, 0.0)
                        * Mat4::from_scale(Vec3::splat(0.375))
                        * shift(-0.5, -0.5, -0.5);
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            Kind::Shelf => {
                let lit = l(c);
                let low = be.data[0] != 0;
                for (i, s) in be.items.iter().enumerate() {
                    let Some(look) = s.clone().and_then(|s| visuals().item(s.id)) else { continue };
                    // 按内容现拼的（旗帜的图案）
                    let own = s.clone().and_then(|s| blockitem::special_of(&s).is_some().then(|| blockitem::paint_stack(&s, false, blockitem::At::Gui))).flatten();
                    let item = blockitem::display(&look.shelf, false);
                    let (lo, hi) = blockitem::bounds(look, &item);
                    let y = -lo.y - if low { 0.0 } else { (hi.y - lo.y) / 2.0 };
                    let m = base * shift(0.5, 0.5, 0.5) * turn(-sign_yaw(id)) * shift((i as f32 - 1.0) * 0.3125, if low { -0.25 } else { 0.0 }, -0.25)
                        * Mat4::from_scale(Vec3::splat(0.25))
                        * shift(0.0, y, 0.0)
                        * item;
                    match own {
                        Some(p) => blockitem::emit_paint(out, &p, &m, &Mat4::IDENTITY, lit, false),
                        None => blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false),
                    }
                }
            }
            _ => {}
        }
    }
    crate::flushed::emit(out, flushed, cam, pt, l);
    for (&p, lid) in &lids.map {
        let id = get(p);
        block_with(out, id, p, place(p.as_dvec3()), l(p.as_dvec3() + 0.5), 0.0, lid.turn(id, pt));
    }
    // 落着的方块、TNT 都是 0.98 见方
    let seen = |p: DVec3| crate::drawopts::sees(0.98, 0.98, p.distance_squared(cam));
    for f in lv.falling.iter().filter(|f| seen(f.pos)) {
        let p = f.old.lerp(f.pos, pt as f64);
        block(out, f.id, p.floor().as_ivec3(), place(p - DVec3::new(0.5, 0.0, 0.5)), l(p + DVec3::Y * 0.5), 0.0);
    }
    if let Some(tnt) = (!lv.tnt.is_empty()).then(|| reg().default_of("tnt")).flatten() {
        // IEExplosiveRenderer：火药桶一样胀、一样闪，画的是桶
        let barrel = reg().default_of("gunpowder_barrel").unwrap_or(tnt);
        for t in lv.tnt.iter().filter(|t| seen(t.pos)) {
            let tnt = if t.barrel { barrel } else { tnt };
            let p = t.old.lerp(t.pos, pt as f64);
            // TntRenderer：最后 10 刻胀大；每 5 刻闪一次白
            let left = t.fuse as f32 - pt + 1.0;
            let g = (1.0 - left / 10.0).clamp(0.0, 1.0);
            let s = if left < 10.0 { 1.0 + g.powi(4) * 0.3 } else { 1.0 };
            let m = place(p) * Mat4::from_translation(Vec3::new(0.0, 0.5, 0.0)) * Mat4::from_scale(Vec3::splat(s)) * shift(-0.5, -0.5, -0.5);
            block(out, tnt, IVec3::ZERO, m, l(p + DVec3::Y * 0.5), if t.fuse / 5 % 2 == 0 { 1.0 } else { 0.0 });
        }
    }
    for (&p, m) in &lv.moving {
        block(out, m.id, p, place(p.as_dvec3() + m.offset(pt)), l(p.as_dvec3() + 0.5), 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 朝北的架子中间那格放一块石头，画出来的正中。
    fn stone_on_shelf(data: [u16; 4]) -> Vec3 {
        let shelf = reg().with(reg().default_of("oak_shelf").expect("有橡木架子"), "facing", "north");
        let items = vec![None, sim::item::Stack::named("stone", 1), None];
        let seen = BlockEntities::only(IVec3::ZERO, shelf, sim::level::BlockEntity { items, data, ..Default::default() });
        let mut out = Verts::default();
        let mut gui = Gui::new(None, None, "en_us");
        emit(&mut out, &Level::new(0), &seen, &Default::default(), &[], &mut gui, |_| shelf, DVec3::ZERO, 1.0, |_, _, _| (15, 0));
        assert_eq!(out.solid.len(), 36, "前提：只画了那块石头");
        out.solid.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / 36.0
    }

    /// 架子上的东西按 `on_shelf` 摆（`ShelfRenderer`）。假模型的 `on_shelf` 往 z 挪 4，架子朝北，中间那格。
    #[test]
    fn shelf_uses_its_own_transform() {
        crate::testkit::in_child(concat!(module_path!(), "::shelf_uses_its_own_transform"), || {
            crate::testkit::install_item_visuals();
            let mid = stone_on_shelf([0; 4]);
            // 离背板 0.25，再按 0.25 的大小挪 4/16
            assert!(mid.distance(Vec3::new(0.5, 0.5, 0.75 - 0.0625)) < 1e-4, "{mid}");
        });
    }

    /// `align_items_to_bottom`：底边落在中线往下 0.25 的地方，石头高 0.25。
    #[test]
    fn shelf_aligns_items_to_the_bottom() {
        crate::testkit::in_child(concat!(module_path!(), "::shelf_aligns_items_to_the_bottom"), || {
            crate::testkit::install_item_visuals();
            let mid = stone_on_shelf([1, 0, 0, 0]);
            assert!(mid.distance(Vec3::new(0.5, 0.375, 0.75 - 0.0625)) < 1e-4, "{mid}");
        });
    }
}
