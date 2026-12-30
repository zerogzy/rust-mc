//! 场景测试：compat-bridge-mob-render（openspec 变更 compat-bridge-4，specs/compat-bridge-mob-render/spec.md，design.md D6、D8），
//! 3 个需求 9 个场景，一个场景一个测试。不开窗口、不碰显卡。
//!
//! 约定：
//! - 测试模组是 `testmod/rmc_test_mobs`，由桥装上；都用 [`shared`] 的世界，锁拿到测试结束。用到它的：生物 `hopper`、
//!   它的两个层 `rmc_test_mobs:hopper#main`、`#baby`（`HopperModel`）、渲染器 `HopperRenderer`（`AgeableMobRenderer`，
//!   `extractRenderState` 抄副本的 `hops`，`getTextureLocation` 按幼年选图）、两张贴图、开关物品 `throw_setup_anim`。
//!   「层没登记」另装 `testmod/rmc_test_mob_nolayer`（生物 `ghost`，渲染器要 `rmc_test_mob_nolayer:ghost#missing`），在子进程里跑。
//! - 层从事件总线的扩展槽取（`EntityRenderContent::of`），和引擎加载模型时一样烘焙。
//! - 「画一帧」不真的渲染（[`draw`]）：照 `client/src/modmobs.rs` 的 `push` 每帧的顺序——填引擎的渲染状态 →
//!   `extract_render_state` → `get_texture_location` → `model` → `reset_all` → `setup_anim`，再读零件的姿势。
//!   「没有画出来」看的是这一帧模型的根零件不可见（桥用它表示这一帧不画）。
//! - 副本要走过一刻才有，所以画之前先让生物走刻（[`walked`]）。
//! - 开关翻开以后由 [`Switch`] 在丢掉时翻回去；渲染出错的日志同一个类型整个进程只写一次，`throw_setup_anim` 只在一个测试里开。
//! - 期望值来自规格。

use crate::common::*;
use glam::{DVec3, IVec3};
use modapi::client::entity::{EntityRenderContent, EntityRenderer, EntityRendererContext, LivingEntityRenderState};
use modapi::client::model::{BabyModelTransform, CubeDefinition, LayerDefinition, ModelLayerLocation, ModelPart, PartPose};
use modtest::Game;
use sim::hooks::{LevelLoad, LevelUnload};
use sim::item::{Slot, Stack};
use sim::mob::{Kind, Mob};
use sim::place::Edits;
use sim::player::Player;
use world::Identifier;
use world::log::Capture;

/// 测试模组的 modId。
const MOD: &str = "rmc_test_mobs";
const HOPPER: &str = "rmc_test_mobs:hopper";
const TEX_ADULT: &str = "rmc_test_mobs:textures/entity/hopper.png";
const TEX_BABY: &str = "rmc_test_mobs:textures/entity/hopper_baby.png";

/// 层定义里直接写进去的数（位置、旋转、缩放、方块）的容差。
const EPS_LAYER: f32 = 1e-5;
/// 动画算出来的角度（弧度）、位置的容差（规格写"约 0.5236"）。
const EPS_ANIM: f32 = 1e-4;
/// 测试世界的地面：生物站在 y = 64。
const FLOOR: f64 = 64.0;

// ---------------- 取层、取渲染器 ----------------

fn id(text: &str) -> Identifier {
    Identifier::parse(text).unwrap_or_else(|_| panic!("{text} 应是合法的 id"))
}

fn content(s: &Started) -> &EntityRenderContent {
    EntityRenderContent::of(&s.hooks).unwrap_or_else(|| panic!("测试模组登记了层和渲染器，扩展槽里应有；启动日志：{:#?}", s.log))
}

/// 引擎里层 `rmc_test_mobs:hopper#<name>` 的定义。
fn layer(s: &Started, name: &'static str) -> LayerDefinition {
    let at = ModelLayerLocation::new(id(HOPPER), name);
    let f = content(s).layer(&at).unwrap_or_else(|| panic!("引擎里应有层 {at}；启动日志：{:#?}", s.log));
    f()
}

