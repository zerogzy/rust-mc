//! 设置里管画多少东西的几项，放在静态变量里：粒子在好几处放，不一路传下去。没设过时是原版的默认值。

use crate::options::Options;
use sim::Aabb;
use std::sync::atomic::{AtomicI32, AtomicU8, AtomicU32, Ordering::Relaxed};

static PARTICLES: AtomicU8 = AtomicU8::new(0);
static WEATHER_RADIUS: AtomicI32 = AtomicI32::new(10);
/// `Entity.viewScale`，存的是 f32 的位；1.5 是渲染距离 12、实体渲染距离 100%。
static VIEW_SCALE: AtomicU32 = AtomicU32::new(1.5f32.to_bits());

pub fn apply(o: &Options) {
    PARTICLES.store(o.particles, Relaxed);
    WEATHER_RADIUS.store(o.weather_radius, Relaxed);
    VIEW_SCALE.store(view_scale(o.render_distance, o.entity_distance).to_bits(), Relaxed);
}

/// `LevelExtractor`：`Entity.setViewScale(clamp(渲染距离 / 8, 1, 2.5) × 实体渲染距离)`。
fn view_scale(render_distance: i32, scaling: f32) -> f32 {
    (render_distance as f32 / 8.0).clamp(1.0, 2.5) * scaling
}

/// `ParticleStatus`：0 全部，1 减少，2 最少。
pub fn particles() -> u8 {
    PARTICLES.load(Relaxed)
}

/// 雨雪画多远、雨点落在多远以内（格）。
pub fn weather_radius() -> i32 {
    WEATHER_RADIUS.load(Relaxed)
}

/// 没有标 `overrideLimiter` 的粒子这一个放不放（`ClientLevel.calculateParticleLevel`）：减少时三个里少一个，最少时都不放。
/// `roll` 给 0..1 的随机数。
pub fn lets(roll: impl FnOnce() -> f32) -> bool {
    match particles() {
        0 => true,
        1 => roll() * 3.0 >= 1.0,
        _ => false,
    }
}

/// 同上，一直看得见的那种（`addAlwaysVisibleParticle`）：最少时也留下十分之一当减少算。`roll` 每次给 0..1 的随机数。
pub fn lets_always(mut roll: impl FnMut() -> f32) -> bool {
    match particles() {
        0 => true,
        1 => roll() * 3.0 >= 1.0,
        _ => roll() * 10.0 < 1.0 && roll() * 3.0 >= 1.0,
    }
}

/// 三条边平均 `size` 长的实体，隔着 √`d2` 格画不画（`Entity.shouldRenderAtSqrDistance`）。
fn within(size: f64, scale: f32, d2: f64) -> bool {
    d2 < (size * 64.0 * scale as f64).powi(2)
}

/// 宽 `w`、高 `h` 的实体，隔着 √`d2` 格画不画。
pub fn sees(w: f64, h: f64, d2: f64) -> bool {
    within((w + h + w) / 3.0, f32::from_bits(VIEW_SCALE.load(Relaxed)), d2)
}

/// 同 [`sees`]，照碰撞箱。
pub fn sees_box(b: &Aabb, d2: f64) -> bool {
    let s = b.max - b.min;
    within((s.x + s.y + s.z) / 3.0, f32::from_bits(VIEW_SCALE.load(Relaxed)), d2)
}

/// 展示实体画不画，`range` 是它的 `view_range`（`Display.shouldRenderAtSqrDistance`）。
pub fn sees_display(range: f32, d2: f64) -> bool {
    within(range as f64, f32::from_bits(VIEW_SCALE.load(Relaxed)), d2)
}

#[cfg(test)]
mod tests {
    use super::*;

    // 期望的距离照 Entity.java 的式子算：牛 0.9 × 1.4，平均边长 1.0667
    #[test]
    fn view_scale_follows_both_distances() {
        assert_eq!(view_scale(12, 1.0), 1.5);
        assert_eq!([view_scale(2, 1.0), view_scale(32, 1.0)], [1.0, 2.5], "渲染距离的倍数夹在 1 到 2.5");
        assert_eq!(view_scale(12, 0.5), 0.75);
        let cow = (0.9 + 1.4 + 0.9) / 3.0;
        for (scale, far) in [(1.5, 102.4f64), (0.75, 51.2)] {
            assert!(within(cow, scale, (far - 0.1).powi(2)));
            assert!(!within(cow, scale, (far + 0.1).powi(2)));
        }
    }

    #[test]
    fn particle_levels() {
        crate::testkit::in_child(concat!(module_path!(), "::particle_levels"), || {
            let count = |level: u8| {
                apply(&Options { particles: level, ..Default::default() });
                (0..300).filter(|i| lets(|| *i as f32 / 300.0)).count()
            };
            assert_eq!([count(0), count(1), count(2)], [300, 200, 0]);
        });
    }
}
