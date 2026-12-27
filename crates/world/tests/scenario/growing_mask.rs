//! 等价测试：改方块以后 `ChunkStore::growing`（哪些区段里有会随机变化的方块）只重看改到的那一段，
//! 要和从头把整列看一遍一样。
//!
//! - `mask_matches_a_full_scan_after_every_edit`：很长一串随机改动，每一步之后比附近每一列
//! - `mask_reaches_the_highest_section`：0 到 2047 的世界，最低和最高一段（第 127 位）
//!
//! 期望值照方块的 `RANDOM_TICK` 标志自己算。地形是测试自己的 [`Ores`]（地底埋着还没放的红石矿），不读本机的 jar。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use world::blocks::flag;
use world::chunks::ChunkStore;
use world::generator::{ChunkGenerator, DimensionType, LevelStem};
use world::section::Section;
use world::terrain_gen::{Ground, Terrain, buried};
use world::{AIR, BEDROCK, BlockId, Column, DIRT, GRASS, Identifier, LevelHeight, STONE, SectionBlocks, id_of, reg};

type Key = (i32, i32);
type Edit = ([i32; 3], BlockId);

/// 等加载完最多等多久。只是防止卡死。
const WAIT: Duration = Duration::from_secs(60);

fn id(name: &str) -> BlockId {
    id_of(name).unwrap_or_else(|| panic!("没有方块 {name}"))
}

fn ticks(id: BlockId) -> bool {
    reg().state(id).flag(flag::RANDOM_TICK)
}

/// 固定种子的随机数（SplitMix64）。
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ z >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ z >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ z >> 31
    }

    /// 0 到 `n` - 1。
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// `lo` 到 `hi` - 1。
    fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + self.below((hi - lo) as usize) as i32
    }

    fn of<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len())]
    }
}

// ---------------- 地形 ----------------

const MIN_Y: i32 = -64;
const ROWS: i32 = 128;
/// 最低几段是埋着的（y −64..−16）。
const HIDDEN: usize = 3;
/// 埋着的矿。原版只有亮着的红石矿才会随机变化（`RedStoneOreBlock.isRandomlyTicking`），真的地形里放的是不亮的。
const ORE: &str = "redstone_ore[lit=true]";

/// 地底三段埋着，挖到附近才放出零星几块 [`ORE`]，有的段一块也没有；地面是泥土，有的列有一格草。
struct Ores;

impl ChunkGenerator for Ores {
    fn column(&self, cx: i32, cz: i32, _open: u128) -> Option<Arc<Column>> {
        let mut c = Column::with_height(LevelHeight::new(MIN_Y, ROWS).unwrap());
        // 全世界共用的那两份实心地底，超平坦的头两段就是
        let flat = Terrain::flat().column(0, 0, 0).unwrap();
        for i in 0..HIDDEN {
            c.sections[i] = flat.sections[i.min(1)].clone();
            assert!(buried(&c.sections[i]), "前提：第 {i} 段是埋着的");
        }
        c.tops = Some([4; 9]);
        for i in 0..256usize {
            let (x, z) = (i & 15, i >> 4);
            (-16..4).for_each(|y| c.set(x, y, z, STONE));
            c.set(x, 4, z, DIRT);
        }
        if (cx + cz) & 1 == 0 {
            c.set(5, 4, 9, GRASS);
        }
        Some(Arc::new(c))
    }

    fn grounds(&self, _: i32, _: i32, _: i32, _: usize) -> Option<Vec<Ground>> {
        None
    }

    fn unearth(&self, col: &mut Column, cx: i32, cz: i32, which: u128) -> u128 {
        let ore = id(ORE);
        let mut done = 0;
        for s in (0..HIDDEN).filter(|s| which >> s & 1 != 0) {
            if !buried(&col.sections[s]) {
                continue;
            }
            let mut r = Random(((cx as u32 as u64) << 32 | cz as u32 as u64) ^ (s as u64) << 60);
            // 0 到 3 块，不放在最底下那层
            let ores: Vec<usize> = (0..r.below(4)).map(|_| 256 + r.below(3840)).collect();
            let of = |k: usize| match k {
                0..256 if s == 0 => BEDROCK,
                _ if ores.contains(&k) => ore,
                _ => STONE,
            };
            col.sections[s] = Some(Arc::new(Section::from_fn(of)));
            done |= 1 << s;
        }
        done
    }
}

fn ores() -> Terrain {
    let name = Identifier::of("rmc_test", "ores").unwrap();
    let dimension = DimensionType::new(name, MIN_Y, ROWS).unwrap();
    Terrain::new(name, LevelStem { dimension, generator: name, settings: Default::default() }, Box::new(Ores))
}

/// 原点周围 `r` 列的方框。
fn square(r: i32) -> Vec<Key> {
    (-r..=r).flat_map(|z| (-r..=r).map(move |x| (x, z))).collect()
}