/// 用桥登记的建法造出 hopper 的渲染器。
fn renderer(s: &Started) -> Box<dyn EntityRenderer> {
    let content = content(s);
    let ty = content.renderers.iter().map(|r| r.0).find(|t| t.id.as_str() == HOPPER).expect("登记了 hopper 的渲染器");
    let factory = content.renderer(ty).expect("取得到 hopper 渲染器的建法");
    let lookup = |at: &ModelLayerLocation| content.layer(at).map(|f| f());
    match factory(&mut EntityRendererContext::new(&lookup, ty.id)) {
        Ok(r) => r,
        Err(e) => panic!("造不出 hopper 的渲染器：{e}"),
    }
}

fn part<'a>(root: &'a ModelPart, name: &str) -> &'a ModelPart {
    root.get_child(name).unwrap_or_else(|e| panic!("根下取不到 {name}：{e}"))
}

fn close(what: &str, got: f32, want: f32, eps: f32) {
    assert!((got - want).abs() <= eps, "{what}：实际 {got}，应为 {want}（误差上限 {eps}）");
}

/// 两个姿势逐项相差不超过 [`EPS_LAYER`]。
fn same_pose(a: PartPose, b: PartPose) -> bool {
    let (a, b) = ([a.x, a.y, a.z, a.x_rot, a.y_rot, a.z_rot, a.x_scale, a.y_scale, a.z_scale], [b.x, b.y, b.z, b.x_rot, b.y_rot, b.z_rot, b.x_scale, b.y_scale, b.z_scale]);
    a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= EPS_LAYER)
}

/// 一棵零件树的样子：每个零件（深度优先、先父后子）的名字、初始姿势、方块。这一帧摆成什么样不算在里面。
fn shape(root: &ModelPart) -> Vec<(String, PartPose, Vec<CubeDefinition>)> {
    fn walk(name: &str, p: &ModelPart, out: &mut Vec<(String, PartPose, Vec<CubeDefinition>)>) {
        out.push((name.to_string(), p.initial_pose(), p.cubes.clone()));
        for (n, c) in p.children() {
            walk(n, c, out);
        }
    }
    let mut out = Vec::new();
    walk("", root, &mut out);
    out
}

/// 两棵零件树是不是同一个样子（名字、方块相同，初始姿势逐项相差不超过 [`EPS_LAYER`]）。
fn same_shape(a: &ModelPart, b: &ModelPart) -> bool {
    let (a, b) = (shape(a), shape(b));
    a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.0 == y.0 && same_pose(x.1, y.1) && x.2 == y.2)
}

// ---------------- 建局、画一帧 ----------------

fn mob(g: &Game, id: u32) -> &Mob {
    g.mobs.get(id).unwrap_or_else(|| panic!("找得到编号 {id} 的生物"))
}

/// 开一局，放一只 hopper，走 `ticks` 刻（副本在第一刻建）。返回这一局、它的编号和这几刻的日志。
fn walked(s: &Started, baby: bool, ticks: u32) -> (Game, u32, Vec<String>) {
    let kind = Kind::named(HOPPER).unwrap_or_else(|| panic!("类型表里没有 {HOPPER}，启动日志：{:#?}", s.log));
    let mut g = game(s);
    let id = g.mobs.spawn(kind, DVec3::new(2.5, FLOOR, 0.5), baby, false);
    assert_eq!(mob(&g, id).baby(), baby, "前提：放的是{}", if baby { "幼年" } else { "成年" });
    let log = Capture::start();
    g.mob_ticks(ticks);
    let lines = log.lines();
    assert!(g.mobs.get(id).is_some_and(|m| m.alive()), "前提：走完这几刻它还在");
    (g, id, lines)
}

