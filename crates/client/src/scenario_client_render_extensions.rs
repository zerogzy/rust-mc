//! client 层的模组世界渲染扩展点场景测试（openspec 变更 mod-client-render，design.md D2～D6、D9，
//! 规格 `openspec/changes/mod-client-render/specs/client-render-extensions/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写，对应规格里的一个场景。
//!
//! 覆盖：「画手之前的事件」6 个、「世界画图接口」4 个、「玩家模型的层」3 个（「层的先后」「层的 id 重复」在
//! `crates/modapi/tests/scenario/client_render_extensions.rs`）、「玩家模型姿势的后处理」4 个、「渲染时能读的玩家状态」2 个。
//!
//! 约定：
//! - 测试模组在本文件里定义，用 `modapi::build` 建一份自己的事件总线；`ModDef.init` 是函数指针，处理器记录用的共享状态
//!   放在每个测试自己的 `static` 里，并行跑时互不干扰；
//! - "第三人称不触发""旁观模式不触发""第一人称不调用""旁观模式不调用""第三人称调用一次"和渲染状态走真实相机路径
//!   `Controller::entity_vertices`（那里判断第一人称、第三人称、旁观）；其余直接调 `Hands::build`、`player_model::pose`、
//!   `player_model::build`；
//! - 和改动前的对照数据（`crates/client/tests/data/render-baseline/`）比的测试，按它的 README 一字不差造输入，
//!   在子进程里先 `install_item_visuals` 再跑（对照数据就是这样生成的）；画物品模型的测试同样在子进程里跑；
//! - 每个"没有"的断言前，先证明同样的路径在对照条件下确实有（处理器确实接上了、手臂确实画了），不让空集合白过。

use crate::blockitem::Verts;
use crate::camera::{CameraType, Controller};
use crate::hand::Hands;
use crate::inventory::Inventory;
use crate::modclient::ClientPlayer;
use crate::modworld::ModRender;
use crate::player_model::{self, Show};
use crate::testkit::{in_child, install_item_visuals};
use gfx::EntityVertex;
use glam::{DVec3, Mat3, Mat4, Quat, Vec3};
use modapi::client::render::{HumanoidPose, InteractionHand, ItemDisplayContext, RenderContent, RenderRegistrar};
use modapi::{AttachmentType, Env, Hooks, ModDef, Registrar, build};
use sim::player::{GameMode, Player, Pose as BodyPose, WalkAnimation};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

// ---------------- 辅助 ----------------

/// 玩家站的位置（README：`Player::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival)`）。
const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 第一人称的相机：眼睛高度。
const EYE: DVec3 = DVec3::new(0.5, 65.62, 0.5);
/// 第三人称的相机：玩家背后 4 格、眼睛高度（和 README 里 `third_person.bin` 的一样）。
const BEHIND: DVec3 = DVec3::new(0.5, 65.62, 4.5);
/// 光照 (1, 0)。
const LIGHT: [f32; 2] = [1.0, 0.0];

fn player() -> Player {
    Player::new(FEET, GameMode::Survival)
}

/// 用一个测试模组建事件总线；失败时让测试失败并带上报错。
fn hooks_of(def: &ModDef) -> Hooks {
    build(&[def], &Env::default()).unwrap_or_else(|e| panic!("建事件总线应当成功，却报错：{e}"))
}

/// 没有任何模组的事件总线（对照帧用）。
fn no_mods() -> Hooks {
    build(&[], &Env::default()).unwrap_or_else(|e| panic!("建空的事件总线应当成功，却报错：{e}"))
}

/// 一个顶点按 README 的格式摊成 18 个 32 位字（pos 3、uv 2、normal 3、color 4、light 2、info 4）。
fn words(v: &EntityVertex) -> [u32; 18] {
    let mut w = [0u32; 18];
    let f = v.pos.iter().chain(&v.uv).chain(&v.normal).chain(&v.color).chain(&v.light);
    for (i, x) in f.enumerate() {
        w[i] = x.to_bits();
    }
    w[14..18].copy_from_slice(&v.info);
    w
}

fn pos_of(w: &[u32; 18]) -> Vec3 {
    Vec3::new(f32::from_bits(w[0]), f32::from_bits(w[1]), f32::from_bits(w[2]))
}

/// 这一帧的顶点按 README 的格式写成字节：先 solid 再 glass，每段先一个 u32 顶点数。
fn vert_bytes(v: &Verts) -> Vec<u8> {
    let mut out = Vec::new();
    for list in [&v.solid, &v.glass] {
        out.extend_from_slice(&(list.len() as u32).to_le_bytes());
        for x in list {
            for w in words(x) {
                out.extend_from_slice(&w.to_le_bytes());
            }
        }
    }
    out
}

