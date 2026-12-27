//! 别人挖到哪了（openspec 变更 net-block-effects D3、D4）。照 `ClientLevel.destroyBlockProgress`、`removeBlockBreakingProgress`。

use glam::{DVec3, IVec3};
use protocol::Received;
use protocol::game::misc::ClientboundBlockDestruction;
use std::collections::HashMap;

/// 这么多刻没有更新的去掉。
const STALE: u32 = 400;
/// 隔这么多刻看一遍。
const CHECK: u32 = 20;
/// 离镜头这么远以内的才画。
const NEAR: f64 = 32.0;

struct Crack {
    pos: IVec3,
    stage: u32,
    /// 更新的时候是第几刻。
    since: u32,
}

/// 谁在挖 → 挖到哪了。
#[derive(Default)]
pub struct Cracks {
    of: HashMap<i32, Crack>,
    clock: u32,
}

impl Cracks {
    pub fn packet(&mut self, p: &Received) -> bool {
        let Some(p) = p.get::<ClientboundBlockDestruction>() else { return false };
        if p.progress < 10 {
            self.of.insert(p.id, Crack { pos: p.pos.into(), stage: p.progress as u32, since: self.clock });
        } else {
            self.of.remove(&p.id);
        }
        true
    }

    pub fn tick(&mut self) {
        self.clock += 1;
        if self.clock % CHECK == 0 {
            self.of.retain(|_, c| self.clock - c.since <= STALE);
        }
    }

    pub fn clear(&mut self) {
        self.of.clear();
    }

    /// 要画的：哪一格、第几阶段，最多 `most` 处。`own` = 自己正在挖的，排第一；别人的先画离 `eye` 近的。
    /// 几个人挖同一格的画阶段最大的。
    pub fn list(&self, own: Option<(IVec3, u32)>, eye: DVec3, most: usize) -> Vec<(IVec3, u32)> {
        let far = |p: IVec3| p.as_dvec3().distance_squared(eye);
        let mut others: Vec<_> = self.of.values().map(|c| (c.pos, c.stage)).filter(|c| far(c.0) <= NEAR * NEAR).collect();
        // 一样远的按坐标排，次序不跳
        others.sort_by(|a, b| far(a.0).total_cmp(&far(b.0)).then(a.0.to_array().cmp(&b.0.to_array())));
        let mut out: Vec<(IVec3, u32)> = own.into_iter().collect();
        for (pos, stage) in others {
            match out.iter_mut().find(|o| o.0 == pos) {
                Some(o) => o.1 = o.1.max(stage),
                None => out.push((pos, stage)),
            }
        }
        out.truncate(most);
        out
    }
}