/// 引擎填的那部分渲染状态（一刻的末尾，partial tick 是 1）：站着不动、平视。
fn engine_state(m: &Mob) -> LivingEntityRenderState {
    LivingEntityRenderState {
        entity_type: id(HOPPER),
        age_in_ticks: 1.0,
        body_rot: m.yaw,
        y_rot: 0.0,
        x_rot: 0.0,
        walk_animation_pos: 0.0,
        walk_animation_speed: 0.0,
        is_baby: m.baby(),
        scale: 1.0,
        age_scale: 1.0,
        death_time: 0.0,
        has_red_overlay: false,
        is_in_water: false,
        custom_name: None,
        data: Default::default(),
    }
}

/// 画出来的一帧。
struct Frame {
    /// `get_texture_location` 回答的贴图。
    texture: Identifier,
    /// 这一帧用的模型摆好以后的零件树。
    root: ModelPart,
}

impl Frame {
    /// 这一帧画没画出来。
    fn drawn(&self) -> bool {
        self.root.visible
    }
}

/// 画一帧（顺序照 client 的 `ModMobs::push`）。`set` 在引擎填完以后改渲染状态（俯仰、走路动画）。
fn draw(r: &mut dyn EntityRenderer, m: &Mob, set: impl FnOnce(&mut LivingEntityRenderState)) -> Frame {
    let mut state = engine_state(m);
    set(&mut state);
    r.extract_render_state(m, &mut state, 1.0);
    let texture = r.get_texture_location(&state);
    let model = r.model(&state);
    model.root_mut().reset_all();
    model.setup_anim(&state);
    Frame { texture, root: model.root().clone() }
}

// ---------------- 开关 ----------------

/// 在这一局的世界里做一次操作，改动写回世界（照 `scenario_compat_bridge_items.rs`）。
fn edit<R>(g: &mut Game, f: impl FnOnce(&mut Edits, &Player, &mut Slot) -> R) -> R {
    let Game { world, lv, player, held, .. } = g;
    let mut e = Edits::new(&*world, lv);
    let r = f(&mut e, player, held);
    e.flush();
    let changed = e.finish();
    drop(e);
    for (p, b) in changed {
        world.set(IVec3::from(p), b);
    }
    r
}

/// 另开一局，主手拿开关物品 `name` 对空使用一次，返回翻完以后是开还是关。物品不在、没带行为、没说话是 None（不 panic：丢开关时也要用）。
fn flip(s: &Started, name: &str) -> Option<bool> {
    let log = Capture::start();
    let mut g = game(s);
    g.held = Some(Stack::named(&format!("{MOD}:{name}"), 1)?);
    edit(&mut g, |e, who, held| e.mod_item_use(held, who, false, false))?;
    let prefix = format!("switch {name}=");
    let lines = said(&log.lines());
    lines.iter().rev().find_map(|l| l.strip_prefix(prefix.as_str()).and_then(|v| v.parse().ok()))
}

/// 开着的开关；丢掉时翻回去。
struct Switch {
    s: &'static Started,
    name: &'static str,
}

impl Switch {
    fn on(s: &'static Started, name: &'static str) -> Self {
        assert_eq!(flip(s, name), Some(true), "开关 {name} 翻一次应是开（是 Some(false) 的话，是前一个测试没翻回去；是 None 的话，物品没注册或没说话）");
        Self { s, name }
    }
}

impl Drop for Switch {
    fn drop(&mut self) {
        let now = flip(self.s, self.name);
        if !std::thread::panicking() {
            assert_eq!(now, Some(false), "开关 {} 应翻回关", self.name);
        }
    }
}

// ---------------- 模型层 ----------------

