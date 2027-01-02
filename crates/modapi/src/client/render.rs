//! 模组在世界里画东西的扩展点（openspec 变更 mod-client-render，design.md D1～D7）。
//!
//! 和 [`super`]（界面那一半）一样，这里只有类型、trait 和纯逻辑（层的 id 查重、按顺序调处理器），不碰显卡；
//! 客户端（`crates/client`）实现 [`WorldGraphics`]、在该触发的地方调 [`RenderContent`] 的 `fire_*`。
//!
//! 模组在 `init` 里 `use modapi::client::render::RenderRegistrar;`，然后在 [`Registrar`] 上调：
//!
//! | 方法 | 照的原件 |
//! |---|---|
//! | [`RenderRegistrar::on_render_hand`] | NeoForge `RenderHandEvent` |
//! | [`RenderRegistrar::register_player_layer`] | NeoForge `EntityRenderersEvent.AddLayers` 里给玩家渲染器 `addLayer`（26.3 `RenderLayer.submit`） |
//! | [`RenderRegistrar::on_humanoid_setup_anim`] | Mixin 注入点 `HumanoidModel#setupAnim` 末尾（NeoForge 没有这个事件） |
//!
//! 处理器都是 `Fn + Send + Sync + 'static`，同一种按模组列表的顺序、同一个模组里按注册先后调。
//!
//! 矩阵都是 [`Mat4`]，坐标相对相机（原点在相机，朝向是世界的朝向；画手事件里是手的相机空间，见 [`RenderHand::pose`]）。

use super::LocalPlayer;
use super::animation::{AnimationSlot, PlayerAnimation};
use crate::{Attachments, BlockId, Hooks, Registrar, Stack};

pub use glam::{Mat4, Quat, Vec3};
pub use sim::mob::Mob;

/// 光照：(天空光, 方块光)，各是等级 / 15（0 到 1）。照原版的 packedLight，模组拿到以后原样传给画图接口。
pub type Light = [f32; 2];

/// 哪只手（照 26.3 `InteractionHand`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InteractionHand {
    MainHand,
    OffHand,
}

/// 物品模型的显示场合（照 26.3 `ItemDisplayContext`，成员和顺序一样）。现在客户端只实现了 `None`（不套任何摆法），
/// 别的场合画出来和 `None` 一样，见 `debt.md`。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemDisplayContext {
    None,
    ThirdPersonLeftHand,
    ThirdPersonRightHand,
    FirstPersonLeftHand,
    FirstPersonRightHand,
    Head,
    Gui,
    Ground,
    Fixed,
    OnShelf,
}

/// 世界画图接口（照 26.3 `SubmitNodeCollector` 的几种提交）。画的东西只在这一帧出现，不改世界。
pub trait WorldGraphics {
    /// 方块状态的模型：模型的一个角在原点，占 0 到 1（照 `submitBlockModel`）。
    fn block(&mut self, state: BlockId, pose: Mat4, light: Light);
    /// 物品模型，模型以原点为中心（原版先平移 -0.5）；`display` 是显示场合（照 `ItemStackRenderState.submit`）。
    fn item(&mut self, stack: &Stack, display: ItemDisplayContext, pose: Mat4, light: Light);
    /// 实体：`pose` 是原版进 `EntityRenderer.submit` 时的变换（实体的脚底在原点、还没转身体朝向）。
    /// 画的时候按 `mob` 自己的身体朝向转，位置用 `pose` 的平移（光照也在那里取）；`mob` 在世界里的位置不用。
    fn entity(&mut self, mob: &Mob, pose: Mat4);
    /// 同 [`block`](Self::block)，颜色乘上 `color`（红、绿、蓝）；`pos` 是当它在哪一格（随机变体照它挑）。默认不画。
    fn block_tinted(&mut self, _state: BlockId, _pos: crate::IVec3, _pose: Mat4, _light: Light, _color: [f32; 3]) {}
    /// 一个单色的四边形，全亮（照往 `SubmitNodeCollector.submitCustomGeometry` 写四个顶点）；`color` 是红、绿、蓝、不透明度，
    /// 不透明度小于 1 的进半透明那一遍。默认不画。
    fn quad(&mut self, _corners: [Vec3; 4], _color: [f32; 4]) {}
    /// 一个四边形，贴图、光照、半透明都自己定。默认不画。
    fn face(&mut self, _q: &super::baked::WorldQuad) {}

