//! `foliage-look` 能力在 world 层的场景测试（openspec 变更 trees-mod，`specs/foliage-look/spec.md`）：默认照原版画。
//! 打开蓬松壳的在 `scenario_shaderpack_mesh.rs`（那里的外观开着壳）。
//!
//! 单独成一个程序：外观（`visual::set`）整个进程只能设一次，这里要的是没有壳的。
//!
//! 外观不读 jar，自己造：石头和橡树叶各一种材质，树叶近处镂空、远景换成不镂空的。

use std::sync::Once;
use world::blocks::reg;
use world::mesh::{P, SectionMesh, mesh_section, pidx};
use world::visual::{self, Choice, DETAIL, Look, Material, NONE, mflag};
use world::{AIR, BlockId, STONE};

const ROCK: u16 = 1;
const LEAVES: u16 = 2;
const FAR_LEAVES: u16 = 3;

fn oak_leaves() -> BlockId {
    reg().default_of("oak_leaves").expect("注册表里有 oak_leaves")
}

fn looks() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let r = reg();
        let mut v = visual::fallback();
        assert!(!v.shell, "默认没有蓬松壳");
        let mat = |flags: u32| Material { base: 1, overlay: u32::MAX, flags, tint: [1.0; 3] };
        v.materials = vec![mat(0), mat(0), mat(mflag::CUTOUT), mat(0)];
        v.far_water = 0;
        v.fluids = Vec::new();
        let cube = |m: u16| Look::Cube(Choice { total: 1, list: vec![(1, [m; 6])] });
        v.looks = vec![Look::None, cube(ROCK), cube(LEAVES)];
        v.of_state = vec![0; r.states.len()];
        for (id, look) in [(STONE, 1), (oak_leaves(), 2)] {
            let b = r.block(id);
            v.of_state[b.base as usize..(b.base + b.count) as usize].fill(look);
        }
        v.far_cubes[r.state(oak_leaves()).block as usize] = Some([FAR_LEAVES; 6]);
        visual::set(v);
    });
}

fn mesh(blocks: &[([usize; 3], BlockId)], far: bool) -> SectionMesh {
    looks();
    let mut padded = vec![AIR; P * P * P];
    for &([x, y, z], id) in blocks {
        padded[pidx(x, y, z)] = id;
    }
    mesh_section(&padded, [0, 4, 0], far, !far).expect("区段里有方块，应有网格")
}

/// 第 `b` 桶里材质 `mat` 的面，按格数算（挨着的面会合并成一个）。
fn cells(m: &SectionMesh, b: u8, mat: u16) -> u32 {
    let at = m.counts[..b as usize].iter().sum::<u32>() as usize;
    let list = &m.faces[at..at + m.counts[b as usize] as usize];
    list.iter().filter(|f| (**f >> 32) as u16 == mat).map(|f| ((*f as u32 >> 12 & 15) + 1) * ((*f as u32 >> 16 & 15) + 1)).sum()
}

fn solid(m: &SectionMesh, mat: u16) -> u32 {
    (0..6).map(|b| cells(m, b, mat)).sum()
}

fn pair() -> [([usize; 3], BlockId); 2] {
    [([5, 5, 5], oak_leaves()), ([6, 5, 5], oak_leaves())]
}

// foliage-look / 花草树叶默认照原版画 / 两块挨着的树叶
#[test]
fn touching_leaves_keep_inner_faces() {
    let m = mesh(&pair(), false);
    assert_eq!(cells(&m, NONE, LEAVES), 12, "镂空那一桶");
    assert_eq!(solid(&m, LEAVES), 0);
    assert_eq!(m.counts[DETAIL as usize], 0, "不应有叶片");
}

// foliage-look / 花草树叶默认照原版画 / 树叶挡着的石头
#[test]
fn stone_behind_leaves_is_drawn() {
    let mut list = vec![([5, 5, 5], STONE)];
    for d in [[4, 5, 5], [6, 5, 5], [5, 4, 5], [5, 6, 5], [5, 5, 4], [5, 5, 6]] {
        list.push((d, oak_leaves()));
    }
    assert_eq!(solid(&mesh(&list, false), ROCK), 6);
}

// foliage-look / 花草树叶默认照原版画 / 远景的树叶
#[test]
fn far_leaves_are_solid() {
    let m = mesh(&pair(), true);
    assert_eq!(solid(&m, FAR_LEAVES), 10);
    assert_eq!(m.counts[NONE as usize], 0, "镂空那一桶应是空的");
}
