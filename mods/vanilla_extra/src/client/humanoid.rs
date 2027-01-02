//! 僵尸、骷髅和它们的变种的模型和渲染器。
//!
//! 照抄原版 26.3 net/minecraft/client/model/HumanoidModel.java、AnimationUtils.java、monster/zombie/{ZombieModel,BabyZombieModel}.java、
//! monster/skeleton/{SkeletonModel,BoggedModel}.java，renderer/entity/{HumanoidMobRenderer,AbstractZombieRenderer,ZombieRenderer,
//! AbstractSkeletonRenderer,SkeletonRenderer,HuskRenderer,StrayRenderer,BoggedRenderer,ParchedRenderer}.java、layers/{ItemInHandLayer,SkeletonClothingLayer}.java
//! 改动：怪物用不到的姿势（潜行、滑翔、游泳、长矛、三叉戟……）没有。

use super::{RAD, armor::ArmorModels, layer, mc, zombie_villager};
use modapi::client::entity::{EntityModel, EntityRenderer, EntityRendererContext, EntityRenderersRegistrar, LayerSubmit, LivingEntityRenderState};
use glam::{EulerRot, Mat4, Quat, Vec3};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, MeshScaling, ModelPart, PartDefinition, PartPose, mth_cos, mth_sin};
use modapi::client::render::{ItemDisplayContext, Light, WorldGraphics};
use modapi::{EquipmentSlot, Identifier, Mob, Registrar, Stack, mob_flag};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};

/// 谁的动作。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Zombie,
    Skeleton,
    /// 模型自己建、动作只用公共的那一段（`client::enderman`）。
    Enderman,
}

/// `HumanoidRenderState` 里用得到的字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct State {
    main_hand: Option<Stack>,
    off_hand: Option<Stack>,
    /// 0 脚、1 腿、2 胸、3 头。
    armor: [Option<Stack>; 4],
    pub(super) swing_animation: f32,
    is_aggressive: bool,
    is_holding_bow: bool,
    /// 正在变成另一种，身子发抖（`isShaking`）。
    is_shaking: bool,
    is_sheared: bool,
}

impl State {
    /// 空着手、没穿东西的，只有挥手。
    pub(super) fn bare(m: &Mob, pt: f32) -> Self {
        Self { swing_animation: swing_animation(m, pt), ..Self::default() }
    }
}

/// `HumanoidModel.createMesh(new CubeDeformation(g), 0)`；`limb` 是手脚的粗细和偏移照谁的。
fn create_mesh(style: Style, g: f32) -> MeshDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v, mirror| CubeListBuilder::create().tex_offs(u, v).mirror_if(mirror);
    let head = root.add_or_replace_child("head", cube(0, 0, false).add_box_grown(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0, g), PartPose::ZERO);
    head.add_or_replace_child("hat", cube(32, 0, false).add_box_grown(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0, g + 0.5), PartPose::ZERO);
    root.add_or_replace_child("body", cube(16, 16, false).add_box_grown(-4.0, 0.0, -2.0, 8.0, 12.0, 4.0, g), PartPose::ZERO);
    match style {
        Style::Zombie | Style::Enderman => {
            root.add_or_replace_child("right_arm", cube(40, 16, false).add_box_grown(-3.0, -2.0, -2.0, 4.0, 12.0, 4.0, g), PartPose::offset(-5.0, 2.0, 0.0));
            root.add_or_replace_child("left_arm", cube(40, 16, true).add_box_grown(-1.0, -2.0, -2.0, 4.0, 12.0, 4.0, g), PartPose::offset(5.0, 2.0, 0.0));
            root.add_or_replace_child("right_leg", cube(0, 16, false).add_box_grown(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0, g), PartPose::offset(-1.9, 12.0, 0.0));
            root.add_or_replace_child("left_leg", cube(0, 16, true).add_box_grown(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0, g), PartPose::offset(1.9, 12.0, 0.0));
        }
        Style::Skeleton => {
            root.add_or_replace_child("right_arm", cube(40, 16, false).add_box_grown(-1.0, -2.0, -1.0, 2.0, 12.0, 2.0, g), PartPose::offset(-5.0, 2.0, 0.0));
            root.add_or_replace_child("left_arm", cube(40, 16, true).add_box_grown(-1.0, -2.0, -1.0, 2.0, 12.0, 2.0, g), PartPose::offset(5.0, 2.0, 0.0));
            root.add_or_replace_child("right_leg", cube(0, 16, false).add_box_grown(-1.0, 0.0, -1.0, 2.0, 12.0, 2.0, g), PartPose::offset(-2.0, 12.0, 0.0));
            root.add_or_replace_child("left_leg", cube(0, 16, true).add_box_grown(-1.0, 0.0, -1.0, 2.0, 12.0, 2.0, g), PartPose::offset(2.0, 12.0, 0.0));
        }
    }
    mesh
}

