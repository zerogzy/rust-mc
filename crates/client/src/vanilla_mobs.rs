//! 牛、猪、羊、鸡、狼、狐狸、猫的原版模型和渲染器（openspec 变更 vanilla-animal-models）。
//!
//! 照抄原版 26.3 `client/model/animal/{cow,pig,sheep,chicken,wolf,fox,feline}`、`QuadrupedModel`、
//! `client/renderer/entity/{Cow,Pig,Sheep,Chicken,Wolf,Fox,Cat}Renderer`、`layers/{SheepWool,SheepWoolUndercoat,WolfCollar,CatCollar}Layer`，
//! 层的登记照 `client/model/geom/LayerDefinitions`。
//! 改动：和模组生物走同一套渲染器接口（`modapi::client::entity`），由 [`content`] 登记，`Herd::load` 接在模组的前面；
//! 牛、猪、鸡只有温带的样子（引擎的动物没有寒带、暖带变种）；猪的鞍在 `things.rs`。
//! 贴图从本机的官方 jar 读，有资源包时先看资源包。

use modapi::client::entity::{EntityModel, EntityRenderContent, EntityRenderer, EntityRendererContext, LayerSubmit, LivingEntityRenderState};
use modapi::client::model::{CubeListBuilder, LayerDefinition, MeshDefinition, MeshScaling, ModelLayerLocation, ModelPart, PartDefinition, PartPose, mth_cos, mth_sin};
use modapi::{EntityKey, Identifier};
use sim::mob::{Kind, Mob, flag};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};
use std::sync::Arc;

type Def = LayerDefinition;
type State = LivingEntityRenderState;

const RAD: f32 = PI / 180.0;

/// 换成原版画法的动物（蜜蜂在 `things.rs`，本来就是原版的）。
pub const KINDS: [Kind; 7] = [Kind::Cow, Kind::Pig, Kind::Sheep, Kind::Chicken, Kind::Wolf, Kind::Fox, Kind::Cat];

fn name_of(k: Kind) -> &'static str {
    match k {
        Kind::Cow => "cow",
        Kind::Pig => "pig",
        Kind::Sheep => "sheep",
        Kind::Chicken => "chicken",
        Kind::Wolf => "wolf",
        Kind::Fox => "fox",
        _ => "cat",
    }
}

fn mc(path: &str) -> Identifier {
    Identifier::of("minecraft", path).expect("原版的名字都合法")
}

fn layer(name: &str, part: &'static str) -> ModelLayerLocation {
    ModelLayerLocation::new(mc(name), part)
}

/// 这些动物的层和渲染器。
pub fn content() -> EntityRenderContent {
    let mut c = EntityRenderContent::default();
    for (at, f) in LAYERS {
        c.layers.push((layer(at.0, at.1), Arc::new(f)));
    }
    for k in KINDS {
        c.renderers.push((EntityKey { id: mc(name_of(k)), kind: k }, Arc::new(move |ctx: &mut EntityRendererContext| Ok(Box::new(Animal::new(k, ctx)?) as Box<dyn EntityRenderer>))));
    }
    c
}

/// `LayerDefinitions.createRoots` 里的这几个。
type LayerRow = ((&'static str, &'static str), fn() -> Def);
const LAYERS: [LayerRow; 19] = [
    (("cow", "main"), cow),
    (("cow_baby", "main"), cow_baby),
    (("pig", "main"), pig),
    (("pig_baby", "main"), pig_baby),
    (("sheep", "main"), sheep),
    (("sheep_baby", "main"), sheep_baby),
    (("sheep", "wool"), sheep_fur),
    (("sheep_baby", "wool"), sheep_baby),
    (("sheep", "wool_undercoat"), sheep),
    (("chicken", "main"), chicken),
    (("chicken_baby", "main"), chicken_baby),
    (("wolf", "main"), wolf),
    (("wolf_baby", "main"), wolf_baby),
    (("fox", "main"), fox),
    (("fox_baby", "main"), fox_baby),
    (("cat", "main"), || feline(0.0).apply(&MeshScaling(0.8))),
    (("cat_baby", "main"), feline_baby),
    (("cat", "collar"), || feline(0.01).apply(&MeshScaling(0.8))),
    (("cat_baby", "collar"), || feline_baby().apply(&MeshScaling(1.01))),
];

// ---------------- 模型 ----------------

fn cubes() -> CubeListBuilder {
    CubeListBuilder::create()
}

fn at(x: f32, y: f32, z: f32) -> PartPose {
    PartPose::offset(x, y, z)
}

/// 躺平的身子：绕 x 转 90 度。
fn flat(x: f32, y: f32, z: f32) -> PartPose {
    PartPose::offset_and_rotation(x, y, z, FRAC_PI_2, 0.0, 0.0)
}

fn mesh(tw: u32, th: u32, f: impl FnOnce(&mut PartDefinition)) -> Def {
    let mut m = MeshDefinition::new();
    f(m.get_root());
    LayerDefinition::create(m, tw, th)
}

/// `CowModel.createBodyLayer`。
fn cow() -> Def {
    mesh(64, 64, |r| {
        let head = cubes().tex_offs(0, 0).add_box(-4.0, -4.0, -6.0, 8.0, 8.0, 6.0).tex_offs(1, 33).add_box(-3.0, 1.0, -7.0, 6.0, 3.0, 1.0);
        let head = head.tex_offs(22, 0).add_box(-5.0, -5.0, -5.0, 1.0, 3.0, 1.0).tex_offs(22, 0).add_box(4.0, -5.0, -5.0, 1.0, 3.0, 1.0);
        r.add_or_replace_child("head", head, at(0.0, 4.0, -8.0));
        let body = cubes().tex_offs(18, 4).add_box(-6.0, -10.0, -7.0, 12.0, 18.0, 10.0).tex_offs(52, 0).add_box(-2.0, 2.0, -8.0, 4.0, 6.0, 1.0);
        r.add_or_replace_child("body", body, flat(0.0, 5.0, 2.0));
        let left = cubes().mirror().tex_offs(0, 16).add_box(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0);
        let right = cubes().tex_offs(0, 16).add_box(-2.0, 0.0, -2.0, 4.0, 12.0, 4.0);
        r.add_or_replace_child("right_hind_leg", right.clone(), at(-4.0, 12.0, 7.0));
        r.add_or_replace_child("left_hind_leg", left.clone(), at(4.0, 12.0, 7.0));
        r.add_or_replace_child("right_front_leg", right, at(-4.0, 12.0, -5.0));
        r.add_or_replace_child("left_front_leg", left, at(4.0, 12.0, -5.0));
    })
}

