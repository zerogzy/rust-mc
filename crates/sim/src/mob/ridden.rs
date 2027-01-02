//! 被玩家骑着走的（openspec 变更 net-mounts）。联机时坐骑由骑手的客户端算：他那边每刻 [`Mobs::tick_ridden`]，
//! 服务端 [`Mobs::hold`] 住它、照报来的 [`Mobs::led_to`]。照 `ServerGamePacketListenerImpl.handleMoveVehicle`。

use super::*;

/// 走不通的横向差多少才算（距离的平方）。
const WRONG: f64 = 0.0625;

impl Kind {
    /// 骑在它背上，人的脚比它的脚高多少。
    pub fn seat(self) -> f64 {
        if self == Kind::Pig { 0.27 } else { 1.0 }
    }
}

impl Mob {
    /// 接着上一刻客户端算的走：`self` 是刚收到的样子，怎么动的照 `was`。
    pub fn resume(&mut self, was: &Mob) {
        (self.pos, self.vel, self.on_ground, self.fall, self.wet, self.spur) = (was.pos, was.vel, was.on_ground, was.fall, was.wet, was.spur);
        (self.yaw, self.head) = (was.yaw, was.head);
        self.set(flag::BUMP, was.has(flag::BUMP));
    }

    /// 服务器拉回来。
    pub fn pulled(&mut self, pos: DVec3, yaw: f32) {
        (self.pos, self.yaw, self.head) = (pos, yaw, yaw);
        (self.vel, self.fall) = (DVec3::ZERO, 0.0);
    }

    /// 服务器说它要快跑 `total` 刻。
    pub fn boosted(&mut self, total: u16) {
        self.spur = (0, total);
    }

    /// 快跑过了一刻。
    pub(super) fn tick_spur(&mut self) {
        if self.spur.1 > 0 {
            self.spur.0 += 1;
            if self.spur.0 > self.spur.1 {
                self.spur = (0, 0);
            }
        }
    }
}

impl Mobs {
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Mob> {
        self.find(id).map(|i| &mut self.list[i])
    }

    /// 背上还能不能坐人：死了、猪没了鞍就不行。
    pub fn seats(&self, id: u32) -> bool {
        self.get(id).is_some_and(|m| m.alive() && (m.kind != Kind::Pig || m.has(flag::SADDLE)))
    }

    /// 往哪走听不听骑手的（`Mob.getControllingPassenger`）。`rod` = 他拿着胡萝卜钓竿。
    pub fn driven(&self, id: u32, rod: bool) -> bool {
        self.seats(id) && (rod || self.get(id).is_some_and(|m| m.kind != Kind::Pig))
    }

    /// 这一刻它自己不走，等骑手报来。
    pub fn hold(&mut self, id: u32) {
        let Some(i) = self.find(id) else { return };
        let m = &mut self.list[i];
        (m.led, m.vel, m.act, m.eat) = (Some(m.pos), DVec3::ZERO, Act::Idle, 0);
        m.stop();
    }

    /// 骑手领着的它没有东西托着（`clientVehicleIsFloating`）。
    pub fn floats(&self, v: &impl View, id: u32) -> bool {
        self.get(id).is_some_and(|m| collide::only_air_around(&Land(v), &m.bbox()))
    }

    /// 骑手说它走到了 `to`。走得通就到那里，返回 true；穿了墙就留在原地，返回 false。先 [`Mobs::hold`]。
    pub fn led_to(&mut self, v: &impl View, id: u32, to: DVec3, yaw: f32, on_ground: bool) -> bool {
        let Some(i) = self.find(id) else { return false };
        let w = Land(v);
        let mut m = self.take(i);
        let d = to - m.pos;
        let old = m.bbox();
        let off = d - self.slide(&w, &m, d).0;
        // 竖直的差原版也不算
        let wrong = off.x * off.x + off.z * off.z > WRONG;
        // 本来就卡在方块里的，让它出来；没卡着的，不许挤进新的方块
        let ok = !(wrong && collide::no_collision(&w, &old, Ctx::default()) || self.enters_block(&w, &old, d));
        if ok {
            if m.on_ground && !on_ground && d.y > 0.0 {
                self.out.cry(m.pos, "entity.horse.jump", 0.4, 1.0);
            }
            (m.pos, m.yaw, m.head) = (to, yaw, yaw);
            m.on_ground = on_ground;
            m.fall = if m.wet { 0.0 } else { m.fall - d.y.min(0.0) as f32 };
            if on_ground {
                let fall = std::mem::take(&mut m.fall);
                if fall > m.safe_fall() {
                    let k = m.kind.spec().fall;
                    self.fall_damage(v, &mut m, fall, k);
                }
            }
        }
        self.list[i] = m;
        ok
    }

    /// 被骑手领着走的一刻里剩下的事，代替 `walk`。
    pub(super) fn led_tick(&mut self, w: &Land<impl View>, m: &mut Mob) {
        if m.alive() && (self.tick + m.id as u64) % 2 == 0 {
            self.crowd(m, true);
        }
        m.vel = DVec3::ZERO;
        m.tick_spur();
        m.wet = depth(w, m) > 0.0;
        let b = m.bbox();
        crate::entity_inside::run(w, &b, &mut crate::entity_inside::MobInside { mobs: self, v: w.0, m, predicting: false });
        m.vel = DVec3::ZERO;
    }

    /// 骑手的客户端自己走它一刻，先 [`Mobs::steer`]。只有移动，受伤、声音由服务端来。
    pub fn tick_ridden(&mut self, v: &impl View, id: u32) {
        let Some(i) = self.find(id).filter(|&i| self.list[i].ride.is_some()) else { return };
        let w = Land(v);
        let at = self.list[i].pos.floor().as_ivec3();
        if !w.column_loaded(at.x, at.z) {
            return;
        }
        let mut m = self.take(i);
        let kept = (m.health, m.death, m.hurt);
        self.walk(&w, &mut m, true);
        (m.health, m.death, m.hurt) = kept;
        self.out = Out::default();
        self.list[i] = m;
    }

    /// 拿出来单独算，原处留个“死的”空壳，别的照样能查。
    fn take(&mut self, i: usize) -> Mob {
        let m = &mut self.list[i];
        let shell = Mob { id: m.id, death: 1, pos: m.pos, ..Mob::default() };
        std::mem::replace(m, shell)
    }

    /// 挪过去会碰到原来没碰着的方块（`isEntityCollidingWithAnythingNew`）。
    fn enters_block(&mut self, w: &Land<impl View>, old: &Aabb, d: DVec3) -> bool {
        collide::collect(w, &old.offset(d).deflate(1.0e-5), Ctx::default(), &mut self.boxes);
        let old = old.deflate(1.0e-5);
        self.boxes.iter().any(|b| !b.intersects(&old))
    }
}
