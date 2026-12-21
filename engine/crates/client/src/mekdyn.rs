//! 通用机械按方块实体画的部分：传输管按连接拼（TransmitterBakedModel）、能量立方各面和核心（EnergyCubeBakedModel、
//! RenderEnergyCube）、流体储罐里的液体（RenderFluidTank）、物流管道里走着的东西（RenderLogisticalTransporter）。

use std::sync::OnceLock;
use std::time::Instant;

use glam::{IVec3, Mat4, Quat, Vec3};
use sim::level::BlockEntity;
use sim::tech::mek::{self, Kind, Trans};
use world::BlockId;
use world::blocks::reg;
use world::visual::visuals;

use crate::blockitem::{self, Verts};
use crate::gui::Gui;

static START: OnceLock<Instant> = OnceLock::new();

/// 客户端的刻（带小数），转动用。
fn ticks() -> f32 {
    START.get_or_init(Instant::now).elapsed().as_secs_f32() * 20.0
}

fn alt(name: &str) -> Option<&'static world::visual::ItemLook> {
    world::tech::model_alt(name).and_then(|a| visuals().alts.get(a))
}

/// 方块状态 facing 的模型转动（variant x / y：上 x=-90、下 x=90、南 y=180、东 y=90、西 y=270；先 x 后 y）。
fn facing6(id: BlockId) -> Mat4 {
    let (x, y) = match reg().get(id, "facing") {
        Some("up") => (-90.0f32, 0.0f32),
        Some("down") => (90.0, 0.0),
        Some("south") => (0.0, 180.0),
        Some("east") => (0.0, 90.0),
        Some("west") => (0.0, 270.0),
        _ => (0.0, 0.0),
    };
    Mat4::from_translation(Vec3::splat(0.5)) * Mat4::from_rotation_y((-y).to_radians()) * Mat4::from_rotation_x((-x).to_radians()) * Mat4::from_translation(Vec3::splat(-0.5))
}

#[allow(clippy::too_many_arguments)]
pub fn emit(out: &mut Verts, gui: &mut Gui, p: IVec3, id: BlockId, be: &BlockEntity, base: Mat4, light: [f32; 2], pt: f32) {
    let Some(k) = mek::kind(id) else { return };
    let m = be.tech.as_ref().and_then(|t| t.mek.as_deref());
    match k {
        Kind::Cable(_) | Kind::Pipe(_) => {
            let name = reg().block(id).name;
            for (d, g) in transmitter_groups(m) {
                if let Some(look) = alt(&format!("mek/dyn/{name}_{d}{g}")) {
                    blockitem::emit(out, look, &base, &Mat4::IDENTITY, light, false);
                }
            }
        }
        k if mek::logistic::is_transporter(k) => transporter(out, gui, p, id, k, be, m, base, light, pt),
        Kind::Cube(t) => energy_cube(out, id, k, t, m, base, light),
        Kind::FluidTank(t) => fluid_tank(out, be, m, t, base, light),
        _ => {}
    }
}

/// 传输管六个面各画哪一组：(面名, 组后缀)。没存过连接的当六面都没连。
fn transmitter_groups(m: Option<&mek::Mek>) -> [(&'static str, &'static str); 6] {
    const NAMES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
    let v = m.filter(|m| m.n.len() > 6).map_or(0xFFF, |m| m.n[6]);
    let c = |d: usize| (v >> (2 * d)) & 3;
    let has = |d: usize| c(d) != mek::net::NONE;
    use sim::place::{DOWN, E, N, S, UP, W};
    std::array::from_fn(|d| {
        let g = match c(d) {
            0 => "NORMAL",
            1 => "PUSH",
            2 => "PULL",
            _ => {
                // TransmitterModelConfiguration.getIconStatus：只有一个轴上两头都连着、另一个轴都没连时换侧面贴图
                let (a, b, cc, dd) = match d {
                    DOWN | UP => (N, S, E, W),
                    N | S => (UP, DOWN, E, W),
                    _ => (UP, DOWN, N, S),
                };
                let (ha, hb, hc, hd) = (has(a), has(b), has(cc), has(dd));
                if (ha || hb) != (hc || hd) && ha && hb {
                    "NONE_s"
                } else if (ha || hb) != (hc || hd) && hc && hd {
                    "NONE_r"
                } else {
                    "NONE"
                }
            }
        };
        (NAMES[d], g)
    })
}

