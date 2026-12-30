//! 村民的模型、衣服的层和抱着的东西。
//!
//! 照抄原版 26.3 net/minecraft/client/model/npc/{VillagerModel,BabyVillagerModel}.java、
//! renderer/entity/VillagerRenderer.java、layers/{VillagerProfessionLayer,CrossedArmsItemLayer}.java
//! 改动：没有头上戴东西的层（村民身上没有盔甲）；躺在床上的摆放在引擎里（`client` 的 `mobs.rs`）。

use super::zombie_villager::{Hat, LEVELS, hat_of};
use super::{RAD, layer, mc};
use crate::villager::Villager;
use crate::zombie_villager::{PROFESSIONS, TYPES};
use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar, LayerSubmit, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, MeshScaling, ModelPart, PartPose, mth_cos, mth_sin};
use modapi::client::render::{ItemDisplayContext, Light, WorldGraphics};
use modapi::{EntityKey, EquipmentSlot, Identifier, Mob, Registrar, Stack};
use std::f32::consts::{FRAC_PI_2, PI};

fn png(path: &str) -> Identifier {
    mc(&format!("textures/entity/villager/{path}.png"))
}

/// `VillagerModel.createBodyModel`；`hat` 是 false 的头上什么都没有（`createNoHatModel`）。
pub fn create_body_layer(hat: bool) -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    let bare = |c| if hat { c } else { CubeListBuilder::create() };
    let head = root.add_or_replace_child("head", bare(cube(0, 0).add_box(-4.0, -10.0, -4.0, 8.0, 10.0, 8.0)), PartPose::ZERO);
    let top = head.add_or_replace_child("hat", bare(cube(32, 0).add_box_grown(-4.0, -10.0, -4.0, 8.0, 10.0, 8.0, 0.51)), PartPose::ZERO);
    top.add_or_replace_child("hat_rim", bare(cube(30, 47).add_box(-8.0, -8.0, -6.0, 16.0, 16.0, 1.0)), PartPose::offset_and_rotation(0.0, 0.0, 0.0, -FRAC_PI_2, 0.0, 0.0));
    head.add_or_replace_child("nose", bare(cube(24, 0).add_box(-1.0, -1.0, -6.0, 2.0, 4.0, 2.0)), PartPose::offset(0.0, -2.0, 0.0));
    let body = root.add_or_replace_child("body", cube(16, 20).add_box(-4.0, 0.0, -3.0, 8.0, 12.0, 6.0), PartPose::ZERO);
    body.add_or_replace_child("jacket", cube(0, 38).add_box_grown(-4.0, 0.0, -3.0, 8.0, 20.0, 6.0, 0.5), PartPose::ZERO);
    let arms = cube(44, 22).add_box(-8.0, -2.0, -2.0, 4.0, 8.0, 4.0).tex_offs(44, 22).mirror().add_box(4.0, -2.0, -2.0, 4.0, 8.0, 4.0).mirror_if(false);
    root.add_or_replace_child("arms", arms.tex_offs(40, 38).add_box(-4.0, 2.0, -2.0, 8.0, 4.0, 4.0), PartPose::offset_and_rotation(0.0, 3.0, -1.0, -0.75, 0.0, 0.0));
    root.add_or_replace_child("right_leg", cube(0, 22).add_box(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(-2.0, 12.0, 0.0));
    root.add_or_replace_child("left_leg", cube(0, 22).mirror().add_box(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(2.0, 12.0, 0.0));
    // `LayerDefinitions` 的 `villagerLikeScale`；小的不缩
    LayerDefinition::create(mesh, 64, 64).apply(&MeshScaling(0.9375))
}

/// `BabyVillagerModel.createBodyModel`、`createNoHatModel`。
pub fn create_baby_layer(hat: bool) -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    let bare = |c| if hat { c } else { CubeListBuilder::create() };
    let arms = root.add_or_replace_child("arms", CubeListBuilder::create(), PartPose::offset(0.0, 17.5, 0.0));
    let hands = cube(36, 15).add_box(-1.0, -2.4925, -1.8401, 2.0, 4.0, 2.0).tex_offs(16, 15).add_box(5.0, -2.4925, -1.8401, 2.0, 4.0, 2.0);
    arms.add_or_replace_child("right_hand", hands, PartPose::offset_and_rotation(-3.0, 1.4025, -0.9599, -1.0472, 0.0, 0.0));
    arms.add_or_replace_child("middlearm_r1", cube(24, 17).add_box(-2.0, -0.9924, -0.9825, 4.0, 2.0, 2.0), PartPose::offset_and_rotation(0.0, 0.9024, -1.8175, -1.0472, 0.0, 0.0));
    root.add_or_replace_child("right_leg", cube(8, 23).add_box(-1.0, -0.5, -1.0, 2.0, 3.0, 2.0), PartPose::offset(-1.0, 21.5, 0.0));
    root.add_or_replace_child("left_leg", cube(0, 23).add_box(-1.0, -0.5, -1.0, 2.0, 3.0, 2.0), PartPose::offset(1.0, 21.5, 0.0));
    let head = root.add_or_replace_child("head", bare(cube(0, 0).add_box(-4.0, -8.0, -3.5, 8.0, 8.0, 7.0)), PartPose::offset(0.0, 16.0, 0.0));
    head.add_or_replace_child("hat", bare(cube(0, 30).add_box_grown(-4.0, -4.0, -3.5, 8.0, 8.0, 7.0, 0.3)), PartPose::offset(0.0, -4.0, 0.0));
    head.add_or_replace_child("hat_rim", bare(cube(0, 45).add_box(-7.0, -0.5, -6.0, 14.0, 1.0, 12.0)), PartPose::offset(0.0, -4.5, 0.0));
    head.add_or_replace_child("nose", bare(cube(23, 0).add_box(-1.0, 0.0, -0.5, 2.0, 2.0, 1.0)), PartPose::offset(0.0, -2.0, -4.0));
    root.add_or_replace_child("body", cube(0, 15).add_box(-2.0, -2.75, -1.5, 4.0, 5.0, 3.0), PartPose::offset(0.0, 18.75, 0.0));
    root.add_or_replace_child("bb_main", cube(16, 21).add_box_grown(-2.5, -8.0, -1.5, 4.0, 6.0, 3.0, 0.2), PartPose::offset(0.5, 24.0, 0.0));
    LayerDefinition::create(mesh, 64, 64)
}

