//! 一个玩家在别人眼里的样子（openspec 变更 player-sync）：服务端拿它和上次发的比，客户端照它和位置还原出副本。
//! 步幅、身体转向、披风、翅膀不发，由 [`Player::follow_shown`] 照位置算（`RemotePlayer`、`LivingEntity.tick`）。

use super::{GameMode, Player, Pose, wrap_degrees};
use glam::DVec3;

/// 每项的编号，也是线上的编号。
pub mod item {
    /// 姿势、标志位、模式、两只手在做什么，见 `Player::state`。
    pub const STATE: usize = 0;
    /// 受伤还要红多少刻。
    pub const HURT: usize = 1;
    /// 0 是活着，n 是死了 n − 1 刻。
    pub const DEATH: usize = 2;
    /// 张着鞘翅飞了多少刻。
    pub const GLIDE: usize = 3;
    pub const COUNT: usize = 4;
}

pub type Items = [i32; item::COUNT];

/// 一刻挪了这么远以上就当是传送，不算步幅。
const FAR: f64 = 8.0;
/// 死了以后数到几（`Vitals::death_time` 到 20 停）。
const DEATH_MAX: i32 = 21;

const FIRE: i32 = 1;
const CROUCH: i32 = 1 << 1;
const SPRINT: i32 = 1 << 2;
const SWIM: i32 = 1 << 3;
const RIDE: i32 = 1 << 4;
const HIDDEN: i32 = 1 << 5;
/// 往后每样占两位。
const POSE: i32 = 6;
const MODE: i32 = 8;
const SCOPE: i32 = 10;
const HOLD: i32 = 12;
/// 主手是左手（`Avatar.DATA_PLAYER_MAIN_HAND`）。
const LEFT: i32 = 1 << 14;

/// 两边自己往前走一刻。和真的对不上的那一刻服务端会重发。
pub fn coast(items: &mut Items) {
    items[item::HURT] = (items[item::HURT] - 1).max(0);
    if items[item::DEATH] > 0 {
        items[item::DEATH] = (items[item::DEATH] + 1).min(DEATH_MAX);
    }
    items[item::GLIDE] += (items[item::GLIDE] > 0) as i32;
}

impl Player {
    fn state(&self) -> i32 {
        let on = |b: bool, bit: i32| if b { bit } else { 0 };
        on(self.vitals.fire > 0, FIRE)
            | on(self.crouching, CROUCH)
            | on(self.sprinting, SPRINT)
            | on(self.swimming, SWIM)
            | on(self.riding, RIDE)
            | on(self.hidden, HIDDEN)
            | on(self.left_handed, LEFT)
            | (self.pose as i32) << POSE
            | (self.mode as i32) << MODE
            | (self.scoping as i32 & 3) << SCOPE
            | (self.holding as i32 & 3) << HOLD
    }

    pub fn shown(&self) -> Items {
        let v = &self.vitals;
        [self.state(), v.hurt_time, if v.dead.is_some() { v.death_time + 1 } else { 0 }, self.gliding as i32]
    }

    /// [`Player::shown`] 的反面。
    fn show(&mut self, items: &Items) {
        let s = items[item::STATE];
        let two = |at: i32| s >> at & 3;
        self.vitals.fire = (s & FIRE != 0) as i32;
        self.crouching = s & CROUCH != 0;
        self.sprinting = s & SPRINT != 0;
        self.swimming = s & SWIM != 0;
        self.riding = s & RIDE != 0;
        self.hidden = s & HIDDEN != 0;
        self.left_handed = s & LEFT != 0;
        self.pose = [Pose::Standing, Pose::Crouching, Pose::Crawling, Pose::Gliding][two(POSE) as usize];
        self.mode = match two(MODE) {
            0 => GameMode::Survival,
            1 => GameMode::Creative,
            _ => GameMode::Spectator,
        };
        (self.scoping, self.holding) = (two(SCOPE) as u8, two(HOLD) as u8);
        self.vitals.hurt_time = items[item::HURT];
        let death = items[item::DEATH];
        self.vitals.dead = (death > 0).then(String::new);
        self.vitals.death_time = (death - 1).max(0);
        self.gliding = items[item::GLIDE].max(0) as u32;
    }

