//! 场景测试：世界渲染阶段的事件（openspec 变更 mod-client-events，`specs/mod-client-events/spec.md`「世界渲染阶段的事件」）。
//!
//! “画一帧”是搭这一帧要画的东西时走的两步：[`collect`] 发事件、攒线段，[`emit`] 变成面片。没有窗口和显卡。

use crate::stagelines::{collect, emit};
use gfx::entity::EntityVertex;
use glam::{DVec3, Vec3};
use modapi::Prio;
use modapi::client::event::{ClientBus, ClientEvents, ClientTickPre};
use modapi::client::level_stage::{RenderLevelStage, RenderStage, Stage};
use std::sync::Mutex;

/// 相机的位置：在方框外面，不和任何一条棱在一条直线上。
const CAMERA: DVec3 = DVec3::new(0.3, 65.7, -2.6);
/// 离相机 1 格远的地方一个像素的宽度（约等于 1080p、视野 70 度）。
const PER_PX: f32 = 0.0013;

/// 只装 `m`，画一帧，返回线框的面片（不透明的, 带透明的）。
fn frame(m: &modapi::ModDef) -> (Vec<EntityVertex>, Vec<EntityVertex>) {
    let hooks = modapi::build(&[m], &modapi::Env::default()).expect("测试模组应通过启动检查");
    let lines = collect(ClientBus::of(&hooks), CAMERA, 0.25);
    let (mut solid, mut glass) = (Vec::new(), Vec::new());
    emit(lines.lines(), CAMERA, PER_PX, &mut solid, &mut glass);
    (solid, glass)
}

// ---------------- 阶段的先后 ----------------

static SEEN: Mutex<Vec<(Stage, DVec3, f32)>> = Mutex::new(Vec::new());
fn record(ev: &mut RenderStage) {
    SEEN.lock().unwrap().push((ev.stage, ev.camera, ev.partial_tick));
}
fn init_order(r: &mut modapi::Registrar) {
    r.on_client::<RenderLevelStage>(Prio::Normal, record);
}
static ORDER: modapi::ModDef = modapi::ModDef { id: "rmc_test_stage_order", deps: &[], init: init_order };

/// mod-client-events / 世界渲染阶段的事件 / 阶段的先后
#[test]
fn stages_in_order() {
    frame(&ORDER);
    let seen = SEEN.lock().unwrap().clone();
    assert_eq!(
        seen.iter().map(|s| s.0).collect::<Vec<_>>(),
        [
            Stage::AfterSky,
            Stage::AfterOpaqueBlocks,
            Stage::AfterOpaqueFeatures,
            Stage::AfterTranslucentFeatures,
            Stage::AfterTranslucentBlocks,
            Stage::AfterTranslucentParticles,
            Stage::AfterWeather,
            Stage::AfterLevel,
        ],
        "八个阶段各一次"
    );
    assert!(seen.iter().all(|s| s.1 == CAMERA), "相机位置都一样：{seen:?}");
    assert!(seen.iter().all(|s| s.2 == 0.25), "一刻里的进度都是 0.25：{seen:?}");
}

// ---------------- 画一个方框 ----------------

fn draw_box(ev: &mut RenderStage) {
    if ev.stage == Stage::AfterTranslucentBlocks {
        ev.lines.line_box(DVec3::new(1.0, 64.0, 1.0), DVec3::new(2.0, 65.0, 2.0), 0xFFFF_0000);
    }
}
fn init_box(r: &mut modapi::Registrar) {
    r.on_client::<RenderLevelStage>(Prio::Normal, draw_box);
}
static BOX: modapi::ModDef = modapi::ModDef { id: "rmc_test_stage_box", deps: &[], init: init_box };

/// 一条棱的 6 个顶点 → 两端的端点（每一端两个顶点的中点），相对相机。
fn ends(quad: &[EntityVertex]) -> [Vec3; 2] {
    let mut corners: Vec<Vec3> = Vec::new();
    for v in quad {
        let p = Vec3::from(v.pos);
        if corners.iter().all(|c| c.distance(p) > 1e-6) {
            corners.push(p);
        }
    }
    assert_eq!(corners.len(), 4, "一条棱是有宽度的四边形，四个不同的角：{corners:?}");
    // 棱长 1 格，线宽不到 0.02 格，所以离第一个角最近的就是同一端的另一个
    let a = corners.remove(0);
    let near = (0..3).min_by(|&i, &j| corners[i].distance(a).total_cmp(&corners[j].distance(a))).unwrap();
    let b = corners.remove(near);
    [(a + b) / 2.0, (corners[0] + corners[1]) / 2.0]
}

/// mod-client-events / 世界渲染阶段的事件 / 画一个方框
#[test]
fn box_edges() {
    let (solid, glass) = frame(&BOX);
    assert_eq!(solid.len(), 12 * 6, "12 条棱，每条 6 个顶点");
    assert!(glass.is_empty(), "不透明的颜色不进带透明的那一份");
    assert!(solid.iter().all(|v| v.color == [1.0, 0.0, 0.0, 1.0]), "颜色是红色");

    // 方框的 8 个角，编号的第 0、1、2 位是 x、y、z 取大的那一边
    let corners: [Vec3; 8] = std::array::from_fn(|i| {
        let at = |bit: usize, min: f64| if i >> bit & 1 == 0 { min } else { min + 1.0 };
        (DVec3::new(at(0, 1.0), at(1, 64.0), at(2, 1.0)) - CAMERA).as_vec3()
    });
    let mut edges: Vec<(usize, usize)> = solid
        .chunks(6)
        .map(|quad| {
            let [a, b] = ends(quad).map(|p| corners.iter().position(|c| c.distance(p) < 1e-3).unwrap_or_else(|| panic!("端点 {p} 不在方框的角上：{corners:?}")));
            assert_eq!((a ^ b).count_ones(), 1, "一条棱的两端是相邻的角：{a}、{b}");
            (a.min(b), a.max(b))
        })
        .collect();
    edges.sort();
    edges.dedup();
    assert_eq!(edges.len(), 12, "12 条棱各不相同：{edges:?}");
}

// ---------------- 没有人订阅 ----------------

fn init_other(r: &mut modapi::Registrar) {
    r.on_client::<ClientTickPre>(Prio::Normal, |_| {});
}
static OTHER: modapi::ModDef = modapi::ModDef { id: "rmc_test_stage_none", deps: &[], init: init_other };

/// mod-client-events / 世界渲染阶段的事件 / 没有人订阅
#[test]
fn no_subscriber_draws_nothing() {
    let (solid, glass) = frame(&OTHER);
    assert_eq!((solid.len(), glass.len()), (0, 0), "线框的面片是 0 个");
}