// compat-bridge-mob-render / 模型层 / 一个层
#[test]
fn main_layer() {
    let (s, _lock) = shared(MOD);
    let def = layer(s, "main");
    assert_eq!((def.tex_width, def.tex_height), (32, 16), "贴图应是 32×16");
    let baked = def.bake();
    let names: Vec<&str> = baked.root.children().iter().map(|c| c.0.as_str()).collect();
    assert_eq!(names, ["body", "head"], "根下应是 body、head 两个零件（按登记的先后）");
    assert_eq!(baked.parts, 3, "连根一共 3 个零件");
    assert_eq!(baked.faces.len(), 12 * 96, "两个方块应烘焙出 12 个面（一个面 96 字节），实际 {} 字节", baked.faces.len());

    let body = part(&baked.root, "body");
    assert!(body.children().is_empty(), "body 下面没有子零件");
    assert!(same_pose(body.initial_pose(), PartPose::offset(0.0, 20.0, 0.0)), "body 的初始姿势应是 offset(0, 20, 0)：{:?}", body.initial_pose());
    assert_eq!(body.cubes.len(), 1, "body 应正好 1 个方块");
    let c = &body.cubes[0];
    assert_eq!(c.tex, [0, 0], "body 方块的贴图位置");
    for (i, (origin, size)) in [(-2.0, 4.0), (-4.0, 4.0), (-2.0, 4.0)].into_iter().enumerate() {
        close(&format!("body 方块原点[{i}]"), c.origin[i], origin, EPS_LAYER);
        close(&format!("body 方块大小[{i}]"), c.size[i], size, EPS_LAYER);
    }
    assert!(!c.mirror, "body 的方块不是镜像的");

    let head = part(&baked.root, "head");
    assert!(head.children().is_empty(), "head 下面没有子零件");
    let pose = head.initial_pose();
    close("head 初始姿势的 y", pose.y, 14.0, EPS_LAYER);
    close("head 初始姿势的 xRot", pose.x_rot, 0.5, EPS_LAYER);
    assert!(same_pose(pose, PartPose::offset_and_rotation(0.0, 14.0, 0.0, 0.5, 0.0, 0.0)), "head 的初始姿势应是 offsetAndRotation(0, 14, 0, 0.5, 0, 0)：{pose:?}");
    // 烘焙出来这一帧的姿势就是初始姿势
    assert!(same_pose(head.store_pose(), pose), "head 烘焙出来的姿势应是初始姿势：{:?}", head.store_pose());
    assert_eq!(head.cubes.len(), 1, "head 应正好 1 个方块");
    let c = &head.cubes[0];
    assert!(c.mirror, "head 的方块应是镜像的");
    assert_eq!(c.tex, [0, 8], "head 方块的贴图位置");
    for (i, (origin, size)) in [(-1.0, 2.0), (-2.0, 2.0), (-1.0, 2.0)].into_iter().enumerate() {
        close(&format!("head 方块原点[{i}]"), c.origin[i], origin, EPS_LAYER);
        close(&format!("head 方块大小[{i}]"), c.size[i], size, EPS_LAYER);
    }
}

// compat-bridge-mob-render / 模型层 / 幼年的层
#[test]
fn baby_layer_matches_engine_transform() {
    let (s, _lock) = shared(MOD);
    let main = layer(s, "main");
    let baby = layer(s, "baby");
    // 引擎对同一份定义用 BabyModelTransform::new(&["head"])
    let want = main.clone().apply(&BabyModelTransform::new(&["head"]));
    assert_eq!((baby.tex_width, baby.tex_height), (want.tex_width, want.tex_height), "贴图宽高不变");
    let (got, want) = (baby.bake_root(), want.bake_root());

    // 前提：变换真的改了东西，下面的比较才算数（head 平移 (0, 5, 2)、不缩放；body 平移 (0, 24, 0) 再缩放 0.5）
    let (want_head, want_body) = (part(&want, "head"), part(&want, "body"));
    assert!(same_pose(want_head.initial_pose(), PartPose::offset_and_rotation(0.0, 19.0, 2.0, 0.5, 0.0, 0.0)), "前提：引擎算的幼年 head：{:?}", want_head.initial_pose());
    assert!(same_pose(want_body.initial_pose(), PartPose::offset(0.0, 22.0, 0.0).with_scale(0.5)), "前提：引擎算的幼年 body：{:?}", want_body.initial_pose());
    assert!(!same_shape(&want, &main.bake_root()), "前提：幼年的层和成年的不一样");

    let (got_parts, want_parts) = (shape(&got), shape(&want));
    assert_eq!(got_parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), want_parts.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), "零件的名字和先后应相同");
    for (g, w) in got_parts.iter().zip(&want_parts) {
        let name = if g.0.is_empty() { "根" } else { g.0.as_str() };
        for (what, a, b) in [
            ("x", g.1.x, w.1.x),
            ("y", g.1.y, w.1.y),
            ("z", g.1.z, w.1.z),
            ("xRot", g.1.x_rot, w.1.x_rot),
            ("yRot", g.1.y_rot, w.1.y_rot),
            ("zRot", g.1.z_rot, w.1.z_rot),
            ("xScale", g.1.x_scale, w.1.x_scale),
            ("yScale", g.1.y_scale, w.1.y_scale),
            ("zScale", g.1.z_scale, w.1.z_scale),
        ] {
            close(&format!("幼年层 {name} 的 {what}"), a, b, EPS_LAYER);
        }
        assert_eq!(g.2, w.2, "幼年层 {name} 的方块应和引擎算的相同");
    }
}