/// 建好、等 `need` 里的列都到了。之后不再调 `update`，世界只由测试改。
fn store(terrain: Terrain, view: i32, need: &[Key]) -> ChunkStore {
    let mut s = ChunkStore::new(Arc::new(terrain), view, Arc::new(jobs::build_pools(&jobs::topology())));
    let start = Instant::now();
    while !need.iter().all(|&(x, z)| s.column(x, z).is_some()) {
        assert!(start.elapsed() < WAIT, "等地形加载完，超时");
        s.update((0, 0), (0.0, 0.0));
        std::thread::sleep(Duration::from_millis(2));
    }
    s
}

// ---------------- 期望值 ----------------

/// 从头把一列逐格看一遍。
fn scan(col: &Column) -> u128 {
    col.sections.iter().enumerate().fold(0, |m, (i, s)| m | (s.as_ref().is_some_and(|s| s.iter().any(|&b| ticks(b))) as u128) << i)
}

/// 同 [`scan`]，看过、没变的区段不再看。手里一直拿着看过的那份 `Arc`，它的内容就不会原地被改，指针一样就是没变。
#[derive(Default)]
struct Scan(HashMap<(Key, usize), (SectionBlocks, bool)>);

impl Scan {
    fn mask(&mut self, store: &ChunkStore, key: Key) -> u128 {
        let col = store.column(key.0, key.1).unwrap();
        let mut m = 0;
        for (i, s) in col.sections.iter().enumerate() {
            let Some(s) = s else { continue };
            let hit = match self.0.get(&(key, i)) {
                Some((old, hit)) if Arc::ptr_eq(old, s) => *hit,
                _ => {
                    let hit = s.iter().any(|&b| ticks(b));
                    self.0.insert((key, i), (s.clone(), hit));
                    hit
                }
            };
            m |= (hit as u128) << i;
        }
        m
    }
}

/// 这一列里会随机变化的格子，世界坐标。
fn ticking(store: &ChunkStore, key: Key) -> Vec<[i32; 3]> {
    let col = store.column(key.0, key.1).unwrap();
    let mut v = Vec::new();
    for (i, s) in col.sections.iter().enumerate() {
        let Some(s) = s else { continue };
        for (k, _) in s.iter().enumerate().filter(|c| ticks(*c.1)) {
            v.push([key.0 * 16 + (k & 15) as i32, col.height.section_y(i) * 16 + (k >> 8) as i32, key.1 * 16 + (k >> 4 & 15) as i32]);
        }
    }
    v
}

fn at(store: &ChunkStore, [x, y, z]: [i32; 3]) -> BlockId {
    store.column(x >> 4, z >> 4).unwrap().get((x & 15) as usize, y, (z & 15) as usize)
}

// ---------------- 随机改动 ----------------

struct Kinds {
    /// 会随机变化的。
    live: Vec<BlockId>,
    /// 不会的；有几种和上面是同一个方块的另一个状态。
    still: Vec<BlockId>,
}

/// 中间 3×3 列里随便改一格。拿掉的比放上的多，每段里通常只剩几格会变的。
fn edit(r: &mut Random, store: &ChunkStore, kinds: &Kinds) -> Edit {
    let key = (r.range(-1, 2), r.range(-1, 2));
    let (x, z) = (key.0 * 16 + r.range(0, 16), key.1 * 16 + r.range(0, 16));
    let what = r.below(10);
    if let 2..=7 = what {
        let cells = ticking(store, key);
        if !cells.is_empty() {
            let p = r.of(&cells);
            if what < 7 {
                return (p, r.of(&kinds.still));
            }
            // 换成另一种会变的
            let now = at(store, p);
            let others: Vec<BlockId> = kinds.live.iter().copied().filter(|&b| b != now).collect();
            return (p, r.of(&others));
        }
    }
    match what {
        // 挖地底
        8 => ([x, r.range(MIN_Y, -8), z], if r.below(4) == 0 { r.of(&kinds.live) } else { AIR }),
        // 区段和世界的边上，含超出范围的
        9 => ([x, r.of(&[MIN_Y - 1, MIN_Y, -17, -16, -1, 0, 15, 16, 63, 64]), z], if r.below(2) == 0 { r.of(&kinds.live) } else { r.of(&kinds.still) }),
        _ => ([x, r.range(-16, 64), z], r.of(&kinds.live)),
    }
}

/// 每种情形出现过几次。
#[derive(Default, Debug)]
struct Seen {
    /// 一段里放上第一格。
    first: usize,
    /// 一段里去掉最后一格。
    last: usize,
    /// 去掉一格，这段里还有别的。
    some_left: usize,
    /// 一种换成另一种。
    swapped: usize,
    /// 旁边的矿露出来：同一列别的段、别的列。
    ore_here: usize,
    ore_beside: usize,
    /// 同一批里放上又拿掉。
    undone: usize,
}

