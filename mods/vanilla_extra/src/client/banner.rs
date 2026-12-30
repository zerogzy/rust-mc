//! 旗帜的样子：立着的、贴墙的，旗面随时间飘；物品上的图案。
//!
//! 照抄原版 26.3 net/minecraft/client/renderer/blockentity/BannerRenderer.java、
//! model/object/banner/BannerModel.java、BannerFlagModel.java、renderer/special/BannerSpecialRenderer.java
//! 改动：图案层交给引擎叠成一张贴图，不是一层一层画（design.md D3）；背对相机的面不提交。

use crate::banner::{Banner, COLORS, Layer, PATTERNS_IN_JAR, Pattern, TYPE, base_color, layers};
use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::baked::{BakedRegistrar, WorldQuad, WorldTexture};
use modapi::client::block_entity::BlockEntityRendererRegistrar;
use modapi::client::model::{CubeListBuilder, cube_polygons, mth_cos};
use modapi::client::render::{Light, WorldGraphics};
use modapi::client::special_model::{SpecialFace, SpecialModel, SpecialModelRegistrar, TintedLayer};
use modapi::client::worn::WornRegistrar;
use modapi::{IVec3, ItemKey, Registrar, Stack, reg};
use std::f32::consts::PI;
use std::sync::Arc;

/// `DyeColor.getTextureDiffuseColor`，次序同 [`COLORS`]。
pub const DIFFUSE: [u32; 16] = [
    0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432, 0x5E7C16, 0xB02E26, 0x1D1D21,
];
/// 图案最多画几层（`BannerRenderer.MAX_PATTERNS`）。
const MAX_DRAWN: usize = 16;
const SIZE: f32 = 0.666_666_7;

/// 四个角（模型像素）和贴图坐标（一张图是 1）。
type Face = ([Vec3; 4], [[f32; 2]; 4]);

pub(super) fn cube(tex: [i32; 2], at: [f32; 3], size: [f32; 3]) -> Vec<Face> {
    let list = CubeListBuilder::create().tex_offs(tex[0], tex[1]).add_box(at[0], at[1], at[2], size[0], size[1], size[2]);
    list.get_cubes().iter().flat_map(cube_polygons).map(|(c, uv)| (c.map(Vec3::from), uv.map(|t| t.map(|v| v / 64.0)))).collect()
}

/// 立着的或贴墙的一面旗。
struct Model {
    /// 旗杆、横杆。
    frame: Vec<Face>,
    flag: Vec<Face>,
    /// 旗面挂在哪（像素）。
    hang: Vec3,
}

impl Model {
    fn new(standing: bool) -> Self {
        let mut frame = if standing { cube([44, 0], [-1.0, -42.0, -1.0], [2.0, 42.0, 2.0]) } else { Vec::new() };
        let (y, z) = if standing { (-44.0, -1.0) } else { (-20.5, 9.5) };
        frame.extend(cube([0, 42], [-10.0, y, z], [20.0, 2.0, 2.0]));
        let hang = Vec3::new(0.0, y, if standing { 0.0 } else { 10.5 });
        Self { frame, flag: cube([0, 0], [-10.0, 0.0, -2.0], [20.0, 40.0, 1.0]), hang }
    }

    /// 旗面转了 `x_rot` 时的全部四边形：(角, 贴图坐标, 是不是旗面)，还是模型像素。
    fn faces(&self, x_rot: f32) -> impl Iterator<Item = ([Vec3; 4], [[f32; 2]; 4], bool)> + '_ {
        let turn = Mat4::from_translation(self.hang) * Mat4::from_rotation_x(x_rot);
        let flag = self.flag.iter().map(move |(c, uv)| (c.map(|p| turn.transform_point3(p)), *uv, true));
        self.frame.iter().map(|(c, uv)| (*c, *uv, false)).chain(flag)
    }
}

/// `BannerRenderer.extractRenderState` 的 `phase`。
pub fn phase(pos: IVec3, game_time: u64, partial_tick: f32) -> f32 {
    let at = pos.x as i64 * 7 + pos.y as i64 * 9 + pos.z as i64 * 13 + game_time as i64;
    (at.rem_euclid(100) as f32 + partial_tick) / 100.0
}

/// `BannerFlagModel.setupAnim`：旗面绕横杆转多少。
pub fn flag_x_rot(phase: f32) -> f32 {
    (-0.0125 + 0.01 * mth_cos(PI * 2.0 * phase)) * PI
}

/// `BannerRenderer.modelTransformation`；一个角在原点。
fn transformation(degrees: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(0.5, 0.0, 0.5)) * Mat4::from_rotation_y(-degrees.to_radians()) * Mat4::from_scale(Vec3::new(SIZE, -SIZE, -SIZE) / 16.0)
}

/// 方块状态：底色、是不是立着的、转了多少度。
fn state_of(state: modapi::BlockId) -> Option<(u8, bool, f32)> {
    let name = reg().block(state).name;
    let (color, standing) = match name.strip_suffix("_wall_banner") {
        Some(c) => (c, false),
        None => (name.strip_suffix("_banner")?, true),
    };
    let color = COLORS.iter().position(|c| *c == color)? as u8;
    let degrees = if standing {
        reg().get(state, "rotation")?.parse::<f32>().ok()? * 22.5
    } else {
        // `Direction.toYRot`
        match reg().get(state, "facing")? {
            "south" => 0.0,
            "west" => 90.0,
            "north" => 180.0,
            _ => 270.0,
        }
    };
    Some((color, standing, degrees))
}

