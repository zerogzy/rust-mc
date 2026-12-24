//! 企鹅的模型层、动作、渲染器。
//!
//! 照抄 Waddles 0.15.0 com/girafi/waddles/client/ClientHandler.class、client/ClientHelper.class、
//! client/model/PenguinModel.class、client/renderer/PenguinRenderer.class、client/renderer/PenguinRenderState.class
//! 改动：渲染状态用引擎固定的 `LivingEntityRenderState`（名字由引擎填，mod-entities design.md D9），`rotationFlipper`
//! 放在它的 `data` 里（mod-entity-ai design.md D10）；
//! 贴图要先声明（[`textures`]，mod-entities design.md Non-Goals 14）。
//! 数值逐个对照 `javap -c -p -constants` 的输出（浮点常量、运算顺序都照字节码）。

use modapi::client::entity::{AgeableMobRenderer, EntityModel, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar, LivingEntityRenderState};
use modapi::client::model::{BabyModelTransform, CubeListBuilder, LayerDefinition, MeshDefinition, ModelLayerLocation, ModelPart, PartPose, mth_cos};
use crate::config::Config;
use crate::entity::Penguin;
use modapi::{EntityKey, Identifier, Mob, Registrar};

/// `PenguinRenderState` 自己加的字段，放在渲染状态的 `data` 里；没放过的（渲染状态不是从企鹅填的）当 0。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PenguinRenderState {
    /// `extractRenderState` 里取实体的 `rotationFlipper`。
    pub rotation_flipper: i16,
}

// ---------------- ClientHelper ----------------

fn id(path: &str) -> Identifier {
    Identifier::of("waddles", path).expect("waddles 的名字都合法")
}

/// `ClientHelper.PENGUIN_LAYER`：`new ModelLayerLocation(fromNamespaceAndPath("waddles", "penguin"), "penguin")`。
pub fn penguin_layer() -> ModelLayerLocation {
    ModelLayerLocation::new(id("penguin"), "penguin")
}

/// `ClientHelper.PENGUIN_LAYER_BABY`：`waddles:penguin_baby#penguin_baby`。
pub fn penguin_layer_baby() -> ModelLayerLocation {
    ModelLayerLocation::new(id("penguin_baby"), "penguin_baby")
}

// ---------------- PenguinModel ----------------

/// `PenguinModel.BABY_TRANSFORMER`：`new BabyModelTransform(Set.of("head", "beak"))`。
pub fn baby_transformer() -> BabyModelTransform {
    BabyModelTransform::new(&["head", "beak"])
}

/// `PenguinModel`：根下 8 个零件。
pub struct PenguinModel {
    root: ModelPart,
}

impl PenguinModel {
    /// `new PenguinModel(root)`：根下要有 8 个零件（`getChild` 取不到就报错）。
    pub fn new(root: ModelPart) -> Result<Self, String> {
        for n in ["head", "beak", "body", "flipper_left", "flipper_right", "feet_left", "feet_right", "tail"] {
            root.get_child(n)?;
        }
        Ok(Self { root })
    }

    /// `PenguinModel.createBodyLayer()`：贴图 32×32。
    pub fn create_body_layer() -> LayerDefinition {
        let mut mesh = MeshDefinition::new();
        let root = mesh.get_root();
        root.add_or_replace_child("head", CubeListBuilder::create().tex_offs(0, 0).add_box(-2.0, -4.0, -2.0, 4.0, 4.0, 5.0), PartPose::offset(0.0, 12.0, 0.0));
        root.add_or_replace_child("beak", CubeListBuilder::create().tex_offs(18, 0).add_box(-0.5, -3.0, -4.0, 1.0, 2.0, 3.0), PartPose::offset(0.0, 12.0, 0.0));
        root.add_or_replace_child("body", CubeListBuilder::create().tex_offs(0, 9).add_box(-2.5, 0.0, -2.0, 5.0, 11.0, 5.0), PartPose::offset(0.0, 12.0, 1.0));
        root.add_or_replace_child(
            "flipper_left",
            CubeListBuilder::create().tex_offs(20, 10).mirror().add_box(0.0, 0.0, -1.0, 1.0, 7.0, 3.0),
            PartPose::offset_and_rotation(2.5, 12.0, 0.0, 0.0, 0.0, -0.08726646),
        );
        root.add_or_replace_child(
            "flipper_right",
            CubeListBuilder::create().tex_offs(20, 10).add_box(-1.0, 0.0, -1.0, 1.0, 7.0, 3.0),
            PartPose::offset_and_rotation(-2.5, 12.0, 0.0, 0.0, 0.0, 0.08726646),
        );
        root.add_or_replace_child(
            "feet_left",
            CubeListBuilder::create().tex_offs(0, 25).mirror().add_box(0.0, 0.0, -3.0, 2.0, 1.0, 3.0),
            PartPose::offset_and_rotation(1.0, 23.0, 0.0, 0.0, -0.2617994, 0.0),
        );
        root.add_or_replace_child(
            "feet_right",
            CubeListBuilder::create().tex_offs(0, 25).add_box(-2.0, 0.0, -3.0, 2.0, 1.0, 3.0),
            PartPose::offset_and_rotation(-1.0, 23.0, 0.0, 0.0, 0.2617994, 0.0),
        );
        root.add_or_replace_child(
            "tail",
            CubeListBuilder::create().tex_offs(20, 20).add_box(-1.5, -1.0, 0.0, 3.0, 3.0, 1.0),
            PartPose::offset_and_rotation(0.0, 23.0, 3.0, 1.2566371, 0.0, 0.0),
        );
        LayerDefinition::create(mesh, 32, 32)
    }