// ---------------- 渲染器 ----------------

// compat-bridge-mob-render / 渲染器 / 成年和幼年的模型
#[test]
fn adult_and_baby_models() {
    let (s, _lock) = shared(MOD);
    let (main, baby_layer) = (layer(s, "main").bake_root(), layer(s, "baby").bake_root());
    assert!(!same_shape(&main, &baby_layer), "前提：两个层烘焙出来不一样，分得出用的是哪个");
    let mut r = renderer(s);

    let (g, adult, _) = walked(s, false, 1);
    let frame = draw(&mut *r, mob(&g, adult), |_| {});
    assert!(frame.drawn(), "前提：成年那只画出来了");
    assert!(same_shape(&frame.root, &main), "成年那只应用 main 层：{:?}", shape(&frame.root));
    assert!(!same_shape(&frame.root, &baby_layer), "成年那只不该用幼年层");

    let (g, baby, _) = walked(s, true, 1);
    let frame = draw(&mut *r, mob(&g, baby), |_| {});
    assert!(frame.drawn(), "前提：幼年那只画出来了");
    assert!(same_shape(&frame.root, &baby_layer), "幼年那只应用幼年层：{:?}", shape(&frame.root));
    assert!(!same_shape(&frame.root, &main), "幼年那只不该用 main 层");
}

// compat-bridge-mob-render / 渲染器 / 层没登记
#[test]
fn missing_layer_is_an_error() {
    const GHOST: &str = "rmc_test_mob_nolayer:ghost";
    const LAYER: &str = "rmc_test_mob_nolayer:ghost#missing";
    in_child("compat_bridge_mob_render::missing_layer_is_an_error", |dir| {
        copy_test_jar(&subdir(dir, "mods"), "rmc_test_mob_nolayer");
        let st = start(dir);
        let content = EntityRenderContent::of(&st.hooks).unwrap_or_else(|| panic!("nolayer 模组登记了渲染器，扩展槽里应有；启动日志：{:#?}", st.log));
        let ty = content.renderers.iter().map(|r| r.0).find(|t| t.id.as_str() == GHOST).unwrap_or_else(|| panic!("应登记了 {GHOST} 的渲染器；启动日志：{:#?}", st.log));
        let at = ModelLayerLocation::new(id(GHOST), "missing");
        assert_eq!(at.to_string(), LAYER, "前提：层名的写法");
        assert!(content.layer(&at).is_none(), "前提：层 {LAYER} 没登记");

        // 造渲染器就是引擎加载模型时做的那一步（client 的 ModMobs::load）
        let factory = content.renderer(ty).expect("取得到 ghost 渲染器的建法");
        let lookup = |at: &ModelLayerLocation| content.layer(at).map(|f| f());
        let err = match factory(&mut EntityRendererContext::new(&lookup, ty.id)) {
            Ok(_) => panic!("渲染器要的层没登记，造渲染器应报错"),
            Err(e) => e,
        };
        assert!(err.contains(LAYER), "错误里应有层名 {LAYER}：{err}");
        // 层名本身以类型全名开头：把层名拿掉再找，免得靠它凑数
        let rest = err.replace(LAYER, "");
        assert!(rest.contains(GHOST), "错误里（层名以外）应有类型全名 {GHOST}：{err}");
    });
}