    /// 画有附魔光效的盔甲底层（64×32）。其他实现至少画出底图。
    fn armor_foil_face(&mut self, q: &super::baked::WorldQuad) {
        self.face(q);
    }
    /// 同 [`face`](Self::face)，贴图上再按次序叠 `layers`（照 `BannerRenderer.submitPatterns`），当不透明的画；
    /// 贴图都是 64×64 的，坐标不超出一张图。默认只画底图。
    fn face_layered(&mut self, q: &super::baked::WorldQuad, _layers: &[super::special_model::TintedLayer]) {
        self.face(q);
    }
    /// 登记过的单独的模型，一个角在原点（照 `StandaloneModelKey` 取出来的 `BakedModel`）。默认不画。
    fn standalone(&mut self, _m: super::baked::StandaloneModel, _pose: Mat4, _light: Light) {}
    /// 同 [`standalone`](Self::standalone)，`tintindex` 0、1 的面乘上 `tints`（0xRRGGBB）。默认不染色。
    fn standalone_tinted(&mut self, m: super::baked::StandaloneModel, pose: Mat4, light: Light, _tints: [u32; 2]) {
        self.standalone(m, pose, light);
    }
    /// GeckoLib 模型：`bones[i]` 是第 i 根骨头的变换（单位是格，含父骨头的），`shown[i]` 是假的那根不画。默认不画。
    fn geo_model(&mut self, _m: &super::geo_model::GeoModel, _bones: &[Mat4], _shown: &[bool], _light: Light) {}
    /// 一行字，横着居中，全亮（照 `submitText`）；`pose` 把字的像素坐标（y 朝下）变到世界里。默认不画。
    fn text(&mut self, _s: &str, _pose: Mat4, _color: u32) {}
    /// 同 [`text`](Self::text)，按 `light` 照亮（照 `Font.drawInBatch` 的 `packedLight`）。默认全亮。
    fn text_lit(&mut self, s: &str, pose: Mat4, color: u32, _light: Light) {
        self.text(s, pose, color);
    }
    /// 一行字多宽（像素，照 `Font.width`）。默认 0。
    fn text_width(&mut self, _s: &str) -> i32 {
        0
    }
    /// 按语言文件翻译再填上参数（照 `Component.translatable`）。默认原样返回键。
    fn translate(&mut self, key: &str, _args: &[&str]) -> String {
        key.to_owned()
    }
}

// ---------------- 姿势和渲染状态（design.md D5、D6） ----------------

/// 模型的一个部位的摆放（照 26.3 `ModelPart` 的 `x`、`y`、`z`、`xRot`、`yRot`、`zRot`：位置是模型像素，转角是弧度）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PartPose {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub x_rot: f32,
    pub y_rot: f32,
    pub z_rot: f32,
}

/// 人形模型的姿势（照 26.3 `HumanoidModel` 的几个部位）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HumanoidPose {
    pub head: PartPose,
    pub body: PartPose,
    pub right_arm: PartPose,
    pub left_arm: PartPose,
    pub right_leg: PartPose,
    pub left_leg: PartPose,
    /// 整个人另外怎么动：脚底在原点、朝向是身体的、y 朝上，单位是格；默认不动。
    pub root: Mat4,
}