/// `BabyCowModel.createBodyLayer`。
fn cow_baby() -> Def {
    mesh(64, 64, |r| {
        let head = cubes().tex_offs(0, 18).add_box(-3.0, -4.569, -4.8333, 6.0, 6.0, 5.0).tex_offs(8, 29).add_box(3.0, -5.569, -3.8333, 1.0, 2.0, 1.0);
        let head = head.tex_offs(4, 29).mirror().add_box(-4.0, -5.569, -3.8333, 1.0, 2.0, 1.0).mirror_if(false).tex_offs(12, 29).add_box(-2.0, -1.569, -5.8333, 4.0, 3.0, 1.0);
        r.add_or_replace_child("head", head, at(0.0, 13.569, -5.1667));
        r.add_or_replace_child("body", cubes().tex_offs(0, 0).add_box(-7.0, -7.0, -1.0, 8.0, 6.0, 12.0), at(3.0, 19.0, -5.0));
        let leg = |u, v| cubes().tex_offs(u, v).add_box(-1.5, 0.0, -1.5, 3.0, 6.0, 3.0);
        r.add_or_replace_child("right_front_leg", leg(22, 18), at(-2.5, 18.0, -3.5));
        r.add_or_replace_child("left_front_leg", leg(34, 18), at(2.5, 18.0, -3.5));
        r.add_or_replace_child("right_hind_leg", leg(22, 27), at(-2.5, 18.0, 3.5));
        r.add_or_replace_child("left_hind_leg", leg(34, 27), at(2.5, 18.0, 3.5));
    })
}

/// `QuadrupedModel.createLegs`。
fn legs(r: &mut PartDefinition, mirror_left: bool, mirror_right: bool, size: f32) {
    let right = cubes().mirror_if(mirror_right).tex_offs(0, 16).add_box(-2.0, 0.0, -2.0, 4.0, size, 4.0);
    let left = cubes().mirror_if(mirror_left).tex_offs(0, 16).add_box(-2.0, 0.0, -2.0, 4.0, size, 4.0);
    r.add_or_replace_child("right_hind_leg", right.clone(), at(-3.0, 24.0 - size, 7.0));
    r.add_or_replace_child("left_hind_leg", left.clone(), at(3.0, 24.0 - size, 7.0));
    r.add_or_replace_child("right_front_leg", right, at(-3.0, 24.0 - size, -5.0));
    r.add_or_replace_child("left_front_leg", left, at(3.0, 24.0 - size, -5.0));
}

/// `PigModel.createBodyLayer(NONE)`。
fn pig() -> Def {
    mesh(64, 64, |r| {
        r.add_or_replace_child("head", cubes().tex_offs(0, 0).add_box(-4.0, -4.0, -8.0, 8.0, 8.0, 8.0).tex_offs(16, 16).add_box(-2.0, 0.0, -9.0, 4.0, 3.0, 1.0), at(0.0, 12.0, -6.0));
        r.add_or_replace_child("body", cubes().tex_offs(28, 8).add_box(-5.0, -10.0, -7.0, 10.0, 16.0, 8.0), flat(0.0, 11.0, 2.0));
        legs(r, true, false, 6.0);
    })
}

/// `BabyPigModel.createBodyLayer`。
fn pig_baby() -> Def {
    mesh(32, 32, |r| {
        r.add_or_replace_child("body", cubes().tex_offs(0, 0).add_box(-3.5, -3.0, -4.5, 7.0, 6.0, 9.0), at(0.0, 19.0, 0.5));
        let head = cubes().tex_offs(0, 15).add_box_grown(-3.5, -5.0, -5.0, 7.0, 6.0, 6.0, 0.025).tex_offs(6, 27).add_box_grown(-1.5, -1.975, -6.0, 3.0, 2.0, 1.0, 0.015);
        r.add_or_replace_child("head", head, at(0.0, 19.0, -2.0));
        let leg = |u, v| cubes().tex_offs(u, v).add_box(-1.0, 0.0, -1.0, 2.0, 2.0, 2.0);
        r.add_or_replace_child("left_front_leg", leg(0, 0), at(2.5, 22.0, -3.0));
        r.add_or_replace_child("right_front_leg", leg(23, 0), at(-2.5, 22.0, -3.0));
        r.add_or_replace_child("left_hind_leg", leg(0, 4), at(2.5, 22.0, 4.0));
        r.add_or_replace_child("right_hind_leg", leg(23, 4), at(-2.5, 22.0, 4.0));
    })
}

/// `SheepModel.createBodyLayer`。
fn sheep() -> Def {
    mesh(64, 32, |r| {
        r.add_or_replace_child("head", cubes().tex_offs(0, 0).add_box(-3.0, -4.0, -6.0, 6.0, 6.0, 8.0), at(0.0, 6.0, -8.0));
        r.add_or_replace_child("body", cubes().tex_offs(28, 8).add_box(-4.0, -10.0, -7.0, 8.0, 16.0, 6.0), flat(0.0, 5.0, 2.0));
        legs(r, false, true, 12.0);
    })
}

/// `SheepFurModel.createFurLayer`。
fn sheep_fur() -> Def {
    mesh(64, 32, |r| {
        r.add_or_replace_child("head", cubes().tex_offs(0, 0).add_box_grown(-3.0, -4.0, -4.0, 6.0, 6.0, 6.0, 0.6), at(0.0, 6.0, -8.0));
        r.add_or_replace_child("body", cubes().tex_offs(28, 8).add_box_grown(-4.0, -10.0, -7.0, 8.0, 16.0, 6.0, 1.75), flat(0.0, 5.0, 2.0));
        let leg = cubes().tex_offs(0, 16).add_box_grown(-2.0, 0.0, -2.0, 4.0, 6.0, 4.0, 0.5);
        r.add_or_replace_child("right_hind_leg", leg.clone(), at(-3.0, 12.0, 7.0));
        r.add_or_replace_child("left_hind_leg", leg.clone(), at(3.0, 12.0, 7.0));
        r.add_or_replace_child("right_front_leg", leg.clone(), at(-3.0, 12.0, -5.0));
        r.add_or_replace_child("left_front_leg", leg, at(3.0, 12.0, -5.0));
    })
}

/// `BabySheepModel.createBodyLayer`。
fn sheep_baby() -> Def {
    mesh(64, 32, |r| {
        r.add_or_replace_child("body", cubes().tex_offs(0, 10).add_box(-3.0, -2.0, -4.5, 6.0, 4.0, 9.0), at(0.0, 17.0, 0.5));
        r.add_or_replace_child("head", cubes().tex_offs(0, 0).add_box(-2.5, -4.5, -3.5, 5.0, 5.0, 5.0), at(0.0, 15.5, -2.5));
        let leg = |u, v| cubes().tex_offs(u, v).add_box(-1.0, 0.0, -1.0, 2.0, 5.0, 2.0);
        r.add_or_replace_child("right_hind_leg", leg(0, 23), at(-2.0, 19.0, 3.0));
        r.add_or_replace_child("left_hind_leg", leg(24, 12), at(2.0, 19.0, 3.0));
        r.add_or_replace_child("right_front_leg", leg(8, 23), at(-2.0, 19.0, -2.0));
        r.add_or_replace_child("left_front_leg", leg(24, 5), at(2.0, 19.0, -2.0));
    })
}

