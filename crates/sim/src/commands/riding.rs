//! 谁骑着谁（openspec 变更 commands-entity-actions design.md D3），照原版 26.3 `Entity.{startRiding,stopRiding,positionRider,
//! addPassenger}`、`EntityAttachments` 和 `EntityTypes` 里的乘客点。
//!
//! 命令骑上去的记在 `Commands::riding` 里，按先后。玩家骑上了鞍的猪、驯鹿（`Host::riding`）和生物摞在生物头上（`Mob::on`）
//! 是引擎本来就有的，问“骑着谁”时三处一起看。
//! 参考 Horizon 833aa39ae 的 `crates/horizon-client/src/game/administration/commands/world_cmds/ride.rs`。
//! 改动：本引擎切换世界时暂存命令实体，清理骑乘关系前用 `entity::resident` 检查它们的归属。

use super::entity::{self, EType, Entity, EntityId};
use super::{Commands, Host};
use crate::collide::{Aabb, Blocks, no_collision};
use crate::mob::{Land, is_player};
use crate::place::{cw, from_yaw, vec};
use crate::player::Pose;
use glam::DVec3;

/// 玩家骑着时脚比坐的地方低多少（`Avatar.DEFAULT_VEHICLE_ATTACHMENT`）。
const PLAYER_HOOK: f64 = 0.6;

/// 成年时乘客坐在哪（`passengerAttachments`）；没写的是头顶。
fn saddle(id: &str, height: f64) -> DVec3 {
    let up = |y: f64| DVec3::new(0.0, y, 0.0);
    match id {
        "minecraft:cat" => up(0.5125),
        "minecraft:cow" | "minecraft:mooshroom" => up(1.36875),
        "minecraft:donkey" | "minecraft:goat" => up(1.1125),
        "minecraft:fox" => DVec3::new(0.0, 0.6375, -0.25),
        "minecraft:frog" => DVec3::new(0.0, 0.375, -0.25),
        "minecraft:horse" => up(1.44375),
        "minecraft:mule" => up(1.2125),
        "minecraft:ocelot" => up(0.6375),
        "minecraft:parrot" => up(0.4625),
        "minecraft:pig" => up(0.86875),
        "minecraft:sheep" => up(1.2375),
        "minecraft:turtle" => DVec3::new(0.0, 0.55625, -0.25),
        "minecraft:wolf" => DVec3::new(0.0, 0.81875, -0.0625),
        _ => up(height),
    }
}

/// 乘客坐的那一点，世界坐标（`getPassengerRidingPosition`）。引擎有的种类都只有一个点。
fn seat(v: &Entity) -> DVec3 {
    let height = v.bbox.max.y - v.bbox.min.y;
    let point = match v.ty {
        EType::Mob(k) => {
            // 幼崽按身高缩（`EntityAttachments.scale`）
            let grown = k.spec().size[1];
            saddle(&v.ty.id(), grown) * if grown > 0.0 { height / grown } else { 1.0 }
        }
        _ => DVec3::new(0.0, height, 0.0),
    };
    // Vec3.yRot(−yaw)
    v.pos + DVec3::Y * point.y + glam::DMat3::from_rotation_y(-(v.yaw as f64).to_radians()) * point.with_y(0.0)
}

/// `Animal.getDismountLocationForPassenger`：从动物身上下来，照它朝的方向先右、左，再四个斜角，最后后、前，找旁边一格能站的。
/// 会繁殖的种类就是原版的 `Animal`。都站不下、不是动物的是 None（站到坐骑顶上）。
fn beside(host: &dyn Host, v: &Entity, rider: EntityId) -> Option<DVec3> {
    let EType::Mob(k) = v.ty else { return None };
    if k.spec().food.is_empty() {
        return None;
    }
    let land = Land(host.view());
    let forward = vec(from_yaw(v.yaw));
    let right = vec(cw(from_yaw(v.yaw)));
    let around = [right, -right, right - forward, -right - forward, right + forward, forward - right, -forward, forward];
    // 宽、几种姿势的高（`getDismountPoses`：玩家站、蹲、趴，别的只有站）
    let (width, heights) = match rider {
        EntityId::Player(n) => {
            let me = host.body(n)?;
            (crate::player::WIDTH, [Pose::Standing, Pose::Crouching, Pose::Crawling].map(|p| me.height(p)).to_vec())
        }
        EntityId::Mob(n) => {
            let b = host.mobs().get(n)?.bbox();
            (b.max.x - b.min.x, vec![b.max.y - b.min.y])
        }
        _ => return None,
    };
    let foot = v.pos.floor().as_ivec3();
    heights.into_iter().find_map(|h| {
        around.iter().find_map(|d| {
            let p = foot + *d;
            // getBlockFloorHeight：这一格有碰撞箱看它的顶，没有就看下面那格高出来多少
            let top = |y: i32| land.collision_top(p.x, y, p.z).map(f64::from);
            let floor = top(p.y).or_else(|| top(p.y - 1).map(|t| t - 1.0).filter(|t| *t >= 0.0)).filter(|t| *t < 1.0)?;
            let at = p.as_dvec3() + DVec3::new(0.5, floor, 0.5);
            no_collision(&land, &Aabb::at_feet(at, width, h), Default::default()).then_some(at)
        })
    })
}

