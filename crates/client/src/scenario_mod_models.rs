//! 场景测试：模组按帧画骨骼模型、物品当立体模型画（openspec 变更 pointblank-mod，`specs/mod-models/spec.md`）；
//! 镜头角度、鼠标快慢、拦换格子、收到就处理的消息（`specs/mod-client-frame/spec.md`、`specs/mod-payloads/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。模型用枪模组里的一把。

use crate::bones::Paint;
use crate::camera::Controller;
use crate::blockitem::Verts;
use crate::entities::emit_item;
use crate::gui::canvas::Canvas;
use crate::testkit::{Flat, with_mods};
use glam::{DVec3, IVec3, Mat4, Vec3};
use modapi::client::client_frame::{CalculatePlayerTurn, ClientFrameEvent, ComputeCameraAngles, HotbarInput, HotbarTriggered, ModifyFinalFov};
use modapi::client::event::{ClientBus, ClientEvents};
use modapi::client::geo_model::GeoModel;
use modapi::client::item_decoration::ItemDecorationRegistrar;
use modapi::client::models::{ItemRenderer, ModelCamera, ModelCanvas, ModelDraw, ModelLayer, ModelRegistrar, ModelTexture, Models, QuadVertex, RenderModels};
use modapi::client::render::{ItemDisplayContext, Light};
use modapi::payload::{HandlerThread, RegisterPayloads, byte_buf_codecs::VAR_INT};
use modapi::{Cmd, Env, Hooks, ItemProps, ModDef, Payload, Prio, Stack, build};
use sim::Blocks;
use sim::player::GameMode;
use std::cell::{Cell, RefCell};
use std::sync::Arc;
use world::{AIR, STONE};

const MODEL: [&str; 2] = ["pointblank:geo/ak47.json", "pointblank:textures/item/ak47.png"];

fn hooks(m: &'static ModDef) -> Arc<Hooks> {
    Arc::new(build(&[m], &Env::default()).unwrap_or_else(|e| panic!("测试模组应通过启动检查：{e}")))
}

/// 这个模组每帧都画一遍以后画板上有什么。
fn painted(hooks: &Hooks) -> Paint {
    let mut paint = Paint::default();
    let c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    let me = crate::modclient::ClientPlayer::new(&c.game.player, &c.game.inv);
    let camera = ModelCamera { pos: DVec3::ZERO, view: Mat4::IDENTITY, clip: Mat4::IDENTITY, fov: 1.0, aspect: 1.0, light: [1.0, 0.0] };
    let mut ev = Models {
        player: &me,
        partial_tick: 0.0,
        camera,
        first_person: true,
        hands: None,
        body_seen: true,
        shadows: true,
        hand_fov: 1.0,
        gui: [320.0, 180.0],
        light_at: &|_| [1.0, 0.0],
        canvas: &mut paint,
    };
    ClientBus::of(hooks).fire::<RenderModels>(&mut ev);
    paint
}

const LAYERS: [(ModelLayer, f32); 3] = [(ModelLayer::World, 1.0), (ModelLayer::Hands, 2.0), (ModelLayer::Shadow, 3.0)];

static DRAWS: ModDef = ModDef {
    id: "rmc_test_draws",
    deps: &[],
    init: |r| {
        let model = GeoModel::new(MODEL[0], None, MODEL[1]);
        r.on_client::<RenderModels>(Prio::Normal, move |m| {
            let n = model.data().expect("前提：读得到模型").model.bones.len();
            for (layer, x) in LAYERS {
                let bones: Vec<Mat4> = (0..n).map(|i| Mat4::from_translation(Vec3::new(x, i as f32, 0.0))).collect();
                let root = Mat4::from_translation(Vec3::Z * x);
                m.canvas.model(&ModelDraw { layer, model: &model, texture: ModelTexture::Own, root, bones: &bones, shown: &vec![true; n], light: [0.5, 0.25], tint: [1.0, 1.0, 1.0, 0.0], glow: false });
            }
            let corner = |x: f32| QuadVertex { pos: [x, 0.0, 0.0, 1.0], uv: [0.0; 4], color: [1.0; 4], flags: 0 };
            m.canvas.quads(ModelTexture::White, None, true, &[0.0, 1.0, 2.0, 3.0].map(corner));
        });
    },
};
static IDLE: ModDef = ModDef { id: "rmc_test_idle", deps: &[], init: |_| {} };