/// 画玩家时能读的状态（字段名照 26.3 `HumanoidRenderState`），加上只读的玩家数据。
pub struct HumanoidRenderState<'a> {
    /// 潜行的姿势（`Entity.isCrouching`：姿势是 `CROUCHING`）。
    pub is_crouching: bool,
    /// 在用鞘翅滑翔（`LivingEntity.isFallFlying`）。
    pub is_fall_flying: bool,
    /// 游泳或趴着的姿势（`Entity.isVisuallySwimming`：姿势是 `SWIMMING`）。
    pub is_visually_swimming: bool,
    /// 游泳姿势的过渡（0 到 1，`getSwimAmount(partialTick)`）。
    pub swim_amount: f32,
    /// 玩家的数据（含数据附件 [`LocalPlayer::attachments`]）。
    pub player: &'a dyn LocalPlayer,
}

// ---------------- 画手之前的事件（design.md D2） ----------------

/// 第一人称每只手要画之前（照 NeoForge `RenderHandEvent`）。处理器调 [`cancel`](Self::cancel) 以后这只手原来的手臂和手持物品不画，
/// 处理器自己用画图接口画的东西留着，和手一样画在最前面。
pub struct RenderHand<'a> {
    pub hand: InteractionHand,
    /// 进入时的变换：手的相机空间（含视角晃动和转头滞后），对应原版进 `renderHandsWithItems` 以后、分到每只手之前的 `PoseStack`。
    pub pose: Mat4,
    pub partial_tick: f32,
    /// 这只手里的物品。
    pub stack: Option<Stack>,
    pub light: Light,
    pub state: &'a HumanoidRenderState<'a>,
    cancelled: bool,
}

impl<'a> RenderHand<'a> {
    pub fn new(hand: InteractionHand, pose: Mat4, partial_tick: f32, stack: Option<Stack>, light: Light, state: &'a HumanoidRenderState<'a>) -> Self {
        Self { hand, pose, partial_tick, stack, light, state, cancelled: false }
    }

    /// 不画这只手原来的东西（`setCanceled(true)`）。
    pub fn cancel(&mut self) {
        self.cancelled = true;
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

pub type RenderHandHandler = Box<dyn for<'a> Fn(&mut RenderHand<'a>, &mut dyn WorldGraphics) + Send + Sync>;

// ---------------- 玩家模型的层（design.md D4） ----------------

/// 层被调用时拿到的（照 26.3 `RenderLayer.submit` 的参数）。
pub struct LayerCtx<'a> {
    /// 进入时的变换：玩家模型的根（已经做过身体朝向、上下翻转、缩放 0.9375 和 1.501 的平移，相对相机）。
    pub pose: Mat4,
    pub light: Light,
    pub partial_tick: f32,
    pub state: &'a HumanoidRenderState<'a>,
    /// 算好的姿势（只读）。
    pub model: &'a HumanoidPose,
}

pub type PlayerLayer = Box<dyn for<'a> Fn(&mut dyn WorldGraphics, &LayerCtx<'a>) + Send + Sync>;

/// 姿势后处理器：姿势算完以后改各部位。
pub type SetupAnimHandler = Box<dyn for<'a> Fn(&mut HumanoidPose, &HumanoidRenderState<'a>) + Send + Sync>;

// ---------------- 注册的内容（design.md D1） ----------------

/// 模组注册的全部世界渲染内容，存在事件总线的扩展槽里。初始化结束后不再变化。
#[derive(Default)]
pub struct RenderContent {
    render_hand: Vec<RenderHandHandler>,
    layers: Vec<(String, PlayerLayer)>,
    setup_anim: Vec<SetupAnimHandler>,
    animation: AnimationSlot,
    pub(super) worn: Vec<super::worn::WornLayer>,
    pub(super) map_like: Vec<(crate::ItemKey, Box<dyn super::map_like::MapLikeItem>)>,
}

impl RenderContent {
    /// 登记的玩家模型动作。
    pub fn animation(&self) -> Option<&dyn PlayerAnimation> {
        self.animation.get()
    }

    /// 事件总线里的世界渲染内容；没有模组注册过时给一份共用的空的。
    pub fn of(hooks: &Hooks) -> &RenderContent {
        static EMPTY: std::sync::LazyLock<RenderContent> = std::sync::LazyLock::new(RenderContent::default);
        hooks.ext::<RenderContent>().unwrap_or(&EMPTY)
    }

