//! 物品的模型（手里、地上的掉落物、界面图标共用）：四边形和各处的摆法都来自烘焙好的 ItemLook（原版 items/*.json + models/item）。

use gfx::EntityVertex;
use glam::{EulerRot, Mat4, Quat, Vec3};
use world::visual::{BIG, Display, ItemLook, Quad, qflag, visuals};

/// 一帧里要画的实体顶点：不透明的和半透明的分开。
#[derive(Default)]
pub struct Verts {
    pub solid: Vec<EntityVertex>,
    pub glass: Vec<EntityVertex>,
    /// 有立体骨骼模型的东西（枪、配件、打印机）：什么、装了什么、摆在哪（已经含摆放）、光。
    pub solids: Vec<Solid>,
    /// 穿在身上的骨骼模型（WarBorn 护甲）：每根骨头的矩阵已经是画的坐标；不显示的骨头 show = false。
    pub geos: Vec<Geo>,
}

pub struct Geo {
    pub look: std::sync::Arc<crate::guns::look::Look>,
    pub mats: Vec<Mat4>,
    pub show: Vec<bool>,
    pub light: [f32; 2],
}

pub struct Solid {
    pub id: world::BlockId,
    pub tag: u32,
    pub at: Mat4,
    pub light: [f32; 2],
}

/// ItemTransform.apply：translate · rotationXYZ · scale · translate(−0.5)；左手镜像 X 平移和 Y、Z 旋转。
pub fn display(d: &Display, left: bool) -> Mat4 {
    let k = if left { -1.0 } else { 1.0 };
    let t = (Vec3::from(d.trans) / 16.0).clamp(Vec3::splat(-5.0), Vec3::splat(5.0));
    let r = d.rot.map(f32::to_radians);
    Mat4::from_translation(Vec3::new(t.x * k, t.y, t.z))
        * Mat4::from_quat(Quat::from_euler(EulerRot::XYZ, r[0], r[1] * k, r[2] * k))
        * Mat4::from_scale(Vec3::from(d.scale))
        * Mat4::from_translation(Vec3::splat(-0.5))
}

/// 四边形的颜色（背包的记号色换成它自己的颜色），0..1。
pub fn recolor(q: &Quad, colors: Option<[u32; 2]>) -> [f32; 3] {
    if let Some([main, accent]) = colors {
        let c = match q.tint & 0xFF_FFFF {
            world::backpack::MAIN_MARK => Some(main),
            world::backpack::ACCENT_MARK => Some(accent),
            _ => None,
        };
        if let Some(c) = c {
            return [c >> 16 & 255, c >> 8 & 255, c & 255].map(|v| v as f32 / 255.0);
        }
    }
    q.tint_rgb()
}

pub fn quads(look: &ItemLook) -> impl Iterator<Item = &'static Quad> + '_ {
    let all = &visuals().quads;
    look.quads.iter().map(|&q| &all[q as usize])
}

/// 贴图在哪个数组、第几层（EntityVertex.info 的前两项）。
pub fn tex_info(layer: u32) -> [u32; 2] {
    if layer & BIG != 0 { [2, layer & !BIG] } else { [1, layer] }
}

/// 按矩阵 m 变换以后的包围盒（掉落物离地高度、多份怎么叠要用）。
pub fn bounds(look: &ItemLook, m: &Mat4) -> (Vec3, Vec3) {
    let mut b = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    for p in quads(look).flat_map(|q| q.pos) {
        let p = m.transform_point3(p.into());
        b = (b.0.min(p), b.1.max(p));
    }
    if b.0.x > b.1.x { (Vec3::ZERO, Vec3::ZERO) } else { b }
}

/// 把物品按矩阵 m 画成实体顶点（法线 = normal_m × 法线，normal_m 由调用者给，用来把相机空间的法线转回世界朝向）。
/// light = (天空, 方块) / 15，hand = 是否第一人称手。
/// 按记号色换色画（森罗酒馆特调鸡尾酒的方块）。
pub fn emit_colored(out: &mut Verts, look: &ItemLook, m: &Mat4, light: [f32; 2], colors: [u32; 2]) {
    emit_quads(out, quads(look), m, &Mat4::IDENTITY, light, false, Some(colors));
}

