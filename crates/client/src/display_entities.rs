//! 展示实体的画面（openspec 变更 commands-entity-data design.md D8），照原版 26.3 `client/renderer/entity/DisplayRenderer`：
//! `block_display` 画方块模型，`item_display` 画物品模型，`text_display` 画字和底色；先转到实体的朝向（`billboard` 四种），
//! 再乘 `transformation`。插值、亮度、阴影、发光描边、视距没做。

use crate::blockitem::{self, Verts};
use crate::gui::Gui;
use glam::{DVec3, EulerRot, Mat4, Quat, Vec3};
use sim::commands::{Thing, ThingKind};
use sim::item::Stack;
use world::BlockId;

/// 一个展示实体画什么。
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Block(BlockId),
    /// 物品和摆法（`item_display` 的值）。
    Item(Stack, String),
    Text(Label),
}

/// `text_display` 的字。
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub text: String,
    /// 0xRRGGBB；没写是白的。
    pub color: Option<u32>,
    pub line_width: i32,
    /// ARGB，0 = 不画底。
    pub background: u32,
    /// 0..=255。
    pub opacity: u8,
    pub shadow: bool,
    /// "center" | "left" | "right"
    pub align: String,
}

/// 这一帧要画的一个展示实体。
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub shape: Shape,
    /// 实体的位置。
    pub pos: DVec3,
    /// 朝向 × `transformation`：模型空间 → 以实体位置为原点的世界朝向。
    pub m: Mat4,
}

/// `DisplayRenderer.calculateOrientation`。`cam`：镜头的 (偏航, 俯仰)，度。
fn orientation(t: &Thing, cam: (f32, f32)) -> Quat {
    let (yaw, pitch) = match t.str("billboard") {
        "horizontal" => (t.yaw, -cam.1),
        "vertical" => (cam.0 - 180.0, t.pitch),
        "center" => (cam.0 - 180.0, -cam.1),
        _ => (t.yaw, t.pitch),
    };
    Quat::from_euler(EulerRot::YXZ, -yaw.to_radians(), pitch.to_radians(), 0.0)
}

/// 命令实体里要画的那些：`marker`、`interaction` 不画；没有东西可画的（空气、没有物品）也不画。
/// `pt`：两刻之间走到哪了，骑着东西的照它补。
pub fn collect<'a>(things: impl IntoIterator<Item = &'a Thing>, cam: (f32, f32), pt: f32, back: u32) -> Vec<Shown> {
    things
        .into_iter()
        .filter_map(|t| {
            let shape = match t.kind {
                ThingKind::BlockDisplay => Shape::Block(t.block().filter(|b| *b != world::AIR)?),
                ThingKind::ItemDisplay => Shape::Item(t.item()?, t.str("item_display").to_string()),
                ThingKind::TextDisplay => {
                    let (text, color) = t.text();
                    Shape::Text(Label {
                        text,
                        color,
                        line_width: t.int("line_width"),
                        background: if t.int("default_background") != 0 { back } else { t.int("background") as u32 },
                        opacity: t.int("text_opacity") as u8,
                        shadow: t.int("shadow") != 0,
                        align: t.str("alignment").to_string(),
                    })
                }
                ThingKind::Marker | ThingKind::Interaction => return None,
            };
            // 缩放是 0 的矩阵拆开、写得太大的数会算出 NaN：画不出来，跳过
            let m = Mat4::from_quat(orientation(t, cam)) * t.matrix();
            m.is_finite().then_some(Shown { shape, pos: t.pos - t.slide * (1.0 - pt as f64), m })
        })
        .collect()
}

/// 画进这一帧的实体顶点里。
pub fn emit(out: &mut Verts, shown: &[Shown], gui: &mut Gui, cam_pos: DVec3, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    for s in shown {
        let p = s.pos.floor().as_ivec3();
        let (sky, block) = light(p.x, p.y, p.z);
        let lit = [sky as f32 / 15.0, block as f32 / 15.0];
        let m = Mat4::from_translation((s.pos - cam_pos).as_vec3()) * s.m;
        match &s.shape {
            Shape::Block(id) => crate::live::block(out, *id, p, m, lit, 0.0),
            Shape::Item(stack, how) => {
                let Some(paint) = blockitem::paint_stack(stack, false, blockitem::At::Ground) else { continue };
                let look = paint.look;
                // ItemTransform：`none` 不变换
                let place = match how.as_str() {
                    "gui" => blockitem::display(&look.gui, false),
                    "ground" => blockitem::display(&look.ground, false),
                    "fixed" => blockitem::display(&look.fixed, false),
                    "head" => blockitem::display(&look.head, false),
                    "on_shelf" => blockitem::display(&look.shelf, false),
                    "firstperson_righthand" => blockitem::display(&look.first[0], false),
                    "firstperson_lefthand" => blockitem::display(&look.first[1], true),
                    "thirdperson_righthand" => blockitem::display(&look.third[0], false),
                    "thirdperson_lefthand" => blockitem::display(&look.third[1], true),
                    _ => Mat4::from_translation(Vec3::splat(-0.5)),
                };
                // ItemDisplayRenderer：先绕 Y 转半圈
                let at = m * Mat4::from_rotation_y(std::f32::consts::PI) * place;
                blockitem::emit_paint(out, &paint, &at, &Mat4::IDENTITY, lit, false);
            }
            Shape::Text(label) => text(out, gui, label, m, lit),
        }
    }
}