    /// 玩家模型的层的 id，按调用的先后（只有模组注册的；内置的附加物写死在客户端里，不在这里）。
    pub fn layer_ids(&self) -> Vec<&str> {
        self.layers.iter().map(|(id, _)| id.as_str()).collect()
    }

    pub fn has_render_hand(&self) -> bool {
        !self.render_hand.is_empty()
    }

    pub fn has_layers(&self) -> bool {
        !self.layers.is_empty()
    }

    pub fn has_setup_anim(&self) -> bool {
        !self.setup_anim.is_empty()
    }

    /// 加一个玩家模型的层；id 已经有了时报错（错误含 id），不加。
    pub fn add_layer(&mut self, id: &str, layer: PlayerLayer) -> Result<(), String> {
        if self.layers.iter().any(|(i, _)| i == id) {
            return Err(format!("玩家模型的层 {id} 注册了两次"));
        }
        self.layers.push((id.to_owned(), layer));
        Ok(())
    }

    /// 按顺序调画手事件的处理器；返回事件是不是被取消了。
    /// 取消以后后面的处理器不再调（NeoForge 的处理器默认 `receiveCanceled = false`）。
    pub fn fire_render_hand(&self, ev: &mut RenderHand, g: &mut dyn WorldGraphics) -> bool {
        for f in &self.render_hand {
            if ev.cancelled {
                break;
            }
            f(ev, g);
        }
        ev.cancelled
    }

    /// 按注册的先后各调一次玩家模型的层。
    pub fn fire_layers(&self, g: &mut dyn WorldGraphics, ctx: &LayerCtx) {
        for (_, f) in &self.layers {
            f(g, ctx);
        }
    }

    /// 按注册的先后调姿势后处理器。
    pub fn fire_setup_anim(&self, pose: &mut HumanoidPose, state: &HumanoidRenderState) {
        for f in &self.setup_anim {
            f(pose, state);
        }
    }
}

// ---------------- 注册（design.md D1） ----------------

/// 给 [`Registrar`] 加上注册世界渲染内容的方法（`use modapi::client::render::RenderRegistrar;`）。出错时用 [`Registrar::error`] 报，启动失败。
pub trait RenderRegistrar {
    /// 第一人称每只手要画之前（照 NeoForge `RenderHandEvent`）。
    fn on_render_hand(&mut self, f: impl for<'a> Fn(&mut RenderHand<'a>, &mut dyn WorldGraphics) + Send + Sync + 'static);
    /// 给玩家模型加一层（照 `EntityRenderersEvent.AddLayers` 里给玩家渲染器 `addLayer`）。id 重复时启动失败，报错含 id。
    fn register_player_layer(&mut self, id: &str, layer: impl for<'a> Fn(&mut dyn WorldGraphics, &LayerCtx<'a>) + Send + Sync + 'static);
    /// 玩家模型的姿势算完以后（Mixin 注入点 `HumanoidModel#setupAnim` 末尾的手工移植）。
    fn on_humanoid_setup_anim(&mut self, f: impl for<'a> Fn(&mut HumanoidPose, &HumanoidRenderState<'a>) + Send + Sync + 'static);
    /// 换玩家模型的动作（本项目自己的口子，见 [`super::animation`]）；登记两次时启动失败。
    fn register_player_animation(&mut self, a: impl PlayerAnimation + 'static);
}

impl RenderRegistrar for Registrar<'_> {
    fn on_render_hand(&mut self, f: impl for<'a> Fn(&mut RenderHand<'a>, &mut dyn WorldGraphics) + Send + Sync + 'static) {
        self.ext::<RenderContent>().render_hand.push(Box::new(f));
    }

    fn register_player_layer(&mut self, id: &str, layer: impl for<'a> Fn(&mut dyn WorldGraphics, &LayerCtx<'a>) + Send + Sync + 'static) {
        if let Err(e) = self.ext::<RenderContent>().add_layer(id, Box::new(layer)) {
            let m = self.mod_id();
            self.error(format!("模组 {m}：{e}"));
        }
    }

    fn on_humanoid_setup_anim(&mut self, f: impl for<'a> Fn(&mut HumanoidPose, &HumanoidRenderState<'a>) + Send + Sync + 'static) {
        self.ext::<RenderContent>().setup_anim.push(Box::new(f));
    }

    fn register_player_animation(&mut self, a: impl PlayerAnimation + 'static) {
        let m = self.mod_id();
        if let Err(e) = self.ext::<RenderContent>().animation.register(m, Box::new(a)) {
            self.error(e);
        }
    }
}

