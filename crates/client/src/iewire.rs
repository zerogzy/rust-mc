//! 沉浸工程的电线（ConnectionRenderer）：每根线分 16 段，每段两块双面的条（水平一块、竖着一块），贴 ie/block/wire 染成线的颜色；
//! 光按每段两头所在格子取。线拿在手里时快捷栏上面写连在哪（ItemOverlayUtils.renderWireCoilOverlay）。
//!
//! 原版把线烘进区块网格；这里每帧从缓存里拿（网变了才重算形状），只画近处的。

use crate::blockitem::{Verts, tex_info};
use crate::gui::{Gui, canvas::Canvas};
use glam::{DVec3, IVec3, Vec3};
use sim::level::Level;
use sim::tech::wire::Wire;

/// 多远的线还画。
const FAR: f64 = 160.0;

struct Seg {
    a: DVec3,
    b: DVec3,
    hor: DVec3,
    ver: DVec3,
    hn: Vec3,
    vn: Vec3,
    color: [f32; 4],
    la: IVec3,
    lb: IVec3,
}

#[derive(Default)]
pub struct Cache {
    version: u64,
    built: bool,
    segs: Vec<Seg>,
}

fn rgb(c: u32) -> [f32; 4] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0]
}

impl Cache {
    fn rebuild(&mut self, lv: &Level) {
        self.segs.clear();
        for (_, c) in lv.wirenet.iter() {
            if c.internal_kind() {
                continue;
            }
            let base = c.a.pos.as_dvec3();
            let cat = c.catenary();
            let r = c.wire.diameter() / 2.0;
            let hn = if cat.vertical { DVec3::X } else { DVec3::new(-cat.delta.z, 0.0, cat.delta.x).normalize() };
            for i in 0..16 {
                let (s, e) = (cat.render_point(i), cat.render_point(i + 1));
                let vn = (s - e).cross(hn).normalize_or_zero();
                self.segs.push(Seg {
                    a: base + s,
                    b: base + e,
                    hor: hn * r,
                    ver: vn * -r,
                    hn: hn.as_vec3(),
                    vn: vn.as_vec3(),
                    color: rgb(c.wire.color()),
                    la: c.a.pos + s.floor().as_ivec3(),
                    lb: c.a.pos + e.floor().as_ivec3(),
                });
            }
        }
        self.version = lv.wirenet.version;
        self.built = true;
    }
}

/// 要烘焙进贴图数组的。
pub fn textures() -> Vec<String> {
    vec!["ie/block/wire".into()]
}

pub fn emit(out: &mut Verts, lv: &Level, cache: &mut Cache, cam: DVec3, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    if !cache.built || cache.version != lv.wirenet.version {
        cache.rebuild(lv);
    }
    if cache.segs.is_empty() {
        return;
    }
    let Some(&(layer, _)) = crate::entities::SPRITES.get().and_then(|s| s.get("ie/block/wire")) else { return };
    let [tex, layer] = tex_info(layer);
    let lit = |p: IVec3| {
        let (s, b) = light(p.x, p.y, p.z);
        [s as f32 / 15.0, b as f32 / 15.0]
    };
    let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for s in &cache.segs {
        if s.a.distance_squared(cam) > FAR * FAR {
            continue;
        }
        let (la, lb) = (lit(s.la), lit(s.lb));
        // renderBidirectionalQuad：start+r, end+r, end-r, start-r，两面
        for (r, n) in [(s.hor, s.vn), (s.ver, s.hn)] {
            let p = [s.a + r, s.b + r, s.b - r, s.a - r].map(|q| (q - cam).as_vec3());
            let l = [la, lb, lb, la];
            push(&mut out.solid, p, uv, s.color, l, n, [tex, layer, 3, 0]);
            let p2 = [p[3], p[2], p[1], p[0]];
            let uv2 = [uv[3], uv[2], uv[1], uv[0]];
            push(&mut out.solid, p2, uv2, s.color, [la, lb, lb, la], -n, [tex, layer, 3, 0]);
        }
    }
}

/// 每个点自己的光（start 那头、end 那头）。
fn push(out: &mut Vec<gfx::EntityVertex>, p: [Vec3; 4], uv: [[f32; 2]; 4], color: [f32; 4], light: [[f32; 2]; 4], n: Vec3, info: [u32; 4]) {
    for i in [0, 1, 2, 2, 3, 0] {
        out.push(gfx::EntityVertex { pos: p[i].to_array(), uv: uv[i], normal: n.to_array(), color, light: light[i], info });
    }
}

/// 拿着连了一头的线圈：快捷栏上面写“连接到 x y z”，太远了变红。
pub fn hud(gui: &mut Gui, cv: &mut Canvas, held: Option<sim::item::Stack>, aimed: Option<IVec3>, feet: DVec3) {
    let Some(s) = held else { return };
    let Some(w) = Wire::of_coil(s.name()) else { return };
    let Some(sim::tech::ItemData::Link(l)) = sim::tech::item_data(s.tag) else { return };
    let pos = IVec3::from(l.cp);
    let d = match aimed {
        Some(a) => (a - pos).as_dvec3().length_squared(),
        None => feet.distance_squared(pos.as_dvec3()),
    };
    let max = w.max_length() as f64;
    let col = if d > max * max { 14496563 } else { Wire::Electrum.color() };
    let t = gui.tr("desc.immersiveengineering.info.attachedTo").replacen("%s", &pos.x.to_string(), 1).replacen("%s", &pos.y.to_string(), 1).replacen("%s", &pos.z.to_string(), 1);
    let tw = gui.text_width(&t);
    let (x, y) = (((gui.size.0 - tw) / 2.0).floor(), gui.size.1 - 20.0 - 39.0);
    gui.text(cv, &t, x, y, 0xFF00_0000 | col, true);
}