/// README 格式的顶点文件拆回 (solid, glass)。
fn parse_verts(b: &[u8]) -> (Vec<[u32; 18]>, Vec<[u32; 18]>) {
    let mut at = 0usize;
    let u32_at = |at: &mut usize| {
        let x = u32::from_le_bytes(b[*at..*at + 4].try_into().unwrap());
        *at += 4;
        x
    };
    let seg = |at: &mut usize| {
        let n = u32_at(at) as usize;
        (0..n)
            .map(|_| {
                let mut w = [0u32; 18];
                for x in &mut w {
                    *x = u32_at(at);
                }
                w
            })
            .collect::<Vec<_>>()
    };
    let solid = seg(&mut at);
    let glass = seg(&mut at);
    assert_eq!(at, b.len(), "对照文件的长度和顶点数对不上");
    (solid, glass)
}

/// 姿势按 README 的格式写成 144 字节：头、身体、右臂、左臂、右腿、左腿，各 x、y、z、x_rot、y_rot、z_rot。
fn pose_bytes(h: &HumanoidPose) -> Vec<u8> {
    let mut out = Vec::new();
    for p in [h.head, h.body, h.right_arm, h.left_arm, h.right_leg, h.left_leg] {
        for x in [p.x, p.y, p.z, p.x_rot, p.y_rot, p.z_rot] {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    out
}

/// 这一帧所有顶点（solid 和 glass）。
fn all(v: &Verts) -> impl Iterator<Item = &EntityVertex> {
    v.solid.iter().chain(&v.glass)
}

/// 第一人称手臂的顶点数：皮肤贴图（`info[0] == 0`）且带"手"的标记（`info[3] == 1`）。
fn arm_count(v: &Verts) -> usize {
    all(v).filter(|x| x.info[0] == 0 && x.info[3] == 1).count()
}

/// `after` 比 `before` 多出来的顶点（按整个顶点的位模式当多重集合比，和顺序无关）。
/// `before` 里每个顶点都要在 `after` 里找得到，否则对照帧之外的东西也变了，让测试失败。
fn extra(before: &Verts, after: &Verts) -> Vec<[u32; 18]> {
    let mut rest: Vec<[u32; 18]> = all(after).map(words).collect();
    rest.sort_unstable();
    let mut gone: Vec<[u32; 18]> = all(before).map(words).collect();
    gone.sort_unstable();
    let mut out = Vec::new();
    let mut j = 0;
    for w in rest {
        if j < gone.len() && gone[j] == w {
            j += 1;
        } else if j < gone.len() && gone[j] < w {
            panic!("对照帧里的顶点 {:?} 在这一帧里没有了：模组画的东西不该改掉原来的顶点", pos_of(&gone[j]));
        } else {
            out.push(w);
        }
    }
    assert_eq!(j, gone.len(), "对照帧里有顶点在这一帧里没有了：模组画的东西不该改掉原来的顶点");
    out
}

/// 第一人称画一次手（部分刻 1、视角晃动单位矩阵、光照 (1, 0)、没有地图、没有搬东西）。
fn hand_frame(hands: &Hands, p: &Player, mods: &ModRender) -> Verts {
    let mut v = Verts::default();
    hands.build(&mut v, p, 1.0, Mat4::IDENTITY, LIGHT, None, mods);
    v
}

/// 第三人称画一次玩家模型（README 里 `third_person.bin` 的参数）。
fn third_frame(p: &Player, mods: &ModRender) -> Verts {
    let mut v = Verts::default();
    player_model::build(&mut v, p, 1.0, BEHIND, Show::All, 0.0, None, Default::default(), LIGHT, p.y_rot, true, mods);
    v
}

/// 走真实相机路径的控制器：玩家在 (0.5, 64, 0.5)、生存模式，装上 `hooks`。
fn controller(hooks: Hooks, camera: CameraType) -> Controller {
    let mut c = Controller::new(FEET, GameMode::Survival);
    c.camera_type = camera;
    c.game.lv.hooks = Arc::new(hooks);
    c
}

/// 用控制器画一帧实体（含玩家模型、第一人称的手）。
fn controller_frame(c: &Controller, cam_pos: DVec3) -> Verts {
    let mut v = Verts::default();
    c.entity_vertices(cam_pos, &mut v, |_, _, _| (15, 0), None, &mut crate::things::Maps::default());
    v
}

fn assert_mat_close(a: Mat4, b: Mat4, what: &str) {
    let (a, b) = (a.to_cols_array(), b.to_cols_array());
    for i in 0..16 {
        assert!((a[i] - b[i]).abs() <= 1e-5, "{what}：第 {i} 个分量 {} 应是 {}（整个矩阵 {a:?}，应是 {b:?}）", a[i], b[i]);
    }
}

/// 多出来的顶点都在盒子 [lo, hi] 里（误差 1e-4），并且有至少一个立方体的顶点。
fn assert_in_box(ex: &[[u32; 18]], lo: Vec3, hi: Vec3, what: &str) {
    assert!(ex.len() >= 24, "{what}：应多出一个立方体（6 个面）的顶点，实际只多了 {} 个", ex.len());
    for w in ex {
        let p = pos_of(w);
        let ok = (0..3).all(|k| p[k] >= lo[k] - 1e-4 && p[k] <= hi[k] + 1e-4);
        assert!(ok, "{what}：顶点 {p:?} 不在 {lo:?} 到 {hi:?} 之间");
    }
}

// ---------------- 画手之前的事件 ----------------

static HANDS_ORDER: LazyLock<Mutex<Vec<InteractionHand>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn init_hands_order(r: &mut Registrar) {
    r.on_render_hand(|ev, _g| HANDS_ORDER.lock().unwrap().push(ev.hand));
}

/// client-render-extensions / 画手之前的事件 / 先主手后副手
#[test]
fn hand_event_main_then_off() {
    let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_hands_order });
    let p = player();
    assert_eq!(p.mode, GameMode::Survival);
    let inv = Inventory::default();
    let cp = ClientPlayer::new(&p, &inv);
    let mods = ModRender { content: RenderContent::of(&h), player: &cp, layers: false };
    HANDS_ORDER.lock().unwrap().clear();
    let v = hand_frame(&Hands::default(), &p, &mods);
    assert_eq!(*HANDS_ORDER.lock().unwrap(), [InteractionHand::MainHand, InteractionHand::OffHand]);
    assert!(arm_count(&v) > 0, "没取消时空手应画出手臂");
}

