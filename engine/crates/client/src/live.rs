//! 不在区块网格里的东西：告示牌上的字、营火和架子上的物品、下落的方块、点着的 TNT、活塞正在推的方块。

use glam::{DVec3, IVec3, Mat4, Vec3};
use sim::level::{Kind, Level, Sign, kind};
use sim::uses::sign_yaw;
use world::BlockId;
use world::blocks::reg;
use world::visual::{Look, qflag, visuals};

use crate::blockitem::{self, Verts};
use crate::gui::{Gui, canvas, sign::text_color};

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

/// 森罗酒馆扔出去的瓶子：燃烧瓶是缩一半、边飞边翻的方块（ThrownMolotovRenderer）；酒是朝着相机的物品（ThrownItemRenderer）。
pub fn thrown(out: &mut Verts, lv: &Level, cam: DVec3, pt: f32, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    for t in &lv.thrown {
        let pos = t.old.lerp(t.pos, pt as f64);
        let (s, b) = light(pos.x.floor() as i32, pos.y.floor() as i32, pos.z.floor() as i32);
        let lit = [s as f32 / 15.0, b as f32 / 15.0];
        let at = Mat4::from_translation((pos - cam).as_vec3());
        if t.molotov() {
            let r = (t.life as f32 + pt) * 20.0;
            let m = at
                * Mat4::from_scale(Vec3::splat(0.5))
                * Mat4::from_rotation_y(r.to_radians())
                * Mat4::from_rotation_x((r * 0.7).to_radians())
                * Mat4::from_translation(Vec3::splat(-0.5));
            block(out, t.item.id, IVec3::ZERO, m, lit, 0.0);
            continue;
        }
        let Some(look) = blockitem::paint_at(t.item.id, t.item.tag, false, blockitem::At::Ground) else { continue };
        let d = (cam - pos).normalize_or_zero();
        let m = at * Mat4::from_rotation_y(d.x.atan2(d.z) as f32) * Mat4::from_rotation_x(-(d.y.asin() as f32)) * blockitem::display(&look.ground, false);
        blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, lit, false);
    }
}

