//! 玩家点 `interaction` 实体（openspec 变更 commands-entity-data design.md D8），照原版 26.3 `Interaction.skipAttackInteraction`、
//! `Interaction.interact`：左键记进 `attack`、右键记进 `interaction`（玩家的 UUID 和世界时间），右键在 `response` 为真时才挥手。

use crate::access::EditWorld;
use crate::action::{Action, PlayerAct, Pointed};
use crate::interact::Event;
use glam::DVec3;
use sim::collide::pick_block;
use sim::player::GameMode;

impl crate::Game {
    /// 这个动作是不是点在了一个 `interaction` 上：是的话记下来，动作到此为止。
    /// 准星线上它比本来指着的方块、生物近才算；本来指着展示框这类东西的不抢。
    pub(crate) fn click_interaction(&mut self, a: &Action, w: &impl EditWorld) -> bool {
        if self.cmd.engine.things().is_empty() || self.player.mode == GameMode::Spectator {
            return false;
        }
        // entity_interaction_range：3，创造模式多 2
        let range = if self.player.mode == GameMode::Creative { 5.0 } else { 3.0 };
        let eye = self.player.pos + DVec3::new(0.0, self.player.eye_height_target() as f64, 0.0);
        let dir = self.player.look_vector().as_dvec3();
        let mob = |g: &Self| g.mobs.pick(eye, dir, range, g.ride).map_or(f64::INFINITY, |m| m.1);
        // 准星和方块形状的交点（LocalPlayer.pick），不是整格
        let block = || pick_block(w, eye, dir, range).map_or(f64::INFINITY, |h| h.point.distance(eye));
        let (attack, other) = match a {
            Action::Punch => (true, f64::INFINITY),
            Action::Attack { entity: Pointed::Mob(_) } => (true, mob(self)),
            Action::PlayerAction { action: PlayerAct::StartDestroyBlock, .. } => (true, block()),
            Action::UseItem => (false, f64::INFINITY),
            Action::UseItemOn { hit } => (false, hit.point.distance(eye)),
            Action::Interact { entity: Pointed::Mob(_), .. } => (false, mob(self)),
            _ => return false,
        };
        let Some((id, d)) = self.cmd.engine.pick_interaction(eye, dir, range) else { return false };
        if d >= other {
            return false;
        }
        // 站在世界边界外面的点不着（`ServerGamePacketListenerImpl`），但也不会点到它后面的东西
        let border = self.lv.border.bounds();
        let reached = self.cmd.engine.thing(id).is_some_and(|t| border.has_block(t.pos.floor().as_ivec3()));
        // 左键总是挥手（Minecraft.startAttack），右键看 `response`
        if reached && self.cmd.engine.interact(id, attack, self.lv.time) || attack {
            self.hands_on.events.push(Event::Swing);
        }
        true
    }
}
