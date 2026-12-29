//! 僵尸和骷髅的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/HumanoidModel.java、AnimationUtils.java、monster/zombie/{ZombieModel,BabyZombieModel}.java、
//! monster/skeleton/SkeletonModel.java，renderer/entity/{HumanoidMobRenderer,AbstractZombieRenderer,ZombieRenderer,
//! AbstractSkeletonRenderer,SkeletonRenderer}.java、layers/ItemInHandLayer.java
//! 改动：怪物用不到的姿势（潜行、滑翔、游泳、长矛、三叉戟……）没有；拉弓时弓的样子不变（debt.md）。

use super::{RAD, armor::ArmorModels, layer, mc};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar, LayerSubmit, LivingEntityRenderState};
use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, ModelPart, PartDefinition, PartPose, mth_cos, mth_sin};
use modapi::client::render::{ItemDisplayContext, Light, WorldGraphics};
use modapi::{EntityKey, EquipmentSlot, Identifier, Mob, Registrar, Stack, mob_flag};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// 谁的动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Zombie,
    Skeleton,
}

/// `HumanoidRenderState` 里用得到的字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct State {
    main_hand: Option<Stack>,
    off_hand: Option<Stack>,
    /// 0 脚、1 腿、2 胸、3 头。
    armor: [Option<Stack>; 4],
    swing_animation: f32,
    is_aggressive: bool,
    is_holding_bow: bool,
}

