//! shaderpack-pipeline 能力在 world 层的场景测试（规格
//! `openspec/changes/shaderpack-pipeline/specs/shaderpack-pipeline/spec.md`）：
//! 「大面拆成一格一格」和「网格数据不变」；后面几个 `打开后…` 守光影包网格的其他几处不同（叠加层、树叶、水面、树冠）。
//!
//! 单独成一个程序：`mesh::set_split` 是全局开关，打开时别的网格测试的结果会变。里面的测试用 [`split`] 拿着锁改，放手时恢复成关。
//!
//! 外观不读 jar：[`looks`] 自己造一份小的，材质、四边形编号都是写死的，以后注册表加方块不影响哈希。
//! 除了石头、泥土，还有带叠加层的草方块、挖洞的玻璃、半透明的染色玻璃、树叶（带树叶片）、圆枝、楼梯、
//! 随机偏移的矮草、带半透明四边形的蜂蜜块；水用注册表里真的水。

use std::sync::{Mutex, MutexGuard};
use world::blocks::{Lcg, reg};
use world::branch::{self, Branch};
use world::mesh::{BUCKETS, FLUID_BIT, MODEL_BIT, OVERLAY_BIT, P, SectionMesh, WIDE_BIT, mesh_section, pidx, set_split};
use world::visual::{self, Choice, DETAIL, Entry, Look, Material, NONE, PLAIN, Quad, mflag, visuals};
use world::{AIR, BlockId, DIRT, GRASS, STONE};

static LOCK: Mutex<()> = Mutex::new(());