/// 读玩家数据附件时用：没有附件的玩家（测试里的假玩家）返回它。
pub fn no_attachments() -> &'static Attachments {
    static EMPTY: std::sync::LazyLock<Attachments> = std::sync::LazyLock::new(Attachments::default);
    &EMPTY
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Effect, Stack};
    use std::sync::{Arc, Mutex};

    struct P;
    impl LocalPlayer for P {
        fn food_level(&self) -> i32 {
            20
        }
        fn saturation(&self) -> f32 {
            0.0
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
        fn has_effect(&self, _: Effect) -> bool {
            false
        }
        fn can_eat(&self, _: bool) -> bool {
            false
        }
        fn peaceful(&self) -> bool {
            false
        }
        fn natural_regeneration(&self) -> bool {
            true
        }
    }

    struct G;
    impl WorldGraphics for G {
        fn block(&mut self, _: BlockId, _: Mat4, _: Light) {}
        fn item(&mut self, _: &Stack, _: ItemDisplayContext, _: Mat4, _: Light) {}
        fn entity(&mut self, _: &Mob, _: Mat4) {}
    }

    fn state(p: &P) -> HumanoidRenderState<'_> {
        HumanoidRenderState { is_crouching: false, is_fall_flying: false, is_visually_swimming: false, swim_amount: 0.0, player: p }
    }

    /// 取消以后后面的处理器不再调；没人取消时都调到。
    #[test]
    fn hand_stops_after_cancel() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let mut c = RenderContent::default();
        for (name, cancel) in [("a", false), ("b", true), ("c", false)] {
            let log = log.clone();
            c.render_hand.push(Box::new(move |ev, _| {
                log.lock().unwrap().push(name);
                if cancel && ev.hand == InteractionHand::MainHand {
                    ev.cancel();
                }
            }));
        }
        let p = P;
        let s = state(&p);
        let mut ev = RenderHand::new(InteractionHand::MainHand, Mat4::IDENTITY, 1.0, None, [1.0, 0.0], &s);
        assert!(c.fire_render_hand(&mut ev, &mut G));
        let mut ev = RenderHand::new(InteractionHand::OffHand, Mat4::IDENTITY, 1.0, None, [1.0, 0.0], &s);
        assert!(!c.fire_render_hand(&mut ev, &mut G));
        assert_eq!(*log.lock().unwrap(), ["a", "b", "a", "b", "c"]);
    }

    /// 姿势处理器按注册的先后改；没有处理器时 has_setup_anim 是假。
    #[test]
    fn setup_anim_in_order() {
        let mut c = RenderContent::default();
        assert!(!c.has_setup_anim() && !c.has_render_hand() && !c.has_layers());
        c.setup_anim.push(Box::new(|m, _| m.right_arm.x_rot = -1.0));
        c.setup_anim.push(Box::new(|m, _| m.right_arm.x_rot += 0.5));
        let p = P;
        let mut m = HumanoidPose::default();
        c.fire_setup_anim(&mut m, &state(&p));
        assert_eq!(m.right_arm.x_rot, -0.5);
    }

    #[test]
    fn duplicate_layer_names_id() {
        let mut c = RenderContent::default();
        c.add_layer("m:a", Box::new(|_, _| {})).unwrap();
        let e = c.add_layer("m:a", Box::new(|_, _| {})).unwrap_err();
        assert!(e.contains("m:a"), "{e}");
        assert_eq!(c.layer_ids(), ["m:a"]);
    }
}