/// `HumanoidModel.createMesh(CubeDeformation.NONE, 0)`；`limb` 是手脚的粗细和偏移照谁的。
fn create_mesh(style: Style) -> MeshDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v, mirror| CubeListBuilder::create().tex_offs(u, v).mirror_if(mirror);
    let head = root.add_or_replace_child("head", cube(0, 0, false).add_box(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0), PartPose::ZERO);
    head.add_or_replace_child("hat", cube(32, 0, false).add_box_grown(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0, 0.5), PartPose::ZERO);
    root.add_or_replace_child("body", cube(16, 16, false).add_box(-4.0, 0.0, -2.0, 8.0, 12.0, 4.0), PartPose::ZERO);
    match style {
        Style::Zombie => {
            root.add_or_replace_child("right_arm", cube(40, 16, false).add_box(-3.0, -2.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(-5.0, 2.0, 0.0));
            root.add_or_replace_child("left_arm", cube(40, 16, true).add_box(-1.0, -2.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(5.0, 2.0, 0.0));
            root.add_or_replace_child("right_leg", cube(0, 16, false).add_box(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(-1.9, 12.0, 0.0));
            root.add_or_replace_child("left_leg", cube(0, 16, true).add_box(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0), PartPose::offset(1.9, 12.0, 0.0));
        }
        Style::Skeleton => {
            root.add_or_replace_child("right_arm", cube(40, 16, false).add_box(-1.0, -2.0, -1.0, 2.0, 12.0, 2.0), PartPose::offset(-5.0, 2.0, 0.0));
            root.add_or_replace_child("left_arm", cube(40, 16, true).add_box(-1.0, -2.0, -1.0, 2.0, 12.0, 2.0), PartPose::offset(5.0, 2.0, 0.0));
            root.add_or_replace_child("right_leg", cube(0, 16, false).add_box(-1.0, 0.0, -1.0, 2.0, 12.0, 2.0), PartPose::offset(-2.0, 12.0, 0.0));
            root.add_or_replace_child("left_leg", cube(0, 16, true).add_box(-1.0, 0.0, -1.0, 2.0, 12.0, 2.0), PartPose::offset(2.0, 12.0, 0.0));
        }
    }
    mesh
}

/// 僵尸 64×64（`LayerDefinitions` 的 `humanoidBase`），骷髅 64×32。
pub fn create_body_layer(style: Style) -> LayerDefinition {
    LayerDefinition::create(create_mesh(style), 64, if style == Style::Zombie { 64 } else { 32 })
}

/// `BabyZombieModel.createBodyLayer(CubeDeformation.NONE)`。
pub fn create_baby_zombie_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    root.add_or_replace_child("body", cube(16, 16).add_box(-2.0, -2.5, -1.0, 4.0, 5.0, 2.0), PartPose::offset(0.0, 17.5, 0.0));
    let head: &mut PartDefinition = root.add_or_replace_child(
        "head",
        cube(3, 3).add_box(-3.0, -6.25, -3.0, 6.0, 6.0, 6.0).tex_offs(35, 3).add_box_grown(-3.0, -6.15, -3.0, 6.0, 6.0, 6.0, 0.25),
        PartPose::offset(0.0, 15.25, 0.0),
    );
    head.add_or_replace_child("hat", CubeListBuilder::create(), PartPose::ZERO);
    root.add_or_replace_child("right_arm", cube(36, 16).add_box(-1.0, -0.5, -1.0, 2.0, 5.0, 2.0), PartPose::offset(-3.0, 15.5, 0.0));
    root.add_or_replace_child("left_arm", cube(28, 16).add_box(-1.0, -0.5, -1.0, 2.0, 5.0, 2.0), PartPose::offset(3.0, 15.5, 0.0));
    root.add_or_replace_child("right_leg", cube(8, 16).add_box(-1.0, 0.0, -1.0, 2.0, 4.0, 2.0), PartPose::offset(-1.0, 20.0, 0.0));
    root.add_or_replace_child("left_leg", cube(0, 16).add_box(-1.0, 0.0, -1.0, 2.0, 4.0, 2.0), PartPose::offset(1.0, 20.0, 0.0));
    LayerDefinition::create(mesh, 64, 64)
}

pub struct HumanoidModel {
    root: ModelPart,
    style: Style,
}

impl HumanoidModel {
    pub fn new(root: ModelPart, style: Style) -> Self {
        Self { root, style }
    }
}

/// `AnimationUtils.bobModelPart`。
fn bob(p: &mut ModelPart, age: f32, scale: f32) {
    p.z_rot += scale * (mth_cos(age * 0.09) * 0.05 + 0.05);
    p.x_rot += scale * (mth_sin(age * 0.067) * 0.05);
}

impl EntityModel for HumanoidModel {
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }

    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        let st = s.data.get::<State>().copied().unwrap_or_default();
        let style = self.style;
        let take = |name: &str| self.root.get_child(name).cloned();
        let (Ok(mut head), Ok(mut body), Ok(mut right_arm), Ok(mut left_arm), Ok(mut right_leg), Ok(mut left_leg)) = (take("head"), take("body"), take("right_arm"), take("left_arm"), take("right_leg"), take("left_leg")) else { return };

        (head.x_rot, head.y_rot) = (s.x_rot * RAD, s.y_rot * RAD);
        let (pos, speed) = (s.walk_animation_pos * 0.6662, s.walk_animation_speed);
        right_arm.x_rot = mth_cos(pos + PI) * 2.0 * speed * 0.5;
        left_arm.x_rot = mth_cos(pos) * 2.0 * speed * 0.5;
        right_leg.x_rot = mth_cos(pos) * 1.4 * speed;
        left_leg.x_rot = mth_cos(pos + PI) * 1.4 * speed;
        (right_leg.y_rot, right_leg.z_rot) = (0.005, 0.005);
        (left_leg.y_rot, left_leg.z_rot) = (-0.005, -0.005);

        // ArmPose：EMPTY，骷髅瞄着的时候是 BOW_AND_ARROW
        (right_arm.y_rot, left_arm.y_rot) = (0.0, 0.0);
        if style == Style::Skeleton && st.is_aggressive && st.is_holding_bow {
            right_arm.y_rot = -0.1 + head.y_rot;
            left_arm.y_rot = 0.1 + head.y_rot + 0.4;
            right_arm.x_rot = -FRAC_PI_2 + head.x_rot;
            left_arm.x_rot = -FRAC_PI_2 + head.x_rot;
        }

        // setupAttackAnimation（WHACK，右手）
        let swing = st.swing_animation;
        if swing > 0.0 {
            body.y_rot = mth_sin(swing.sqrt() * TAU) * 0.2;
            let k = 5.0 * s.age_scale;
            right_arm.z = mth_sin(body.y_rot) * k;
            right_arm.x = -mth_cos(body.y_rot) * k;
            left_arm.z = -mth_sin(body.y_rot) * k;
            left_arm.x = mth_cos(body.y_rot) * k;
            right_arm.y_rot += body.y_rot;
            left_arm.y_rot += body.y_rot;
            left_arm.x_rot += body.y_rot;
            let aa = mth_sin((1.0 - (1.0 - swing).powi(4)) * PI);
            let bb = mth_sin(swing * PI) * -(head.x_rot - 0.7) * 0.75;
            right_arm.x_rot -= aa * 1.2 + bb;
            right_arm.y_rot += body.y_rot * 2.0;
            right_arm.z_rot += mth_sin(swing * PI) * -0.4;
        }
        let swing2 = mth_sin(swing * PI);
        let swing1 = mth_sin((1.0 - (1.0 - swing) * (1.0 - swing)) * PI);
        if style == Style::Zombie {
            // AnimationUtils.animateZombieArms
            let raise = !s.is_baby || st.main_hand.is_none();
            let drop = if raise { -PI / if st.is_aggressive { 1.5 } else { 2.25 } } else { 0.0 };
            let side = if raise { 1.0 } else { -1.0 };
            let x = drop + side * swing2 * 1.2 - swing1 * 0.4;
            let y = 0.1 - side * swing2 * 0.6;
            (right_arm.x_rot, right_arm.y_rot, right_arm.z_rot) = (x, -y * side, 0.0);
            (left_arm.x_rot, left_arm.y_rot, left_arm.z_rot) = (x, y * side, 0.0);
        }
        bob(&mut right_arm, s.age_in_ticks, 1.0);
        bob(&mut left_arm, s.age_in_ticks, -1.0);

        if style == Style::Skeleton && st.is_aggressive && !st.is_holding_bow {
            let x = -FRAC_PI_2 - (swing2 * 1.2 - swing1 * 0.4);
            let y = 0.1 - swing2 * 0.6;
            (right_arm.x_rot, right_arm.y_rot, right_arm.z_rot) = (x, -y, 0.0);
            (left_arm.x_rot, left_arm.y_rot, left_arm.z_rot) = (x, y, 0.0);
            bob(&mut right_arm, s.age_in_ticks, 1.0);
            bob(&mut left_arm, s.age_in_ticks, -1.0);
        }

        for (name, p) in [("head", head), ("body", body), ("right_arm", right_arm), ("left_arm", left_arm), ("right_leg", right_leg), ("left_leg", left_leg)] {
            if let Ok(c) = self.root.get_child_mut(name) {
                *c = p;
            }
        }
    }
}

