//! 沉浸工程指着方块时屏幕中下方的说明（BlockOverlayUtils.renderBlockOverlays + IBlockOverlayText / MBOverlayText），
//! 和拿着电压表时的读数（ItemOverlayUtils.renderVoltmeterOverlay）。

use glam::IVec3;
use sim::item::Stack;
use sim::level::Level;
use sim::tech::{ItemData, Rs, Tk, item_data, tk};
use world::BlockId;
use world::blocks::reg;

use crate::gui::Gui;
use crate::gui::canvas::Canvas;

const WHITE: u32 = 0xFFFF_FFFF;

/// 一行 = 若干段（文字、颜色）；第一个数 = 行首空出的宽度（SpacerComponent）。
pub type Line = (f32, Vec<(String, u32)>);

fn plain(s: String) -> Line {
    (0.0, vec![(s, WHITE)])
}

/// 电压表读到的（getEnergyStored / getMaxEnergyStored，红石）。
pub struct Volt {
    pub energy: Option<(i64, i64)>,
    pub redstone: Option<Result<u8, Vec<(usize, u8)>>>,
}

fn dye_name(g: &Gui, c: usize) -> String {
    g.tr(&format!("color.minecraft.{}", sim::uses::DYES[c.min(15)]))
}

/// Lib.getRedstoneColorComponent：“█ ”染成频道色（黑色换成 0x2D2C38）+ 颜色名。
fn channel(g: &Gui, c: usize) -> Vec<(String, u32)> {
    let c = c.min(15);
    let rgb = if c == 15 { 0x2D_2C38 } else { crate::home::ie::DYE_RGB[c] };
    vec![("\u{2588} ".into(), 0xFF00_0000 | rgb), (dye_name(g, c), WHITE)]
}

/// ConnectorRedstoneBlockEntity.getChannelComponent。
fn channel_line(g: &Gui, sub: &str, c: usize) -> Line {
    let mut v = vec![(format!("{} ", g.tr(&format!("gui.immersiveengineering.config.redstone_color{sub}"))), WHITE)];
    v.extend(channel(g, c));
    (0.0, v)
}

fn io_name(v: &str) -> &'static str {
    match v {
        "in" => "input",
        "out" => "output",
        _ => "none",
    }
}

/// TextUtils.sideConfigWithOpposite。
fn sides(g: &Gui, base: &str, here: &str, there: &str) -> Vec<Line> {
    vec![
        plain(format!("{}: {}", g.tr("desc.immersiveengineering.info.blockSide.facing"), g.tr(&format!("{base}{}", io_name(here))))),
        plain(format!("{}: {}", g.tr("desc.immersiveengineering.info.blockSide.opposite"), g.tr(&format!("{base}{}", io_name(there))))),
    ]
}

/// TextUtils.formatFluidStack。
fn fluid_line(g: &mut Gui, t: Option<&sim::tech::fluid::Tank>) -> Line {
    match t.filter(|t| !t.is_empty()) {
        Some(t) => plain(format!("{}: {}mB", crate::home::ie::fluid_title(g, t.fluid), t.amount)),
        None => plain(g.tr("gui.immersiveengineering.empty")),
    }
}

/// Utils.isFluidRelatedItemStack：能装液体的物品。
fn fluid_item(s: Option<Stack>) -> bool {
    s.is_some_and(|s| s.name() == "bucket" || s.name() == "oil_can" || sim::tech::fluid::bucket_fluid(s.id).is_some())
}

/// RedstoneTimerBlockEntity.getTimeFormatted。
fn time(g: &Gui, ticks: i32) -> String {
    if ticks < 20 {
        g.fill("desc.immersiveengineering.info.ticks", &[&ticks.to_string()])
    } else {
        g.fill("desc.immersiveengineering.info.seconds", &[&format!("{:.2}", ticks as f64 / 20.0)])
    }
}