/// `AdultChickenModel.createBodyLayer`。
fn chicken() -> Def {
    mesh(64, 32, |r| {
        let head = r.add_or_replace_child("head", cubes().tex_offs(0, 0).add_box(-2.0, -6.0, -2.0, 4.0, 6.0, 3.0), at(0.0, 15.0, -4.0));
        head.add_or_replace_child("beak", cubes().tex_offs(14, 0).add_box(-2.0, -4.0, -4.0, 4.0, 2.0, 2.0), PartPose::ZERO);
        head.add_or_replace_child("red_thing", cubes().tex_offs(14, 4).add_box(-1.0, -2.0, -3.0, 2.0, 2.0, 2.0), PartPose::ZERO);
        r.add_or_replace_child("body", cubes().tex_offs(0, 9).add_box(-3.0, -4.0, -3.0, 6.0, 8.0, 6.0), flat(0.0, 16.0, 0.0));
        let leg = cubes().tex_offs(26, 0).add_box(-1.0, 0.0, -3.0, 3.0, 5.0, 3.0);
        r.add_or_replace_child("right_leg", leg.clone(), at(-2.0, 19.0, 1.0));
        r.add_or_replace_child("left_leg", leg, at(1.0, 19.0, 1.0));
        r.add_or_replace_child("right_wing", cubes().tex_offs(24, 13).add_box(0.0, 0.0, -3.0, 1.0, 4.0, 6.0), at(-4.0, 13.0, 0.0));
        r.add_or_replace_child("left_wing", cubes().tex_offs(24, 13).add_box(-1.0, 0.0, -3.0, 1.0, 4.0, 6.0), at(4.0, 13.0, 0.0));
    })
}

/// `BabyChickenModel.createBodyLayer`。
fn chicken_baby() -> Def {
    mesh(16, 16, |r| {
        r.add_or_replace_child("body", cubes().tex_offs(0, 0).add_box(-2.0, -2.25, -0.75, 4.0, 4.0, 4.0).tex_offs(10, 8).add_box(-1.0, -0.25, -1.75, 2.0, 1.0, 1.0), at(0.0, 20.25, -1.25));
        let leg = |a: (i32, i32), b: (i32, i32)| cubes().tex_offs(a.0, a.1).add_box(-0.5, 0.0, 0.0, 1.0, 2.0, 0.0).tex_offs(b.0, b.1).add_box(-0.5, 2.0, -1.0, 1.0, 0.0, 1.0);
        r.add_or_replace_child("left_leg", leg((2, 2), (0, 1)), at(1.0, 22.0, 0.5));
        r.add_or_replace_child("right_leg", leg((0, 2), (0, 0)), at(-1.0, 22.0, 0.5));
        r.add_or_replace_child("right_wing", cubes().tex_offs(6, 8).add_box(0.0, 0.0, -1.0, 1.0, 0.0, 2.0), at(2.0, 20.0, 0.0));
        r.add_or_replace_child("left_wing", cubes().tex_offs(4, 8).add_box(-1.0, 0.0, -1.0, 1.0, 0.0, 2.0), at(-2.0, 20.0, 0.0));
    })
}

/// `AdultWolfModel.createBodyLayer(NONE)`。
fn wolf() -> Def {
    mesh(64, 32, |r| {
        let real = cubes().tex_offs(0, 0).add_box(-2.0, -3.0, -2.0, 6.0, 6.0, 4.0).tex_offs(16, 14).add_box(-2.0, -5.0, 0.0, 2.0, 2.0, 1.0);
        let real = real.tex_offs(16, 14).add_box(2.0, -5.0, 0.0, 2.0, 2.0, 1.0).tex_offs(0, 10).add_box(-0.5, -0.001, -5.0, 3.0, 3.0, 4.0);
        r.add_or_replace_child("head", cubes(), at(-1.0, 13.5, -7.0)).add_or_replace_child("real_head", real, PartPose::ZERO);
        r.add_or_replace_child("body", cubes().tex_offs(18, 14).add_box(-3.0, -2.0, -3.0, 6.0, 9.0, 6.0), flat(0.0, 14.0, 2.0));
        r.add_or_replace_child("upper_body", cubes().tex_offs(21, 0).add_box(-3.0, -3.0, -3.0, 8.0, 6.0, 7.0), flat(-1.0, 14.0, -3.0));
        let left = cubes().tex_offs(0, 18).add_box(0.0, 0.0, -1.0, 2.0, 8.0, 2.0);
        let right = cubes().mirror().tex_offs(0, 18).add_box(0.0, 0.0, -1.0, 2.0, 8.0, 2.0);
        r.add_or_replace_child("right_hind_leg", right.clone(), at(-2.5, 16.0, 7.0));
        r.add_or_replace_child("left_hind_leg", left.clone(), at(0.5, 16.0, 7.0));
        r.add_or_replace_child("right_front_leg", right, at(-2.5, 16.0, -4.0));
        r.add_or_replace_child("left_front_leg", left, at(0.5, 16.0, -4.0));
        let tail = r.add_or_replace_child("tail", cubes(), PartPose::offset_and_rotation(-1.0, 12.0, 8.0, PI / 5.0, 0.0, 0.0));
        tail.add_or_replace_child("real_tail", cubes().tex_offs(9, 18).add_box(0.0, 0.0, -1.0, 2.0, 8.0, 2.0), PartPose::ZERO);
    })
}

/// `BabyWolfModel.createBodyLayer`。
fn wolf_baby() -> Def {
    mesh(32, 32, |r| {
        let head = cubes().tex_offs(0, 12).add_box_grown(-2.99, -3.25, -3.0, 6.0, 5.0, 5.0, 0.025).tex_offs(17, 12).add_box(-1.5, -0.24, -5.0, 3.0, 2.0, 2.0);
        let head = r.add_or_replace_child("head", head, at(0.0, 18.25, -4.0));
        head.add_or_replace_child("right_ear", cubes().tex_offs(0, 5).add_box(-1.0, -1.0, -0.5, 2.0, 2.0, 1.0), at(-2.0, -4.25, -0.5));
        head.add_or_replace_child("left_ear", cubes().tex_offs(20, 5).add_box(-1.0, -1.0, -0.5, 2.0, 2.0, 1.0), at(2.0, -4.25, -0.5));
        r.add_or_replace_child("body", cubes().tex_offs(0, 0).add_box(-3.0, -2.0, -4.0, 6.0, 4.0, 8.0), at(0.0, 19.0, 0.0));
        let leg = |u, v| cubes().tex_offs(u, v).add_box(-1.0, 0.0, -1.0, 2.0, 3.0, 2.0);
        r.add_or_replace_child("right_hind_leg", leg(0, 22), at(-1.5, 21.0, 3.0));
        r.add_or_replace_child("left_hind_leg", leg(8, 22), at(1.5, 21.0, 3.0));
        r.add_or_replace_child("right_front_leg", leg(0, 0), at(-1.5, 21.0, -3.0));
        r.add_or_replace_child("left_front_leg", leg(20, 0), at(1.5, 21.0, -3.0));
        let tail = r.add_or_replace_child("tail", cubes(), PartPose::offset_and_rotation(0.0, 19.0, 3.0, -0.5236, 0.0, 0.0));
        tail.add_or_replace_child("tail_r1", cubes().tex_offs(22, 16).add_box(-1.0, -5.7, -1.0, 2.0, 6.0, 2.0), PartPose::offset_and_rotation(0.0, -0.6, 0.2, -3.1, 0.0, 0.0));
    })
}

