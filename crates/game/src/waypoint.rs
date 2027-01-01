//! 谁在一个人的定位栏上（openspec 变更 net-dialogs-camera，design.md D4）。
//! 照原版 26.3 `WaypointTransmitter.doesSourceIgnoreReceiver`、`ServerWaypointManager`。

use crate::Game;
use glam::DVec3;
use sim::commands::EntityId;
use sim::commands::display::{Waypoint, signal_range};
use sim::gamerules::Rule;
use sim::player::GameMode;

/// 一个正在发的信号，和收的人无关。
#[derive(Clone, Debug, PartialEq)]
pub struct Signal {
    pub who: EntityId,
    /// 玩家的 UUID；生物没有。
    pub uuid: Option<u128>,
    pub pos: DVec3,
    /// 传多远，大于 0。
    pub range: f64,
    /// 发的人在旁观：只有也在旁观的收得到。
    pub ghost: bool,
    pub color: u32,
    /// 样式的完整 id。
    pub style: String,
}

impl Game {
    /// 谁在发信号：生物在前，玩家在后。一刻算一次，各人再用 [`Self::hears`] 挑：每个人都重算一遍是人数乘生物数
    /// （openspec 变更 crowd-tick）。
    pub fn signals(&self) -> Vec<Signal> {
        let engine = &self.cmd.engine;
        let mob = |(w, pos, range): (Waypoint, DVec3, f64)| Signal { who: EntityId::Mob(w.mob), uuid: None, pos, range, ghost: false, color: w.color, style: w.style };
        let mut out: Vec<Signal> = engine.beacons(&self.lv, &self.mobs).into_iter().map(mob).collect();
        if !self.lv.game_rules.on(Rule::LOCATOR_BAR) {
            return out;
        }
        for p in self.people() {
            // Inventory::armor 是脚、腿、胸、头
            let range = signal_range(p.player, p.inv.armor[3].clone());
            if range > 0.0 {
                let who = EntityId::Player(p.id);
                let (color, style) = engine.waypoint_icon(who);
                out.push(Signal { who, uuid: Some(p.me.id()), pos: p.player.pos, range, ghost: p.player.mode == GameMode::Spectator, color, style });
            }
        }
        out
    }

    /// 轮到的这个人收得到吗。`receive` 是他的 [`sim::attribute::WAYPOINT_RECEIVE_RANGE`]。
    pub fn hears(&self, s: &Signal, receive: f64) -> bool {
        let me = &self.player;
        match s.who {
            EntityId::Player(n) if n == self.id => false,
            _ if me.mode == GameMode::Spectator => true,
            _ if s.ghost => false,
            EntityId::Mob(n) if self.ride == Some(n) => false,
            EntityId::Player(_) if self.carried_by(s.who) => false,
            _ => s.pos.distance(me.pos) < s.range.min(receive),
        }
    }

    /// 自己骑在 `who` 上，隔着几层也算（`hasIndirectPassenger`）。
    fn carried_by(&self, who: EntityId) -> bool {
        let mut on = self.cmd.engine.rides(self.cmd.engine.myself());
        while let Some(id) = on {
            if id == who {
                return true;
            }
            on = self.cmd.engine.rides(id);
        }
        false
    }
}