// mod-models / 模组按帧画骨骼模型 / 画在三层；没人登记
#[test]
fn 画在三层() {
    with_mods(concat!(module_path!(), "::画在三层"), &[&IDLE], || {
        let mut jars = modjar::Jars::empty();
        jars.add_bundled("pointblank", ::pointblank::RESOURCES);
        modjar::install(jars).expect("装得上");
        let f = painted(&hooks(&DRAWS)).f;
        assert_eq!([f.world.len(), f.hands.len(), f.casters.len(), f.panel.len()], [1, 1, 1, 0]);
        // 平移在每一行的最后一个数
        for (d, (layer, x)) in [&f.world[0], &f.hands[0], &f.casters[0]].into_iter().zip(LAYERS) {
            let i = &f.instances[d.instance as usize];
            let bone = f.bones[i.info[0] as usize + 1];
            assert_eq!((i.root[2][3], bone[0][3], bone[1][3], i.light), (x, x, 1.0, [0.5, 0.25]), "{layer:?} 的矩阵是给的那些");
        }
        assert_eq!((f.fx.len(), f.fx[0].add, f.fx[0].quads, f.fx_vertices[3].pos), (1, true, 1, [3.0, 0.0, 0.0, 1.0]));

        let idle = hooks(&IDLE);
        assert!(!ClientBus::of(&idle).has::<RenderModels>(), "没人登记就不发");
        let f = painted(&idle).f;
        assert!(f.instances.is_empty() && f.fx.is_empty());
    });
}

type Drawn = (ModelLayer, u32, Mat4, Light);

thread_local! {
    static DRAWN: RefCell<Vec<Drawn>> = const { RefCell::new(Vec::new()) };
    static ASKED: RefCell<Vec<ItemDisplayContext>> = const { RefCell::new(Vec::new()) };
}

struct Solid;
impl ItemRenderer for Solid {
    fn transform(&self, _: &Stack, display: ItemDisplayContext) -> Mat4 {
        ASKED.with_borrow_mut(|a| a.push(display));
        Mat4::from_scale(Vec3::splat(0.5))
    }
    fn render(&self, _: &mut dyn ModelCanvas, layer: ModelLayer, s: &Stack, pose: &Mat4, light: Light) {
        DRAWN.with_borrow_mut(|d| d.push((layer, s.id as u32, *pose, light)));
    }
}

static STATUE: ModDef = ModDef {
    id: "rmc_test_statue",
    deps: &[],
    init: |r| {
        let id = r.item("statue", ItemProps::of()).item;
        r.register_item_renderer(id, Arc::new(Solid));
        r.item("plain", ItemProps::of());
    },
};

// mod-models / 物品当立体模型画 / 掉在地上
#[test]
fn 掉在地上() {
    with_mods(concat!(module_path!(), "::掉在地上"), &[&STATUE], || {
        crate::testkit::install_item_visuals();
        let own = |n: &str| Stack::named(&format!("rmc_test_statue:{n}"), 1).expect("登记过");
        let at = Mat4::from_translation(Vec3::new(4.0, 5.0, 6.0));
        let mut out = Verts::default();
        emit_item(&mut out, own("statue"), at, 0.0, 0.0, [0.75, 0.5]);
        emit_item(&mut out, own("plain"), at, 0.0, 0.0, [0.75, 0.5]);
        assert_eq!(ASKED.take(), [ItemDisplayContext::Ground], "只问登记过的那件，说的是地上");
        assert_eq!(out.solids.len(), 1, "没登记的照旧");
        let mut paint = Paint::default();
        crate::modmodels::solid(&mut paint, ModelLayer::World, &out.solids[0]);
        let drawn = DRAWN.take();
        let [(layer, id, pose, light)] = drawn[..] else { panic!("应画一次：{drawn:?}") };
        assert_eq!((layer, id, light), (ModelLayer::World, own("statue").id as u32, [0.75, 0.5]));
        assert_eq!((pose.x_axis.x, pose.w_axis.x, pose.w_axis.z), (0.5, 4.0, 6.0), "先摆放再挪到那里");
    });
}