/// 僵尸 64×64（`LayerDefinitions` 的 `humanoidBase`），骷髅 64×32。
pub fn create_body_layer(style: Style) -> LayerDefinition {
    LayerDefinition::create(create_mesh(style, 0.0), 64, if style == Style::Zombie { 64 } else { 32 })
}

/// 流浪者、沼骸套在外面的衣服（`SkeletonClothingLayer`）。
fn create_clothes_layer(g: f32) -> LayerDefinition {
    LayerDefinition::create(create_mesh(Style::Zombie, g), 64, 32)
}

/// `BoggedModel.createBodyLayer`：骷髅头上顶着两丛红蘑菇、两丛褐蘑菇。
fn create_bogged_layer() -> LayerDefinition {
    let mut mesh = create_mesh(Style::Skeleton, 0.0);
    let head = mesh.get_root().get_child_mut("head").expect("刚建的");
    let mushrooms = head.add_or_replace_child("mushrooms", CubeListBuilder::create(), PartPose::ZERO);
    let list = [
        ("red_mushroom_1", 16, -3.0, [3.0, -8.0, 3.0], [0.0, FRAC_PI_4, 0.0]),
        ("red_mushroom_2", 16, -3.0, [3.0, -8.0, 3.0], [0.0, FRAC_PI_4 * 3.0, 0.0]),
        ("brown_mushroom_1", 22, -3.0, [-3.0, -8.0, -3.0], [0.0, FRAC_PI_4, 0.0]),
        ("brown_mushroom_2", 22, -3.0, [-3.0, -8.0, -3.0], [0.0, FRAC_PI_4 * 3.0, 0.0]),
        ("brown_mushroom_3", 28, -4.0, [-2.0, -1.0, 4.0], [-FRAC_PI_2, 0.0, FRAC_PI_4]),
        ("brown_mushroom_4", 28, -4.0, [-2.0, -1.0, 4.0], [-FRAC_PI_2, 0.0, FRAC_PI_4 * 3.0]),
    ];
    for (name, v, y, [px, py, pz], [rx, ry, rz]) in list {
        mushrooms.add_or_replace_child(name, CubeListBuilder::create().tex_offs(50, v).add_box(-3.0, y, 0.0, 6.0, 4.0, 0.0), PartPose::offset_and_rotation(px, py, pz, rx, ry, rz));
    }
    LayerDefinition::create(mesh, 64, 32)
}