/// 一串现成的四边形（换过贴图的）。
pub fn emit_list(out: &mut Verts, list: &[Quad], m: &Mat4, light: [f32; 2]) {
    emit_quads(out, list.iter(), m, &Mat4::IDENTITY, light, false, None);
}

pub fn emit(out: &mut Verts, look: &ItemLook, m: &Mat4, normal_m: &Mat4, light: [f32; 2], hand: bool) {
    emit_quads(out, quads(look), m, normal_m, light, hand, None);
}

/// 一件物品要画的样子：精妙背包按储罐换模型、按颜色换色，别的就是平常的。
pub struct Paint {
    pub look: &'static ItemLook,
    /// 背包的 (主色, 边色)。
    pub colors: Option<[u32; 2]>,
    /// 储罐里的液体：(液体模型, 装了几成)。
    pub fluids: Vec<(&'static ItemLook, f32, u32)>,
    /// 背包正面展示的东西：(样子, 背包色, 在背包模型里摆在哪)。
    pub shown: Option<(&'static ItemLook, Option<[u32; 2]>, Mat4)>,
    /// 调料瓶每个 tintindex 的颜色（0xRRGGBB），SeasoningColorProvider。
    pub spice: Vec<u32>,
    /// 跟着一起画的别的物品（串盘里的串）：(样子, 在这个模型里摆在哪)。
    pub parts: Vec<(&'static ItemLook, Mat4)>,
    /// 按物品内容现拼的四边形（岩芯样本）：有就代替 look 的四边形。
    pub own: Vec<Quad>,
}

impl std::ops::Deref for Paint {
    type Target = ItemLook;
    fn deref(&self) -> &ItemLook {
        self.look
    }
}

/// 物品在哪显示（物品定义按 display_context 分的时候用得上）。
#[derive(Clone, Copy, PartialEq)]
pub enum At {
    /// 界面、展示框、背包上展示的。
    Gui,
    /// 第一、第三人称拿在手上。
    Hand,
    /// 扔在地上。
    Ground,
}

/// 物品（编号 + tag）的样子；worn = 背在背上（不画背带）。
pub fn paint(id: world::BlockId, tag: u32, worn: bool) -> Option<Paint> {
    paint_at(id, tag, worn, At::Gui)
}

/// 同 paint，按显示位置取样子（Fresh Ores：手上、地上是 3D 的）。
pub fn paint_at(id: world::BlockId, tag: u32, worn: bool, at: At) -> Option<Paint> {
    let mut p = paint_base(id, tag, worn, at)?;
    if let Some((s, rot, z)) = sim::backpack::look(tag).shown.filter(|_| p.colors.is_some())
        && let Some(item) = paint_base(s.id, s.tag, false, At::Gui)
    {
        // DisplayItemAnchor（backpack_display_item.json：北面 x 4..12、y 5.6..13.6、z 4.01 像素）：
        // 移到中心、离面 0.0015 − 挪的格数 × 大小 / 15.95、缩到 0.5，再转、再套物品的 fixed 摆法
        let k = 0.5;
        let at = Mat4::from_translation(Vec3::new(0.5, 9.6 / 16.0, 4.01 / 16.0))
            * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0015 - z as f32 * k / 15.95))
            * Mat4::from_scale(Vec3::splat(k))
            * Mat4::from_rotation_z((rot as f32 * 45.0).to_radians())
            * display(&item.look.fixed, false);
        p.shown = Some((item.look, item.colors, at));
    }
    Some(p)
}

fn paint_base(id: world::BlockId, tag: u32, worn: bool, at: At) -> Option<Paint> {
    let v = visuals();
    let look = |id| if at == At::Gui { v.item(id) } else { v.item_at(id, at == At::Ground) };
    if let Some(a) = crate::gui::oily(sim::item::Stack { tag, ..sim::item::Stack::new(id, 1) }) {
        return v.alts.get(a).map(|look| Paint { look, colors: None, fluids: Vec::new(), shown: None, spice: crate::grilling::spice(id, tag), parts: Vec::new(), own: Vec::new() });
    }
    // ModelConveyor：按盖板拼传送带
    if sim::tech::conveyor::conv_named(sim::item::name(id)).is_some() {
        return look(id).map(|look| Paint { look, colors: None, fluids: Vec::new(), shown: None, spice: Vec::new(), parts: Vec::new(), own: crate::conveyor::item_quads(id, tag) });
    }
    // ModelCoresample：按样本里的矿种拼柱子
    if sim::item::name(id) == "coresample" {
        return look(id).map(|look| Paint { look, colors: None, fluids: Vec::new(), shown: None, spice: Vec::new(), parts: Vec::new(), own: crate::coresample::quads(tag) });
    }
    // 森罗酒馆 SignatureCocktailColor.Item：layer1 染成调出来的颜色
    if sim::item::name(id) == "signature_cocktail" {
        let c = sim::food::kt::signature_color(&crate::gui::PACKS.read().unwrap(), tag);
        return look(id).map(|look| Paint { look, colors: Some([c, c]), fluids: Vec::new(), shown: None, spice: Vec::new(), parts: Vec::new(), own: Vec::new() });
    }
    // IEItemColorHandler：条帘 tintindex 1 = COLOR
    if sim::item::name(id) == "strip_curtain" {
        let c = sim::tech::curtain::colour_of(tag);
        return look(id).map(|look| Paint { look, colors: Some([c, c]), fluids: Vec::new(), shown: None, spice: Vec::new(), parts: Vec::new(), own: Vec::new() });
    }
    // SkewerPlateItemRenderer：盘子 + 盘里的串
    if sim::item::name(id) == "skewer_plate" && tag != 0 {
        let items = sim::food::kg::plate_items(&crate::gui::PACKS.read().unwrap(), tag);
        let parts = items
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let p = paint_base(s.id, s.tag, false, At::Gui)?;
                Some((p.look, crate::grilling::plate_slot(items.len(), i, false)? * display(&p.look.fixed, false)))
            })
            .collect();
        return look(id).map(|look| Paint { look, colors: None, fluids: Vec::new(), shown: None, spice: Vec::new(), parts, own: Vec::new() });
    }
    let Some(tier) = sim::backpack::tier(id) else { return look(id).map(|look| Paint { look, colors: None, fluids: Vec::new(), shown: None, spice: Vec::new(), parts: Vec::new(), own: Vec::new() }) };
    let start = backpack_alt();
    let l = sim::backpack::look(tag);
    let look = v.alts.get(start + world::backpack::model_index(tier, l.tanks[0].is_some(), l.tanks[1].is_some(), !worn))?;
    let fluids = (0..2)
        .filter_map(|k| {
            let (fluid, ratio) = l.tanks[k]?;
            (fluid > 0 && ratio > 0.0).then_some(())?;
            let f = v.alts.get(start + 40 + k + if fluid == 2 { 2 } else { 0 })?;
            // 水是 0x3F76E4 色（FluidType 的 tint），岩浆不染
            Some((f, ratio, if fluid == 1 { 0x3F76E4 } else { 0xFFFFFF }))
        })
        .collect();
    Some(Paint { look, colors: Some(sim::backpack::colors(tag)), fluids, shown: None, spice: Vec::new(), parts: Vec::new(), own: Vec::new() })
}

