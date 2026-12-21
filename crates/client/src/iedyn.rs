//! 沉浸工程按方块实体画的部分（原版 OBJ 回调、BlockEntityRenderer）：货架上的箱子……
//! 模型由导出脚本单独写出来（world/data/tech_models.txt），坐标以主方块那格为原点，朝向照方块状态的 y 转。

use glam::{IVec3, Mat4, Vec3};
use sim::level::BlockEntity;
use sim::tech::machine::{Mb, mb_of};
use world::BlockId;
use world::blocks::reg;
use world::visual::visuals;

use crate::blockitem::{self, Verts};
use crate::gui::Gui;
use sim::item::Stack;

/// 方块状态的 facing → 绕方块中心转的矩阵（variant 的 y：东 90、南 180、西 270）。
fn facing(id: BlockId) -> Mat4 {
    let k = match reg().get(id, "facing") {
        Some("east") => 1.0,
        Some("south") => 2.0,
        Some("west") => 3.0,
        _ => 0.0,
    };
    Mat4::from_translation(Vec3::new(0.5, 0.0, 0.5)) * Mat4::from_rotation_y((-90.0f32 * k).to_radians()) * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5))
}

/// 单方块的科技设备（IEBlockEntityRenderer）。
pub fn emit_tech(out: &mut Verts, p: IVec3, id: BlockId, be: &BlockEntity, base: Mat4, light: [f32; 2], pt: f32, around: &crate::conveyor::Around, far: f64) {
    match sim::tech::tk(id) {
        // ModelConveyor：按方块实体拼好的四边形
        sim::tech::Tk::Conveyor(_) => {
            if let Some(q) = crate::conveyor::block_quads(p, id, be, around) {
                blockitem::emit_list(out, &q, &base, light);
            }
        }
        // PipeCallbacks：按连接拼好的管道
        sim::tech::Tk::Pipe => blockitem::emit_list(out, &crate::pipe::block_quads(id, be), &base, light),
        // FloodlightCallbacks：底座按贴的面摆，灯头按方块实体的 rotX / rotY 转；亮着用亮的贴图
        sim::tech::Tk::Floodlight => {
            let side = sim::place::facing_of(id);
            let v = be.tech.as_ref().map_or([0; 8], |t| t.v);
            let head = if v[1] == 0 { sim::place::N } else { (v[1] - 1).clamp(0, 5) as usize };
            let (rx, ry) = (v[2] as f32 * 11.25, v[3] as f32 * 11.25);
            let on = if reg().get(id, "active") == Some("true") { "on" } else { "off" };
            for g in ["base", "axis", "light", "off", "glass"] {
                let Some(look) = alt(&format!("ie/dyn/floodlight_{g}_{on}")) else { continue };
                let m = sim::tech::lights::floodlight_mat(side, head, rx, ry, g).as_mat4();
                blockitem::emit(out, look, &(base * m), &m, light, false);
            }
        }
        // SampleDrillRenderer：钻头在钻的时候边转边往下（钻到一半最深 2.8 格，再升回来）
        sim::tech::Tk::SampleDrill if reg().get(id, "part") == Some("0") => {
            let Some(look) = alt("ie/dyn/sample_drill") else { return };
            let max = sim::tech::excavator::DRILL_TIME as f32;
            let (process, running) = be.tech.as_ref().map_or((0, false), |t| (t.v[0], t.v[1] != 0));
            let mut m = base * Mat4::from_translation(Vec3::splat(0.5));
            if process > 0 && (process as f32) < max {
                let cur = process as f32 + if running { pt } else { 0.0 };
                let mut push = process as f32 / max;
                if process as f32 > max / 2.0 {
                    push = 1.0 - push;
                }
                m = m * Mat4::from_rotation_y((cur * 22.5 % 360.0).to_radians()) * Mat4::from_translation(Vec3::new(0.0, -2.8 * push, 0.0));
            }
            m = m * Mat4::from_translation(Vec3::splat(-0.5));
            blockitem::emit(out, look, &m, &Mat4::IDENTITY, light, false);
        }
        // CoresampleRenderer：样本斜 45° 插在架子上（renderStatic FIXED）
        sim::tech::Tk::Coresample => {
            let Some(s) = be.items.first().copied().flatten() else { return };
            let Some(p) = blockitem::paint(s.id, s.tag, false) else { return };
            let yaw = match reg().get(id, "facing") {
                Some("north") => std::f32::consts::PI,
                Some("west") => -std::f32::consts::FRAC_PI_2,
                Some("east") => std::f32::consts::FRAC_PI_2,
                _ => 0.0,
            };
            let m = base
                * Mat4::from_translation(Vec3::splat(0.5))
                * Mat4::from_rotation_y(yaw)
                * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_4)
                * Mat4::from_translation(Vec3::new(0.0, 0.04864, 0.02903))
                * blockitem::display(&p.look.fixed, false);
            blockitem::emit_paint(out, &p, &m, &Mat4::IDENTITY, light, false);
        }
        // WindmillRenderer：绕朝向的轴转 2π·(rotation + pt·getActualTurnSpeed)，再按朝向绕 y 转；base + 装了几片帆就画几片
        sim::tech::Tk::Windmill => {
            let Some(t) = be.tech.as_ref() else { return };
            let f = reg().get(id, "facing").unwrap_or("north");
            let dir = facing_rad(f);
            let along_x = matches!(f, "east" | "west");
            let axis = if along_x { Vec3::X } else { Vec3::Z };
            let rot = std::f32::consts::TAU * (f32::from_bits(t.v[2] as u32) + pt * f32::from_bits(t.v[3] as u32));
            let m = base
                * Mat4::from_translation(Vec3::splat(0.5))
                * Mat4::from_axis_angle(axis, rot)
                * Mat4::from_rotation_y(dir)
                * Mat4::from_translation(Vec3::splat(-0.5));
            if let Some(look) = alt("ie/dyn/windmill") {
                blockitem::emit(out, look, &m, &Mat4::IDENTITY, light, false);
            }
            for i in 1..=t.v[0].clamp(0, 8) {
                if let Some(look) = alt(&format!("ie/dyn/windmill_sail{i}")) {
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, light, false);
                }
            }
        }
        // WatermillRenderer：x 轴朝向先绕 y 转 90°，再绕 z 转 2π·(rotation + pt·speed)
        sim::tech::Tk::Watermill if !reg().is(id, "multiblockslave", "true") => {
            let (rot, speed) = be.tech.as_ref().map_or((0.0, 0.0), |t| (f32::from_bits(t.v[2] as u32), f32::from_bits(t.v[3] as u32)));
            let along_x = matches!(reg().get(id, "facing"), Some("east" | "west"));
            let mut m = base * Mat4::from_translation(Vec3::splat(0.5));
            if along_x {
                m = m * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2);
            }
            m = m * Mat4::from_rotation_z(std::f32::consts::TAU * (rot + pt * speed)) * Mat4::from_translation(Vec3::splat(-0.5));
            if let Some(look) = alt("ie/dyn/watermill") {
                blockitem::emit(out, look, &m, &Mat4::IDENTITY, light, false);
            }
        }
        // ChargingStationRenderer：放着的东西缩小立在台子上（renderStatic FIXED）
        sim::tech::Tk::Charger => {
            let Some(s) = be.items.first().copied().flatten() else { return };
            let Some(p) = blockitem::paint(s.id, s.tag, false) else { return };
            let f = reg().get(id, "facing").unwrap_or("south");
            let m = base
                * Mat4::from_translation(Vec3::new(0.5, 0.3125, 0.5))
                * Mat4::from_scale(Vec3::splat(0.75))
                * Mat4::from_rotation_y(facing_rad(f))
                * Mat4::from_scale(Vec3::new(0.625, 0.625, 1.0))
                * blockitem::display(&p.look.fixed, false);
            blockitem::emit_paint(out, &p, &m, &Mat4::IDENTITY, light, false);
        }
        // BalloonCallbacks.getRenderColor：style 0 按 balloon0_ / balloon1_ 分两块，style 1 按 _0 / _1；没染 = 白
        sim::tech::Tk::Balloon => {
            let v = be.tech.as_ref().map_or([0; 8], |t| t.v);
            for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let Some(look) = alt(&format!("ie/dyn/balloon{a}_{b}")) else { continue };
                let k = if v[0] == 0 { a } else { b };
                let c = v[1 + k];
                let rgb = if (1..=16).contains(&c) { crate::home::ie::DYE_RGB[c as usize - 1] } else { 0xFF_FFFF };
                let tint = (rgb & 255) << 16 | (rgb >> 8 & 255) << 8 | rgb >> 16;
                let list: Vec<world::visual::Quad> = blockitem::quads(look).map(|q| world::visual::Quad { tint, ..*q }).collect();
                blockitem::emit_list(out, &list, &base, light);
            }
        }
        // 条帘 getRenderColour：tintindex 1 的帘子按方块实体的颜色（方块状态的 y 转角：北 0 东 90 南 180 西 270）
        sim::tech::Tk::StripCurtain => {
            let ceil = reg().get(id, "ceiling_attached") == Some("true");
            let Some(look) = alt(if ceil { "ie/dyn/stripcurtain_middle_strips" } else { "ie/dyn/stripcurtain_strips" }) else { return };
            let y = match reg().get(id, "facing") {
                Some("east") => 90.0f32,
                Some("south") => 180.0,
                Some("west") => 270.0,
                _ => 0.0,
            };
            let rgb = sim::tech::curtain::colour(be.tech.as_deref());
            let tint = (rgb & 255) << 16 | (rgb >> 8 & 255) << 8 | rgb >> 16;
            let m = base * Mat4::from_translation(Vec3::new(0.5, 0.0, 0.5)) * Mat4::from_rotation_y(-y.to_radians()) * Mat4::from_translation(Vec3::new(-0.5, 0.0, -0.5));
            let list: Vec<world::visual::Quad> = blockitem::quads(look).map(|q| world::visual::Quad { tint, ..*q }).collect();
            blockitem::emit_list(out, &list, &m, light);
        }
        // BlastFurnacePreheaterRenderer：绕朝向转过的 z 轴转 angle（在转就加上这一刻走的 20°）
        sim::tech::Tk::Preheater if reg().get(id, "part") == Some("0") => {
            let on = be.tech.as_ref().is_some_and(|t| t.v[0] != 0);
            let a = crate::ieanim::get(p).angle + if on { 20f32.to_radians() * pt } else { 0.0 };
            let f = reg().get(id, "facing").unwrap_or("north");
            let m = base * Mat4::from_translation(Vec3::splat(0.5)) * Mat4::from_rotation_y(rff(f)) * Mat4::from_rotation_z(a) * Mat4::from_translation(Vec3::splat(-0.5));
            draw(out, "ie/dyn/blastfurnace_preheater_fan", &m, light);
        }
        // ClocheCallbacks + ClocheRenderer：最下面一格画土（按土换贴图）和长着的作物
        sim::tech::Tk::Cloche if reg().get(id, "part") == Some("0") => cloche(out, be, base, light),
        sim::tech::Tk::Desk if reg().get(id, "multiblockslave") != Some("true") => desk(out, id, be, base, light, far),
        // BlockSeismicSurveyBarrelRenderer：开枪后炮管往下缩 2 像素，按 timer 回来
        sim::tech::Tk::Seismic if !reg().is(id, "slave", "true") => {
            let d = be.tech.as_ref().map_or(0, |t| t.v[0]) as f32 / sim::tech::petroleum::SURVEY_DELAY as f32;
            draw(out, "ip/dyn/seismic_barrel", &(base * Mat4::from_translation(Vec3::new(0.0, -0.125 * (1.0 - d), 0.0))), light);
        }
        // BlockAutoLubricatorRenderer：下面那格玻璃管里的油（四面 + 没满时的顶面），高 16 像素 × 装了多满
        sim::tech::Tk::AutoLube if !reg().is(id, "slave", "true") => {
            let Some(fs) = be.tech.as_ref().and_then(|t| t.tanks.first().copied()).filter(|x| x.fluid != 0 && x.amount > 0) else { return };
            let h = 16.0 * fs.amount as f32 / sim::tech::ipsmall::LUBE_CAP as f32;
            let tr = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
            let mut m = base * tr(0.25, 0.875, 0.25) * Mat4::from_scale(Vec3::splat(0.0625));
            // 两面都画（不管从哪边看）
            let both = |v: &mut Vec<gfx::EntityVertex>, m: &Mat4, w: f32, hh: f32| {
                fluid_rect(v, m, fs.fluid, 0.0, 0.0, w, hh);
                fluid_rect(v, &(*m * tr(w, 0.0, 0.0) * Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0))), fs.fluid, 0.0, 0.0, w, hh);
            };
            for i in 0..4 {
                if i > 0 {
                    m = m * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2) * tr(-7.98, 0.0, 0.0);
                }
                both(&mut out.solid, &m, 8.0, h);
            }
            if h < 16.0 {
                let top = m * Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2) * tr(0.0, 0.0, -h);
                both(&mut out.solid, &top, 8.0, 8.0);
            }
        }
        // LogicUnitCallbacks：第 i 格有电路板就画 board_i 组
        sim::tech::Tk::LogicUnit => {
            let m = base * rot_facing(reg().get(id, "facing").unwrap_or("north"));
            for (i, s) in be.items.iter().enumerate() {
                if s.is_some() {
                    draw(out, &format!("ie/dyn/logic_unit_board_{i}"), &m, light);
                }
            }
        }
        _ => {}
    }
}

