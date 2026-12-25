//! 按区块位置留着算过的东西。分片加锁，满了扔掉较早用过的一半（openspec 变更 terrain-features，design.md D2）。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub(super) struct Cache<T> {
    shards: [Mutex<Shard<T>>; SHARDS],
    /// 每一片留多少个。
    keep: usize,
}

struct Shard<T> {
    map: HashMap<(i32, i32), (u64, Arc<Slot<T>>)>,
    tick: u64,
}

/// 一个位置的东西。
struct Slot<T> {
    value: OnceLock<Arc<T>>,
    /// 有线程开始算了（[`Cache::get_many`] 靠它先绕开别人在算的）。
    started: AtomicBool,
}

impl<T> Slot<T> {
    fn get(&self, make: impl FnOnce() -> T) -> Arc<T> {
        self.started.store(true, Ordering::Relaxed);
        self.value.get_or_init(|| Arc::new(make())).clone()
    }
}

const SHARDS: usize = 16;

impl<T> Cache<T> {
    /// 一共留 `keep` 个区块的。
    pub fn new(keep: usize) -> Self {
        Self { shards: std::array::from_fn(|_| Mutex::new(Shard { map: HashMap::new(), tick: 0 })), keep: keep / SHARDS }
    }

    fn shard(&self, cx: i32, cz: i32) -> std::sync::MutexGuard<'_, Shard<T>> {
        self.shards[((cx & 3) | (cz & 3) << 2) as usize].lock().unwrap()
    }

    /// 这个位置的格子，没有就放一个空的；算是用了一次。
    fn slot(&self, cx: i32, cz: i32) -> Arc<Slot<T>> {
        let mut s = self.shard(cx, cz);
        s.tick += 1;
        let now = s.tick;
        if let Some(e) = s.map.get_mut(&(cx, cz)) {
            e.0 = now;
            e.1.clone()
        } else {
            if s.map.len() >= self.keep {
                let mut ticks: Vec<u64> = s.map.values().map(|e| e.0).collect();
                let mid = ticks.len() / 2;
                let cut = *ticks.select_nth_unstable(mid).1;
                s.map.retain(|_, e| e.0 >= cut);
            }
            let slot = Arc::new(Slot { value: OnceLock::new(), started: AtomicBool::new(false) });
            s.map.insert((cx, cz), (now, slot.clone()));
            slot
        }
    }

    /// 没有就算一个。算的时候不拿分片的锁；同一个位置只有一个线程在算，别的等它。
    /// `make` 里可以取别的缓存，但几个缓存之间只能朝一个方向取，不然会互相等。
    /// `make` 里要用别的缓存里还没算的东西时，先在外面用 [`Cache::get_many`] 备好：占着这个位置去等别的位置，
    /// 等这个位置的线程就跟着一起等，几个线程会排成一串（openspec 变更 feature-borders，bench.md）。
    pub fn get(&self, cx: i32, cz: i32, make: impl FnOnce() -> T) -> Arc<T> {
        self.slot(cx, cz).get(make)
    }

    /// 已经算好的才给：不算，也不等。
    pub fn peek(&self, cx: i32, cz: i32) -> Option<Arc<T>> {
        let mut s = self.shard(cx, cz);
        s.tick += 1;
        let now = s.tick;
        let e = s.map.get_mut(&(cx, cz))?;
        let v = e.1.value.get()?.clone();
        e.0 = now;
        Some(v)
    }

    /// 一批一起要，次序同 `keys`。还没人算的自己先算，别人正在算的放到最后再等：等的时候那个线程在干活，自己也没闲着。
    pub fn get_many(&self, keys: &[(i32, i32)], make: impl Fn(i32, i32) -> T) -> Vec<Arc<T>> {
        let slots: Vec<Arc<Slot<T>>> = keys.iter().map(|&(x, z)| self.slot(x, z)).collect();
        let mut out: Vec<Option<Arc<T>>> = slots.iter().map(|s| s.value.get().cloned()).collect();
        for ((slot, &(x, z)), v) in slots.iter().zip(keys).zip(&mut out) {
            if v.is_none() && !slot.started.swap(true, Ordering::Relaxed) {
                *v = Some(slot.get(|| make(x, z)));
            }
        }
        slots.iter().zip(keys).zip(out).map(|((slot, &(x, z)), v)| v.unwrap_or_else(|| slot.get(|| make(x, z)))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::atomic::AtomicUsize;

    /// 八个线程同时要同一个，只算一次。
    #[test]
    fn computed_once() {
        let (cache, made, start) = (Cache::new(64), AtomicUsize::new(0), Barrier::new(8));
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    start.wait();
                    let v = cache.get(3, -5, || {
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        made.fetch_add(1, Ordering::Relaxed)
                    });
                    assert_eq!(*v, 0);
                });
            }
        });
        assert_eq!(made.into_inner(), 1);
    }

    /// 没算过的 `peek` 不给也不算；算好了才给。
    #[test]
    fn peek_never_computes() {
        let cache = Cache::new(64);
        assert!(cache.peek(1, 2).is_none());
        assert_eq!(*cache.get(1, 2, || 7), 7);
        assert_eq!(cache.peek(1, 2).as_deref(), Some(&7));
        assert!(cache.peek(2, 1).is_none());
    }

    /// 一批里别人正在算的那个放到最后等：别人还没算完，这一批里别的已经算了。
    #[test]
    fn busy_ones_wait_last() {
        let cache = Cache::new(64);
        let (inside, release) = (Barrier::new(2), Barrier::new(2));
        let made = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            s.spawn(|| {
                cache.get(0, 0, || {
                    inside.wait();
                    release.wait();
                    100
                });
            });
            inside.wait(); // 另一个线程已经占着 (0, 0) 在算
            s.spawn(|| {
                let all = cache.get_many(&[(0, 0), (1, 0), (2, 0)], |x, _| {
                    made.lock().unwrap().push(x);
                    if x == 2 {
                        release.wait(); // 这一批里别的都算完了，才放那个线程走
                    }
                    x
                });
                assert_eq!(all.iter().map(|v| **v).collect::<Vec<_>>(), [100, 1, 2], "次序同 keys；(0, 0) 用的是别人算的");
            });
        });
        assert_eq!(made.into_inner().unwrap(), [1, 2], "(0, 0) 没有再算一遍");
    }

    /// 满了扔掉一半，最近用过的还在。
    #[test]
    fn old_ones_are_dropped() {
        let cache = Cache::new(16 * 8);
        // 都落在同一片
        for i in 0..8 {
            cache.get(i * 4, 0, || i);
        }
        cache.get(0, 0, || unreachable!("还没满，应该留着"));
        cache.get(8 * 4, 0, || 8);
        cache.get(0, 0, || unreachable!("刚用过，应该留着"));
        assert_eq!(*cache.get(4, 0, || 100), 100, "最早的应该扔掉了");
    }
}