/// `AdultFoxModel.createBodyLayer`。
fn fox() -> Def {
    mesh(48, 32, |r| {
        let head = r.add_or_replace_child("head", cubes().tex_offs(1, 5).add_box(-3.0, -2.0, -5.0, 8.0, 6.0, 6.0), at(-1.0, 16.5, -3.0));
        head.add_or_replace_child("right_ear", cubes().tex_offs(8, 1).add_box(-3.0, -4.0, -4.0, 2.0, 2.0, 1.0), PartPose::ZERO);
        head.add_or_replace_child("left_ear", cubes().tex_offs(15, 1).add_box(3.0, -4.0, -4.0, 2.0, 2.0, 1.0), PartPose::ZERO);
        head.add_or_replace_child("nose", cubes().tex_offs(6, 18).add_box(-1.0, 2.01, -8.0, 4.0, 2.0, 3.0), PartPose::ZERO);
        let body = r.add_or_replace_child("body", cubes().tex_offs(24, 15).add_box(-3.0, 3.999, -3.5, 6.0, 11.0, 6.0), flat(0.0, 16.0, -6.0));
        body.add_or_replace_child("tail", cubes().tex_offs(30, 0).add_box(2.0, 0.0, -1.0, 4.0, 9.0, 5.0), PartPose::offset_and_rotation(-4.0, 15.0, -1.0, -0.05235988, 0.0, 0.0));
        let leg = |u| cubes().tex_offs(u, 24).add_box_grown(2.0, 0.5, -1.0, 2.0, 6.0, 2.0, 0.001);
        r.add_or_replace_child("right_hind_leg", leg(13), at(-5.0, 17.5, 7.0));
        r.add_or_replace_child("left_hind_leg", leg(4), at(-1.0, 17.5, 7.0));
        r.add_or_replace_child("right_front_leg", leg(13), at(-5.0, 17.5, 0.0));
        r.add_or_replace_child("left_front_leg", leg(4), at(-1.0, 17.5, 0.0));
    })
}

/// `BabyFoxModel.createBodyLayer`。
fn fox_baby() -> Def {
    mesh(32, 32, |r| {
        let head = cubes().tex_offs(0, 0).add_box(-3.0, -2.125, -5.125, 6.0, 5.0, 5.0).tex_offs(18, 20).add_box(-1.0, 0.875, -7.125, 2.0, 2.0, 2.0);
        let head = head.tex_offs(22, 8).add_box(-3.0, -4.125, -4.125, 2.0, 2.0, 1.0).tex_offs(22, 11).add_box(1.0, -4.125, -4.125, 2.0, 2.0, 1.0);
        r.add_or_replace_child("head", head, at(0.0, 18.125, 0.125));
        let leg = |v| cubes().tex_offs(22, v).add_box(-1.0, 0.0, -1.0, 2.0, 2.0, 2.0);
        r.add_or_replace_child("right_hind_leg", leg(4), at(-1.5, 22.0, 4.0));
        r.add_or_replace_child("left_hind_leg", leg(0), at(1.5, 22.0, 4.0));
        r.add_or_replace_child("right_front_leg", leg(4), at(-1.5, 22.0, 0.0));
        r.add_or_replace_child("left_front_leg", leg(0), at(1.5, 22.0, 0.0));
        let body = r.add_or_replace_child("body", cubes().tex_offs(0, 10).add_box(-2.5, -2.0, -3.0, 5.0, 4.0, 6.0), at(0.0, 20.0, 2.0));
        body.add_or_replace_child("tail", cubes().tex_offs(0, 20).add_box(-1.5, -1.48, -1.0, 3.0, 3.0, 6.0), at(0.0, -0.5, 3.0));
    })
}

/// `AdultFelineModel.createBodyMesh(g)`。
fn feline(g: f32) -> Def {
    mesh(64, 32, |r| {
        let head = cubes().add_box_grown(-2.5, -2.0, -3.0, 5.0, 4.0, 5.0, g).tex_offs(0, 24).add_box_grown(-1.5, -0.001, -4.0, 3.0, 2.0, 2.0, g);
        let head = head.tex_offs(0, 10).add_box_grown(-2.0, -3.0, 0.0, 1.0, 1.0, 2.0, g).tex_offs(6, 10).add_box_grown(1.0, -3.0, 0.0, 1.0, 1.0, 2.0, g);
        r.add_or_replace_child("head", head, at(0.0, 15.0, -9.0));
        r.add_or_replace_child("body", cubes().tex_offs(20, 0).add_box_grown(-2.0, 3.0, -8.0, 4.0, 16.0, 6.0, g), flat(0.0, 12.0, -10.0));
        r.add_or_replace_child("tail1", cubes().tex_offs(0, 15).add_box_grown(-0.5, 0.0, 0.0, 1.0, 8.0, 1.0, g), PartPose::offset_and_rotation(0.0, 15.0, 8.0, 0.9, 0.0, 0.0));
        r.add_or_replace_child("tail2", cubes().tex_offs(4, 15).add_box_grown(-0.5, 0.0, 0.0, 1.0, 8.0, 1.0, -0.02), at(0.0, 20.0, 14.0));
        let hind = cubes().tex_offs(8, 13).add_box_grown(-1.0, 0.0, 1.0, 2.0, 6.0, 2.0, g);
        r.add_or_replace_child("left_hind_leg", hind.clone(), at(1.1, 18.0, 5.0));
        r.add_or_replace_child("right_hind_leg", hind, at(-1.1, 18.0, 5.0));
        let front = cubes().tex_offs(40, 0).add_box_grown(-1.0, 0.0, 0.0, 2.0, 10.0, 2.0, g);
        r.add_or_replace_child("left_front_leg", front.clone(), at(1.2, 14.1, -5.0));
        r.add_or_replace_child("right_front_leg", front, at(-1.2, 14.1, -5.0));
    })
}