#[test]
fn mask_matches_a_full_scan_after_every_edit() {
    let live = ["grass_block", ORE, "wheat[age=3]", "oak_leaves[distance=7,persistent=false]"].map(id).to_vec();
    let still = vec![AIR, DIRT, STONE, id("redstone_ore[lit=false]"), id("wheat[age=7]"), id("oak_leaves[distance=3,persistent=false]")];
    assert!(live.iter().all(|&b| ticks(b)), "前提：这些都会随机变化");
    assert!(!still.iter().any(|&b| ticks(b)), "前提：这些都不会");
    let kinds = Kinds { live, still };

    // 改 3×3 列，周围一圈的矿也会露出来
    let keys = square(2);
    let mut s = store(ores(), 3, &keys);
    let h = s.height();
    let hidden = keys.iter().flat_map(|k| s.column(k.0, k.1).unwrap().sections.clone()).filter(buried).count();
    assert_eq!(hidden, keys.len() * HIDDEN, "前提：开始时地底都埋着");

    let mut check = Scan::default();
    let mut seen = Seen::default();
    let mut r = Random(2026);
    // 先问一遍：记着的值从这里起只靠改动更新
    let mut before: HashMap<Key, u128> = HashMap::new();
    for &k in &keys {
        let m = s.growing(k.0, k.1);
        assert_eq!(m, check.mask(&s, k), "还没改时，列 {k:?}");
        before.insert(k, m);
    }
    for step in 0..3000 {
        let mut list = vec![edit(&mut r, &s, &kinds)];
        if r.below(4) == 0 {
            (0..1 + r.below(4)).for_each(|_| list.push(edit(&mut r, &s, &kinds)));
            if r.below(3) == 0 {
                let p = [r.range(-16, 32), r.range(0, 64), r.range(-16, 32)];
                list.extend([(p, r.of(&kinds.live)), (p, AIR)]);
                seen.undone += 1;
            }
        }
        let was = at(&s, list[0].0);
        s.set_blocks(&list);

        let mut after = HashMap::new();
        for &k in &keys {
            let (got, want) = (s.growing(k.0, k.1), check.mask(&s, k));
            assert_eq!(got, want, "第 {step} 步改了 {list:?} 以后，列 {k:?}：记着的 {got:b}，从头算 {want:b}，改之前 {:b}", before[&k]);
            after.insert(k, want);
        }

        // 只改一格的步子好认是哪种情形
        if let [([x, y, z], id)] = list[..]
            && let Some(i) = h.index(y >> 4)
        {
            let key = (x >> 4, z >> 4);
            let bit = |m: &HashMap<Key, u128>| m[&key] >> i & 1 != 0;
            match (ticks(was), ticks(id)) {
                (false, true) => seen.first += (!bit(&before) && bit(&after)) as usize,
                (true, false) if bit(&after) => seen.some_left += 1,
                (true, false) => seen.last += 1,
                (true, true) => seen.swapped += (was != id) as usize,
                _ => {}
            }
            seen.ore_here += (after[&key] & !before[&key] & !(1 << i) != 0) as usize;
            seen.ore_beside += keys.iter().any(|k| *k != key && after[k] & !before[k] != 0) as usize;
        }
        before = after;
    }
    let Seen { first, last, some_left, swapped, ore_here, ore_beside, undone } = seen;
    assert!([first, last, some_left, swapped, ore_here, ore_beside, undone].iter().all(|&n| n > 0), "前提：每种情形都出现过：{seen:?}");

    // 最后不靠记着的，全部再看一遍
    for k in keys {
        assert_eq!(s.growing(k.0, k.1), scan(&s.column(k.0, k.1).unwrap()), "最后，列 {k:?}");
    }
}

#[test]
fn mask_reaches_the_highest_section() {
    let mut s = store(Terrain::flat(), 1, &[(0, 0)]);
    let top = s.height().max_y();
    assert_eq!(top, 2047, "前提：最高一段是第 127 位");
    // 地面的草在第 3 段
    assert_eq!(s.growing(0, 0), 1 << 3);
    for (p, id, want) in [
        ([4, top, 4], GRASS, 1 << 127 | 1 << 3),
        ([5, 0, 5], GRASS, 1 << 127 | 1 << 3 | 1),
        ([4, top, 4], AIR, 1 << 3 | 1),
        ([5, 0, 5], DIRT, 1 << 3),
    ] {
        assert!(s.set_blocks(&[(p, id)]), "{p:?} 真的改了");
        assert_eq!(s.growing(0, 0), want, "改了 {p:?} 以后");
        assert_eq!(scan(&s.column(0, 0).unwrap()), want, "从头算，改了 {p:?} 以后");
    }
}