/// 指着的方块的说明。`face` = 点中的面，`hit` = 点中的位置（相对方块）。
pub fn block_lines(g: &mut Gui, lv: &Level, p: IVec3, id: BlockId, face: usize, hit: glam::DVec3, held: Option<Stack>) -> Vec<Line> {
    let name = held.map_or("", |s| s.name());
    let (hammer, screwdriver) = (name == "hammer", name == "screwdriver");
    let be = lv.entities.get(&p);
    let v = be.and_then(|b| b.tech.as_ref()).map_or([0; 8], |t| t.v);
    let prop = |k: &str| reg().get(id, k).unwrap_or("none");
    let dir = |d: usize| world::blocks::DIR_NAMES[d];
    let opp = world::blocks::opposite(face);
    match tk(id) {
        // CagelampBlock / LanternBlock：螺丝刀看亮度
        Tk::Lantern | Tk::Cagelamp if screwdriver => vec![plain(g.fill("chat.immersiveengineering.info.light_level", &[prop("int_16")]))],
        Tk::Capacitor { .. } if hammer => sides(g, "desc.immersiveengineering.info.blockSide.connectEnergy.", prop(dir(face)), prop(dir(opp))),
        Tk::Placer if hammer => sides(g, "desc.immersiveengineering.info.blockSide.connectFluid.", prop(dir(face)), prop(dir(opp))),
        Tk::Pump if hammer && prop("multiblockslave") != "true" => sides(g, "desc.immersiveengineering.info.blockSide.connectFluid.", prop(dir(face)), prop(dir(opp))),
        // GasGeneratorTileEntity / AutoLubricatorTileEntity.getOverlayText：拿着装液体的东西看罐里（润滑器看下面那格）
        Tk::GasGen if fluid_item(held) => vec![fluid_line(g, be.and_then(|b| b.tech.as_ref()).and_then(|t| t.tanks.first()))],
        Tk::AutoLube if fluid_item(held) => {
            let m = if prop("slave") == "true" { p - IVec3::Y } else { p };
            vec![fluid_line(g, lv.entities.get(&m).and_then(|b| b.tech.as_ref()).and_then(|t| t.tanks.first()))]
        }
        Tk::Barrel { .. } if fluid_item(held) => vec![fluid_line(g, be.and_then(|b| b.tech.as_ref()).and_then(|t| t.tanks.first()))],
        Tk::Barrel { .. } if hammer && face / 2 == 1 => sides(g, "desc.immersiveengineering.info.blockSide.connectFluid.", prop(dir(face)), prop(dir(opp))),
        Tk::Rs(Rs::Conn) if screwdriver => {
            let io = format!("desc.immersiveengineering.info.blockSide.io.{}", io_name(prop("io")));
            vec![channel_line(g, "", sim::tech::ie::rs_rx(id)), plain(g.tr(&io))]
        }
        Tk::Rs(Rs::Probe) if screwdriver => vec![channel_line(g, "_receiving", sim::tech::ie::rs_rx(id)), channel_line(g, "_sending", sim::tech::ie::rs_tx(id))],
        Tk::Rs(Rs::Cell) if screwdriver => vec![
            channel_line(g, "_set", v[2].clamp(0, 15) as usize),
            channel_line(g, "_reset", v[3].clamp(0, 15) as usize),
            channel_line(g, "_output", sim::tech::ie::rs_rx(id)),
        ],
        Tk::Rs(Rs::Timer) if screwdriver => vec![plain(time(g, sim::tech::ie::timer_setting(&v))), channel_line(g, "_output", sim::tech::ie::rs_rx(id))],
        Tk::Rs(Rs::Siren) if screwdriver => vec![plain(g.fill("desc.immersiveengineering.info.redstoneChannel", &[&dye_name(g, v[2].clamp(0, 15) as usize)]))],
        // RedstoneSwitchboardBlockEntity：上面四分之一，按点在左半右半
        Tk::Rs(Rs::Board) if screwdriver && hit.y > 0.75 => {
            let f = sim::place::facing_of(id);
            let h = if f / 2 == 0 { hit.z } else { 1.0 - hit.x };
            let positive = matches!(f, sim::place::E | sim::place::UP | sim::place::S);
            let k = if (h < 0.5) == positive { "input" } else { "output" };
            vec![plain(g.tr(&format!("desc.immersiveengineering.info.blockSide.io.{k}")))]
        }
        // CoresampleItem.getCoresampleInfo（白色）
        Tk::Coresample => match be.and_then(|b| b.items.first().copied().flatten()).and_then(|s| item_data(s.tag)) {
            Some(d @ ItemData::Coresample { .. }) => crate::coresample::lines(g, d, g.time, WHITE).into_iter().map(|(s, c)| (0.0, vec![(s, c)])).collect(),
            _ => Vec::new(),
        },
        // WoodenCrateBlockEntity：起了名字就写名字
        Tk::Crate { .. } => be.filter(|b| b.title != 0).map(|b| vec![plain(sim::item::title_text(b.title).to_string())]).unwrap_or_default(),
        // BlueprintShelfBlockEntity：指着的那格放的蓝图种类
        Tk::BpShelf => {
            let slot = sim::tech::bpshelf::targeted(face, hit);
            match be.and_then(|b| b.items.get(slot).copied().flatten()).and_then(|s| item_data(s.tag)) {
                Some(ItemData::Blueprint(k)) if !k.is_empty() && k != "invalid_blueprint" => {
                    let key = format!("desc.immersiveengineering.info.blueprint.{k}");
                    let t = g.tr(&key);
                    vec![plain(if t == key { k.clone() } else { t })]
                }
                _ => Vec::new(),
            }
        }
        _ => mb_lines(g, lv, p, id, held),
    }
}

