// 照 fastutil 8.5.18 it/unimi/dsi/fastutil/longs/LongOpenHashSet.java 的行为写
//! 同一个区块里同一种结构的几个起点放的先后。原版把起点的区块记在 `LongOpenHashSet` 里
//! （`ChunkAccess.addReferenceForStructure`），放的时候照它的遍历次序来（`StructureManager.fillStartsForStructure`）；
//! 几个起点共用一个随机数，先后不同，箱子的种子和地物片就不同（openspec 变更 vanilla-extra-villages，design.md D2）。

/// 把 `starts`（照 `ChunkGenerator.createReferences` 记的先后：x 从小到大、再 z）排成遍历的次序。
pub fn sort<T>(starts: Vec<T>, chunk: impl Fn(&T) -> [i32; 2]) -> Vec<T> {
    if starts.len() < 2 {
        return starts;
    }
    let keys: Vec<u64> = starts.iter().map(|s| pack(chunk(s))).collect();
    // 每一格放的是 `starts` 的下标加一，0 是空的；键是 0 的单独记，遍历时最先
    let mut table = vec![0usize; 32];
    let mut zero = None;
    for (i, key) in keys.iter().enumerate() {
        if *key == 0 {
            zero = Some(i);
        } else {
            insert(&mut table, &keys, i + 1);
        }
        // 装满四分之三就翻倍，从后往前重新放
        if i >= table.len() / 4 * 3 {
            let mut bigger = vec![0usize; table.len() * 2];
            table.iter().rev().filter(|n| **n != 0).for_each(|n| insert(&mut bigger, &keys, *n));
            table = bigger;
        }
    }
    let mut starts: Vec<Option<T>> = starts.into_iter().map(Some).collect();
    let order = zero.into_iter().chain(table.into_iter().rev().filter(|n| *n != 0).map(|n| n - 1));
    order.filter_map(|i| starts[i].take()).collect()
}

/// `ChunkPos.pack`。
fn pack([x, z]: [i32; 2]) -> u64 {
    x as u32 as u64 | (z as u32 as u64) << 32
}

fn insert(table: &mut [usize], keys: &[u64], n: usize) {
    // `HashCommon.mix`
    let h = keys[n - 1].wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let h = h ^ h >> 32;
    let mut at = (h ^ h >> 16) as usize & (table.len() - 1);
    while table[at] != 0 {
        at = (at + 1) & (table.len() - 1);
    }
    table[at] = n;
}

#[cfg(test)]
mod tests {
    /// 参考次序用官方 26.3 带的 fastutil-8.5.18.jar 跑出来：照左边的先后 `add`，再遍历。
    #[test]
    fn matches_fastutil() {
        let cases = [
            ("0,0 9,0", "0,0 9,0"),
            ("-38,11 -29,-32", "-29,-32 -38,11"),
            ("-9,20 -5,-29", "-9,20 -5,-29"),
            (
                "-2,-1 -2,0 -2,1 -2,2 -1,-1 -1,0 -1,1 -1,2 0,-1 0,0 0,1 0,2 1,-1 1,0 1,1 1,2 2,-1 2,0 2,1 2,2",
                "0,0 0,1 0,-1 -1,2 1,-1 -1,0 1,2 -1,1 1,1 1,0 -1,-1 -2,1 2,-1 2,2 2,1 -2,0 2,0 -2,2 -2,-1 0,2",
            ),
            // 30 个，中途翻倍一次
            (
                "-40,-3 -37,-35 -35,-30 -35,19 -32,12 -28,-33 -22,-15 -20,-11 -17,5 -15,1 -15,40 -11,-5 -10,-25 -3,18 -1,-7 1,31 2,-18 5,-30 12,14 15,17 15,35 16,-5 20,3 25,-16 26,28 30,-2 33,-1 34,38 36,-4 40,-5",
                "-40,-3 20,3 -37,-35 12,14 30,-2 -15,1 -15,40 -17,5 2,-18 15,35 36,-4 5,-30 -28,-33 -22,-15 -10,-25 -32,12 1,31 33,-1 -3,18 -1,-7 16,-5 26,28 15,17 -11,-5 40,-5 -35,19 -35,-30 25,-16 -20,-11 34,38",
            ),
        ];
        for (given, wanted) in cases {
            let list: Vec<&str> = given.split(' ').collect();
            let chunk = |s: &&str| {
                let (x, z) = s.split_once(',').unwrap();
                [x.parse().unwrap(), z.parse().unwrap()]
            };
            assert_eq!(super::sort(list, chunk).join(" "), wanted, "放进去的先后：{given}");
        }
    }
}