/// 原版渲染器里常见的那套：南 0、北 π、东 π/2、西 -π/2。
fn facing_rad(f: &str) -> f32 {
    match f {
        "north" => std::f32::consts::PI,
        "east" => std::f32::consts::FRAC_PI_2,
        "west" => -std::f32::consts::FRAC_PI_2,
        _ => 0.0,
    }
}

fn alt(name: &str) -> Option<&'static world::visual::ItemLook> {
    world::tech::model_alt(name).and_then(|a| visuals().alts.get(a))
}

/// 主方块 `p`（base = 它的角，相对相机）。
#[allow(clippy::too_many_arguments)]
pub fn emit(out: &mut Verts, gui: &mut Gui, get: &dyn Fn(IVec3) -> BlockId, p: IVec3, id: BlockId, be: &BlockEntity, base: Mat4, light: [f32; 2], pt: f32, far: f64) {
    if reg().is(id, "multiblockslave", "true") {
        return;
    }
    match mb_of(id) {
        // ShelfCallbacks：放了箱子的位置画那个箱子（按箱子换贴图）
        Some(Mb::Shelf) => {
            let m = base * facing(id);
            for (k, s) in be.items.iter().enumerate() {
                let Some(s) = s else { continue };
                let Some((tex, _, _)) = sim::tech::crates::variant(s.name()) else { continue };
                if let Some(look) = alt(&format!("ie/dyn/shelf_crate{k}_{tex}")) {
                    blockitem::emit(out, look, &m, &Mat4::IDENTITY, light, false);
                }
            }
        }
        // BucketWheelRenderer：绕方块中心，转到朝向、反着转的镜像，再绕 x 转 rotation（在转就加上这一刻走了多少）
        Some(Mb::BucketWheel) => {
            let Some(t) = be.tech.as_ref() else { return };
            let f = reg().get(id, "facing").unwrap_or("north");
            let dir = match f {
                "south" => 0.0,
                "north" => std::f32::consts::PI,
                "east" => std::f32::consts::FRAC_PI_2,
                _ => -std::f32::consts::FRAC_PI_2,
            };
            let along_x = matches!(f, "east" | "west");
            let mirror = if t.v[2] != 0 { Mat4::from_scale(if along_x { Vec3::new(1.0, 1.0, -1.0) } else { Vec3::new(-1.0, 1.0, 1.0) }) } else { Mat4::IDENTITY };
            // 润滑着每处每刻多转 1/4（ExcavatorLubricationHandler.lubricateClient）
            let rot = t.v[1] as f32 + if t.v[0] != 0 { sim::tech::excavator::SPEED as f32 * (1.0 + 0.25 * t.lubed as f32) * pt } else { 0.0 };
            let m = base
                * Mat4::from_translation(Vec3::splat(0.5))
                * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2)
                * mirror
                * Mat4::from_rotation_y(dir)
                * Mat4::from_rotation_x(rot.to_radians())
                * Mat4::from_translation(Vec3::splat(-0.5));
            if let Some(look) = alt("ie/dyn/bucket_wheel") {
                blockitem::emit(out, look, &m, &Mat4::IDENTITY, light, false);
            }
            // BucketWheelCallbacks：斗里有东西就画 dig<i>，贴图换成那个方块的粒子贴图（不是方块就用圆石）
            for (i, s) in be.items.iter().enumerate().take(8) {
                let Some(s) = s else { continue };
                let Some(look) = alt(&format!("ie/dyn/bucket_wheel_dig{i}")) else { continue };
                let b = if s.id < world::blocks::ITEM_BASE { s.id } else { world::blocks::reg().default_of("cobblestone").unwrap_or(0) };
                let layer = visuals().particle[b as usize].0;
                let list: Vec<world::visual::Quad> = blockitem::quads(look).map(|q| world::visual::Quad { layer, ..*q }).collect();
                blockitem::emit_list(out, &list, &m, light);
            }
        }
        Some(k) => {
            // BlockAutoLubricatorRenderer.renderPipes：摆对了的自动润滑器连到机器上的油管（画在机器这边）
            if matches!(k, Mb::Pumpjack | Mb::Crusher | Mb::Excavator)
                && let Some((lp, lf)) = sim::tech::ipsmall::lube_ghost(p, id, k)
                && sim::tech::tk(get(lp)) == sim::tech::Tk::AutoLube
                && !reg().is(get(lp), "slave", "true")
                && sim::place::facing_of(get(lp)) == lf
            {
                lube_pipes(out, gui, k, reg().is(id, "mirrored", "true"), reg().get(id, "facing").unwrap_or("north"), base * Mat4::from_translation((lp - p).as_vec3()), light);
            }
            machines(out, gui, p, id, be, k, base, light, pt, far)
        }
        None => {}
    }
}

/// 世界里画液体要用的贴图（各模组液体的静止贴图、电弧炉的钢水流动贴图），烘进实体贴图。
pub fn textures() -> Vec<String> {
    let mut v: Vec<String> = assets::extra_names()
        .filter_map(|n| n.strip_prefix("textures/")?.strip_suffix(".png"))
        // 通用机械的液体是 liquid / steam（再染色），不带 _still
        .filter(|n| (n.contains("/block/fluid/") && n.ends_with("_still")) || n.starts_with("mek/liquid/"))
        .map(String::from)
        .collect();
    v.push("ie/block/fluid/hot_metal_flow".into());
    v.push("ie/models/blueprint_frame".into());
    v.sort();
    v
}

/// IEBlockEntityRenderer.ROTATE_FOR_FACING：绕 y 转 180° - toYRot（南 180、西 90、北 0、东 -90）。
fn rff(f: &str) -> f32 {
    match f {
        "south" => 180f32,
        "west" => 90.0,
        "east" => -90.0,
        _ => 0.0,
    }
    .to_radians()
}

/// rotateForFacing：绕方块中心。
fn rot_facing(f: &str) -> Mat4 {
    Mat4::from_translation(Vec3::splat(0.5)) * Mat4::from_rotation_y(rff(f)) * Mat4::from_translation(Vec3::splat(-0.5))
}

fn dvec(f: &str) -> Vec3 {
    match f {
        "south" => Vec3::Z,
        "east" => Vec3::X,
        "west" => Vec3::NEG_X,
        _ => Vec3::NEG_Z,
    }
}

/// BERenderUtils.mirror：镜像的多方块沿着跟朝向垂直的那根轴翻过来。
fn mirror_m(id: BlockId) -> Mat4 {
    if reg().get(id, "mirrored") != Some("true") {
        return Mat4::IDENTITY;
    }
    let d = dvec(reg().get(id, "facing").unwrap_or("north"));
    Mat4::from_scale(Vec3::new(if d.x == 0.0 { -1.0 } else { 1.0 }, 1.0, if d.z == 0.0 { -1.0 } else { 1.0 }))
}

/// 南 π、北 0、东 -π/2、西 π/2（锯木机、灌装机里写的那套）。
fn dir_y(f: &str) -> f32 {
    match f {
        "south" => std::f32::consts::PI,
        "east" => -std::f32::consts::FRAC_PI_2,
        "west" => std::f32::consts::FRAC_PI_2,
        _ => 0.0,
    }
}

fn draw(out: &mut Verts, name: &str, m: &Mat4, light: [f32; 2]) {
    if let Some(look) = alt(name) {
        blockitem::emit(out, look, m, &Mat4::IDENTITY, light, false);
    }
}

/// renderStatic(FIXED)。
fn item(out: &mut Verts, s: Stack, m: Mat4, light: [f32; 2]) {
    if let Some(p) = blockitem::paint(s.id, s.tag, false) {
        blockitem::emit_paint(out, &p, &(m * blockitem::display(&p.look.fixed, false)), &Mat4::IDENTITY, light, false);
    }
}

fn sprite(name: &str) -> Option<[u32; 2]> {
    crate::entities::SPRITES.get().and_then(|s| s.get(name)).map(|&(layer, _)| blockitem::tex_info(layer))
}

/// 液体的静止贴图和染色（sRGB）。
fn fluid_look(f: u16) -> Option<([u32; 2], [f32; 4])> {
    let (tex, c) = crate::home::ie::fluid_tex(f);
    let t = sprite(&tex)?;
    Some((t, [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0]))
}

