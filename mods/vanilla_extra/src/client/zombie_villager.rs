//! 僵尸村民的模型、衣服和盔甲的层。动作和拿东西照 `client::humanoid`。
//!
//! 照抄原版 26.3 net/minecraft/client/model/monster/zombie/{ZombieVillagerModel,BabyZombieVillagerModel}.java、
//! renderer/entity/layers/VillagerProfessionLayer.java
//! 改动：帽子盖不盖住（贴图的 `.mcmeta`）是固定的，写成表。

use super::humanoid::{HumanoidModel, Style, png};
use super::layer;
use crate::zombie::ZombieData;
use crate::zombie_villager::{PROFESSIONS, TYPES, VillagerData};
use modapi::client::entity::{EntityModel, EntityRendererContext, EntityRenderersRegistrar, LayerSubmit, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, PartPose};
use modapi::{Identifier, Mob, Registrar};
use std::f32::consts::FRAC_PI_2;

pub const LEVELS: [&str; 5] = ["stone", "iron", "gold", "emerald", "diamond"];

/// 职业的帽子（`VillagerMetadataSection.Hat`）；僵尸村民各地的衣服都没写，是 `NONE`。
#[derive(PartialEq)]
pub enum Hat {
    None,
    Partial,
    Full,
}

pub fn hat_of(profession: &str) -> Hat {
    match profession {
        "butcher" => Hat::Partial,
        "farmer" | "fisherman" | "fletcher" | "librarian" | "shepherd" => Hat::Full,
        _ => Hat::None,
    }
}

