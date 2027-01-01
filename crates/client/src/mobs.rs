//! 这一帧看得见哪些动物，交给 `modmobs.rs` 摆姿势、画（原版的动物在 `vanilla_mobs.rs`，模组的各自登记）；
//! 还有画在界面里的动物、扔在空中的东西。

use gfx::{MobFrame, MobModels};
use glam::{DVec3, IVec3, Mat4, Quat, Vec3};
use sim::mob::{Kind, Mob};

/// 影子画多远（格）。
const SHADOW: f32 = 48.0;
/// 一只最多几根骨头。
const MAX_JOINTS: usize = 40;
/// 动物的贴图拼在多宽的大图上。
const SKIN: u32 = 1024;

pub struct Herd {
    /// 走到第几刻（带小数）：站着不动也在动的动作用。
    pub clock: f32,
    /// 画在界面里的动物：自己的面（和传给显卡的一样）、皮（宽、高、像素）。
    portraits: Vec<(Kind, Vec<u8>, (u32, u32, Vec<u8>))>,
    /// 原版的动物和模组生物（mod-entities design.md D10）。
    modded: crate::modmobs::ModMobs,
}

fn f32_at(b: &[u8], i: usize) -> f32 {
    f32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

impl Herd {
    /// 用 `hooks::shared()` 里模组登记的层和渲染器加载（mod-entities design.md D10）。
    pub fn load_shared() -> (Self, MobModels) {
        let h = crate::hooks::shared();
        Self::load(modapi::client::entity::EntityRenderContent::of(&h))
    }

    /// 读原版的动物；`content` 有模组登记的层和渲染器时接在后面。
    pub fn load(content: Option<&modapi::client::entity::EntityRenderContent>) -> (Self, MobModels) {
        Self::load_from(content, crate::paths::jar().and_then(|p| assets::Jar::open(&p).ok()).as_mut())
    }

    /// 同 [`Self::load`]，原版动物的贴图从 `jar`（带着它选的资源包）读。
    pub fn load_from(content: Option<&modapi::client::entity::EntityRenderContent>, jar: Option<&mut assets::Jar>) -> (Self, MobModels) {
        // 原版的登记在前，模组给同一种动物登记了渲染器时用模组的
        let mut all = crate::vanilla_mobs::content();
        if let Some(c) = content {
            all.layers.extend(c.layers.iter().cloned());
            all.renderers.extend(c.renderers.iter().cloned());
        }
        let mut models = MobModels { vertices: Vec::new(), skins: gfx::Skin { width: SKIN, height: 0, pixels: Vec::new() } };
        let mut modded = crate::modmobs::ModMobs::load(&all, &mut models.vertices, &mut models.skins, jar).unwrap_or_else(|e| panic!("加载生物模型失败：{e}"));
        // 界面里的动物在处理器上画，面和皮自己留一份
        let mut kinds = modapi::client::menu::MenuScreens::entities(&crate::hooks::shared());
        kinds.push(Kind::Chicken);
        let portraits = kinds.into_iter().filter_map(|kind| {
            let s = modded.still(&sitter(kind, [0.0; 2]), 0.0)?;
            let q = s.quads.start as usize * 96..s.quads.end as usize * 96;
            let ([x, y], [w, h]) = (s.uv.map(|v| v as u32), s.size);
            let skin = &models.skins;
            let px = (y..y + h).flat_map(|y| skin.pixels[((y * skin.width + x) * 4) as usize..][..(w * 4) as usize].iter().copied()).collect();
            Some((kind, models.vertices[q].to_vec(), (w, h, px)))
        });
        let portraits = portraits.collect();
        (Self { clock: 0.0, portraits, modded }, models)
    }

    /// 这一帧要画的动物。
    /// verts = 不是动物模型的东西（手里拿的、身上的火）画进哪。
    /// held = 模组经世界画图接口画的动物（`Verts::beasts`）：动物和进 `EntityRenderer.submit` 时的变换（代替"挪到位置"，身体朝向照样转）。
    #[allow(clippy::too_many_arguments)]
    pub fn frame<'a>(&mut self, verts: &mut crate::blockitem::Verts, list: impl Iterator<Item = &'a Mob>, held: &'a [(Mob, Mat4)], cam_pos: DVec3, cam: &gfx::Camera, aspect: f32, pt: f32, shadow: bool, light: impl Fn(i32, i32, i32) -> (u8, u8), block: impl Fn(IVec3) -> world::BlockId) -> MobFrame {
        let mut out = MobFrame::default();
        let mut verts = crate::modworld::ModWorld { verts, mode: crate::modworld::Mode::Layer, cam_pos };
        let back = cam.view.inverse().transform_vector3(Vec3::Z);
        let tan = (cam.fov_y * 0.5).tan();
        // 视锥侧面的法线长度，把半径换算到切线空间
        let (kx, ky) = ((1.0 + (tan * aspect).powi(2)).sqrt(), (1.0 + tan * tan).sqrt());
        let mut total = 0;
        for (m, place) in list.map(|m| (m, None)).chain(held.iter().map(|(m, t)| (m, Some(*t)))) {
            if m.kind == Kind::Bee && place.is_none() {
                continue; // 见 things.rs
            }
            if m.invisible() {
                continue;
            }
            let pos = m.at(pt as f64);
            let rel = (pos - cam_pos).as_vec3();
            let d2 = rel.length_squared();
            if !crate::drawopts::sees_box(&if m.is_sleeping() { m.bbox().inflate(DVec3::splat(2.0)) } else { m.bbox() }, d2 as f64) || total + 3 > gfx::MAX_MOBS || out.bones.len() + MAX_JOINTS > gfx::MAX_BONES {
                continue;
            }
            let near = shadow && d2 < SHADOW * SHADOW;
            if !near && place.is_none() {
                let h = m.height() as f32;
                let v = cam.view.transform_vector3(rel + Vec3::Y * h * 0.5);
                // 躺着的碰撞箱只有枕头那么大，身子伸在外面
                let r = if m.is_sleeping() { 2.0 } else { h.max(m.width() as f32) * 1.2 };
                let z = -v.z;
                if z < -r || v.x.abs() > z * tan * aspect + r * kx || v.y.abs() > z * tan + r * ky {
                    continue;
                }
            }
            let (s, b) = light(pos.x.floor() as i32, (pos.y + m.height() * 0.5).floor() as i32, pos.z.floor() as i32);
            if m.kind.is_builtin() && !self.modded.has_renderer(m.kind) {
                continue;
            }
            // 发光（发光效果、森罗酒馆“洞察”）：没有描边，画成全亮的
            let light = if m.glowing() { [1.0, 1.0] } else { [s as f32 / 15.0, b as f32 / 15.0] };
            let at = place.or_else(|| m.is_sleeping().then(|| lying(m, rel, block(m.pos.floor().as_ivec3()))));
            total += self.modded.push(m, rel, at, pt, self.clock, near, light, &mut out.bones, &mut verts);
            if m.on_fire() && place.is_none() {
                flames(&mut verts, [m.width() as f32, m.height() as f32], rel, back.x.atan2(back.z), light[0]);
            }
        }
        self.modded.flush(&mut out);
        out
    }

    /// 加载好的原版动物和模组生物（mod-entities design.md D10）。
    #[allow(dead_code)] // 场景测试用
    pub(crate) fn modded(&self) -> &crate::modmobs::ModMobs {
        &self.modded
    }

    /// 界面里跟着鼠标转的动物（renderEntityInInventoryFollowsMouse）：w×h 像素的图，一格画成 `k` 像素。look = 鼠标在左 / 上多少（atan 过的）。
    pub fn portrait(&mut self, kind: Kind, w: u32, h: u32, k: f32, look: [f32; 2]) -> Vec<u8> {
        use crate::gui::raster::{Canvas, Texture, V};
        const L: [Vec3; 2] = [Vec3::new(0.140_028, -0.700_140, 0.700_140), Vec3::new(-0.196_116, -0.980_581, 0.0)];
        let mut out = Canvas::new(w, h);
        let m = sitter(kind, look);
        let Some((_, faces, (tw, th, px))) = self.portraits.iter().find(|p| p.0 == kind) else { return out.px };
        let Some(s) = self.modded.still(&m, self.clock) else { return out.px };
        let root = Mat4::from_translation(Vec3::new(w as f32 / 2.0, h as f32 / 2.0, 0.0))
            * Mat4::from_scale(Vec3::new(k, k, -k))
            * Mat4::from_translation(Vec3::new(0.0, m.height() as f32 / 2.0 + 0.0625, 0.0))
            * Mat4::from_rotation_z(std::f32::consts::PI)
            * Mat4::from_rotation_x((look[1] * 20.0).to_radians())
            * Mat4::from_rotation_y((180.0 - m.yaw).to_radians())
            * s.root;
        let skin = Texture { w: *tw, h: *th, px };
        let mats: Vec<(Mat4, glam::Mat3)> = s.bones.iter().map(|b| (root * *b, glam::Mat3::from_mat4(root * *b).inverse().transpose())).collect();
        for q in faces.chunks_exact(96) {
            let v: [V; 4] = std::array::from_fn(|i| {
                let b = &q[i * 24..i * 24 + 24];
                let (m, nm) = &mats[b[23] as usize];
                let p = m.transform_point3(Vec3::new(f32_at(b, 0), f32_at(b, 4), f32_at(b, 8)) / 16.0);
                let n = (*nm * Vec3::new(b[20] as i8 as f32, b[21] as i8 as f32, b[22] as i8 as f32)).normalize_or_zero();
                let c = (L.iter().map(|l| l.dot(n).max(0.0)).sum::<f32>() * 0.6 + 0.4).min(1.0);
                V { x: p.x, y: p.y, z: p.z, u: f32_at(b, 12) / *tw as f32, v: f32_at(b, 16) / *th as f32, c: [c; 3] }
            });
            out.quad(&skin, v, false);
        }
        out.px
    }
}

