//! 坐在模组自己管的实体上（compat-bridge-3 design.md D7）：实体在兼容桥的 Java 那边，这里每刻告诉它坐的是哪个，
//! 再问回来还在不在。

use crate::Game;
use crate::body::Seat;

use std::sync::Arc;

/// 管这种实体的一方。真的那个是兼容桥登记的 [`sim::hooks::Riders`]。
pub trait Vehicles {
    /// 这一刻开始时玩家坐着哪个；和上一刻不一样的话，原来那个就知道乘客走了。
    fn set_riding(&mut self, entity: Option<i32>);
    /// 实体走完这一刻以后，玩家还坐着哪个。
    fn riding(&self) -> Option<i32>;
}

impl Vehicles for Arc<dyn sim::hooks::Riders> {
    fn set_riding(&mut self, entity: Option<i32>) {
        (**self).set_riding(entity)
    }
    fn riding(&self) -> Option<i32> {
        (**self).riding()
    }
}

impl Game {
    /// 告诉自己记着每个玩家的模组：接下来办的是 [`Game::player`] 这个人的事（openspec 变更 bridge-players）。
    pub(crate) fn turned(&self) {
        if let Some(r) = self.lv.hooks.riders() {
            r.turn(self.id, &self.cmd.me.name, self.player.pos);
        }
    }

    /// 告诉它们 [`Game::player`] 现在的样子：马上要换别人了。
    pub(crate) fn show_me(&self) {
        if let Some(r) = self.lv.hooks.riders().filter(|_| self.present) {
            r.seen(self.id, &crate::bus::actor(&self.player, &self.inv));
        }
    }

    /// 告诉它们在场的每个人现在的样子。
    pub(crate) fn show_people(&self) {
        self.show_me();
        if let Some(r) = self.lv.hooks.riders() {
            for o in self.others.iter().filter(|o| o.present) {
                r.seen(o.id, &crate::bus::actor(&o.player, &o.inv));
            }
        }
    }

    /// 触发玩家每刻事件之前调（实体在那个事件里走一刻）。
    pub fn vehicle_before(&self, v: &mut impl Vehicles) {
        v.set_riding(self.seat.and_then(|s| s.entity));
    }

    /// 触发玩家每刻事件之后调：坐着的实体没了就起来。
    pub fn vehicle_after(&mut self, v: &impl Vehicles) {
        if let Some(s) = self.seat.filter(|s| s.entity.is_some() && s.entity != v.riding()) {
            self.leave_vehicle(s);
        }
    }

    /// 每刻：按潜行、死了起来。
    pub(super) fn vehicle_sit(&mut self, s: Seat, shift: bool) {
        if shift || !self.player.alive() {
            self.leave_vehicle(s);
        } else if self.sleep.is_some() || self.ride.is_some() {
            self.seat = None;
        }
    }

    /// 站在实体的 (x, 顶面, z)（`Entity.getDismountLocationForPassenger`）。
    fn leave_vehicle(&mut self, s: Seat) {
        self.seat = None;
        self.player.pos = s.at;
        self.player.old_pos = s.at;
    }
}