static HANDS_NOOP: AtomicUsize = AtomicUsize::new(0);

fn init_hands_noop(r: &mut Registrar) {
    r.on_render_hand(|_ev, _g| {
        HANDS_NOOP.fetch_add(1, Ordering::SeqCst);
    });
}

/// client-render-extensions / 画手之前的事件 / 不取消时和原来一样
#[test]
fn hand_event_noop_same_as_before() {
    in_child(concat!(module_path!(), "::hand_event_noop_same_as_before"), || {
        install_item_visuals();
        let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_hands_noop });
        let p = player();
        let inv = Inventory::default();
        let cp = ClientPlayer::new(&p, &inv);
        let mods = ModRender { content: RenderContent::of(&h), player: &cp, layers: false };
        // README：hand_stone.bin 的条件
        let mut hands = Hands::default();
        hands.shown = Some(sim::item::Stack::named("stone", 1).unwrap().id);
        hands.height = 1.0;
        hands.height_o = 1.0;
        let want: &[u8] = include_bytes!("../tests/data/render-baseline/hand_stone.bin");
        let (ws, wg) = parse_verts(want);
        assert!(ws.len() + wg.len() > 0, "对照数据里应有手持石头的顶点");
        let v = hand_frame(&hands, &p, &mods);
        assert_eq!(HANDS_NOOP.load(Ordering::SeqCst), 2, "处理器应被调到（主手、副手各一次）");
        assert_eq!(v.solid.len(), ws.len(), "solid 的顶点数应和改动前一样");
        assert_eq!(v.glass.len(), wg.len(), "glass 的顶点数应和改动前一样");
        assert!(vert_bytes(&v) == want, "手和手持物品的顶点应和改动前逐个一样");
    });
}

static HANDS_CANCEL: AtomicUsize = AtomicUsize::new(0);

fn init_hands_cancel(r: &mut Registrar) {
    r.on_render_hand(|ev, _g| {
        HANDS_CANCEL.fetch_add(1, Ordering::SeqCst);
        ev.cancel();
    });
}

/// client-render-extensions / 画手之前的事件 / 取消以后不画手
#[test]
fn hand_event_cancel_hides_arm() {
    let p = player();
    // 对照：没有模组时空手画得出手臂
    let before = hand_frame(&Hands::default(), &p, &ModRender::none());
    assert!(arm_count(&before) > 0, "没有模组时空手应画出手臂（对照）");

    let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_hands_cancel });
    let inv = Inventory::default();
    let cp = ClientPlayer::new(&p, &inv);
    let mods = ModRender { content: RenderContent::of(&h), player: &cp, layers: false };
    let v = hand_frame(&Hands::default(), &p, &mods);
    assert_eq!(HANDS_CANCEL.load(Ordering::SeqCst), 2, "主手、副手的事件都应触发并被取消");
    assert_eq!(arm_count(&v), 0, "取消以后不应有手臂的顶点");
}

static HANDS_DRAW: AtomicUsize = AtomicUsize::new(0);

fn init_hands_draw(r: &mut Registrar) {
    r.on_render_hand(|ev, g| {
        if ev.hand == InteractionHand::MainHand {
            HANDS_DRAW.fetch_add(1, Ordering::SeqCst);
            ev.cancel();
            g.block(world::STONE, ev.pose, ev.light);
        }
    });
}

/// client-render-extensions / 画手之前的事件 / 取消以后自己画的留着
#[test]
fn hand_event_cancel_keeps_own_drawing() {
    // 整块的方块借物品模型画，没有 jar 时要先装测试用的物品模型（只能在子进程里装）
    in_child(concat!(module_path!(), "::hand_event_cancel_keeps_own_drawing"), || {
        install_item_visuals();
        let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_hands_draw });
        let p = player();
        let inv = Inventory::default();
        let cp = ClientPlayer::new(&p, &inv);
        let mods = ModRender { content: RenderContent::of(&h), player: &cp, layers: false };
        let v = hand_frame(&Hands::default(), &p, &mods);
        assert_eq!(HANDS_DRAW.load(Ordering::SeqCst), 1, "主手的事件应触发一次");
        assert_eq!(arm_count(&v), 0, "取消以后不应有手臂的顶点");
        // 两手空着、主手取消、副手空着不画东西：剩下的都是处理器画的方块
        let n = all(&v).count();
        assert!(n >= 24, "应有处理器画的石头方块的顶点（至少 6 个面），实际 {n} 个");
        for x in all(&v) {
            assert_eq!(x.info[3], 1, "画手事件里画的方块应带\"手\"的标记，顶点 {:?} 没带", x.pos);
        }
    });
}