/// 登记过的贴图。
#[derive(Clone)]
pub(super) struct Textures {
    pub base: WorldTexture,
    /// 次序同 [`PATTERNS_IN_JAR`]。
    patterns: Vec<WorldTexture>,
}

impl Textures {
    /// `entity/<dir>/` 下面的底图和全部图案。
    pub fn register(r: &mut Registrar, dir: &str, base: &str) -> Self {
        let base = r.register_world_texture(&format!("entity/{dir}/{base}"));
        Self { base, patterns: PATTERNS_IN_JAR.iter().map(|p| r.register_world_texture(&format!("entity/{dir}/{p}"))).collect() }
    }

    /// 底色一层，再是各层图案（`submitPatterns`）；贴图没登记过的图案跳过。
    pub fn layers(&self, color: u8, layers: &[Layer]) -> Vec<TintedLayer> {
        let find = |name: &str| PATTERNS_IN_JAR.iter().position(|p| *p == name).map(|i| self.patterns[i]);
        let more = layers.iter().take(MAX_DRAWN).filter_map(|l| {
            let (Pattern::Id(id) | Pattern::Direct { asset_id: id, .. }) = &l.pattern;
            Some(TintedLayer { texture: find(id.strip_prefix("minecraft:")?)?, color: DIFFUSE[l.color as usize] })
        });
        find("base").map(|texture| TintedLayer { texture, color: DIFFUSE[color as usize] }).into_iter().chain(more).collect()
    }
}

/// 戴在头上的旗帜（`CustomHeadLayer`）。
#[derive(Clone)]
pub struct HeadBanner(Arc<(Model, Textures)>);

impl HeadBanner {
    /// `head` 是头那个部件的变换（单位是格）；不是旗帜的不画。
    pub fn submit(&self, g: &mut dyn WorldGraphics, stack: &Stack, head: Mat4, light: Light) {
        let Some(color) = base_color(stack) else { return };
        let (model, t) = &*self.0;
        // CustomHeadLayer.translateToHead
        let at = head * Mat4::from_translation(Vec3::new(0.0, -0.25, 0.0)) * Mat4::from_rotation_y(PI) * Mat4::from_scale(Vec3::new(0.625, -0.625, -0.625));
        // template_banner 的 display.head
        let at = at * Mat4::from_translation(Vec3::new(0.0, 16.0, 7.0) / 16.0) * Mat4::from_rotation_y(PI) * Mat4::from_scale(Vec3::splat(1.5)) * Mat4::from_translation(Vec3::splat(-0.5));
        // 物品栏里的小人不是从原点看的，背面也交
        draw(g, model, flag_x_rot(0.0), at * transformation(0.0), light, t, &t.layers(color, &layers(stack)), false);
    }
}

/// 部件自己的变换（`ModelPart.translateAndRotate`），像素换成格。
pub fn part_transform(at: Vec3, x_rot: f32, y_rot: f32, z_rot: f32) -> Mat4 {
    Mat4::from_translation(at / 16.0) * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, z_rot, y_rot, x_rot))
}

/// `cull`：背对原点（相机）的面不交。
#[allow(clippy::too_many_arguments)]
fn draw(g: &mut dyn WorldGraphics, model: &Model, x_rot: f32, pose: Mat4, light: Light, t: &Textures, layers: &[TintedLayer], cull: bool) {
    for (corners, uv, flag) in model.faces(x_rot) {
        let corners = corners.map(|c| pose.transform_point3(c));
        if cull && (corners[1] - corners[0]).cross(corners[2] - corners[0]).dot(corners[0]) >= 0.0 {
            continue;
        }
        let q = WorldQuad { corners, uv, texture: Some(t.base), color: [1.0; 4], light: Some(light), translucent: false };
        g.face_layered(&q, if flag { layers } else { &[] });
    }
}

/// 返回画头上的旗帜用的，给生物的渲染器。
pub fn register(r: &mut Registrar, items: &[ItemKey]) -> HeadBanner {
    let t = Textures::register(r, "banner", "banner_base");
    let own = t.clone();
    let models = [Model::new(false), Model::new(true)];
    r.register_block_entity_renderer(TYPE, move |g, c| {
        let Some((color, standing, degrees)) = state_of(c.state) else { return };
        let layers = own.layers(color, c.data::<Banner>().map_or(&[], |b| &b.layers));
        let x_rot = flag_x_rot(phase(c.pos, c.game_time, c.partial_tick));
        draw(g, &models[standing as usize], x_rot, c.pose * transformation(degrees), c.light, &own, &layers, true);
    });
    let on_head = HeadBanner(Arc::new((Model::new(true), t.clone())));
    let worn = on_head.clone();
    r.register_worn_layer(move |g, c| {
        if let Some(s) = c.armor[3].as_ref().filter(|_| c.head) {
            let h = &c.model.head;
            worn.submit(g, s, c.pose * part_transform(Vec3::new(h.x, h.y, h.z), h.x_rot, h.y_rot, h.z_rot), c.light);
        }
    });
    for &item in items {
        let t = t.clone();
        let model = Model::new(true);
        r.register_special_model(item, move |s| {
            let at = transformation(0.0);
            let faces = model.faces(flag_x_rot(0.0)).map(|(c, uv, layered)| SpecialFace { corners: c.map(|p| at.transform_point3(p).to_array()), uv, layered }).collect();
            Some(SpecialModel { faces, base: t.base, layers: t.layers(base_color(s)?, &layers(s)) })
        });
    }
    on_head
}