// ---------------- 每帧 ----------------

// compat-bridge-mob-render / 每帧 / 动画
#[test]
fn setup_anim_runs_in_java() {
    let (s, _lock) = shared(MOD);
    let (g, hopper, _) = walked(s, false, 1);
    let mut r = renderer(s);
    let frame = draw(&mut *r, mob(&g, hopper), |st| (st.x_rot, st.walk_animation_pos, st.walk_animation_speed) = (30.0, 0.0, 0.5));
    assert!(frame.drawn(), "这一帧应画出来");
    close("head 的 xRot（30 度）", part(&frame.root, "head").x_rot, 0.5236, EPS_ANIM);
    close("body 的 yRot（cos(0) × 0.5）", part(&frame.root, "body").y_rot, 0.5, EPS_ANIM);
}

// compat-bridge-mob-render / 每帧 / 每帧从初始姿势算
#[test]
fn every_frame_starts_from_initial_pose() {
    let (s, _lock) = shared(MOD);
    let (g, hopper, _) = walked(s, false, 1);
    let mut r = renderer(s);
    let first = draw(&mut *r, mob(&g, hopper), |st| (st.x_rot, st.walk_animation_pos, st.walk_animation_speed) = (30.0, 0.0, 0.5));
    close("前提：上一帧 head 的 xRot", part(&first.root, "head").x_rot, 0.5236, EPS_ANIM);
    close("前提：上一帧 body 的 yRot", part(&first.root, "body").y_rot, 0.5, EPS_ANIM);

    // 接着用俯仰 0、速度 0 再画一帧
    let before = jvmbridge::upcalls();
    let second = draw(&mut *r, mob(&g, hopper), |st| (st.x_rot, st.walk_animation_pos, st.walk_animation_speed) = (0.0, 0.0, 0.0));
    // 需求正文：画一只进一次 JVM（贴图的名字上一帧已经问过了）
    assert_eq!(jvmbridge::upcalls() - before, 1, "画一只走桥的生物应进一次 JVM");
    assert!(second.drawn(), "这一帧应画出来");
    close("head 的 xRot", part(&second.root, "head").x_rot, 0.0, EPS_ANIM);
    close("body 的 yRot", part(&second.root, "body").y_rot, 0.0, EPS_ANIM);
    // body.y 在 setupAnim 里是"减"出来的：不从初始姿势算的话，第二帧会比第一帧再少一截
    close("body 的 y 不带上一帧的值", part(&second.root, "body").y, part(&first.root, "body").y, EPS_ANIM);
}

// compat-bridge-mob-render / 每帧 / 取副本的字段
#[test]
fn render_state_reads_copy_field() {
    let (s, _lock) = shared(MOD);
    let (g, hopper, lines) = walked(s, false, 3);
    let want = format!("aiStep id={hopper} ");
    let last = said(&lines).into_iter().filter(|l| l.starts_with(&want)).next_back().unwrap_or_else(|| panic!("hopper 走刻应说话：{lines:#?}"));
    assert!(last.contains(" hops=3 "), "前提：走 3 刻，副本的 hops 是 3：{last}");

    let mut r = renderer(s);
    let frame = draw(&mut *r, mob(&g, hopper), |_| {});
    assert!(frame.drawn(), "这一帧应画出来");
    let body = part(&frame.root, "body");
    close("前提：body 初始的 y", body.initial_pose().y, 20.0, EPS_LAYER);
    close("body 的 y 应比初始少 3", body.y, body.initial_pose().y - 3.0, EPS_ANIM);
}

