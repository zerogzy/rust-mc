//! 物品栏里的玩家预览（InventoryScreen.renderEntityInInventoryFollowsMouse，原版交互参考 9.2.3）：
//! 跟着鼠标转：xAngle = atan((框中心x − 鼠标x)/40)，yAngle 同理；身体 180 + xAngle·20°，头 xAngle·20°，俯仰 −yAngle·20°；
//! 整体 rotZ(π)·rotX(yAngle·20°)，缩放 GUI缩放 × size（z 取负），平移 (0, 身高/2 + 0.0625, 0)；满亮度；ENTITY_IN_UI 两盏灯。
//! 原版先画到离屏纹理再贴回来，这里用 CPU 光栅器画成图。

use glam::{DQuat, DVec3, Mat4, Vec3};
use sim::player::Player;

use super::Gui;
use super::atlas::Rect;
use super::canvas::Canvas;
use super::raster::{Canvas as Raster, Texture, V};

const L0: Vec3 = Vec3::new(0.140_028, -0.700_140, 0.700_140);
const L1: Vec3 = Vec3::new(-0.196_116, -0.980_581, 0.0);

/// 解出来的 GeckoLib 贴图（宽、高、RGBA），按路径缓存。
fn geo_texture(path: &str) -> Option<std::sync::Arc<(u32, u32, Vec<u8>)>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Arc<(u32, u32, Vec<u8>)>>>>> = OnceLock::new();
    let mut c = CACHE.get_or_init(Default::default).lock().unwrap();
    c.entry(path.to_string())
        .or_insert_with(|| {
            let img = assets::decode_png(&crate::bones::file(path)?).ok()?;
            Some(Arc::new((img.width, img.height, img.pixels)))
        })
        .clone()
}

/// 挪到原点、身体朝 `body` 的同一个人。披风照原来的样子：原版先按真的位置和朝向算好披风的角度，再换朝向。
pub(crate) fn at_origin(player: &Player, body: f32) -> Player {
    let mut p = player.clone();
    let d = DQuat::from_rotation_y((player.y_body_rot - body).to_radians() as f64) * (player.cloak - player.pos);
    (p.pos, p.old_pos) = (DVec3::ZERO, DVec3::ZERO);
    (p.cloak, p.cloak_o) = (d, d);
    (p.y_body_rot, p.y_body_rot_o) = (body, body);
    p
}

pub struct Preview {
    rect: Option<(u32, u32, Rect)>,
}

