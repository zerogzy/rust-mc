//! waddles 的模型、动作、贴图场景（mod-entities 第 7 组，design.md D14：纯逻辑，不读 jar，不装模组）。
//!
//! 对应规格 `openspec/specs/waddles/spec.md`：
//! 「模型」前 2 个场景、「动作」4 个场景、「贴图」的"成体和幼体的贴图"。

use std::collections::BTreeSet;

use modapi::client::entity::{EntityModel, LivingEntityRenderState};
use modapi::client::model::{CubeDefinition, ModelPart};
use modapi::Identifier;
use waddles::client::{get_texture_location, PenguinModel};

/// 动作场景的误差（规格写"误差都不超过 0.001"）。
const EPS_ANIM: f32 = 0.001;
/// 层定义里的位置、旋转、缩放是直接写进去的常量，比较时只容浮点表示误差。
const EPS_LAYER: f32 = 1e-5;

/// 8 个零件的名字。
const PARTS: [&str; 8] = ["head", "beak", "body", "flipper_left", "flipper_right", "feet_left", "feet_right", "tail"];

/// 断言两个浮点数相差不超过 eps，失败时带上说明。
fn close(what: &str, got: f32, want: f32, eps: f32) {
    assert!((got - want).abs() <= eps, "{what}：实际 {got}，应为 {want}（误差上限 {eps}）");
}

/// 取根下的一个零件，取不到直接失败。
fn part<'a>(root: &'a ModelPart, name: &str) -> &'a ModelPart {
    root.get_child(name).unwrap_or_else(|e| panic!("根下取不到 {name}：{e}"))
}

/// 规格里成体一个零件的期望：方块（贴图偏移、起点、宽高深、镜像）、位置、旋转。
struct Want {
    name: &'static str,
    tex: [i32; 2],
    origin: [f32; 3],
    size: [f32; 3],
    mirror: bool,
    pos: [f32; 3],
    rot: [f32; 3],
}

/// 规格「成体的 8 个零件」里写的全部数值；没写的旋转是 0。
fn adult_wants() -> [Want; 8] {
    [
        Want { name: "head", tex: [0, 0], origin: [-2.0, -4.0, -2.0], size: [4.0, 4.0, 5.0], mirror: false, pos: [0.0, 12.0, 0.0], rot: [0.0, 0.0, 0.0] },
        Want { name: "beak", tex: [18, 0], origin: [-0.5, -3.0, -4.0], size: [1.0, 2.0, 3.0], mirror: false, pos: [0.0, 12.0, 0.0], rot: [0.0, 0.0, 0.0] },
        Want { name: "body", tex: [0, 9], origin: [-2.5, 0.0, -2.0], size: [5.0, 11.0, 5.0], mirror: false, pos: [0.0, 12.0, 1.0], rot: [0.0, 0.0, 0.0] },
        Want { name: "flipper_left", tex: [20, 10], origin: [0.0, 0.0, -1.0], size: [1.0, 7.0, 3.0], mirror: true, pos: [2.5, 12.0, 0.0], rot: [0.0, 0.0, -0.08726646] },
        Want { name: "flipper_right", tex: [20, 10], origin: [-1.0, 0.0, -1.0], size: [1.0, 7.0, 3.0], mirror: false, pos: [-2.5, 12.0, 0.0], rot: [0.0, 0.0, 0.08726646] },
        Want { name: "feet_left", tex: [0, 25], origin: [0.0, 0.0, -3.0], size: [2.0, 1.0, 3.0], mirror: true, pos: [1.0, 23.0, 0.0], rot: [0.0, -0.2617994, 0.0] },
        Want { name: "feet_right", tex: [0, 25], origin: [-2.0, 0.0, -3.0], size: [2.0, 1.0, 3.0], mirror: false, pos: [-1.0, 23.0, 0.0], rot: [0.0, 0.2617994, 0.0] },
        Want { name: "tail", tex: [20, 20], origin: [-1.5, -1.0, 0.0], size: [3.0, 3.0, 1.0], mirror: false, pos: [0.0, 23.0, 3.0], rot: [1.2566371, 0.0, 0.0] },
    ]
}