/// MBOverlayText：货架（起了名字的箱子）、金属罐（拿着能装液体的东西看液体）。
fn mb_lines(g: &mut Gui, lv: &Level, p: IVec3, id: BlockId, held: Option<Stack>) -> Vec<Line> {
    use sim::tech::machine::{Mb, mb_of};
    let Some(mb) = mb_of(id) else { return Vec::new() };
    let Some((m, here)) = sim::tech::multiblock::mb_locate(p, id) else { return Vec::new() };
    match mb {
        Mb::Shelf if here.y >= 1 => {
            let i = sim::tech::crates::crate_index(here);
            match lv.entities.get(&m).and_then(|b| b.items.get(i).copied().flatten()) {
                Some(s) if s.title != 0 => vec![plain(sim::item::title_text(s.title).to_string())],
                _ => Vec::new(),
            }
        }
        Mb::Tank if fluid_item(held) => vec![fluid_line(g, lv.entities.get(&m).and_then(|b| b.tech.as_ref()).and_then(|t| t.tanks.first()))],
        _ => Vec::new(),
    }
}

/// Utils.toScientificNotation(v, "0##", 100000)：DecimalFormat("0.0##")。
fn sci(v: i64) -> String {
    let (x, unit) = if v >= 1_000_000_000 {
        (v as f64 / 1e9, "G")
    } else if v >= 1_000_000 {
        (v as f64 / 1e6, "M")
    } else if v >= 100_000 {
        (v as f64 / 1e3, "K")
    } else {
        (v as f64, "")
    };
    let mut s = format!("{x:.3}");
    while s.ends_with('0') && !s.ends_with(".0") {
        s.pop();
    }
    format!("{s}{unit}")
}

/// renderVoltmeterOverlay 的几行。
pub fn volt_lines(g: &mut Gui, v: &Volt) -> Vec<Line> {
    let mut out = Vec::new();
    if let Some((stored, cap)) = v.energy.filter(|e| e.1 > 0) {
        out.push(plain(g.fill("desc.immersiveengineering.info.energyStored", &[&format!("{} / {}", sci(stored), sci(cap))])));
    }
    match &v.redstone {
        Some(Ok(l)) => out.push(plain(g.fill("desc.immersiveengineering.info.redstone_level", &[&l.to_string()]))),
        Some(Err(pairs)) if !pairs.is_empty() => {
            out.push(plain(g.fill("desc.immersiveengineering.info.redstone_level", &[""])));
            let zero = g.text_width("0");
            for &(c, l) in pairs {
                // redstone_level_on_channel：%2$s：%1$s
                let tmpl = g.tr("desc.immersiveengineering.info.redstone_level_on_channel");
                let mut segs = Vec::new();
                let (a, b) = tmpl.split_once("%2$s").unwrap_or(("", tmpl.as_str()));
                if !a.is_empty() {
                    segs.push((a.replace("%1$s", &l.to_string()), WHITE));
                }
                segs.extend(channel(g, c));
                segs.push((b.replace("%1$s", &l.to_string()), WHITE));
                out.push((if l < 10 { zero } else { 0.0 }, segs));
            }
        }
        _ => {}
    }
    out
}