/// `SkeletonModel.createSingleModelDualBodyLayer`：焦骸的骨头和破布在一个模型里。
fn create_parched_layer() -> LayerDefinition {
    let mut mesh = MeshDefinition::new();
    let root = mesh.get_root();
    let cube = |u, v| CubeListBuilder::create().tex_offs(u, v);
    let body = cube(16, 16).add_box(-4.0, 0.0, -2.0, 8.0, 12.0, 4.0).tex_offs(28, 0).add_box(-4.0, 10.0, -2.0, 8.0, 1.0, 4.0).tex_offs(16, 48).add_box_grown(-4.0, 0.0, -2.0, 8.0, 12.0, 4.0, 0.025);
    root.add_or_replace_child("body", body, PartPose::ZERO);
    let head = cube(0, 0).add_box(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0).tex_offs(0, 32).add_box_grown(-4.0, -8.0, -4.0, 8.0, 8.0, 8.0, 0.2);
    root.add_or_replace_child("head", head, PartPose::ZERO).add_or_replace_child("hat", CubeListBuilder::create(), PartPose::ZERO);
    let bone = |u, y| cube(u, 16).add_box(-1.0, y, -1.0, 2.0, 12.0, 2.0);
    root.add_or_replace_child("right_arm", bone(40, -2.0).tex_offs(42, 33).add_box(-1.55, -2.025, -1.5, 3.0, 12.0, 3.0), PartPose::offset(-5.5, 2.0, 0.0));
    root.add_or_replace_child("left_arm", bone(56, -2.0).tex_offs(40, 48).add_box(-1.45, -2.025, -1.5, 3.0, 12.0, 3.0), PartPose::offset(5.5, 2.0, 0.0));
    root.add_or_replace_child("right_leg", bone(0, 0.0).tex_offs(0, 49).add_box(-1.5, 0.0, -1.5, 3.0, 12.0, 3.0), PartPose::offset(-2.0, 12.0, 0.0));
    root.add_or_replace_child("left_leg", bone(0, 0.0).tex_offs(4, 49).add_box(-1.5, 0.0, -1.5, 3.0, 12.0, 3.0), PartPose::offset(2.0, 12.0, 0.0));
    LayerDefinition::create(mesh, 64, 64)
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
    pub(super) foil: bool,
    root: ModelPart,
    style: Style,
}

impl HumanoidModel {
    pub fn new(root: ModelPart, style: Style) -> Self {
        Self { root, style, foil: false }
    }
}

/// `AnimationUtils.bobModelPart`。
fn bob(p: &mut ModelPart, age: f32, scale: f32) {
    p.z_rot += scale * (mth_cos(age * 0.09) * 0.05 + 0.05);
    p.x_rot += scale * (mth_sin(age * 0.067) * 0.05);
}

impl EntityModel for HumanoidModel {
    fn armor_foil(&self) -> bool {
        self.foil
    }
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }

    fn setup_anim(&mut self, s: &LivingEntityRenderState) {
        let st = s.data.get::<State>().cloned().unwrap_or_default();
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

        // BoggedModel：剪过的头上没有蘑菇
        if let Ok(m) = head.get_child_mut("mushrooms") {
            m.visible = !st.is_sheared;
        }
        for (name, p) in [("head", head), ("body", body), ("right_arm", right_arm), ("left_arm", left_arm), ("right_leg", right_leg), ("left_leg", left_leg)] {
            if let Ok(c) = self.root.get_child_mut(name) {
                *c = p;
            }
        }
    }
}

/// `getAttackAnim`：打人时 `cooldown` 记成 6，一刻减一（`getCurrentSwingDuration` 是 6）。
pub(super) fn swing_animation(m: &Mob, pt: f32) -> f32 {
    if (1..=6).contains(&m.cooldown) { ((6 - m.cooldown) as f32 + pt) / 6.0 } else { 0.0 }
}

/// 一种人形怪物长什么样。
struct Look {
    /// 模型的层，也是盔甲的层名的前半（尸壳的大一圈）。
    name: &'static str,
    style: Style,
    /// `textures/entity/` 下的成体、幼体贴图。
    texture: &'static str,
    baby: Option<&'static str>,
    /// 套在外面的衣服。
    clothes: Option<&'static str>,
    armor: &'static str,
}

