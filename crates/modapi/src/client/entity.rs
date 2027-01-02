//! 实体渲染器的登记和每帧的渲染状态（openspec 变更 mod-entities，design.md D9）。
//!
//! | 这里 | 照的原件 |
//! |---|---|
//! | [`LivingEntityRenderState`] | 26.3 `LivingEntityRenderState` / `EntityRenderState`（只有试点用到的字段） |
//! | [`EntityModel`] | 26.3 `EntityModel<S>`（`setupAnim`） |
//! | [`EntityRenderer`] | 26.3 `EntityRenderer` / `LivingEntityRenderer`（`getTextureLocation`、`shadowRadius`） |
//! | [`AgeableMobRenderer`] | 26.3 `AgeableMobRenderer`（成体、幼体两个模型） |
//! | [`EntityRendererContext`] | 26.3 `EntityRendererProvider.Context`（`bakeLayer`） |
//! | [`EntityRenderersRegistrar`] | NeoForge `EntityRenderersEvent.RegisterLayerDefinitions.registerLayerDefinition`、`RegisterRenderers.registerEntityRenderer` |
//!
//! 登记的东西放在事件总线的扩展槽里（[`EntityRenderContent`]），客户端加载生物模型时用 [`EntityRenderContent::of`] 取。

use super::model::{LayerDefinition, ModelLayerLocation, ModelPart};
use crate::{Hooks, Identifier, Registrar};
use sim::mob::Mob;
use sim::mob::types::EntityKey;

/// 0xRRGGBB → 0..1。
pub fn rgb(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0)
}

/// `DyeColor.getTextureDiffuseColor`：按染料编号（白 0 … 黑 15，多出来的高位不看）。
pub fn dye_color(c: u8) -> [f32; 3] {
    const DYE: [u32; 16] = [
        0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432, 0x5E7C16, 0xB02E26, 0x1D1D21,
    ];
    rgb(DYE[c as usize & 15])
}

/// 每帧填给模型和渲染器的状态（照 `LivingEntityRenderState`）。角度是度，和原版一样。
#[derive(Clone, Debug, PartialEq)]
pub struct LivingEntityRenderState {
    pub entity_type: Identifier,
    /// 存在了多少刻（带小数）。
    pub age_in_ticks: f32,
    /// 身体朝向（度）。
    pub body_rot: f32,
    /// 头相对身体的左右角（度，折到 ±180）。
    pub y_rot: f32,
    /// 俯仰（度）。
    pub x_rot: f32,
    pub walk_animation_pos: f32,
    pub walk_animation_speed: f32,
    pub is_baby: bool,
    /// 整只的缩放（引擎里是 1）。
    pub scale: f32,
    /// 幼体的缩放（`getAgeScale`）。
    pub age_scale: f32,
    /// 死亡进度（刻，带小数；活着是 0）。
    pub death_time: f32,
    /// 受伤、死亡时变红。
    pub has_red_overlay: bool,
    pub is_in_water: bool,
    /// 自定义名字（引擎现在没有命名牌，永远是 None）。
    pub custom_name: Option<String>,
    /// 模组自己的值（对应 `LivingEntityRenderState` 子类加的字段），[`EntityRenderer::extract_render_state`] 里放。
    pub data: RenderData,
}

/// 渲染状态里模组自己的值，按类型存、同一种类型只有一个（openspec 变更 mod-entity-ai，design.md D10）。
#[derive(Clone, Debug, Default)]
pub struct RenderData(Vec<std::sync::Arc<dyn RenderValue>>);

/// 能放进 [`RenderData`] 的值；满足条件的类型自动实现。
pub trait RenderValue: std::any::Any + std::fmt::Debug + Send + Sync {
    #[doc(hidden)]
    fn as_any(&self) -> &dyn std::any::Any;
    #[doc(hidden)]
    fn same(&self, o: &dyn std::any::Any) -> bool;
}

impl<T: PartialEq + std::fmt::Debug + Send + Sync + 'static> RenderValue for T {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn same(&self, o: &dyn std::any::Any) -> bool {
        o.downcast_ref::<T>() == Some(self)
    }
}

impl RenderData {
    /// 放一个值，换掉同类型的旧值。
    pub fn set<T: RenderValue>(&mut self, value: T) {
        self.0.retain(|v| !(**v).as_any().is::<T>());
        self.0.push(std::sync::Arc::new(value));
    }
    /// 取这种类型的值；没放过是 None。
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.iter().find_map(|v| (**v).as_any().downcast_ref())
    }
}

impl PartialEq for RenderData {
    fn eq(&self, o: &Self) -> bool {
        self.0.len() == o.0.len() && self.0.iter().all(|a| o.0.iter().any(|b| (**a).same((**b).as_any())))
    }
}