static HANDS_THIRD: AtomicUsize = AtomicUsize::new(0);

fn init_hands_third(r: &mut Registrar) {
    r.on_render_hand(|_ev, _g| {
        HANDS_THIRD.fetch_add(1, Ordering::SeqCst);
    });
}

/// client-render-extensions / 画手之前的事件 / 第三人称不触发
#[test]
fn hand_event_not_in_third_person() {
    let mut c = controller(hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_hands_third }), CameraType::FirstPerson);
    // 对照：同一个控制器第一人称画一帧，处理器收到主手、副手两次
    controller_frame(&c, EYE);
    assert_eq!(HANDS_THIRD.load(Ordering::SeqCst), 2, "第一人称时应触发两次（对照：处理器确实接上了）");
    HANDS_THIRD.store(0, Ordering::SeqCst);
    c.camera_type = CameraType::ThirdBack;
    controller_frame(&c, BEHIND);
    assert_eq!(HANDS_THIRD.load(Ordering::SeqCst), 0, "第三人称时处理器应收到 0 次");
}

static HANDS_SPEC: AtomicUsize = AtomicUsize::new(0);

fn init_hands_spec(r: &mut Registrar) {
    r.on_render_hand(|_ev, _g| {
        HANDS_SPEC.fetch_add(1, Ordering::SeqCst);
    });
}

/// client-render-extensions / 画手之前的事件 / 旁观模式不触发
#[test]
fn hand_event_not_in_spectator() {
    let mut c = controller(hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_hands_spec }), CameraType::FirstPerson);
    controller_frame(&c, EYE);
    assert_eq!(HANDS_SPEC.load(Ordering::SeqCst), 2, "生存模式第一人称时应触发两次（对照：处理器确实接上了）");
    HANDS_SPEC.store(0, Ordering::SeqCst);
    c.game.player.set_mode(GameMode::Spectator);
    assert_eq!(c.game.player.mode, GameMode::Spectator);
    controller_frame(&c, EYE);
    assert_eq!(HANDS_SPEC.load(Ordering::SeqCst), 0, "旁观模式、第一人称时处理器应收到 0 次");
}

// ---------------- 世界画图接口 ----------------

static WG_BLOCK: AtomicUsize = AtomicUsize::new(0);

fn init_wg_block(r: &mut Registrar) {
    r.register_player_layer("rmc_test_a:block", |g, ctx| {
        WG_BLOCK.fetch_add(1, Ordering::SeqCst);
        g.block(world::STONE, Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)), ctx.light);
    });
}

/// client-render-extensions / 世界画图接口 / 画一个方块
///
/// 走真实相机路径：同一个控制器先不装模组画一帧当对照，再装上画方块的层画一帧，比多出来的顶点。
/// "世界里那个位置的方块没有变"：画一帧是 `&Controller`，画图接口也没有拿世界的路，结构上改不了世界；
/// 运行时断言对照帧里的顶点一个不少（模组画的东西只是追加）。
#[test]
fn world_graphics_block() {
    // 整块的方块借物品模型画，没有 jar 时要先装测试用的物品模型（只能在子进程里装）
    in_child(concat!(module_path!(), "::world_graphics_block"), || {
        install_item_visuals();
        let mut c = controller(no_mods(), CameraType::ThirdBack);
        let before = controller_frame(&c, BEHIND);
        assert!(all(&before).count() > 0, "第三人称应画出玩家模型（对照）");
        c.game.lv.hooks = Arc::new(hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_wg_block }));
        let after = controller_frame(&c, BEHIND);
        assert_eq!(WG_BLOCK.load(Ordering::SeqCst), 1, "层应被调用一次");
        let ex = extra(&before, &after);
        assert_in_box(&ex, Vec3::new(2.0, 0.0, 0.0), Vec3::new(3.0, 1.0, 1.0), "层画的方块");
        // 是一个完整的立方体：多出来的顶点撑满整个盒子
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for w in &ex {
            lo = lo.min(pos_of(w));
            hi = hi.max(pos_of(w));
        }
        assert!(lo.abs_diff_eq(Vec3::new(2.0, 0.0, 0.0), 1e-4) && hi.abs_diff_eq(Vec3::new(3.0, 1.0, 1.0), 1e-4), "方块应占满 (2,0,0) 到 (3,1,1)，实际 {lo:?} 到 {hi:?}");
        for w in &ex {
            assert_eq!(w[17], 0, "层里画的方块不应带\"手\"的标记，顶点 {:?} 带了", pos_of(w));
        }
    });
}

static WG_ITEM: AtomicUsize = AtomicUsize::new(0);

