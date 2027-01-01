//! 方块实体怎么画：酒桶的盖子和里面、压榨桶里的东西、凳面、黑板和立牌上的字、雪克杯、特调的颜色、架子上的瓶子。

use glam::{Mat4, Vec3};
use modapi::client::baked::{BakedRegistrar, StandaloneModel, WorldTexture};
use modapi::client::block_entity::{BlockEntityRenderCtx, BlockEntityRendererRegistrar};
use modapi::client::item_model::{ItemLook, ItemModel, ItemModelRegistrar, ModelPart};
use modapi::client::render::{ItemDisplayContext, WorldGraphics};
use modapi::dir::*;
use modapi::{BlockId, IVec3, ItemKey, Registrar, Stack, reg};
use std::collections::HashMap;

use super::Shared;
use super::boxes::{anim, boxes};
use crate::barrel::{self, Barrel};
use crate::blocks::{K, kind};
use crate::decor::{Board, DYES};
use crate::hand::{num, on};
use crate::racks::is_odd;
use crate::shaker::{Mix, signature};
use crate::table::{FLUIDS, NS, base, block_name, own};
use crate::tub::Tub;

const WATER: u32 = 0x3F76E4;

fn shift(x: f32, y: f32, z: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(x, y, z))
}

fn ry(deg: f32) -> Mat4 {
    Mat4::from_rotation_y(deg.to_radians())
}

fn rx(deg: f32) -> Mat4 {
    Mat4::from_rotation_x(deg.to_radians())
}

fn rz(deg: f32) -> Mat4 {
    Mat4::from_rotation_z(deg.to_radians())
}

fn scale(k: f32) -> Mat4 {
    Mat4::from_scale(Vec3::splat(k))
}

/// Direction.get2DDataValue × 90（toYRot）：南 0、西 90、北 180、东 270。
fn deg(id: BlockId) -> f32 {
    match facing_of(id) {
        W => 90.0,
        N => 180.0,
        E => 270.0,
        _ => 0.0,
    }
}

/// 实体模型的根：脚底在 1.5 格高处倒过来，再转 180 − `yaw`。
fn model(c: &BlockEntityRenderCtx, yaw: f32) -> Mat4 {
    c.pose * shift(0.5, 1.5, 0.5) * rz(-180.0) * ry(yaw - 180.0)
}

/// BlockPos.asLong。
fn block_long(p: IVec3) -> i64 {
    ((p.x as i64 & 0x3FF_FFFF) << 38) | ((p.z as i64 & 0x3FF_FFFF) << 12) | (p.y as i64 & 0xFFF)
}

