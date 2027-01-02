//! 模组在世界里画东西，client 这边的事（openspec 变更 mod-client-render，design.md D2～D6）。
//!
//! - [`ModRender`]：画手、画玩家模型、算姿势时要的模组上下文（注册的内容和只读的玩家数据），由调用处传进来。
//! - [`ModWorld`]：世界画图接口 [`WorldGraphics`] 的实现，往这一帧的 [`Verts`] 里追加顶点；分画手事件里和层里两种场合。
//! - [`render_state`]：从玩家现算渲染状态 [`HumanoidRenderState`]。

use crate::blockitem::Verts;
use glam::{DVec3, Mat4};
use modapi::Stack;
use modapi::client::LocalPlayer;
use modapi::client::render::{HumanoidRenderState, ItemDisplayContext, Light, Mob, RenderContent, WorldGraphics};
use sim::player::Player;
use world::BlockId;

/// 画手、画玩家模型、算姿势时要的模组上下文。
pub struct ModRender<'a> {
    /// 模组注册的世界渲染内容（`RenderContent::of(&hooks)`）。
    pub content: &'a RenderContent,
    /// 只读的玩家数据（客户端是 `modclient::ClientPlayer`）。
    pub player: &'a dyn LocalPlayer,
    /// 这次画玩家模型时调不调模组的层：只有世界里的第三人称（`camera.rs` 画自己）是真；
    /// 物品栏里的小人、真实第一人称的身体、影子、旁观模式都不调（design.md D4 和 Non-Goals）。
    pub layers: bool,
}

impl ModRender<'static> {
    /// 没有模组内容（测试、工具）：不触发事件、不调层和姿势处理器。
    pub fn none() -> ModRender<'static> {
        static EMPTY: std::sync::LazyLock<RenderContent> = std::sync::LazyLock::new(RenderContent::default);
        ModRender { content: &EMPTY, player: &NoPlayer, layers: false }
    }
}

/// 没有玩家数据时（[`ModRender::none`]）给的：满血满饥饿、手上是空的、没搬东西。
struct NoPlayer;

impl LocalPlayer for NoPlayer {
    fn food_level(&self) -> i32 {
        20
    }
    fn saturation(&self) -> f32 {
        5.0
    }
    fn exhaustion(&self) -> f32 {
        0.0
    }
    fn health(&self) -> f32 {
        20.0
    }
    fn max_health(&self) -> f32 {
        20.0
    }
    fn absorption(&self) -> f32 {
        0.0
    }
    fn main_hand(&self) -> Option<Stack> {
        None
    }
    fn off_hand(&self) -> Option<Stack> {
        None
    }
    fn can_hurt(&self) -> bool {
        true
    }
    fn has_effect(&self, _: modapi::Effect) -> bool {
        false
    }
    fn can_eat(&self, always: bool) -> bool {
        always
    }
    fn peaceful(&self) -> bool {
        false
    }
    fn natural_regeneration(&self) -> bool {
        true
    }
}

/// 世界画图接口在哪种场合下用。
pub enum Mode {
    /// 画手之前的事件里：方块和物品带"手"的标记（用手的投影、深度压到最前），法线转回世界朝向；
    /// `to_world` 是相机空间 → 世界朝向（`Hands::base` 的第二个返回值）。
    Hand { to_world: Mat4 },
    /// 玩家模型的层里：矩阵已经是相对相机、世界朝向的。
    Layer,
}

/// 世界画图接口的客户端实现（design.md D3）：往这一帧的顶点里追加，画的动物记进 `Verts::beasts`。
pub struct ModWorld<'a> {
    pub verts: &'a mut Verts,
    pub mode: Mode,
    /// 相机在世界里的位置（画动物时用来把矩阵的平移换回世界坐标，取光照、算远近）。
    pub cam_pos: DVec3,
}