fn rig(m: &'static ModDef) -> (Controller, Flat, crate::fx::Fx) {
    let mut c = Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    c.game.lv.hooks = hooks(m);
    c.game.player.flying = false;
    (c, Flat::default(), crate::fx::Fx::new(crate::sound::Sounds::without_device(None)))
}

static TILTS: ModDef = ModDef {
    id: "rmc_test_tilts",
    deps: &[],
    init: |r| {
        r.on_client::<ComputeCameraAngles>(Prio::Normal, |c| c.roll += 10.0);
        r.on_client::<CalculatePlayerTurn>(Prio::Normal, |t| t.mouse_sensitivity *= 0.5);
    },
};

// mod-client-frame / 算镜头角度的事件 / 歪头
#[test]
fn 歪头() {
    let look = |m: &'static ModDef| {
        let (mut c, mut w, mut fx) = rig(m);
        c.frame(0.05, &mut w, &mut fx);
        let up = c.camera(&w).1.view.inverse().transform_vector3(Vec3::Y);
        let yaw = c.game.player.y_rot;
        let mut turned = |dx: f64| {
            let from = c.game.player.y_rot;
            c.mouse(dx, 0.0);
            c.frame(0.05, &mut w, &mut fx);
            c.game.player.y_rot - from
        };
        (up, yaw, turned(40.0))
    };
    let (up, yaw, turned) = look(&IDLE);
    let (tilted, same, less) = look(&TILTS);
    assert!((up.angle_between(tilted).to_degrees() - 10.0).abs() < 1e-2, "画面应歪 10 度：{up} {tilted}");
    assert_eq!(yaw, same, "玩家的朝向不变");
    assert!(turned != 0.0 && less.abs() < turned.abs() * 0.75 && less * turned > 0.0, "同样的鼠标移动转得少些：{turned} {less}");
}

static MARKS: ModDef = ModDef {
    id: "rmc_test_marks",
    deps: &[],
    init: |r| {
        let stone = Stack::named("stone", 1).expect("前提：有石头").id;
        r.register_item_decoration(stone, |g, s, x, y| g.fill(x, y, x + 3, y + 5, 0xFF00_0000 | s.count as u32));
        r.on_client::<ModifyFinalFov>(Prio::Normal, |f| f.fov *= if f.first_person { 0.25 } else { 1.0 });
    },
};

// mod-client-frame / 物品图标上能多画一层 / 角标
#[test]
fn 角标() {
    let quads = |m: &'static ModDef, item: &str| {
        let mut g = crate::gui::Gui::new(None, None, "en_us");
        g.size = (427.0, 240.0);
        g.mod_hooks = Some(hooks(m));
        let mut cv = Canvas::new(1.0, g.atlas.white);
        g.item(&mut cv, Stack::named(item, 1).unwrap(), 20.0, 30.0, 0.0);
        let at = |q: &[gfx::GuiVertex]| q.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |r, v| [r[0].min(v.pos[0]), r[1].min(v.pos[1]), r[2].max(v.pos[0]), r[3].max(v.pos[1])]);
        cv.verts.chunks(6).map(at).filter(|r| *r == [20.0, 30.0, 23.0, 35.0]).count()
    };
    assert_eq!([quads(&MARKS, "stone"), quads(&MARKS, "dirt"), quads(&IDLE, "stone")], [1, 0, 0], "只画在登记过的物品上");
}