struct HumanoidMobRenderer {
    style: Style,
    adult: HumanoidModel,
    /// 骷髅没有幼体。
    baby: Option<HumanoidModel>,
    armor: ArmorModels,
}

impl HumanoidMobRenderer {
    fn texture(&self, baby: bool) -> Identifier {
        match self.style {
            Style::Zombie if baby => mc("textures/entity/zombie/zombie_baby.png"),
            Style::Zombie => mc("textures/entity/zombie/zombie.png"),
            Style::Skeleton => mc("textures/entity/skeleton/skeleton.png"),
        }
    }
    fn of(&mut self, baby: bool) -> &mut HumanoidModel {
        match &mut self.baby {
            Some(m) if baby => m,
            _ => &mut self.adult,
        }
    }
}

impl EntityRenderer for HumanoidMobRenderer {
    fn textures(&self) -> Vec<Identifier> {
        let mut out = vec![self.texture(false)];
        if self.baby.is_some() {
            out.push(self.texture(true));
        }
        out.extend(super::armor::textures());
        out
    }
    fn extract_render_state(&mut self, m: &Mob, state: &mut LivingEntityRenderState, pt: f32) {
        let at = |s| m.item_by_slot(s);
        let main_hand = at(EquipmentSlot::MainHand);
        // 打人时 `cooldown` 记成 6，一刻减一（`getCurrentSwingDuration` 是 6）
        let swing_animation = if (1..=6).contains(&m.cooldown) { ((6 - m.cooldown) as f32 + pt) / 6.0 } else { 0.0 };
        state.data.set(State {
            main_hand,
            off_hand: at(EquipmentSlot::OffHand),
            armor: [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head].map(at),
            swing_animation,
            is_aggressive: m.flags & mob_flag::AGGRESSIVE != 0,
            is_holding_bow: main_hand.is_some_and(|s| s.name().trim_start_matches("minecraft:") == "bow"),
        });
    }
    fn get_texture_location(&self, s: &LivingEntityRenderState) -> Identifier {
        self.texture(s.is_baby && self.baby.is_some())
    }
    fn model(&mut self, s: &LivingEntityRenderState) -> &mut dyn EntityModel {
        self.of(s.is_baby)
    }
    fn shadow_radius(&self) -> f32 {
        0.5
    }
    fn submit_layers(&mut self, s: &LivingEntityRenderState, submit: &mut LayerSubmit) {
        let armor = s.data.get::<State>().map_or([None; 4], |d| d.armor);
        self.armor.submit(s, &armor, submit);
    }
    /// `ItemInHandLayer`。
    fn submit_custom(&mut self, s: &LivingEntityRenderState, g: &mut dyn WorldGraphics, pose: Mat4, light: Light) {
        let Some(st) = s.data.get::<State>().copied() else { return };
        if st.main_hand.is_none() && st.off_hand.is_none() {
            return;
        }
        let (style, baby) = (self.style, s.is_baby);
        let model = self.of(baby);
        model.root.reset_all();
        model.setup_anim(s);
        let hands = [
            (st.main_hand, "right_arm", 1.0, ItemDisplayContext::ThirdPersonRightHand),
            (st.off_hand, "left_arm", -1.0, ItemDisplayContext::ThirdPersonLeftHand),
        ];
        for (stack, arm, side, display) in hands {
            let (Some(stack), Ok(p)) = (stack, model.root.get_child(arm)) else { continue };
            // SkeletonModel.translateToHand：骷髅的手往外挪一像素
            let x = p.x + if style == Style::Skeleton { side } else { 0.0 };
            let [ox, oy, oz] = if baby { [0.0, 1.0, -4.5] } else { [side, 2.0, -10.0] };
            let at = pose
                * Mat4::from_translation(Vec3::new(x, p.y, p.z) / 16.0)
                * Mat4::from_quat(Quat::from_euler(EulerRot::ZYX, p.z_rot, p.y_rot, p.x_rot))
                * Mat4::from_rotation_x(-FRAC_PI_2)
                * Mat4::from_rotation_y(PI)
                * Mat4::from_translation(Vec3::new(ox, oy, oz) / 16.0);
            g.item(&stack, display, at, light);
        }
    }
}

pub fn register(r: &mut Registrar, zombie: EntityKey, skeleton: EntityKey) {
    r.register_layer_definition(layer("zombie", "main"), || create_body_layer(Style::Zombie));
    r.register_layer_definition(layer("zombie_baby", "main"), create_baby_zombie_layer);
    r.register_layer_definition(layer("skeleton", "main"), || create_body_layer(Style::Skeleton));
    r.register_entity_renderer(zombie, |ctx: &mut EntityRendererContext| {
        let style = Style::Zombie;
        Ok(Box::new(HumanoidMobRenderer {
            style,
            adult: HumanoidModel::new(ctx.bake_layer(&layer("zombie", "main"))?, style),
            baby: Some(HumanoidModel::new(ctx.bake_layer(&layer("zombie_baby", "main"))?, style)),
            armor: ArmorModels::bake(ctx, style)?,
        }))
    });
    r.register_entity_renderer(skeleton, |ctx: &mut EntityRendererContext| {
        let style = Style::Skeleton;
        Ok(Box::new(HumanoidMobRenderer { style, adult: HumanoidModel::new(ctx.bake_layer(&layer("skeleton", "main"))?, style), baby: None, armor: ArmorModels::bake(ctx, style)? }))
    });
}