/// 躺在床上的摆放（`LivingEntityRenderer.submit`、`setupRotations` 里 `Pose.SLEEPING` 的那几句）：往床尾挪到头在枕头上，
/// 顺着床平躺。`bed` 是床头那一格的方块，不是床的照身体朝向。
fn lying(m: &Mob, rel: Vec3, bed: world::BlockId) -> Mat4 {
    let r = world::blocks::reg();
    let to_head = r.get(bed, "facing").filter(|_| r.get(bed, "part").is_some()).map(|_| sim::place::vec(sim::place::facing_of(bed)));
    let (shift, angle) = match to_head {
        Some(d) => (
            -d.as_vec3() * (m.standing_eye_height() as f32 - 0.1),
            // sleepDirectionToRotation
            match (d.x, d.z) {
                (0, 1) => 90.0,
                (0, -1) => 270.0,
                (1, 0) => 180.0,
                _ => 0.0,
            },
        ),
        None => (Vec3::ZERO, m.yaw),
    };
    Mat4::from_translation(rel + shift) * Mat4::from_rotation_y(f32::to_radians(angle)) * Mat4::from_rotation_z(f32::to_radians(90.0)) * Mat4::from_rotation_y(f32::to_radians(270.0))
}

/// 界面里站着的一只，朝着鼠标：`xa`、`ya` 是鼠标在左 / 上多少（atan 过的）。
fn sitter(kind: Kind, [xa, ya]: [f32; 2]) -> Mob {
    let mut m = Mob::default();
    (m.kind, m.on_ground, m.peck) = (kind, true, 200);
    (m.yaw, m.head, m.pitch) = (180.0 + xa * 20.0, 180.0 + xa * 40.0, -ya * 20.0);
    (m.yaw_o, m.head_o, m.pitch_o) = (m.yaw, m.head, m.pitch);
    m.health = m.max_hp();
    m
}

