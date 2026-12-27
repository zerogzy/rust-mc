//! 群系和方块的名字：进程内登记成编号，比较和存储都用编号。接进游戏时再按名字对到引擎的编号。

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

#[derive(Default)]
struct Names {
    ids: HashMap<&'static str, u16>,
    list: Vec<&'static str>,
}

impl Names {
    fn with(first: &[&'static str]) -> RwLock<Self> {
        let mut n = Self::default();
        for name in first {
            n.add(name);
        }
        RwLock::new(n)
    }

    /// 对面给的名字：已经登记了 `max` 个就不再加新的。
    fn add_foreign(&mut self, name: &str, max: usize) -> Option<u16> {
        (self.ids.contains_key(name) || self.list.len() < max).then(|| self.add(name))
    }

    fn add(&mut self, name: &str) -> u16 {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        // 名字种类有限（官方数据几百个），泄漏掉换来到处可用的 &'static str
        let name: &'static str = Box::leak(name.into());
        let id = u16::try_from(self.list.len()).expect("名字超过 65536 个");
        self.ids.insert(name, id);
        self.list.push(name);
        id
    }
}

static BIOMES: LazyLock<RwLock<Names>> = LazyLock::new(|| Names::with(&[]));
/// 次序对应 [`BlockState`] 里的常量。
static BLOCKS: LazyLock<RwLock<Names>> = LazyLock::new(|| Names::with(&["minecraft:air", "minecraft:water", "minecraft:lava"]));

/// 对面给的群系名最多把登记表用到一半，剩下的留给自己：登记了就不会删，反复连乱报名字的服务器会用完。
const FOREIGN: usize = 1 << 15;

fn intern(names: &RwLock<Names>, name: &str) -> u16 {
    let known = names.read().unwrap().ids.get(name).copied();
    known.unwrap_or_else(|| names.write().unwrap().add(name))
}

/// 群系的登记名。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct BiomeKey(u16);

impl BiomeKey {
    pub fn of(name: &str) -> Self {
        Self(intern(&BIOMES, name))
    }

    /// 服务器给的名字；见过的新名字太多了是 None。
    pub fn of_foreign(name: &str) -> Option<Self> {
        BIOMES.write().unwrap().add_foreign(name, FOREIGN).map(Self)
    }

    pub fn name(self) -> &'static str {
        BIOMES.read().unwrap().list[self.0 as usize]
    }
}

/// 方块状态，用文本 `minecraft:名字[属性=值]` 认；默认状态不写属性。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockState(u16);

impl BlockState {
    pub const AIR: Self = Self(0);
    pub const WATER: Self = Self(1);
    pub const LAVA: Self = Self(2);

    pub fn of(name: &str) -> Self {
        Self(intern(&BLOCKS, name))
    }

    pub fn name(self) -> &'static str {
        BLOCKS.read().unwrap().list[self.0 as usize]
    }

    /// 编号，从 0 起连着排。
    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }

    /// 到现在登记过的全部方块状态，下标就是 [`Self::index`]。
    pub fn all() -> Vec<Self> {
        (0..BLOCKS.read().unwrap().list.len() as u16).map(Self).collect()
    }

    #[inline]
    pub fn is_air(self) -> bool {
        self == Self::AIR
    }

    /// 地形里只有水和岩浆两种流体，都是默认状态。
    #[inline]
    pub fn is_fluid(self) -> bool {
        self == Self::WATER || self == Self::LAVA
    }

    /// 不是空气也不是流体。
    #[inline]
    pub(crate) fn is_solid(self) -> bool {
        self.0 > Self::LAVA.0
    }
}

impl std::fmt::Debug for BiomeKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl std::fmt::Debug for BlockState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// chunk-sync / 服务器乱发时不多占内存 / 群系名太多
    #[test]
    fn foreign_names_leave_room() {
        let mut n = Names::default();
        let first = n.add("a");
        assert_eq!((n.add_foreign("b", 3), n.add_foreign("c", 3)), (Some(1), Some(2)));
        assert_eq!(n.add_foreign("d", 3), None);
        assert_eq!(n.add_foreign("a", 3), Some(first), "登记过的照样认");
        assert_eq!(n.add("自己的"), 3, "自己的不受限");
    }
}