impl Commands {
    /// 命令让它骑着谁（不含 `Host::riding`、`Mob::on`）。
    pub fn rides(&self, id: EntityId) -> Option<EntityId> {
        self.riding.iter().find(|r| r.0 == id).map(|r| r.1)
    }

    /// `Entity.getVehicle`
    pub(crate) fn vehicle(&self, host: &dyn Host, id: EntityId) -> Option<EntityId> {
        self.rides(id).or_else(|| match id {
            EntityId::Player(n) => host.ride_of(n).map(EntityId::Mob),
            EntityId::Mob(n) => host.mobs().get(n).map(|m| m.on).filter(|on| *on != 0 && !is_player(*on)).map(EntityId::Mob),
            _ => None,
        })
    }

    /// `Entity.getPassengers`：玩家排最前。
    pub(crate) fn passengers(&self, host: &dyn Host, id: EntityId) -> Vec<EntityId> {
        let mut v = Vec::new();
        if let EntityId::Mob(n) = id {
            v.extend(host.ids().into_iter().filter(|p| host.ride_of(*p) == Some(n)).map(EntityId::Player));
            v.extend(host.mobs().list.iter().filter(|m| m.on == n).map(|m| EntityId::Mob(m.id)));
        }
        v.extend(self.riding.iter().filter(|r| r.1 == id).map(|r| r.0));
        // 稳定排序：玩家提到最前，别的次序不变
        v.sort_by_key(|e| !e.is_player());
        v
    }

    /// `id` 自己或者骑着它的（一层层往上）里有没有 `other`。
    pub(crate) fn carries(&self, host: &dyn Host, id: EntityId, other: EntityId) -> bool {
        id == other || self.passengers(host, id).into_iter().any(|p| self.carries(host, p, other))
    }

    /// `startRiding(vehicle, true, …)`：骑不上是 false。绕圈、坐骑是玩家由调用方先查。
    pub(crate) fn mount(&mut self, host: &mut dyn Host, id: EntityId, vehicle: EntityId) -> bool {
        // Marker.couldAcceptPassenger
        let there = entity::get(self, host, vehicle).is_some_and(|v| v.ty != EType::Thing(super::entities::ThingKind::Marker));
        if !there || entity::get(self, host, id).is_none() {
            return false;
        }
        if let (true, EntityId::Mob(n)) = (id.is_player(), vehicle)
            && entity::on(self, host, id, |_, host| host.mount(n))
        {
            return true;
        }
        self.riding.push((id, vehicle));
        self.place(host);
        true
    }

    /// `stopRiding`：下来，返回本来骑着谁。`step`：活物站到坐骑顶上（传送不用）。
    pub(crate) fn dismount(&mut self, host: &mut dyn Host, id: EntityId, step: bool) -> Option<EntityId> {
        let was = self.vehicle(host, id)?;
        self.riding.retain(|r| r.0 != id);
        match id {
            EntityId::Player(_) => entity::on(self, host, id, |_, host| host.unmount()),
            EntityId::Mob(n) => host.with_mobs(&mut |mobs, _| {
                if let Some(i) = mobs.find(n) {
                    mobs.list[i].on = 0;
                }
            }),
            EntityId::Thing(n) => {
                if let Some(t) = self.thing_mut(n) {
                    t.slide = DVec3::ZERO;
                }
            }
            EntityId::Item(_) => {}
        }
        if step && let Some(v) = entity::get(self, host, was) {
            let at = beside(host, &v, id).unwrap_or(v.pos.with_y(v.bbox.max.y));
            match id {
                EntityId::Player(n) => {
                    if let Some(p) = host.body_mut(n) {
                        (p.pos, p.old_pos, p.fall_distance) = (at, at, 0.0);
                    }
                }
                EntityId::Mob(n) => host.with_mobs(&mut |mobs, _| {
                    if let Some(i) = mobs.find(n) {
                        let m = &mut mobs.list[i];
                        (m.pos, m.old, m.fall) = (at, at, 0.0);
                    }
                }),
                EntityId::Item(_) | EntityId::Thing(_) => {}
            }
        }
        Some(was)
    }