/// 拿着它时开关归自己管；放手（包括断言失败）时关掉。
struct Split(#[allow(dead_code)] MutexGuard<'static, ()>);

impl Drop for Split {
    fn drop(&mut self) {
        set_split(false);
    }
}

fn split(on: bool) -> Split {
    let g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    set_split(on);
    Split(g)
}

fn id(name: &str) -> BlockId {
    reg().default_of(name).unwrap_or_else(|| panic!("注册表里没有 {name}"))
}

// 材质编号
const FAR_WATER: u16 = 0;
const STONE_A: u16 = 1;
const STONE_B: u16 = 2;
const DIRT_M: u16 = 3;
const GRASS_SIDE: u16 = 4;
const GRASS_TOP: u16 = 5;
const GLASS: u16 = 6;
const STAINED: u16 = 7;
const LEAVES: u16 = 8;

/// 装上这个测试用的外观（整个程序只有第一次起作用，每次给的都一样）。
fn looks() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let r = reg();
        let mut v = visual::fallback();
        let mat = |base: u32, overlay: u32, flags: u32| Material { base, overlay, flags, tint: [1.0; 3] };
        const NO: u32 = u32::MAX;
        v.materials = vec![
            mat(0, NO, 0),
            mat(1, NO, 0),
            mat(1, NO, mflag::MIRROR),
            mat(2, NO, 0),
            mat(3, 4, mflag::TINT_OVER),
            mat(5, NO, mflag::TINT_BASE),
            mat(6, NO, mflag::CUTOUT),
            mat(7, NO, mflag::TRANSLUCENT),
            mat(8, NO, mflag::LEAF),
        ];
        v.far_water = FAR_WATER;
        v.fluids = Vec::new();
        v.quads = (0..16)
            .map(|i| {
                let y = i as f32 / 16.0;
                Quad { pos: [[0.0, y, 0.0], [0.0, y, 1.0], [1.0, y, 1.0], [1.0, y, 0.0]], uv: [[0.0; 2]; 4], layer: 0, flags: 2, tint: 0xffffff, pad: 0 }
            })
            .collect();
        let e = |quad: u32, bucket: u8, cull: u8, translucent: bool| Entry { quad, bucket, cull, translucent };
        v.models = vec![
            // 楼梯两种：贴边的面会被邻居剔除，里面的不会
            (0..6).map(|d| e(d as u32, d, d, false)).chain([e(6, 2, NONE, false), e(7, NONE, NONE, false)]).collect(),
            (0..6).map(|d| e(d as u32, d, d, false)).chain([e(8, 0, NONE, false)]).collect(),
            // 矮草
            vec![e(9, DETAIL, NONE, false), e(10, DETAIL, NONE, false)],
            // 蜂蜜块：里面一块不透明的，外面半透明的
            (0..6).map(|d| e(d as u32, d, d, true)).chain([e(11, NONE, NONE, false)]).collect(),
        ];
        let one = |m: [u16; 6]| Look::Cube(Choice { total: 1, list: vec![(1, m)] });
        v.looks = vec![Look::None];
        v.of_state = vec![0; r.states.len()];
        let mut put = |names: &[&str], look: Look| {
            v.looks.push(look);
            for n in names {
                let b = r.block(id(n));
                v.of_state[b.base as usize..(b.base + b.count) as usize].fill(v.looks.len() as u32 - 1);
            }
        };
        put(&["stone"], Look::Cube(Choice { total: 4, list: vec![(3, [STONE_A; 6]), (1, [STONE_B; 6])] }));
        put(&["dirt"], one([DIRT_M; 6]));
        put(&["grass_block"], one([GRASS_SIDE, GRASS_SIDE, GRASS_TOP, DIRT_M, GRASS_SIDE, GRASS_SIDE]));
        put(&["glass"], one([GLASS; 6]));
        put(&["blue_stained_glass"], one([STAINED; 6]));
        put(&["oak_leaves"], one([LEAVES; 6]));
        put(&["oak_stairs"], Look::Parts { multi: false, parts: vec![Choice { total: 2, list: vec![(1, 0), (1, 1)] }] });
        put(&["short_grass"], Look::Parts { multi: false, parts: vec![Choice { total: 1, list: vec![(1, 2)] }] });
        put(&["honey_block"], Look::Parts { multi: false, parts: vec![Choice { total: 1, list: vec![(1, 3)] }] });
        put(&[branch::WOODS[0].1], Look::Branch);
        v.branches = 10_000;
        v.cards = vec![u32::MAX; r.blocks.len()];
        v.cards[r.states[id("oak_leaves") as usize].block as usize] = 1_000;
        // 树叶是实心芯加叶片的那种画法（模组 trees 打开的）
        v.shell = true;
        visual::set(v);
    });
    assert_eq!(visuals().materials.len(), 9, "前提：用的是这个测试造的外观");
}

fn log() -> BlockId {
    Branch { wood: 0, part: branch::Y, size: 4, wet: false }.id()
}

/// 固定种子的区段：高低不平的石头和泥土、草皮、一池水（有一段流动的）、带圆枝和空腔的树冠、楼梯（有的泡水）、矮草、玻璃。
/// `clear` = 再加染色玻璃和蜂蜜块；没有它们时静止水面会合成大片。
fn scene(clear: bool) -> Vec<BlockId> {
    let r = reg();
    let (glass, leaves, short, water) = (id("glass"), id("oak_leaves"), id("short_grass"), id("water"));
    let (stained, honey) = (id("blue_stained_glass"), id("honey_block"));
    let flowing = r.with(water, "level", "3");
    let stairs = ["north", "south", "west", "east"].map(|f| r.with(r.with(id("oak_stairs"), "facing", f), "waterlogged", "false"));
    let wet = r.with(stairs[0], "waterlogged", "true");
    assert!(r.state(water).water() && r.state(flowing).water() && r.state(wet).water() && flowing != water && !r.state(stairs[0]).water());
    let mut rnd = Lcg::new(20261225);
    let mut out = vec![AIR; P * P * P];
    for y in 0..P {
        for z in 0..P {
            for x in 0..P {
                let roll = rnd.next_int(100);
                let pool = x < 9 && z < 9;
                let ball = [x as i32 - 12, y as i32 - 11, z as i32 - 6].map(|d| d * d).iter().sum::<i32>();
                out[pidx(x, y, z)] = match y {
                    0..=2 => if roll < 70 { STONE } else { DIRT },
                    3..=5 if pool => match roll {
                        0..=2 => wet,
                        3..=5 if y < 5 => STONE,
                        6..=8 if y < 5 => glass,
                        _ if y == 5 && x > 6 && z < 4 => flowing,
                        _ => water,
                    },
                    3 | 4 => DIRT,
                    5 => if roll < 90 { GRASS } else { AIR },
                    6..=11 if x == 12 && z == 6 => log(),
                    6 if !pool && roll < 25 => short,
                    6 if !pool && roll < 40 => stairs[roll as usize % 4],
                    6 if !pool && roll < 50 => glass,
                    6 if clear && roll > 90 => stained,
                    6 | 7 if clear && roll > 80 => honey,
                    _ if ball <= 17 => if roll < 88 { leaves } else { AIR },
                    13..=14 if x < 8 => if roll < 60 { glass } else { stairs[roll as usize % 4] },
                    15 if clear && x < 8 => stained,
                    _ => AIR,
                };
            }
        }
    }
    out
}

