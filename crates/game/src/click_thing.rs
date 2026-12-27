//! 玩家点 `interaction` 实体（openspec 变更 commands-entity-data design.md D8），照原版 26.3 `Interaction.skipAttackInteraction`、
//! `Interaction.interact`：左键记进 `attack`、右键记进 `interaction`（玩家的 UUID 和世界时间），右键在 `response` 为真时才挥手。

use crate::access::EditWorld;
use crate::action::{Action, Outcome, PlayerAct, Pointed};
use crate::interact::{Beasts, Event, Interact};
use crate::inventory::Inventory;
use glam::DVec3;
use sim::collide::pick_block;
use sim::commands::Commands;
use sim::level::Level;
use sim::player::{GameMode, Player};

impl Interact {
    /// 先看是不是点在 `interaction` 上，不是的再照 [`Interact::act`] 办。同进程的点击和 [`crate::Game::act`] 都走这里。
    #[allow(clippy::too_many_arguments)]
    pub fn click(&mut self, engine: &mut Commands, a: Action, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level, b: &mut Beasts) -> Outcome {
        if self.click_interaction(engine, &a, p, w, lv, b) {
            return Outcome { delay: Some(4), instant: true, ..Outcome::default() };
        }
        self.act(a, p, inv, w, lv, b)
    }

    /// 这个动作是不是点在了一个 `interaction` 上：是的话记下来，动作到此为止。
    /// 准星线上它比本来指着的方块、生物近才算；本来指着展示框这类东西的不抢。
    fn click_interaction(&mut self, engine: &mut Commands, a: &Action, p: &Player, w: &impl EditWorld, lv: &Level, b: &Beasts) -> bool {
        if engine.things().is_empty() || p.mode == GameMode::Spectator {
            return false;
        }
        let range = p.entity_range();
        let eye = p.pos + DVec3::new(0.0, p.eye_height_target() as f64, 0.0);
        let dir = p.look_vector().as_dvec3();
        let mob = || b.mobs.pick(eye, dir, range, b.ride).map_or(f64::INFINITY, |m| m.1);
        // 准星和方块形状的交点（LocalPlayer.pick），不是整格
        let block = || pick_block(w, eye, dir, range).map_or(f64::INFINITY, |h| h.point.distance(eye));
        let (attack, other) = match a {
            Action::Punch => (true, f64::INFINITY),
            Action::Attack { entity: Pointed::Mob(_) } => (true, mob()),
            Action::PlayerAction { action: PlayerAct::StartDestroyBlock, .. } => (true, block()),
            Action::UseItem => (false, f64::INFINITY),
            Action::UseItemOn { hit } => (false, hit.point.distance(eye)),
            Action::Interact { entity: Pointed::Mob(_), .. } => (false, mob()),
            _ => return false,
        };
        let Some((id, d)) = engine.pick_interaction(eye, dir, range) else { return false };
        if d >= other {
            return false;
        }
        // 站在世界边界外面的点不着（`ServerGamePacketListenerImpl`），但也不会点到它后面的东西
        let border = lv.border.bounds();
        let reached = engine.thing(id).is_some_and(|t| border.has_block(t.pos.floor().as_ivec3()));
        // 左键总是挥手（Minecraft.startAttack），右键看 `response`
        if reached && engine.interact(id, attack, lv.time) || attack {
            self.events.push(Event::Swing);
        }
        true
    }
}
