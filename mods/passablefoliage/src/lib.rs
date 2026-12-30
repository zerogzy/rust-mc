//! 叶间穿行（Passable Foliage，`passablefoliage`）：树叶没有碰撞，在里面走得慢、沙沙响，摔进去被托住
//! （openspec 变更 passable-foliage-mod，`specs/passable-foliage`）。
//!
//! 照抄 Passable Foliage 9.3.2（neoforge-9.3.2，提交 b563018）snownee/passablefoliage/PassableFoliage.java 的 `onEntityCollidedWithLeaves`
//! 改动：Mixin 换成 [`modapi::Registrar::no_collision_blocks`]；标签 `passables`、`no_slowness` 的内容写在代码里；
//! 配置用原件的默认值（`PassableFoliageCommonConfig`），附魔「叶上行走」、`headHitter`、骑着的乘客没做（见变更的 debt.md）。

use modapi::{InsideCtx, ModDef, Registrar, reg};

/// 叶间穿行模组。
pub static MOD: ModDef = ModDef { id: "passablefoliage", deps: &[], init };

/// `fallDamageThreshold`、`fallDamageMultiplier`、`speedMultiplierHorizontal` 和 `Vertical`（两个一样）的默认值。
const FALL_THRESHOLD: f32 = 20.0;
const FALL_MULTIPLIER: f32 = 0.5;
const SPEED: f64 = 0.9;

/// `Block.sounds` 里破坏声、敲打声的下标。
const BREAK: usize = 0;
const HIT: usize = 3;

pub fn init(r: &mut Registrar) {
    // data/passablefoliage/tags/block/passables.json：#minecraft:leaves
    r.no_collision_blocks("minecraft:leaves", on_entity_collided_with_leaves);
}

/// `PassableFoliage.onEntityCollidedWithLeaves`。
fn on_entity_collided_with_leaves(c: &mut InsideCtx) {
    let e = &mut *c.entity;
    // 创造模式飞着的不管
    if e.is_creative_flying() {
        return;
    }
    // data/passablefoliage/tags/entity_type/no_slowness.json：蝙蝠
    if e.type_name() == "bat" {
        return;
    }
    // 先放声音，再改速度
    let b = reg().block(c.state);
    if e.fall_distance() > 3.0 {
        e.play_sound(b.sounds[BREAK], b.volume * 0.6, b.pitch * 0.65);
    } else if e.tick_count() % 6 == 0 && e.delta_movement().length_squared() > 5.0e-7 {
        e.play_sound(b.sounds[HIT], b.volume * 0.5, b.pitch * 0.45);
    }
    // 能跳出去；一刻只减一次（isSlownessHandled）
    if c.first && e.delta_movement().y <= 0.0 && !e.jumping() {
        e.set_delta_movement(e.delta_movement() * SPEED);
    }
    // 摔得太高：先按 20 格的一半算一次
    if e.fall_distance() > FALL_THRESHOLD {
        e.set_fall_distance(e.fall_distance() - FALL_THRESHOLD);
        e.cause_fall_damage(FALL_THRESHOLD, 1.0 - FALL_MULTIPLIER);
    }
    if e.fall_distance() > 1.0 {
        e.set_fall_distance(1.0);
    }
}
