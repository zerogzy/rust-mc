//! 实体编号的计数器（openspec 变更 level-identity，design.md D4）。

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// 发编号的：从 1 开始，只增不重用。几个世界要不重号，就用同一个（[`Self::share`]）。
///
/// 不能 `clone`：抄一份还是共用一个，看 [`Self::share`] 才说得清。
#[derive(Debug, Default)]
pub struct Ids(Arc<AtomicU32>);

impl Ids {
    /// 下一个编号。
    pub fn next(&self) -> u32 {
        self.0.fetch_add(1, Relaxed) + 1
    }

    /// 发出去的最后一个，还没发过是 0。
    pub fn last(&self) -> u32 {
        self.0.load(Relaxed)
    }

    /// 和这一个数同一个数的另一个。
    pub fn share(&self) -> Self {
        Self(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_ids_count_together() {
        let a = Ids::default();
        assert_eq!((a.last(), a.next(), a.last()), (0, 1, 1));
        let (b, alone) = (a.share(), Ids::default());
        assert_eq!((b.next(), a.next(), b.last(), alone.next()), (2, 3, 3, 1));
    }
}
