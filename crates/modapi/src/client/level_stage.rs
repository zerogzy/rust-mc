//! 世界渲染阶段的事件（openspec 变更 mod-client-events，design.md D8），照 NeoForge 26.3 `RenderLevelStageEvent`。
//!
//! 最小的一版：处理器只能画线段和方框，八个阶段都在同一遍里画，被方块挡住的部分看不见。

use super::event::ClientEvent;
use glam::DVec3;

/// 阶段，先后照 `RenderLevelStageEvent` 的子类。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    AfterSky,
    AfterOpaqueBlocks,
    AfterOpaqueFeatures,
    AfterTranslucentFeatures,
    AfterTranslucentBlocks,
    AfterTranslucentParticles,
    AfterWeather,
    AfterLevel,
}

impl Stage {
    pub const ALL: [Stage; 8] = [
        Stage::AfterSky,
        Stage::AfterOpaqueBlocks,
        Stage::AfterOpaqueFeatures,
        Stage::AfterTranslucentFeatures,
        Stage::AfterTranslucentBlocks,
        Stage::AfterTranslucentParticles,
        Stage::AfterWeather,
        Stage::AfterLevel,
    ];
}

/// 一条线段，世界坐标，颜色 ARGB。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub a: DVec3,
    pub b: DVec3,
    pub color: u32,
}

/// 处理器画的线段攒在这里。
#[derive(Default, Debug)]
pub struct LevelLines(Vec<Line>);

impl LevelLines {
    pub fn line(&mut self, a: DVec3, b: DVec3, color: u32) {
        self.0.push(Line { a, b, color });
    }

    /// 方框的 12 条棱（照 `ShapeRenderer.renderLineBox`）。
    pub fn line_box(&mut self, min: DVec3, max: DVec3, color: u32) {
        let at = |i: usize| DVec3::new(if i & 1 == 0 { min.x } else { max.x }, if i & 2 == 0 { min.y } else { max.y }, if i & 4 == 0 { min.z } else { max.z });
        for i in 0..8 {
            for axis in [1, 2, 4] {
                if i & axis == 0 {
                    self.line(at(i), at(i | axis), color);
                }
            }
        }
    }

    pub fn lines(&self) -> &[Line] {
        &self.0
    }
}

/// 阶段事件。
pub struct RenderStage<'a> {
    pub stage: Stage,
    /// 相机的世界坐标。
    pub camera: DVec3,
    pub partial_tick: f32,
    pub lines: &'a mut LevelLines,
}

/// 订阅用的名字：`r.on_client::<RenderLevelStage>(…)`。
pub struct RenderLevelStage;
impl ClientEvent for RenderLevelStage {
    type Of<'a> = RenderStage<'a>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_has_twelve_edges() {
        let mut l = LevelLines::default();
        l.line_box(DVec3::ZERO, DVec3::new(1.0, 2.0, 3.0), 0xFFFF_0000);
        assert_eq!(l.lines().len(), 12);
        let sum: f64 = l.lines().iter().map(|e| e.a.distance(e.b)).sum();
        assert_eq!(sum, 4.0 * (1.0 + 2.0 + 3.0));
    }
}