/// `EntityModel<S>`：一棵零件树和每帧摆姿势。
pub trait EntityModel: Send + 'static {
    /// 当前提交的这一层是否画盔甲附魔光效。
    fn armor_foil(&self) -> bool {
        false
    }
    fn root(&self) -> &ModelPart;
    fn root_mut(&mut self) -> &mut ModelPart;
    /// 调之前引擎已经把所有零件还原成初始姿势。
    fn setup_anim(&mut self, state: &LivingEntityRenderState);
}

/// 一个类型的渲染器。
pub trait EntityRenderer: Send + 'static {
    /// 会用到的贴图（`命名空间:textures/….png`），加载时一次读进图集（design.md Non-Goals 14）。
    fn textures(&self) -> Vec<Identifier>;
    /// 子类重写的 `extractRenderState(entity, state, partialTick)`：引擎填完自己的字段以后调，把实体的字段放进 `state.data`。
    fn extract_render_state(&mut self, _mob: &Mob, _state: &mut LivingEntityRenderState, _partial_tick: f32) {}
    /// `getTextureLocation(state)`。
    fn get_texture_location(&self, state: &LivingEntityRenderState) -> Identifier;
    /// 这一帧用哪个模型（`AgeableMobRenderer`：幼体给幼体的）。
    fn model(&mut self, state: &LivingEntityRenderState) -> &mut dyn EntityModel;
    /// `shadowRadius`（登记了不用，引擎用阴影贴图）。
    fn shadow_radius(&self) -> f32;
    /// 外加的层（`addLayer(new RenderLayer(…))`）：身体画完以后按先后各交一次。用到的贴图也要写进 [`Self::textures`]。
    fn submit_layers(&mut self, _state: &LivingEntityRenderState, _submit: &mut LayerSubmit) {}
    /// `EyesLayer`：最后用同一个模型、这张贴图再画一遍，不管周围多暗都全亮；`None` = 没有。贴图也要写进 [`Self::textures`]
    /// （better-animals-plus-mod design.md D4）。
    fn eyes_layer(&self, _state: &LivingEntityRenderState) -> Option<Identifier> {
        None
    }
    /// 子类重写的 `setupRotations` 在 `super` 之后加的那一段（长度是格，还没有上下镜像）。
    fn setup_rotations(&self, _state: &LivingEntityRenderState) -> glam::Mat4 {
        glam::Mat4::IDENTITY
    }
    /// `getModelTint(state)`：身体乘上的颜色（热带鱼的底色）；外加的层自己给颜色。
    fn model_tint(&self, _state: &LivingEntityRenderState) -> [f32; 3] {
        [1.0; 3]
    }
    /// `getBlockLightLevel(entity, pos)`：这只当成方块光有多亮（0～15），`block` 是它站的地方的（发光鱿鱼）。
    fn block_light_level(&self, _state: &LivingEntityRenderState, block: f32) -> f32 {
        block
    }
    /// `getWhiteOverlayProgress(state)`：整只往白里提多少（0..1，苦力怕快炸时一闪一闪）。
    fn white_overlay_progress(&self, _state: &LivingEntityRenderState) -> f32 {
        0.0
    }
    /// 不是整张模型再画一遍的层（`ItemInHandLayer`、`EnergySwirlLayer`）：用世界画图接口自己画。
    /// `pose` 是模型的根（已经做过朝向、上下翻转、下移），相对相机。
    fn submit_custom(&mut self, _state: &LivingEntityRenderState, _g: &mut dyn super::render::WorldGraphics, _pose: glam::Mat4, _light: super::render::Light) {}
}

/// `RenderLayer.coloredCutoutModelCopyLayerRender(model, texture, …, color)`：用这个模型、这张贴图、乘上这个颜色再画一遍。
/// 模型的零件树要是登记过的层。
pub type LayerSubmit<'a> = dyn FnMut(&mut dyn EntityModel, Identifier, [f32; 3]) + 'a;

/// 选贴图的函数。
pub type TextureFn = Box<dyn Fn(&LivingEntityRenderState) -> Identifier + Send>;

/// 填渲染状态的函数（`extractRenderState`）。
pub type ExtractFn = Box<dyn Fn(&Mob, &mut LivingEntityRenderState, f32) + Send>;

/// `AgeableMobRenderer`：成体、幼体各一个模型。
pub struct AgeableMobRenderer<M: EntityModel> {
    pub adult: M,
    pub baby: M,
    pub shadow_radius: f32,
    textures: Vec<Identifier>,
    texture: TextureFn,
    extract: Option<ExtractFn>,
}

impl<M: EntityModel> AgeableMobRenderer<M> {
    /// `new AgeableMobRenderer(context, adultModel, babyModel, shadowRadius)`，加上要声明的贴图和 `getTextureLocation`。
    pub fn new(adult: M, baby: M, shadow_radius: f32, textures: Vec<Identifier>, texture: impl Fn(&LivingEntityRenderState) -> Identifier + Send + 'static) -> Self {
        Self { adult, baby, shadow_radius, textures, texture: Box::new(texture), extract: None }
    }
    /// 子类重写的 `extractRenderState`：把实体的字段放进 `state.data`。
    pub fn extract(mut self, f: impl Fn(&Mob, &mut LivingEntityRenderState, f32) + Send + 'static) -> Self {
        self.extract = Some(Box::new(f));
        self
    }
}