fn init_wg_item(r: &mut Registrar) {
    r.register_player_layer("rmc_test_a:item", |g, ctx| {
        WG_ITEM.fetch_add(1, Ordering::SeqCst);
        let stone = sim::item::Stack::named("stone", 1).unwrap();
        g.item(&stone, ItemDisplayContext::None, Mat4::IDENTITY, ctx.light);
    });
}

/// client-render-extensions / 世界画图接口 / 画物品模型
#[test]
fn world_graphics_item() {
    in_child(concat!(module_path!(), "::world_graphics_item"), || {
        install_item_visuals();
        let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_wg_item });
        let p = player();
        let inv = Inventory::default();
        let cp = ClientPlayer::new(&p, &inv);
        let before = third_frame(&p, &ModRender::none());
        assert!(all(&before).count() > 0, "第三人称应画出玩家模型（对照）");
        let after = third_frame(&p, &ModRender { content: RenderContent::of(&h), player: &cp, layers: true });
        assert_eq!(WG_ITEM.load(Ordering::SeqCst), 1, "层应被调用一次");
        let ex = extra(&before, &after);
        assert_in_box(&ex, Vec3::splat(-0.5), Vec3::splat(0.5), "层画的石头物品模型");
    });
}

static WG_NOHAND: AtomicUsize = AtomicUsize::new(0);

fn init_wg_nohand(r: &mut Registrar) {
    r.register_player_layer("rmc_test_a:nohand", |g, ctx| {
        WG_NOHAND.fetch_add(1, Ordering::SeqCst);
        g.block(world::STONE, Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)), ctx.light);
    });
}

/// client-render-extensions / 世界画图接口 / 层里画的不带手的标记
#[test]
fn world_graphics_layer_not_hand() {
    // 整块的方块借物品模型画，没有 jar 时要先装测试用的物品模型（只能在子进程里装）
    in_child(concat!(module_path!(), "::world_graphics_layer_not_hand"), || {
        install_item_visuals();
        let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_wg_nohand });
        let p = player();
        let inv = Inventory::default();
        let cp = ClientPlayer::new(&p, &inv);
        let before = third_frame(&p, &ModRender::none());
        let after = third_frame(&p, &ModRender { content: RenderContent::of(&h), player: &cp, layers: true });
        assert_eq!(WG_NOHAND.load(Ordering::SeqCst), 1, "层应被调用一次");
        let ex = extra(&before, &after);
        assert!(ex.len() >= 24, "层应画出石头方块的顶点（至少 6 个面），实际多了 {} 个", ex.len());
        for w in &ex {
            assert_eq!(w[17], 0, "层里画的方块不应带\"手\"的标记，顶点 {:?} 带了", pos_of(w));
        }
    });
}

/// 画实体用的摆放矩阵 M。
fn sheep_pose() -> Mat4 {
    Mat4::from_scale_rotation_translation(Vec3::ONE, Quat::from_rotation_y(0.7), Vec3::new(1.0, -0.5, 2.0))
}

/// 从世界外面造的羊。
fn sheep() -> sim::mob::Mob {
    let mut m = sim::mob::Mob::default();
    m.kind = sim::mob::Kind::Sheep;
    m.id = 424_242;
    m
}

static WG_ENTITY: AtomicUsize = AtomicUsize::new(0);

fn init_wg_entity(r: &mut Registrar) {
    r.register_player_layer("rmc_test_a:sheep", |g, _ctx| {
        WG_ENTITY.fetch_add(1, Ordering::SeqCst);
        g.entity(&sheep(), sheep_pose());
    });
}

/// client-render-extensions / 世界画图接口 / 画实体
#[test]
fn world_graphics_entity() {
    let c = controller(hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_wg_entity }), CameraType::ThirdBack);
    let mobs_before = c.game.mobs.list.len();
    let v = controller_frame(&c, BEHIND);
    assert_eq!(WG_ENTITY.load(Ordering::SeqCst), 1, "层应被调用一次");
    let sheep: Vec<_> = v.beasts.iter().filter(|(m, _)| m.kind == sim::mob::Kind::Sheep && m.id == 424_242).collect();
    assert_eq!(sheep.len(), 1, "这一帧要画的动物里应多一只（层画的）羊，实际 {} 只", sheep.len());
    assert_mat_close(sheep[0].1, sheep_pose(), "羊的摆放矩阵应是 M");
    assert_eq!(c.game.mobs.list.len(), mobs_before, "世界里的动物数不应变");
}

// ---------------- 玩家模型的层 ----------------

static LAYER_THIRD: AtomicUsize = AtomicUsize::new(0);

fn init_layer_third(r: &mut Registrar) {
    r.register_player_layer("rmc_test_a:mark", |_g, _ctx| {
        LAYER_THIRD.fetch_add(1, Ordering::SeqCst);
    });
}

/// client-render-extensions / 玩家模型的层 / 第三人称调用一次
#[test]
fn layer_called_once_third_person() {
    let c = controller(hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_layer_third }), CameraType::ThirdBack);
    assert_eq!(c.game.player.mode, GameMode::Survival);
    controller_frame(&c, BEHIND);
    assert_eq!(LAYER_THIRD.load(Ordering::SeqCst), 1, "生存模式第三人称画一帧，层应被调用 1 次");
}

