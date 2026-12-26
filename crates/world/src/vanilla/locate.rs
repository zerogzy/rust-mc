//! `/locate biome`：离一点最近的群系，照抄原版 26.3 `BiomeSource.findClosestBiome3d`（openspec 变更 commands-terrain，
//! design.md D6）。找不到时要查一百多万个点，所以按原版的先后切成块并行算，取最靠前的命中，结果和一个一个查相同。

use levelgen::BiomeKey;
use std::sync::atomic::{AtomicUsize, Ordering};

/// 一块几列。
const BLOCK: usize = 64;

/// `Mth.outFromOrigin`：从 `origin`（先夹进范围）起一上一下往外取，每次多 `step`。
pub(super) fn out_from_origin(origin: i32, low: i32, high: i32, step: i32) -> Vec<i32> {
    let origin = origin.clamp(low, high);
    let (mut out, mut at) = (Vec::new(), origin);
    loop {
        let far = (origin - at).abs();
        if origin - far < low && origin + far > high {
            return out;
        }
        out.push(at);
        let below = at <= origin;
        let down = origin - far - if below { step } else { 0 };
        at = if (!below || origin + far + step > high) && down >= low { down } else { origin + far + step };
    }
}

/// `BlockPos.spiralAround(ZERO, radius, EAST, SOUTH)`：从中心起一圈一圈往外的 (x, z)。
pub(super) fn spiral(radius: i32) -> Vec<(i32, i32)> {
    const DIRS: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
    let legs = 4 * radius;
    let (mut at, mut leg, mut size, mut index) = ((0, 1), -1, 0, 0);
    let mut out = Vec::with_capacity(((2 * radius + 1) * (2 * radius + 1)) as usize);
    loop {
        let (dx, dz) = DIRS[((leg + 4) % 4) as usize];
        at = (at.0 + dx, at.1 + dz);
        if index >= size {
            if leg >= legs {
                return out;
            }
            leg += 1;
            index = 0;
            size = leg / 2 + 1;
        }
        index += 1;
        out.push(at);
    }
}

/// 照 `columns`、每列照 `ys` 的先后，第一个 `wanted` 里的群系。`biome` 问的是方块坐标。
pub(super) fn closest(columns: &[(i32, i32)], ys: &[i32], wanted: &[BiomeKey], biome: impl Fn(i32, i32, i32) -> BiomeKey + Sync) -> Option<(BiomeKey, [i32; 3])> {
    let in_column = |&(x, z): &(i32, i32)| ys.iter().find_map(|&y| Some(biome(x, y, z)).filter(|b| wanted.contains(b)).map(|b| (b, [x, y, z])));
    // 多半就在附近：先在这个线程里找几块
    let near = columns.len().min(BLOCK * 4);
    if let Some(found) = columns[..near].iter().find_map(in_column) {
        return Some(found);
    }
    let rest = &columns[near..];
    let (next, best) = (AtomicUsize::new(0), AtomicUsize::new(usize::MAX));
    let work = || loop {
        let from = next.fetch_add(1, Ordering::Relaxed) * BLOCK;
        // 前面的块都已经有人在算，算到命中或者算完为止，所以停在这里不会漏掉更靠前的
        if from >= rest.len() || from >= best.load(Ordering::Relaxed) {
            return None;
        }
        let block = &rest[from..rest.len().min(from + BLOCK)];
        if let Some((i, hit)) = block.iter().enumerate().find_map(|(i, c)| Some((from + i, in_column(c)?))) {
            best.fetch_min(i, Ordering::Relaxed);
            return Some((i, hit));
        }
    };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    let hits: Vec<_> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        jobs.into_iter().filter_map(|j| j.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    hits.into_iter().min_by_key(|h| h.0).map(|h| h.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spiral_goes_east_then_south() {
        let s = spiral(2);
        assert_eq!(s[..10], [(0, 0), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1), (2, -1)]);
        assert_eq!(s.len(), 25);
        let all: std::collections::HashSet<_> = s.iter().copied().collect();
        assert_eq!(all.len(), 25);
        assert!(all.iter().all(|c| c.0.abs() <= 2 && c.1.abs() <= 2));
    }

    #[test]
    fn heights_alternate_and_stay_in_range() {
        assert_eq!(out_from_origin(64, -63, 320, 64), [64, 128, 0, 192, 256, 320]);
        assert_eq!(out_from_origin(500, 0, 10, 4), [10, 6, 2]);
        assert_eq!(out_from_origin(0, 0, 10, 4), [0, 4, 8]);
    }

    /// 并行算的和一个一个查的一样，命中在哪一块都是。
    #[test]
    fn same_as_one_by_one() {
        let (a, b) = (BiomeKey::of("minecraft:plains"), BiomeKey::of("minecraft:desert"));
        let columns = spiral(60);
        for from in [0, 3, 255, 256, 300, 5000, 14000, 20000] {
            let hot: std::collections::HashSet<_> = columns.iter().skip(from).step_by(37).copied().collect();
            let biome = |x: i32, y: i32, z: i32| if y == 2 && hot.contains(&(x, z)) { b } else { a };
            let want = columns.iter().find_map(|&(x, z)| [1, 2].into_iter().find(|&y| biome(x, y, z) == b).map(|y| (b, [x, y, z])));
            assert!(closest(&columns, &[1, 2], &[b], biome) == want, "从第 {from} 列起有");
        }
    }
}