/// 断言根下正好是这 8 个零件，没有别的。
fn assert_eight_parts(root: &ModelPart) {
    let names: Vec<&str> = root.children().iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names.len(), 8, "根下应正好 8 个零件，实际是 {names:?}");
    let got: BTreeSet<&str> = names.iter().copied().collect();
    let want: BTreeSet<&str> = PARTS.iter().copied().collect();
    assert_eq!(got, want, "根下零件的名字不对");
}

/// 渲染状态：只按场景改走路、头的角度、幼体，其余字段固定（scale 1、age_scale 1、其余 0/false/None）。
fn state(walk_pos: f32, walk_speed: f32, head_yaw_deg: f32, pitch_deg: f32, is_baby: bool) -> LivingEntityRenderState {
    LivingEntityRenderState {
        entity_type: Identifier::parse("waddles:adelie_penguin").unwrap(),
        age_in_ticks: 0.0,
        body_rot: 0.0,
        y_rot: head_yaw_deg,
        x_rot: pitch_deg,
        walk_animation_pos: walk_pos,
        walk_animation_speed: walk_speed,
        is_baby,
        scale: 1.0,
        age_scale: 1.0,
        death_time: 0.0,
        has_red_overlay: false,
        is_in_water: false,
        custom_name: None,
        data: Default::default(),
    }
}

/// 成体模型（用成体的层烘焙）。
fn adult_model() -> PenguinModel {
    PenguinModel::new(PenguinModel::create_body_layer().bake_root()).expect("成体的层建得出 PenguinModel")
}

/// 幼体模型（用幼体的层烘焙）。
fn baby_model() -> PenguinModel {
    PenguinModel::new(PenguinModel::create_baby_layer().bake_root()).expect("幼体的层建得出 PenguinModel")
}

/// 照引擎的做法摆姿势：先把整棵零件树还原（规格 entity-rendering「每帧先还原」），再 setup_anim。
fn pose(model: &mut PenguinModel, s: &LivingEntityRenderState) {
    model.root_mut().reset_all();
    model.setup_anim(s);
}

// waddles / 模型 / 成体的 8 个零件
#[test]
fn adult_layer_has_eight_parts() {
    let root = PenguinModel::create_body_layer().bake_root();
    assert_eight_parts(&root);
    for w in adult_wants() {
        let p = part(&root, w.name);
        // 每个零件正好一个方块，逐项比贴图偏移、起点、宽高深、镜像
        assert_eq!(p.cubes.len(), 1, "{} 应正好 1 个方块，实际 {}", w.name, p.cubes.len());
        let c: &CubeDefinition = &p.cubes[0];
        assert_eq!(c.tex, w.tex, "{} 的贴图偏移", w.name);
        for i in 0..3 {
            close(&format!("{} 方块起点[{i}]", w.name), c.origin[i], w.origin[i], EPS_LAYER);
            close(&format!("{} 方块宽高深[{i}]", w.name), c.size[i], w.size[i], EPS_LAYER);
        }
        assert_eq!(c.mirror, w.mirror, "{} 的镜像", w.name);
        // 位置
        close(&format!("{}.x", w.name), p.x, w.pos[0], EPS_LAYER);
        close(&format!("{}.y", w.name), p.y, w.pos[1], EPS_LAYER);
        close(&format!("{}.z", w.name), p.z, w.pos[2], EPS_LAYER);
        // 旋转（规格没写的是 0）
        close(&format!("{}.x_rot", w.name), p.x_rot, w.rot[0], EPS_LAYER);
        close(&format!("{}.y_rot", w.name), p.y_rot, w.rot[1], EPS_LAYER);
        close(&format!("{}.z_rot", w.name), p.z_rot, w.rot[2], EPS_LAYER);
        // 缩放都是 1
        close(&format!("{}.x_scale", w.name), p.x_scale, 1.0, EPS_LAYER);
        close(&format!("{}.y_scale", w.name), p.y_scale, 1.0, EPS_LAYER);
        close(&format!("{}.z_scale", w.name), p.z_scale, 1.0, EPS_LAYER);
    }
}