    /// 副本放在这里，动作从头开始：刚出现，或者两刻之间改的。
    pub fn place(&mut self, items: &Items, pos: DVec3, [yaw, head, pitch]: [f32; 3], on_ground: bool) {
        self.show(items);
        (self.old_pos, self.pos, self.delta, self.on_ground) = (pos, pos, DVec3::ZERO, on_ground);
        (self.cloak, self.cloak_o) = (pos, pos);
        (self.y_rot, self.x_rot) = (yaw, pitch);
        (self.y_head_rot, self.y_head_rot_o) = (head, head);
        (self.y_body_rot, self.y_body_rot_o) = (yaw, yaw);
    }

    /// 副本走一刻：到收到的位置去，动作照走了多远算。次序和 `tick`、`ride` 一样。
    pub fn follow_shown(&mut self, items: &Items, pos: DVec3, [yaw, head, pitch]: [f32; 3], on_ground: bool) {
        self.walk_dist_o = self.walk_dist;
        self.bob_o = self.bob;
        // updateBob 在移动之前，用的是上一刻剩下的速度：上一刻的位移乘普通地面的摩擦
        let left = self.delta.x.hypot(self.delta.z) as f32 * (0.6 * 0.91);
        let to = if self.on_ground { left.min(0.1) } else { 0.0 };
        self.bob += (to - self.bob) * 0.4;
        self.move_cloak();
        (self.y_body_rot_o, self.y_head_rot_o) = (self.y_body_rot, self.y_head_rot);
        self.tick_count += 1;
        // 这一步用上一刻的姿势
        self.move_swim();
        self.old_pos = if pos.distance_squared(self.pos) > FAR * FAR { pos } else { self.pos };
        self.pos = pos;
        self.delta = pos - self.old_pos;
        (self.y_rot, self.x_rot, self.on_ground) = (yaw, pitch, on_ground);
        let was = self.holding;
        self.show(items);
        // 手里的东西用了几刻不发，自己数（`LivingEntity.updatingUsingItem`）
        self.held_for = if self.holding != 0 && self.holding == was { self.held_for + 1 } else { 0 };
        if self.riding {
            self.swim_amount = 0.0;
            self.walk.update(0.0, 0.4);
            self.delta = DVec3::ZERO;
            self.tick_head_turn(yaw);
        } else {
            let d = self.delta.x.hypot(self.delta.z) as f32;
            self.walk_dist += d * 0.6;
            self.walk.update((d * 4.0).min(1.0), 0.4);
            self.turn_body();
        }
        self.y_head_rot = head;
        self.move_wings();
    }

    /// LivingEntity.updateSwimAmount
    pub(super) fn move_swim(&mut self) {
        self.swim_amount_o = self.swim_amount;
        self.swim_amount = if self.pose == Pose::Crawling { (self.swim_amount + 0.09).min(1.0) } else { (self.swim_amount - 0.09).max(0.0) };
    }

    /// LivingEntity.tick：身体朝走的方向转。
    pub(super) fn turn_body(&mut self) {
        let xd = self.pos.x - self.old_pos.x;
        let zd = self.pos.z - self.old_pos.z;
        let side = (xd * xd + zd * zd) as f32;
        let mut body_target = self.y_body_rot;
        if side > 0.002_500_000_2 {
            let walk_dir = (zd.atan2(xd) as f32).to_degrees() - 90.0;
            let diff = (wrap_degrees(self.y_rot) - walk_dir).abs();
            body_target = if 95.0 < diff && diff < 265.0 { walk_dir - 180.0 } else { walk_dir };
        }
        self.tick_head_turn(body_target);
    }
}