/// 身上着的火（FlameFeatureRenderer）：几层火苗叠上去，绕着竖直的轴朝向相机。
fn flames(g: &mut crate::modworld::ModWorld, [width, height]: [f32; 2], rel: Vec3, yaw: f32, sky: f32) {
    use modapi::client::baked::{WorldQuad, WorldTexture};
    use modapi::client::render::WorldGraphics;
    let s = width * 1.4;
    let mut h = height / s;
    let at = Mat4::from_translation(rel) * Mat4::from_scale(Vec3::splat(s)) * Mat4::from_rotation_y(yaw) * Mat4::from_translation(Vec3::Z * (0.3 - h.trunc() * 0.02));
    let (mut r, mut y, mut z) = (0.5, 0.0, 0.0);
    for i in 0.. {
        if h <= 0.0 {
            break;
        }
        let (u0, u1) = if i / 2 % 2 == 0 { (1.0, 0.0) } else { (0.0, 1.0) };
        let corners = [Vec3::new(-r, y, z), Vec3::new(r, y, z), Vec3::new(r, 1.4 + y, z), Vec3::new(-r, 1.4 + y, z)].map(|p| at.transform_point3(p));
        let texture = Some(WorldTexture(if i % 2 == 0 { "block/fire_0" } else { "block/fire_1" }));
        g.face(&WorldQuad { corners, uv: [[u1, 1.0], [u0, 1.0], [u0, 0.0], [u1, 0.0]], texture, color: [1.0; 4], light: Some([sky, 1.0]), translucent: false });
        h -= 0.45;
        y += 0.45;
        r *= 0.9;
        z -= 0.03;
    }
}