/// `ZombieVillagerModel.createBodyLayer`；`hat` 是 false 的头上什么都没有（`createNoHatLayer`）。
pub fn create_body_layer(hat: bool) -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    let bare = |c| if hat { c } else { CubeListBuilder::create() };
    let head = root.add_or_replace_child("head", bare(cube(0, 0).add_box(-4.0, -10.0, -4.0, 8.0, 10.0, 8.0).tex_offs(24, 0).add_box(-1.0, -3.0, -6.0, 2.0, 4.0, 2.0)), PartPose::ZERO);
    let top = head.add_or_replace_child("hat", bare(cube(32, 0).add_box_grown(-4.0, -10.0, -4.0, 8.0, 10.0, 8.0, 0.5)), PartPose::ZERO);
    top.add_or_replace_child("hat_rim", bare(cube(30, 47).add_box(-8.0, -8.0, -6.0, 16.0, 16.0, 1.0)), PartPose::offset_and_rotation(0.0, 0.0, 0.0, -FRAC_PI_2, 0.0, 0.0));
    let body = cube(16, 20).add_box(-4.0, 0.0, -3.0, 8.0, 12.0, 6.0).tex_offs(0, 38).add_box_grown(-4.0, 0.0, -3.0, 8.0, 20.0, 6.0, 0.05);
    root.add_or_replace_child("body", body, PartPose::ZERO);
    root.add_or_replace_child("right_arm", cube(44, 22).add_box(-3.0, -2.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(-5.0, 2.0, 0.0));
    root.add_or_replace_child("left_arm", cube(44, 22).mirror().add_box(-1.0, -2.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(5.0, 2.0, 0.0));
    root.add_or_replace_child("right_leg", cube(0, 22).add_box(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(-2.0, 12.0, 0.0));
    root.add_or_replace_child("left_leg", cube(0, 22).mirror().add_box(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(2.0, 12.0, 0.0));
    LayerDefinition::create(mesh, 64, 64)
}

/// `BabyZombieVillagerModel.createBodyLayer`、`createNoHatLayer`。
pub fn create_baby_layer(hat: bool) -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    let bare = |c| if hat { c } else { CubeListBuilder::create() };
    let body = cube(0, 15).add_box(-2.0, -2.75, -1.5, 4.0, 5.0, 3.0).tex_offs(16, 22).add_box_grown(-2.0, -2.75, -1.5, 4.0, 6.0, 3.0, 0.1);
    root.add_or_replace_child("body", body, PartPose::offset(0.0, 18.75, 0.0));
    let head = root.add_or_replace_child("head", bare(cube(0, 0).add_box(-4.0, -8.0, -3.5, 8.0, 8.0, 7.0)), PartPose::offset(0.0, 16.0, 0.0));
    head.add_or_replace_child("hat", bare(cube(0, 31).add_box_grown(-4.0, -4.0, -3.5, 8.0, 8.0, 7.0, 0.3)), PartPose::offset(0.0, -4.0, 0.0));
    head.add_or_replace_child("hat_rim", bare(cube(0, 46).add_box(-7.0, -0.5, -6.0, 14.0, 1.0, 12.0)), PartPose::offset(0.0, -4.5, 0.0));
    head.add_or_replace_child("nose", bare(cube(23, 0).add_box(-1.0, -1.0, -0.5, 2.0, 2.0, 1.0)), PartPose::offset(0.0, -1.0, -4.0));
    root.add_or_replace_child("right_arm", cube(24, 15).add_box(-1.0, -0.5, -1.0, 2.0, 5.0, 2.0), PartPose::offset(-3.0, 15.5, 0.0));
    root.add_or_replace_child("left_arm", cube(16, 15).add_box(-1.0, -0.5, -1.0, 2.0, 5.0, 2.0), PartPose::offset(3.0, 15.5, 0.0));
    root.add_or_replace_child("right_leg", cube(8, 23).add_box(-1.0, -0.5, -1.0, 2.0, 3.0, 2.0), PartPose::offset(-1.0, 21.5, 0.0));
    root.add_or_replace_child("left_leg", cube(0, 23).add_box(-1.0, -0.5, -1.0, 2.0, 3.0, 2.0), PartPose::offset(1.0, 21.5, 0.0));
    LayerDefinition::create(mesh, 64, 64)
}

/// 画的时候要知道的。
#[derive(Clone, Copy, Debug, PartialEq)]
struct State(VillagerData);

/// `VillagerProfessionLayer`：衣服、职业、几级的徽章，一层一层盖上去。
pub struct Clothes {
    adult: HumanoidModel,
    baby: HumanoidModel,
    no_hat: HumanoidModel,
    baby_no_hat: HumanoidModel,
}

impl Clothes {
    pub fn bake(ctx: &mut EntityRendererContext) -> Result<Self, String> {
        let mut model = |name: &str| Ok::<_, String>(HumanoidModel::new(ctx.bake_layer(&layer(name, "main"))?, Style::Zombie));
        Ok(Self { adult: model("zombie_villager")?, baby: model("zombie_villager_baby")?, no_hat: model("zombie_villager_no_hat")?, baby_no_hat: model("zombie_villager_baby_no_hat")? })
    }

    pub fn textures() -> Vec<Identifier> {
        let types = TYPES.iter().flat_map(|(t, _)| [format!("type/{t}"), format!("baby/{t}")]);
        let professions = PROFESSIONS[1..].iter().map(|p| format!("profession/{p}"));
        types.chain(professions).chain(LEVELS.iter().map(|l| format!("profession_level/{l}"))).map(|p| png(&format!("zombie_villager/{p}"))).collect()
    }

    pub fn extract(m: &Mob, state: &mut LivingEntityRenderState) {
        if let Some(d) = m.data::<ZombieData>() {
            state.data.set(State(d.villager));
        }
    }

    pub fn submit(&mut self, s: &LivingEntityRenderState, submit: &mut LayerSubmit) {
        let Some(State(v)) = s.data.get::<State>().copied() else { return };
        let profession = PROFESSIONS[v.profession.unwrap_or(0) as usize];
        // 各地的衣服没有帽子数据：职业的帽子盖了一半的照样露出来
        let hat = hat_of(profession) != Hat::Full;
        let ty = TYPES[v.ty as usize].0;
        let tex = |path: String| png(&format!("zombie_villager/{path}"));
        if s.is_baby {
            return submit(if hat { &mut self.baby } else { &mut self.baby_no_hat } as &mut dyn EntityModel, tex(format!("baby/{ty}")), [1.0; 3]);
        }
        submit(if hat { &mut self.adult } else { &mut self.no_hat } as &mut dyn EntityModel, tex(format!("type/{ty}")), [1.0; 3]);
        if profession == "none" {
            return;
        }
        submit(&mut self.adult as &mut dyn EntityModel, tex(format!("profession/{profession}")), [1.0; 3]);
        if profession != "nitwit" {
            submit(&mut self.adult as &mut dyn EntityModel, tex(format!("profession_level/{}", LEVELS[v.level.clamp(1, 5) as usize - 1])), [1.0; 3]);
        }
    }
}

pub fn register(r: &mut Registrar) {
    r.register_layer_definition(layer("zombie_villager", "main"), || create_body_layer(true));
    r.register_layer_definition(layer("zombie_villager_no_hat", "main"), || create_body_layer(false));
    r.register_layer_definition(layer("zombie_villager_baby", "main"), || create_baby_layer(true));
    r.register_layer_definition(layer("zombie_villager_baby_no_hat", "main"), || create_baby_layer(false));
}
