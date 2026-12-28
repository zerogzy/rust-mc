//! 联机玩家的挖掘：进度由他的客户端算，这里核对。照 `ServerPlayerGameMode.handleBlockBreakAction`、`tick`
//! （openspec 变更 prediction-blocks）。单人不走这里，见 [`Interact::continue_destroy`]。

use super::*;

/// 客户端说挖完了，自己算的进度到多少就认。
const ENOUGH: f32 = 0.7;

/// 客户端说挖到哪一步了。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dig {
    Start,
    /// 换了一面，只影响碎屑。
    Turn,
    Abort,
    /// 挖完了。
    Stop,
}

/// 正在核对的。
#[derive(Default)]
pub(super) struct Check {
    /// 走了多少刻。
    clock: u32,
    /// 从哪一刻开始挖 [`Interact::destroy_pos`]，挖的哪一面。None = 没有联机的玩家在挖。
    now: Option<(u32, IVec3)>,
    /// 客户端说挖完了、这边还没到的：接着算，满了就挖掉。
    late: Option<(IVec3, u32)>,
}

impl Interact {
    pub(super) fn dig(&mut self, act: Dig, pos: IVec3, face: IVec3, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level) {
        match act {
            Dig::Start => {
                (self.mining, self.destroying, self.check.now) = (None, false, None);
                let hit = BlockHit { pos, normal: face, point: pos.as_dvec3() + 0.5, inside: false };
                self.start_destroy(p, inv, w, lv, hit);
                self.check.now = self.destroying.then_some((self.check.clock, face));
                self.events.push(Event::Swing);
            }
            Dig::Turn => {
                if let Some((_, f)) = &mut self.check.now {
                    *f = face;
                }
            }
            Dig::Abort => {
                self.check.now = None;
                self.stop_destroy();
            }
            Dig::Stop => {
                let Some((since, _)) = self.check.now.take_if(|_| self.destroy_pos == pos) else { return };
                (self.destroying, self.progress) = (false, 0.0);
                let done = self.dug(pos, since, p, inv, w, lv);
                if done >= ENOUGH {
                    self.destroy(p, inv, w, lv, pos);
                } else if at(w, pos) != AIR && self.check.late.is_none() {
                    self.check.late = Some((pos, since));
                    self.progress = done;
                }
            }
        }
    }

    /// 从 `since` 那一刻挖到现在，按现在的速度算进度到哪了（`incrementDestroyProgress`）。
    fn dug(&self, pos: IVec3, since: u32, p: &Player, inv: &Inventory, w: &impl EditWorld, lv: &mut Level) -> f32 {
        match at(w, pos) {
            AIR => 0.0,
            id => self.destroy_progress(p, inv, id, lv, w, pos) * (self.check.clock - since + 1) as f32,
        }
    }

    /// 一刻一次。
    pub(super) fn check_dig(&mut self, p: &Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level) {
        self.check.clock += 1;
        if let Some((pos, since)) = self.check.late {
            let gone = at(w, pos) == AIR;
            let progress = self.dug(pos, since, p, inv, w, lv);
            let done = !gone && progress >= 1.0;
            if gone || done {
                self.check.late = None;
            }
            // 已经在挖下一格的，进度是那一格的
            if self.check.now.is_none() {
                self.progress = if gone || done { 0.0 } else { progress };
            }
            if done {
                self.destroy(p, inv, w, lv, pos);
            }
        } else if let Some((since, face)) = self.check.now {
            let (pos, id) = (self.destroy_pos, at(w, self.destroy_pos));
            if id == AIR {
                (self.check.now, self.destroying, self.progress) = (None, false, 0.0);
                return;
            }
            self.progress = self.dug(pos, since, p, inv, w, lv).min(1.0);
            self.events.push(Event::Hit { pos, id, face, destroy_ticks: self.destroy_ticks });
            self.events.push(Event::Swing);
            self.destroy_ticks += 1;
        }
    }

    /// 给别人看的裂纹：挖的哪一格、第几阶段（`incrementDestroyProgress`），0 也算。没在挖是 None。
    pub fn cracking(&self) -> Option<(IVec3, u8)> {
        let pos = if self.destroying { self.destroy_pos } else { self.check.late?.0 };
        Some((pos, ((self.progress * 10.0) as u8).min(9)))
    }

    // 下面是客户端那一半：照旧跑 [`Interact::continue_destroy`]，记下每一步，由 `client` 的 `predict` 发出去。

    /// 从现在起记下挖掘的每一步。
    pub fn record_digs(&mut self) {
        self.told.get_or_insert_default();
    }

    /// 取走记下的：哪一步、哪一格、哪一面。
    pub fn take_digs(&mut self) -> Vec<(Dig, IVec3, IVec3)> {
        self.told.as_mut().map(std::mem::take).unwrap_or_default()
    }

    pub(super) fn tell(&mut self, act: Dig, pos: IVec3, face: IVec3) {
        if let Some(told) = &mut self.told {
            told.push((act, pos, face));
        }
    }

    /// 按着的那格接着挖一刻。[`Self::end`] 里挖掘的那一段，事件交出的命令不执行。
    pub fn keep_digging(&mut self, p: &mut Player, inv: &mut Inventory, w: &mut impl EditWorld, lv: &mut Level) {
        if let Some(h) = self.mining.filter(|h| at(w, h.pos) != AIR)
            && self.continue_destroy(p, inv, w, lv, h)
        {
            self.events.push(Event::Swing);
        }
    }
}