/// 扔在空中的蛋、土块（ThrownItemRenderer：朝着相机）。
pub fn shots(out: &mut crate::blockitem::Verts, hooks: &modapi::Hooks, list: &[sim::mob::Shot], cam_pos: DVec3, cam_q: Quat, pt: f32, light: impl Fn(i32, i32, i32) -> (u8, u8)) {
    let own = modapi::client::thrown::ThrownRenderers::of(hooks);
    for s in list {
        let p = s.old.lerp(s.pos, pt as f64);
        let (a, b) = light(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
        // 着火的箭：火苗，自己也是亮的（EntityRenderer.getBlockLightLevel）
        let burning = s.arrow.clone().is_some_and(|a| a.fire > 0);
        let b = if burning { 15 } else { b };
        if burning {
            let back = cam_q * Vec3::Z;
            let mut g = crate::modworld::ModWorld { verts: out, mode: crate::modworld::Mode::Layer, cam_pos };
            flames(&mut g, [0.5; 2], (p - cam_pos).as_vec3(), back.x.atan2(back.z), a as f32 / 15.0);
        }
        // 登记过的自己画（箭：ArrowRenderer）
        let stack = sim::item::Stack::new(s.item, 1);
        if let Some(f) = own.and_then(|o| o.get(stack.name())) {
            let turn = |a: f32, b: f32| a + ((b - a + 180.0).rem_euclid(360.0) - 180.0) * pt;
            let rot = s.arrow.as_ref().map_or([0.0; 2], |a| [turn(a.x_rot_o, a.x_rot), turn(a.y_rot_o, a.y_rot)]);
            let (color, shake) = s.arrow.as_ref().map_or((-1, 0.0), |a| (a.color, a.shake as f32 - pt));
            let ctx = modapi::client::thrown::ThrownRenderCtx { item: stack, age: pt, pose: Mat4::from_translation((p - cam_pos).as_vec3()), rot, color, shake, light: [a as f32 / 15.0, b as f32 / 15.0] };
            f(&mut crate::modworld::ModWorld { verts: out, mode: crate::modworld::Mode::Layer, cam_pos }, &ctx);
            continue;
        }
        let Some(look) = world::visual::visuals().item(s.item) else { continue };
        let m = Mat4::from_translation((p - cam_pos).as_vec3()) * Mat4::from_quat(cam_q) * crate::blockitem::display(&look.ground, false);
        crate::blockitem::emit(out, look, &m, &Mat4::IDENTITY, [a as f32 / 15.0, b as f32 / 15.0], false);
    }
}
