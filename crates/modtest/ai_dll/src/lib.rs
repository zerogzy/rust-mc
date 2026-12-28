//! `rmc_test_ai.dll`：[`modtest::testai`] 的四种生物，另外登记了渲染器，外观借 Waddles 企鹅的模型层和贴图（所以要一起装 Waddles）。

use engine::modapi::client::entity::{AgeableMobRenderer, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar};
use engine::modapi::{ModDef, Registrar};
use waddles as _;
use waddles_code::client::{PenguinModel, get_texture_location, penguin_layer, penguin_layer_baby, textures};

static MOD: ModDef = ModDef { id: "rmc_test_ai", deps: &["waddles"], init };

fn init(r: &mut Registrar) {
    for key in modtest::testai::register(r) {
        r.register_entity_renderer(key, |ctx: &mut EntityRendererContext| {
            let adult = PenguinModel::new(ctx.bake_layer(&penguin_layer())?)?;
            let baby = PenguinModel::new(ctx.bake_layer(&penguin_layer_baby())?)?;
            Ok(Box::new(AgeableMobRenderer::new(adult, baby, 0.5, textures(), |s| get_texture_location(s, false))) as Box<dyn EntityRenderer>)
        });
    }
}

engine::modapi::export_mod!(MOD);
