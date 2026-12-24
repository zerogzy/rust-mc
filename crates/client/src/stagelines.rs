//! 世界渲染阶段的事件和线框（openspec 变更 mod-client-events，design.md D8）。
//!
//! 八个阶段在搭这一帧要画的东西时依次发，画的线段变成朝着相机的细长面片，和实体一起画，所以有深度遮挡。

use gfx::EntityVertex;
use glam::{DVec3, Vec3};
use modapi::client::event::ClientBus;
use modapi::client::level_stage::{LevelLines, Line, RenderLevelStage, RenderStage, Stage};

/// 线宽（屏幕像素），照原版 `Window.getAppropriateLineWidth` 在 1080p 上的 2.5。
const WIDTH: f32 = 2.5;
/// 一帧最多画几条。
const MAX: usize = 20_000;

/// 依次发八个阶段，返回攒下的线段；没有处理器时什么都不做。
pub fn collect(bus: &ClientBus, camera: DVec3, partial_tick: f32) -> LevelLines {
    let mut lines = LevelLines::default();
    if bus.has::<RenderLevelStage>() {
        for stage in Stage::ALL {
            bus.fire::<RenderLevelStage>(&mut RenderStage { stage, camera, partial_tick, lines: &mut lines });
        }
    }
    lines
}

/// 线段变成面片（一条 6 个顶点），位置相对相机；不透明的进 `solid`，带透明的进 `glass`。
/// `per_px` 是离相机 1 格远的地方一个像素有多宽（格）。
pub fn emit(lines: &[Line], camera: DVec3, per_px: f32, solid: &mut Vec<EntityVertex>, glass: &mut Vec<EntityVertex>) {
    if lines.len() > MAX {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| world::log::warn(format!("模组一帧画了 {} 条线，只画前 {MAX} 条", lines.len())));
    }
    for l in lines.iter().take(MAX) {
        let alpha = l.color >> 24;
        let (a, b) = ((l.a - camera).as_vec3(), (l.b - camera).as_vec3());
        if alpha == 0 || a == b || !a.is_finite() || !b.is_finite() {
            continue;
        }
        // 每一端往两边撑开半个线宽，方向同时垂直于线段和视线；线段正对着相机时随便取一个垂直方向
        let along = (b - a).normalize_or(Vec3::Y);
        let side = |p: Vec3| along.cross(p).normalize_or(along.any_orthonormal_vector()) * (WIDTH * 0.5 * per_px * p.length());
        let (sa, sb) = (side(a), side(b));
        let c = |s: u32| (l.color >> s & 255) as f32 / 255.0;
        let out = if alpha == 255 { &mut *solid } else { &mut *glass };
        crate::home::draw::quad(out, [a - sa, a + sa, b + sb, b - sb], [[0.0; 2]; 4], [c(16), c(8), c(0), c(24)], [1.0, 1.0], [4, 0, 2, 0]);
    }
}