impl Preview {
    pub fn new() -> Self {
        Self { rect: None }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(&mut self, gui: &mut Gui, cv: &mut Canvas, b: [f32; 4], size: f32, mouse: (f32, f32), player: &Player, held: Option<sim::item::Stack>, gear: crate::curio::Gear, skin: Option<&crate::skins::Wardrobe>) {
        let Some(skin) = skin else { return };
        let scale = gui.scale as f32;
        let (w, h) = (((b[2] - b[0]) * scale) as u32, ((b[3] - b[1]) * scale) as u32);
        if w == 0 || h == 0 {
            return;
        }
        let cx = (b[0] + b[2]) / 2.0;
        let cy = (b[1] + b[3]) / 2.0;
        let xa = ((cx - mouse.0) / 40.0).atan();
        let ya = ((cy - mouse.1) / 40.0).atan();
        let body = 180.0 + xa * 20.0;
        let mut p = at_origin(player, body);
        // 26.3 的 renderState.yRot 是头相对身子的角度：头和身子朝同一边再偏 xAngle·20°
        p.y_rot = body + xa * 20.0;
        p.y_head_rot = p.y_rot;
        p.y_head_rot_o = p.y_rot;
        p.x_rot = -ya * 20.0;
        p.gliding = 0;
        let mut verts = crate::blockitem::Verts::default();
        crate::player_model::build(&mut verts, &p, 1.0, DVec3::ZERO, crate::player_model::Show::All, 0.0, held, gear, [1.0, 1.0], 0.0, false, &crate::modworld::ModRender::none());
        let k = scale * size;
        let rot = Mat4::from_rotation_z(std::f32::consts::PI) * Mat4::from_rotation_x((ya * 20.0).to_radians());
        let m = Mat4::from_translation(Vec3::new(w as f32 / 2.0, h as f32 / 2.0, 0.0)) * Mat4::from_scale(Vec3::new(k, k, -k)) * Mat4::from_translation(Vec3::new(0.0, 1.8 / 2.0 + 0.0625, 0.0)) * rot;
        let nm = glam::Mat3::from_mat4(m).inverse().transpose();
        let mut r = Raster::new(w, h);
        let skin_t = Texture { w: gfx::SKIN_SHEET, h: gfx::SKIN_SHEET, px: &skin.pixels };
        let solid = verts.solid.len();
        verts.solid.append(&mut verts.glass);
        for (k, tri) in verts.solid.chunks(3).enumerate() {
            if tri.len() < 3 {
                break;
            }
            let n = (nm * Vec3::from(tri[0].normal)).normalize_or_zero();
            let bri = (((L0.dot(n)).max(0.0) + (L1.dot(n)).max(0.0)) * 0.6 + 0.4).min(1.0);
            let vs: Vec<V> = tri
                .iter()
                .map(|e| {
                    let q = m.transform_point3(Vec3::from(e.pos));
                    // 界面的正交投影里 z 越大越近（缩放 z 取负之后，近的是世界里 z 小的那边，看到的是正面）
                    V { x: q.x, y: q.y, z: q.z, u: e.uv[0], v: e.uv[1], c: [bri * e.color[0], bri * e.color[1], bri * e.color[2]] }
                })
                .collect();
            let foil = match tri[0].info[2] >> 8 {
                1 => Some((gui.glint[0].as_slice(), false)),
                2 => Some((gui.glint[1].as_slice(), true)),
                _ => None,
            };
            if tri[0].info[0] == 0 {
                r.tri_foil(&skin_t, vs[0], vs[1], vs[2], false, foil);
            } else if tri[0].info[0] == 3 {
                // 头上戴的旗帜：图案合在图集的格子里
                let Some((px, uv)) = crate::cloth::locate([0, 1, 2].map(|i| [vs[i].u, vs[i].v])) else { continue };
                let v = |i: usize| V { u: uv[i][0], v: uv[i][1], ..vs[i] };
                r.tri(&Texture { w: 64, h: 64, px: &px }, v(0), v(1), v(2), false);
            } else if let Some(t) = gui.icons.texture(tri[0].info[1] | if tri[0].info[0] == 2 { world::visual::BIG } else { 0 }) {
                r.tri_foil(&t, vs[0], vs[1], vs[2], k * 3 >= solid, foil);
            }
        }
        // 身上的 GeckoLib 模型：每根骨头的四边形按骨头矩阵摆好，贴自己的图
        for g in &verts.geos {
            let Some(t) = g.look.path.as_deref().and_then(geo_texture) else { continue };
            let t = Texture { w: t.0, h: t.1, px: &t.2 };
            let model = &g.look.model;
            for (i, b) in model.bones.iter().enumerate() {
                if !g.show.get(i).copied().unwrap_or(false) {
                    continue;
                }
                let bm = m * g.mats[i];
                let bn = glam::Mat3::from_mat4(bm).inverse().transpose();
                for q in model.vertices[b.first as usize * 4..(b.first + b.quads) as usize * 4].chunks(4) {
                    let n = (bn * q[0].normal).normalize_or_zero();
                    let bri = (((L0.dot(n)).max(0.0) + (L1.dot(n)).max(0.0)) * 0.6 + 0.4).min(1.0);
                    let v = |e: &geo::Vertex| {
                        let p = bm.transform_point3(e.pos);
                        V { x: p.x, y: p.y, z: p.z, u: e.uv[0], v: e.uv[1], c: [bri; 3] }
                    };
                    r.tri(&t, v(&q[0]), v(&q[1]), v(&q[2]), false);
                    r.tri(&t, v(&q[0]), v(&q[2]), v(&q[3]), false);
                }
            }
        }
        let rect = match self.rect {
            Some((rw, rh, rect)) if rw == w && rh == h => {
                gui.atlas.update(rect, r.px);
                rect
            }
            _ => {
                let rect = gui.atlas.add_raw(w, h, r.px);
                self.rect = Some((w, h, rect));
                rect
            }
        };
        cv.blit(rect, b[0], b[1], b[2] - b[0], b[3] - b[1]);
    }
}
