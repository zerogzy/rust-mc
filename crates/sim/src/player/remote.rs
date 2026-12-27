//! 位置由客户端报来的玩家（openspec 变更 prediction-move）：`ServerGamePacketListenerImpl.handlePlayerPositionChange`
//! 和 `ServerPlayer.doTick` 里跟移动有关的部分。他自己那边跑 [`Player::tick`]，服务端只跑这里的。

use super::*;

/// 服务端这边他的速度平时是这个：站着被重力拉了一刻（原版 `ServerPlayer` 的 `deltaMovement` 差不多就是它）。
pub const REST: DVec3 = DVec3::new(0.0, -0.0784, 0.0);

/// 走不通的横向差多少才算（`movedDist > 0.0625`，距离的平方）。
const WRONG: f64 = 0.0625;

/// 重力是 `gravity` 的东西许可浮多少刻。
pub fn most_floating(gravity: f64) -> u32 {
    if gravity < 1.0e-5 { u32::MAX } else { (80.0 * (0.08 / gravity).max(1.0)).ceil() as u32 }
}

impl Player {
    /// 一刻。`walk` 把这一刻报来的几步走完（[`Player::moved_to`]），别的照 [`Player::tick`]。
    pub fn remote_tick<W: Blocks>(&mut self, w: &W, keys: Keys, walk: impl FnOnce(&mut Self)) {
        self.riding = false;
        self.pk.pinned = false;
        self.old_pos = self.pos;
        self.walk_dist_o = self.walk_dist;
        self.move_cloak();
        (self.y_body_rot_o, self.y_head_rot_o) = (self.y_body_rot, self.y_head_rot);
        self.tick_count += 1;
        self.landed = None;
        self.keys = keys;
        self.pk.forced_crawl = keys.crawl;
        if self.no_physics() {
            self.on_ground = false;
        }
        self.update_fluids(w);
        self.swim_amount_o = self.swim_amount;
        self.swim_amount = if self.pose == Pose::Crawling { (self.swim_amount + 0.09).min(1.0) } else { (self.swim_amount - 0.09).max(0.0) };
        self.crouching = !self.flying && !self.swimming && self.can_fit(w, Pose::Crouching) && (keys.shift || !self.can_fit(w, Pose::Standing));
        if self.flying && !self.may_fly() {
            self.flying = false;
        }
        if self.gliding > 0 {
            if self.flying || !self.can_glide() { self.gliding = 0 } else { self.gliding += 1 }
        }

        walk(self);

        if !self.no_physics() {
            // 站着不动的人不报位置，火、仙人掌、灶面照样每刻碰
            self.step_on_stove(w);
            if !self.flying {
                if self.stuck_in(w).is_some() {
                    self.fall_distance = 0.0;
                }
                let b = self.bbox();
                crate::entity_inside::run(w, &b, &mut crate::entity_inside::PlayerInside { p: self, w });
            }
        }
        let d = self.pos - self.old_pos;
        let flat = d.x.hypot(d.z) as f32;
        self.walk_dist += flat * 0.6;
        self.walk.update((flat * 4.0).min(1.0), 0.4);
        let mut body = self.y_body_rot;
        if flat * flat > 0.002_500_000_2 {
            let dir = (d.z.atan2(d.x) as f32).to_degrees() - 90.0;
            let diff = (wrap_degrees(self.y_rot) - dir).abs();
            body = if 95.0 < diff && diff < 265.0 { dir - 180.0 } else { dir };
        }
        self.tick_head_turn(body);
        self.y_head_rot = self.y_rot;
        self.update_pose(w);
        self.move_wings();
        self.smooth_view();
        // 水流推人也由客户端算
        self.delta = REST;
    }

    /// 不许飞却没有东西托着（`clientIsFloating`）。往下掉的也算：原版判断之前 `yDist` 总是清成 0。
    pub fn floats<W: Blocks>(&self, w: &W) -> bool {
        !self.no_physics() && !self.may_fly() && self.gliding == 0 && collide::only_air_around(w, &self.bbox())
    }

    /// 浮多少刻就踢（`getMaximumFlyingTicks`）。
    pub fn most_floating(&self) -> u32 {
        most_floating(self.pull())
    }

    /// 他张开了鞘翅（`ServerPlayer.tryToStartFallFlying`）。
    pub fn start_gliding(&mut self) {
        if self.gliding == 0 && !self.flying && !self.wet() && self.can_glide() {
            self.gliding = 1;
        }
    }

    /// 他说走到了 `to`。走得通就到那里，返回 true；穿了墙就留在原地，返回 false。
    pub fn moved_to<W: Blocks>(&mut self, w: &W, to: DVec3, on_ground: bool, horizontal_collision: bool) -> bool {
        let d = to - self.pos;
        if !self.no_physics() {
            let old = self.bbox();
            let wanted = if self.gliding > 0 { d } else { self.maybe_back_off_from_edge(w, d) };
            let off = d - self.collide(w, wanted);
            // 竖直的差原版也不算
            let wrong = off.x * off.x + off.z * off.z > WRONG && self.mode == GameMode::Survival;
            // 本来就卡在方块里的，让他出来；没卡着的，不许挤进新的方块
            if wrong && collide::no_collision(w, &old, self.ctx()) || self.enters_block(w, &old, d) {
                return false;
            }
        }
        // 跳起来费体力、蹦床响，速度不要
        if self.on_ground && !on_ground && d.y > 0.0 {
            let v = self.delta;
            self.jump_from_ground(w);
            self.delta = v;
        }
        self.pos = to;
        self.horizontal_collision = horizontal_collision;
        if self.no_physics() {
            return true;
        }
        self.on_ground = on_ground;
        self.support = if on_ground { self.find_support(w) } else { None };
        let soft = self.flying || self.on_climbable(w) || self.wet() || self.vitals.has(crate::vitals::Effect::SlowFalling);
        if d.y > 0.0 || soft {
            self.fall_distance = 0.0;
        } else {
            self.fall_distance -= d.y;
        }
        if on_ground {
            if self.fall_distance > 0.0 {
                self.land(w);
            }
            self.fall_distance = 0.0;
        } else if self.gliding > 0 && d.y > -0.5 {
            self.fall_distance = self.fall_distance.min(1.0);
        }
        true
    }

    /// `isEntityCollidingWithAnythingNew`：挪过去会碰到原来没碰着的方块。
    fn enters_block<W: Blocks>(&self, w: &W, old: &Aabb, d: DVec3) -> bool {
        let mut hit = Vec::new();
        collide::collect(w, &old.offset(d).deflate(1.0e-5), self.ctx(), &mut hit);
        let old = old.deflate(1.0e-5);
        hit.iter().any(|b| !b.intersects(&old))
    }
}