// waddles / 模型 / 幼体的层
#[test]
fn baby_layer_moves_and_scales_parts() {
    let adult = PenguinModel::create_body_layer().bake_root();
    let baby = PenguinModel::create_baby_layer().bake_root();
    assert_eight_parts(&baby);

    // 规格写的位置和缩放：head、beak 缩放 1，其余 6 个三个缩放都是 0.5
    let wants: [(&str, [f32; 3], f32); 8] = [
        ("head", [0.0, 17.0, 2.0], 1.0),
        ("beak", [0.0, 17.0, 2.0], 1.0),
        ("body", [0.0, 18.0, 0.5], 0.5),
        ("flipper_left", [1.25, 18.0, 0.0], 0.5),
        ("flipper_right", [-1.25, 18.0, 0.0], 0.5),
        ("feet_left", [0.5, 23.5, 0.0], 0.5),
        ("feet_right", [-0.5, 23.5, 0.0], 0.5),
        ("tail", [0.0, 23.5, 1.5], 0.5),
    ];
    for (name, pos, scale) in wants {
        let b = part(&baby, name);
        close(&format!("幼体 {name}.x"), b.x, pos[0], EPS_LAYER);
        close(&format!("幼体 {name}.y"), b.y, pos[1], EPS_LAYER);
        close(&format!("幼体 {name}.z"), b.z, pos[2], EPS_LAYER);
        close(&format!("幼体 {name}.x_scale"), b.x_scale, scale, EPS_LAYER);
        close(&format!("幼体 {name}.y_scale"), b.y_scale, scale, EPS_LAYER);
        close(&format!("幼体 {name}.z_scale"), b.z_scale, scale, EPS_LAYER);

        // 旋转和方块同成体：直接和成体那份逐项比较
        let a = part(&adult, name);
        close(&format!("幼体 {name}.x_rot 同成体"), b.x_rot, a.x_rot, EPS_LAYER);
        close(&format!("幼体 {name}.y_rot 同成体"), b.y_rot, a.y_rot, EPS_LAYER);
        close(&format!("幼体 {name}.z_rot 同成体"), b.z_rot, a.z_rot, EPS_LAYER);
        assert_eq!(b.cubes, a.cubes, "幼体 {name} 的方块应和成体相同");
    }
    // 成体那份的旋转本身不是全 0（防止两边都是 0 时上面的比较形同虚设）
    close("成体 tail.x_rot", part(&adult, "tail").x_rot, 1.2566371, EPS_LAYER);
    close("成体 feet_left.y_rot", part(&adult, "feet_left").y_rot, -0.2617994, EPS_LAYER);
    close("成体 flipper_right.z_rot", part(&adult, "flipper_right").z_rot, 0.08726646, EPS_LAYER);
}

// waddles / 动作 / 站着不动
#[test]
fn standing_still() {
    let mut m = adult_model();
    pose(&mut m, &state(0.0, 0.0, 0.0, 0.0, false));
    let r = m.root();
    for name in ["head", "beak", "body"] {
        let p = part(r, name);
        close(&format!("{name}.x_rot"), p.x_rot, 0.0, EPS_ANIM);
        close(&format!("{name}.y_rot"), p.y_rot, 0.0, EPS_ANIM);
        close(&format!("{name}.z_rot"), p.z_rot, 0.0, EPS_ANIM);
    }
    close("feet_left.x_rot", part(r, "feet_left").x_rot, 0.0, EPS_ANIM);
    close("feet_right.x_rot", part(r, "feet_right").x_rot, 0.0, EPS_ANIM);
    close("feet_left.y_rot", part(r, "feet_left").y_rot, -0.2618, EPS_ANIM);
    close("feet_right.y_rot", part(r, "feet_right").y_rot, 0.2618, EPS_ANIM);
    close("flipper_right.z_rot", part(r, "flipper_right").z_rot, 0.0873, EPS_ANIM);
    close("flipper_left.z_rot", part(r, "flipper_left").z_rot, -0.0873, EPS_ANIM);
    close("tail.x_rot", part(r, "tail").x_rot, 1.2566, EPS_ANIM);
    close("tail.y_rot", part(r, "tail").y_rot, 0.0, EPS_ANIM);
}

