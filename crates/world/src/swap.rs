//! 换得掉的全局表（openspec 变更 texture-packs-out，design.md D3）。
//!
//! 读到的都是 `&'static`：换掉时旧的一份不释放，别的线程手里的引用一直有效。只在玩家换资源包时换，漏掉的有限。

use std::sync::atomic::{AtomicPtr, Ordering::*};

pub struct Swap<T: Send + Sync + 'static>(AtomicPtr<T>);

impl<T: Send + Sync + 'static> Default for Swap<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Send + Sync + 'static> Swap<T> {
    pub const fn new() -> Self {
        Self(AtomicPtr::new(std::ptr::null_mut()))
    }

    #[inline]
    pub fn get(&self) -> Option<&'static T> {
        // 指针只来自下面的 Box::leak，从不释放
        unsafe { self.0.load(Acquire).as_ref() }
    }

    /// 还没有才放进去；已经有了就扔掉 `v`。返回现在用的。
    pub fn first(&self, v: T) -> &'static T {
        let new = Box::into_raw(Box::new(v));
        match self.0.compare_exchange(std::ptr::null_mut(), new, AcqRel, Acquire) {
            Ok(_) => unsafe { &*new },
            Err(old) => {
                drop(unsafe { Box::from_raw(new) });
                unsafe { &*old }
            }
        }
    }

    /// 换成 `v`。
    pub fn replace(&self, v: T) -> &'static T {
        let new = Box::leak(Box::new(v));
        self.0.store(new, Release);
        new
    }
}

/// 照着方块外观算出来的缓存：外观换过（[`crate::visual::version`]）就重算。
pub struct PerLook<T: Send + Sync + 'static> {
    cell: Swap<(u32, T)>,
    make: fn() -> T,
}

impl<T: Send + Sync + 'static> PerLook<T> {
    pub const fn new(make: fn() -> T) -> Self {
        Self { cell: Swap::new(), make }
    }

    #[inline]
    pub fn get(&self) -> &'static T {
        let now = crate::visual::version();
        match self.cell.get() {
            Some((v, t)) if *v == now => t,
            Some(_) => &self.cell.replace((now, (self.make)())).1,
            None => &self.cell.first((now, (self.make)())).1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_wins_then_replace() {
        static S: Swap<String> = Swap::new();
        assert!(S.get().is_none());
        let a = S.first("甲".into());
        assert_eq!(S.first("乙".into()), "甲", "已经有了，后来的不算");
        S.replace("丙".into());
        assert_eq!(S.get().unwrap(), "丙");
        assert_eq!(a, "甲", "旧的引用还能用");
    }
}