/// `BabyFelineModel.createBabyLayer`。
fn feline_baby() -> Def {
    mesh(32, 32, |r| {
        let head = cubes().tex_offs(0, 0).add_box(-2.5, -3.0, -2.875, 5.0, 4.0, 4.0).tex_offs(18, 0).add_box(-2.0, -4.0, -0.875, 1.0, 1.0, 2.0);
        let head = head.tex_offs(24, 0).add_box(1.0, -4.0, -0.875, 1.0, 1.0, 2.0).tex_offs(18, 3).add_box(-1.5, -1.0, -3.875, 3.0, 2.0, 1.0);
        r.add_or_replace_child("head", head, at(0.0, 20.0, -3.125));
        let leg = |u, v| cubes().tex_offs(u, v).add_box(-0.5, 0.0, -1.0, 1.0, 2.0, 2.0);
        r.add_or_replace_child("left_front_leg", leg(18, 18), at(1.0, 22.0, -1.5));
        r.add_or_replace_child("right_front_leg", leg(12, 18), at(-1.0, 22.0, -1.5));
        r.add_or_replace_child("left_hind_leg", leg(18, 22), at(1.0, 22.0, 2.5));
        r.add_or_replace_child("body", cubes().tex_offs(0, 8).add_box(-2.0, -1.5, -3.5, 4.0, 3.0, 7.0), at(0.0, 20.5, 0.5));
        r.add_or_replace_child("right_hind_leg", leg(12, 22), at(-1.0, 22.0, 2.5));
        r.add_or_replace_child("tail1", cubes().tex_offs(0, 18).add_box(-0.5, -0.107, 0.0849, 1.0, 1.0, 5.0), PartPose::offset_and_rotation(0.0, 19.107, 3.9151, -0.567232, 0.0, 0.0));
        r.add_or_replace_child("tail2", cubes(), PartPose::ZERO);
    })
}

// ---------------- 渲染状态 ----------------

/// 各 `XxxRenderState` 自己加的字段。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimalState {
    pub is_angry: bool,
    pub is_sitting: bool,
    pub is_sleeping: bool,
    pub is_crouching: bool,
    pub is_sprinting: bool,
    pub is_sheared: bool,
    /// `FoxRenderState.crouchAmount`（像素）。
    pub crouch_amount: f32,
    /// `FelineRenderState.lieDownAmount`、`lieDownAmountTail`。
    pub lie_down_amount: f32,
    /// `WolfRenderState.tailAngle`。
    pub tail_angle: f32,
    /// `SheepRenderState.headEatPositionScale`、`headEatAngleScale`。
    pub head_eat_position: f32,
    pub head_eat_angle: f32,
    /// `ChickenRenderState.flap`、`flapSpeed`。
    pub flap: f32,
    pub flap_speed: f32,
    pub variant: u8,
    /// 羊毛的颜色；驯服了的是项圈的颜色。
    pub color: u8,
    pub is_tame: bool,
}

fn own(s: &State) -> AnimalState {
    s.data.get::<AnimalState>().copied().unwrap_or_default()
}

/// 各渲染器的 `extractRenderState`。
fn extract(m: &Mob, x_rot: f32, pt: f32) -> AnimalState {
    let mix = |a: f32, b: f32| a + (b - a) * pt;
    let (tame, angry) = (m.has(flag::TAME), m.target != 0 && !m.has(flag::TAME));
    // 喂的草料和地上的草共用一套低头动作
    let eat = m.eat.max(m.care.anim) as f32;
    let head_eat_position = if eat <= 0.0 {
        0.0
    } else if (4.0..=36.0).contains(&eat) {
        1.0
    } else if eat < 4.0 {
        (eat - pt) / 4.0
    } else {
        -(eat - 40.0 - pt) / 4.0
    };
    let head_eat_angle = if eat > 4.0 && eat <= 36.0 {
        PI / 5.0 + 0.21991149 * mth_sin((eat - 4.0 - pt) / 32.0 * 28.7)
    } else if eat > 0.0 {
        PI / 5.0
    } else {
        x_rot * RAD
    };
    // Wolf.getTailAngle
    let tail_angle = if angry {
        1.5393804
    } else if tame {
        (0.55 - (m.max_hp() - m.health) / m.max_hp() * 0.4) * PI
    } else {
        PI / 5.0
    };
    AnimalState {
        is_angry: angry,
        is_sitting: m.has(flag::SIT),
        is_sleeping: m.has(flag::SLEEP),
        is_crouching: m.has(flag::CROUCH),
        is_sprinting: m.has(flag::RUN),
        is_sheared: m.has(flag::SHEARED),
        crouch_amount: if m.has(flag::CROUCH) { 5.0 } else { 0.0 },
        lie_down_amount: if m.has(flag::LIE) { 1.0 } else { 0.0 },
        tail_angle,
        head_eat_position,
        head_eat_angle,
        flap: mix(m.flap_o, m.flap),
        flap_speed: mix(m.spread_o, m.spread),
        variant: m.variant,
        color: m.color,
        is_tame: tame,
    }
}

// ---------------- 摆姿势 ----------------

/// 一棵零件树和它的 `setupAnim`。
struct Model {
    root: ModelPart,
    pose: fn(&mut ModelPart, &State, &AnimalState),
}

impl EntityModel for Model {
    fn root(&self) -> &ModelPart {
        &self.root
    }
    fn root_mut(&mut self) -> &mut ModelPart {
        &mut self.root
    }
    fn setup_anim(&mut self, state: &State) {
        (self.pose)(&mut self.root, state, &own(state));
    }
}

fn part<'a>(r: &'a mut ModelPart, name: &str) -> &'a mut ModelPart {
    r.get_child_mut(name).unwrap_or_else(|e| panic!("{e}"))
}

fn look(r: &mut ModelPart, s: &State) {
    let head = part(r, "head");
    (head.x_rot, head.y_rot) = (s.x_rot * RAD, s.y_rot * RAD);
}

/// 四条腿交替：右后和左前一起，幅度 `k`。
fn walk(r: &mut ModelPart, s: &State, k: f32) {
    let (p, a) = (s.walk_animation_pos * 0.6662, s.walk_animation_speed);
    let (one, two) = (mth_cos(p) * k * a, mth_cos(p + PI) * k * a);
    part(r, "right_hind_leg").x_rot = one;
    part(r, "left_hind_leg").x_rot = two;
    part(r, "right_front_leg").x_rot = two;
    part(r, "left_front_leg").x_rot = one;
}

/// `QuadrupedModel.setupAnim`。
fn quadruped(r: &mut ModelPart, s: &State, _: &AnimalState) {
    look(r, s);
    walk(r, s, 1.4);
}

/// `SheepModel.setupAnim`、`SheepFurModel.setupAnim`。
fn sheep_pose(r: &mut ModelPart, s: &State, a: &AnimalState) {
    quadruped(r, s, a);
    let head = part(r, "head");
    head.y += a.head_eat_position * 9.0 * s.age_scale;
    head.x_rot = a.head_eat_angle;
}

/// `ChickenModel.setupAnim`。
fn chicken_baby_pose(r: &mut ModelPart, s: &State, a: &AnimalState) {
    let flap = (mth_sin(a.flap) + 1.0) * a.flap_speed;
    let (p, k) = (s.walk_animation_pos * 0.6662, s.walk_animation_speed);
    part(r, "right_leg").x_rot = mth_cos(p) * 1.4 * k;
    part(r, "left_leg").x_rot = mth_cos(p + PI) * 1.4 * k;
    part(r, "right_wing").z_rot = flap;
    part(r, "left_wing").z_rot = -flap;
}