/// 精妙背包的模型在 visuals().alts 里从哪开始。
fn backpack_alt() -> usize {
    static AT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *AT.get_or_init(|| world::visual::alt_models().iter().position(|m| *m == world::backpack::model(0, false, false, true)).unwrap_or(0))
}

/// 按 Paint 画：换色、加上储罐里的液体（按几成从上往下切掉）。
pub fn emit_paint(out: &mut Verts, p: &Paint, m: &Mat4, normal_m: &Mat4, light: [f32; 2], hand: bool) {
    if !p.own.is_empty() {
        emit_quads(out, p.own.iter(), m, normal_m, light, hand, None);
    } else if !p.spice.is_empty() {
        let list: Vec<Quad> = quads(p.look).map(|q| crate::grilling::spice_quad(q, &p.spice)).collect();
        emit_quads(out, list.iter(), m, normal_m, light, hand, None);
    } else {
        emit_quads(out, quads(p.look), m, normal_m, light, hand, p.colors);
    }
    for &(f, ratio, tint) in &p.fluids {
        let cut: Vec<Quad> = quads(f).map(|q| fill(q, ratio, tint)).collect();
        emit_quads(out, cut.iter(), m, normal_m, light, hand, None);
    }
    if let Some((look, colors, at)) = &p.shown {
        emit_quads(out, quads(look), &(*m * *at), normal_m, light, hand, *colors);
    }
    for (look, at) in &p.parts {
        emit_quads(out, quads(look), &(*m * *at), normal_m, light, hand, None);
    }
}