impl WorldGraphics for ModWorld<'_> {
    fn block(&mut self, state: BlockId, pose: Mat4, light: Light) {
        match &self.mode {
            Mode::Hand { to_world } => crate::live::block_hand(self.verts, state, pose, to_world, light),
            Mode::Layer => crate::live::block(self.verts, state, glam::IVec3::ZERO, pose, light, 0.0),
        }
    }

    /// 照 `ItemStackRenderState.submit` → `ItemRenderer`：先套显示场合的摆法（`None` 不套），再平移 -0.5 让模型以原点为中心。
    /// 物品自己的摆法里已经含了 -0.5（`blockitem::display`）。
    fn item(&mut self, stack: &Stack, display: ItemDisplayContext, pose: Mat4, light: Light) {
        use crate::blockitem::{At, display as transform, emit_paint, paint_stack};
        if crate::modmodels::is_solid(stack.id) {
            let at = pose * crate::modmodels::display(stack, display);
            let at = if let Mode::Hand { to_world } = &self.mode { *to_world * at } else { at };
            self.verts.solids.push(crate::blockitem::Solid { stack: stack.clone(), at, light });
            return;
        }
        let Some(look) = paint_stack(stack, false, if display == ItemDisplayContext::Ground { At::Ground } else { At::Hand }) else { return };
        let d = match display {
            ItemDisplayContext::ThirdPersonRightHand => Some((&look.third[0], false)),
            ItemDisplayContext::ThirdPersonLeftHand => Some((&look.third[1], true)),
            ItemDisplayContext::FirstPersonRightHand => Some((&look.first[0], false)),
            ItemDisplayContext::FirstPersonLeftHand => Some((&look.first[1], true)),
            ItemDisplayContext::Gui => Some((&look.gui, false)),
            ItemDisplayContext::Ground => Some((&look.ground, false)),
            ItemDisplayContext::Fixed => Some((&look.fixed, false)),
            ItemDisplayContext::Head => Some((&look.head, false)),
            ItemDisplayContext::OnShelf => Some((&look.shelf, false)),
            ItemDisplayContext::None => None,
        };
        let m = pose * d.map_or(Mat4::from_translation(glam::Vec3::splat(-0.5)), |(d, left)| transform(d, left));
        match &self.mode {
            Mode::Hand { to_world } => emit_paint(self.verts, &look, &m, to_world, light, true),
            Mode::Layer => emit_paint(self.verts, &look, &m, &Mat4::IDENTITY, light, false),
        }
    }

    fn armor_foil_face(&mut self, q: &modapi::client::baked::WorldQuad) {
        let first = self.verts.solid.len();
        self.face(q);
        for v in &mut self.verts.solid[first..] {
            v.info[2] |= 512;
        }
    }

    fn face(&mut self, q: &modapi::client::baked::WorldQuad) {
        let Mode::Layer = self.mode else { return };
        let normal = (q.corners[1] - q.corners[0]).cross(q.corners[2] - q.corners[0]).normalize_or(glam::Vec3::Y).to_array();
        let shade = if q.light.is_some() { 3 } else { 2 };
        let mut uv = q.uv;
        let info = match q.texture {
            None => [4, 0, shade, 0],
            Some(t) => {
                let Some(&(layer, size)) = crate::entities::SPRITES.get().and_then(|s| s.get(t.0)) else { return };
                let [kind, layer] = crate::blockitem::tex_info(layer);
                // 超出一张图的要重复；大图的数组没有会重复的采样器
                let repeat = q.uv.iter().flatten().any(|v| !(0.0..=1.0).contains(v));
                if !repeat {
                    uv = in_layer(uv, size);
                }
                [if repeat { 6 } else { kind }, layer, shade, 0]
            }
        };
        let out = if q.translucent { &mut self.verts.glass } else { &mut self.verts.solid };
        out.extend([0, 1, 2, 2, 3, 0].map(|i| gfx::EntityVertex { pos: q.corners[i].to_array(), uv: uv[i], normal, color: q.color, light: q.light.unwrap_or([1.0, 1.0]), info }));
    }

    fn face_layered(&mut self, q: &modapi::client::baked::WorldQuad, layers: &[modapi::client::special_model::TintedLayer]) {
        let Mode::Layer = self.mode else { return };
        let Some(base) = q.texture.and_then(sprite) else { return };
        let ([kind, layer], uv) = crate::cloth::place(layered(base, layers), q.uv);
        let normal = (q.corners[1] - q.corners[0]).cross(q.corners[2] - q.corners[0]).normalize_or(glam::Vec3::Y).to_array();
        let light = q.light.unwrap_or([1.0, 1.0]);
        // 明暗照实体的（原版的方块实体用实体的着色器）
        self.verts.solid.extend([0, 1, 2, 2, 3, 0].map(|i| gfx::EntityVertex { pos: q.corners[i].to_array(), uv: uv[i], normal, color: q.color, light, info: [kind, layer, 1, 0] }));
    }

    fn standalone(&mut self, m: modapi::client::baked::StandaloneModel, pose: Mat4, light: Light) {
        let Mode::Layer = self.mode else { return };
        let Some(look) = world::visual::visuals().alts.get(world::visual::MODDED_START + m.0) else { return };
        let from = self.verts.solid.len();
        crate::blockitem::emit(self.verts, look, &pose, &Mat4::IDENTITY, light, false);
        self.verts.solid[from..].iter_mut().for_each(|v| v.info[2] = 3);
    }

    fn standalone_tinted(&mut self, m: modapi::client::baked::StandaloneModel, pose: Mat4, light: Light, tints: [u32; 2]) {
        let Mode::Layer = self.mode else { return };
        let Some(look) = world::visual::visuals().alts.get(world::visual::MODDED_START + m.0) else { return };
        let (a, b) = (self.verts.solid.len(), self.verts.glass.len());
        crate::blockitem::emit_colored(self.verts, look, &pose, light, tints);
        self.verts.solid[a..].iter_mut().chain(&mut self.verts.glass[b..]).for_each(|v| v.info[2] = 3);
    }

    fn geo_model(&mut self, m: &modapi::client::geo_model::GeoModel, bones: &[Mat4], shown: &[bool], light: Light) {
        let Some(look) = crate::bones::modded(m) else { return };
        // 画的时候按骨头的下标取，少给的当没有这根
        let n = look.model.bones.len();
        let mats: Vec<Mat4> = (0..n).map(|i| bones.get(i).copied().unwrap_or(Mat4::IDENTITY)).collect();
        let show = (0..n).map(|i| i < bones.len() && shown.get(i).copied().unwrap_or(true)).collect();
        let mats = match &self.mode {
            Mode::Hand { to_world } => mats.into_iter().map(|b| *to_world * b).collect(),
            Mode::Layer => mats,
        };
        self.verts.geos.push(crate::blockitem::Geo { look, mats, show, light });
    }

    /// 记进 `Verts::beasts`，mobs.rs 和世界里的动物一起画（身体朝向按动物自己的转）。
    /// 动物的位置挪到矩阵的平移那里（换回世界坐标），光照和远近按那里算。
    fn entity(&mut self, mob: &Mob, pose: Mat4) {
        let place = match &self.mode {
            Mode::Hand { to_world } => *to_world * pose,
            Mode::Layer => pose,
        };
        let mut m = mob.clone();
        let at = self.cam_pos + place.w_axis.truncate().as_dvec3();
        (m.pos, m.old) = (at, at);
        self.verts.beasts.push((m, place));
    }
}

