//! 谁骑着谁，自己驾驶的坐骑（openspec 变更 net-mounts）。照 `ClientPacketListener` 的 `handleSetEntityPassengersPacket`、
//! `handleMoveVehicle` 和 `LocalPlayer.sendChanges`。服务端的那一半在 `server/src/sync/walk.rs`、`game::walk`。

use glam::DVec3;
use protocol::Received;
use protocol::game::entity::ClientboundSetPassengers;
use protocol::game::misc::ClientboundMoveVehicle;
use protocol::game::player::ServerboundRide;
use server::sync::entity::{Class, unwire, wire};
use sim::mob::Mob;
use std::collections::HashMap;

#[derive(Default)]
pub struct Mounts {
    /// 生物 → 背上的玩家。
    riders: HashMap<u32, Vec<u32>>,
    /// 自己驾驶着的，这边算到哪了；画面照它，不照收到的位置。
    pub driving: Option<Mob>,
    /// 收到过几次拉回、报到第几个。
    pulls: i32,
    seq: i32,
}

impl Mounts {
    pub fn packet(&mut self, p: &Received) -> bool {
        if let Some(p) = p.get::<ClientboundSetPassengers>() {
            if let (Class::Mob, id) = unwire(p.vehicle) {
                let riders: Vec<u32> = p.passengers.iter().map(|&p| unwire(p)).filter(|p| p.0 == Class::Player).map(|p| p.1).collect();
                if riders.is_empty() { self.riders.remove(&id) } else { self.riders.insert(id, riders) };
            }
        } else if let Some(p) = p.get::<ClientboundMoveVehicle>() {
            self.pulls = self.pulls.wrapping_add(1);
            if let Some(m) = &mut self.driving {
                m.pulled(DVec3::from_array(p.moving_to.position), p.moving_to.y_rot);
            }
        } else {
            return false;
        }
        true
    }

    /// 被拉回过几次。
    #[cfg(test)]
    pub fn pulls(&self) -> i32 {
        self.pulls
    }

    /// 这只生物没了。
    pub(super) fn gone(&mut self, id: u32) {
        self.riders.remove(&id);
        self.driving.take_if(|m| m.id == id);
    }

    /// 玩家 `who` 骑着谁。
    pub fn of(&self, who: u32) -> Option<u32> {
        self.riders.iter().find(|r| r.1.contains(&who)).map(|r| *r.0)
    }

    pub(super) fn pairs(&self) -> impl Iterator<Item = (u32, u32)> {
        self.riders.iter().flat_map(|(&m, r)| r.iter().map(move |&p| (m, p)))
    }

    /// 走完一刻：`now` = 自己驾驶着的现在的样子。返回要报的。
    pub fn drove(&mut self, now: Option<&Mob>) -> Option<ServerboundRide> {
        self.driving = now.cloned();
        let m = now?;
        self.seq = self.seq.wrapping_add(1);
        let [x, y, z] = m.pos.to_array();
        Some(ServerboundRide { vehicle: wire(Class::Mob, m.id), pulls: self.pulls, seq: self.seq, x, y, z, y_rot: m.yaw, on_ground: m.on_ground })
    }
}