/// `TextDisplayRenderer.submitInner`
fn text(out: &mut Verts, gui: &mut Gui, l: &Label, m: Mat4, lit: [f32; 2]) {
    let lines = gui.wrap(&l.text, l.line_width.max(1) as f32);
    let widths: Vec<f32> = lines.iter().map(|s| gui.text_width(s)).collect();
    let width = widths.iter().copied().fold(0.0f32, f32::max);
    let height = lines.len() as f32 * 10.0 - 1.0;
    // 绕 Y 转半圈再缩放 (-0.025, -0.025, -0.025)：字的像素 → 方块，y 朝下
    let pose = m * Mat4::from_rotation_y(std::f32::consts::PI) * Mat4::from_scale(Vec3::splat(-0.025)) * Mat4::from_translation(Vec3::new(1.0 - width / 2.0, -height, 0.0));
    let mut cv = crate::gui::canvas::Canvas::new(1.0, gui.atlas.white);
    let split = if l.background != 0 {
        cv.fill(-1.0, -1.0, width, height, l.background);
        cv.verts.len()
    } else {
        0
    };
    // 不透明度太低的字原版也不画（Font 里 alpha < 4 当成不透明），这里照数值用
    let alpha = if l.opacity < 4 { 255 } else { l.opacity as u32 };
    let color = alpha << 24 | l.color.unwrap_or(0xFF_FFFF);
    for (i, line) in lines.iter().enumerate() {
        let x = match l.align.as_str() {
            "left" => 0.0,
            "right" => width - widths[i],
            _ => width / 2.0 - widths[i] / 2.0,
        };
        gui.text(&mut cv, line, x, i as f32 * 10.0, color, l.shadow);
    }
    let normal = pose.transform_vector3(Vec3::Z).normalize_or_zero().to_array();
    for (i, v) in cv.verts.iter().enumerate() {
        // 底色在字后面一点，免得和字抢深度
        let z = if i < split { 0.0 } else { 0.03 };
        let vert = gfx::EntityVertex {
            pos: pose.transform_point3(Vec3::new(v.pos[0], v.pos[1], z)).to_array(),
            uv: [v.uv[0] / gfx::ATLAS[0] as f32, v.uv[1] / gfx::ATLAS[1] as f32],
            normal,
            color: v.color,
            light: lit,
            info: [3, 0, 6, 0],
        };
        if i < split { out.glass.push(vert) } else { out.solid.push(vert) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // player-sync / 头顶的名字 / 走动时
    #[test]
    fn text_keeps_no_history() {
        let mut gui = Gui::new(None, None, "en_us");
        let label = Label { text: "hi".into(), color: None, line_width: 200, background: 0x4000_0000, opacity: 255, shadow: false, align: "center".into() };
        let mut out = Verts::default();
        text(&mut out, &mut gui, &label, Mat4::IDENTITY, [1.0, 0.0]);
        assert!(!out.glass.is_empty(), "前提：有底色");
        assert!(out.solid.iter().chain(&out.glass).all(|v| v.info[2] == 6), "字和底色都标成类别 6");
        // 四处着色器认的是同一个标记
        let (entity, taa) = (include_str!("../../gfx/shaders/entity.wgsl"), include_str!("../../../shaders/real_taa.wgsl"));
        assert!(entity.contains("v.info.z == 6u") && entity.contains("o.normal.a = 0.5;"));
        assert!(taa.contains("textureLoad(g_normal, q, 0).a - 0.5"));
        assert!(include_str!("../../../shaders/real_light.wgsl").contains("textureLoad(g_normal, p, 0).a - 0.5"));
    }

    /// `item_display` 的 `head`、`on_shelf` 各用自己的摆法。假模型里前一种往上挪 8，后一种往 z 挪 4；画之前绕 Y 转了半圈。
    #[test]
    fn head_and_shelf_transforms() {
        crate::testkit::in_child(concat!(module_path!(), "::head_and_shelf_transforms"), || {
            crate::testkit::install_item_visuals();
            let stone = Stack::named("stone", 1).expect("有石头");
            for (how, want) in [("none", Vec3::ZERO), ("head", Vec3::new(0.0, 0.5, 0.0)), ("on_shelf", Vec3::new(0.0, 0.0, -0.25))] {
                let shown = [Shown { pos: DVec3::ZERO, m: Mat4::IDENTITY, shape: Shape::Item(stone.clone(), how.into()) }];
                let mut out = Verts::default();
                emit(&mut out, &shown, &mut Gui::new(None, None, "en_us"), DVec3::ZERO, |_, _, _| (15, 0));
                assert_eq!(out.solid.len(), 36);
                let mid = out.solid.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / 36.0;
                assert!(mid.distance(want) < 1e-4, "{how}：{mid}");
            }
        });
    }

    #[test]
    fn billboard_orientation() {
        let line = |nbt: &str| collect(&[Thing::from_nbt(ThingKind::TextDisplay, DVec3::new(1.0, 2.0, 3.0), nbt)], (90.0, 30.0), 1.0, 0x3F00_0000).remove(0);
        // fixed：实体自己的朝向（这里是 0），矩阵就是 transformation
        let s = line(r#"{text:"hi"}"#);
        assert!(s.m.abs_diff_eq(Mat4::IDENTITY, 1e-6), "{:?}", s.m);
        assert_eq!(s.pos, DVec3::new(1.0, 2.0, 3.0));
        // center：偏航 = 镜头 - 180，俯仰 = -镜头
        let s = line(r#"{text:"hi",billboard:"center"}"#);
        let want = Mat4::from_quat(Quat::from_euler(EulerRot::YXZ, -(90.0f32 - 180.0).to_radians(), (-30.0f32).to_radians(), 0.0));
        assert!(s.m.abs_diff_eq(want, 1e-6), "{:?}", s.m);
    }
}