// compat-bridge-mob-render / 每帧 /（需求正文：副本还没建的那只在画它的时候建）
//
// 试玩视图 `entities:show` 里的生物按住不动、一刻都不走；它们要画得出来。
#[test]
fn never_ticked_mob_is_drawn() {
    let (s, _lock) = shared(MOD);
    let (g, hopper, _) = walked(s, false, 0);
    let mut r = renderer(s);
    let frame = draw(&mut *r, mob(&g, hopper), |st| st.x_rot = 30.0);
    assert!(frame.drawn(), "一刻都没走过的也应画出来");
    close("head 的 xRot（setupAnim 跑过）", part(&frame.root, "head").x_rot, 0.5236, EPS_ANIM);
}

// compat-bridge-mob-render / 每帧 / 贴图
#[test]
fn textures_by_age() {
    let (s, _lock) = shared(MOD);
    let mut r = renderer(s);
    let declared = r.textures();
    for t in [TEX_ADULT, TEX_BABY] {
        assert!(declared.contains(&id(t)), "贴图 {t} 应声明过：{declared:?}");
    }

    let (g, adult, _) = walked(s, false, 1);
    let frame = draw(&mut *r, mob(&g, adult), |_| {});
    assert!(frame.drawn(), "前提：成年那一帧画出来了");
    assert_eq!(frame.texture.as_str(), TEX_ADULT, "成年那一帧应用 hopper.png");

    let (g, baby, _) = walked(s, true, 1);
    let frame = draw(&mut *r, mob(&g, baby), |_| {});
    assert!(frame.drawn(), "前提：幼年那一帧画出来了");
    assert_eq!(frame.texture.as_str(), TEX_BABY, "幼年那一帧应用 hopper_baby.png");
}