static LAYER_FIRST: AtomicUsize = AtomicUsize::new(0);

fn init_layer_first(r: &mut Registrar) {
    r.register_player_layer("rmc_test_a:mark", |_g, _ctx| {
        LAYER_FIRST.fetch_add(1, Ordering::SeqCst);
    });
}

/// client-render-extensions / 玩家模型的层 / 第一人称不调用
#[test]
fn layer_not_called_first_person() {
    let mut c = controller(hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_layer_first }), CameraType::ThirdBack);
    controller_frame(&c, BEHIND);
    assert_eq!(LAYER_FIRST.load(Ordering::SeqCst), 1, "第三人称时层应被调用（对照：层确实接上了）");
    LAYER_FIRST.store(0, Ordering::SeqCst);
    c.camera_type = CameraType::FirstPerson;
    controller_frame(&c, EYE);
    assert_eq!(LAYER_FIRST.load(Ordering::SeqCst), 0, "第一人称时层应被调用 0 次");
}

static LAYER_SPEC: AtomicUsize = AtomicUsize::new(0);

fn init_layer_spec(r: &mut Registrar) {
    r.register_player_layer("rmc_test_a:mark", |_g, _ctx| {
        LAYER_SPEC.fetch_add(1, Ordering::SeqCst);
    });
}

/// client-render-extensions / 玩家模型的层 / 旁观模式不调用
#[test]
fn layer_not_called_spectator() {
    let mut c = controller(hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_layer_spec }), CameraType::ThirdBack);
    controller_frame(&c, BEHIND);
    assert_eq!(LAYER_SPEC.load(Ordering::SeqCst), 1, "生存模式第三人称时层应被调用（对照：层确实接上了）");
    LAYER_SPEC.store(0, Ordering::SeqCst);
    c.game.player.set_mode(GameMode::Spectator);
    assert_eq!(c.game.player.mode, GameMode::Spectator);
    controller_frame(&c, BEHIND);
    assert_eq!(LAYER_SPEC.load(Ordering::SeqCst), 0, "旁观模式、第三人称时层应被调用 0 次");
}

// ---------------- 玩家模型姿势的后处理 ----------------

fn init_anim_set(r: &mut Registrar) {
    r.on_humanoid_setup_anim(|m, _s| m.right_arm.x_rot = -1.0);
}

/// client-render-extensions / 玩家模型姿势的后处理 / 改右臂
#[test]
fn setup_anim_sets_right_arm() {
    let p = player();
    let plain = player_model::pose(&p, 1.0, 0.0, false, false, &ModRender::none()).humanoid();
    assert_ne!(plain.right_arm.x_rot, -1.0, "对照：没有处理器时右臂的 x_rot 不是 -1.0");
    let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_anim_set });
    let inv = Inventory::default();
    let cp = ClientPlayer::new(&p, &inv);
    let got = player_model::pose(&p, 1.0, 0.0, false, false, &ModRender { content: RenderContent::of(&h), player: &cp, layers: false }).humanoid();
    assert_eq!(got.right_arm.x_rot, -1.0, "右臂的 x_rot 应是 -1.0");
    let mut want = plain;
    want.right_arm.x_rot = -1.0;
    assert_eq!(got, want, "除了右臂的 x_rot，其余部位应和没有处理器时一样");
}

fn init_anim_order(r: &mut Registrar) {
    r.on_humanoid_setup_anim(|m, _s| m.right_arm.x_rot = -1.0);
    r.on_humanoid_setup_anim(|m, _s| m.right_arm.x_rot += 0.5);
}

/// client-render-extensions / 玩家模型姿势的后处理 / 处理器的先后
#[test]
fn setup_anim_in_order() {
    let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_anim_order });
    let p = player();
    let inv = Inventory::default();
    let cp = ClientPlayer::new(&p, &inv);
    let got = player_model::pose(&p, 1.0, 0.0, false, false, &ModRender { content: RenderContent::of(&h), player: &cp, layers: false }).humanoid();
    assert_eq!(got.right_arm.x_rot, -0.5, "先设 -1.0 再加 0.5，右臂的 x_rot 应是 -0.5");
}

/// 游戏模组列表里的 InControl（client 只经 `modlist` 依赖它）。
fn incontrol() -> &'static ModDef {
    let mods = modlist::selected(Some(&["incontrol"])).unwrap_or_else(|e| panic!("模组列表里应有 incontrol：{e}"));
    assert_eq!(mods.len(), 1, "应只选中 incontrol");
    mods[0]
}