/// FNV-1a，64 位。
fn hash(m: &SectionMesh) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut add = |bytes: &[u8]| {
        for &b in bytes {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
    };
    add(&(m.faces.len() as u64).to_le_bytes());
    m.faces.iter().for_each(|f| add(&f.to_le_bytes()));
    m.counts.iter().for_each(|c| add(&c.to_le_bytes()));
    add(&(m.translucent.len() as u64).to_le_bytes());
    for (f, c) in &m.translucent {
        add(&f.to_le_bytes());
        c.iter().for_each(|v| add(&v.to_bits().to_le_bytes()));
    }
    h
}

/// (加不加半透明方块, far, fine)
const CASES: [(bool, bool, bool); 8] = [
    (false, false, false),
    (false, false, true),
    (false, true, false),
    (false, true, true),
    (true, false, false),
    (true, false, true),
    (true, true, false),
    (true, true, true),
];

fn mesh_case((clear, far, fine): (bool, bool, bool)) -> SectionMesh {
    // 负坐标也走一遍：随机变体和偏移按世界坐标选
    mesh_section(&scene(clear), [-3, 4, 7], far, fine).expect("区段里有方块，应有网格")
}

fn hashes() -> [u64; 8] {
    CASES.map(|c| hash(&mesh_case(c)))
}

/// 加 set_split 之前的代码（提交 30a5ec2）对同样的区段算出来的，顺序同 [`CASES`]。
const BEFORE: [u64; 8] = [
    0x7f7c_01a3_fba5_9d53,
    0xe1d0_2dcc_875c_0bcb,
    0x068e_20f4_a2dc_4c05,
    0xa135_483b_23d1_9efc,
    0x5a3f_c993_45cb_aee5,
    0x08cd_8f25_686e_84f0,
    0x6e69_16ed_8dd4_3bf0,
    0x5661_5ca9_5115_6f0d,
];

/// 整格方块的面，不含流体和模型。
fn cubes(m: &SectionMesh) -> impl Iterator<Item = u64> + '_ {
    m.faces.iter().copied().filter(|f| *f as u32 & MODEL_BIT == 0)
}

fn size(f: u64) -> (u32, u32) {
    ((f as u32 >> 12 & 15) + 1, (f as u32 >> 16 & 15) + 1)
}

