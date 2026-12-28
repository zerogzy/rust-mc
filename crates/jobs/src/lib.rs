//! CPU 拓扑（大小核）与任务池。
//!
//! - `fast` 池：放在大核上，处理离玩家近、要尽快出结果的活（近处网格化、光照）。
//! - `background` 池：放在小核上，处理吞吐型的活（远处生成、压缩、存盘）。
//!   没有小核的 CPU 上，background 池不绑核，线程数取大核的四分之一。
//!
//! 渲染线程和世界逻辑线程各占一个大核，所以 fast 池比大核逻辑线程数少 2。

use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Topology {
    /// 大核上的逻辑处理器（Windows 上是 CPU Set ID）。
    pub performance: Vec<u32>,
    /// 小核上的逻辑处理器。
    pub efficiency: Vec<u32>,
    /// 是否真的读到了大小核信息（读不到时全部当大核）。
    pub detected: bool,
}

impl Topology {
    pub fn logical(&self) -> usize {
        self.performance.len() + self.efficiency.len()
    }
}

pub fn topology() -> Topology {
    #[cfg(windows)]
    if let Some(t) = win::topology() {
        return t;
    }
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) as u32;
    Topology { performance: (0..n).collect(), efficiency: Vec::new(), detected: false }
}

/// 把当前线程限定在给定的逻辑处理器上。拿不到拓扑信息时什么都不做。
pub fn pin_current_thread(topo: &Topology, ids: &[u32]) {
    if !topo.detected || ids.is_empty() {
        return;
    }
    #[cfg(windows)]
    win::pin(ids);
}

pub struct Pools {
    pub fast: rayon::ThreadPool,
    pub background: rayon::ThreadPool,
    pub fast_threads: usize,
    pub background_threads: usize,
}

impl Pools {
    /// `fast` 池里几条线程一起做，一条线程一次做 `batch` 个，结果照 `items` 的先后。调用的线程等到全部做完。
    pub fn fast_map<T: Sync, R: Send>(&self, items: &[T], batch: usize, work: impl Fn(&[T]) -> R + Sync) -> Vec<R> {
        use rayon::prelude::*;
        self.fast.install(|| items.par_chunks(batch).map(&work).collect())
    }

    /// `fast` 池里几条线程一起做，每个 `item` 做一次。调用的线程等到全部做完。
    pub fn fast_each<T: Send>(&self, items: &mut [T], work: impl Fn(&mut T) + Sync) {
        use rayon::prelude::*;
        self.fast.install(|| items.par_iter_mut().for_each(&work));
    }
}

/// `fast` 池正好 `threads` 条线程、都不绑核的一套，给测试比"和线程数无关"用。
pub fn pools_of(threads: usize) -> Pools {
    let pool = |n| rayon::ThreadPoolBuilder::new().num_threads(n).build().expect("创建线程池失败");
    Pools { fast: pool(threads), background: pool(1), fast_threads: threads, background_threads: 1 }
}

pub fn build_pools(topo: &Topology) -> Pools {
    let fast_threads = topo.performance.len().saturating_sub(2).max(1);
    let (background_threads, bg_ids) = if topo.efficiency.is_empty() {
        ((topo.performance.len() / 4).max(1), Vec::new())
    } else {
        (topo.efficiency.len(), topo.efficiency.clone())
    };

    let t = topo.clone();
    let fast = rayon::ThreadPoolBuilder::new()
        .num_threads(fast_threads)
        .thread_name(|i| format!("fast-{i}"))
        .start_handler(move |_| pin_current_thread(&t, &t.performance))
        .build()
        .expect("创建 fast 线程池失败");

    let t = topo.clone();
    let background = rayon::ThreadPoolBuilder::new()
        .num_threads(background_threads)
        .thread_name(|i| format!("background-{i}"))
        .start_handler(move |_| pin_current_thread(&t, &bg_ids))
        .build()
        .expect("创建 background 线程池失败");

    Pools { fast, background, fast_threads, background_threads }
}

#[cfg(windows)]
mod win {
    use super::Topology;
    use windows_sys::Win32::System::SystemInformation::{GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetCurrentThread, SetThreadSelectedCpuSets};

    pub fn topology() -> Option<Topology> {
        unsafe {
            let process = GetCurrentProcess();
            let mut len = 0u32;
            GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut len, process, 0);
            if len == 0 {
                return None;
            }
            // 用 u64 缓冲保证 8 字节对齐。
            let mut buf = vec![0u64; (len as usize).div_ceil(8)];
            if GetSystemCpuSetInformation(buf.as_mut_ptr().cast(), len, &mut len, process, 0) == 0 {
                return None;
            }
            let base = buf.as_ptr().cast::<u8>();
            let mut sets = Vec::new();
            let mut off = 0usize;
            while off < len as usize {
                let info = std::ptr::read_unaligned(base.add(off).cast::<SYSTEM_CPU_SET_INFORMATION>());
                if info.Size == 0 {
                    break;
                }
                if info.Type == 0 {
                    let c = info.Anonymous.CpuSet;
                    sets.push((c.Id, c.EfficiencyClass));
                }
                off += info.Size as usize;
            }
            if sets.is_empty() {
                return None;
            }
            // EfficiencyClass 越大越快；最大的那一档算大核，其余算小核。
            let top = sets.iter().map(|s| s.1).max().unwrap();
            let performance = sets.iter().filter(|s| s.1 == top).map(|s| s.0).collect();
            let efficiency = sets.iter().filter(|s| s.1 != top).map(|s| s.0).collect();
            Some(Topology { performance, efficiency, detected: true })
        }
    }

    pub fn pin(ids: &[u32]) {
        unsafe {
            SetThreadSelectedCpuSets(GetCurrentThread(), ids.as_ptr(), ids.len() as u32);
        }
    }
}