impl<M: EntityModel> EntityRenderer for AgeableMobRenderer<M> {
    fn textures(&self) -> Vec<Identifier> {
        self.textures.clone()
    }
    fn extract_render_state(&mut self, mob: &Mob, state: &mut LivingEntityRenderState, partial_tick: f32) {
        if let Some(f) = &self.extract {
            f(mob, state, partial_tick);
        }
    }
    fn get_texture_location(&self, state: &LivingEntityRenderState) -> Identifier {
        (self.texture)(state)
    }
    fn model(&mut self, state: &LivingEntityRenderState) -> &mut dyn EntityModel {
        if state.is_baby { &mut self.baby } else { &mut self.adult }
    }
    fn shadow_radius(&self) -> f32 {
        self.shadow_radius
    }
}

/// `EntityRendererProvider.Context`：建渲染器时烘焙层。
pub struct EntityRendererContext<'a> {
    /// 按层名找登记的定义（同名的取最后登记的）。
    layers: &'a dyn Fn(&ModelLayerLocation) -> Option<LayerDefinition>,
    /// 正在建哪个类型的渲染器（报错用）。
    entity: Identifier,
}

impl<'a> EntityRendererContext<'a> {
    pub fn new(layers: &'a dyn Fn(&ModelLayerLocation) -> Option<LayerDefinition>, entity: Identifier) -> Self {
        Self { layers, entity }
    }
    /// 正在建哪个类型的渲染器。
    pub fn entity(&self) -> Identifier {
        self.entity
    }
    /// `bakeLayer(location)`：层没登记时报错，报错里有层名和类型全名。
    pub fn bake_layer(&mut self, at: &ModelLayerLocation) -> Result<ModelPart, String> {
        // 原版 EntityModelSet.bakeLayer：找不到时 IllegalArgumentException("No model for layer " + id)
        match (self.layers)(at) {
            Some(def) => Ok(def.bake_root()),
            None => Err(format!("类型 {} 的渲染器要的模型层 {at} 没有登记", self.entity)),
        }
    }
}

/// 造渲染器的函数（`EntityRendererProvider`）。能带数据（比如模组的配置）。
pub type RendererFactory = std::sync::Arc<dyn Fn(&mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String> + Send + Sync>;

/// 模型层的供应函数（`Supplier<LayerDefinition>`）；收闭包是为了兼容桥能带上 Java 那边算好的数据。
pub type LayerFn = std::sync::Arc<dyn Fn() -> LayerDefinition + Send + Sync>;

/// 登记在扩展槽里的模型层和渲染器（按登记顺序；同名、同类型的后一次盖掉前一次，查的时候取最后一个）。
#[derive(Default)]
pub struct EntityRenderContent {
    pub layers: Vec<(ModelLayerLocation, LayerFn)>,
    pub renderers: Vec<(EntityKey, RendererFactory)>,
}

impl EntityRenderContent {
    /// 建好的事件总线里的那份；没有模组登记时是 None。
    pub fn of(hooks: &Hooks) -> Option<&EntityRenderContent> {
        hooks.ext::<EntityRenderContent>()
    }
    /// 层名对应的定义（最后登记的那个）。
    pub fn layer(&self, at: &ModelLayerLocation) -> Option<LayerFn> {
        self.layers.iter().rev().find(|l| l.0 == *at).map(|l| l.1.clone())
    }
    /// 类型对应的渲染器建法（最后登记的那个）。
    pub fn renderer(&self, ty: EntityKey) -> Option<RendererFactory> {
        self.renderers.iter().rev().find(|r| r.0 == ty).map(|r| r.1.clone())
    }
}

/// 模组在 `init` 里登记模型层和渲染器：`use modapi::client::entity::EntityRenderersRegistrar;`。
pub trait EntityRenderersRegistrar {
    /// `registerLayerDefinition(location, supplier)`。
    fn register_layer_definition(&mut self, at: ModelLayerLocation, f: impl Fn() -> LayerDefinition + Send + Sync + 'static);
    /// `registerEntityRenderer(type, provider)`。
    fn register_entity_renderer(&mut self, ty: EntityKey, f: impl Fn(&mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String> + Send + Sync + 'static);
}

impl EntityRenderersRegistrar for Registrar<'_> {
    fn register_layer_definition(&mut self, at: ModelLayerLocation, f: impl Fn() -> LayerDefinition + Send + Sync + 'static) {
        self.ext::<EntityRenderContent>().layers.push((at, std::sync::Arc::new(f)));
    }
    fn register_entity_renderer(&mut self, ty: EntityKey, f: impl Fn(&mut EntityRendererContext) -> Result<Box<dyn EntityRenderer>, String> + Send + Sync + 'static) {
        self.ext::<EntityRenderContent>().renderers.push((ty, std::sync::Arc::new(f)));
    }
}
