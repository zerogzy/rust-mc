//! 谁在一个人的定位栏上（openspec 变更 net-dialogs-camera，design.md D4）。
//! 照原版 26.3 `WaypointTransmitter.doesSourceIgnoreReceiver`、`ServerWaypointManager`。

use crate::Game;
use glam::DVec3;
use sim::attribute::WAYPOINT_RECEIVE_RANGE;
use sim::commands::EntityId;
use sim::commands::display::signal_range;
use sim::gamerules::Rule;
use sim::player::GameMode;

/// 他收得到的一个信号。
#[derive(Clone, Debug, PartialEq)]
pub struct Signal {
    pub who: EntityId,
    pub pos: DVec3,
    pub color: u32,
    /// 样式的完整 id。
    pub style: String,
}

impl Game {
    /// 轮到的这个人收得到谁的信号：生物在前，别的玩家在后。
    pub fn signals(&self) -> Vec<Signal> {
        let engine = &self.cmd.engine;
        let mut out: Vec<Signal> = engine
            .waypoints(&self.lv, &self.player, &self.mobs, self.ride)
            .into_iter()
            .filter_map(|w| Some(Signal { who: EntityId::Mob(w.mob), pos: self.mobs.get(w.mob)?.pos, color: w.color, style: w.style }))
            .collect();
        if !self.lv.game_rules.on(Rule::LOCATOR_BAR) {
            return out;
        }
        let me = &self.player;
        let receive = me.attribute_value(WAYPOINT_RECEIVE_RANGE);
        for p in self.people().filter(|p| p.id != self.id) {
            let who = EntityId::Player(p.id);
            // Inventory::armor 是脚、腿、胸、头
            let range = signal_range(p.player, p.inv.armor[3]);
            let near = || p.player.mode != GameMode::Spectator && !self.carried_by(who) && p.player.pos.distance(me.pos) < range.min(receive);
            if range > 0.0 && (me.mode == GameMode::Spectator || near()) {
                let (color, style) = engine.waypoint_icon(who);
                out.push(Signal { who, pos: p.player.pos, color, style });
            }
        }
        out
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
