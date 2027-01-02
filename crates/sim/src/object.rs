//! 展示框、盔甲架、落沙、点燃的 TNT、扔出去的瓶子、闪电、倒下的树、活塞推着的方块的编号。它们在原版大多是实体，
//! 在引擎里各放各的，没有实体编号；同步给联机的玩家时要说得出是哪一个（openspec 变更 world-objects-sync）。

use crate::ids::Ids;
use crate::level::Level;
use crate::things::Frame;
use glam::IVec3;
use std::collections::HashMap;

/// 不带编号字段的，凭什么认出是同一个。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Ident {
    /// 占着哪一格、朝哪。
    Frame(IVec3, usize),
    Moving(IVec3),
    /// 随机种子；闪电每闪一下换一个，就当是另一道。
    Bolt(u64),
    Timber(u32),
}

/// 发出去的编号，从 1 开始，不重复用。
#[derive(Debug, Default)]
pub struct Keys {
    of: HashMap<Ident, u32>,
    ids: Ids,
}

impl Keys {
    /// 没有编号的是 0。
    pub fn get(&self, i: Ident) -> u32 {
        self.of.get(&i).copied().unwrap_or(0)
    }

    /// 副本：服务端说它是几号。
    pub fn set(&mut self, i: Ident, key: u32) {
        self.of.insert(i, key);
    }

    pub fn clear(&mut self) {
        self.of.clear();
    }

    pub(crate) fn next(&mut self) -> u32 {
        self.ids.next()
    }
}

impl Level {
    /// 展示框、落沙这些和 `other` 里的不重号。放东西进来之前调。
    pub fn share_ids(&mut self, other: &Level) {
        self.objects.ids = other.objects.ids.share();
    }

    /// 给新来的编上号，忘掉没了的。同步之前调。
    pub fn name_objects(&mut self) {
        let keys = &mut self.objects;
        let fields = self.falling.iter_mut().map(|f| &mut f.key).chain(self.tnt.iter_mut().map(|t| &mut t.key));
        let fields = fields.chain(self.thrown.iter_mut().map(|t| &mut t.key)).chain(self.stands.iter_mut().map(|s| &mut s.key)).chain(self.clouds.iter_mut().map(|c| &mut c.key));
        for key in fields.filter(|k| **k == 0) {
            *key = keys.next();
        }
        let old = std::mem::take(&mut keys.of);
        let now = self.frames.iter().map(|f| Ident::Frame(f.pos, f.dir)).chain(self.moving.keys().map(|&p| Ident::Moving(p)));
        for i in now.chain(self.bolts.iter().map(|b| Ident::Bolt(b.seed))).chain(self.timber.iter().map(|t| Ident::Timber(t.id))) {
            let key = old.get(&i).copied().unwrap_or_else(|| keys.next());
            keys.of.insert(i, key);
        }
    }

    pub fn frame_key(&self, f: &Frame) -> u32 {
        self.objects.get(Ident::Frame(f.pos, f.dir))
    }
}