const ZOMBIE: Look = Look { name: "zombie", style: Style::Zombie, texture: "zombie/zombie", baby: Some("zombie/zombie_baby"), clothes: None, armor: "humanoid_armor" };
const HUSK: Look = Look { name: "husk", style: Style::Zombie, texture: "zombie/husk", baby: Some("zombie/husk_baby"), clothes: None, armor: "husk_armor" };
const ZOMBIE_VILLAGER: Look = Look { name: "zombie_villager", texture: "zombie_villager/zombie_villager", baby: Some("zombie_villager/zombie_villager_baby"), armor: "zombie_villager_armor", ..ZOMBIE };
const SKELETON: Look = Look { name: "skeleton", style: Style::Skeleton, texture: "skeleton/skeleton", baby: None, clothes: None, armor: "humanoid_armor" };
const STRAY: Look = Look { name: "stray", texture: "skeleton/stray", clothes: Some("skeleton/stray_overlay"), ..SKELETON };
const BOGGED: Look = Look { name: "bogged", texture: "skeleton/bogged", clothes: Some("skeleton/bogged_overlay"), ..SKELETON };
const PARCHED: Look = Look { name: "parched", texture: "skeleton/parched", ..SKELETON };

/// `MeshTransformer.scaling(1.0625F)`
pub const HUSK_SCALE: MeshScaling = MeshScaling(1.0625);

pub(super) fn png(path: &str) -> Identifier {
    mc(&format!("textures/entity/{path}.png"))
}

struct HumanoidMobRenderer {
    look: &'static Look,
    adult: HumanoidModel,
    /// 骷髅没有幼体。
    baby: Option<HumanoidModel>,
    clothes: Option<HumanoidModel>,
    /// 僵尸村民的衣服。
    villager: Option<zombie_villager::Clothes>,
    armor: ArmorModels,
    on_head: super::banner::HeadBanner,
}