/// 登记过的贴图在贴图数组里的编号。
pub fn sprite(t: modapi::client::baked::WorldTexture) -> Option<u32> {
    crate::entities::SPRITES.get()?.get(t.0).map(|s| s.0)
}

/// `base` 上叠好 `layers` 的贴图编号；没有层时就是底图。没烘出来的层跳过。
pub fn layered(base: u32, layers: &[modapi::client::special_model::TintedLayer]) -> u32 {
    if layers.is_empty() {
        return base;
    }
    crate::cloth::layered(base, &tinted(layers))
}

fn tinted(layers: &[modapi::client::special_model::TintedLayer]) -> Vec<(u32, u32)> {
    layers.iter().filter_map(|l| Some((sprite(l.texture)?, l.color))).collect()
}

/// 物品上叠好图案的那张图，给画图标的用。
pub fn layered_image(m: &modapi::client::special_model::SpecialModel) -> Option<Vec<u8>> {
    crate::cloth::image(sprite(m.base)?, &tinted(&m.layers))
}

/// 一张图里的坐标换成它那一层里的：`size` 是图占这一层的几分之几（32×32 的图放在 64×64 的层里是一半）。
fn in_layer(uv: [[f32; 2]; 4], size: [f32; 2]) -> [[f32; 2]; 4] {
    uv.map(|[u, v]| [u * size[0], v * size[1]])
}

/// 从玩家现算渲染状态（design.md D6，照 26.3 `HumanoidMobRenderer.extractHumanoidRenderState`）：
/// `is_crouching` 是姿势为潜行（`Entity.isCrouching`），`is_visually_swimming` 是姿势为趴着（原版 `Pose.SWIMMING`，
/// `Entity.isVisuallySwimming`），`is_fall_flying` 是在滑翔，`swim_amount` 是这一帧的游泳过渡。
pub fn render_state<'a>(p: &Player, pt: f32, player: &'a dyn LocalPlayer) -> HumanoidRenderState<'a> {
    HumanoidRenderState { is_crouching: p.is_crouching_pose(), is_fall_flying: p.gliding > 0, is_visually_swimming: p.is_crawling_pose(), swim_amount: p.swim_amount_at(pt), player }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 图比一层小时，一张图仍然是 0 到 1：不换算的话 32×32 的贴图会放大一倍取样，取到别的部件上。
    #[test]
    fn 小图按占的那一块取() {
        let whole = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]];
        assert_eq!(in_layer(whole, [1.0, 1.0]), whole);
        assert_eq!(in_layer(whole, [1.0, 0.5]), [[0.0, 0.0], [0.0, 0.5], [1.0, 0.5], [1.0, 0.0]]);
        assert_eq!(in_layer([[0.25, 0.5]; 4], [0.5, 0.5]), [[0.125, 0.25]; 4]);
    }
}
