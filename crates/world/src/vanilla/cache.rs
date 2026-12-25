//! 按区块位置留着算过的东西。分片加锁，满了扔掉较早用过的一半（openspec 变更 terrain-features，design.md D2）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub(super) struct Cache<T> {
    shards: [Mutex<Shard<T>>; SHARDS],
    /// 每一片留多少个。
    keep: usize,
}

struct Shard<T> {
    map: HashMap<(i32, i32), (u64, Arc<OnceLock<Arc<T>>>)>,
    tick: u64,
}

const SHARDS: usize = 16;

impl<T> Cache<T> {
    /// 一共留 `keep` 个区块的。
    pub fn new(keep: usize) -> Self {
        Self { shards: std::array::from_fn(|_| Mutex::new(Shard { map: HashMap::new(), tick: 0 })), keep: keep / SHARDS }
    }

    /// 没有就算一个。算的时候不拿分片的锁；同一个位置只有一个线程在算，别的等它。
    /// `make` 里可以取别的缓存，但几个缓存之间只能朝一个方向取，不然会互相等。
    pub fn get(&self, cx: i32, cz: i32, make: impl FnOnce() -> T) -> Arc<T> {
        let slot = {
            let mut s = self.shards[((cx & 3) | (cz & 3) << 2) as usize].lock().unwrap();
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
                let slot = Arc::new(OnceLock::new());
                s.map.insert((cx, cz), (now, slot.clone()));
                slot
            }
        };
        slot.get_or_init(|| Arc::new(make())).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicUsize, Ordering};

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