// waddles / 动作 / 走路时
#[test]
fn walking() {
    let mut m = adult_model();
    pose(&mut m, &state(2.0, 0.5, 30.0, 10.0, false));
    let r = m.root();
    let head = part(r, "head");
    close("head.x_rot", head.x_rot, 0.1745, EPS_ANIM);
    close("head.y_rot", head.y_rot, 0.5236, EPS_ANIM);
    close("head.z_rot", head.z_rot, -0.1037, EPS_ANIM);
    let beak = part(r, "beak");
    close("beak.x_rot", beak.x_rot, 0.1745, EPS_ANIM);
    close("beak.y_rot", beak.y_rot, 0.5236, EPS_ANIM);
    close("beak.z_rot", beak.z_rot, 0.0, EPS_ANIM);
    close("body.z_rot", part(r, "body").z_rot, -0.1037, EPS_ANIM);
    close("feet_right.x_rot", part(r, "feet_right").x_rot, -0.5331, EPS_ANIM);
    close("feet_left.x_rot", part(r, "feet_left").x_rot, 0.5331, EPS_ANIM);
    close("flipper_right.z_rot", part(r, "flipper_right").z_rot, 0.5873, EPS_ANIM);
    close("flipper_left.z_rot", part(r, "flipper_left").z_rot, -0.5873, EPS_ANIM);
    close("tail.y_rot", part(r, "tail").y_rot, 0.2314, EPS_ANIM);
}

// waddles / 动作 / 鳍不拍动
#[test]
fn flippers_do_not_flap() {
    let mut m = adult_model();
    for walk_pos in [2.0_f32, 7.0] {
        pose(&mut m, &state(walk_pos, 0.5, 0.0, 0.0, false));
        let r = m.root();
        close(&format!("走路位置 {walk_pos} 时 flipper_right.z_rot"), part(r, "flipper_right").z_rot, 0.5873, EPS_ANIM);
        close(&format!("走路位置 {walk_pos} 时 flipper_left.z_rot"), part(r, "flipper_left").z_rot, -0.5873, EPS_ANIM);
    }
}

// waddles / 动作 / 幼体的头
#[test]
fn baby_head_position() {
    let mut m = baby_model();
    pose(&mut m, &state(0.0, 0.0, 0.0, 0.0, true));
    let r = m.root();
    for name in ["head", "beak"] {
        let p = part(r, name);
        close(&format!("幼体 {name}.x"), p.x, 0.0, EPS_ANIM);
        close(&format!("幼体 {name}.y"), p.y, 18.5, EPS_ANIM);
        close(&format!("幼体 {name}.z"), p.z, 0.5, EPS_ANIM);
    }
}

// waddles / 贴图 / 成体和幼体的贴图
#[test]
fn adult_and_baby_textures() {
    let adult = get_texture_location(&state(0.0, 0.0, 0.0, 0.0, false), false);
    assert_eq!(adult.as_str(), "waddles:textures/entity/penguin/adelie.png");
    let baby = get_texture_location(&state(0.0, 0.0, 0.0, 0.0, true), false);
    assert_eq!(baby.as_str(), "waddles:textures/entity/penguin/adelie_child.png");
}