/// `VillagerRenderState` 里用得到的。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    ty: u8,
    profession: u8,
    level: u8,
    is_unhappy: bool,
    held_item: Option<Stack>,
}

/// `VillagerModel.setupAnim`
struct VillagerModel(ModelPart);

impl EntityModel for VillagerModel {
    fn root(&self) -> &ModelPart {
        &self.0
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.0
    }
    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        let unhappy = s.data.get::<State>().is_some_and(|d| d.is_unhappy);
        if let Ok(p) = self.0.get_child_mut("head") {
            p.y_rot = s.y_rot * RAD;
            (p.x_rot, p.z_rot) = if unhappy { (0.4, 0.3 * mth_sin(0.45 * s.age_in_ticks)) } else { (s.x_rot * RAD, 0.0) };
        }
        for (name, phase) in [("right_leg", 0.0), ("left_leg", PI)] {
            if let Ok(p) = self.0.get_child_mut(name) {
                p.x_rot = mth_cos(s.walk_animation_pos * 0.6662 + phase) * 1.4 * s.walk_animation_speed * 0.5;
                p.y_rot = 0.0;
            }
        }
    }
}

/// `ModelPart.translateAndRotate`
fn translate_and_rotate(p: PartPose) -> Mat4 {
    Mat4::from_translation(Vec3::new(p.x, p.y, p.z) / 16.0) * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, p.z_rot, p.y_rot, p.x_rot)) * Mat4::from_scale(Vec3::new(p.x_scale, p.y_scale, p.z_scale))
}

struct VillagerRenderer {
    adult: VillagerModel,
    baby: VillagerModel,
    no_hat: VillagerModel,
    baby_no_hat: VillagerModel,
}

impl VillagerRenderer {
    fn bake(ctx: &mut EntityRendererContext) -> Result<Self, String> {
        let mut model = |name: &str| Ok::<_, String>(VillagerModel(ctx.bake_layer(&layer(name, "main"))?));
        Ok(Self { adult: model("villager")?, baby: model("villager_baby")?, no_hat: model("villager_no_hat")?, baby_no_hat: model("villager_baby_no_hat")? })
    }
}