    /// 幼体的层：`createBodyLayer().apply(BABY_TRANSFORMER)`（`ClientHandler.registerLayerDefinition` 里的 lambda）。
    pub fn create_baby_layer() -> LayerDefinition {
        Self::create_body_layer().apply(&baby_transformer())
    }

    fn part(&mut self, name: &str) -> &mut ModelPart {
        self.root.get_child_mut(name).expect("new 里查过这 8 个零件")
    }
}

impl EntityModel for PenguinModel {
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }
    /// `PenguinModel.setupAnim(PenguinRenderState)`（`super.setupAnim` 是 `resetPose`，引擎调之前已经做了）。
    fn setup_anim(&mut self, state: &LivingEntityRenderState) {
        if state.is_baby {
            for n in ["head", "beak"] {
                let p = self.part(n);
                p.y += 1.5;
                p.z -= 1.5;
            }
        }
        let speed = state.walk_animation_speed;
        let pos = state.walk_animation_pos;
        let head = self.part("head");
        head.x_rot = state.x_rot * 0.017453292;
        head.y_rot = state.y_rot * 0.017453292;
        head.z_rot = mth_cos(pos * 1.3324) * 1.4 * speed / 6.0;
        let (hx, hy) = (head.x_rot, head.y_rot);
        let beak = self.part("beak");
        beak.x_rot = hx;
        beak.y_rot = hy;
        self.part("body").z_rot = mth_cos(pos * 1.3324) * 1.4 * speed / 6.0;
        self.part("feet_right").x_rot = mth_cos(pos * 1.3324) * 1.2 * speed;
        self.part("feet_left").x_rot = mth_cos(pos * 1.3324 + 3.1415927) * 1.2 * speed;
        let flipper = state.data.get::<PenguinRenderState>().map_or(0, |s| s.rotation_flipper) as f32;
        self.part("flipper_right").z_rot = 0.08726646 + mth_cos(flipper) * speed;
        self.part("flipper_left").z_rot = -0.08726646 + mth_cos(flipper + 3.1415927) * speed;
        self.part("tail").y_rot = mth_cos(pos * 0.6662) * 1.4 * 1.4 * speed;
    }
}

// ---------------- PenguinRenderer ----------------

/// `getPenguinTexture(name)`：`waddles:textures/entity/penguin/<name>.png`。
fn penguin_texture(name: &str) -> Identifier {
    id(&format!("textures/entity/penguin/{name}.png"))
}

/// 4 张贴图（`getPenguinTexture` 会拼出来的全部名字）。
pub fn textures() -> Vec<Identifier> {
    ["adelie", "adelie_child", "darkosto", "joshie"].map(penguin_texture).to_vec()
}

/// `getBaseDefault`：幼体 `adelie_child`，成体 `adelie`。
fn base_default(state: &LivingEntityRenderState) -> Identifier {
    penguin_texture(if state.is_baby { "adelie_child" } else { "adelie" })
}

/// `getDefault`：配置 `darkostoDefault` 开着时用 `darkosto`，否则 [`base_default`]。
fn default(state: &LivingEntityRenderState, darkosto_default: bool) -> Identifier {
    if darkosto_default { penguin_texture("darkosto") } else { base_default(state) }
}

/// `PenguinRenderer.getTextureLocation(PenguinRenderState)`：按名字（`getString().toLowerCase().trim()`）选。
/// `darkosto_default` 是配置 `darkostoDefault`。
pub fn get_texture_location(state: &LivingEntityRenderState, darkosto_default: bool) -> Identifier {
    let Some(name) = &state.custom_name else { return default(state, darkosto_default) };
    // Java 的 trim 去掉两头 <= ' ' 的字符
    let name = name.to_lowercase();
    match name.trim_matches(|c: char| c <= ' ') {
        "joshie" | "joshiejack" => penguin_texture("joshie"),
        "darkosto" => penguin_texture("darkosto"),
        "waddles" | "adelie" | "girafi" | "wiiv" => base_default(state),
        _ => default(state, darkosto_default),
    }
}

/// `new PenguinRenderer(context)`：`AgeableMobRenderer`，成体用 [`penguin_layer`]，幼体用 [`penguin_layer_baby`]，影子 0.5。
fn create_renderer(ctx: &mut EntityRendererContext, cfg: &Config) -> Result<Box<dyn EntityRenderer>, String> {
    let adult = PenguinModel::new(ctx.bake_layer(&penguin_layer())?)?;
    let baby = PenguinModel::new(ctx.bake_layer(&penguin_layer_baby())?)?;
    let darkosto = cfg.darkosto_default.clone();
    Ok(Box::new(AgeableMobRenderer::new(adult, baby, 0.5, textures(), move |s| get_texture_location(s, *darkosto.get())).extract(extract_render_state)))
}

/// `PenguinRenderer.extractRenderState`：`state.rotationFlipper = entity.rotationFlipper`。
fn extract_render_state(m: &Mob, state: &mut LivingEntityRenderState, _partial_tick: f32) {
    if let Some(p) = m.data::<Penguin>() {
        state.data.set(PenguinRenderState { rotation_flipper: p.rotation_flipper });
    }
}

// ---------------- ClientHandler ----------------

/// 登记两个层和企鹅的渲染器（`ClientHandler.registerLayerDefinition`、`registerEntityRenders`）。
pub fn register(r: &mut Registrar, penguin: EntityKey, cfg: &Config) {
    r.register_layer_definition(penguin_layer(), PenguinModel::create_body_layer);
    r.register_layer_definition(penguin_layer_baby(), PenguinModel::create_baby_layer);
    let cfg = cfg.clone();
    r.register_entity_renderer(penguin, move |ctx: &mut EntityRendererContext| create_renderer(ctx, &cfg));
}
