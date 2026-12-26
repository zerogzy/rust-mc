//! Better Animal Models（`betteranimalmodels`）：换掉牛、猪、羊、鸡、狼、狐狸、猫的模型和贴图
//! （openspec 变更 better-animal-models-mod，`specs/better-animal-models`）。
//!
//! 照抄 Better Animal Models 1.21.1 dev/itsmeow/betteranimalmodels/client/model/ModelNew*.java
//! 改动：
//! - 零件和姿势由 `tools/生物导出/导出.py` 从 Java 导成 `data/models.txt`（[`model`]），动作在 [`animal`]。
//! - 渲染器走 26.3 的接口（`modapi::client::entity`）：羊毛、项圈是外加的层，大小、下沉写在 `setup_rotations` 里。
//!
//! 装上时盖掉引擎给这七种登记的原版渲染器；没装就是原版的样子。

pub mod animal;
pub mod model;

use modapi::client::entity::EntityRenderersRegistrar;
use modapi::client::model::ModelLayerLocation;
use modapi::{EntityKey, Identifier, Kind, ModDef, Registrar};

/// Better Animal Models。
pub static MOD: ModDef = ModDef { id: "betteranimalmodels", deps: &[], init };

macro_rules! skins {
    ($($n:literal),* $(,)?) => {
        &[$((concat!("assets/betteranimalmodels/textures/entity/", $n, ".png"), include_bytes!(concat!("../assets/betteranimalmodels/textures/entity/", $n, ".png")).as_slice())),*]
    };
}

/// 自带的贴图。
pub static RESOURCES: &[(&str, &[u8])] = skins!(
    "cat_all_black", "cat_black", "cat_british_shorthair", "cat_calico", "cat_collar", "cat_jellie", "cat_persian", "cat_ragdoll", "cat_red", "cat_siamese", "cat_tabby",
    "cat_white", "chicken", "cow", "fox", "fox_sleep", "lamb", "pig", "sheep", "sheep_fur", "snow_fox", "snow_fox_sleep", "wolf", "wolf_angry", "wolf_tame", "wolf_tame_collar",
);

/// 换模型的七种，和它们在 `models.txt` 里、在原版里的名字（两边一样）。
pub const KINDS: [(Kind, &str); 7] =
    [(Kind::Cow, "cow"), (Kind::Pig, "pig"), (Kind::Sheep, "sheep"), (Kind::Chicken, "chicken"), (Kind::Wolf, "wolf"), (Kind::Fox, "fox"), (Kind::Cat, "cat")];

/// `betteranimalmodels:<名字>#main`。
pub fn layer(name: &str) -> ModelLayerLocation {
    ModelLayerLocation::new(Identifier::of("betteranimalmodels", name).expect("名字都合法"), "main")
}

/// 登记七种动物的层和渲染器。
pub fn init(r: &mut Registrar) {
    for (kind, name) in KINDS {
        let id = Identifier::of("minecraft", name).expect("原版的名字都合法");
        r.register_layer_definition(layer(name), move || model::source(name).layer());
        r.register_entity_renderer(EntityKey { id, kind }, move |ctx| Ok(Box::new(animal::Animal::new(kind, name, ctx)?)));
    }
}