impl EntityRenderer for VillagerRenderer {
    fn textures(&self) -> Vec<Identifier> {
        let types = TYPES.iter().flat_map(|(t, _)| [format!("type/{t}"), format!("baby/{t}")]);
        let professions = PROFESSIONS[1..].iter().map(|p| format!("profession/{p}"));
        let levels = LEVELS.iter().map(|l| format!("profession_level/{l}"));
        ["villager".to_string(), "villager_baby".to_string()].into_iter().chain(types).chain(professions).chain(levels).map(|p| png(&p)).collect()
    }
    fn extract_render_state(&mut self, m: &Mob, s: &mut LivingEntityRenderState, _pt: f32) {
        let Some(d) = m.data::<Villager>() else { return };
        s.data.set(State { ty: d.ty, profession: d.profession, level: d.level, is_unhappy: d.unhappy > 0, held_item: m.item_by_slot(EquipmentSlot::MainHand) });
    }
    fn get_texture_location(&self, s: &LivingEntityRenderState) -> Identifier {
        png(if s.is_baby { "villager_baby" } else { "villager" })
    }
    fn model(&mut self, s: &LivingEntityRenderState) -> &mut dyn EntityModel {
        if s.is_baby { &mut self.baby } else { &mut self.adult }
    }
    fn shadow_radius(&self) -> f32 {
        0.5
    }
    /// `VillagerProfessionLayer`
    fn submit_layers(&mut self, s: &LivingEntityRenderState, submit: &mut LayerSubmit) {
        let Some(v) = s.data.get::<State>().copied() else { return };
        let profession = PROFESSIONS.get(v.profession as usize).copied().unwrap_or("none");
        let ty = TYPES.get(v.ty as usize).map_or("plains", |t| t.0);
        // 沙漠、雪地的衣服自己带着整顶帽子（`type/<种类>.png.mcmeta`），碰上只盖一半的职业帽子就不画
        let own = matches!(ty, "desert" | "snow");
        let hat = match hat_of(profession) {
            Hat::None => true,
            Hat::Partial => !own,
            Hat::Full => false,
        };
        if s.is_baby {
            let m = if hat { &mut self.baby } else { &mut self.baby_no_hat };
            return submit(m, png(&format!("baby/{ty}")), [1.0; 3]);
        }
        let m = if hat { &mut self.adult } else { &mut self.no_hat };
        submit(m, png(&format!("type/{ty}")), [1.0; 3]);
        if profession == "none" {
            return;
        }
        submit(&mut self.adult, png(&format!("profession/{profession}")), [1.0; 3]);
        if profession != "nitwit" {
            submit(&mut self.adult, png(&format!("profession_level/{}", LEVELS[v.level.clamp(1, 5) as usize - 1])), [1.0; 3]);
        }
    }
    /// `CrossedArmsItemLayer`
    fn submit_custom(&mut self, s: &LivingEntityRenderState, g: &mut dyn WorldGraphics, pose: Mat4, light: Light) {
        let Some(stack) = s.data.get::<State>().and_then(|d| d.held_item) else { return };
        let root = if s.is_baby { &self.baby.0 } else { &self.adult.0 };
        let Ok(arms) = root.get_child("arms") else { return };
        // translateToArms
        let at = pose
            * translate_and_rotate(root.initial_pose())
            * translate_and_rotate(arms.initial_pose())
            * Mat4::from_rotation_x(0.75)
            * Mat4::from_scale(Vec3::splat(1.07))
            * Mat4::from_translation(Vec3::new(0.0, 0.13, -0.34))
            * Mat4::from_rotation_x(PI);
        g.item(&stack, ItemDisplayContext::Ground, at, light);
    }
}

pub fn register(r: &mut Registrar, key: EntityKey) {
    r.register_layer_definition(layer("villager", "main"), || create_body_layer(true));
    r.register_layer_definition(layer("villager_no_hat", "main"), || create_body_layer(false));
    r.register_layer_definition(layer("villager_baby", "main"), || create_baby_layer(true));
    r.register_layer_definition(layer("villager_baby_no_hat", "main"), || create_baby_layer(false));
    r.register_entity_renderer(key, |ctx| Ok(Box::new(VillagerRenderer::bake(ctx)?)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 这样穿的，每一层用的模型头上有没有东西。
    fn heads(ty: &str, profession: &str, is_baby: bool) -> Vec<bool> {
        let part = |def: LayerDefinition| VillagerModel(def.bake_root());
        let mut r = VillagerRenderer {
            adult: part(create_body_layer(true)),
            baby: part(create_baby_layer(true)),
            no_hat: part(create_body_layer(false)),
            baby_no_hat: part(create_baby_layer(false)),
        };
        let mut s = LivingEntityRenderState {
            entity_type: mc("villager"),
            age_in_ticks: 0.0,
            body_rot: 0.0,
            y_rot: 0.0,
            x_rot: 0.0,
            walk_animation_pos: 0.0,
            walk_animation_speed: 0.0,
            is_baby,
            scale: 1.0,
            age_scale: 1.0,
            death_time: 0.0,
            has_red_overlay: false,
            is_in_water: false,
            custom_name: None,
            data: Default::default(),
        };
        let at = |list: &[&str], n: &str| list.iter().position(|x| *x == n).expect("有这一种") as u8;
        s.data.set(State { ty: at(&TYPES.map(|t| t.0), ty), profession: at(&PROFESSIONS, profession), level: 1, ..Default::default() });
        let mut out = Vec::new();
        r.submit_layers(&s, &mut |m, _, _| out.push(!m.root().get_child("head").expect("有头").cubes.is_empty()));
        out
    }

    /// 帽子盖多少照 26.3 jar 里 `type/`、`profession/` 的 `.png.mcmeta`：沙漠、雪地的衣服整顶，农民整顶，屠夫一半，盔甲匠没写。
    #[test]
    fn work_hats_replace_the_clothes_hat() {
        assert_eq!(heads("desert", "none", false), [true]);
        assert_eq!(heads("plains", "farmer", false), [false, true, true]);
        assert_eq!(heads("desert", "farmer", false), [false, true, true]);
        assert_eq!(heads("plains", "butcher", false), [true, true, true]);
        assert_eq!(heads("snow", "butcher", false), [false, true, true]);
        assert_eq!(heads("snow", "armorer", false), [true, true, true]);
        assert_eq!((heads("snow", "none", true), heads("snow", "farmer", true)), (vec![true], vec![false]));
    }
}