/// RenderUtils.stableRandom：坐标 + 序号 + 通道 → [-1, 1]（Splitmix64）。
fn stable_random(seed: i64, index: i32, channel: i32) -> f32 {
    let mut h = seed as u64 ^ (index as i64 as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (channel as i64 as u64).wrapping_mul(0x6c62_272e_07bb_0142);
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^= h >> 31;
    h as i32 as f32 / i32::MAX as f32
}

/// 液面：`kind` 见 `table::FLUIDS`。
#[derive(Clone)]
struct Surfaces(Vec<StandaloneModel>);

impl Surfaces {
    fn new(r: &mut Registrar, width: u32) -> Self {
        Self(FLUIDS.iter().map(|f| r.register_standalone_model(&format!("{NS}surface/{f}_{width}"))).collect())
    }

    fn draw(&self, g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx, kind: u16, y: f32) {
        if let Some(m) = (kind as usize).checked_sub(1).and_then(|i| self.0.get(i)) {
            g.standalone_tinted(*m, c.pose * shift(0.0, y, 0.0), c.light, [if kind == 1 { WATER } else { 0xFF_FFFF }; 2]);
        }
    }
}

/// 平躺着的一件小东西。
fn lying(g: &mut dyn WorldGraphics, s: &Stack, at: Mat4, yr: f32, zr: f32, light: [f32; 2]) {
    g.item(s, ItemDisplayContext::Fixed, at * scale(0.5) * rx(-90.0) * ry(-yr) * rz(-zr), light);
}

/// BarrelBlockEntityRender：开着才看得见液面和漂着的料。
fn barrel(g: &mut dyn WorldGraphics, tex: WorldTexture, top: &Surfaces, c: &BlockEntityRenderCtx) {
    if !barrel::is_main(c.state) {
        return;
    }
    let b = c.data::<Barrel>().cloned().unwrap_or_default();
    let hidden = if b.open { "close" } else { "open" };
    boxes("BarrelModel").draw(g, model(c, deg(c.state)), tex, c.light, &|n| (n != hidden).then_some(Default::default()));
    if !b.open {
        return;
    }
    if b.fluid > 0 {
        top.draw(g, c, b.kind, 2.0 + b.fluid as f32 / barrel::CAP as f32 * 0.65);
    }
    let time = c.game_time as f32 + c.partial_tick;
    let (seed, mut n) = (block_long(c.pos), 0i32);
    for (i, s) in c.items.iter().take(barrel::OUT).enumerate().filter_map(|(i, s)| Some((i as i32, s.as_ref()?))) {
        for _ in 0..s.count / 2 + 1 {
            let r = |k: i32| stable_random(seed, n, i + k);
            let y = (n / 4) as f32 * 0.025 + r(3) * 0.05 + (time / 10.0 + n as f32).sin() * 0.02;
            lying(g, s, c.pose * shift(0.5 + r(1) * 0.4, 2.7 + y, 0.5 + r(2) * 0.4), r(4) * 5.0, r(5) * 360.0, c.light);
            n += 1;
        }
    }
}

/// PressingTubBlockEntityRender：四个角摆开、多的往上叠；歪着的桶里东西也跟着歪；液面按装了几成。
fn tub(g: &mut dyn WorldGraphics, top: &Surfaces, c: &BlockEntityRenderCtx) {
    if let Some(s) = c.items.first().and_then(|s| s.as_ref()) {
        let mut m = c.pose;
        if on(c.state, "tilt") {
            m = m * shift(0.5, 0.0, 0.5) * ry(deg(c.state) - 180.0) * shift(-0.5, 0.0, -0.5);
            m *= if matches!(facing_of(c.state), E | W) { rx(45.0) * shift(0.0, 0.5, -0.5) } else { rx(-45.0) * shift(0.0, -0.25, 0.25) };
        }
        let seed = block_long(c.pos);
        for i in 0..s.count as i32 {
            let r = |k: i32| stable_random(seed, i, k);
            let x = if i % 2 == 0 { -0.15 } else { 0.15 + r(1) * 0.0625 };
            let z = if i % 4 < 2 { -0.15 } else { 0.15 + r(2) * 0.0625 };
            let y = (i / 4) as f32 * 0.03125 + r(3) * 0.05;
            lying(g, s, m * shift(0.5 + x, 0.2 + y, 0.5 + z), r(4) * s.count as f32 / 10.0, r(5) * 360.0, c.light);
        }
    }
    let t = c.data::<Tub>().cloned().unwrap_or_default();
    if t.amount > 0 {
        top.draw(g, c, t.kind, 0.125 + t.amount as f32 / 1000.0 * 0.25);
    }
}

/// StorageBlockEntityRender 一家：摆着的酒按方块默认样子画（renderSingleBlock）。
fn rack(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let k = kind(c.state);
    let turned = c.pose * shift(0.5, 0.0, 0.5) * ry(180.0 - deg(c.state));
    let rot = turned * shift(-0.5, 0.0, -0.5);
    let stack = |x: f32, y: f32, z: f32, s: f32, yr: f32, xr: f32| rot * shift(x, y, z) * ry(yr) * rx(xr) * scale(s) * shift(-0.5, 0.0, -0.5);
    let single = c.items.first().is_some_and(|s| s.clone().is_some_and(|s| is_odd(&s)));
    for (i, s) in c.items.iter().enumerate().filter_map(|(i, s)| Some((i, s.as_ref()?))) {
        let m = match k {
            K::Holder => stack(0.5, 0.125, 0.75, 0.95, 0.0, -45.0),
            K::Tilted => rot * scale(0.9) * shift(0.425 - 0.375 * i as f32, 0.3125, 0.02 + (i as f32 - 1.0) * 0.005) * rx(22.5),
            K::Circular => {
                let (x, z, yr) = [(0.5, 0.125, 0.0), (0.875, 0.3125, 22.5), (0.875, 0.6875, -22.5), (0.5, 0.875, 180.0), (0.125, 0.6875, 157.5), (0.125, 0.3125, -157.5)][i.min(5)];
                stack(x, 0.125, z, 0.82, yr, 0.0)
            }
            K::Cellar => stack(0.825 - (i % 3) as f32 * 0.325, 0.78 - (i / 3) as f32 * 0.29, 0.875, 1.0, 0.0, -90.0),
            // BarCabinetBlockEntityRender：异形瓶只画左边那瓶、居中
            K::BarCabinet => {
                if single && i != 0 {
                    continue;
                }
                let z_axis = matches!(facing_of(c.state), N | S);
                let x = if single { 0.0 } else if (i == 0) == z_axis { 0.25 } else { -0.25 };
                turned * shift(x, 0.0625, 0.0) * scale(0.9) * shift(-0.5, 0.0, -0.5)
            }
            // GlasswareHolderBlockEntityRender：不随朝向转，倒挂
            _ => c.pose * shift(-0.25 + 0.5 * (i % 2) as f32, 0.76, 0.75 + 0.5 * (i / 2) as f32) * rx(-180.0),
        };
        if let Some(n) = own(s).filter(|n| reg().default_of(&format!("{NS}{n}")).is_some()) {
            g.block(base(n), m, c.light);
        }
    }
}

/// DyeColor.getTextColor，照 [`DYES`] 的次序。
fn text_color(dye: u8) -> u32 {
    match DYES[dye as usize & 15] {
        "white" => 16777215,
        "orange" => 16738335,
        "magenta" => 16711935,
        "light_blue" => 10141901,
        "yellow" => 16776960,
        "lime" => 12582656,
        "pink" => 16738740,
        "gray" => 8421504,
        "light_gray" => 13882323,
        "cyan" => 65535,
        "purple" => 10494192,
        "blue" => 255,
        "brown" => 9127187,
        "green" => 65280,
        "red" => 16711680,
        _ => 0,
    }
}

/// 一块板上的字怎么排：多宽、最多几行、一行多高、粗不粗。
struct Face {
    width: f32,
    lines: usize,
    line: f32,
    bold: bool,
}

/// TextBlockEntityRender.renderText：`m` 把字的像素坐标（y 朝下）变到板面上。
fn board_text(g: &mut dyn WorldGraphics, b: &Board, m: Mat4, f: &Face, light: [f32; 2], near: bool) {
    if b.text.trim().is_empty() {
        return;
    }
    let c = text_color(b.color);
    // 不发光的字暗六成；发光的亮，近处描一圈暗边
    let dark = if c == 0 && b.glow { 0xFFF0_EBCC } else { [16, 8, 0].iter().fold(0xFF00_0000, |a, k| a | (((c >> k & 255) as f64 * 0.6) as u32) << k) };
    let (color, outline, light) = if b.glow { (0xFF00_0000 | c, (c == 0 || near).then_some(dark), [1.0, 1.0]) } else { (dark, None, light) };
    let width = |g: &mut dyn WorldGraphics, t: &str| g.text_width(t) as f32 + if f.bold { t.chars().count() as f32 } else { 0.0 };
    // Font.split：回车分段，超宽按词（没有空格就按字）折
    let mut lines = Vec::new();
    for para in b.text.split('\n') {
        let mut line = String::new();
        for ch in para.chars() {
            line.push(ch);
            if width(g, &line) > f.width && line.chars().count() > 1 {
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
    for (i, line) in lines.iter().take(f.lines).enumerate() {
        let x = match b.align {
            0 => -f.width / 2.0,
            2 => f.width / 2.0 - width(g, line),
            _ => -width(g, line) / 2.0,
        };
        // 画图接口以给的点为中心
        let x = x + (g.text_width(line) as f32 / 2.0).floor();
        let y = i as f32 * f.line - 19.0;
        if let Some(o) = outline {
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                g.text_lit(line, m * shift(x + dx as f32, y + dy as f32, 0.0), o, light);
            }
        }
        g.text_lit(line, m * shift(x, y, 0.3), color, light);
        if f.bold {
            g.text_lit(line, m * shift(x + 1.0, y, 0.3), color, light);
        }
    }
}

/// 离相机多远；字只在 48 格里画，16 格里算近。
fn distance(c: &BlockEntityRenderCtx) -> f32 {
    (c.pose.w_axis.truncate() + 0.5).length()
}

/// ChalkboardBlockEntityRender：小的 1×2、大的 3×2，字贴在板面上。
fn chalkboard(g: &mut dyn WorldGraphics, small: WorldTexture, big: WorldTexture, c: &BlockEntityRenderCtx) {
    // 上半格、大黑板两边的不画
    let position = reg().get(c.state, "position");
    if crate::hand::half(c.state, "top") || matches!(position, Some("left" | "right")) {
        return;
    }
    let large = position == Some("middle");
    let (m, tex) = if large { ("LargeChalkboardModel", big) } else { ("SmallChalkboardModel", small) };
    let d = deg(c.state);
    boxes(m).draw(g, model(c, d), tex, c.light, &|_| Some(Default::default()));
    let Some(b) = c.data::<Board>().filter(|_| distance(c) <= 48.0) else { return };
    let (x, z) = match facing_of(c.state) {
        E => (0.08, 0.5),
        W => (0.92, 0.5),
        S => (0.5, 0.08),
        _ => (0.5, 0.92),
    };
    let m = c.pose * shift(x, 1.535, z) * ry(-d) * Mat4::from_scale(Vec3::new(0.012, -0.012, 0.012));
    board_text(g, b, m, &Face { width: if large { 232.0 } else { 63.0 }, lines: 11, line: 12.0, bold: false }, c.light, distance(c) < 16.0);
}

/// SandwichBlockEntityRender：立牌本身是方块模型，这里只画字（粗体，顺着板面斜 22.5°）。
fn sandwich(g: &mut dyn WorldGraphics, c: &BlockEntityRenderCtx) {
    let Some(b) = c.data::<Board>().filter(|_| distance(c) <= 48.0) else { return };
    let angle = num(c.state, "rotation") as f32 * 22.5 + 180.0;
    let (sin, cos) = angle.to_radians().sin_cos();
    let tilt = Mat4::from_axis_angle(Vec3::new(-cos, 0.0, -sin), 22.5f32.to_radians());
    let m = c.pose * shift(0.5 - sin * 0.06, 1.06, 0.5 + cos * 0.06) * tilt * ry(-angle) * Mat4::from_scale(Vec3::new(0.01, -0.01, 0.01));
    board_text(g, b, m, &Face { width: 55.0, lines: 8, line: 10.0, bold: true }, c.light, distance(c) < 16.0);
}

/// 特调拿在手里：酒的颜色照三样料混。
struct Tinted;

impl ItemModel for Tinted {
    fn models(&self) -> Vec<String> {
        vec![format!("{NS}item/signature_cocktail")]
    }

    fn look(&self, s: &Stack, _: bool) -> ItemLook {
        ItemLook { parts: vec![ModelPart::new(0, [0xFF_FFFF, signature(&Mix::of(s)).1])], ..Default::default() }
    }
}

/// 特调在手里的样子。
pub fn item_models(r: &mut Registrar, items: &[(&'static str, ItemKey)]) {
    if let Some(i) = items.iter().find(|i| i.0 == "signature_cocktail") {
        r.register_item_model(i.1, Tinted);
    }
}

pub fn register(r: &mut Registrar, app: &Shared) {
    let tex = |r: &mut Registrar, n: &str| r.register_world_texture(&format!("{NS}{n}"));
    let (deep, shallow) = (Surfaces::new(r, 16), Surfaces::new(r, 12));
    let t = tex(r, "entity/brew/barrel");
    r.register_block_entity_renderer("kaleidoscope_tavern:barrel", move |g, c| barrel(g, t, &deep, c));
    r.register_block_entity_renderer("kaleidoscope_tavern:pressing_tub", move |g, c| tub(g, &shallow, c));
    for n in ["bar_cabinet", "cellar_cabinet", "tilted_rack", "circular_rack", "holder", "glassware_holder"] {
        r.register_block_entity_renderer(&format!("{NS}{n}"), rack);
    }
    let (small, big) = (tex(r, "entity/deco/small_chalkboard"), tex(r, "entity/deco/large_chalkboard"));
    r.register_block_entity_renderer("kaleidoscope_tavern:chalkboard", move |g, c| chalkboard(g, small, big, c));
    r.register_block_entity_renderer("kaleidoscope_tavern:sandwich_board", sandwich);

    // BarStoolBlockEntityRender：凳面跟着坐在上面的人的身体转，没人就照朝向
    let stools: HashMap<&str, WorldTexture> = DYES.iter().map(|d| (*d, tex(r, &format!("entity/deco/bar_stool/{d}")))).collect();
    let me = app.clone();
    r.register_block_entity_renderer("kaleidoscope_tavern:bar_stool", move |g, c| {
        let Some(t) = block_name(c.state).and_then(|n| stools.get(n.strip_suffix("_bar_stool")?)) else { return };
        let mid = c.pos.as_dvec3() + 0.5;
        let yaw = me.lock().seated.iter().find(|(p, _)| (p.x - mid.x).abs() < 0.4 && (p.z - mid.z).abs() < 0.4 && (p.y - mid.y).abs() < 1.2).map(|s| s.1);
        boxes("BarStoolBodyModel").draw(g, model(c, yaw.unwrap_or(deg(c.state))), *t, c.light, &|_| Some(Default::default()));
    });

    // SignatureCocktailColor：方块本身不画，这里按调出来的颜色画（照方块状态转朝向）
    let m = r.register_standalone_model(&format!("{NS}block/mixology/signature_cocktail"));
    r.register_block_entity_renderer("kaleidoscope_tavern:signature_cocktail", move |g, c| {
        let col = signature(c.data::<Mix>().unwrap_or(&Mix::default())).1;
        let at = c.pose * shift(0.5, 0.0, 0.5) * ry(180.0 - deg(c.state)) * shift(-0.5, 0.0, -0.5);
        g.standalone_tinted(m, at, c.light, [col; 2]);
    });

    // ShakerBlockEntityRender：放料时晃一下（ShakerAnimation.PUT）
    let t = tex(r, "block/mixology/shaker");
    r.register_block_entity_renderer("kaleidoscope_tavern:shaker", move |g, c| {
        let start = c.data::<Mix>().map_or(0, |m| m.start);
        let secs = (c.game_time.saturating_sub(start) as f32 + c.partial_tick) / 20.0;
        boxes("ShakerModel").draw(g, model(c, 0.0), t, c.light, &|n| Some(if start == 0 { Default::default() } else { anim("ShakerAnimation.PUT").at(n, secs) }));
    });
}