/// BaseTier 的颜色。
fn tier_rgb(t: mek::Tier) -> [u8; 3] {
    match t {
        mek::Tier::Basic => [95, 255, 184],
        mek::Tier::Advanced => [255, 128, 106],
        mek::Tier::Elite => [75, 248, 255],
        mek::Tier::Ultimate => [247, 135, 255],
        mek::Tier::Creative => [88, 88, 88],
    }
}

/// 能量立方：各面灯 / 接口（TileEntityEnergyCube.getModelData：能出 = 亮，只能进 = 接口不亮，别的只有灯），
/// 电不是空的时候中间转着一个半透明的核心（RenderEnergyCube）。
fn energy_cube(out: &mut Verts, id: BlockId, k: Kind, t: mek::Tier, m: Option<&mek::Mek>, base: Mat4, light: [f32; 2]) {
    const RELS: [&str; 6] = ["front", "left", "right", "back", "top", "bottom"];
    let cfg = m.and_then(|m| m.cfg(Trans::Energy)).cloned().unwrap_or_else(|| mek::default_cfg(k, Trans::Energy));
    let fm = base * facing6(id);
    let full = [1.0, 1.0];
    for (r, name) in RELS.iter().enumerate() {
        let info = mek::slot_info(k, Trans::Energy, cfg.sides[r]);
        let (lit, port) = match info {
            Some(i) if i.output => (true, true),
            Some(i) if i.input => (false, true),
            _ => (false, false),
        };
        let draw = |out: &mut Verts, suf: &str, l: [f32; 2]| {
            if let Some(look) = alt(&format!("mek/dyn/cube_{name}{suf}")) {
                blockitem::emit(out, look, &fm, &Mat4::IDENTITY, l, false);
            }
        };
        if lit {
            draw(out, "LEDs_lit", full);
            draw(out, "Port", light);
            draw(out, "PortLED", full);
        } else {
            draw(out, "LEDs", light);
            if port {
                draw(out, "Port", light);
                draw(out, "PortLED", light);
            }
        }
    }
    // 核心
    let energy = m.map_or(0, |m| m.energy);
    let max = mek::storage::CUBE[t.i()].0;
    let scale = if t == mek::Tier::Creative { if energy > 0 { 1.0 } else { 0.0 } } else { (energy as f64 / max as f64).clamp(0.0, 1.0) as f32 };
    if scale <= 0.0 {
        return;
    }
    let Some(look) = alt("mek/dyn/energy_core") else { return };
    let tk = ticks();
    let st = 4.0 * tk;
    let core_axis = Vec3::new(0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
    let cm = base
        * Mat4::from_translation(Vec3::splat(0.5))
        * Mat4::from_scale(Vec3::splat(0.4))
        * Mat4::from_translation(Vec3::new(0.0, ((3.0 * tk).to_radians().sin()) / 7.0, 0.0))
        * Mat4::from_rotation_y(st.to_radians())
        * Mat4::from_quat(Quat::from_axis_angle(core_axis, (36.0 + st).to_radians()))
        * Mat4::from_translation(Vec3::splat(-0.5));
    let [r, g, b] = tier_rgb(t);
    blockitem::emit_glow(out, look, &cm, [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, scale]);
}

/// 流体储罐：中间一块液体（0.135..0.865，高 0.12375..0.124+0.75225×几成，1400 级），从上面灌进来时中间一道流下来的。
fn fluid_tank(out: &mut Verts, be: &BlockEntity, m: Option<&mek::Mek>, t: mek::Tier, base: Mat4, light: [f32; 2]) {
    const STAGES: f32 = 1400.0;
    let cap = mek::storage::FLUID_TANK[t.i()].0 as f32;
    let tank = be.tech.as_ref().and_then(|x| x.tanks.first().copied()).filter(|x| x.fluid != 0 && x.amount > 0);
    let mut scale = 0.0;
    if let Some(fs) = tank {
        scale = (fs.amount as f32 / cap).min(1.0);
        let gas = sim::tech::fluid::gaseous(fs.fluid);
        // ModelRenderer.getStage：气体一直是满的
        let stage = if gas { STAGES - 1.0 } else { (scale * (STAGES - 1.0)).round().max(1.0) };
        let alpha = if gas { (scale + 0.2).min(1.0) } else { 1.0 };
        let top = 0.124 + 0.75225 * (stage / STAGES);
        let l = glow(fs.fluid, light);
        fluid_box(out, &base, fs.fluid, false, [0.135, 0.12375, 0.135], [0.865, top, 0.865], [false, true, true, true, true, true], alpha, l);
    }
    // 阀门：上面灌进来的那种液体（MekanismUtils.lighterThanAirGas 的不画）
    if let Some(m) = m
        && m.n(0) > 0
    {
        let f = m.n(1) as u16;
        if f != 0 && !sim::tech::fluid::gaseous(f) {
            let stage = (scale * (STAGES - 1.0)).floor().min(STAGES - 1.0);
            let y0 = 0.12375 + 0.7525 * (stage / STAGES);
            fluid_box(out, &base, f, true, [0.3225, y0, 0.3225], [0.6775, 0.87625, 0.6775], [false, false, true, true, true, true], 1.0, glow(f, light));
        }
    }
}

/// MekanismRenderer.calculateGlowLight：液体自己发光的按它的亮度。
fn glow(f: u16, light: [f32; 2]) -> [f32; 2] {
    let b = if sim::tech::fluid::fluid_name(f) == "minecraft:lava" { 1.0 } else { 0.0 };
    [light[0], light[1].max(b)]
}

/// Model3D：一个盒子画液体（各面贴图坐标按盒子在方块里的范围取），sides = 下、上、北、南、西、东。
#[allow(clippy::too_many_arguments)]
fn fluid_box(out: &mut Verts, m: &Mat4, f: u16, flowing: bool, a: [f32; 3], b: [f32; 3], sides: [bool; 6], alpha: f32, light: [f32; 2]) {
    let (still, c) = crate::home::ie::fluid_tex(f);
    let name = match flowing {
        true if still.ends_with("_still") => still.replace("_still", "_flow"),
        true => format!("{still}_flow"),
        false => still.clone(),
    };
    let tex = sprite(&name).or_else(|| sprite(&still));
    let Some(tex) = tex else { return };
    let color = [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, alpha];
    let [x0, y0, z0] = a;
    let [x1, y1, z1] = b;
    // (四个点, 四个 uv)
    let faces: [([[f32; 3]; 4], [[f32; 2]; 4]); 6] = [
        ([[x0, y0, z1], [x0, y0, z0], [x1, y0, z0], [x1, y0, z1]], [[x0, z1], [x0, z0], [x1, z0], [x1, z1]]),
        ([[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]], [[x0, z0], [x0, z1], [x1, z1], [x1, z0]]),
        ([[x1, y1, z0], [x1, y0, z0], [x0, y0, z0], [x0, y1, z0]], [[1.0 - x1, 1.0 - y1], [1.0 - x1, 1.0 - y0], [1.0 - x0, 1.0 - y0], [1.0 - x0, 1.0 - y1]]),
        ([[x0, y1, z1], [x0, y0, z1], [x1, y0, z1], [x1, y1, z1]], [[x0, 1.0 - y1], [x0, 1.0 - y0], [x1, 1.0 - y0], [x1, 1.0 - y1]]),
        ([[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]], [[z0, 1.0 - y1], [z0, 1.0 - y0], [z1, 1.0 - y0], [z1, 1.0 - y1]]),
        ([[x1, y1, z1], [x1, y0, z1], [x1, y0, z0], [x1, y1, z0]], [[1.0 - z1, 1.0 - y1], [1.0 - z1, 1.0 - y0], [1.0 - z0, 1.0 - y0], [1.0 - z0, 1.0 - y1]]),
    ];
    // 动画贴图只取第一帧那一格（竖条按宽切）
    for (i, (pts, uv)) in faces.iter().enumerate() {
        if !sides[i] {
            continue;
        }
        let p = pts.map(|q| m.transform_point3(Vec3::from(q)));
        crate::home::draw::quad(&mut out.glass, p, *uv, color, light, [tex[0], tex[1], 3, 0]);
    }
}

fn sprite(name: &str) -> Option<[u32; 2]> {
    crate::entities::SPRITES.get().and_then(|s| s.get(name)).map(|&(layer, _)| blockitem::tex_info(layer))
}

/// EnumColor 的 RGB（序号 = 原版 ordinal；物流管道、分类机的颜色存的是序号 + 1）。
pub const ENUM_RGB: [u32; 18] = [
    0x404040, 0x366BD0, 0x59C15F, 0x00F3D0, 0xC9071F, 0xA460D9, 0xFFA160, 0xCFCFCF, 0x7A7A7A, 0x559EFF, 0x75FF89, 0x30FFF9, 0xFF383C, 0xD55ECB, 0xFFDD4F, 0xFFFFFF, 0xA17649, 0xFFBCC4,
];

/// 物流管道：按连接拼的管子（染了色再套一层染色的玻璃），里面走着的东西（RenderLogisticalTransporter：
/// 位置 = (0.5, 0.25, 0.5) + 走的方向 × (进度 / 100 − 0.5)，按掉落物缩到 0.75 画；有颜色的再套一个染色的小盒子）。
#[allow(clippy::too_many_arguments)]
fn transporter(out: &mut Verts, gui: &mut Gui, p: IVec3, id: BlockId, k: Kind, be: &BlockEntity, m: Option<&mek::Mek>, base: Mat4, light: [f32; 2], pt: f32) {
    let name = reg().block(id).name;
    let color = m.map_or(0, |m| m.n(mek::logistic::N_COLOR)) as usize;
    for (d, g) in transmitter_groups(m) {
        if let Some(look) = alt(&format!("mek/dyn/{name}_{d}{g}")) {
            blockitem::emit(out, look, &base, &Mat4::IDENTITY, light, false);
        }
        if color > 0
            && let Some(look) = alt(&format!("mek/dyn/{name}_{d}{g}_glass"))
        {
            blockitem::emit_tinted(out, look, &base, light, ENUM_RGB[(color - 1).min(17)]);
        }
    }
    let Some(m) = m else { return };
    let speed = match k {
        Kind::Transporter(t) => mek::logistic::SPEED[t.i().min(3)],
        _ => mek::logistic::SPEED[0],
    } as f32;
    let mut seen: Vec<(i32, BlockId, u32, u8)> = Vec::new();
    let tex = gui.tex("mek/render/transporter_box").map(|r| {
        let (aw, ah) = (gfx::ATLAS[0] as f32, gfx::ATLAS[1] as f32);
        ([3u32, 0u32], [r.x as f32 / aw, (r.x + r.w) as f32 / aw], [r.y as f32 / ah, (r.y + r.h) as f32 / ah])
    });
    for (i, t) in m.transit.iter().enumerate() {
        let Some(s) = be.items.get(i).copied().flatten() else { continue };
        // getReducedTransit：同一进度、同一东西、同一颜色的只画一个
        let key = (t.progress, s.id, s.tag, t.color);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let dir = sim::place::vec(t.side(p)).as_vec3();
        let prog = (t.progress as f32 + pt * speed) / 100.0 - 0.5;
        let at = Vec3::new(0.5, 0.25, 0.5) + dir * prog;
        let origin = base * Mat4::from_translation(at) * Mat4::from_scale(Vec3::splat(0.75));
        // 原版每次画都把同一个掉落物实体的年龄设成 0：不上下浮动、不转
        crate::entities::emit_item(out, s, origin, 0.1, 0.0, light);
        if t.color > 0
            && let Some(tex) = tex
        {
            let start = out.solid.len();
            transporter_box().emit(&mut out.solid, base * Mat4::from_translation(at), tex, [1.0, 0.0], &|_| None, &|_| false);
            let c = ENUM_RGB[(t.color as usize - 1).min(17)];
            let rgba = [((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0];
            for v in &mut out.solid[start..] {
                v.color = rgba;
            }
        }
    }
}

/// ModelTransporterBox（64×64）：7×7×7 的盒子，原点在底面中心。
fn transporter_box() -> &'static crate::boxes::BoxModel {
    static M: OnceLock<crate::boxes::BoxModel> = OnceLock::new();
    M.get_or_init(|| crate::boxes::BoxModel::build([64.0, 64.0], vec![("box", None, Vec3::new(-3.5, 0.0, -3.5), Vec3::ZERO, vec![([0.0, 0.0], Vec3::ZERO, Vec3::new(7.0, 7.0, 7.0))])]))
}