/// `AdultChickenModel.setupAnim`：小鸡没有单独的头。
fn chicken_pose(r: &mut ModelPart, s: &State, a: &AnimalState) {
    chicken_baby_pose(r, s, a);
    look(r, s);
}

/// `WolfModel.setupAnim`。甩水的动作引擎没有。
fn wolf_any(r: &mut ModelPart, s: &State, a: &AnimalState) {
    part(r, "tail").y_rot = if a.is_angry { 0.0 } else { mth_cos(s.walk_animation_pos * 0.6662) * 1.4 * s.walk_animation_speed };
    if a.is_sitting {
        let k = s.age_scale;
        let body = part(r, "body");
        body.y += 4.0 * k;
        body.z -= 2.0 * k;
        body.x_rot = FRAC_PI_4;
        let tail = part(r, "tail");
        tail.y += 9.0 * k;
        tail.z -= 2.0 * k;
        for n in ["right_hind_leg", "left_hind_leg"] {
            let l = part(r, n);
            l.y += 6.7 * k;
            l.z -= 5.0 * k;
            l.x_rot = PI * 3.0 / 2.0;
        }
        for (n, x) in [("right_front_leg", 0.01), ("left_front_leg", -0.01)] {
            let l = part(r, n);
            l.x_rot = 5.811947;
            l.x += x * k;
            l.y += k;
        }
    } else {
        walk(r, s, 1.4);
    }
    look(r, s);
    part(r, "tail").x_rot = a.tail_angle;
}

/// `AdultWolfModel`。
fn wolf_pose(r: &mut ModelPart, s: &State, a: &AnimalState) {
    wolf_any(r, s, a);
    if a.is_sitting {
        let u = part(r, "upper_body");
        u.y += 2.0;
        (u.x_rot, u.y_rot) = (PI * 2.0 / 5.0, 0.0);
    }
}

/// `BabyWolfModel`。
fn wolf_baby_pose(r: &mut ModelPart, s: &State, a: &AnimalState) {
    wolf_any(r, s, a);
    if a.is_sitting {
        part(r, "body").x_rot -= 1.0;
    }
}

const LEGS: [&str; 4] = ["right_hind_leg", "left_hind_leg", "right_front_leg", "left_front_leg"];

/// `FoxModel.setupAnim`；`stance` 是成体、幼体各自的走、蹲、睡、坐。歪头、扑、脸栽进雪里引擎没有。
fn fox_any(r: &mut ModelPart, s: &State, a: &AnimalState, stance: impl Fn(&mut ModelPart, Stance)) {
    stance(r, Stance::Walk);
    if a.is_crouching {
        part(r, "body").x_rot += 0.10471976;
        part(r, "head").y += a.crouch_amount * s.age_scale;
        let wiggle = mth_cos(s.age_in_ticks) * 0.05;
        part(r, "body").y_rot = wiggle;
        for (i, n) in LEGS.into_iter().enumerate() {
            part(r, n).z_rot = if i < 2 { wiggle } else { wiggle / 2.0 };
        }
        stance(r, Stance::Crouch);
    } else if a.is_sleeping {
        for n in LEGS {
            part(r, n).visible = false;
        }
        stance(r, Stance::Sleep);
    } else if a.is_sitting {
        stance(r, Stance::Sit);
    }
    if a.is_sleeping {
        let head = part(r, "head");
        (head.x_rot, head.y_rot, head.z_rot) = (0.0, -PI * 2.0 / 3.0, mth_cos(s.age_in_ticks * 0.027) / 22.0);
    } else if !a.is_crouching {
        look(r, s);
    }
}

#[derive(Clone, Copy)]
enum Stance {
    Walk,
    Crouch,
    Sleep,
    Sit,
}

/// 挪一下零件（像素）。
fn nudge(p: &mut ModelPart, x: f32, y: f32, z: f32) {
    p.x += x;
    p.y += y;
    p.z += z;
}

/// `AdultFoxModel`。
fn fox_pose(r: &mut ModelPart, s: &State, a: &AnimalState) {
    fox_any(r, s, a, |r, stance| match stance {
        Stance::Walk => walk(r, s, 1.4),
        Stance::Crouch => part(r, "body").y += a.crouch_amount,
        Stance::Sleep => {
            let body = part(r, "body");
            body.z_rot = -FRAC_PI_2;
            body.y += 5.0;
            part(body, "tail").x_rot = -PI * 5.0 / 6.0;
            nudge(part(r, "head"), 2.0, 2.99, 0.0);
        }
        Stance::Sit => {
            let body = part(r, "body");
            body.x_rot = PI / 6.0;
            nudge(body, 0.0, -7.0, 3.0);
            let tail = part(body, "tail");
            tail.x_rot = FRAC_PI_4;
            tail.z -= 1.0;
            nudge(part(r, "head"), 0.0, -6.5, 2.75);
            for n in &LEGS[2..] {
                part(r, n).x_rot = -PI / 12.0;
            }
            for n in &LEGS[..2] {
                let l = part(r, n);
                l.x_rot = -PI * 5.0 / 12.0;
                nudge(l, 0.0, 4.0, -0.25);
            }
        }
    });
}

/// `BabyFoxModel`。
fn fox_baby_pose(r: &mut ModelPart, s: &State, a: &AnimalState) {
    fox_any(r, s, a, |r, stance| match stance {
        Stance::Walk => fox_baby_walk(r, s.walk_animation_pos, s.walk_animation_speed),
        Stance::Crouch => part(r, "body").y += a.crouch_amount / 6.0,
        Stance::Sleep => {
            let body = part(r, "body");
            (body.z_rot, body.x_rot) = (-FRAC_PI_2, -PI / 18.0);
            nudge(body, -1.0, 1.0, -1.0);
            let tail = part(body, "tail");
            tail.x_rot = -2.1816616;
            nudge(tail, -0.7, 0.9, 0.6);
            nudge(part(r, "head"), -2.0, 2.8, -4.0);
        }
        Stance::Sit => {
            let k = s.age_scale;
            let body = part(r, "body");
            body.x_rot = -0.959931;
            nudge(body, 0.0, 3.0 * k, -4.5 * k);
            let tail = part(body, "tail");
            nudge(tail, 0.0, -0.6, -2.0 * k);
            tail.x_rot = 0.95993114;
            part(r, "head").y -= 0.75;
            for (n, x) in [("right_front_leg", 0.01), ("left_front_leg", -0.01)] {
                let l = part(r, n);
                l.x_rot = -PI / 12.0;
                nudge(l, x, 0.0, -1.0);
            }
            nudge(part(r, "right_hind_leg"), 0.01, 0.0, -3.75);
            nudge(part(r, "left_hind_leg"), -0.01, 0.0, -3.75);
        }
    });
}