/// 把一个方块的模型画在 m（方块角，相对相机）。white = 往白色提多少（TNT 闪）；turn = 单独动的那几块。
pub fn block_with(out: &mut Verts, id: BlockId, seed: IVec3, m: Mat4, light: [f32; 2], white: f32, turn: impl Fn(&world::visual::Quad) -> Option<Mat4>) {
    let v = visuals();
    let mut quads: Vec<&world::visual::Quad> = Vec::new();
    match v.look(id) {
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
        Look::Parts { .. } => v.pick_models(id, seed.x, seed.y, seed.z, |k| quads.extend(v.models[k as usize].iter().map(|e| &v.quads[e.quad as usize]))),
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
/// canvas = 农夫乐事帆布告示牌（CanvasSignRenderer：不发光的字没那么暗，立着的往下挪 1 像素）。
fn text(out: &mut Verts, gui: &mut Gui, s: &Sign, side: usize, m: Mat4, step: f32, light: [f32; 2], near: bool, canvas: bool, drop: f32) {
    let (color, outline) = text_color(s, side, canvas);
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

/// 森罗酒馆 TextBlockEntityRender.doTextRender：按宽度折行、按对齐放，染料色压暗 0.6；发光的用原色，黑字或 16 格内描边、全亮。
/// m 已经缩放好（字的一个像素）。bold = 立牌的粗体（多描一遍往右 1 像素，每个字宽 +1）。
fn board_text(out: &mut Verts, gui: &mut Gui, s: &Sign, m: Mat4, max_w: f32, max_lines: usize, line_h: f32, bold: bool, light: [f32; 2], near: bool) {
    let (text, align) = sim::food::kt::text_of(s);
    if text.trim().is_empty() {
        return;
    }
    const TEXT: [u32; 16] = [16777215, 16738335, 16711935, 10141901, 16776960, 12582656, 16738740, 8421504, 13882323, 65535, 10494192, 255, 9127187, 65280, 16711680, 0];
    let c = TEXT[s.color[0] as usize & 15];
    let glow = s.glow[0];
    let dark = if c == 0 && glow { 0xFFF0_EBCC } else { [16, 8, 0].iter().fold(0xFF00_0000, |a, k| a | (((c >> k & 255) as f64 * 0.6) as u32) << k) };
    let (color, outline, light) = if glow { (0xFF00_0000 | c, (c == 0 || near).then_some(dark), [1.0, 1.0]) } else { (dark, None, light) };
    let width = |g: &mut Gui, t: &str| g.text_width(t) + if bold { t.chars().count() as f32 } else { 0.0 };
    // Font.split：回车分段，超宽按词（没有空格就按字）折
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for ch in para.chars() {
            line.push(ch);
            if width(gui, &line) > max_w && line.chars().count() > 1 {
                let cut = match line.rfind(' ') {
                    Some(i) if i > 0 && ch != ' ' => i + 1,
                    _ => line.len() - ch.len_utf8(),
                };
                let rest = line[cut..].to_string();
                line.truncate(cut);
                lines.push(std::mem::replace(&mut line, rest));
            }
        }
        lines.push(line);
    }
    let normal = m.transform_vector3(Vec3::Z).normalize_or_zero().to_array();
    for (i, line) in lines.iter().take(max_lines).enumerate() {
        let w = width(gui, line);
        let x = match align {
            0 => -max_w / 2.0,
            2 => max_w / 2.0 - w,
            _ => -w / 2.0,
        };
        let y = i as f32 * line_h - 19.0;
        let mut cv = canvas::Canvas::new(1.0, gui.atlas.white);
        let mut lift = Vec::new();
        if let Some(o) = outline {
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                gui.text(&mut cv, line, x + dx as f32, y + dy as f32, o, false);
            }
        }
        lift.resize(cv.verts.len(), 0.0f32);
        gui.text(&mut cv, line, x, y, color, false);
        if bold {
            gui.text(&mut cv, line, x + 1.0, y, color, false);
        }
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

pub fn emit(out: &mut Verts, lv: &Level, lids: &crate::lids::Lids, home: &crate::home::Rig, gui: &mut Gui, get: impl Fn(IVec3) -> BlockId, cam: DVec3, pt: f32, seat: Option<(IVec3, f32)>, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    let l = |p: DVec3| {
        let (s, b) = light(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
        [s as f32 / 15.0, b as f32 / 15.0]
    };
    let place = |p: DVec3| Mat4::from_translation((p - cam).as_vec3());
    let turn = |yaw: f32| Mat4::from_rotation_y(yaw.to_radians());
    let shift = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    for (&p, be) in &lv.entities {
        let full = be.sign.as_ref().is_some_and(|s| s.text.iter().flatten().any(|t| !t.is_empty()));
        let c = p.as_dvec3() + 0.5;
        let far = c.distance_squared(cam);
        if far > FAR * FAR {
            continue;
        }
        let id = get(p);
        // 空的方块实体不用画；冷切火腿、石磨没装东西也要画模型
        if !full && be.home.is_none() && be.items.iter().all(|s| s.is_none()) && !matches!(kind(id), Kind::KcBite9 | Kind::KcMill | Kind::KcTeapot | Kind::KcTrash | Kind::KcBanner | Kind::KcRecipe) && !(matches!(kind(id), Kind::KgVat | Kind::KtTub) && be.data[0] > 0) && !matches!(kind(id), Kind::KtBarrel | Kind::KtSignature | Kind::KtShaker | Kind::KtStool | Kind::KtChalk | Kind::BcGrinder | Kind::BcHead | Kind::BcWallHead | Kind::IeMultiblock | Kind::Tech) {
            continue;
        }
        let base = place(p.as_dvec3());
        match kind(id) {
            Kind::IeMultiblock => crate::iedyn::emit(out, gui, &get, p, id, be, base, l(c), pt, far),
            Kind::Tech if matches!(sim::tech::tk(id), sim::tech::Tk::Mek(_)) => crate::mekdyn::emit(out, gui, p, id, be, base, l(c), pt),
            Kind::Tech => {
                let v0 = |q: IVec3| lv.entities.get(&q).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.v[0]);
                let around = crate::conveyor::Around { get: &get, v0: &v0 };
                crate::iedyn::emit_tech(out, p, id, be, base, l(c), pt, &around, far)
            }
            Kind::Sign => {
                let Some(s) = &be.sign else { continue };
                let n = reg().block(id).name;
                let lit = l(c);
                let yaw = sign_yaw(id);
                let canvas = n.contains("canvas");
                for side in 0..2 {
                    let back = if side == 1 { turn(180.0) } else { Mat4::IDENTITY };
                    if n.contains("hanging") {
                        let k = if canvas { 0.0125 } else { 0.0140625 };
                        let m = base * shift(0.5, 0.9375, 0.5) * turn(-yaw) * shift(0.0, -0.3125, 0.0) * back * shift(0.0, -0.32, 0.073) * Mat4::from_scale(Vec3::new(k, -k, k));
                        text(out, gui, s, side, m, 9.0, lit, far < 256.0, canvas, 0.0);
                    } else {
                        let k = 0.010416667;
                        let wall = if n.contains("wall") { shift(0.0, -0.3125, -0.4375) } else { Mat4::IDENTITY };
                        let m = base * shift(0.5, 0.5, 0.5) * turn(-yaw) * wall * back * shift(0.0, 0.33333334, 0.046666667) * Mat4::from_scale(Vec3::new(k, -k, k));
                        text(out, gui, s, side, m, 10.0, lit, far < 256.0, canvas, if canvas { 1.0 } else { 0.0 });
                    }
                }
            }
            // 放在地上的精妙背包：按物品的颜色、储罐画（BackpackBlock 的模型 + 方块颜色）
            Kind::Backpack => {
                let Some(look) = be.items[0].and_then(|s| blockitem::paint(s.id, s.tag, false)) else { continue };
                let k = match reg().get(id, "facing") {
                    Some("east") => 1.0,
                    Some("south") => 2.0,
                    Some("west") => 3.0,
                    _ => 0.0,
                };
                let m = base * shift(0.5, 0.0, 0.5) * turn(-90.0 * k) * shift(-0.5, 0.0, -0.5);
                blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, l(c), false);
            }
            Kind::Campfire => {
                let lit = l(c);
                let q = (sign_yaw(id) / 90.0) as usize;
                for (i, s) in be.items.iter().enumerate() {
                    let Some(look) = s.and_then(|s| visuals().item(s.id)) else { continue };
                    let yaw = ((i + q) % 4) as f32 * 90.0;
                    let m = base * shift(0.5, 0.449_218_75, 0.5) * turn(-yaw) * Mat4::from_rotation_x(90f32.to_radians()) * shift(-0.3125, -0.3125, 0.0)
                        * Mat4::from_scale(Vec3::splat(0.375))
                        * shift(-0.5, -0.5, -0.5);
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            Kind::Shelf => {
                let lit = l(c);
                let low = reg().is(id, "align_items_to_bottom", "true");
                for (i, s) in be.items.iter().enumerate() {
                    let Some(look) = s.and_then(|s| visuals().item(s.id)) else { continue };
                    let item = shift(-0.5, -0.5, -0.5);
                    let (lo, hi) = blockitem::bounds(look, &item);
                    let y = -lo.y - if low { 0.0 } else { (hi.y - lo.y) / 2.0 };
                    let m = base * shift(0.5, 0.5, 0.5) * turn(-sign_yaw(id)) * shift((i as f32 - 1.0) * 0.3125, if low { -0.25 } else { 0.0 }, -0.25)
                        * Mat4::from_scale(Vec3::splat(0.25))
                        * shift(0.0, y, 0.0)
                        * item;
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // 农夫乐事炉灶（DefaultStoveRenderer）：六格平放在灶面上，0.375 倍，光取上面一格
            Kind::FdStove => {
                let lit = l(c + DVec3::Y);
                let yaw = sign_yaw(id) + 180.0;
                const AT: [(f32, f32); 6] = [(0.3, 0.2), (0.0, 0.2), (-0.3, 0.2), (0.3, -0.2), (0.0, -0.2), (-0.3, -0.2)];
                for (i, s) in be.items.iter().enumerate().take(6) {
                    let Some(look) = s.and_then(|s| visuals().item(s.id)) else { continue };
                    let m = base * shift(0.5, 1.02, 0.5) * turn(-yaw) * Mat4::from_rotation_x(90f32.to_radians()) * shift(AT[i].0, AT[i].1, 0.0)
                        * Mat4::from_scale(Vec3::splat(0.375))
                        * blockitem::display(&look.fixed, false);
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // 煎锅（SkilletRenderer）、砧板（CuttingBoardRenderer）：一摞按数量叠几层，随机小偏移
            Kind::FdSkillet | Kind::FdBoard => {
                let Some(s) = be.items[0] else { continue };
                let Some(look) = visuals().item(s.id) else { continue };
                let lit = l(c);
                let skillet = kind(id) == Kind::FdSkillet;
                let yaw = sign_yaw(id) + if skillet { 0.0 } else { 180.0 };
                let max = sim::item::max_stack(s.id).max(1) as f32;
                let n = if s.count > 1 { 1 + (s.count as f32 / max * 4.0).ceil() as usize } else { 1 };
                let mut rng = s.id as u64 * 0x9E37_79B9_7F4A_7C15 + 187;
                let mut next = || {
                    rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    ((rng >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
                };
                let name = s.name();
                let carved = !skillet && be.home.as_ref().is_some_and(|h| h.carved);
                let block = look.side_light && !sim::food::itag(s.id, "farmersdelight:flat_on_cutting_board");
                let fixed = blockitem::display(&look.fixed, false);
                for i in 0..if carved { 1 } else { n } {
                    let (dx, dz) = if n == 1 && !skillet { (0.0, 0.0) } else { (next() * 0.075, next() * 0.075) };
                    let h = 0.03 * (i + 1) as f32;
                    let m = if skillet {
                        shift(0.5 + dx, 0.1 + h, 0.5 + dz) * turn(-yaw) * Mat4::from_rotation_x(90f32.to_radians()) * Mat4::from_scale(Vec3::splat(0.5))
                    } else if carved {
                        let pose = if name.ends_with("pickaxe") || name.ends_with("hoe") { 225f32 } else if name == "trident" { 135.0 } else { 180.0 };
                        shift(0.5, 0.23, 0.5) * turn(-yaw + 180.0) * Mat4::from_rotation_z(pose.to_radians()) * Mat4::from_scale(Vec3::splat(0.6))
                    } else if block {
                        shift(0.5 + dx, 0.27 + h, 0.5 + dz) * turn(-yaw) * Mat4::from_scale(Vec3::splat(0.8))
                    } else {
                        shift(0.5 + dx, 0.08 + h, 0.5 + dz) * turn(-yaw) * Mat4::from_rotation_x(90f32.to_radians()) * Mat4::from_scale(Vec3::splat(0.6))
                    };
                    blockitem::emit(out, look, &(base * m * fixed), &Mat4::IDENTITY, lit, false);
                }
            }
            // 森罗炒锅（PotBlockEntityRender）：料平摊在锅里，每样按随机角度转开；盛起来不用碗的菜只画成品
            Kind::KcPot => {
                let lit = l(c);
                let carrier = be.home.as_ref().is_some_and(|h| !h.vessel.is_empty());
                let done = matches!(be.data[0], 2 | 3);
                let list: Vec<_> = if done && !carrier { be.items.get(9).copied().flatten().into_iter().collect() } else { be.items.iter().take(9).flatten().copied().collect() };
                let mut seed = (p.x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (p.z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ p.y as u64;
                let mut m = base * shift(0.5, 0.1, 0.5) * turn(-sign_yaw(id)) * Mat4::from_rotation_x(-90f32.to_radians()) * Mat4::from_scale(Vec3::splat(0.5));
                for (i, s) in list.iter().enumerate() {
                    let Some(look) = kc_look(s.id, false) else { continue };
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let spin = (90 + (seed >> 33) % 90) as f32 * i as f32;
                    let at = m * Mat4::from_rotation_z(-spin.to_radians()) * blockitem::display(&look.fixed, false);
                    blockitem::emit(out, look, &at, &Mat4::IDENTITY, lit, false);
                    m *= shift(0.0, 0.0, 0.025);
                }
            }
            // StockpotBlockEntityRender：没盖盖子才看得见里面；汤面 + 漂着的料
            Kind::KcStockpot if !reg().is(id, "has_lid", "true") => {
                let lit = l(c);
                let [status, _, left, base_i] = be.data;
                let recipe = be.home.as_ref().and_then(|h| sim::food::kc::stock_recipe_of(h.recipe));
                let tex = |k: &str, or: &str| recipe.and_then(|r| r.raw[k].as_str()).map_or(or.to_string(), |t| t.rsplit('/').next().unwrap_or(or).to_string());
                let (model, tint, y) = match status {
                    1 => match base_i {
                        1 => ("stockpot_lava".to_string(), 0xFF_FFFF, 0.38),
                        2 => ("stockpot_water".to_string(), 0xFF_F2D6, 0.38),
                        _ => ("stockpot_water".to_string(), 0x3F_76E4, 0.38),
                    },
                    2 => (format!("stockpot_{}", tex("cooking_texture", "default_cooking")), 0xFF_FFFF, 0.38),
                    3 => {
                        let max = be.items.get(9).copied().flatten().map_or(1, |s| s.count.clamp(1, 9)) as f32;
                        (format!("stockpot_{}", tex("finished_texture", "default_finished")), 0xFF_FFFF, 0.065 + 0.315 / max * left as f32)
                    }
                    _ => continue,
                };
                if let Some(look) = world::food::model_alt(&model).and_then(|a| visuals().alts.get(a)) {
                    blockitem::emit_tinted(out, look, &(base * shift(0.0, y, 0.0)), lit, tint);
                }
                if status == 1 || status == 2 {
                    let ms = (lv.time as f64 + pt as f64) * 50.0;
                    for (i, s) in be.items.iter().take(9).enumerate() {
                        let Some(s) = s else { continue };
                        let Some(look) = kc_look(s.id, false) else { continue };
                        let r = ((p.x * 31 + p.z * 17 + p.y) as i64 * 7919 + i as i64 * 104_729 + s.id as i64).rem_euclid(1 << 20) as f32;
                        let (ox, oz, oy) = (r % 100.0 * 0.002, ((r as f64 + ms) * 5.0e-4).sin() as f32 * 0.2, r % 50.0 * 0.004);
                        let yrot = if r as i64 % 2 == 0 { -20.0 } else { 20.0 } + r % 10.0;
                        let at = base
                            * Mat4::from_rotation_x((85.0 + r % 10.0).to_radians())
                            * Mat4::from_scale(Vec3::splat(0.5))
                            * shift(0.9 + ox, 0.9 + oy, -0.5 + oz)
                            * Mat4::from_rotation_y(yrot.to_radians())
                            * Mat4::from_rotation_z((r % 360.0).to_radians())
                            * blockitem::display(&look.fixed, false);
                        blockitem::emit(out, look, &at, &Mat4::IDENTITY, lit, false);
                    }
                }
            }
            // MillstoneBlockEntityRender：石磨本体（盒子模型），有牲口拉着时磨盘跟着转、碾子滚
            // 屠宰工艺 MeatHookRenderer / ButcherBlockRenderer：这一步的模型（挂着的肉、手里的工具），工具晃着；拿纸点过就只画肉
            Kind::BcHook | Kind::BcBlock => {
                let hook = kind(id) == Kind::BcHook;
                let Some(s) = be.items[0] else { continue };
                let Some(r) = sim::food::bc::butcher_recipe(hook, s.id) else { continue };
                let step = &r.steps[(be.data[0] as usize).min(r.steps.len() - 1)];
                let tools = be.data[2] == 0;
                let lit = l(c + if hook { -DVec3::Y } else { DVec3::Y });
                let time = (lv.time as f32 + pt) * 3.0;
                let at = base * shift(0.5, if hook { -1.0 } else { 1.0 }, 0.5) * dir_rot(id) * Mat4::from_quat(bc_quat(-90.0, 0.0, 0.0)) * shift(-0.5, 0.0, -0.5);
                for m in step.shown.iter().filter(|m| tools || m.block) {
                    let [loc, rot, scale] = m.anim.map(|a| a.map(|f| f.at(time)));
                    let off = |k: usize| m.anim[k].map(|f| f.offset);
                    if m.block {
                        let Some(look) = world::food::model_alt(&m.model).and_then(|a| visuals().alts.get(a)) else { continue };
                        let t = at * Mat4::from_translation(Vec3::from(loc) / 16.0) * Mat4::from_quat(bc_quat(rot[0], rot[1], rot[2])) * Mat4::from_scale(Vec3::from(scale) + 1.0);
                        blockitem::emit(out, look, &t, &Mat4::IDENTITY, lit, false);
                    } else {
                        let Some(look) = m.item.and_then(|i| visuals().item(i)) else { continue };
                        let (lo, ro) = (off(0), off(1));
                        let t = at
                            * Mat4::from_translation(Vec3::from(lo) + Vec3::from(loc) / 16.0)
                            * Mat4::from_quat(bc_quat(ro[0] + rot[0], ro[1] + rot[1], ro[2] + rot[2]))
                            * Mat4::from_scale(Vec3::from(scale))
                            * shift(-0.5, -0.5, -0.5);
                        blockitem::emit(out, look, &t, &Mat4::IDENTITY, lit, false);
                    }
                }
            }
            // GrinderRenderer：摇把跟着摇了几下转，料、刀头、肠衣按 GROUND 摆
            Kind::BcGrinder => {
                let lit = l(c);
                let (g, mg) = (be.data[0] as f32, be.data[1] as f32);
                let r = if mg == 0.0 { 1.0 } else { 360.0 / (mg + 1.0) };
                if let Some(look) = world::food::model_alt("butcher/meathook/grinder_handle").and_then(|a| visuals().alts.get(a)) {
                    let t = base * shift(0.5, 0.23, 0.5) * dir_rot(id) * Mat4::from_quat(bc_quat(0.0, 0.0, 180.0)) * shift(0.0, 0.34, 0.0) * Mat4::from_quat(bc_quat(0.0, g * r, 0.0)) * shift(-0.5, 0.0, -0.05);
                    blockitem::emit(out, look, &t, &Mat4::IDENTITY, lit, false);
                }
                let t = if mg == 0.0 { 1.0 } else { -0.3 / mg };
                let at = base * shift(0.5, -1.0, 0.5) * dir_rot(id) * Mat4::from_quat(bc_quat(-90.0, 0.0, 0.0)) * shift(-0.5, 0.0, -0.5);
                let put = [(0, [0.5, 1.5 + g * t, 0.175], [0.0, 90.0, 0.0], [1.0, 1.0, 1.0]), (1, [0.5, 1.22, 0.925], [90.0, 0.0, 0.0], [1.0; 3]), (2, [0.5, 1.11, 0.9 - g * t], [0.0, 90.0, 0.0], [1.0, 1.0, 2.1])];
                for (k, pos, rot, sc) in put {
                    let Some(look) = be.items.get(k).copied().flatten().and_then(|s| visuals().item(s.id)) else { continue };
                    let m = at * Mat4::from_translation(Vec3::from(pos)) * Mat4::from_quat(bc_quat(rot[0], rot[1], rot[2])) * Mat4::from_scale(Vec3::from(sc)) * blockitem::display(&look.ground, false);
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // SkullBlockRenderer：屠宰工艺的动物头（SkullModel，head 转 yRot）
            Kind::BcHead | Kind::BcWallHead => {
                let n = reg().block(id).name;
                let ty = n.trim_end_matches("_wall").trim_end_matches("_head");
                let model = match ty {
                    "rabbit_skull" => "RabbitSkullHeadModel".to_string(),
                    t if t.starts_with("rabbit_") => "RabbitHeadModel".to_string(),
                    t => {
                        let (animal, skull) = t.strip_suffix("_skull").map_or((t, false), |a| (a, true));
                        let mut c = animal.chars();
                        let cap = c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default();
                        format!("{cap}{}HeadModel", if skull { "Skull" } else { "" })
                    }
                };
                let (Some(m), Some(tex)) = (crate::boxes::model(&model), crate::boxes::texture(&format!("bc_head_{ty}"))) else { continue };
                let (at, deg) = if kind(id) == Kind::BcWallHead {
                    let (dx, dz) = match reg().get(id, "facing") {
                        Some("north") => (0.0, -1.0),
                        Some("east") => (1.0, 0.0),
                        Some("west") => (-1.0, 0.0),
                        _ => (0.0, 1.0),
                    };
                    // convertToSegment(facing.getOpposite())
                    (shift(0.5 - dx * 0.25, 0.25, 0.5 - dz * 0.25), facing_deg(id) + 180.0)
                } else {
                    (shift(0.5, 0.0, 0.5), reg().get(id, "rotation").and_then(|r| r.parse::<f32>().ok()).unwrap_or(0.0) * 22.5)
                };
                let t = base * at * Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0));
                let yaw = deg.rem_euclid(360.0).to_radians();
                m.emit(&mut out.solid, t, tex, l(c), &|p| (p == "head").then_some(Vec3::new(0.0, yaw, 0.0)), &|_| false);
            }
            Kind::KcMill if reg().is(id, "part", "center") => {
                let lit = l(c);
                let deg = facing_deg(id);
                let bound = be.data[3] != 0;
                let rot = deg + f32::from_bits(be.home.as_ref().map_or(0, |h| h.energy)) + if bound { 360.0 / be.home.as_ref().map_or(500, |h| h.timer.max(1)) as f32 * pt } else { 0.0 };
                if let (Some(m), Some(t)) = (crate::boxes::model("MillstoneModel"), crate::boxes::texture("millstone")) {
                    let at = base * shift(0.5, 1.5, 0.5) * Mat4::from_rotation_z(-180f32.to_radians()) * Mat4::from_rotation_y(-(180.0 - deg).to_radians());
                    let pose = |n: &str| match n {
                        "wheel" => Some(Vec3::new(0.0, -rot.to_radians(), 0.0)),
                        "roll" if bound => Some(Vec3::new(0.0, 0.0, rot.to_radians())),
                        _ => None,
                    };
                    m.emit(&mut out.solid, at, t, lit, &pose, &|_| false);
                }
                // 磨盘上的东西：一圈摆开最多 8 个
                if let Some(s) = be.items.get(1).copied().flatten().or(be.items.first().copied().flatten())
                    && let Some(look) = kc_look(s.id, true)
                {
                    let mut seed = (p.x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (p.z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
                    let mut rnd = |n: u64| {
                        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        ((seed >> 33) % n) as f32
                    };
                    for i in 0..s.count.min(8) {
                        let a = i as f32 * 45.0 + rnd(15);
                        let at = base
                            * shift(0.0, 0.875, 0.0)
                            * shift(0.5, 0.0, 0.5)
                            * Mat4::from_rotation_y(a.to_radians())
                            * shift(-0.5, 0.0, -0.5)
                            * Mat4::from_rotation_y(rnd(20).to_radians())
                            * Mat4::from_rotation_x(-(80.0 + rnd(20)).to_radians())
                            * Mat4::from_scale(Vec3::splat(0.65))
                            * blockitem::display(&look.fixed, false);
                        blockitem::emit(out, look, &at, &Mat4::IDENTITY, lit, false);
                    }
                }
            }
            // FoodBiteThreeByThreeBlockEntityRender：冷切火腿，按吃了几口藏掉几片
            Kind::KcBite9 if reg().is(id, "part", "center") => {
                if let (Some(m), Some(t)) = (crate::boxes::model("ColdCutHamSlicesModel"), crate::boxes::texture("cold_cut_ham_slices")) {
                    let deg = facing_deg(id);
                    let bites = reg().get(id, "bites").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
                    let at = base * shift(0.5, 1.5, 0.5) * Mat4::from_rotation_z(-180f32.to_radians()) * Mat4::from_rotation_y(-(180.0 - deg).to_radians());
                    m.emit(&mut out.solid, at, t, l(c), &|_| None, &|n| ham_hidden(n, bites));
                }
            }
            // ChairBlockEntityRender / TableBlockEntityRender：铺的地毯（颜色是存着的那块地毯）、桌上摆的
            Kind::KcChair | Kind::KcTable => {
                let lit = l(c);
                let table = kind(id) == Kind::KcTable;
                let x = reg().is(id, "axis", "x");
                let carpet = be.items.get(if table { 4 } else { 0 }).copied().flatten().filter(|_| reg().is(id, "has_carpet", "true"));
                if let Some(color) = carpet.and_then(|s| s.name().strip_suffix("_carpet")) {
                    let (name, rot) = if table {
                        let pos = ["single", "left", "middle", "right"][reg().get(id, "position").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(3)];
                        (format!("/table/{color}_{pos}"), if x { 180.0 } else { 270.0 })
                    } else {
                        (format!("/chair/{color}"), facing_deg(id) + 180.0)
                    };
                    if let Some(look) = world::food::model_alt(&name).and_then(|a| visuals().alts.get(a)) {
                        let m = base * shift(0.5, 0.0, 0.5) * turn(-rot) * shift(-0.5, 0.0, -0.5);
                        blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                    }
                }
                if !table {
                    continue;
                }
                let shown: Vec<_> = be.items.iter().take(4).flatten().copied().collect();
                const AT: [&[(f32, f32, f32)]; 4] = [
                    &[(0.0, 0.0, 0.0)],
                    &[(-0.25, 0.0, 0.1), (0.25, 0.01, -0.1)],
                    &[(0.25, 0.0, -0.2), (-0.25, 0.01, 0.0), (0.24, 0.02, 0.2)],
                    &[(0.25, 0.0, -0.3), (-0.24, 0.01, -0.1), (0.24, 0.02, 0.1), (-0.25, 0.03, 0.3)],
                ];
                let Some(layout) = shown.len().checked_sub(1).map(|n| AT[n.min(3)]) else { continue };
                for (s, o) in shown.iter().zip(layout) {
                    let Some(look) = visuals().item(s.id) else { continue };
                    let block = reg().as_block(s.id).is_some();
                    let m = base
                        * shift(0.5, 1.3125, 0.5)
                        * Mat4::from_scale(Vec3::splat(0.65))
                        * turn(if x { 180.0 } else { 90.0 })
                        * shift(o.0, o.1 - if block { 0.25 } else { 0.0 }, o.2)
                        * blockitem::display(&look.fixed, false);
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // ChoppingBoardBlockEntityRender：切到第几刀换哪个模型
            Kind::KcBoard => {
                let Some(r) = be.home.as_ref().and_then(|h| sim::food::kc::board_recipe_of(h.recipe)) else { continue };
                let Some(path) = r.raw["model_id"].as_str().and_then(|m| m.split(':').nth(1)) else { continue };
                let i = be.data[0].min(r.int("cut_count", 4) as u16);
                if let Some(look) = world::food::model_alt(&format!("chopping_board/{path}/{i}")).and_then(|a| visuals().alts.get(a)) {
                    let m = base * shift(0.5, 0.0, 0.5) * turn(facing_deg(id)) * shift(-0.5, 0.125, -0.5);
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, l(c), false);
                }
            }
            // BambooTrayBlockEntityRender：四格平铺，一组越多叠越多份（最多 5）
            Kind::KcTray => {
                let lit = l(c);
                const AT: [(f32, f32); 4] = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)];
                for (slot, s) in be.items.iter().enumerate().take(4) {
                    let Some(s) = s else { continue };
                    let Some(look) = visuals().item(s.id) else { continue };
                    let copies = if s.count == 1 { 1 } else { (5).min((s.count as usize - 1) / 16 + 2) };
                    let mut seed = (p.x as i64 * 3_129_871 ^ p.z as i64 * 116_129_781 ^ p.y as i64) as u64 + slot as u64 * 31;
                    let mut rnd = || {
                        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        (seed >> 40) as f32 / (1u64 << 24) as f32
                    };
                    for k in 0..copies {
                        let (dx, dz) = ((rnd() - 0.5) * 0.1, (rnd() - 0.5) * 0.1);
                        let m = base
                            * shift(AT[slot].0 + dx, 0.14 + k as f32 * 0.01 + slot as f32 * 0.005, AT[slot].1 + dz)
                            * Mat4::from_rotation_x(90f32.to_radians())
                            * Mat4::from_rotation_z((rnd() * 360.0).to_radians())
                            * Mat4::from_scale(Vec3::splat(0.5))
                            * blockitem::display(&look.fixed, false);
                        blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                    }
                }
            }
            // FruitBasketBlockEntityRender：两排各四个，斜靠着
            Kind::KcFruit => {
                let lit = l(c);
                let mut row = base * shift(0.5, 0.0, 0.5) * turn(-facing_deg(id)) * shift(-0.5, 0.0, -0.5) * shift(0.1, 0.3, 0.35);
                for i in 0..2 {
                    let mut at = row;
                    for j in 0..4 {
                        let index = i * 4 + j;
                        let Some(s) = be.items.get(index).copied().flatten() else { continue };
                        let Some(look) = visuals().item(s.id) else { continue };
                        at *= shift(0.15, 0.0, 0.0);
                        let m = at
                            * shift(0.0, 0.0, if index % 2 == 0 { -0.01 } else { 0.01 })
                            * turn(-90.0)
                            * Mat4::from_rotation_x(30f32.to_radians())
                            * Mat4::from_scale(Vec3::splat(0.375))
                            * blockitem::display(&look.fixed, false);
                        blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                    }
                    row *= shift(0.0, 0.0, 0.32);
                }
            }
            // KitchenwareRacksBlockEntityRender：左右各挂一件，刃朝下斜着
            Kind::KcRacks => {
                let lit = l(c);
                let at = base * shift(0.5, 0.0, 0.5) * turn(-facing_deg(id));
                for (slot, x) in [(0, -0.2f32), (1, 0.2)] {
                    let Some(s) = be.items.get(slot).copied().flatten() else { continue };
                    let Some(look) = visuals().item(s.id) else { continue };
                    let m = at
                        * shift(x, 0.4375, -0.3)
                        * Mat4::from_scale(Vec3::splat(0.75))
                        * Mat4::from_rotation_x(-180f32.to_radians())
                        * turn(25.0)
                        * Mat4::from_rotation_z(-45f32.to_radians())
                        * blockitem::display(&look.fixed, false);
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // 森罗烧烤 GrillRenderer：三根串横在架上，翻面时抬起来转半圈
            Kind::KgGrill => {
                let lit = l(c);
                let (phase, flips) = (be.data[0] & 0xF, be.data[0] >> 8);
                let fr = match reg().get(id, "facing") {
                    Some("east") => 90.0,
                    Some("south") => 180.0,
                    Some("west") => 270.0,
                    _ => 0.0,
                };
                let at = base * shift(0.5, 0.0, 0.5) * turn(-fr) * shift(-0.5, 0.0, -0.5);
                for (i, s) in be.items.iter().enumerate().take(3) {
                    let Some(s) = s else { continue };
                    let Some(look) = crate::grilling::on_grill(s.id, phase, flips) else { continue };
                    let (lift, rot) = crate::grilling::flip_pose(p, flips, i);
                    let m = at
                        * shift((3.0 + i as f32 * 5.0) / 16.0, 0.3125 + lift, 0.390625)
                        * Mat4::from_rotation_z(rot.to_radians())
                        * shift(0.0, 0.4375, 0.109375)
                        * shift(-0.5, -0.5, -0.5);
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // SeasoningBottleRenderer：一到四瓶按位置摆开，每瓶照物品样子画（装的调料、剩几次都看得出）
            Kind::KgBottle => {
                const AT: [&[(f32, f32)]; 4] = [&[(0.0, 0.0)], &[(4.0, 3.0), (-3.0, -1.0)], &[(4.0, 4.0), (-3.0, 3.0), (3.0, -3.75)], &[(4.0, 5.0), (-3.0, 4.0), (3.5, -3.25), (-4.25, -3.25)]];
                let list: Vec<_> = be.items.iter().flatten().copied().collect();
                let Some(at) = list.len().checked_sub(1).and_then(|i| AT.get(i)) else { continue };
                let lit = l(c);
                let m0 = base * shift(0.5, 0.5, 0.5) * turn(180.0 - facing_deg(id));
                for (s, o) in list.iter().zip(at.iter()) {
                    let Some(look) = blockitem::paint(s.id, s.tag, false) else { continue };
                    let m = m0 * shift(o.0 / 16.0, 0.0, o.1 / 16.0) * shift(-0.5, -0.5, -0.5);
                    blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // BigVatRenderer：液面按装了几成分四档，颜色是液体的（极品辣油自己发光）
            Kind::KgVat => {
                let (amount, t) = (be.data[0] as u32, be.data[1] as usize);
                let lvl = ((amount * 4 + 8000 - 1) / 8000).clamp(1, 4);
                let y = (2.0 + lvl as f32 * 3.0) / 16.0 + 0.001;
                let lava = matches!(t, 4 | 5);
                let Some(look) = world::food::model_alt(if lava { "kc/extra/vat_lava" } else { "kc/extra/vat_water" }).and_then(|a| visuals().alts.get(a)) else { continue };
                let tint = match t {
                    1 => 0x3F76E4,
                    2 => (-4158940i32) as u32 & 0xFF_FFFF,
                    3 => (-2077910i32) as u32 & 0xFF_FFFF,
                    4 => (-6415594i32) as u32 & 0xFF_FFFF,
                    _ => 0xFF_FFFF,
                };
                let lit = if t == 4 { [1.0, 1.0] } else { l(c) };
                blockitem::emit_tinted(out, look, &(base * shift(0.0, y, 0.0)), lit, tint);
            }
            // 森罗酒馆 BarrelBlockEntityRender：本体（开盖 / 合盖），开着才看得见液面和漂着的料
            Kind::KtBarrel if reg().is(id, "layer", "floor") && reg().is(id, "index", "4") => {
                let lit = l(c);
                let v = sim::food::kt::barrel_of(be.data, be.total);
                let f2d = match reg().get(id, "facing") {
                    Some("west") => 1.0,
                    Some("north") => 2.0,
                    Some("east") => 3.0,
                    _ => 0.0,
                };
                if let (Some(m), Some(t)) = (crate::boxes::model("BarrelModel"), crate::boxes::texture("kt_barrel")) {
                    let at = base * shift(0.5, 1.5, 0.5) * Mat4::from_rotation_z(-180f32.to_radians()) * turn(-(180.0 - f2d * 90.0));
                    let hide = |n: &str| if v.open { n == "close" } else { n == "open" };
                    m.emit(&mut out.solid, at, t, lit, &|_| None, &hide);
                }
                if !v.open {
                    continue;
                }
                if v.fluid > 0
                    && let Some(look) = sim::food::kt::fluid_model(v.kind, 16).and_then(|n| world::food::model_alt(&n)).and_then(|a| visuals().alts.get(a))
                {
                    let y = 2.0 + v.fluid as f32 / 4000.0 * 0.65;
                    blockitem::emit_tinted(out, look, &(base * shift(0.0, y, 0.0)), lit, if v.kind == 1 { 0x3F76E4 } else { 0xFF_FFFF });
                }
                let time = lv.time as f32 + pt;
                let seed = block_long(p);
                let mut g = 0i32;
                for (index, s) in be.items.iter().take(4).enumerate() {
                    let Some(s) = s else { continue };
                    let Some(look) = blockitem::paint(s.id, s.tag, false) else { continue };
                    let index = index as i32;
                    for _ in 0..s.count / 2 + 1 {
                        let x = stable_random(seed, g, index + 1) * 0.4;
                        let z = stable_random(seed, g, index + 2) * 0.4;
                        let y = (g / 4) as f32 * 0.025 + stable_random(seed, g, index + 3) * 0.05 + (time / 10.0 + g as f32).sin() * 0.02;
                        let (yr, zr) = (stable_random(seed, g, index + 4) * 5.0, stable_random(seed, g, index + 5) * 360.0);
                        let m = base
                            * shift(0.5 + x, 2.7 + y, 0.5 + z)
                            * Mat4::from_scale(Vec3::splat(0.5))
                            * Mat4::from_rotation_x(-90f32.to_radians())
                            * turn(-yr)
                            * Mat4::from_rotation_z(-zr.to_radians())
                            * blockitem::display(&look.fixed, false);
                        blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, lit, false);
                        g += 1;
                    }
                }
            }
            // 森罗酒馆 BarStoolBlockEntityRender：凳面跟着坐在上面的人的身体转，没人就照朝向
            Kind::KtStool => {
                let color = reg().block(id).name.strip_suffix("_bar_stool").unwrap_or("white");
                let (Some(m), Some(t)) = (crate::boxes::model("BarStoolBodyModel"), crate::boxes::texture(&format!("kt_bar_stool_{color}"))) else { continue };
                let rot = match seat {
                    Some((q, yaw)) if q == p => yaw,
                    _ => facing_deg(id),
                };
                let at = base * shift(0.5, 1.5, 0.5) * Mat4::from_rotation_z(-180f32.to_radians()) * Mat4::from_rotation_y(-(180.0 - rot).to_radians());
                m.emit(&mut out.solid, at, t, l(c), &|_| None, &|_| false);
            }
            // 森罗酒馆 ChalkboardBlockEntityRender：小的 1×2 / 大的 3×2 盒子模型，字贴在板面上
            Kind::KtChalk => {
                let large = reg().is(id, "position", "middle");
                let (model, tex) = if large { ("LargeChalkboardModel", "kt_large_chalkboard") } else { ("SmallChalkboardModel", "kt_small_chalkboard") };
                let f2d = facing_deg(id) / 90.0;
                if let (Some(m), Some(t)) = (crate::boxes::model(model), crate::boxes::texture(tex)) {
                    let at = base * shift(0.5, 1.5, 0.5) * Mat4::from_rotation_z(-180f32.to_radians()) * Mat4::from_rotation_y(-(180.0 - f2d * 90.0).to_radians());
                    m.emit(&mut out.solid, at, t, l(c), &|_| None, &|_| false);
                }
                let Some(s) = &be.sign else { continue };
                if far > 48.0 * 48.0 {
                    continue;
                }
                let (x, z) = match reg().get(id, "facing") {
                    Some("east") => (0.08, 0.5),
                    Some("west") => (0.92, 0.5),
                    Some("south") => (0.5, 0.08),
                    _ => (0.5, 0.92),
                };
                let k = 0.012;
                let m = base * shift(x, 1.535, z) * Mat4::from_rotation_y(-(f2d * 90.0).to_radians()) * Mat4::from_scale(Vec3::new(k, -k, k));
                board_text(out, gui, s, m, if large { 232.0 } else { 63.0 }, 11, 12.0, false, l(c), far < 256.0);
            }
            // 森罗酒馆 SandwichBlockEntityRender：立牌本身是方块模型，这里只画字（粗体，顺着板面斜 22.5°）
            Kind::KtSandwich => {
                let Some(s) = &be.sign else { continue };
                if far > 48.0 * 48.0 {
                    continue;
                }
                let angle = reg().get(id, "rotation").and_then(|r| r.parse::<f32>().ok()).unwrap_or(0.0) * 22.5 + 180.0;
                let r = angle.to_radians();
                let (xo, zo) = (-r.sin() * 0.06, r.cos() * 0.06);
                let tilt = Mat4::from_axis_angle(Vec3::new(-r.cos(), 0.0, -r.sin()), 22.5f32.to_radians());
                let k = 0.01;
                let m = base * shift(0.5 + xo, 1.06, 0.5 + zo) * tilt * Mat4::from_rotation_y(-angle.to_radians()) * Mat4::from_scale(Vec3::new(k, -k, k));
                board_text(out, gui, s, m, 55.0, 8, 10.0, true, l(c), far < 256.0);
            }
            // 森罗酒馆 SignatureCocktailColor.Block：方块本身不画，这里按调出来的颜色画（照方块状态转朝向）
            Kind::KtSignature => {
                let Some(look) = world::food::model_alt("tavern/block/mixology/signature_cocktail").and_then(|a| visuals().alts.get(a)) else { continue };
                let packs = crate::gui::PACKS.read().unwrap();
                let col = if be.items.iter().any(|s| s.is_some()) { sim::food::kt::signature(&be.items).1 } else { sim::food::kt::signature_color(&packs, 0) };
                let y = match reg().get(id, "facing") {
                    Some("east") => 90.0,
                    Some("south") => 180.0,
                    Some("west") => 270.0,
                    _ => 0.0,
                };
                let m = base * shift(0.5, 0.0, 0.5) * turn(-y) * shift(-0.5, 0.0, -0.5);
                blockitem::emit_colored(out, look, &m, l(c), [col, col]);
            }
            // 森罗酒馆 ShakerBlockEntityRender：盒子模型，放料时晃一下（ShakerAnimation.PUT，开始的刻记在 data 0/1）
            Kind::KtShaker => {
                let (Some(m), Some(t)) = (crate::boxes::model("ShakerModel"), crate::boxes::texture("kt_shaker")) else { continue };
                let mut pose = crate::boxes::Pose::default();
                if be.data[1] & 0x8000 != 0 {
                    let start = be.data[0] as u64 | ((be.data[1] & 0x7FFF) as u64) << 16;
                    let secs = (lv.time.saturating_sub(start) as f32 + pt) / 20.0;
                    if let Some(a) = crate::boxes::anim("ShakerAnimation.PUT") {
                        a.apply(secs, &mut pose);
                    }
                }
                let at = base * shift(0.5, 1.5, 0.5) * Mat4::from_rotation_z(-180f32.to_radians()) * turn(-180.0);
                m.emit_moved(&mut out.solid, at, t, l(c), &|_| None, &pose, &|_| false);
            }
            // 森罗酒馆 PressingTubBlockEntityRender：四个角摆开、多的往上叠；歪着的桶里东西也跟着歪；液面按装了几成
            // 森罗酒馆 StorageBlockEntityRender 一家：摆着的酒按方块默认样子画（renderSingleBlock）
            Kind::KtHolder | Kind::KtTilted | Kind::KtCircular | Kind::KtCellar | Kind::KtBarCab | Kind::KtGlassHolder => {
                let lit = l(c);
                let angle = 180.0 - facing_deg(id);
                let rot = base * shift(0.5, 0.0, 0.5) * turn(angle) * shift(-0.5, 0.0, -0.5);
                let stack = |x: f32, y: f32, z: f32, k: f32, yr: f32, xr: f32| rot * shift(x, y, z) * turn(yr) * Mat4::from_rotation_x(xr.to_radians()) * Mat4::from_scale(Vec3::splat(k)) * shift(-0.5, 0.0, -0.5);
                for (i, s) in be.items.iter().enumerate() {
                    let Some(s) = s else { continue };
                    if s.id >= world::blocks::ITEM_BASE {
                        continue;
                    }
                    let m = match kind(id) {
                        Kind::KtHolder => stack(0.5, 0.125, 0.75, 0.95, 0.0, -45.0),
                        Kind::KtTilted => rot * Mat4::from_scale(Vec3::splat(0.9)) * shift(0.425 - 0.375 * i as f32, 0.3125, 0.02 + (i as f32 - 1.0) * 0.005) * Mat4::from_rotation_x(22.5f32.to_radians()),
                        Kind::KtCircular => {
                            let (x, z, yr) = [(0.5, 0.125, 0.0), (0.875, 0.3125, 22.5), (0.875, 0.6875, -22.5), (0.5, 0.875, 180.0), (0.125, 0.6875, 157.5), (0.125, 0.3125, -157.5)][i.min(5)];
                            stack(x, 0.125, z, 0.82, yr, 0.0)
                        }
                        Kind::KtCellar => stack(0.825 - (i % 3) as f32 * 0.325, 0.78 - (i / 3) as f32 * 0.29, 0.875, 1.0, 0.0, -90.0),
                        // BarCabinetBlockEntityRender：异形瓶只画左边那瓶、居中
                        Kind::KtBarCab => {
                            let z_axis = matches!(reg().get(id, "facing"), Some("north" | "south"));
                            let x = if be.data[0] != 0 { 0.0 } else if (i == 0) == z_axis { 0.25 } else { -0.25 };
                            if be.data[0] != 0 && i != 0 {
                                continue;
                            }
                            base * shift(0.5, 0.0, 0.5) * turn(angle) * shift(x, 0.0625, 0.0) * Mat4::from_scale(Vec3::splat(0.9)) * shift(-0.5, 0.0, -0.5)
                        }
                        // GlasswareHolderBlockEntityRender：不随朝向转，倒挂
                        _ => base * shift(-0.25 + 0.5 * (i % 2) as f32, 0.76, 0.75 + 0.5 * (i / 2) as f32) * Mat4::from_rotation_x(-180f32.to_radians()),
                    };
                    block(out, s.id, p, m, lit, 0.0);
                }
            }
            Kind::KtTub => {
                let lit = l(c);
                if let Some(s) = be.items.first().copied().flatten()
                    && let Some(look) = blockitem::paint(s.id, s.tag, false)
                {
                    let seed = block_long(p);
                    let mut m0 = base;
                    if reg().is(id, "tilt", "true") {
                        let f2d = match reg().get(id, "facing") {
                            Some("west") => 1.0,
                            Some("north") => 2.0,
                            Some("east") => 3.0,
                            _ => 0.0,
                        };
                        m0 = m0 * shift(0.5, 0.0, 0.5) * turn(-(180.0 - f2d * 90.0)) * shift(-0.5, 0.0, -0.5);
                        m0 = if matches!(reg().get(id, "facing"), Some("east" | "west")) {
                            m0 * Mat4::from_rotation_x(45f32.to_radians()) * shift(0.0, 0.5, -0.5)
                        } else {
                            m0 * Mat4::from_rotation_x(-45f32.to_radians()) * shift(0.0, -0.25, 0.25)
                        };
                    }
                    let n = s.count as i32;
                    for i in 0..n {
                        let x = if (i % 4) % 2 == 0 { -0.15 } else { 0.15 + stable_random(seed, i, 1) * 0.0625 };
                        let z = if (i % 4) / 2 == 0 { -0.15 } else { 0.15 + stable_random(seed, i, 2) * 0.0625 };
                        let y = (i / 4) as f32 * 0.03125 + stable_random(seed, i, 3) * 0.05;
                        let (yr, zr) = (stable_random(seed, i, 4) * n as f32 / 10.0, stable_random(seed, i, 5) * 360.0);
                        let m = m0
                            * shift(0.5 + x, 0.2 + y, 0.5 + z)
                            * Mat4::from_scale(Vec3::splat(0.5))
                            * Mat4::from_rotation_x(-90f32.to_radians())
                            * turn(-yr)
                            * Mat4::from_rotation_z(-zr.to_radians())
                            * blockitem::display(&look.fixed, false);
                        blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, lit, false);
                    }
                }
                let [amount, t, ..] = be.data;
                if amount > 0
                    && let Some(look) = sim::food::kt::fluid_model(t, 12).and_then(|n| world::food::model_alt(&n)).and_then(|a| visuals().alts.get(a))
                {
                    let y = 0.125 + amount as f32 / 1000.0 * 0.25;
                    blockitem::emit_tinted(out, look, &(base * shift(0.0, y, 0.0)), lit, if t == 1 { 0x3F76E4 } else { 0xFF_FFFF });
                }
            }
            // AdvancedRackRenderer：后 4 格的厨具挂在三个钩子上
            Kind::KgRack => {
                const HOOK_X: [f32; 3] = [-0.284, 0.0, 0.278];
                let lit = l(c);
                let k = match reg().get(id, "facing") {
                    Some("west") => 1.0,
                    Some("north") => 2.0,
                    Some("east") => 3.0,
                    _ => 0.0,
                };
                let at = base * shift(0.5, 0.0, 0.5) * turn(-k * 90.0);
                for (hook, s) in be.items.iter().skip(5).take(4).flatten().take(HOOK_X.len()).enumerate() {
                    let Some(look) = blockitem::paint(s.id, s.tag, false) else { continue };
                    let m = at
                        * shift(HOOK_X[hook], 0.0, -0.3)
                        * Mat4::from_scale(Vec3::splat(0.75))
                        * Mat4::from_rotation_x(-std::f32::consts::PI)
                        * turn(25.0)
                        * Mat4::from_rotation_z((-45f32).to_radians())
                        * blockitem::display(&look.fixed, false);
                    blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // SkewerPlateRenderer：盘里的串按个数摆
            Kind::KgPlate => {
                let list: Vec<_> = be.items.iter().flatten().copied().collect();
                let lit = l(c);
                let k = match reg().get(id, "facing") {
                    Some("west") => 1.0,
                    Some("north") => 2.0,
                    Some("east") => 3.0,
                    _ => 0.0,
                };
                let at = base * shift(0.5, 0.0, 0.5) * turn(-k * 90.0) * shift(-0.5, 0.0, -0.5);
                for (i, s) in list.iter().enumerate() {
                    let (Some(slot), Some(look)) = (crate::grilling::plate_slot(list.len(), i, true), blockitem::paint(s.id, s.tag, false)) else { continue };
                    let m = at * slot * blockitem::display(&look.fixed, false);
                    blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // SkewerRecipeBlockRenderer：挂墙串谱上画记的那串（原模组画它的界面图标，这里照没有图标时的办法画扁的模型）
            Kind::KgRecipe => {
                let Some(r) = be.items.first().copied().flatten().and_then(|b| sim::food::kg::book_record(b.tag)) else { continue };
                let Some(look) = blockitem::paint(r.id, r.tag, false) else { continue };
                let k = match reg().get(id, "facing") {
                    Some("west") => 1.0,
                    Some("north") => 2.0,
                    Some("east") => 3.0,
                    _ => 0.0,
                };
                let m = base * shift(0.5, 0.5, 0.5) * turn(-k * 90.0) * shift(-0.5, -0.5, -0.5)
                    * Mat4::from_scale(Vec3::splat(0.5))
                    * shift(1.0, 1.25, 0.01875)
                    * Mat4::from_rotation_z((-55f32).to_radians())
                    * Mat4::from_scale(Vec3::new(1.0, 1.0, 0.036363635))
                    * blockitem::display(&look.fixed, false);
                blockitem::emit_paint(out, &look, &m, &Mat4::IDENTITY, l(c), false);
            }
            // ShawarmaSpitBlockEntityRender：一圈八个，通着电转
            Kind::KcSpit => {
                let Some(cooked) = be.items.get(1).copied().flatten() else { continue };
                let s = be.items.first().copied().flatten().unwrap_or(cooked);
                let Some(look) = visuals().item(s.id) else { continue };
                let lit = l(c);
                let mut at = base;
                if reg().is(id, "powered", "true") {
                    let ms = ((lv.time as f64 + pt as f64) * 50.0) % 3600.0;
                    at = at * shift(0.5, 0.0, 0.5) * turn(ms as f32 / 10.0) * shift(-0.5, 0.0, -0.5);
                }
                at *= if reg().is(id, "half", "upper") { shift(0.25, 0.5, 0.25) } else { shift(0.25, 0.875, 0.25) };
                for i in 0..s.count {
                    let m = at
                        * shift(0.25, 0.0, 0.25)
                        * turn(i as f32 * 45.0)
                        * shift(-0.25, 0.0, -0.25)
                        * Mat4::from_scale(Vec3::splat(0.65))
                        * blockitem::display(&look.fixed, false);
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, lit, false);
                }
            }
            // TeapotBlockEntityRender：盒子模型，带架子 / 吊链；煮好了还在火上就放 TeapotAnimation.BOILING（每 11 刻重新开始一次）
            Kind::KcTeapot => {
                let (Some(m), Some(t)) = (crate::boxes::model("TeapotModel"), crate::boxes::texture("teapot")) else { continue };
                let variant = reg().get(id, "variant").unwrap_or("0");
                let mut pose = crate::boxes::Pose::default();
                if be.data[0] == 2 && be.data[3] != 0 {
                    let ticks = (lv.time as i64 + java_hash(p) as i64).rem_euclid(11) as f32 + pt;
                    if let Some(a) = crate::boxes::anim("TeapotAnimation.BOILING") {
                        a.apply(ticks / 20.0, &mut pose);
                    }
                }
                let at = base * shift(0.5, 1.5, 0.5) * Mat4::from_rotation_z(-180f32.to_radians()) * Mat4::from_rotation_y(-(180.0 - facing_deg(id)).to_radians());
                m.emit_moved(&mut out.solid, at, t, l(c), &|_| None, &pose, &|n| match n {
                    "chain" => variant != "2",
                    "base" => variant != "1",
                    _ => false,
                });
            }
            // TrashCanBlockEntityRender：放进去、拿出来、摔进去的动画（开始的刻记在 data 0/1/2）；
            // 有人坐在里面时每 61 刻随机换 PLAYER1 / PLAYER2（TrashCanBlockEntity.clientTick）
            Kind::KcTrash => {
                let (Some(m), Some(t)) = (crate::boxes::model("TrashCanModel"), crate::boxes::texture("trash_can")) else { continue };
                let now = lv.time as u16;
                let mut pose = crate::boxes::Pose::default();
                for (k, name) in ["PUT", "WITHDRAW", "ENTER"].into_iter().enumerate() {
                    let start = be.data[k];
                    if start != 0 && let Some(a) = crate::boxes::anim(&format!("TrashCanAnimation.{name}")) {
                        a.apply((now.wrapping_sub(start) as f32 + pt) / 20.0, &mut pose);
                    }
                }
                if seat.map(|s| s.0) == Some(p) && be.data[2] != 0 {
                    let off = lv.time as i64 + java_hash(p) as i64;
                    let since = off.rem_euclid(61);
                    let sat = now.wrapping_sub(be.data[2]) as i64;
                    if since <= sat {
                        let turn = (off - since).wrapping_mul(0x9E37_79B9) >> 7 & 1;
                        if let Some(a) = crate::boxes::anim(if turn == 0 { "TrashCanAnimation.PLAYER1" } else { "TrashCanAnimation.PLAYER2" }) {
                            a.apply((since as f32 + pt) / 20.0, &mut pose);
                        }
                    }
                }
                let at = base * shift(0.5, 1.5, 0.5) * Mat4::from_rotation_z(-180f32.to_radians()) * Mat4::from_rotation_y(-(180.0 - facing_deg(id)).to_radians());
                m.emit_moved(&mut out.solid, at, t, l(c), &|_| None, &pose, &|_| false);
            }
            // TeaBannerBlockEntityRenderer：立着的 / 挂墙上的旗杆 + 底布，再画图案；布按位置错开慢慢飘
            Kind::KcBanner => {
                let wall = reg().is(id, "face", "wall");
                let (Some(m), Some(pm)) = (crate::boxes::model(if wall { "LeftBannerModel" } else { "NormalBannerModel" }), crate::boxes::model("PatternModel")) else { continue };
                let (Some(t), Some(pt_)) = (
                    crate::boxes::texture(&format!("banner_{}", sim::food::kc::banner_color(be.data[0]))),
                    crate::boxes::texture(&format!("pattern_{}", sim::food::kc::banner_pattern(be.data[1]))),
                ) else {
                    continue;
                };
                let phase = p.x as i64 * 7 + p.y as i64 * 9 + p.z as i64 * 13;
                let tt = (phase + lv.time as i64) as f32 + pt;
                let wave = (-0.0125 + 0.01 * (std::f32::consts::TAU * tt / 100.0).cos()) * std::f32::consts::FRAC_PI_2;
                let pose = |n: &str| matches!(n, "front" | "back").then_some(Vec3::new(0.0, 0.0, wave));
                let mut at = base * shift(0.5, 1.5, 0.5) * Mat4::from_rotation_z(-180f32.to_radians()) * Mat4::from_rotation_y(-(180.0 - facing_deg(id)).to_radians());
                if wall {
                    at *= Mat4::from_rotation_y(-90f32.to_radians());
                }
                m.emit(&mut out.solid, at, t, l(c), &pose, &|_| false);
                if wall {
                    at *= shift(-1.0, 3.0, 0.0);
                }
                pm.emit(&mut out.solid, at, pt_, l(c), &pose, &|_| false);
            }
            // RecipeBlockEntityRender：贴着的菜谱上记的那道菜，半大，贴在纸面上
            Kind::KcRecipe => {
                let Some(rec) = be.items.first().copied().flatten() else { continue };
                let Some((dish, _, _)) = sim::food::kc::recipe_record(&lv.packs, rec.tag) else { continue };
                let Some(look) = visuals().item(dish.id) else { continue };
                let face = reg().get(id, "face").unwrap_or("wall");
                let rx = match face {
                    "floor" => 0.0f32,
                    "wall" => 1.0,
                    _ => 2.0,
                };
                let ry = facing_deg(id) / 90.0 + if face == "ceiling" { 2.0 } else { 0.0 };
                let at = base
                    * shift(0.5, 0.5, 0.5)
                    * Mat4::from_rotation_y((-ry * 90.0).to_radians())
                    * Mat4::from_rotation_x((90.0 - rx * 90.0).to_radians())
                    * shift(-0.5, -0.5, -0.5)
                    * Mat4::from_scale(Vec3::splat(0.5))
                    * if face == "wall" { shift(1.0, 1.25, 0.0) } else { shift(1.0, 0.75, 2.0) }
                    * blockitem::display(&look.fixed, false);
                blockitem::emit(out, look, &at, &Mat4::IDENTITY, l(c), false);
            }
            // SteamerBlockEntityRender：没盖盖子时一格一个躺着的物品，2×2 一层
            Kind::KcSteamer if !reg().is(id, "has_lid", "true") => {
                let lit = l(c);
                for (i, s) in be.items.iter().enumerate().take(8) {
                    let Some(s) = s else { continue };
                    let Some(look) = visuals().item(s.id) else { continue };
                    let (x, y, z) = ((i % 2) as f32 * 0.3 + 0.35, (i / 4) as f32 * 0.5 + 0.25 + (i % 4) as f32 * 0.01, (i / 2 % 2) as f32 * 0.3 + 0.35);
                    let at = base * shift(x, y, z) * Mat4::from_rotation_x(-90f32.to_radians()) * Mat4::from_scale(Vec3::splat(0.5)) * blockitem::display(&look.fixed, false);
                    blockitem::emit(out, look, &at, &Mat4::IDENTITY, lit, false);
                }
            }
            _ if be.home.is_some() => crate::home::draw::emit(out, lv, home, p, id, be, base, l(c), pt),
            _ => {}
        }
    }
    crate::home::draw::flushed(out, home, cam, pt, l);
    for (&p, lid) in &lids.map {
        let id = get(p);
        block_with(out, id, p, place(p.as_dvec3()), l(p.as_dvec3() + 0.5), 0.0, lid.turn(id, pt));
    }
    for f in &lv.falling {
        let p = f.old.lerp(f.pos, pt as f64);
        block(out, f.id, p.floor().as_ivec3(), place(p - DVec3::new(0.5, 0.0, 0.5)), l(p + DVec3::Y * 0.5), 0.0);
    }
    if let Some(tnt) = (!lv.tnt.is_empty()).then(|| reg().default_of("tnt")).flatten() {
        // IEExplosiveRenderer：火药桶一样胀、一样闪，画的是桶
        let barrel = reg().default_of("gunpowder_barrel").unwrap_or(tnt);
        for t in &lv.tnt {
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

/// 森罗 ItemRenderReplacer（models/item_render_replacer.json）：锅里 / 石磨上有几样东西换个模型画。
fn kc_look(id: BlockId, mill: bool) -> Option<&'static world::visual::ItemLook> {
    let alt = |m: &str| world::food::model_alt(m).and_then(|a| visuals().alts.get(a));
    match sim::item::name(id) {
        "oil_pot" if mill => alt("oil_in_millstone"),
        _ if mill => visuals().item(id),
        "cookery_cooked_rice" => reg().item("cookery_rice").and_then(|r| visuals().item(r)),
        "honey_bottle" => alt("item/honey"),
        "egg" => alt("item/egg"),
        _ => visuals().item(id),
    }
}

/// BlockPos.hashCode（Vec3i：(y + z × 31) × 31 + x）。
fn java_hash(p: IVec3) -> i32 {
    p.y.wrapping_add(p.z.wrapping_mul(31)).wrapping_mul(31).wrapping_add(p.x)
}

/// Direction.get2DDataValue × 90（南 0、西 90、北 180、东 270）。
/// BlockPos.asLong。
fn block_long(p: IVec3) -> i64 {
    ((p.x as i64 & 0x3FF_FFFF) << 38) | ((p.z as i64 & 0x3FF_FFFF) << 12) | (p.y as i64 & 0xFFF)
}

/// 森罗酒馆 RenderUtils.stableRandom：坐标 + 序号 + 通道 → [-1, 1]（Splitmix64）。
fn stable_random(seed: i64, index: i32, channel: i32) -> f32 {
    let mut h = seed as u64 ^ (index as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (channel as i64 as u64).wrapping_mul(0x6c62_272e_07bb_0142);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    h as i32 as f32 / i32::MAX as f32
}

/// Direction.getRotation()（朝上的东西转到朝这个方向）：rotationXYZ(π/2, 0, z)，南 0、北 π、西 π/2、东 −π/2。
fn dir_rot(id: BlockId) -> Mat4 {
    let z = match reg().get(id, "facing") {
        Some("north") => 180f32,
        Some("west") => 90.0,
        Some("east") => -90.0,
        _ => 0.0,
    };
    Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * Mat4::from_rotation_z(z.to_radians())
}

/// 屠宰工艺 RenderUtil.createQuaternion（角度）。
fn bc_quat(x: f32, y: f32, z: f32) -> glam::Quat {
    let (x, y, z) = (x.to_radians() * 0.5, y.to_radians() * 0.5, z.to_radians() * 0.5);
    let (f, g, h, i, j, k) = (x.sin(), x.cos(), y.sin(), y.cos(), z.sin(), z.cos());
    glam::Quat::from_xyzw(f * i * k + g * h * j, g * h * k - f * i * j, f * h * k + g * i * j, g * i * k - f * h * j)
}

fn facing_deg(id: BlockId) -> f32 {
    match reg().get(id, "facing") {
        Some("west") => 90.0,
        Some("north") => 180.0,
        Some("east") => 270.0,
        _ => 0.0,
    }
}

/// ColdCutHamSlicesModel.updateBites：bite1 在 bites<8 时可见 … bite8 在 bites<1 时可见。
fn ham_hidden(name: &str, bites: usize) -> bool {
    name.strip_prefix("bite").and_then(|n| n.parse::<usize>().ok()).is_some_and(|i| (1..=8).contains(&i) && bites >= 9 - i)
}