impl HumanoidMobRenderer {
    fn new(ctx: &mut EntityRendererContext, look: &'static Look, on_head: super::banner::HeadBanner) -> Result<Self, String> {
        let mut model = |name: &str| Ok::<_, String>(HumanoidModel::new(ctx.bake_layer(&layer(name, "main"))?, look.style));
        let adult = model(look.name)?;
        let baby = look.baby.map(|_| model(if look.name == "zombie_villager" { "zombie_villager_baby" } else { "zombie_baby" })).transpose()?;
        let clothes = look.clothes.map(|_| model(&format!("{}_outer", look.name))).transpose()?;
        let villager = (look.name == "zombie_villager").then(|| zombie_villager::Clothes::bake(ctx)).transpose()?;
        Ok(Self { look, adult, baby, clothes, villager, armor: ArmorModels::bake(ctx, look.style, look.armor)?, on_head })
    }
    fn texture(&self, baby: bool) -> Identifier {
        png(self.look.baby.filter(|_| baby).unwrap_or(self.look.texture))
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
        out.extend(self.look.clothes.map(png));
        if self.villager.is_some() {
            out.extend(zombie_villager::Clothes::textures());
        }
        out.extend(super::armor::textures());
        out
    }
    fn extract_render_state(&mut self, m: &Mob, state: &mut LivingEntityRenderState, pt: f32) {
        let at = |s| m.item_by_slot(s);
        let main_hand = at(EquipmentSlot::MainHand);
        if self.villager.is_some() {
            zombie_villager::Clothes::extract(m, state);
        }
        state.data.set(State {
            main_hand: main_hand.clone(),
            off_hand: at(EquipmentSlot::OffHand),
            armor: [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head].map(at),
            swing_animation: swing_animation(m, pt),
            is_aggressive: m.flags & mob_flag::AGGRESSIVE != 0,
            is_holding_bow: main_hand.is_some_and(|s| s.name().trim_start_matches("minecraft:") == "bow"),
            is_shaking: m.flags & mob_flag::CONVERTING != 0,
            is_sheared: m.flags & mob_flag::SHEARED != 0,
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
    /// `isShaking`：身子左右一下一下地抖。
    fn setup_rotations(&self, s: &LivingEntityRenderState) -> Mat4 {
        if !s.data.get::<State>().is_some_and(|d| d.is_shaking) {
            return Mat4::IDENTITY;
        }
        let shake = (s.age_in_ticks.floor() as f64 * 3.25).cos() as f32 * PI * 0.4;
        Mat4::from_rotation_y(-shake * RAD)
    }
    fn submit_layers(&mut self, s: &LivingEntityRenderState, submit: &mut LayerSubmit) {
        let armor = s.data.get::<State>().map_or([const { None }; 4], |d| d.armor.clone());
        self.armor.submit(s, &armor, submit);
        if let Some(v) = &mut self.villager {
            v.submit(s, submit);
        }
        if let (Some(m), Some(tex)) = (&mut self.clothes, self.look.clothes) {
            submit(m as &mut dyn EntityModel, png(tex), [1.0; 3]);
        }
    }
    /// `ItemInHandLayer`，和 `CustomHeadLayer` 里头上戴着旗帜的。
    fn submit_custom(&mut self, s: &LivingEntityRenderState, g: &mut dyn WorldGraphics, pose: Mat4, light: Light) {
        let Some(st) = s.data.get::<State>().cloned() else { return };
        let on_head = st.armor[3].clone().filter(|s| crate::banner::base_color(s).is_some());
        if st.main_hand.is_none() && st.off_hand.is_none() && on_head.is_none() {
            return;
        }
        let (style, baby) = (self.look.style, s.is_baby);
        let banner = on_head.clone().map(|_| self.on_head.clone());
        let model = self.of(baby);
        model.root.reset_all();
        model.setup_anim(s);
        // 尸壳整个放大一点（`root().translateAndRotate`）
        let r = &model.root;
        let pose = pose * super::banner::part_transform(Vec3::new(r.x, r.y, r.z), r.x_rot, r.y_rot, r.z_rot) * Mat4::from_scale(Vec3::new(r.x_scale, r.y_scale, r.z_scale));
        if let (Some(stack), Some(b), Ok(h)) = (on_head, banner, model.root.get_child("head")) {
            b.submit(g, &stack, pose * super::banner::part_transform(Vec3::new(h.x, h.y, h.z), h.x_rot, h.y_rot, h.z_rot), light);
        }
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

pub fn register(r: &mut Registrar, k: &super::Keys, on_head: &super::banner::HeadBanner) {
    r.register_layer_definition(layer("zombie", "main"), || create_body_layer(Style::Zombie));
    r.register_layer_definition(layer("zombie_baby", "main"), create_baby_zombie_layer);
    zombie_villager::register(r);
    r.register_layer_definition(layer("husk", "main"), || create_body_layer(Style::Zombie).apply(&HUSK_SCALE));
    r.register_layer_definition(layer("skeleton", "main"), || create_body_layer(Style::Skeleton));
    r.register_layer_definition(layer("stray", "main"), || create_body_layer(Style::Skeleton));
    r.register_layer_definition(layer("stray_outer", "main"), || create_clothes_layer(0.25));
    r.register_layer_definition(layer("bogged", "main"), create_bogged_layer);
    r.register_layer_definition(layer("bogged_outer", "main"), || create_clothes_layer(0.2));
    r.register_layer_definition(layer("parched", "main"), create_parched_layer);
    let looks = [(k.zombie, &ZOMBIE), (k.husk, &HUSK), (k.zombie_villager, &ZOMBIE_VILLAGER), (k.skeleton, &SKELETON), (k.stray, &STRAY), (k.bogged, &BOGGED), (k.parched, &PARCHED)];
    for (key, look) in looks {
        let on_head = on_head.clone();
        r.register_entity_renderer(key, move |ctx: &mut EntityRendererContext| Ok(Box::new(HumanoidMobRenderer::new(ctx, look, on_head.clone())?)));
    }
}
