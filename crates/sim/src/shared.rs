//! 内容相同的只存一份，没人用了就释放（openspec 变更 item-data-ownership，design.md D1、D2）。物品带的数据用。
//!
//! 每种数据一张表：内容的散列 → 弱引用。活着的里面内容相同的只有一份，所以比指针就是比内容。

use hashbrown::HashTable;
use std::hash::{BuildHasher, Hash, Hasher, RandomState};
use std::ops::Deref;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Weak};

/// 能共享的一种数据。
pub(crate) trait Kind: Sized + Send + Sync + 'static {
    /// 这种数据的表。
    fn table() -> &'static Table<Self>;
    /// 内容相同。
    fn same(&self, o: &Self) -> bool;
    /// 内容相同的要写得一样。
    fn feed(&self, h: &mut impl Hasher);
}

const SHARDS: usize = 16;

type Shard<T> = HashTable<(u64, Weak<Node<T>>)>;

pub(crate) struct Table<T: Kind>([Mutex<Shard<T>>; SHARDS]);

impl<T: Kind> Table<T> {
    pub const fn new() -> Self {
        Self([const { Mutex::new(HashTable::new()) }; SHARDS])
    }

    fn shard(&self, hash: u64) -> MutexGuard<'_, Shard<T>> {
        // 表里面用低位和最高的 7 位
        self.0[(hash >> 48) as usize % SHARDS].lock().unwrap_or_else(|e| e.into_inner())
    }

    /// 表里有几条。
    pub fn live(&self) -> usize {
        self.0.iter().map(|s| s.lock().unwrap_or_else(|e| e.into_inner()).len()).sum()
    }

    /// 活着的里面有没有这样的。
    pub fn any(&self, f: impl Fn(&T) -> bool) -> bool {
        self.0.iter().any(|s| {
            // 同 `Shared::new`：放开锁以后才丢
            let all: Vec<_> = s.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(|(_, w)| w.upgrade()).collect();
            all.iter().any(|n| f(&n.value))
        })
    }
}

struct Node<T: Kind> {
    hash: u64,
    value: T,
}

impl<T: Kind> Drop for Node<T> {
    fn drop(&mut self) {
        // `value` 里的别的共享数据在这以后才释放，这时锁已经放开
        let me: *const Self = self;
        // 强引用到 0 以后、走到这里以前，别的线程可能换上了新的一条，那条不能删
        if let Ok(e) = T::table().shard(self.hash).find_entry(self.hash, |(_, w)| std::ptr::eq(w.as_ptr(), me)) {
            e.remove();
        }
    }
}

/// 共享的一份。相等是同一份；散列按内容算，释放以后再造一份一样的还是同一个数，所以能拿来当缓存的键。
pub(crate) struct Shared<T: Kind>(Arc<Node<T>>);

impl<T: Kind> Shared<T> {
    pub fn new(value: T) -> Self {
        static KEYS: LazyLock<RandomState> = LazyLock::new(RandomState::new);
        let mut h = KEYS.build_hasher();
        value.feed(&mut h);
        Self::with_hash(value, h.finish())
    }

    fn with_hash(value: T, hash: u64) -> Self {
        // 拿出来又不是的，可能正好成了最后一份：在锁里丢掉它会再锁同一片，卡死
        let mut spare = Vec::new();
        let mut shard = T::table().shard(hash);
        for (h, w) in shard.iter_hash(hash) {
            if *h != hash {
                continue;
            }
            // 正在释放的拿不到，当没有
            let Some(n) = w.upgrade() else { continue };
            if n.value.same(&value) {
                drop(shard);
                return Self(n);
            }
            spare.push(n);
        }
        let n = Arc::new(Node { hash, value });
        shard.insert_unique(hash, (hash, Arc::downgrade(&n)), |(h, _)| *h);
        drop(shard);
        Self(n)
    }
}

impl<T: Kind> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Kind> PartialEq for Shared<T> {
    fn eq(&self, o: &Self) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

impl<T: Kind> Eq for Shared<T> {}

impl<T: Kind> Hash for Shared<T> {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0.hash.hash(h);
    }
}

impl<T: Kind> Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// 散列都一样，全挤在一条链上。
    struct Same(u32);
    impl Kind for Same {
        fn table() -> &'static Table<Self> {
            static T: Table<Same> = Table::new();
            &T
        }
        fn same(&self, o: &Self) -> bool {
            self.0 == o.0
        }
        fn feed(&self, _: &mut impl Hasher) {}
    }

    /// 强引用到 0、还没把自己从表里拿掉的时候，别人又造了一份同样的：旧的只删自己那条。
    #[test]
    fn dying_node_leaves_the_new_one() {
        let old = Node { hash: 5, value: Same(1) };
        // 表里已经是别人换上的那条，旧的这时才走到 drop
        let new = Shared::with_hash(Same(1), 5);
        drop(old);
        assert!(Shared::with_hash(Same(1), 5) == new, "新的那条还在表里");
        drop(new);
        assert!(!Same::table().any(|v| v.0 == 1), "没人拿着就没了");
    }

    /// 查找时拿到的别的内容正好成了最后一份：不能在锁里丢。
    struct Slow(u32);
    static LOOKING: AtomicUsize = AtomicUsize::new(0);
    static LAST: Mutex<Option<Shared<Slow>>> = Mutex::new(None);
    impl Kind for Slow {
        fn table() -> &'static Table<Self> {
            static T: Table<Slow> = Table::new();
            &T
        }
        fn same(&self, o: &Self) -> bool {
            // 正比着的时候外面那份没了，手里升上来的成了最后一份
            LOOKING.fetch_add(1, Ordering::Relaxed);
            drop(LAST.lock().unwrap().take());
            self.0 == o.0
        }
        fn feed(&self, _: &mut impl Hasher) {}
    }

    #[test]
    fn last_one_found_while_looking_is_dropped_after_unlocking() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            *LAST.lock().unwrap() = Some(Shared::with_hash(Slow(1), 9));
            let two = Shared::with_hash(Slow(2), 9);
            let _ = tx.send((two.0.value.0, LOOKING.load(Ordering::Relaxed), Slow::table().live()));
        });
        let got = rx.recv_timeout(std::time::Duration::from_secs(20)).expect("卡死了：在锁里丢了最后一份");
        assert_eq!(got, (2, 1, 1), "比过一次，表里只剩新的");
    }
}