// mod-client-frame / 世界里每帧能做的事 / 最终的视野
#[test]
fn 最终的视野() {
    let fov = |m: &'static ModDef, third: bool| {
        let (mut c, mut w, mut fx) = rig(m);
        if third {
            c.camera_type = crate::camera::CameraType::ThirdBack;
        }
        c.frame(0.05, &mut w, &mut fx);
        c.camera(&w).1.fov_y
    };
    let plain = fov(&IDLE, false);
    assert!((fov(&MARKS, false) - plain * 0.25).abs() < 1e-5, "第一人称缩到四分之一");
    assert_eq!(fov(&MARKS, true), plain, "第三人称模组没改");
}

thread_local! {
    static GO: Cell<Option<usize>> = const { Cell::new(None) };
    static NOTED: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
    static SEND: Cell<bool> = const { Cell::new(false) };
}

static LATER: ModDef = ModDef {
    id: "rmc_test_later",
    deps: &[],
    init: |r| {
        r.on_client::<HotbarTriggered>(Prio::Normal, |h| {
            if h.input == HotbarInput::Slot(2) {
                h.cancel();
            }
        });
        r.on_client::<ClientFrameEvent>(Prio::Normal, |f| {
            if let Some(n) = GO.take() {
                f.level.select_slot(n);
            }
        });
    },
};

// mod-client-frame / 换快捷栏格子可以拦 / 收好再换
#[test]
fn 收好再换() {
    let (mut c, mut w, mut fx) = rig(&LATER);
    assert!(!c.hotbar_taken(HotbarInput::Slot(1)), "没拦的引擎照常换");
    assert!(c.hotbar_taken(HotbarInput::Slot(2)));
    for _ in 0..3 {
        c.frame(0.05, &mut w, &mut fx);
        assert_eq!(c.game.inv.selected, 0, "还没换");
    }
    GO.set(Some(2));
    c.frame(0.05, &mut w, &mut fx);
    assert_eq!(c.game.inv.selected, 2);
}

const AT: IVec3 = IVec3::new(0, 63, 3);

static AT_ONCE: ModDef = ModDef {
    id: "rmc_test_at_once",
    deps: &[],
    init: |r| {
        let note = r.payloads("1").play_to_client("note", VAR_INT, |v| NOTED.with_borrow_mut(|n| n.push(v)));
        let act = |name: &str, note: Payload<i32>, r: &mut modapi::Registrar, at_once: bool| {
            let r = r.payloads("1");
            let mut r = if at_once { r.executes_on(HandlerThread::Network) } else { r };
            r.play_to_server(name, VAR_INT, move |v: i32, _, ctx| {
                let note = note.clone();
                ctx.cmd(Cmd::edit(move |cx| {
                    cx.edits.set(AT + IVec3::X * v, AIR);
                    note.reply(v);
                }));
            })
        };
        let now = act("now", note.clone(), r, true);
        let wait = act("wait", note, r, false);
        r.on_client::<ClientFrameEvent>(Prio::Normal, move |f| {
            if SEND.take() {
                wait.send_to_server(1);
                now.send_to_server(2);
                f.level.send_now();
            }
        });
    },
};

// mod-payloads / 收到就处理的消息 / 两刻之间
#[test]
fn 两刻之间() {
    let (mut c, mut w, mut fx) = rig(&AT_ONCE);
    c.frame(0.05, &mut w, &mut fx);
    let ticks = c.game.ticks;
    let there = |w: &Flat, x: i32| w.block(AT.x + x, AT.y, AT.z);
    assert_eq!((there(&w, 1), there(&w, 2)), (STONE, STONE), "前提：两格都是石头");
    SEND.set(true);
    c.frame(0.001, &mut w, &mut fx);
    assert_eq!(c.game.ticks, ticks, "前提：没有走刻");
    assert_eq!((there(&w, 2), NOTED.take()), (AIR, vec![2]), "收到就处理的当场办完，回的也到了");
    assert_eq!(there(&w, 1), STONE, "没这么登记的等下一刻");
    c.frame(0.05, &mut w, &mut fx);
    assert_eq!((c.game.ticks, there(&w, 1), NOTED.take()), (ticks + 1, AIR, vec![1]));
}