/// client-render-extensions / 玩家模型姿势的后处理 / 没有处理器时不变
///
/// 按对照数据 README 的条件造走路、潜行、游泳（加上站着）的玩家，模组列表只有 incontrol，和改动前的姿势逐字节比。
#[test]
fn setup_anim_none_unchanged() {
    in_child(concat!(module_path!(), "::setup_anim_none_unchanged"), || {
        install_item_visuals();
        let rules = modtest::RulesDir::new();
        let h = build(&[incontrol()], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("只有 incontrol 时应能启动：{e}"));
        assert!(!RenderContent::of(&h).has_setup_anim(), "incontrol 不该注册姿势处理器");
        let inv = Inventory::default();

        let stand = player();
        let mut walk = player();
        walk.walk = WalkAnimation { speed_old: 0.8704, speed: 0.92224, position: 3.61664 };
        walk.tick_count = 5;
        let mut crouch = player();
        crouch.pose = BodyPose::Crouching;
        let mut swim = player();
        swim.pose = BodyPose::Crawling;
        swim.swim_amount = 1.0;
        swim.swim_amount_o = 1.0;
        swim.swimming = true;

        let cases: [(&str, &Player, &[u8]); 4] = [
            ("站着", &stand, include_bytes!("../tests/data/render-baseline/pose_stand.bin")),
            ("走路", &walk, include_bytes!("../tests/data/render-baseline/pose_walk5.bin")),
            ("潜行", &crouch, include_bytes!("../tests/data/render-baseline/pose_crouch.bin")),
            ("游泳", &swim, include_bytes!("../tests/data/render-baseline/pose_swim.bin")),
        ];
        for (name, p, want) in cases {
            assert_eq!(want.len(), 144, "{name}：对照文件应是 144 字节");
            let cp = ClientPlayer::new(p, &inv);
            let got = player_model::pose(p, 1.0, 0.0, false, false, &ModRender { content: RenderContent::of(&h), player: &cp, layers: true }).humanoid();
            assert!(pose_bytes(&got) == want, "{name}：姿势应和改动前逐个一样，实际 {got:?}");
        }
        // 四种姿势互不相同，确认对照数据真的区分得出这几种情况
        assert!(cases.iter().enumerate().all(|(i, a)| cases.iter().skip(i + 1).all(|b| a.2 != b.2)), "四份对照姿势应互不相同");
    });
}

static ANIM_DRAW: AtomicUsize = AtomicUsize::new(0);

fn init_anim_draw(r: &mut Registrar) {
    r.on_humanoid_setup_anim(|m, _s| {
        ANIM_DRAW.fetch_add(1, Ordering::SeqCst);
        m.right_arm.x_rot = -1.0;
    });
}