// compat-bridge-threads / 两条线程不互相挡（design.md D9：服务端正在碰的生物，客户端照上一次的样子画，不等）
#[test]
fn a_busy_mob_is_drawn_as_it_was() {
    let (s, _lock) = shared(MOD);
    let (mut g, hopper, _) = walked(s, false, 1);
    let seen = mob(&g, hopper).clone();
    let slow = Switch::on(s, "slow_ai_step");
    let log = Capture::start();
    let drawing = std::thread::spawn(move || {
        jvmbridge::set_role(jvmbridge::Role::Client { beside: true });
        let mut r = renderer(s);
        let log = Capture::start();
        let first = draw(&mut *r, &seen, |_| {}).drawn();
        world::log::warn(format!("[{MOD}] @@ ready"));
        while !said(&log.lines()).iter().any(|l| l == "aiStep asleep") {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let drawn = (0..20).filter(|_| draw(&mut *r, &seen, |_| {}).drawn()).count();
        (first, drawn, said(&log.lines()).iter().any(|l| l == "aiStep awake"))
    });
    while !said(&log.lines()).iter().any(|l| l == "ready") {
        std::thread::sleep(std::time::Duration::from_millis(1));
        assert!(!drawing.is_finished(), "客户端线程出错了：{:#?}", log.lines());
    }
    g.mob_ticks(1);
    let got = drawing.join().expect("客户端线程不该出错");
    drop(slow);
    assert_eq!(got, (true, 20, false), "（先画出来一帧，睡着时画出来几帧，画完时醒了没有）");
}

/// 开着的世界；丢掉时关上。
struct Open(Game);

impl Drop for Open {
    fn drop(&mut self) {
        let Game { world, lv, .. } = &mut self.0;
        // 先后照 `session::close`：停了才放开等着服务端线程的
        if let Some(t) = lv.hooks.tasks() {
            t.stopped();
        }
        lv.fire_world::<LevelUnload>(&*world, |level| LevelUnload { level });
    }
}

// compat-bridge-threads / 两条线程不互相挡（design.md D9：画的时候拿着这只的锁，渲染器读服务端的世界当场报错，不去等服务端线程）
#[test]
fn a_renderer_reading_the_world_does_not_wait_for_the_server() {
    let (s, _lock) = shared(MOD);
    let (mut g, hopper, _) = walked(s, false, 1);
    let seen = mob(&g, hopper).clone();
    let peek = Switch::on(s, "peek_world");
    let Game { world, lv, .. } = &mut g;
    lv.fire_world::<LevelLoad>(&*world, |level| LevelLoad { level });
    let open = Open(g);
    let log = Capture::start();
    let drawing = std::thread::spawn(move || {
        jvmbridge::set_role(jvmbridge::Role::Client { beside: true });
        draw(&mut *renderer(s), &seen, |_| {}).drawn()
    });
    // 服务端线程这段时间什么也不办，去等它的话画不完
    let start = std::time::Instant::now();
    while !drawing.is_finished() && start.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let finished = drawing.is_finished();
    // 关了世界，等着的也就放开了
    drop(open);
    let drawn = drawing.join().expect("客户端线程不该出错");
    drop(peek);
    assert!(finished, "画这一帧在等服务端线程");
    assert!(drawn, "渲染器接住了错误，这一帧照画");
    let peeked: Vec<String> = said(&log.lines()).into_iter().filter(|l| l.starts_with("peek ")).collect();
    assert_eq!(peeked, ["peek 只能在世界的回调里读写世界"]);
}

// compat-bridge-threads / 两条线程不互相挡（design.md D9：服务端正在建的生物，客户端这一帧不画，不等它建完）
#[test]
fn a_mob_being_built_is_not_drawn_yet() {
    let (s, _lock) = shared(MOD);
    let mut g = game(s);
    let id = g.mobs.spawn(Kind::named(HOPPER).expect("类型表里应有 hopper"), DVec3::new(2.5, FLOOR, 0.5), false, false);
    let seen = mob(&g, id).clone();
    let slow = Switch::on(s, "slow_build");
    let log = Capture::start();
    let drawing = std::thread::spawn(move || {
        jvmbridge::set_role(jvmbridge::Role::Client { beside: true });
        let mut r = renderer(s);
        let log = Capture::start();
        world::log::warn(format!("[{MOD}] @@ ready"));
        while !said(&log.lines()).iter().any(|l| l == "build asleep") {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let drawn = draw(&mut *r, &seen, |_| {}).drawn();
        let awake = said(&log.lines()).iter().any(|l| l == "build awake");
        while !said(&log.lines()).iter().any(|l| l == "build awake") {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        (drawn, awake, seen, r)
    });
    while !said(&log.lines()).iter().any(|l| l == "ready") {
        std::thread::sleep(std::time::Duration::from_millis(1));
        assert!(!drawing.is_finished(), "客户端线程出错了：{:#?}", log.lines());
    }
    g.mob_ticks(1);
    let (drawn, awake, seen, mut r) = drawing.join().expect("客户端线程不该出错");
    drop(slow);
    assert_eq!((drawn, awake), (false, false), "（建的时候画出来没有，画完时建完了没有）");
    assert!(draw(&mut *r, &seen, |_| {}).drawn(), "建完以后照常画");
}

// compat-bridge-mob-render / 每帧 / 渲染回调抛异常
#[test]
fn setup_anim_throws() {
    let (s, _lock) = shared(MOD);
    let (g, hopper, _) = walked(s, false, 1);
    let mut r = renderer(s);
    assert!(draw(&mut *r, mob(&g, hopper), |_| {}).drawn(), "前提：开关没开时画得出来");

    let switch = Switch::on(s, "throw_setup_anim");
    let log = Capture::start();
    let drawn: Vec<bool> = (0..3).map(|_| draw(&mut *r, mob(&g, hopper), |_| {}).drawn()).collect();
    let lines = log.lines();
    drop(switch);

    assert_eq!(drawn, [false; 3], "这 3 帧都不该画出来");
    assert_eq!(count_lines(&lines, &[HOPPER]), 1, "带 {HOPPER} 的错误应只有一条：{lines:#?}");
    // 游戏接着跑：开关关了以后照常画
    assert!(draw(&mut *r, mob(&g, hopper), |_| {}).drawn(), "开关关了以后应照常画出来");
}