/// 区段里确实有要守的那些形态，不然哈希相同说明不了什么。
fn check_forms() {
    let mat = |f: u64| (f >> 32) as u16;
    let [still, still_fine, far, _, clear, ..] = CASES.map(mesh_case);
    for m in [&still, &far] {
        assert!(cubes(m).any(|f| size(f).0 > 1 && size(f).1 > 1), "要有合并的大面");
    }
    for want in [STONE_A, STONE_B, DIRT_M, GRASS_SIDE, GRASS_TOP, GLASS, LEAVES] {
        assert!(cubes(&still).any(|f| mat(f) == want), "要有材质 {want} 的面");
    }
    assert!(cubes(&still).any(|f| f as u32 >> 24 & 15 != 0), "要有泡在水里的面");
    assert!(cubes(&far).any(|f| mat(f) == FAR_WATER), "远景要有水面");
    for b in [NONE, PLAIN] {
        assert!(still.counts[b as usize] > 0, "第 {b} 桶要有面");
    }
    assert_eq!(still.counts[DETAIL as usize], 0);
    let detail = |m: &SectionMesh| {
        let at: usize = m.counts[..DETAIL as usize].iter().sum::<u32>() as usize;
        m.faces[at..at + m.counts[DETAIL as usize] as usize].iter().map(|f| (f >> 32) as u32).collect::<Vec<_>>()
    };
    let near = detail(&still_fine);
    assert!(near.iter().any(|q| (1_000..2_000).contains(q)), "近处要有树叶片");
    assert!(near.iter().any(|q| *q == 9), "近处要有矮草");
    assert!(near.iter().any(|q| *q >= 10_000), "近处要有圆枝");
    assert!((0..BUCKETS).any(|b| b != DETAIL as usize && still.counts[b] != still_fine.counts[b]), "树冠里要有会被填上的空腔");
    let fluid = |m: &SectionMesh, f: &dyn Fn(u32, u32) -> bool| m.translucent.iter().any(|(q, _)| *q as u32 & FLUID_BIT != 0 && f(*q as u32, (*q >> 32) as u32));
    let wide = |w0: u32, w1: u32| w0 & WIDE_BIT != 0 && w1 != 0;
    assert!(fluid(&still, &wide), "静止水面要合成大片");
    assert!(!fluid(&clear, &wide), "有别的半透明方块时水面不合并");
    assert!(fluid(&still, &|w0, w1| w0 & WIDE_BIT == 0 && w0 >> 20 & 7 == 2 && w1 >> 24 != 0), "要有流动的水面");
    assert!(clear.translucent.iter().any(|(q, _)| *q as u32 & MODEL_BIT == 0 && mat(*q) == STAINED), "要有染色玻璃的面");
    assert!(clear.translucent.iter().any(|(q, _)| *q as u32 & (MODEL_BIT | FLUID_BIT) == MODEL_BIT), "要有蜂蜜块的半透明面");
}

// shaderpack-pipeline / 大面拆成一格一格
#[test]
fn 大面拆成一格一格() {
    looks();
    for (block, material) in [(DIRT, DIRT_M), (GRASS, GRASS_TOP)] {
        let mut padded = vec![AIR; P * P * P];
        for z in 1..17 {
            for x in 1..17 {
                padded[pidx(x, 1, z)] = block;
            }
        }
        let up = |fine: bool| -> Vec<u64> {
            let m = mesh_section(&padded, [0, 4, 0], false, fine).expect("区段里有方块，应有网格");
            cubes(&m).filter(|f| *f as u32 >> 20 & 7 == 2).collect()
        };
        for fine in [false, true] {
            {
                let _g = split(false);
                let one = up(fine);
                assert_eq!(one.len(), 1, "前提：没选光影包时合成一个大面");
                assert_eq!(size(one[0]), (16, 16));
            }
            let _g = split(true);
            let faces = up(fine);
            assert_eq!(faces.len(), 256, "朝上的面");
            assert!(faces.iter().all(|f| size(*f) == (1, 1)), "每个面只盖一格");
            assert!(faces.iter().all(|f| (f >> 32) as u32 == material as u32), "材质都是这种方块的");
            let mut at: Vec<u32> = faces.iter().map(|f| *f as u32 & 0xfff).collect();
            at.sort_unstable();
            at.dedup();
            let all: Vec<u32> = (0..16).flat_map(|z| (0..16).map(move |x| z << 8 | x)).collect();
            assert_eq!(at, all, "256 格每格一个，不重不漏");
        }
    }
}