/// client-render-extensions / 玩家模型姿势的后处理 / 画出来的手臂跟着改
///
/// 期望怎么来（不依赖实现内部）：原版 `ModelPart` 的转角按 Z、Y、X 的顺序乘，`x_rot` 在最里面，
/// 所以只改 `x_rot` 时，用新姿势画出来的右臂 = 改动前画出来的右臂绕右臂自己的 x 轴（过肩膀的支点）刚体转过 `-1.0 - x0`。
/// 按 README 的条件画一帧第三人称，和 `third_person.bin` 比：
/// 1. 顶点数一样；变了的顶点（右臂和袖子）至少一个长方体；其余顶点逐字节一样；
/// 2. 变了的顶点和改动前的对应顶点之间是一个刚体转动（每个顶点误差 1e-3 以内）；
/// 3. 转角是 |-1.0 - x0|（误差 1e-3），x0 是同样条件下没有处理器时的右臂 x_rot；转轴是世界的 x 方向
///    （玩家朝向 0，右臂的 x 轴就是世界 x 轴，只差站立时手臂的 z_rot 摆动，允许 0.2 的偏差）。
#[test]
fn setup_anim_drawn_arm_follows() {
    in_child(concat!(module_path!(), "::setup_anim_drawn_arm_follows"), || {
        install_item_visuals();
        let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_anim_draw });
        let p = player();
        let inv = Inventory::default();
        let cp = ClientPlayer::new(&p, &inv);
        let x0 = player_model::pose(&p, 1.0, 0.0, false, true, &ModRender::none()).humanoid().right_arm.x_rot;
        let delta = (-1.0 - x0).abs();
        assert!(delta > 0.1, "对照：改动前右臂的 x_rot（{x0}）应和 -1.0 差得开");

        let (mut ws, wg) = parse_verts(include_bytes!("../tests/data/render-baseline/third_person.bin"));
        assert!(!ws.is_empty(), "对照数据里应有玩家模型的顶点");
        // 对照数据是皮肤还是单独一张 64×64 的时候存的。现在所有皮肤挤在一张大图里（account-client 的 design.md D3），
        // 默认皮肤在左上角，所以只有皮肤顶点的 uv 要按比例缩到大图上。比例是 2 的幂，乘了没有舍入，照样逐位比
        for w in ws.iter_mut().filter(|w| w[14] == 0) {
            for uv in &mut w[3..5] {
                *uv = (f32::from_bits(*uv) * (64.0 / gfx::SKIN_SHEET as f32)).to_bits();
            }
        }
        let v = third_frame(&p, &ModRender { content: RenderContent::of(&h), player: &cp, layers: true });
        assert!(ANIM_DRAW.load(Ordering::SeqCst) >= 1, "画玩家模型时应调到姿势处理器");
        assert_eq!(v.solid.len(), ws.len(), "solid 的顶点数应和改动前一样");
        assert_eq!(v.glass.len(), wg.len(), "glass 的顶点数应和改动前一样");
        let gs: Vec<_> = v.glass.iter().map(words).collect();
        assert!(gs == wg, "glass 里的顶点应和改动前一样");

        let mut old = Vec::new();
        let mut new = Vec::new();
        for (i, (a, b)) in ws.iter().zip(v.solid.iter().map(words)).enumerate() {
            if *a != b {
                // 转动只改位置和法线：贴图、颜色、光照、标记应和原来一样
                assert_eq!(a[3..5], b[3..5], "第 {i} 个顶点的 uv 不该变");
                assert_eq!(a[8..18], b[8..18], "第 {i} 个顶点的颜色、光照、标记不该变");
                old.push(pos_of(a));
                new.push(pos_of(&b));
            }
        }
        assert!(old.len() >= 24, "右臂（至少一个长方体）的顶点应变了，实际只变了 {} 个", old.len());

        // 求把改动前的右臂转到现在的刚体转动 R：挑三个张得最开的边向量解出 R，再拿所有顶点验
        let a = |i: usize| old[i] - old[0];
        let b = |i: usize| new[i] - new[0];
        let i1 = (1..old.len()).max_by(|&x, &y| a(x).length().total_cmp(&a(y).length())).unwrap();
        let i2 = (1..old.len()).max_by(|&x, &y| a(i1).cross(a(x)).length().total_cmp(&a(i1).cross(a(y)).length())).unwrap();
        let vol = |i: usize| a(i1).cross(a(i2)).dot(a(i)).abs();
        let i3 = (1..old.len()).max_by(|&x, &y| vol(x).total_cmp(&vol(y))).unwrap();
        assert!(vol(i3) > 1e-6, "右臂的顶点应张成一个立体");
        let am = Mat3::from_cols(a(i1), a(i2), a(i3));
        let bm = Mat3::from_cols(b(i1), b(i2), b(i3));
        let r = bm * am.inverse();
        assert!((r.transpose() * r).abs_diff_eq(Mat3::IDENTITY, 1e-3), "右臂前后应是刚体转动，R = {r:?}");
        assert!((r.determinant() - 1.0).abs() < 1e-3, "右臂前后应是转动不是镜像，det = {}", r.determinant());
        for i in 0..old.len() {
            let d = (r * a(i) - b(i)).length();
            assert!(d < 1e-3, "右臂第 {i} 个变了的顶点不在同一个刚体转动上（差 {d}）");
        }
        let angle = ((r.x_axis.x + r.y_axis.y + r.z_axis.z - 1.0) / 2.0).clamp(-1.0, 1.0).acos();
        assert!((angle - delta).abs() < 1e-3, "右臂应转过 |-1.0 - x0| = {delta}，实际转了 {angle}");
        let axis = Vec3::new(r.y_axis.z - r.z_axis.y, r.z_axis.x - r.x_axis.z, r.x_axis.y - r.y_axis.x).normalize();
        assert!(axis.x.abs() > 0.8, "右臂应绕自己的 x 轴（世界 x 方向）转，实际转轴 {axis:?}");
    });
}

// ---------------- 渲染时能读的玩家状态 ----------------

static STATE_CROUCH: LazyLock<Mutex<Vec<bool>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn init_state_crouch(r: &mut Registrar) {
    r.register_player_layer("rmc_test_a:crouch", |_g, ctx| STATE_CROUCH.lock().unwrap().push(ctx.state.is_crouching));
}

/// client-render-extensions / 渲染时能读的玩家状态 / 潜行
#[test]
fn render_state_crouching() {
    let mut c = controller(hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_state_crouch }), CameraType::ThirdBack);
    c.game.player.pose = BodyPose::Crouching;
    controller_frame(&c, BEHIND);
    c.game.player.pose = BodyPose::Standing;
    controller_frame(&c, BEHIND);
    assert_eq!(*STATE_CROUCH.lock().unwrap(), [true, false], "潜行时 is_crouching 应是真，站直以后是假");
}

static STATE_ATTACH: LazyLock<Mutex<Vec<Option<u32>>>> = LazyLock::new(|| Mutex::new(Vec::new()));

fn init_state_attach(r: &mut Registrar) {
    let key = r.attachment::<u32>("level", AttachmentType::builder(|| 0).build());
    r.register_player_layer("rmc_test_a:read", move |_g, ctx| STATE_ATTACH.lock().unwrap().push(ctx.state.player.attachments().get(key).copied()));
}

/// client-render-extensions / 渲染时能读的玩家状态 / 读到数据附件
#[test]
fn render_state_reads_attachment() {
    let h = hooks_of(&ModDef { id: "rmc_test_a", deps: &[], init: init_state_attach });
    let key = h.attachment::<u32>("rmc_test_a:level").expect("测试模组应注册了附件 rmc_test_a:level");
    let mut c = controller(h, CameraType::ThirdBack);
    c.game.player.attachments.set_data(key, 7);
    controller_frame(&c, BEHIND);
    assert_eq!(*STATE_ATTACH.lock().unwrap(), [Some(7)], "层里应读到玩家身上这个附件的值 7");
}