/// `FoxBabyAnimation.FOX_BABY_WALK`（0.5 秒循环）按 `KeyframeAnimation.applyWalk(pos, speed, 1, 2.5)` 放。
fn fox_baby_walk(r: &mut ModelPart, pos: f32, speed: f32) {
    // 毫秒取整，再折进一圈
    let t = ((pos * 50.0) as i64 as f32 / 1000.0).rem_euclid(0.5);
    let k = (speed * 2.5).min(1.0);
    // 腿的转角：(0, a)、(0.25, -a)、(0.5, a)，前半段直线，后半段 CATMULLROM
    let swing = |a: f32| {
        if t <= 0.25 {
            a - 2.0 * a * (t / 0.25)
        } else {
            catmullrom((t - 0.25) / 0.25, a, -a, a, a)
        }
    };
    for (n, a, x, z) in [("right_hind_leg", -35.0, 0.05, -0.02), ("left_hind_leg", 35.0, -0.05, -0.02), ("right_front_leg", 35.0, 0.05, -0.4), ("left_front_leg", -35.0, -0.05, -0.4)] {
        let l = part(r, n);
        l.x_rot += swing(a) * RAD * k;
        nudge(l, x * k, -0.6 * k, z * k);
        l.y_scale += 0.15 * k;
    }
    // `posVec` 的 y 是反的
    part(r, "head").y += 1.025 * k;
    let tail = part(part(r, "body"), "tail");
    tail.x_rot += -2.5 * RAD * k;
    tail.y += 0.05 * k;
}

/// `Mth.catmullrom`。
fn catmullrom(a: f32, p0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    0.5 * (2.0 * p1 + (p2 - p0) * a + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * a * a + (3.0 * p1 - p0 - 3.0 * p2 + p3) * a * a * a)
}

/// `Mth.rotLerp`。
fn rot_lerp(a: f32, from: f32, to: f32) -> f32 {
    from + a * ((to - from + 180.0).rem_euclid(360.0) - 180.0)
}

/// 猫的成体、幼体走路一样的部分：尾巴、头、四条腿。引擎的猫不蹲。
fn feline_walk(r: &mut ModelPart, s: &State, a: &AnimalState) {
    if a.is_sprinting {
        let y = part(r, "tail1").y;
        part(r, "tail1").x_rot = FRAC_PI_2;
        let t = part(r, "tail2");
        (t.y, t.x_rot) = (y, FRAC_PI_2);
        t.z += 2.0 * s.age_scale;
    }
    look(r, s);
    if a.is_sitting {
        return;
    }
    let (p, k) = (s.walk_animation_pos * 0.6662, s.walk_animation_speed);
    if a.is_sprinting {
        part(r, "left_hind_leg").x_rot = mth_cos(p) * k;
        part(r, "right_hind_leg").x_rot = mth_cos(p + 0.3) * k;
        part(r, "left_front_leg").x_rot = mth_cos(p + PI + 0.3) * k;
        part(r, "right_front_leg").x_rot = mth_cos(p + PI) * k;
    } else {
        part(r, "left_hind_leg").x_rot = mth_cos(p) * k;
        part(r, "right_hind_leg").x_rot = mth_cos(p + PI) * k;
        part(r, "left_front_leg").x_rot = mth_cos(p + PI) * k;
        part(r, "right_front_leg").x_rot = mth_cos(p) * k;
    }
    let wag = if a.is_sprinting { PI / 10.0 } else { FRAC_PI_4 };
    part(r, "tail2").x_rot = 1.7278761 + wag * mth_cos(s.walk_animation_pos) * k;
}

/// `AdultFelineModel.setupAnim`。
fn cat_pose(r: &mut ModelPart, s: &State, a: &AnimalState) {
    feline_walk(r, s, a);
    let k = s.age_scale;
    if a.is_sitting {
        let body = part(r, "body");
        body.x_rot = FRAC_PI_4;
        nudge(body, 0.0, -4.0 * k, 5.0 * k);
        nudge(part(r, "head"), 0.0, -3.3 * k, k);
        let t = part(r, "tail1");
        nudge(t, 0.0, 8.0 * k, -2.0 * k);
        t.x_rot = 1.7278761;
        let t = part(r, "tail2");
        nudge(t, 0.0, 2.0 * k, -0.8 * k);
        t.x_rot = 2.670354;
        for n in ["left_front_leg", "right_front_leg"] {
            let l = part(r, n);
            l.x_rot = -PI / 20.0;
            nudge(l, 0.0, 2.0 * k, -2.0 * k);
        }
        for n in ["left_hind_leg", "right_hind_leg"] {
            let l = part(r, n);
            l.x_rot = -FRAC_PI_2;
            nudge(l, 0.0, 3.0 * k, -4.0 * k);
        }
    }
    let lie = a.lie_down_amount;
    if lie > 0.0 {
        let head = part(r, "head");
        head.z_rot = rot_lerp(lie, head.z_rot, -1.2707963);
        head.y_rot = rot_lerp(lie, head.y_rot, 1.2707963);
        part(r, "left_front_leg").x_rot = -1.2707963;
        let l = part(r, "right_front_leg");
        (l.x_rot, l.z_rot) = (-0.47079635, -0.2);
        l.x += k;
        part(r, "left_hind_leg").x_rot = -0.4;
        let l = part(r, "right_hind_leg");
        (l.x_rot, l.z_rot) = (0.5, -0.5);
        nudge(l, 0.8 * k, 2.0 * k, 0.0);
        let t = part(r, "tail1");
        t.x_rot = rot_lerp(lie, t.x_rot, 0.8);
        let t = part(r, "tail2");
        t.x_rot = rot_lerp(lie, t.x_rot, -0.4);
    }
}

/// `BabyFelineModel.setupAnim`。
fn cat_baby_pose(r: &mut ModelPart, s: &State, a: &AnimalState) {
    feline_walk(r, s, a);
    if a.is_sitting {
        let body = part(r, "body");
        body.x_rot += -0.43633232;
        body.y += 1.0;
        part(r, "head").z += 0.75;
        let t = part(r, "tail1");
        t.x_rot += 0.5454154;
        nudge(t, 0.0, 4.0, -0.9);
        part(r, "left_hind_leg").z -= 0.9;
        part(r, "right_hind_leg").z -= 0.9;
    }
    let lie = a.lie_down_amount;
    if lie > 0.0 {
        part(r, "body").x += 1.0;
        let head = part(r, "head");
        head.x_rot = rot_lerp(lie, head.x_rot, PI / 18.0);
        head.z_rot = rot_lerp(lie, head.z_rot, -PI * 5.0 / 12.0);
        nudge(head, 1.0, 0.75, -0.5);
        let l = part(r, "right_front_leg");
        l.x_rot = -FRAC_PI_4;
        nudge(l, 3.5, -0.5, 0.0);
        let l = part(r, "left_front_leg");
        l.x_rot = -FRAC_PI_2;
        nudge(l, 1.0, -1.0, -2.0);
        let l = part(r, "right_hind_leg");
        (l.x_rot, l.y_rot, l.z_rot) = (PI * 2.0 / 9.0, PI / 9.0, -PI / 9.0);
        nudge(l, 2.5, -0.25, 0.5);
        nudge(part(r, "left_hind_leg"), 1.0, 0.0, -1.0);
        let t = part(r, "tail1");
        t.x_rot += rot_lerp(lie, t.x_rot, -PI / 6.0);
        t.y_rot += rot_lerp(lie, t.y_rot, 0.0);
        t.z_rot += rot_lerp(lie, t.z_rot, -PI / 18.0);
        nudge(t, 1.0, 0.5, -0.25);
    }
}