// shaderpack-pipeline / 网格数据不变
#[test]
fn 网格数据不变() {
    looks();
    let _g = split(false);
    check_forms();
    let off = hashes();
    assert_eq!(off, BEFORE, "没选光影包时的网格和改之前不一样：{off:#x?}");
    // 选过光影包又换回来
    set_split(true);
    let on = hashes();
    for (i, (_, far, _)) in CASES.into_iter().enumerate() {
        assert_eq!(on[i] == off[i], far, "开关只改近处的网格：{:?}", CASES[i]);
    }
    set_split(false);
    assert_eq!(hashes(), BEFORE, "选过光影包再关掉，网格应和改之前一样");
}

/// 第 `b` 桶里的面。
fn bucket(m: &SectionMesh, b: u8) -> &[u64] {
    let at = m.counts[..b as usize].iter().sum::<u32>() as usize;
    &m.faces[at..at + m.counts[b as usize] as usize]
}

/// 开关关着、开着各网格化一次。
fn off_on(padded: &[BlockId], fine: bool) -> [SectionMesh; 2] {
    [false, true].map(|on| {
        let _g = split(on);
        mesh_section(padded, [0, 4, 0], false, fine).expect("区段里有方块，应有网格")
    })
}

fn sorted(it: impl Iterator<Item = u64>) -> Vec<u64> {
    let mut v: Vec<u64> = it.collect();
    v.sort_unstable();
    v
}

// 光影包的网格：叠加层单独出面，带 OVERLAY_BIT
#[test]
fn 打开后叠加层单独出面() {
    looks();
    assert_ne!(visuals().materials[GRASS_SIDE as usize].overlay, u32::MAX, "前提：草方块侧面有叠加层");
    let mut padded = vec![AIR; P * P * P];
    (padded[pidx(4, 4, 4)], padded[pidx(5, 4, 4)]) = (GRASS, GRASS);
    let side = |f: &u64| (f >> 32) as u16 == GRASS_SIDE;
    let over = |f: &u64| *f as u32 & OVERLAY_BIT != 0;
    let [off, on] = off_on(&padded, true);
    assert_eq!(cubes(&off).filter(side).count(), 4, "前提：两格草方块的侧面，长的两边合并");
    assert_eq!(cubes(&off).filter(over).count(), 0, "关着时不出叠加层的面");

    let base = sorted(cubes(&on).filter(|f| side(f) && !over(f)));
    assert_eq!(base.len(), 6, "两格草方块露着 6 个侧面");
    assert_eq!(sorted(cubes(&on).filter(over).map(|f| f & !(OVERLAY_BIT as u64))), base, "每个侧面各多一个叠加层的面，顶面和底面没有");
    assert_eq!(bucket(&on, NONE).iter().filter(|f| over(f)).count(), 6, "叠加层的面放在镂空那一桶");
    assert_eq!(cubes(&on).count(), 6 + 6 + 4, "侧面、叠加层、顶面和底面");
}

// 光影包的网格：树叶当镂空的画
#[test]
fn 打开后树叶进镂空() {
    looks();
    // 一块泥土上面放一格树叶
    let mut padded = vec![AIR; P * P * P];
    padded[pidx(4, 4, 4)] = DIRT;
    padded[pidx(4, 5, 4)] = id("oak_leaves");
    let leaf = |f: &u64| (f >> 32) as u16 == LEAVES;
    let dirt_top = |m: &SectionMesh| cubes(m).filter(|f| (f >> 32) as u16 == DIRT_M && *f as u32 >> 20 & 7 == 2).count();
    let [off, on] = off_on(&padded, true);
    assert_eq!(cubes(&off).filter(leaf).count(), 5, "前提：树叶露着 5 个面");
    assert_eq!(bucket(&off, NONE).len(), 0, "关着时树叶按朝向放，不进镂空那一桶");
    assert!(off.counts[DETAIL as usize] > 0, "前提：关着时近处有树叶片");
    assert_eq!(dirt_top(&off), 0, "前提：关着时树叶当实心的，盖住下面的泥土");

    assert_eq!(cubes(&on).filter(leaf).count(), 5);
    assert_eq!(bucket(&on, NONE).iter().filter(|f| leaf(f)).count(), 5, "树叶的面都在镂空那一桶");
    assert_eq!(on.counts[DETAIL as usize], 0, "不出树叶片");
    assert_eq!(dirt_top(&on), 1, "透过树叶看得到的泥土要画");
}

