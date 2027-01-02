//! 物品的模型（手里、地上的掉落物、界面图标共用）：四边形和各处的摆法都来自烘焙好的 ItemLook（原版 items/*.json + models/item）。

use gfx::EntityVertex;
use glam::{EulerRot, Mat4, Quat, Vec3};
use world::visual::{BIG, Display, ItemLook, Quad, qflag, visuals};

#[test]
fn glint_book_default_can_be_removed_and_compass_tracks_lodestone() {
    use sim::{components, item::Stack};
    crate::testkit::with_mods(concat!(module_path!(), "::glint_book_default_can_be_removed_and_compass_tracks_lodestone"), &[&vanilla_extra::MOD], || {
        let mut book = Stack::named("enchanted_book", 1).unwrap();
        assert!(book.has_foil());
        book.comps = components::try_load(r#"{"minecraft:stored_enchantments":{"minecraft:sharpness":2}}"#, usize::MAX).unwrap();
        components::apply(&mut book, &components::Patch::from([("minecraft:enchantment_glint_override".into(), None)]));
        assert!(!book.has_foil());
        let mut compass = Stack::named("compass", 1).unwrap();
        assert!(!compass.has_foil());
        compass.comps = components::try_load(r#"{"minecraft:lodestone_tracker":{}}"#, usize::MAX).unwrap();
        assert!(compass.has_foil());
        assert!(decal(&compass));
        for (value, expected) in [(0, false), (256, true)] {
            components::apply(&mut compass, &components::Patch::from([("minecraft:enchantment_glint_override".into(), Some(sim::commands::nbt::Tag::Int(value)))]));
            assert_eq!(compass.has_foil(), expected);
        }
        assert_eq!(decal_uv([0.75, 0.25, 0.5], 4, false), [0.75 / 16.0, -0.25 / 16.0]);
        assert_eq!(decal_uv([0.75, 0.25, 0.5], 4, true), [0.75 / 12.0, -0.25 / 12.0]);
    });
}

#[test]
fn glint_decal_uses_baked_face_not_shading() {
    for (dir, expected) in [(4, [0.75, -0.25]), (5, [-0.75, -0.25]), (0, [0.5, -0.25])] {
        // bake::extrude 把明暗方向写成 7，低三位才是面的朝向。
        let q = Quad { pos: [[0.75, 0.25, 0.5]; 4], uv: [[0.0; 2]; 4], layer: 0,
            flags: qflag::FLAT | 7 << qflag::SHADE | dir, tint: 0xFF_FFFF, pad: 0 };
        let mut out = Verts::default();
        emit_quads(&mut out, std::iter::once(&q), &Mat4::IDENTITY, &Mat4::IDENTITY, [1.0; 2], false, None, 3);
        assert_eq!(out.solid.len(), 6);
        for v in out.solid {
            let code = v.info[2];
            let got = [code >> 10 & 2047, code >> 21].map(|n| (n as f32 - 1024.0) / 256.0);
            assert_eq!(got, expected);
        }
    }
}

#[test]
fn glint_follows_stack_in_hand_ground_and_gui() {
    crate::testkit::in_child(concat!(module_path!(), "::glint_follows_stack_in_hand_ground_and_gui"), || {
        crate::testkit::install_item_visuals();
        let mut gui = crate::gui::Gui::new(None, None, "en_us");
        for (patch, expected) in [
            ("{}", false),
            (r#"{"minecraft:enchantments":{"minecraft:sharpness":2}}"#, true),
            (r#"{"minecraft:enchantments":{"minecraft:sharpness":2},"minecraft:enchantment_glint_override":false}"#, false),
            (r#"{"minecraft:enchantment_glint_override":true}"#, true),
            (r#"{"minecraft:enchantments":{"minecraft:sharpness":2},"minecraft:enchantment_glint_override":0}"#, false),
            (r#"{"minecraft:enchantment_glint_override":2}"#, true),
        ] {
            let mut s = sim::item::Stack::named("stone", 1).unwrap();
            s.comps = sim::components::try_load(patch, usize::MAX).unwrap();
            for (at, hand) in [(At::Hand, true), (At::Ground, false)] {
                let paint = paint_stack(&s, false, at).unwrap();
                let mut out = Verts::default();
                emit_paint(&mut out, &paint, &Mat4::IDENTITY, &Mat4::IDENTITY, [1.0, 0.0], hand);
                assert_eq!(out.solid.len(), 36);
                assert!(out.solid.iter().all(|v| (v.info[2] & 256 != 0) == expected), "手持={hand}，补丁={patch}");
            }
            for pop in [0.0, 3.0] {
                let mut cv = crate::gui::canvas::Canvas::new(1.0, gui.atlas.white);
                gui.item(&mut cv, s.clone(), 0.0, 0.0, pop);
                assert_eq!(cv.verts.len(), 6);
                assert!(cv.verts.iter().all(|v| (v.layer == -2.0) == expected), "弹起={pop}，补丁={patch}");
                assert_eq!(cv.layer, 0.0);
            }
        }
    });
}

/// 一帧里要画的实体顶点：不透明的和半透明的分开。
#[derive(Default)]
pub struct Verts {
    pub solid: Vec<EntityVertex>,
    pub glass: Vec<EntityVertex>,
    /// 模组当立体模型画的物品（mod-models）：摆在哪（已经含摆放）、光。
    pub solids: Vec<Solid>,
    /// 穿在身上的骨骼模型（WarBorn 护甲）：每根骨头的矩阵已经是画的坐标；不显示的骨头 show = false。
    pub geos: Vec<Geo>,
    /// 模组用世界画图接口画的动物（mod-client-render D3）：动物的数据和摆放矩阵（相对相机、世界朝向，
    /// 代替"挪到位置"，身体朝向画的时候按动物自己的转）。交给 mobs.rs 和世界里的动物一起画。
    pub beasts: Vec<(sim::mob::Mob, Mat4)>,
}

pub struct Geo {
    pub look: std::sync::Arc<crate::bones::Look>,
    pub mats: Vec<Mat4>,
    pub show: Vec<bool>,
    pub light: [f32; 2],
}

pub struct Solid {
    pub stack: sim::item::Stack,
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

/// 四边形的颜色（记号色换成那件物品自己的颜色），0..1。
pub fn recolor(q: &Quad, colors: Option<[u32; 2]>) -> [f32; 3] {
    recolor_tint(q.tint, colors)
}

/// 同 [`recolor`]，只给颜色（0xBBGGRR）：界面里的平面图标没有四边形。
pub fn recolor_tint(tint: u32, colors: Option<[u32; 2]>) -> [f32; 3] {
    if let Some([main, accent]) = colors {
        let c = match tint & 0xFF_FFFF {
            world::visual::MAIN_MARK => Some(main),
            world::visual::ACCENT_MARK => Some(accent),
            _ => None,
        };
        if let Some(c) = c {
            return [c >> 16 & 255, c >> 8 & 255, c & 255].map(|v| v as f32 / 255.0);
        }
    }
    [tint & 255, tint >> 8 & 255, tint >> 16 & 255].map(|v| v as f32 / 255.0)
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

/// 同 [`bounds`]，按内容现拼的面（旗帜、盾牌）也算上（`SpecialModelRenderer.getExtents`）。
pub fn paint_bounds(p: &Paint, m: &Mat4) -> (Vec3, Vec3) {
    if p.own.is_empty() {
        return bounds(p.look, m);
    }
    let at = |q: [f32; 3]| m.transform_point3(q.into());
    p.own.iter().flat_map(|q| q.pos).fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |b, q| (b.0.min(at(q)), b.1.max(at(q))))
}

/// 把物品按矩阵 m 画成实体顶点（法线 = normal_m × 法线，normal_m 由调用者给，用来把相机空间的法线转回世界朝向）。
/// light = (天空, 方块) / 15，hand = 是否第一人称手。
/// 按记号色换色画。
pub fn emit_colored(out: &mut Verts, look: &ItemLook, m: &Mat4, light: [f32; 2], colors: [u32; 2]) {
    emit_quads(out, quads(look), m, &Mat4::IDENTITY, light, false, Some(colors), 0);
}

/// 一串现成的四边形（换过贴图的）。
pub fn emit_list(out: &mut Verts, list: &[Quad], m: &Mat4, light: [f32; 2]) {
    emit_quads(out, list.iter(), m, &Mat4::IDENTITY, light, false, None, 0);
}

pub fn emit(out: &mut Verts, look: &ItemLook, m: &Mat4, normal_m: &Mat4, light: [f32; 2], hand: bool) {
    emit_quads(out, quads(look), m, normal_m, light, hand, None, 0);
}

/// 一件物品要画的样子：模组可以按内容换模型、换色（规格 mod-item-models），别的就是平常的。
pub struct Paint {
    /// 0 无，1 普通物品，3 按面投影的指南针和钟。2 留给盔甲。
    pub foil: u32,
    pub look: &'static ItemLook,
    /// `tintindex` 0、1 的颜色。
    pub colors: Option<[u32; 2]>,
    /// 一起画的别的模型：(模型, 只画下面几成, 颜色)。
    pub fluids: Vec<(&'static ItemLook, f32, u32)>,
    /// 贴在上面的别的物品：(样子, 它的颜色, 在这个模型里摆在哪)。
    pub shown: Vec<(&'static ItemLook, Option<[u32; 2]>, Mat4)>,
    /// 模型里带记号的面，每个 tintindex 换成什么颜色（0xRRGGBB）。
    pub spice: Vec<u32>,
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

/// 物品（编号 + tag）的样子；worn = 穿在身上画的。
pub fn paint(id: world::BlockId, tag: u32, worn: bool) -> Option<Paint> {
    paint_stack(&sim::item::Stack { tag, ..sim::item::Stack::new(id, 1) }, worn, At::Gui)
}

/// 同 paint，按显示位置取样子（物品定义的 display_context：背包里和手上可以不一样）。
pub fn paint_at(id: world::BlockId, tag: u32, worn: bool, at: At) -> Option<Paint> {
    paint_stack(&sim::item::Stack { tag, ..sim::item::Stack::new(id, 1) }, worn, at)
}

/// 同 paint_at，给的是整叠（模组按组件选样子的要用它）。
pub fn paint_stack(s: &sim::item::Stack, worn: bool, at: At) -> Option<Paint> {
    let mut p = modded(s, worn).or_else(|| paint_base(s, at))?;
    p.foil = if !s.has_foil() { 0 } else if decal(s) { 3 } else { 1 };
    if let Some(m) = special_of(s) {
        p.own = special_quads(&m, |base| crate::modworld::layered(base, &m.layers));
    }
    Some(p)
}

/// 模组给这一叠现拼的四边形（`SpecialModelRenderer`）。
pub fn special_of(s: &sim::item::Stack) -> Option<modapi::client::special_model::SpecialModel> {
    modapi::client::special_model::SpecialModels::of(&crate::hooks::shared())?.get(s)
}

/// `full`：底图的编号 → 叠好图案的编号。
pub fn special_quads(m: &modapi::client::special_model::SpecialModel, full: impl Fn(u32) -> u32) -> Vec<Quad> {
    let Some(base) = crate::modworld::sprite(m.base) else { return Vec::new() };
    let full = full(base);
    // 明暗按面自己的朝向（SHADE = 6 以上）
    m.faces.iter().map(|f| Quad { pos: f.corners, uv: f.uv, layer: if f.layered { full } else { base }, flags: 7 << qflag::SHADE, tint: 0xFF_FFFF, pad: 0 }).collect()
}

/// 模组按内容选的样子（规格 mod-item-models）。
fn modded(s: &sim::item::Stack, worn: bool) -> Option<Paint> {
    let look = look_of(s, worn)?;
    let alt = |i: usize| visuals().alts.get(world::visual::MODDED_START + i);
    let (first, more) = look.parts.split_first()?;
    let shown = look
        .shown
        .iter()
        .filter_map(|(s, m)| {
            let p = modded(s, false).or_else(|| paint_base(s, At::Gui))?;
            Some((p.look, p.colors, *m * display(&p.look.fixed, false)))
        })
        .collect();
    // 前两种颜色在 colors 里，记号对不上 spice 的头两格
    let spice = if look.tints.is_empty() { Vec::new() } else { [0xFF_FFFF; 2].into_iter().chain(look.tints).collect() };
    let fluids = more.iter().filter_map(|p| Some((alt(p.model)?, p.fill, p.tints[0]))).collect();
    Some(Paint { foil: 0, look: alt(first.model)?, colors: Some(first.tints), fluids, shown, spice, own: Vec::new() })
}

/// 模组给这一叠选的模型和颜色；没登记过是 None。
pub fn look_of(s: &sim::item::Stack, worn: bool) -> Option<modapi::client::item_model::ItemLook> {
    modapi::client::item_model::ItemModels::of(&crate::hooks::shared())?.look(s, worn, crate::gui::using())
}

fn paint_base(s: &sim::item::Stack, at: At) -> Option<Paint> {
    let (id, v) = (s.id, visuals());
    let look = |id| if at == At::Gui { v.item(id) } else { v.item_at(id, at == At::Ground) };
    if let Some(a) = crate::gui::oily(s.clone()) {
        return v.alts.get(a).map(|look| Paint { foil: 0, look, colors: None, fluids: Vec::new(), shown: Vec::new(), spice: Vec::new(), own: Vec::new() });
    }
    // ModelConveyor：按盖板拼传送带
    if sim::tech::conveyor::conv_named(sim::item::name(id)).is_some() {
        return look(id).map(|look| Paint { foil: 0, look, colors: None, fluids: Vec::new(), shown: Vec::new(), spice: Vec::new(), own: crate::conveyor::item_quads(s) });
    }
    // ModelCoresample：按样本里的矿种拼柱子
    if sim::item::name(id) == "coresample" {
        return look(id).map(|look| Paint { foil: 0, look, colors: None, fluids: Vec::new(), shown: Vec::new(), spice: Vec::new(), own: crate::coresample::quads(s) });
    }
    // IEItemColorHandler：条帘 tintindex 1 = COLOR
    if sim::item::name(id) == "strip_curtain" {
        let c = sim::tech::curtain::colour_of(s);
        return look(id).map(|look| Paint { foil: 0, look, colors: Some([c, c]), fluids: Vec::new(), shown: Vec::new(), spice: Vec::new(), own: Vec::new() });
    }
    look(id).map(|look| Paint { foil: 0, look, colors: None, fluids: Vec::new(), shown: Vec::new(), spice: Vec::new(), own: Vec::new() })
}

/// 把记号色换成给的颜色；没给颜色的层不染（-1 = 白）。
pub fn marked(q: &Quad, spice: &[u32]) -> Quad {
    Quad { tint: marked_tint(q.tint, spice), ..*q }
}

/// 同 [`marked`]，只给颜色（0xBBGGRR）。
pub fn marked_tint(tint: u32, spice: &[u32]) -> u32 {
    let i = (tint & 0xFF_FFFF).wrapping_sub(world::visual::TINT_MARK);
    if i % 0x010001 == 0 && i / 0x010001 < 16 {
        let c = spice.get(i as usize / 0x010001).copied().unwrap_or(0xFF_FFFF);
        return (c >> 16 & 255) | (c & 0xFF00) | (c & 255) << 16;
    }
    tint
}

/// 按 Paint 画：换色、加上储罐里的液体（按几成从上往下切掉）。
pub fn emit_paint(out: &mut Verts, p: &Paint, m: &Mat4, normal_m: &Mat4, light: [f32; 2], hand: bool) {
    if !p.own.is_empty() {
        emit_quads(out, p.own.iter(), m, normal_m, light, hand, None, p.foil);
    } else if !p.spice.is_empty() {
        let list: Vec<Quad> = quads(p.look).map(|q| marked(q, &p.spice)).collect();
        emit_quads(out, list.iter(), m, normal_m, light, hand, p.colors, p.foil);
    } else {
        emit_quads(out, quads(p.look), m, normal_m, light, hand, p.colors, p.foil);
    }
    for &(f, ratio, tint) in &p.fluids {
        let cut: Vec<Quad> = quads(f).map(|q| fill(q, ratio, tint)).collect();
        emit_quads(out, cut.iter(), m, normal_m, light, hand, None, 0);
    }
    for (look, colors, at) in &p.shown {
        emit_quads(out, quads(look), &(*m * *at), normal_m, light, hand, *colors, 0);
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
    emit_quads(out, list.iter(), m, &Mat4::IDENTITY, light, false, None, 0);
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

/// 26.3 CuboidItemModelWrapper.hasSpecialAnimatedTexture。Horizon 的 world_sink 对两种光效用相同坐标。
pub fn decal(s: &sim::item::Stack) -> bool {
    matches!(s.name(), "clock" | "compass" | "recovery_compass") || sim::rules::rules().tag("compasses").contains(&s.id)
}

/// 26.3 VertexConsumer.putBakedQuadWithGlint、SheetedDecalTextureGenerator.setSheetedDecalUv。
/// 已有模型坐标，略掉相抵的姿势和逆姿势。按方向旋转后乘 8/128，第一人称另除以 0.75。
fn decal_uv([x, y, z]: [f32; 3], dir: usize, hand: bool) -> [f32; 2] {
    let xy = match dir {
        0 => [z, -y],
        1 => [-z, -y],
        2 => [x, z],
        3 => [x, -z],
        4 => [x, -y],
        _ => [-x, -y],
    };
    xy.map(|x| x / if hand { 12.0 } else { 16.0 })
}

#[allow(clippy::too_many_arguments)]
fn emit_quads<'a>(out: &mut Verts, list: impl Iterator<Item = &'a Quad>, m: &Mat4, normal_m: &Mat4, light: [f32; 2], hand: bool, colors: Option<[u32; 2]>, foil: u32) {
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
        let ([tex, layer], uv) = crate::cloth::place(q.layer, q.uv);
        let list = if q.flags & qflag::TRANSLUCENT != 0 { &mut out.glass } else { &mut out.solid };
        for i in [0, 1, 2, 2, 3, 0] {
            let mut kind = 1 | (foil << 8);
            // 合成盾牌纹样的图集没有数组层号。保留搬进图集前的坐标，光效不能跟着格子移动。
            let layer = if tex == 3 && foil == 1 {
                let [u, v] = q.uv[i].map(|x| (x.clamp(0.0, 1.0) * 65535.0).round() as u32);
                u | (v << 16)
            } else { layer };
            if foil == 3 {
                // 高 22 位各存一个带偏移的定点数，顶点着色器解出以后再插值。
                let [u, v] = decal_uv(q.pos[i], q.dir(), hand)
                    .map(|x| (1024.0 + x * 4096.0).round().clamp(0.0, 2047.0) as u32);
                kind |= (u << 10) | (v << 21);
            }
            list.push(EntityVertex {
                pos: m.transform_point3(q.pos[i].into()).to_array(),
                uv: uv[i],
                normal,
                color: [r, g, b, 1.0],
                light: [light[0].max(emit), light[1].max(emit)],
                info: [tex, layer, kind, hand as u32],
            });
        }
    }
}