// ---------------- 渲染器 ----------------

/// 染料的 `textureDiffuseColor`。
pub use modapi::client::entity::dye_color as dye;

/// `ColorLerper.Type.SHEEP.getColor`：白的是 E6E6E6，别的是染料的四分之三（取整）。
fn wool(c: u8) -> [f32; 3] {
    if c == 0 { modapi::client::entity::rgb(0xE6E6E6) } else { dye(c).map(|x| (x * 255.0 * 0.75).floor() / 255.0) }
}

const CATS: [&str; 11] = ["tabby", "black", "red", "siamese", "british_shorthair", "calico", "persian", "ragdoll", "white", "jellie", "all_black"];

struct Animal {
    kind: Kind,
    adult: Model,
    baby: Model,
    /// 羊毛（成体、幼体）、染过色的羊的底毛；猫的项圈（成体、幼体）。
    over: Vec<Model>,
}

impl Animal {
    fn new(kind: Kind, ctx: &mut EntityRendererContext) -> Result<Self, String> {
        type PoseFn = fn(&mut ModelPart, &State, &AnimalState);
        let n = name_of(kind);
        let (adult, baby): (PoseFn, PoseFn) = match kind {
            Kind::Cow | Kind::Pig => (quadruped, quadruped),
            Kind::Sheep => (sheep_pose, sheep_pose),
            Kind::Chicken => (chicken_pose, chicken_baby_pose),
            Kind::Wolf => (wolf_pose, wolf_baby_pose),
            Kind::Fox => (fox_pose, fox_baby_pose),
            _ => (cat_pose, cat_baby_pose),
        };
        let mut bake = |name: &str, part: &'static str, pose: PoseFn| Ok::<_, String>(Model { root: ctx.bake_layer(&layer(name, part))?, pose });
        let small = format!("{n}_baby");
        let over = match kind {
            Kind::Sheep => vec![bake(n, "wool", sheep_pose)?, bake(&small, "wool", sheep_pose)?, bake(n, "wool_undercoat", sheep_pose)?],
            Kind::Cat => vec![bake(n, "collar", adult)?, bake(&small, "collar", baby)?],
            _ => Vec::new(),
        };
        Ok(Self { kind, adult: bake(n, "main", adult)?, baby: bake(&small, "main", baby)?, over })
    }

    fn texture(&self, a: &AnimalState, baby: bool) -> String {
        let name = match self.kind {
            Kind::Cow | Kind::Pig | Kind::Chicken => format!("{}_temperate", name_of(self.kind)),
            Kind::Sheep => "sheep".into(),
            // Wolf.getTexture：驯服的、发怒的、野的
            Kind::Wolf => if a.is_tame { "wolf_tame" } else if a.is_angry { "wolf_angry" } else { "wolf" }.into(),
            Kind::Fox => format!("fox{}{}", if a.variant == 1 { "_snow" } else { "" }, if a.is_sleeping { "_sleep" } else { "" }),
            _ => format!("cat_{}", CATS[a.variant as usize % CATS.len()]),
        };
        format!("textures/entity/{}/{name}{}.png", name_of(self.kind), if baby { "_baby" } else { "" })
    }
}

impl EntityRenderer for Animal {
    fn textures(&self) -> Vec<Identifier> {
        let mut out: Vec<String> = Vec::new();
        for baby in [false, true] {
            for variant in 0..self.kind.spec().variants.max(1) {
                for (is_tame, is_angry, is_sleeping) in [(false, false, false), (true, false, false), (false, true, false), (false, false, true)] {
                    out.push(self.texture(&AnimalState { is_tame, is_angry, is_sleeping, variant, ..Default::default() }, baby));
                }
            }
        }
        let more: &[&str] = match self.kind {
            Kind::Sheep => &["sheep/sheep_wool", "sheep/sheep_wool_baby", "sheep/sheep_wool_undercoat"],
            Kind::Wolf => &["wolf/wolf_collar", "wolf/wolf_collar_baby"],
            Kind::Cat => &["cat/cat_collar", "cat/cat_collar_baby"],
            _ => &[],
        };
        out.extend(more.iter().map(|m| format!("textures/entity/{m}.png")));
        out.sort();
        out.dedup();
        out.iter().map(|p| mc(p)).collect()
    }

    fn extract_render_state(&mut self, mob: &Mob, state: &mut State, pt: f32) {
        state.data.set(extract(mob, state.x_rot, pt));
    }

    fn get_texture_location(&self, state: &State) -> Identifier {
        mc(&self.texture(&own(state), state.is_baby))
    }

    fn model(&mut self, state: &State) -> &mut dyn EntityModel {
        if state.is_baby { &mut self.baby } else { &mut self.adult }
    }

    fn shadow_radius(&self) -> f32 {
        match self.kind {
            Kind::Cow | Kind::Pig | Kind::Sheep => 0.7,
            Kind::Chicken => 0.3,
            Kind::Wolf => 0.5,
            _ => 0.4,
        }
    }

    fn submit_layers(&mut self, state: &State, submit: &mut LayerSubmit) {
        let (a, baby) = (own(state), state.is_baby);
        let small = if baby { "_baby" } else { "" };
        match self.kind {
            Kind::Sheep => {
                // SheepWoolUndercoatLayer：剪了毛也在
                if a.color != 0 && !baby {
                    submit(&mut self.over[2], mc("textures/entity/sheep/sheep_wool_undercoat.png"), wool(a.color));
                }
                if !a.is_sheared {
                    submit(&mut self.over[baby as usize], mc(&format!("textures/entity/sheep/sheep_wool{small}.png")), wool(a.color));
                }
            }
            Kind::Wolf if a.is_tame => {
                let model = if baby { &mut self.baby } else { &mut self.adult };
                submit(model, mc(&format!("textures/entity/wolf/wolf_collar{small}.png")), dye(a.color));
            }
            Kind::Cat if a.is_tame => submit(&mut self.over[baby as usize], mc(&format!("textures/entity/cat/cat_collar{small}.png")), dye(a.color)),
            _ => {}
        }
    }

    /// `CatRenderer.setupRotations`：躺着的侧过来。
    fn setup_rotations(&self, state: &State) -> glam::Mat4 {
        let k = own(state).lie_down_amount;
        if self.kind != Kind::Cat || k <= 0.0 {
            return glam::Mat4::IDENTITY;
        }
        glam::Mat4::from_translation(glam::Vec3::new(0.4, 0.15, 0.1) * k) * glam::Mat4::from_rotation_z((k * 90.0).to_radians())
    }
}