// 光影包的网格：静止水面也一格一个
#[test]
fn 打开后水面不合并() {
    looks();
    // 泥土里 4×4 的一池静水
    let water = id("water");
    let mut padded = vec![AIR; P * P * P];
    for z in 3..9 {
        for x in 3..9 {
            padded[pidx(x, 3, z)] = DIRT;
            padded[pidx(x, 4, z)] = if (4..8).contains(&x) && (4..8).contains(&z) { water } else { DIRT };
        }
    }
    // 从上面看的静止水面：(在哪一格, 盖几格)
    let top = |m: &SectionMesh| -> Vec<(u32, u32)> {
        let still = m.translucent.iter().map(|t| (t.0 as u32, (t.0 >> 32) as u32)).filter(|(w0, _)| w0 & FLUID_BIT != 0 && w0 & WIDE_BIT != 0 && w0 & 1 << 13 == 0);
        still.map(|(w0, w1)| (w0 & 0xfff, w1)).collect()
    };
    let [off, on] = off_on(&padded, true);
    assert_eq!(top(&off), [(3 | 3 << 4 | 3 << 8, 3 | 3 << 4)], "前提：关着时 4×4 的水面合成一张");
    let mut faces = top(&on);
    faces.sort_unstable();
    let each: Vec<(u32, u32)> = (3..7).flat_map(|z| (3..7).map(move |x| (x | 3 << 4 | z << 8, 0))).collect();
    assert_eq!(faces, each, "每格水面各一张，只盖一格");
}

// 光影包的网格：远一点的树冠不填空腔（树叶透得过去，里面看得见）
#[test]
fn 打开后树冠的空腔留着() {
    looks();
    // 一格空气，除了上面都是树叶
    let mut padded = vec![AIR; P * P * P];
    for (x, y, z) in [(3, 4, 4), (5, 4, 4), (4, 4, 3), (4, 4, 5), (4, 3, 4)] {
        padded[pidx(x, y, z)] = id("oak_leaves");
    }
    let leaves = |m: &SectionMesh| cubes(m).filter(|f| (f >> 32) as u16 == LEAVES).count();
    let [off, on] = off_on(&padded, false);
    // 填实以后顶上是一个十字，5 格合成 3 张
    assert_eq!(leaves(&off), 5 * 4 + 1 + 3, "前提：关着时空腔填成树叶，只剩外面的面");
    assert_eq!(leaves(&on), 5 * 6, "每片树叶朝里的面也在");
}

// foliage-look / 模组打开活动画法 / 打开蓬松壳
#[test]
fn 打开蓬松壳的树叶() {
    looks();
    let _g = split(false);
    let mut padded = vec![AIR; P * P * P];
    padded[pidx(5, 5, 5)] = id("oak_leaves");
    padded[pidx(6, 5, 5)] = id("oak_leaves");
    let m = mesh_section(&padded, [0, 4, 0], false, true).expect("区段里有方块，应有网格");
    let cells: u32 = (0..6).flat_map(|b| bucket(&m, b)).map(|f| size(*f).0 * size(*f).1).sum();
    assert_eq!(cells, 10, "朝外的面");
    assert_eq!(bucket(&m, NONE).len(), 0, "镂空那一桶应是空的");
    // 每个朝外的面一片，一片两面
    assert_eq!(bucket(&m, DETAIL).len() as u32, 10 * visual::CARD, "叶片");
}