/// GuiHelper.drawTexturedColoredRect（z = 0 的平面，全亮）。
fn rect(v: &mut Vec<gfx::EntityVertex>, m: &Mat4, [x, y, w, h]: [f32; 4], [u0, u1, v0, v1]: [f32; 4], color: [f32; 4], tex: [u32; 2]) {
    let p = [(x, y + h), (x + w, y + h), (x + w, y), (x, y)].map(|(a, b)| m.transform_point3(Vec3::new(a, b, 0.0)));
    crate::home::draw::quad(v, p, [[u0, v1], [u1, v1], [u1, v0], [u0, v0]], color, [1.0, 1.0], [tex[0], tex[1], 1, 0]);
}

/// GuiHelper.drawRepeatedFluidSprite：按 16 一块铺，零头取贴图的左、上一截。
fn fluid_rect(v: &mut Vec<gfx::EntityVertex>, m: &Mat4, f: u16, x: f32, y: f32, w: f32, h: f32) {
    let Some((tex, c)) = fluid_look(f) else { return };
    let s = 16.0;
    let (nw, nh) = ((w / s) as i32, (h / s) as i32);
    let (lw, lh) = (w % s, h % s);
    for i in 0..=nw {
        let cw = if i < nw { s } else { lw };
        for j in 0..=nh {
            let ch = if j < nh { s } else { lh };
            if cw > 0.0 && ch > 0.0 {
                rect(v, m, [x + i as f32 * s, y + j as f32 * s, cw, ch], [0.0, cw / s, 0.0, ch / s], c, tex);
            }
        }
    }
}