/// drawBlockOverlayText：准星下方 16 像素居中，原版 1.21.1 的提示框底（TooltipRenderUtil.renderTooltipBackground，IE 自己的颜色）。
pub fn draw(g: &mut Gui, cv: &mut Canvas, lines: &[Line]) {
    if lines.is_empty() {
        return;
    }
    let widths: Vec<f32> = lines.iter().map(|(sp, segs)| sp + segs.iter().map(|(s, _)| g.text_width(s)).sum::<f32>()).collect();
    let w = widths.iter().copied().fold(0.0, f32::max).floor();
    let (sw, sh) = g.size;
    let x = (sw / 2.0).floor() - (w / 2.0).floor();
    let y = (sh / 2.0).floor() + 16.0;
    let h = if lines.len() == 1 { -2.0 } else { 0.0 } + lines.len() as f32 * 10.0;
    let (bg, b0, b1) = (0xB01C_1D13u32, 0x50FF_5000u32, 0x507F_2800u32);
    let (i, j, k, l) = (x - 3.0, y - 3.0, w + 6.0, h + 6.0);
    cv.fill(i, j - 1.0, i + k, j, bg);
    cv.fill(i, j + l, i + k, j + l + 1.0, bg);
    cv.gradient(i, j, i + k, j + l, bg, bg);
    cv.gradient(i - 1.0, j, i, j + l, bg, bg);
    cv.gradient(i + k, j, i + k + 1.0, j + l, bg, bg);
    // renderFrameGradient(i, j + 1, k, l)
    cv.gradient(i, j + 1.0, i + 1.0, j + l - 1.0, b0, b1);
    cv.gradient(i + k - 1.0, j + 1.0, i + k, j + l - 1.0, b0, b1);
    cv.fill(i, j, i + k, j + 1.0, b0);
    cv.fill(i, j + l - 1.0, i + k, j + l, b1);
    for (n, (sp, segs)) in lines.iter().enumerate() {
        let mut xx = x + sp;
        for (s, c) in segs {
            g.text(cv, s, xx, y + n as f32 * 10.0, *c, true);
            xx += g.text_width(s);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sci() {
        assert_eq!(super::sci(32000), "32000.0");
        assert_eq!(super::sci(1_500_000), "1.5M");
        assert_eq!(super::sci(123_456), "123.456K");
    }
}

// ---------------- 世界里的（ClientEventHandler.renderAdditionalBlockBounds） ----------------

/// 画在世界里的线（黑、和选中框一样）和半透明橙色面（相对相机）。
#[derive(Default)]
pub struct World {
    pub lines: Vec<[[f32; 3]; 2]>,
    pub fill: Vec<gfx::EntityVertex>,
}

/// Lib.COLOUR_F_ImmersiveOrange，透明度 0.4。
const ORANGE: [f32; 4] = [0.968_627_45, 0.501_960_8, 0.203_921_57, 0.4];

const QUARTER: [[f32; 2]; 11] = [
    [0.375, 0.0], [0.5, -0.125], [0.4375, -0.125], [0.4375, -0.25], [0.25, -0.4375], [0.0, -0.4375], [0.0, -0.3125], [0.1875, -0.3125], [0.3125, -0.1875], [0.3125, -0.125], [0.25, -0.125],
];
const QUARTER_QUADS: [usize; 12] = [5, 6, 4, 7, 3, 8, 2, 9, 1, 10, 0, 0];
const HALF: [[f32; 2]; 15] = [
    [0.375, 0.0], [0.5, -0.125], [0.4375, -0.125], [0.4375, -0.25], [0.25, -0.4375], [-0.25, -0.4375], [-0.4375, -0.25], [-0.4375, -0.0625], [-0.3125, -0.0625],
    [-0.3125, -0.1875], [-0.1875, -0.3125], [0.1875, -0.3125], [0.3125, -0.1875], [0.3125, -0.125], [0.25, -0.125],
];
const HALF_QUADS: [usize; 16] = [7, 8, 6, 9, 5, 10, 4, 11, 3, 12, 2, 13, 1, 14, 0, 0];
const ARROW: [[f64; 2]; 7] = [[0.0, 0.375], [0.3125, 0.0625], [0.125, 0.0625], [0.125, -0.375], [-0.125, -0.375], [-0.125, 0.0625], [-0.3125, 0.0625]];

impl World {
    fn line(&mut self, a: glam::Vec3, b: glam::Vec3) {
        self.lines.push([a.to_array(), b.to_array()]);
    }
    fn tri(&mut self, p: [glam::Vec3; 3]) {
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or(glam::Vec3::Y).to_array();
        // 两面都画（原版半透明三角不剔背面）
        for q in [[p[0], p[1], p[2]], [p[0], p[2], p[1]]] {
            for v in q {
                self.fill.push(gfx::EntityVertex { pos: v.to_array(), uv: [0.0; 2], normal: n, color: ORANGE, light: [1.0, 1.0], info: [4, 0, 2, 0] });
            }
        }
    }
}

/// BlockOverlayUtils.drawCircularRotationArrows（m = 已经摆到那一面的矩阵）。
fn rotation_arrows(out: &mut World, m: glam::Mat4, rotation: f32, flip: bool, half: bool) {
    use glam::{Mat4, Vec3};
    let (coords, quads): (&[[f32; 2]], &[usize]) = if half { (&HALF, &HALF_QUADS) } else { (&QUARTER, &QUARTER_QUADS) };
    let mut m = m * Mat4::from_translation(Vec3::new(0.0, 0.502, 0.0));
    let order: [usize; 4] = if flip {
        m = m * Mat4::from_rotation_y(-rotation) * Mat4::from_scale(Vec3::new(1.0, 1.0, -1.0));
        [2, 3, 1, 0]
    } else {
        m = m * Mat4::from_rotation_y(rotation);
        [0, 1, 3, 2]
    };
    let at = |m: &Mat4, v: [f32; 2]| m.transform_point3(Vec3::new(v[0], 0.0, v[1]));
    for k in 0..2 {
        let mk = m * Mat4::from_rotation_y(std::f32::consts::PI * k as f32);
        for i in 0..coords.len() {
            out.line(at(&mk, coords[i]), at(&mk, coords[(i + 1) % coords.len()]));
        }
        let mut i = 0;
        while i + 3 < quads.len() {
            let q = order.map(|o| at(&mk, coords[quads[i + o]]));
            out.tri([q[0], q[1], q[2]]);
            out.tri([q[2], q[3], q[0]]);
            i += 2;
        }
    }
}

/// IE Matrix4.rotate（轴不归一化，照抄）作用在 v 上。
fn ie_rotate(angle: f64, a: glam::DVec3, v: glam::DVec3) -> glam::DVec3 {
    let (c, s) = (angle.cos(), angle.sin());
    let mc = 1.0 - c;
    let (x, y, z) = (a.x, a.y, a.z);
    let r = [
        [x * x * mc + c, x * y * mc - z * s, x * z * mc + y * s],
        [x * y * mc + z * s, y * y * mc + c, y * z * mc - x * s],
        [x * z * mc - y * s, y * z * mc + x * s, z * z * mc + c],
    ];
    glam::DVec3::new(r[0][0] * v.x + r[0][1] * v.y + r[0][2] * v.z, r[1][0] * v.x + r[1][1] * v.y + r[1][2] * v.z, r[2][0] * v.x + r[2][1] * v.y + r[2][2] * v.z)
}

/// drawQuadrantX：targeted 那一面（上 / 下）画个叉。`base` = 方块原点（相对相机）。
fn quadrant_x(out: &mut World, base: glam::Vec3, up: bool, bb: Option<[f32; 6]>, eps: f32) {
    let y = bb.map_or(0.0, |b| if up { b[4] + eps } else { b[1] - eps });
    let v = |x: f32, z: f32| base + glam::Vec3::new(x, y, z);
    out.line(v(-eps, -eps), v(1.0 + eps, 1.0 + eps));
    out.line(v(-eps, 1.0 + eps), v(1.0 + eps, -eps));
}

/// 方块支撑形状的外框（getBlockSupportShape.bounds）。
fn support_bounds(id: BlockId) -> Option<[f32; 6]> {
    let c = reg().collision(id);
    if c.is_empty() {
        return None;
    }
    Some(c.iter().fold([1.0, 1.0, 1.0, 0.0, 0.0, 0.0], |a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2]), a[3].max(b[3]), a[4].max(b[4]), a[5].max(b[5])]))
}