    /// 玩家自己要下来（潜行）。
    pub fn step_off(&mut self, host: &mut dyn Host) {
        self.dismount(host, self.myself(), true);
    }

    /// 玩家坐到别的东西上、睡下、死了：命令骑的那条作废，人留在原地。
    pub fn unseat(&mut self) {
        let me = self.myself();
        self.riding.retain(|r| r.0 != me);
    }

    /// 玩家骑着时身体该在哪；没骑着命令给的坐骑是 None。
    pub fn seat_of_player(&self, host: &dyn Host) -> Option<DVec3> {
        let v = entity::get(self, host, self.rides(self.myself())?)?;
        Some(seat(&v) - DVec3::Y * PLAYER_HOOK)
    }

    /// 这个实体没了：它骑着的、骑着它的都散开。
    pub(crate) fn unlink(&mut self, id: EntityId) {
        let loose: Vec<EntityId> = self.riding.iter().filter(|r| r.0 == id || r.1 == id).map(|r| r.0).collect();
        self.riding.retain(|r| r.0 != id && r.1 != id);
        for id in loose {
            if let EntityId::Thing(n) = id
                && let Some(t) = self.thing_mut(n)
            {
                t.slide = DVec3::ZERO;
            }
        }
    }

    /// 每刻在大家都走完以后：不在了的去掉，剩下的从最底下的坐骑往上摆。
    pub fn ride_tick(&mut self, host: &mut dyn Host) {
        if self.riding.is_empty() {
            return;
        }
        let here = host.level().dimension;
        let gone: Vec<EntityId> = self.riding.iter().flat_map(|r| [r.0, r.1]).filter(|&id| {
            entity::get(self, host, id).is_none() && !host.elsewhere(id)
                && !(matches!(id, EntityId::Thing(_)) && entity::resident(self, host, id) != here)
        }).collect();
        for id in gone {
            self.unlink(id);
        }
        self.place(host);
    }

    /// `positionRider`，一层层往上。
    pub fn place(&mut self, host: &mut dyn Host) {
        let mut next: Vec<EntityId> = self.riding.iter().map(|r| r.1).filter(|v| self.rides(*v).is_none()).collect();
        next.dedup();
        let mut done = Vec::new();
        while let Some(v) = next.pop() {
            if done.contains(&v) {
                continue;
            }
            done.push(v);
            let Some(at) = entity::get(self, host, v).map(|e| seat(&e)) else { continue };
            let riders: Vec<EntityId> = self.riding.iter().filter(|r| r.1 == v).map(|r| r.0).collect();
            for id in riders {
                self.put(host, id, at);
                next.push(id);
            }
        }
    }

    fn put(&mut self, host: &mut dyn Host, id: EntityId, at: DVec3) {
        match id {
            EntityId::Player(n) => {
                if let Some(p) = host.body_mut(n) {
                    (p.pos, p.delta, p.fall_distance) = (at - DVec3::Y * PLAYER_HOOK, DVec3::ZERO, 0.0);
                }
            }
            EntityId::Mob(n) => host.with_mobs(&mut |mobs, _| {
                let Some(i) = mobs.find(n) else { return };
                let m = &mut mobs.list[i];
                (m.pos, m.vel, m.fall, m.on_ground) = (at, DVec3::ZERO, 0.0, false);
                // 走路动作停着
                (m.stride, m.stride_o) = (0.0, 0.0);
            }),
            EntityId::Item(n) => {
                if let Some(mut v) = host.item(n) {
                    (v.pos, v.vel) = (at, DVec3::ZERO);
                    host.set_item(&v);
                }
            }
            EntityId::Thing(n) => {
                if let Some(t) = self.thing_mut(n) {
                    (t.slide, t.pos) = (at - t.pos, at);
                }
            }
        }
    }
}