/// 多方块机器的 *Renderer（主方块那格为原点）。
fn machines(out: &mut Verts, gui: &mut Gui, p: IVec3, id: BlockId, be: &BlockEntity, k: Mb, base: Mat4, light: [f32; 2], pt: f32, far: f64) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let Some(t) = be.tech.as_deref() else { return };
    let f = reg().get(id, "facing").unwrap_or("north");
    let tr = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    let half = Mat4::from_translation(Vec3::splat(0.5));
    let unhalf = Mat4::from_translation(Vec3::splat(-0.5));
    let on = t.v[0] != 0;
    let a = crate::ieanim::get(p);
    let mirrored = reg().get(id, "mirrored") == Some("true");
    let ry = |d: f32| Mat4::from_rotation_y(d.to_radians());
    match k {
        // CrusherRenderer：两个滚筒绕 (−dz, 0, dx) 反着转
        Mb::Crusher => {
            let d = dvec(f);
            let ang = (a.angle + if on { 18.0 * pt } else { 0.0 }).to_radians();
            let axis = Vec3::new(-d.z, 0.0, d.x);
            let c = base * tr(0.5, 1.5, 0.5) * tr(d.x * 0.5, 0.0, d.z * 0.5);
            draw(out, "ie/dyn/crusher_barrel_left", &(c * Mat4::from_axis_angle(axis, ang) * unhalf * rot_facing(f)), light);
            draw(out, "ie/dyn/crusher_barrel_right", &(c * tr(-d.x, 0.0, -d.z) * Mat4::from_axis_angle(axis, -ang) * unhalf * rot_facing(f)), light);
        }
        // DieselGeneratorRenderer：风扇绕朝向转
        Mb::DieselGenerator => {
            let ang = (a.angle + a.step * pt).to_radians();
            let m = base * tr(0.5, 0.6875, 0.5) * Mat4::from_axis_angle(dvec(f), ang) * tr(-0.5, 0.0, -0.5) * rot_facing(f);
            draw(out, "ie/dyn/diesel_gen_fan", &m, light);
        }
        // SqueezerRenderer：活塞按 smoothstep 上下
        Mb::Squeezer => {
            let x = a.piston;
            let x = x * x * (3.0 - 2.0 * x);
            draw(out, "ie/dyn/squeezer_piston", &(base * half * mirror_m(id) * tr(0.0, x, 0.0) * unhalf * rot_facing(f)), light);
        }
        // MetalPressRenderer：活塞压下去、模具、传送中的东西
        Mb::MetalPress => {
            let mut piston = 0.0f32;
            let mold = be.items.first().copied().flatten();
            let mut shift = Vec::new();
            for pr in &t.procs {
                let (max, _) = k.shown(pr);
                let transport = sim::tech::machine::press_transport(max);
                let press = sim::tech::machine::press_time(max);
                let x = pr.tick as f32;
                shift.push(if x < transport { 0.5 * x / transport } else if x < max - transport { 0.5 } else { 0.5 + 0.5 * (x - (max - transport)) / transport });
                if mold.is_some() && x >= transport && x < max - transport {
                    piston = if x < transport + press {
                        (x - transport) / press
                    } else if x < max - transport - press {
                        1.0
                    } else {
                        1.0 - (x - (max - transport - press)) / press
                    };
                }
            }
            let eff = if reg().get(id, "mirrored") == Some("true") { world::blocks::DIR_NAMES[world::blocks::opposite(sim::place::dir_named(f))] } else { f };
            let m = base * half * Mat4::from_rotation_y(rff(eff));
            let mp = m * tr(0.0, -piston * 0.6875, 0.0);
            draw(out, "ie/dyn/metal_press_piston", &(mp * unhalf), light);
            if let Some(s) = mold {
                item(out, s, mp * tr(0.0, 0.34, 0.0) * Mat4::from_rotation_x(-FRAC_PI_2) * Mat4::from_scale(Vec3::new(0.75, 0.75, 1.0)), light);
            }
            let mi = m * tr(-1.25, -0.35, 0.0);
            for (pr, sh) in t.procs.iter().zip(shift) {
                let Some(&s) = k.shown(pr).1.first() else { continue };
                let drop = if piston > 0.92 { 0.92 - piston } else { 0.0 };
                item(out, s, mi * tr(2.5 * sh, drop, 0.0) * Mat4::from_rotation_x(-FRAC_PI_2) * Mat4::from_scale(Vec3::new(0.625, 0.625, 1.0)), light);
            }
        }
        // MixerRenderer：搅拌器转、罐里一层一层的液面
        Mb::Mixer => {
            let m = base * half * mirror_m(id);
            let dx = if f != "south" && f != "west" { 0.5 } else { -0.5 };
            let dz = if f != "south" && f != "east" { -0.5 } else { 0.5 };
            let ag = a.angle - if on { (1.0 - pt) * 9.0 } else { 0.0 };
            draw(out, "ie/dyn/mixer_agitator", &(m * tr(dx, 0.0, dz) * Mat4::from_rotation_y(ag.to_radians()) * unhalf), light);
            let mut fm = m * tr(dx, -0.625, dz) * Mat4::from_scale(Vec3::new(0.0625, 1.0, 0.0625)) * Mat4::from_rotation_x(FRAC_PI_2);
            let n = t.tanks.len();
            for i in (0..n).rev() {
                let fs = t.tanks[i];
                if fs.fluid == 0 {
                    continue;
                }
                let yy = fs.amount as f32 / sim::tech::mixer::CAP as f32 * 1.0625;
                fm = fm * tr(0.0, 0.0, -yy);
                let w = if i >= n - 1 && yy < 0.125 { 16.0 + yy / 0.0125 } else { 26.0 };
                fluid_rect(&mut out.glass, &fm, fs.fluid, -w / 2.0, -w / 2.0, w, w);
            }
        }
        // SawmillRenderer：锯片转、木头从左走到右
        Mb::Sawmill => {
            let m = base * tr(0.5, 0.0, 0.5) * mirror_m(id) * Mat4::from_rotation_y(dir_y(f));
            let blade = be.items.first().copied().flatten().is_some();
            if blade {
                let spin = a.angle + if t.v[0] != 0 { 36.0 * pt } else { 0.0 };
                draw(out, "ie/dyn/sawmill_blade", &(m * tr(1.0, 0.125, -0.5) * Mat4::from_rotation_z(spin.to_radians())), light);
            }
            for pr in &t.procs {
                let rel = sim::tech::sawmill::relative(pr);
                let s = sim::tech::sawmill::current(pr, blade);
                item(out, s, m * tr(-2.5 + rel * 5.0, 0.375, 0.0) * Mat4::from_rotation_z(FRAC_PI_2), light);
            }
        }
        // BottlingMachineRenderer：升降台、罐里的液体、传送带上的瓶子
        Mb::Bottling => {
            let m = base * half * mirror_m(id);
            let mut lift = 0.0f32;
            let mut items = Vec::new();
            for pr in &t.procs {
                let (max, shown) = k.shown(pr);
                let transport = sim::tech::bottling::transport(max);
                let lt = sim::tech::bottling::lift(max);
                let x = pr.tick as f32;
                let mut y = 0.0;
                let ix;
                if x < transport {
                    ix = 0.5 * x / transport;
                } else if x < max - transport {
                    ix = 0.5;
                    lift = if x < transport + lt {
                        (x - transport) / lt
                    } else if x < max - (transport + lt) {
                        1.0
                    } else {
                        1.0 - (x - (max - transport - lt)) / lt
                    };
                    lift *= 0.125;
                    if lift > 0.0625 {
                        y += lift - 0.0625;
                    }
                } else {
                    ix = 0.5 + 0.5 * (x - (max - transport)) / transport;
                }
                items.push((Vec3::new((ix - 0.5) * 2.5, y - 0.15625, 1.0), shown));
            }
            draw(out, "ie/dyn/bottling_machine_dynamic_lift", &(m * tr(0.0, lift, 0.0) * unhalf * rot_facing(f)), light);
            let m = m * Mat4::from_rotation_y(dir_y(f));
            if let Some(fs) = t.tanks.first().filter(|x| x.fluid != 0 && x.amount > 0) {
                let level = fs.amount as f32 / sim::tech::bottling::TANK as f32;
                let mut fm = m * tr(-0.21875, 0.376, 1.21875) * Mat4::from_scale(Vec3::splat(0.0625)) * tr(3.5, 0.0, -3.5);
                let h = level * 9.0;
                for _ in 0..4 {
                    fluid_rect(&mut out.glass, &(fm * tr(0.0, 0.0, -3.5)), fs.fluid, -3.5, 0.0, 7.0, h);
                    fm = fm * Mat4::from_rotation_y(FRAC_PI_2);
                }
                fm = fm * Mat4::from_rotation_x(-FRAC_PI_2);
                fluid_rect(&mut out.glass, &fm, fs.fluid, -3.5, -3.5, 7.0, 7.0);
                fm = fm * Mat4::from_rotation_x(PI) * tr(0.0, 0.0, -h);
                fluid_rect(&mut out.glass, &fm, fs.fluid, -3.5, -3.5, 7.0, 7.0);
            }
            for (at, shown) in items {
                for s in shown {
                    item(out, s, m * Mat4::from_translation(at) * Mat4::from_scale(Vec3::splat(0.4375)), light);
                }
            }
        }
        // AutoWorkbenchRenderer：钻头、压具按加工到哪一步动，东西沿着台子走
        Mb::AutoWorkbench => auto_workbench(out, id, be, t, base, light, far),
        // ArcFurnaceRenderer：插着的电极（在干活多画 active）、倒钢水
        Mb::ArcFurnace => {
            let parts: Vec<String> = (0..3).filter(|&i| be.items.get(sim::tech::arcfurnace::ELECTRODES.start + i).copied().flatten().is_some()).map(|i| format!("electrode{}", i + 1)).collect();
            if parts.is_empty() {
                return;
            }
            for g in parts.iter().map(String::as_str).chain(on.then_some("active")) {
                draw(out, &format!("ie/dyn/arc_furnace_electrodes_{g}"), &(base * rot_facing(f)), light);
            }
            let pouring = t.v[1];
            if pouring > 0 {
                let (Some(flow), Some(still)) = (sprite("ie/block/fluid/hot_metal_flow"), sprite("ie/block/fluid/hot_metal_still")) else { return };
                let (process, speed) = (40.0f32, 5.0f32);
                let pour = process - pouring as f32;
                let h = (if pour > process - speed { (process - pour) / speed * 27.0 } else if pour > speed { 27.0 } else { pour / speed * 27.0 }) / 16.0;
                let mut m = base * half * Mat4::from_rotation_y(rff(f)) * tr(-0.5, 0.5625, 1.5);
                if pour > process - speed {
                    m = m * tr(0.0, -1.6875 + h, 0.0);
                }
                let v = &mut out.solid;
                if h > 1.0 {
                    tbox(v, &(m * tr(0.0, -h, 0.0)), [0.375, 0.0, 0.375, 0.625, 1.0, 0.625], flow, true);
                    tbox(v, &(m * tr(0.0, 1.0 - h, 0.0)), [0.375, 0.0, 0.375, 0.625, h - 1.0, 0.625], flow, true);
                } else {
                    tbox(v, &(m * tr(0.0, -h, 0.0)), [0.375, 0.0, 0.375, 0.625, h, 0.625], flow, true);
                }
                if pour > process - speed {
                    m = m * tr(0.0, 1.6875 - h, 0.0);
                }
                if pour > speed {
                    let h2 = if pour > process - speed { 0.625 } else { pour / (process - speed) * 0.625 };
                    tbox(v, &(m * tr(0.0, -1.6875, 0.0)), [0.125, 0.0, 0.125, 0.875, h2, 0.875], still, false);
                }
            }
        }
        // SheetmetalTankRenderer：四面的刻度窗（深灰底）+ 液面
        Mb::Tank => {
            let mut m = base * tr(0.5, 3.5, 0.5) * Mat4::from_scale(Vec3::new(0.0625, -0.0625, 0.0625));
            let fs = t.tanks.first().copied().filter(|x| x.fluid != 0 && x.amount > 0);
            for _ in 0..4 {
                let mi = m * tr(-8.0, 0.0, 23.936);
                let g = 34.0 / 255.0;
                let q = [(-4.0, -4.0), (-4.0, 20.0), (20.0, 20.0), (20.0, -4.0)].map(|(x, y)| mi.transform_point3(Vec3::new(x, y, 0.0)));
                crate::home::draw::quad(&mut out.solid, q, [[0.0; 2]; 4], [g, g, g, 1.0], light, [4, 0, 1, 0]);
                if let Some(fs) = fs {
                    let h = fs.amount as f32 / sim::tech::storage::TANK_CAP as f32;
                    fluid_rect(&mut out.solid, &(mi * tr(0.0, 0.0, 0.004)), fs.fluid, 0.0, (1.0 - h) * 16.0, 16.0, h * 16.0);
                }
                m = m * Mat4::from_rotation_y(FRAC_PI_2);
            }
        }
        // MultiblockDerrickRenderer：钻头绕 y 转，管子跟着往下走（6 圈一节）
        Mb::Derrick => {
            let rot = a.angle + if t.v[1] & 1 != 0 { 10.0 * pt } else { 0.0 };
            let m = base * tr(0.5, 1.0, 0.5) * Mat4::from_rotation_y(rot.to_radians());
            draw(out, "ip/dyn/derrick_drill", &m, light);
            let pipe = -(rot / 360.0);
            for i in 0..6 {
                let y = pipe + i as f32;
                if y > -1.0 {
                    draw(out, if i < 5 { "ip/dyn/derrick_pipe_segment" } else { "ip/dyn/derrick_pipe_top" }, &(m * tr(0.0, y + 0.75, 0.0)), light);
                }
            }
        }
        // MultiblockPumpjackRenderer + ModelPumpjack：摇臂、曲柄配重、连杆、井口拉杆
        Mb::Pumpjack => pumpjack(out, gui, f, a.step + if on { pt } else { 0.0 }, base, light),
        // MultiblockDistillationTowerRenderer：最近 20 刻干过活，锅炉三面贴亮的那层
        Mb::DistillationTower if a.cool > 0 => {
            let rot = match f {
                "south" => ry(180.0) * tr(2.0, 0.0, 3.0),
                "east" => ry(270.0) * tr(3.0, 0.0, 3.0),
                "west" => ry(90.0) * tr(2.0, 0.0, 4.0),
                _ => tr(3.0, 0.0, 4.0),
            };
            let (fr, bk, sd) = (ip_face(16, 0, 16, 24), ip_face(16, 24, 16, 24), ip_face(0, 0, 16, 24));
            let q = if mirrored {
                [
                    [[-0.0015, 0.5, fr[0], fr[4], fr[5]], [-0.0015, 0.5 + fr[1], fr[0], fr[4], fr[3]], [-0.0015, 0.5 + fr[1], 0.0, fr[2], fr[3]], [-0.0015, 0.5, 0.0, fr[2], fr[5]]],
                    [[1.0015, 0.5 + bk[1], 0.0, bk[4], bk[3]], [1.0015, 0.5 + bk[1], bk[0], bk[2], bk[3]], [1.0015, 0.5, bk[0], bk[2], bk[5]], [1.0015, 0.5, 0.0, bk[4], bk[5]]],
                    [[sd[0], 0.5, 2.0015, sd[4], sd[5]], [sd[0], 0.5 + sd[1], 2.0015, sd[4], sd[3]], [0.0, 0.5 + sd[1], 2.0015, sd[2], sd[3]], [0.0, 0.5, 2.0015, sd[2], sd[5]]],
                ]
            } else {
                [
                    [[1.0015, 0.5 + fr[1], 0.0, fr[2], fr[3]], [1.0015, 0.5 + fr[1], fr[0], fr[4], fr[3]], [1.0015, 0.5, fr[0], fr[4], fr[5]], [1.0015, 0.5, 0.0, fr[2], fr[5]]],
                    [[-0.0015, 0.5, bk[0], bk[2], bk[5]], [-0.0015, 0.5 + bk[1], bk[0], bk[2], bk[3]], [-0.0015, 0.5 + bk[1], 0.0, bk[4], bk[3]], [-0.0015, 0.5, 0.0, bk[4], bk[5]]],
                    [[sd[0], 0.5, 2.0015, sd[2], sd[5]], [sd[0], 0.5 + sd[1], 2.0015, sd[2], sd[3]], [0.0, 0.5 + sd[1], 2.0015, sd[4], sd[3]], [0.0, 0.5, 2.0015, sd[4], sd[5]]],
                ]
            };
            let inner = if mirrored { tr(-4.0, 0.0, -4.0) } else { tr(-2.0, 0.0, -4.0) };
            ip_quads(out, gui, "ip/multiblock/overlay/distillation_tower_active", base * rot * inner, &q, [1.0, 1.0], 2);
        }
        // MultiblockHydrotreaterRenderer：同上
        Mb::Hydrotreater if a.cool > 0 => {
            let rot = match f {
                "south" => ry(180.0) * tr(-1.0, 0.0, 0.0),
                "east" => ry(270.0),
                "west" => ry(90.0) * tr(-1.0, 0.0, 1.0),
                _ => tr(0.0, 0.0, 1.0),
            };
            let (fr, sd) = (ip_face(0, 0, 32, 40), ip_face(32, 0, 16, 40));
            let q = if mirrored {
                [
                    [[1.0015, 0.5 + sd[1], 0.0, sd[2], sd[3]], [1.0015, 0.5 + sd[1], sd[0], sd[4], sd[3]], [1.0015, 0.5, sd[0], sd[4], sd[5]], [1.0015, 0.5, 0.0, sd[2], sd[5]]],
                    [[-1.0015, 0.5, sd[0], sd[2], sd[5]], [-1.0015, 0.5 + sd[1], sd[0], sd[2], sd[3]], [-1.0015, 0.5 + sd[1], 0.0, sd[4], sd[3]], [-1.0015, 0.5, 0.0, sd[4], sd[5]]],
                    [[fr[0] - 1.0, 0.5, 1.0015, fr[2], fr[5]], [fr[0] - 1.0, 0.5 + fr[1], 1.0015, fr[2], fr[3]], [-1.0, 0.5 + fr[1], 1.0015, fr[4], fr[3]], [-1.0, 0.5, 1.0015, fr[4], fr[5]]],
                ]
            } else {
                [
                    [[2.0015, 0.5 + sd[1], 0.0, sd[2], sd[3]], [2.0015, 0.5 + sd[1], sd[0], sd[4], sd[3]], [2.0015, 0.5, sd[0], sd[4], sd[5]], [2.0015, 0.5, 0.0, sd[2], sd[5]]],
                    [[-0.0015, 0.5, sd[0], sd[2], sd[5]], [-0.0015, 0.5 + sd[1], sd[0], sd[2], sd[3]], [-0.0015, 0.5 + sd[1], 0.0, sd[4], sd[3]], [-0.0015, 0.5, 0.0, sd[4], sd[5]]],
                    [[fr[0], 0.5, 1.0015, fr[4], fr[5]], [fr[0], 0.5 + fr[1], 1.0015, fr[4], fr[3]], [0.0, 0.5 + fr[1], 1.0015, fr[2], fr[3]], [0.0, 0.5, 1.0015, fr[2], fr[5]]],
                ]
            };
            ip_quads(out, gui, "ip/multiblock/overlay/hydrotreater_active", base * rot, &q, [1.0, 1.0], 2);
        }
        // MultiblockOilTankRenderer：正面的液位窗（深灰底 + 液面），四个可调口贴进 / 出的标
        Mb::OilTank => {
            let rot = match f {
                "east" => ry(270.0) * tr(0.0, 0.0, -1.0),
                "south" => ry(180.0) * tr(-1.0, 0.0, -1.0),
                "west" => ry(90.0) * tr(-1.0, 0.0, 0.0),
                _ => Mat4::IDENTITY,
            };
            let m = base * rot;
            let d = m * tr(1.0, 2.0, 2.995);
            let g = 34.0 / 255.0;
            let q = [(1.5, -0.5), (1.5, 1.0), (0.0, 1.0), (0.0, -0.5)].map(|(x, y)| d.transform_point3(Vec3::new(x, y, 0.0)));
            crate::home::draw::quad(&mut out.solid, q, [[0.0; 2]; 4], [g, g, g, 1.0], [1.0, 1.0], [4, 0, 2, 0]);
            if let Some(fs) = t.tanks.first().copied().filter(|x| x.fluid != 0 && x.amount > 0) {
                let h = fs.amount as f32 / sim::tech::refining::OT_TANK as f32;
                let fm = d * tr(0.25, 0.875, 0.0025) * Mat4::from_scale(Vec3::new(0.0625, -0.0625, 0.0625));
                fluid_rect(&mut out.solid, &fm, fs.fluid, 0.0, (1.0 - h) * 16.0, 16.0, h * 16.0);
            }
            let master = sim::tech::refining::OT_MASTER;
            for (i, &(at, _)) in sim::tech::refining::OT_PORTS.iter().enumerate().skip(2) {
                let r = (at - master).as_vec3();
                let pm = if mirrored { m * ry(180.0) * tr(r.x - 1.0, r.y, -r.z - 1.0) } else { m * tr(r.x, r.y, r.z) };
                let (u0, v0) = (if sim::tech::refining::ot_port_out(t.v[0], i) { 0.1 } else { 0.0 }, 0.5);
                let (u1, v1) = (u0 + 0.1, v0 + 0.1);
                let q = if at.x == 4 {
                    [[1.001, 0.0, 0.0, u1, v1], [1.001, 1.0, 0.0, u1, v0], [1.001, 1.0, 1.0, u0, v0], [1.001, 0.0, 1.0, u0, v1]]
                } else {
                    [[-0.001, 0.0, 0.0, u0, v1], [-0.001, 0.0, 1.0, u1, v1], [-0.001, 1.0, 1.0, u1, v0], [-0.001, 1.0, 0.0, u0, v0]]
                };
                ip_quads(out, gui, "ip/multiblock/oiltank", pm, &[q], light, 1);
            }
        }
        // SiloRenderer：四面画存的那样东西（GUI 样子压扁）和数量
        Mb::Silo => {
            let Some(s) = be.items.first().copied().flatten() else { return };
            let Some(look) = blockitem::paint(s.id, s.tag, false) else { return };
            let label = t.v[0].to_string();
            let w = gui.text_width(&label) * 0.28125;
            let mut m = base * tr(0.5, 5.0, 0.5) * Mat4::from_scale(Vec3::splat(0.0625));
            for _ in 0..4 {
                let mi = m * tr(0.0, 0.0, 1.501 * 16.0);
                let im = mi * Mat4::from_scale(Vec3::new(8.0, 8.0, 0.001)) * tr(0.0, -0.75, 0.0) * blockitem::display(&look.look.gui, false);
                blockitem::emit_paint(out, &look, &im, &Mat4::IDENTITY, light, false);
                let tm = mi * tr(-w / 2.0, -11.0, 0.001) * Mat4::from_scale(Vec3::new(0.28125, -0.28125, 1.0));
                label_text(out, gui, &label, tm, 0xFF88_8888, light);
                m = m * Mat4::from_rotation_y(FRAC_PI_2);
            }
        }
        _ => {}
    }
}