/// renderAdditionalBlockBounds：锤子看旋转台（转向箭头）、拿着传送带看上下面（象限叉 + 箭头）、潜行拿锤子看栈道顶面（叉）。
#[allow(clippy::too_many_arguments)]
pub fn world(lv: &Level, p: IVec3, id: BlockId, face: usize, point: glam::DVec3, held: Option<Stack>, shift: bool, ticks: u64, cam: glam::DVec3) -> World {
    use glam::{DVec3, Mat4, Vec3};
    let mut out = World::default();
    let name = held.map_or("", |s| s.name());
    let base = (p.as_dvec3() - cam).as_vec3();
    // 旋转台
    if tk(id) == Tk::Turntable && name == "hammer" {
        let v0 = lv.entities.get(&p).and_then(|b| b.tech.as_ref()).map_or(0, |t| t.v[0]);
        let rot = sim::tech::batcher::turntable_rot(id, v0, face);
        if rot != 0 {
            let side = match face {
                sim::place::DOWN => Mat4::from_rotation_x(-90f32.to_radians()),
                sim::place::UP => Mat4::from_rotation_x(90f32.to_radians()),
                sim::place::S => Mat4::from_rotation_y(-180f32.to_radians()),
                sim::place::W => Mat4::from_rotation_y(90f32.to_radians()),
                sim::place::E => Mat4::from_rotation_y(-90f32.to_radians()),
                _ => Mat4::IDENTITY,
            };
            let m = Mat4::from_translation(base + 0.5) * side * Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2);
            let half = rot == 2;
            let a = if half { (ticks % 40) as f64 / 20.0 } else { (ticks % 80) as f64 / 40.0 };
            let step = if half { 2.0 } else { 4.0 } * std::f64::consts::PI;
            let angle = -(a - (a * step).sin() / step) * std::f64::consts::PI;
            rotation_arrows(&mut out, m, angle as f32, rot == 3, half);
        }
    }
    // 拿着传送带：上下面画叉和朝向箭头
    if name.starts_with("conveyor_") && face / 2 == 1 {
        let up = face == sim::place::UP;
        let bb = support_bounds(id);
        quadrant_x(&mut out, base, up, bb, 0.002);
        let h = point - p.as_dvec3() - 0.5;
        let (x, z) = (h.x, h.z);
        let max = x.abs().max(z.abs());
        let dir = DVec3::new(if max == x.abs() { x.signum() } else { 0.0 }, 0.0, if max == z.abs() { z.signum() } else { 0.0 }).normalize_or_zero();
        let def = DVec3::Z;
        let angle = def.dot(dir).clamp(-1.0, 1.0).acos();
        let axis = def.cross(dir);
        let pts: Vec<Vec3> = ARROW
            .iter()
            .map(|a| {
                let mut v = ie_rotate(angle, axis, DVec3::new(a[0], 0.0, a[1])) + 0.5;
                if let Some(b) = bb {
                    v.y = if up { b[4] as f64 + 0.002 } else { b[1] as f64 - 0.002 };
                }
                base + v.as_vec3()
            })
            .collect();
        for i in 2..pts.len() {
            out.tri([pts[0], pts[i - 1], pts[i]]);
        }
        for i in 0..pts.len() {
            out.line(pts[i], pts[(i + 1) % pts.len()]);
        }
    }
    // 栈道：潜行拿锤子看顶面（拆 / 装栏杆那一角）
    if sim::level::kind(id) == sim::level::Kind::IeCatwalk && name == "hammer" && face == sim::place::UP && shift {
        quadrant_x(&mut out, base, true, Some([0.0, 0.0, 0.0, 1.0, 0.125, 1.0]), 0.002);
    }
    out
}