/// 半透明、全亮、整个乘一个颜色（带透明度）画（通用机械能量立方的核心）。
pub fn emit_glow(out: &mut Verts, look: &ItemLook, m: &Mat4, rgba: [f32; 4]) {
    let nm = glam::Mat3::from_mat4(*m).inverse().transpose();
    for q in quads(look) {
        let normal = (nm * Vec3::from(q.shade_normal())).normalize_or_zero().to_array();
        let [tex, layer] = tex_info(q.layer);
        for i in [0, 1, 2, 2, 3, 0] {
            out.glass.push(EntityVertex { pos: m.transform_point3(q.pos[i].into()).to_array(), uv: q.uv[i], normal, color: rgba, light: [1.0, 1.0], info: [tex, layer, 2, 0] });
        }
    }
}

/// 整个模型染一个颜色画（汤锅里的水面、岩浆面）。
pub fn emit_tinted(out: &mut Verts, look: &ItemLook, m: &Mat4, light: [f32; 2], tint: u32) {
    let list: Vec<Quad> = quads(look).map(|q| fill(q, 1.0, tint)).collect();
    emit_quads(out, list.iter(), m, &Mat4::IDENTITY, light, false, None);
}

/// 储罐液体：竖着的面按几成切掉上半截，贴图坐标跟着切。
pub fn fill(q: &Quad, ratio: f32, tint: u32) -> Quad {
    let mut q = *q;
    let (lo, hi) = q.pos.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
    let cut = lo + (hi - lo) * ratio;
    let old = q;
    for i in 0..4 {
        if old.pos[i][1] > cut + 1e-5 {
            // 正下方那个顶点（同 x、z，最低）
            if let Some(j) = (0..4).find(|&j| j != i && (old.pos[j][0] - old.pos[i][0]).abs() < 1e-5 && (old.pos[j][2] - old.pos[i][2]).abs() < 1e-5) {
                let k = ((cut - old.pos[j][1]) / (old.pos[i][1] - old.pos[j][1]).max(1e-6)).clamp(0.0, 1.0);
                q.uv[i] = [old.uv[j][0] + (old.uv[i][0] - old.uv[j][0]) * k, old.uv[j][1] + (old.uv[i][1] - old.uv[j][1]) * k];
            }
            q.pos[i][1] = cut;
        }
    }
    q.tint = (tint >> 16 & 255) | (tint & 0xFF00) | (tint & 255) << 16;
    q
}

fn emit_quads<'a>(out: &mut Verts, list: impl Iterator<Item = &'a Quad>, m: &Mat4, normal_m: &Mat4, light: [f32; 2], hand: bool, colors: Option<[u32; 2]>) {
    let nm = glam::Mat3::from_mat4(*m).inverse().transpose();
    for q in list {
        if q.flags & qflag::INSIDE_OUT != 0 {
            // 原版画物品剔除背面：按变换后的顶点顺序算朝向，看的人在原点（相机相对坐标），背对的不画
            let p: [Vec3; 3] = std::array::from_fn(|i| m.transform_point3(q.pos[i].into()));
            if (p[1] - p[0]).cross(p[2] - p[0]).dot(-p[0]) <= 0.0 {
                continue;
            }
        }
        let normal = normal_m.transform_vector3(nm * Vec3::from(q.shade_normal())).normalize_or_zero().to_array();
        let [r, g, b] = recolor(q, colors);
        let emit = (q.flags >> qflag::EMIT & 15) as f32 / 15.0;
        let [tex, layer] = tex_info(q.layer);
        let list = if q.flags & qflag::TRANSLUCENT != 0 { &mut out.glass } else { &mut out.solid };
        for i in [0, 1, 2, 2, 3, 0] {
            list.push(EntityVertex {
                pos: m.transform_point3(q.pos[i].into()).to_array(),
                uv: q.uv[i],
                normal,
                color: [r, g, b, 1.0],
                light: [light[0].max(emit), light[1].max(emit)],
                info: [tex, layer, 1, hand as u32],
            });
        }
    }
}