/// ModelLubricantPipes（贴图 lube_pipe 16×16，盒子比贴图大的地方重复贴）：每段 (父, 轴点, 转角°, 起点, 大小)。
type Pipe = (Option<usize>, [f32; 3], [f32; 3], [f32; 3], [f32; 3]);
const CRUSHER_PIPES: [Pipe; 9] = [
    (None, [0.0; 3], [0.0; 3], [20.0, 8.0, 9.0], [12.0, 2.0, 2.0]),
    (Some(0), [20.0, 9.0, 10.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [12.0, 2.0, 2.0]),
    (Some(0), [31.0, 9.0, -10.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [18.0, 2.0, 2.0]),
    (Some(0), [30.0, 10.0, -10.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [40.0, 2.0, 2.0]),
    (Some(0), [0.0; 3], [0.0; 3], [31.0, 8.0, 5.0], [1.0, 2.0, 2.0]),
    (Some(0), [0.0; 3], [0.0; 3], [23.0, 48.0, -11.0], [6.0, 2.0, 2.0]),
    (Some(0), [0.0; 3], [0.0; 3], [8.0, 8.0, 19.0], [10.0, 2.0, 2.0]),
    (Some(0), [8.0, 9.0, 17.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [5.0, 2.0, 2.0]),
    (Some(0), [7.0, 10.0, 17.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [14.0, 2.0, 2.0]),
];
const EXCAVATOR_PIPES: [[Pipe; 12]; 2] = [
    [
        (None, [0.0; 3], [0.0; 3], [51.0, 8.0, 40.0], [20.0, 2.0, 2.0]),
        (Some(0), [71.0, 9.0, 43.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [6.0, 2.0, 2.0]),
        (Some(0), [53.0, 9.0, 43.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [4.0, 2.0, 2.0]),
        (Some(0), [52.0, 10.0, 45.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [6.0, 2.0, 2.0]),
        (Some(0), [52.0, 32.0, 40.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [9.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [48.0, 39.0, 39.0], [3.0, 2.0, 2.0]),
        (Some(0), [52.0, 16.0, 49.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [18.0, 2.0, 2.0]),
        (Some(0), [53.0, 15.0, 47.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [4.0, 2.0, 2.0]),
        (Some(0), [53.0, 33.0, 42.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [7.0, 2.0, 2.0]),
        (Some(0), [75.0, 9.0, 47.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [2.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [73.0, 8.0, 44.0], [16.0, 2.0, 2.0]),
        (Some(0), [89.0, 9.0, 41.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [4.0, 2.0, 2.0]),
    ],
    [
        (None, [0.0; 3], [0.0; 3], [51.0, 8.0, 6.0], [20.0, 2.0, 2.0]),
        (Some(0), [71.0, 9.0, 1.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [6.0, 2.0, 2.0]),
        (Some(0), [53.0, 9.0, 3.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [4.0, 2.0, 2.0]),
        (Some(0), [52.0, 10.0, 3.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [6.0, 2.0, 2.0]),
        (Some(0), [52.0, 32.0, 8.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [9.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [48.0, 39.0, 7.0], [3.0, 2.0, 2.0]),
        (Some(0), [52.0, 16.0, -1.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [18.0, 2.0, 2.0]),
        (Some(0), [53.0, 15.0, -1.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [4.0, 2.0, 2.0]),
        (Some(0), [53.0, 33.0, 1.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [7.0, 2.0, 2.0]),
        (Some(0), [75.0, 9.0, 1.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [2.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [73.0, 8.0, 2.0], [16.0, 2.0, 2.0]),
        (Some(0), [89.0, 9.0, 5.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [4.0, 2.0, 2.0]),
    ],
];
/// leg1 是空的父件（下标 8），leg2 挂在它下面。
const PUMPJACK_PIPES: [[Pipe; 12]; 2] = [
    [
        (None, [0.0; 3], [0.0; 3], [21.0, 8.0, 34.0], [15.0, 2.0, 2.0]),
        (Some(0), [23.0, 9.0, 37.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [12.0, 2.0, 2.0]),
        (Some(0), [38.0, 9.0, 24.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [13.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [34.0, 8.0, 23.0], [2.0, 2.0, 2.0]),
        (Some(0), [33.0, 8.0, 24.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [30.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [24.0, 36.0, 23.0], [8.0, 2.0, 2.0]),
        (Some(0), [26.0, 9.01, 0.0], [0.0, 270.0, 0.0], [39.0, -1.0, -1.0], [9.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [25.0, 8.0, 38.5], [18.0, 2.0, 2.0]),
        (Some(0), [42.4, 8.0, 36.0], [-10.0, -20.0, -15.0], [0.0; 3], [0.0; 3]),
        (Some(8), [0.0; 3], [0.0, 0.0, 90.0], [1.0, -1.0, 3.0], [38.0, 2.0, 2.0]),
        (Some(0), [53.0, 43.3, 31.7], [0.0, -30.0, 0.0], [0.0, 0.0, 0.0], [4.0, 2.0, 2.0]),
        (Some(0), [55.0, 43.3, 33.0], [0.0, 0.0, 90.0], [0.0, -2.0, 0.0], [6.0, 2.0, 2.0]),
    ],
    [
        (None, [0.0; 3], [0.0; 3], [21.0, 8.0, 12.0], [15.0, 2.0, 2.0]),
        (Some(0), [23.0, 9.0, 1.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [12.0, 2.0, 2.0]),
        (Some(0), [38.0, 9.0, 13.0], [0.0, 270.0, 0.0], [-1.0, -1.0, 0.0], [13.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [34.0, 8.0, 23.0], [2.0, 2.0, 2.0]),
        (Some(0), [33.0, 8.0, 24.0], [0.0, 0.0, 90.0], [0.0, -1.0, -1.0], [30.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [24.0, 36.0, 23.0], [8.0, 2.0, 2.0]),
        (Some(0), [26.0, 9.01, 0.0], [0.0, 270.0, 0.0], [0.0, -1.0, -1.0], [9.0, 2.0, 2.0]),
        (Some(0), [0.0; 3], [0.0; 3], [25.0, 8.0, 8.5], [18.0, 2.0, 2.0]),
        (Some(0), [42.4, 8.0, 12.0], [9.0, 20.0, -14.0], [0.0; 3], [0.0; 3]),
        (Some(8), [0.0; 3], [0.0, 0.0, 90.0], [1.0, -1.0, -4.0], [38.0, 2.0, 2.0]),
        (Some(0), [52.5, 43.3, 14.7], [0.0, 30.0, 0.0], [0.0, 0.0, 0.0], [4.0, 2.0, 2.0]),
        (Some(0), [55.0, 43.3, 13.0], [0.0, 0.0, 90.0], [0.0, -2.0, 0.0], [6.0, 2.0, 2.0]),
    ],
];

/// LubricatorGhostRenderer：身边 16 格里能润滑的机器，润滑器该放的地方空着（上下两格都能替换）就画一个全亮的润滑器。
pub fn lube_ghosts(out: &mut Verts, lv: &sim::level::Level, get: &dyn Fn(IVec3) -> BlockId, cam: glam::DVec3, at: IVec3) {
    let Some(base) = reg().default_of("auto_lubricator") else { return };
    let free = |q: IVec3| {
        let s = get(q);
        s == world::AIR || reg().state(s).flag(world::blocks::flag::REPLACEABLE)
    };
    for (&p, be) in &lv.entities {
        if be.tech.is_none() || (p - at).abs().max_element() > 16 + 6 {
            continue;
        }
        let id = get(p);
        if reg().is(id, "multiblockslave", "true") {
            continue;
        }
        let Some(k @ (Mb::Pumpjack | Mb::Crusher | Mb::Excavator)) = mb_of(id) else { continue };
        let Some((q, f)) = sim::tech::ipsmall::lube_ghost(p, id, k) else { continue };
        if !free(q) || !free(q + IVec3::Y) {
            continue;
        }
        let s = reg().with(base, "facing", world::blocks::DIR_NAMES[f]);
        crate::live::block(out, s, q, Mat4::from_translation((q.as_dvec3() - cam).as_vec3()), [1.0, 1.0], 0.0);
    }
}

/// *LubricationHandler.renderPipes：润滑器那格为原点，按机器朝向转好，画 ModelLubricantPipes。
fn lube_pipes(out: &mut Verts, gui: &mut Gui, k: Mb, mirrored: bool, f: &str, at: Mat4, light: [f32; 2]) {
    let Some(r) = gui.tex("ip/models/lube_pipe") else { return };
    let tr = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    let ry = |d: f32| Mat4::from_rotation_y(d.to_radians());
    let m = if mirrored { 1.0 } else { 0.0 };
    let (rot, parts): (Mat4, &[Pipe]) = match k {
        Mb::Crusher => (
            match f {
                "north" => ry(90.0) * tr(-3.0, 0.0, 0.0),
                "south" => ry(270.0) * tr(-2.0, 0.0, -1.0),
                "east" => tr(-2.0, 0.0, 0.0),
                _ => ry(180.0) * tr(-3.0, 0.0, -1.0),
            },
            &CRUSHER_PIPES,
        ),
        Mb::Excavator => (
            match f {
                "north" => ry(90.0) * tr(-5.0, 0.0, if mirrored { 1.0 } else { -3.0 }),
                "south" => ry(270.0) * tr(-4.0, 0.0, if mirrored { 0.0 } else { -4.0 }),
                "east" => tr(-4.0, 0.0, if mirrored { 1.0 } else { -3.0 }),
                _ => ry(180.0) * tr(-5.0, 0.0, if mirrored { 0.0 } else { -4.0 }),
            },
            &EXCAVATOR_PIPES[m as usize],
        ),
        _ => (
            match f {
                "north" => ry(90.0) * tr(-2.0, 0.0, if mirrored { 1.0 } else { -3.0 }),
                "south" => ry(270.0) * tr(-1.0, 0.0, if mirrored { 0.0 } else { -4.0 }),
                "east" => tr(-1.0, 0.0, if mirrored { 1.0 } else { -3.0 }),
                _ => ry(180.0) * tr(-2.0, 0.0, if mirrored { 0.0 } else { -4.0 }),
            },
            &PUMPJACK_PIPES[m as usize],
        ),
    };
    let (aw, ah) = (gfx::ATLAS[0] as f32, gfx::ATLAS[1] as f32);
    let tex = ([r.x as f32 / aw, (r.x + r.w) as f32 / aw], [r.y as f32 / ah, (r.y + r.h) as f32 / ah]);
    let mut mats: Vec<Mat4> = Vec::with_capacity(parts.len());
    for &(parent, pivot, deg, from, dim) in parts {
        let pm = parent.map_or(at * rot, |i| mats[i]);
        let q = glam::Quat::from_euler(glam::EulerRot::ZYX, deg[2].to_radians(), deg[1].to_radians(), deg[0].to_radians());
        let pm = pm * Mat4::from_translation(Vec3::from(pivot) / 16.0) * Mat4::from_quat(q);
        mats.push(pm);
        if dim[0] > 0.0 {
            crate::boxes::tiled_cube(&mut out.solid, Vec3::from(from), Vec3::from(dim), &pm, light, [3, 0, 1, 0], tex, [16.0, 16.0]);
        }
    }
}

/// 沉浸原油 Face.of(x, y, w, h)（64×64 的贴图）：[w16, h16, u0, v0, u1, v1]。
fn ip_face(x: i32, y: i32, w: i32, h: i32) -> [f32; 6] {
    let (u0, v0) = (x as f32 / 64.0, y as f32 / 64.0);
    [w as f32 / 16.0, h as f32 / 16.0, u0, v0, u0 + w as f32 / 64.0, v0 + h as f32 / 64.0]
}

/// 一组四边形（每点 x, y, z, u, v），贴图取界面图集里的原图。`kind` 2 = 全亮。
fn ip_quads(out: &mut Verts, gui: &mut Gui, tex: &str, m: Mat4, q: &[[[f32; 5]; 4]], light: [f32; 2], kind: u32) {
    let Some(r) = gui.tex(tex) else { return };
    let (aw, ah) = (gfx::ATLAS[0] as f32, gfx::ATLAS[1] as f32);
    for c in q {
        let p = c.map(|v| m.transform_point3(Vec3::new(v[0], v[1], v[2])));
        let uv = c.map(|v| [(r.x as f32 + v[3] * r.w as f32) / aw, (r.y as f32 + v[4] * r.h as f32) / ah]);
        crate::home::draw::quad(&mut out.solid, p, uv, [1.0; 4], light, [3, 0, kind, 0]);
    }
}

/// ModelPumpjack.render（ticks = 1.5 × activeTicks），贴图 pumpjack_armature（190×58）。
fn pumpjack(out: &mut Verts, gui: &mut Gui, f: &str, active: f32, base: Mat4, light: [f32; 2]) {
    use std::f32::consts::FRAC_PI_2;
    // 190×58 比 64×64 的大图层大：用界面图集里的原图
    let Some(r) = gui.tex("ip/models/pumpjack_armature") else { return };
    let tr = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    let ry = |d: f32| Mat4::from_rotation_y(d.to_radians());
    let at = base
        * match f {
            "north" => ry(90.0) * tr(-6.0, 0.0, -1.0),
            "east" => tr(-5.0, 0.0, -1.0),
            "south" => ry(270.0) * tr(-5.0, 0.0, -2.0),
            "west" => ry(180.0) * tr(-6.0, 0.0, -2.0),
            _ => Mat4::IDENTITY,
        };
    let ticks = 1.5 * active;
    let arm = (15.0 * (ticks as f64 / 25.0).sin()).to_radians() as f32;
    let swingy = 2.0 * (std::f32::consts::PI / 4.0) + ticks / 25.0;
    let dist = 8.5f32;
    let (sin, cos) = swingy.sin_cos();
    let (sin2, cos2) = arm.sin_cos();
    let (x, y) = (24.0 - dist * sin, 30.0 + dist * cos);
    let (w, h) = (33.0f32, 4.0f32);
    let (tx, ty) = (56.0 + w * -cos2 - h * sin2, 48.0 + w * -sin2 + h * cos2);
    let conn = 3.0 * FRAC_PI_2 + (ty - y).atan2(tx - x);
    let (w2, h2) = (-34.0f32, -13.0f32);
    let (x2, y2) = (w2 * -cos2 - h2 * sin2, w2 * -sin2 + h2 * cos2);
    let (tx2, ty2) = (32.0f32, -32.0f32);
    let well = 3.0 * FRAC_PI_2 + (ty2 - y2).atan2(tx2 - x2);
    let long = ((tx2 - x2) * (tx2 - x2) + (ty2 - y2) * (ty2 - y2)).sqrt() > 16.0;
    let v = Vec3::new;
    let z = |r: f32| v(0.0, 0.0, r);
    let model = crate::boxes::BoxModel::build(
        [190.0, 58.0],
        vec![
            ("origin", None, Vec3::ZERO, Vec3::ZERO, vec![([0.0, 0.0], Vec3::ZERO, v(1.0, 1.0, 1.0))]),
            ("arm", Some(0), v(56.0, 48.0, 24.0), z(arm), vec![([0.0, 40.0], v(-40.0, 0.0, -4.0), v(70.0, 10.0, 8.0))]),
            ("head", Some(1), Vec3::ZERO, Vec3::ZERO, vec![([0.0, 0.0], v(30.0, -15.0, -5.0), v(12.0, 30.0, 10.0))]),
            ("barBack", Some(1), Vec3::ZERO, Vec3::ZERO, vec![([138.0, 0.0], v(-35.0, 3.0, -11.0), v(4.0, 4.0, 22.0))]),
            ("swingy", Some(0), v(24.0, 30.0, 30.0), z(swingy), vec![([44.0, 14.0], v(-4.0, -2.0, -14.0), v(8.0, 10.0, 4.0))]),
            ("swingy2", Some(4), Vec3::ZERO, Vec3::ZERO, vec![([44.0, 14.0], v(-4.0, -2.0, -2.0), v(8.0, 10.0, 4.0))]),
            ("counter", Some(4), Vec3::ZERO, Vec3::ZERO, vec![([44.0, 0.0], v(-12.0, 8.0, -14.0), v(24.0, 10.0, 4.0))]),
            ("counter2", Some(4), Vec3::ZERO, Vec3::ZERO, vec![([44.0, 0.0], v(-12.0, 8.0, -2.0), v(24.0, 10.0, 4.0))]),
            ("connector", Some(0), v(x, y, 26.0), z(conn), vec![([108.0, 0.0], v(-1.0, -1.0, -12.0), v(2.0, 24.0, 2.0))]),
            ("connector2", Some(8), Vec3::ZERO, Vec3::ZERO, vec![([100.0, 0.0], v(-1.0, -1.0, 6.0), v(2.0, 24.0, 2.0))]),
            ("wellConnector", Some(0), v(56.0 + x2, 48.0 + y2, 24.0), z(well), vec![([108.0, 0.0], v(-1.0, 0.0, -1.0), v(2.0, 30.0, 2.0))]),
            ("wellConnector2", Some(0), v(56.0 + x2, 48.0 + y2, 24.0), z(well), vec![([108.0, 0.0], v(-1.0, 0.0, -1.0), v(2.0, 16.0, 2.0))]),
        ],
    );
    let (aw, ah) = (gfx::ATLAS[0] as f32, gfx::ATLAS[1] as f32);
    let tex = ([3, 0], [r.x as f32 / aw, (r.x + r.w) as f32 / aw], [r.y as f32 / ah, (r.y + r.h) as f32 / ah]);
    model.emit(&mut out.solid, at, tex, light, &|_| None, &|n| n == "wellConnector2" && !long);
}

/// RenderUtils.renderTexturedBox（全亮）：u 取 x，v 取 y（yForV）或 z。
fn tbox(v: &mut Vec<gfx::EntityVertex>, m: &Mat4, [x0, y0, z0, x1, y1, z1]: [f32; 6], tex: [u32; 2], y_for_v: bool) {
    let (u0, u1) = (x0, x1);
    let (v0, v1) = if y_for_v { (y1, y0) } else { (z0, z1) };
    let uv = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    let faces = [
        [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
        [[x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]],
        [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
        [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
        [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
        [[x1, y1, z0], [x1, y1, z1], [x1, y0, z1], [x1, y0, z0]],
    ];
    for f in faces {
        let p = f.map(|c| m.transform_point3(Vec3::from(c)));
        crate::home::draw::quad(v, p, uv, [1.0; 4], [1.0, 1.0], [tex[0], tex[1], 3, 0]);
    }
}

/// Font.drawInBatch（带影子）：一行字，m 已经是字的一个像素。
fn label_text(out: &mut Verts, gui: &mut Gui, s: &str, m: Mat4, color: u32, light: [f32; 2]) {
    label_text_with(out, gui, s, m, color, light, true);
}

/// Font.drawInBatch（不带影子）。
pub(crate) fn label_text_flat(out: &mut Verts, gui: &mut Gui, s: &str, m: Mat4, color: u32, light: [f32; 2]) {
    label_text_with(out, gui, s, m, color, light, false);
}

fn label_text_with(out: &mut Verts, gui: &mut Gui, s: &str, m: Mat4, color: u32, light: [f32; 2], shadow: bool) {
    let mut cv = crate::gui::canvas::Canvas::new(1.0, gui.atlas.white);
    gui.text(&mut cv, s, 0.0, 0.0, color, shadow);
    let normal = m.transform_vector3(Vec3::Z).normalize_or_zero().to_array();
    for v in &cv.verts {
        out.solid.push(gfx::EntityVertex {
            pos: m.transform_point3(Vec3::new(v.pos[0], v.pos[1], 0.0)).to_array(),
            uv: [v.uv[0] / gfx::ATLAS[0] as f32, v.uv[1] / gfx::ATLAS[1] as f32],
            normal,
            color: v.color,
            light,
            info: [3, 0, 2, 0],
        });
    }
}

/// AutoWorkbenchRenderer。
fn auto_workbench(out: &mut Verts, id: BlockId, be: &BlockEntity, t: &sim::tech::Tech, base: Mat4, light: [f32; 2], far: f64) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let k = Mb::AutoWorkbench;
    let tr = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    let (mut drill, mut lift, mut press, mut lift_press) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    // (processTimer, x, y, z, angle)
    let mut shows: Vec<Option<[f32; 5]>> = Vec::new();
    for pr in &t.procs {
        let (max, _) = k.shown(pr);
        if pr.tick <= 0 || pr.tick as f32 == max {
            shows.push(None);
            continue;
        }
        let timer = pr.tick as f32 / max * 180.0;
        if timer <= 9.0 {
            shows.push(None);
            continue;
        }
        let (mut x, mut y, mut z, mut ang) = (-1.0f32, -0.34375f32, -0.9375f32, FRAC_PI_2);
        if timer <= 24.0 {
            ang = PI * 3.0 / 8.0;
            if timer <= 19.0 {
                z += 0.25 + (19.0 - timer) / 10.0 * 0.5;
                y += 0.25 + (19.0 - timer) / 10.0 * 0.21875;
            } else {
                z += (24.0 - timer) / 5.0 * 0.25;
                y += (24.0 - timer) / 5.0 * 0.25;
            }
        } else if timer <= 40.0 {
            x += (timer - 24.0) / 16.0;
        } else if timer <= 100.0 {
            x += 1.0;
            let step;
            if timer <= 60.0 {
                lift = (timer - 40.0) / 20.0 * 0.3125;
                step = 4.0 + (60.0 - timer) * 4.0;
            } else if timer <= 80.0 {
                lift = 0.3125;
                step = 4.0;
            } else {
                lift = (100.0 - timer) / 20.0 * 0.3125;
                step = 4.0 + (timer - 80.0) * 4.0;
            }
            if step > 0.0 {
                drill = timer % step / step * 2.0 * PI;
            }
            y += (lift - 0.0625).max(0.0);
        } else if timer <= 116.0 {
            x += 1.0;
            z += (timer - 100.0) / 16.0;
        } else if timer <= 132.0 {
            x += 1.0 + (timer - 116.0) / 16.0;
            z += 1.0;
        } else if timer <= 172.0 {
            x += 2.0;
            z += 1.0;
            press = if timer <= 142.0 {
                (timer - 132.0) / 10.0
            } else if timer <= 162.0 {
                1.0
            } else {
                (172.0 - timer) / 10.0
            };
            lift_press = press * 0.0625;
            y += lift_press;
        } else if timer <= 180.0 {
            x += 2.0 + (timer - 172.0) / 16.0;
            z += 1.0;
        }
        shows.push(Some([timer, x, y, z, ang]));
    }
    let f = reg().get(id, "facing").unwrap_or("north");
    let mut m = base * mirror_m(id);
    if reg().get(id, "mirrored") == Some("true") {
        m = m * if matches!(f, "north" | "south") { tr(-1.0, 0.0, 0.0) } else { tr(0.0, 0.0, -1.0) };
    }
    m = m * rot_facing(f) * tr(0.5, 0.5, 0.5);
    let part = |out: &mut Verts, g: &str, m: Mat4| draw(out, &format!("ie/dyn/auto_workbench_animated_{g}"), &(m * tr(-0.5, -0.5, -0.5)), light);
    if be.items.first().copied().flatten().is_some() {
        part(out, "blueprint", m);
    }
    part(out, "lift", m * tr(0.0, lift, 0.0));
    part(out, "drill", m * tr(0.0, 0.0, -0.9375) * Mat4::from_rotation_y(drill));
    part(out, "press", m * tr(0.0, -0.21875, -0.59375) * Mat4::from_rotation_x(press * FRAC_PI_2));
    part(out, "pressLift", m * tr(0.0, lift_press, 0.0));
    let scale = Mat4::from_scale(Vec3::new(0.3125, 0.3125, 0.5));
    for (pr, d) in t.procs.iter().zip(shows) {
        let Some(d) = d else { continue };
        let list = k.shown(pr).1;
        if list.is_empty() {
            continue;
        }
        if list.len() < 2 {
            item(out, list[0], m * tr(d[1], d[2], d[3]) * Mat4::from_rotation_x(d[4]) * scale, light);
            continue;
        }
        let size = list.len();
        let lines = (size as f32 / 2.0).ceil() as usize;
        let spacer = (lines - 1) as f32 * 0.234375;
        for (n, s) in list.iter().enumerate() {
            let ox = (if size > 2 { -0.3125 } else { 0.0 }) + (lines - n / 2) as f32 * 0.0625 + (n % 2) as f32 * 0.3125;
            let oz = -spacer / 2.0 + (n / 2) as f32 * 0.234375;
            let (lx, mut ly, mut lz) = (d[1] + ox, d[2], d[3] + oz);
            let sub = d[0] - (n / 2 * 4) as f32;
            let mut la = d[4];
            if sub <= 24.0 {
                la = 67.5;
                if sub <= 19.0 {
                    lz = -0.75 + (19.0 - sub) / 10.0 * 0.5;
                    ly = -0.09375 + (19.0 - sub) / 10.0 * 0.21875;
                } else {
                    lz = -1.0 + (oz - (24.0 - sub) / 5.0 * oz);
                    ly = -0.34375 + (24.0 - sub) / 5.0 * 0.25;
                }
            }
            // 原版这里一律 Math.toRadians(localAngle)（不在开头那段时 localAngle 已经是弧度，照抄）
            item(out, *s, m * tr(lx, ly, lz) * Mat4::from_rotation_x(la.to_radians()) * scale, light);
        }
    }
    // 选中的配方的线稿（离主方块中心 1000 以内，平方）
    if far < 1000.0
        && let Some(cat) = be.items.first().copied().flatten().as_ref().and_then(sim::tech::workbench::category)
        && let Some(&r) = sim::tech::workbench::recipes(cat).get(usize::try_from(t.v[1] - 1).unwrap_or(usize::MAX))
        && let Some(lines) = crate::bplines::get(sim::tech::workbench::BLUEPRINT[r].out.name())
    {
        let s = 0.5 / lines.scale;
        let lm = m * tr(-0.195, 0.125, 0.97) * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_4) * Mat4::from_scale(Vec3::new(s, -s, s)) * tr(0.5, 0.5, 0.5);
        lines.draw(&mut out.solid, &lm, light);
    }
}

/// ModWorkbenchRenderer：主格上放着蓝图 → 这类配方的线稿（离 120 以内）；放着别的东西 → 平躺着画它；不然画摆着的料。
fn desk(out: &mut Verts, id: BlockId, be: &BlockEntity, base: Mat4, light: [f32; 2], far: f64) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let tr = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    let angle = match reg().get(id, "facing") {
        Some("north") => 0.0,
        Some("west") => FRAC_PI_2,
        Some("east") => -FRAC_PI_2,
        _ => PI,
    };
    let t = base * tr(0.5, 0.5, 0.5) * Mat4::from_rotation_y(angle);
    let flat = Mat4::from_rotation_y(PI) * Mat4::from_rotation_x(FRAC_PI_2);
    let mut ingredients = true;
    if let Some(s) = be.items.first().copied().flatten() {
        if s.name() == "blueprint" {
            if far < 120.0
                && let Some(cat) = sim::tech::workbench::category(&s)
            {
                let rs = sim::tech::workbench::recipes(cat);
                desk_lines(out, &rs, t, light);
            }
        } else {
            ingredients = false;
            item(out, s, t * tr(0.0, 0.5625, 0.0) * flat * tr(-0.875, 0.0, 0.0) * Mat4::from_scale(Vec3::splat(0.75)), light);
        }
    }
    if ingredients {
        for i in 1..sim::tech::workbench::INPUTS.min(be.items.len()) {
            let Some(s) = be.items[i] else { continue };
            let (dx, dz) = if i < 5 { (-0.5 + if i == 2 { -0.0625 } else if i == 4 { 0.03215 } else { 0.0 }, i as f32 * 0.25 - 0.625) } else { (-1.25, -0.125 + (i - 5) as f32 * -0.25) };
            item(out, s, t * flat * tr(dx, dz, -0.515) * Mat4::from_scale(Vec3::splat(0.25)), light);
        }
    }
}

/// ClientEventHandler.onRenderItemFrame：展示框里的蓝图画成底图 + 第 (转角 % 配方数) 个配方的线稿（离 1000 以内，平方），不画物品本身。
/// m = 框的朝向、往外推 0.4375 之后（还没按转角转）。画了返回 true。
pub fn frame_blueprint(out: &mut Verts, s: sim::item::Stack, rot: u8, m: Mat4, light: [f32; 2], far: f64) -> bool {
    if s.name() != "blueprint" || far >= 1000.0 {
        return false;
    }
    let Some(cat) = sim::tech::workbench::category(&s) else { return false };
    let rs = sim::tech::workbench::recipes(cat);
    if rs.is_empty() {
        return false;
    }
    let Some(lines) = crate::bplines::get(sim::tech::workbench::BLUEPRINT[rs[rot as usize % rs.len()]].out.name()) else { return false };
    let tr = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    // 原版事件里的姿势已经按转角转过，IE 又转回去：净效果不转
    let m = m * tr(-0.5, 0.5, -0.001);
    if let Some(tex) = sprite("ie/models/blueprint_frame") {
        rect(&mut out.solid, &m, [0.125, -0.875, 0.75, 0.75], [1.0, 0.0, 1.0, 0.0], [1.0; 4], tex);
    }
    let k = 0.0375 / (lines.scale / 16.0);
    lines.draw(&mut out.solid, &(m * tr(0.796875, -0.25, -0.002) * Mat4::from_scale(Vec3::new(-k, -k, k))), light);
    true
}

/// SeismicResultRenderer：展示框里的勘测图（65×65 灰度、两个方向都翻，再盖一层网格）。
pub fn frame_survey(out: &mut Verts, gui: &mut Gui, s: sim::item::Stack, rot: u8, m: Mat4, light: [f32; 2], far: f64) -> bool {
    if s.name() != "survey_result" || far >= 1000.0 * 1000.0 {
        return false;
    }
    let Some(sim::tech::ItemData::Survey(sim::tech::reservoir::Survey::Scan { data, .. })) = sim::tech::item_data(s.tag) else { return false };
    const N: usize = 65;
    if data.len() != N * N {
        return false;
    }
    // 事件里的姿势已经按转角转过 45°×rot，IP 又转 180 + 45°×rot
    let m = m * Mat4::from_rotation_z((180.0 + rot as f32 * 45.0).to_radians()) * Mat4::from_translation(Vec3::new(-0.5, -0.5, -0.00625)) * Mat4::from_scale(Vec3::new(1.0 / N as f32, 1.0 / N as f32, 1.0));
    // 一行里颜色一样的连成一条
    for j in 0..N {
        let mut i = 0;
        while i < N {
            let b = data[(N - 1 - j) * N + (N - 1 - i)];
            let mut e = i + 1;
            while e < N && data[(N - 1 - j) * N + (N - 1 - e)] == b {
                e += 1;
            }
            let c = b as f32 / 255.0;
            let (x0, x1, y0, y1) = (i as f32, e as f32, j as f32, j as f32 + 1.0);
            let q = [(x0, y0), (x0, y1), (x1, y1), (x1, y0)].map(|(x, y)| m.transform_point3(Vec3::new(x, y, 0.0)));
            crate::home::draw::quad(&mut out.solid, q, [[0.0; 2]; 4], [c, c, c, 1.0], light, [4, 0, 1, 0]);
            i = e;
        }
    }
    // 网格（65×65 原图，在界面图集里）
    if let Some(r) = gui.tex("ip/gui/seismicsurvey_overlay") {
        let n = N as f32;
        let (aw, ah) = (gfx::ATLAS[0] as f32, gfx::ATLAS[1] as f32);
        let (u0, u1, v0, v1) = (r.x as f32 / aw, (r.x + r.w) as f32 / aw, r.y as f32 / ah, (r.y + r.h) as f32 / ah);
        let mo = m * Mat4::from_translation(Vec3::new(0.0, 0.0, -0.002));
        let q = [(0.0, 0.0), (0.0, n), (n, n), (n, 0.0)].map(|(x, y)| mo.transform_point3(Vec3::new(x, y, 0.0)));
        crate::home::draw::quad(&mut out.solid, q, [[u0, v0], [u0, v1], [u1, v1], [u1, v0]], [1.0; 4], light, [3, 0, 1, 0]);
    }
    true
}

/// ModWorkbenchRenderer.buildVBO：最多 9 个配方排两行。
fn desk_lines(out: &mut Verts, rs: &[usize], t: Mat4, light: [f32; 2]) {
    let tr = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    let n = rs.len().min(9);
    let per_row = if n > 6 { n - 3 } else if n > 4 { n - 2 } else if n == 1 { 2 } else if n == 2 { 3 } else { n };
    let scale = if n > 4 { 0.009375f32 } else { 0.012 };
    let m = t * tr(0.0, 0.502, 0.0) * Mat4::from_rotation_y(-std::f32::consts::PI / 8.0) * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)
        * tr(0.39, if n > 4 { 0.72 } else { 0.78 }, 0.0) * Mat4::from_scale(Vec3::new(scale, -scale, scale));
    let mut rendered = 0usize;
    for i in 0..n {
        let r = rs[i % rs.len()];
        let Some(lines) = crate::bplines::get(sim::tech::workbench::BLUEPRINT[r].out.name()) else { continue };
        let (dx, dy) = if rendered < per_row {
            (0.93725 / scale - per_row as f32 * 16.6 + rendered as f32 * 16.6, 0.0)
        } else {
            (0.70375 / scale - (rendered % per_row) as f32 * 16.6, -0.15625)
        };
        let k = 1.0 / (lines.scale / 16.0);
        lines.draw(&mut out.solid, &(m * tr(dx, dy / scale, 0.0) * Mat4::from_scale(Vec3::splat(k))), light);
        rendered += 1;
    }
}

/// 方块顶面的贴图层（ModelUtils.getSideTexture(state, UP)）。
fn top_layer(id: BlockId) -> Option<u32> {
    let v = visuals();
    match v.look(id) {
        world::visual::Look::Cube(c) => v.materials.get(c.list.first()?.1[2] as usize).map(|m| m.base).filter(|&b| b != u32::MAX),
        world::visual::Look::Parts { parts, .. } => parts
            .iter()
            .flat_map(|p| &v.models[p.list[0].1 as usize])
            .map(|e| &v.quads[e.quad as usize])
            .filter(|q| {
                let s = |a: usize, b: usize| Vec3::from(q.pos[a]) - Vec3::from(q.pos[b]);
                s(1, 0).cross(s(2, 0)).normalize_or_zero().y > 0.9
            })
            .max_by(|a, b| a.pos[0][1].total_cmp(&b.pos[0][1]))
            .map(|q| q.layer),
        _ => None,
    }
}

fn cloche(out: &mut Verts, be: &BlockEntity, base: Mat4, light: [f32; 2]) {
    use sim::tech::cloche::{self as c, Render};
    let soil = be.items.first().copied().flatten();
    let seed = be.items.get(1).copied().flatten();
    // 土：泥土类（ClocheRecipe.soilTextureList）用湿耕地，别的用土那个方块的顶面；没放土 = 模型自己的防腐木
    if let Some(look) = alt("ie/dyn/cloche_soil") {
        let layer = soil.and_then(|s| {
            let n = sim::item::name(s.id);
            if matches!(n, "dirt" | "coarse_dirt" | "grass_block" | "dirt_path") {
                return reg().default_of("farmland").map(|f| reg().with(f, "moisture", "7")).and_then(top_layer);
            }
            (s.id < world::blocks::ITEM_BASE).then_some(s.id).and_then(top_layer)
        });
        match layer {
            Some(layer) => {
                let list: Vec<world::visual::Quad> = blockitem::quads(look).map(|q| world::visual::Quad { layer, ..*q }).collect();
                blockitem::emit_list(out, &list, &base, light);
            }
            None => blockitem::emit(out, look, &base, &Mat4::IDENTITY, light, false),
        }
    }
    // 作物：tile.cachedRecipe（要有水）
    let Some(t) = be.tech.as_ref() else { return };
    let fs = t.tanks.first().copied().unwrap_or_default();
    let Some(r) = c::find(seed, soil, sim::tech::fluid::Fs { fluid: fs.fluid, amount: fs.amount, press: false }) else { return };
    let g = (c::growth(&t.v) / r.time as f32).clamp(0.0, 1.0);
    let scale = match r.render {
        Render::Crop(_) => 0.875,
        Render::DoubleCrop(..) | Render::Stacking(_) => 0.6875,
        Render::Generic(_) | Render::DoubleFlower(_) => 0.75,
        Render::Chorus => 0.5,
        Render::Stem { .. } => 1.0,
    };
    let m = base * Mat4::from_translation(Vec3::new((1.0 - scale) / 2.0, 1.0625, (1.0 - scale) / 2.0)) * Mat4::from_scale(Vec3::splat(scale));
    let tr = |x: f32, y: f32, z: f32| Mat4::from_translation(Vec3::new(x, y, z));
    let sc = |k: f32| Mat4::from_scale(Vec3::splat(k));
    // getCropAge：叫 age 的整数属性，最大值
    let aged = |b: BlockId, g: f32| {
        let p = reg().block(b).props.iter().find(|p| p.name == "age");
        let max = p.map_or(0, |p| p.values.iter().filter_map(|v| v.parse::<i32>().ok()).max().unwrap_or(0));
        let age = ((max as f32 * g).round() as i32).min(max);
        (if p.is_some() { reg().with(b, "age", &age.to_string()) } else { b }, age)
    };
    let mut list: Vec<(BlockId, Mat4)> = Vec::new();
    match r.render {
        Render::Crop(b) => list.push((aged(b, g).0, Mat4::IDENTITY)),
        Render::DoubleCrop(b, doubling) => {
            let (s, age) = aged(b, g);
            list.push((s, Mat4::IDENTITY));
            if age >= doubling {
                list.push((reg().with(s, "half", "upper"), tr(0.0, 1.0, 0.0)));
            }
        }
        Render::Stacking(b) => list.extend([(b, tr(0.0, g - 1.0, 0.0)), (b, tr(0.0, g, 0.0))]),
        Render::Generic(b) => list.push((b, tr(0.5 - g / 2.0, 0.0, 0.5 - g / 2.0) * sc(g))),
        Render::DoubleFlower(b) => list.extend([(b, tr(0.5 - g / 2.0, 0.0, 0.5 - g / 2.0) * sc(g)), (reg().with(b, "half", "upper"), tr(0.5 - g / 2.0, g, 0.5 - g / 2.0) * sc(g))]),
        Render::Stem { crop, stem, attached } => {
            let at = tr(0.0, 0.0625, 0.25);
            if g < 0.375 {
                let age = (7.0 * g / 0.375).round() as i32;
                list.push((reg().with(stem, "age", &age.to_string()), at));
            } else {
                let k = (g - 0.375) / 0.625 * 0.3125;
                list.extend([(attached, at), (crop, tr(0.5 - k / 2.0, 0.5625 - k, 0.25 - k / 2.0) * sc(k))]);
            }
        }
        Render::Chorus => {
            let g = g * 2.0;
            if let (Some(plant), Some(flower)) = (reg().default_of("chorus_plant"), reg().default_of("chorus_flower")) {
                let stem = reg().with_bool(reg().with_bool(plant, "down", true), "up", true);
                list.extend([(stem, tr(0.0, g - 2.0, 0.0)), (stem, tr(0.0, g - 1.0, 0.0)), (flower, tr(0.0, g, 0.0))]);
            }
        }
    }
    for (b, t) in list {
        crate::live::block_with(out, b, IVec3::ZERO, m * t, light, 0.0, |_| None);
    }
}
