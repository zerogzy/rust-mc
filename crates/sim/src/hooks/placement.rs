//! 处理器里查放置状态（openspec 变更 mod-item-actions，design.md D7）：[`Ctx::placement`]、[`Ctx::survives`]。

use super::{Actor, Ctx, UseItemOn};
use crate::behavior::Hit;
use crate::level::Level;
use crate::place::{Edits, Use};
use glam::IVec3;
use world::BlockId;

impl Ctx<'_> {
    /// 玩家 `who` 拿着 `item` 点在 `hit` 会放到哪一格、放成什么状态（26.3 `BlockItem.place` 里真放之前的那些判断：
    /// `canBeReplaced`、`getStateForPlacement`、`canSurvive`、撞不撞着玩家）。放不了、不是方块物品是 None。不改世界。
    pub fn placement(&self, item: BlockId, hit: &Hit, who: &Actor, sneaking: bool) -> Option<(IVec3, BlockId)> {
        world::blocks::reg().as_block(item)?;
        let u = Use { pos: hit.pos, face: hit.face, point: hit.point, inside: hit.inside, yaw: who.player.y_rot, pitch: who.player.x_rot, shift: sneaking };
        self.trial(|e| e.plan(item, u, &who.player.bbox()))
    }

    /// 方块状态 `state` 在 `pos` 站不站得住（`BlockState.canSurvive`）。
    pub fn survives(&self, state: BlockId, pos: IVec3) -> bool {
        self.trial(|e| e.survives(state, pos))
    }

    /// 在只读的世界上套一个用完就扔的 `Edits` 算一次。里面的 `Level` 是空的（算放置状态只读方块，不读方块实体），
    /// 改动不写回。
    fn trial<R>(&self, f: impl FnOnce(&mut Edits) -> R) -> R {
        let mut lv = Level::new(0);
        f(&mut Edits::new(self.view, &mut lv))
    }
}

impl UseItemOn<'_> {
    /// 点到的地方（`PlayerInteractEvent.RightClickBlock.getHitVec`）。
    pub fn hit(&self) -> Hit {
        Hit { pos: self.pos, face: crate::place::dir_of(self.face), point: self.point, inside: self.inside }
    }
}
