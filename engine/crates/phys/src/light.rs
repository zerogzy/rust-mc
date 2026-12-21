//! 船舱光照：在船自己的局部格子里算天空光和方块光（设计稿第十二节），给渲染用。
//!
//! - 天空光：沿 6 个轴方向任何一个能一路不碰挡光方块走出包围盒的空气格都是 15，再从这些格子往里传，
//!   每格减 max(1, 减光值)，台阶、楼梯按面的形状挡光。所以封死的船舱是黑的，敞口的货舱底是亮的；
//!   船怎么翻都对，改了方块才重算。和原版的差别：原版只有竖直往下照不衰减，这里 6 个方向都算
//!   （船侧开的舷窗正对着的一排也是满亮）。
//! - 方块光：船上的发光方块往外传，规则和原版一样。
//! - 着色器里再和船所在位置的世界光照合起来：天空光取两者小的（船开进山洞会暗），方块光取大的。
//!
//! 结果按 16³ 区段一页，每页是这个区段外扩 2 格（20³）的格子，平滑光照、AO 不用跨页查。
//! 每格 u16，格式和 `world::light` 一样：bit 0..4 方块光，bit 4..8 天空光，bit 8 AO 暗格，bit 9 不透光。
//! 两格一个 u32（低 16 位是下标小的那格）。

use glam::IVec3;
use std::sync::LazyLock;
use world::blocks::{flag, reg};
use world::section::Section;
use world::{AIR, BlockId};

/// 一页的边长（区段外扩 2 格）。
pub const PAGE: usize = 20;
/// 一页多少个 u32。
pub const PAGE_WORDS: usize = PAGE * PAGE * PAGE / 2;
const OPEN: u16 = 0xF0;
const SHADE_BIT: u16 = 1 << 8;
const DENSE_BIT: u16 = 1 << 9;

struct Info {
    damp: u8,
    emit: u8,
    shaped: bool,
    bits: u16,
}

static INFO: LazyLock<Vec<Info>> = LazyLock::new(|| {
    reg()
        .states
        .iter()
        .map(|s| Info {
            damp: s.dampen,
            emit: s.light,
            shaped: s.flag(flag::CAN_OCCLUDE) && s.flag(flag::SHAPE_LIGHT),
            bits: if s.flag(flag::SHADE) { SHADE_BIT } else { 0 } | if s.flag(flag::LIGHT_PERMEABLE) { 0 } else { DENSE_BIT },
        })
        .collect()
});

/// 从 a 朝 dir 走到 b，中间那个面是不是被两边的形状盖满（world::light 的同名函数）。
#[inline]
fn blocked(info: &[Info], a: BlockId, b: BlockId, dir: usize) -> bool {
    let (sa, sb) = (info[a as usize].shaped, info[b as usize].shaped);
    if !sa && !sb {
        return false;
    }
    let r = reg();
    let fa = if sa { r.states[a as usize].occ[dir] } else { 0 };
    let fb = if sb { r.states[b as usize].occ[dir ^ 1] } else { 0 };
    r.cover_full(fa, fb)
}

/// 一艘船的光照页：区段坐标 → 20³ 格（打包成 u32）。
pub struct ShipLight {
    pub pages: Vec<(IVec3, Vec<u32>)>,
}

/// 按船的区段（局部区段坐标 → 方块）算光照。只给有方块的区段出页。
pub fn ship_light(sections: &[(IVec3, Section)]) -> ShipLight {
    if sections.is_empty() {
        return ShipLight { pages: Vec::new() };
    }
    let info = &*INFO;
    // 稠密格子：所有区段的包围盒外扩 2 格。外面一圈是露天的种子。
    let (mut slo, mut shi) = (IVec3::MAX, IVec3::MIN);
    for (s, _) in sections {
        slo = slo.min(*s);
        shi = shi.max(*s);
    }
    let lo = slo * 16 - 2;
    let hi = shi * 16 + 17;
    let dim = (hi - lo + 1).as_uvec3();
    let (nx, nz, ny) = (dim.x as usize, dim.z as usize, dim.y as usize);
    let n = nx * ny * nz;
    let mut ids = vec![AIR; n];
    let at = |c: IVec3| {
        let l = (c - lo).as_uvec3();
        (l.y as usize * nz + l.z as usize) * nx + l.x as usize
    };
    for (s, sec) in sections {
        if sec.uniform() == Some(AIR) {
            continue;
        }
        let o = *s * 16;
        for y in 0..16 {
            for z in 0..16 {
                let row = at(o + IVec3::new(0, y, z));
                for x in 0..16usize {
                    ids[row + x] = sec[world::idx(x, y as usize, z as usize)];
                }
            }
        }
    }
    let step: [isize; 6] = [1, -1, (nx * nz) as isize, -((nx * nz) as isize), nx as isize, -(nx as isize)];
    let next = |i: usize, d: usize| -> Option<usize> {
        let x = i % nx;
        let z = i / nx % nz;
        let y = i / (nx * nz);
        let ok = match d {
            0 => x + 1 < nx,
            1 => x > 0,
            2 => y + 1 < ny,
            3 => y > 0,
            4 => z + 1 < nz,
            _ => z > 0,
        };
        ok.then(|| (i as isize + step[d]) as usize)
    };
    let spread = |level: &mut [u8], mut queue: Vec<u32>| {
        let mut nq = Vec::new();
        while !queue.is_empty() {
            for &i in &queue {
                let i = i as usize;
                let l = level[i];
                if l <= 1 {
                    continue;
                }
                let id = ids[i];
                for d in 0..6 {
                    let Some(j) = next(i, d) else { continue };
                    if level[j] + 1 >= l {
                        continue;
                    }
                    let to = ids[j];
                    let k = l.saturating_sub(info[to as usize].damp.max(1));
                    if k > level[j] && !blocked(info, id, to, d) {
                        level[j] = k;
                        nq.push(j as u32);
                    }
                }
            }
            queue.clear();
            std::mem::swap(&mut queue, &mut nq);
        }
    };
    // 天空光：沿 6 个轴方向中任何一个能一路不碰挡光方块地走出包围盒的空气格都是 15（原版"竖直往下照不衰减"的
    // 各向版本：甲板、船舷外面、敞口的货舱都是满亮），再从这些格子往里传。
    let mut sky = vec![0u8; n];
    let mut seeds = Vec::new();
    let clear = |i: usize| info[ids[i] as usize].damp == 0 && !info[ids[i] as usize].shaped;
    let lines: [(usize, usize, usize, isize, usize); 6] = [
        // (外层个数 a, 外层个数 b, 线长, 步长, 起点函数编号)
        (ny, nz, nx, 1, 0),
        (ny, nz, nx, -1, 1),
        (nx, nz, ny, (nx * nz) as isize, 2),
        (nx, nz, ny, -((nx * nz) as isize), 3),
        (nx, ny, nz, nx as isize, 4),
        (nx, ny, nz, -(nx as isize), 5),
    ];
    for &(na, nb, len, st, kind) in &lines {
        for a in 0..na {
            for b in 0..nb {
                let start = match kind {
                    0 => (a * nz + b) * nx,
                    1 => (a * nz + b) * nx + nx - 1,
                    2 => b * nx + a,
                    3 => ((ny - 1) * nz + b) * nx + a,
                    4 => (b * nz) * nx + a,
                    _ => (b * nz + nz - 1) * nx + a,
                };
                let mut i = start as isize;
                for _ in 0..len {
                    let u = i as usize;
                    if !clear(u) {
                        break;
                    }
                    if sky[u] == 0 {
                        sky[u] = 15;
                        seeds.push(u as u32);
                    }
                    i += st;
                }
            }
        }
    }
    spread(&mut sky, seeds);
    // 方块光。
    let mut blk = vec![0u8; n];
    let mut seeds = Vec::new();
    for (i, &id) in ids.iter().enumerate() {
        let e = info[id as usize].emit;
        if e > 0 {
            blk[i] = e;
            seeds.push(i as u32);
        }
    }
    spread(&mut blk, seeds);
    // 出页。
    let mut pages = Vec::with_capacity(sections.len());
    for (s, sec) in sections {
        if sec.uniform() == Some(AIR) {
            continue;
        }
        let o = *s * 16 - 2;
        let mut page = vec![0u32; PAGE_WORDS];
        for y in 0..PAGE {
            for z in 0..PAGE {
                for x in 0..PAGE {
                    let c = o + IVec3::new(x as i32, y as i32, z as i32);
                    let v = if c.cmplt(lo).any() || c.cmpgt(hi).any() {
                        OPEN
                    } else {
                        let i = at(c);
                        blk[i] as u16 | (sky[i] as u16) << 4 | info[ids[i] as usize].bits
                    };
                    let k = (y * PAGE + z) * PAGE + x;
                    page[k >> 1] |= (v as u32) << ((k & 1) * 16);
                }
            }
        }
        pages.push((*s, page));
    }
    ShipLight { pages }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(page: &[u32], x: usize, y: usize, z: usize) -> u16 {
        let k = ((y + 2) * PAGE + z + 2) * PAGE + x + 2;
        (page[k >> 1] >> ((k & 1) * 16)) as u16
    }

    #[test]
    fn sealed_box_is_dark_open_deck_is_lit() {
        let stone = world::id_of("stone").unwrap();
        // 随便找一个亮度 15 的整格方块（荧石之类）。
        let torch = (0..reg().states.len()).find(|&i| reg().states[i].light == 15 && reg().states[i].dampen == 15).unwrap() as BlockId;
        // 6³ 的空心石盒（局部 0..6），里面放一块荧石的版本另算。
        let sec = Section::from_fn(|i| {
            let (x, y, z) = ((i & 15) as i32, (i >> 8) as i32, (i >> 4 & 15) as i32);
            let inside = (0..6).contains(&x) && (0..6).contains(&y) && (0..6).contains(&z);
            let shell = inside && (x == 0 || x == 5 || y == 0 || y == 5 || z == 0 || z == 5);
            if shell { stone } else { AIR }
        });
        let l = ship_light(&[(IVec3::ZERO, sec.clone())]);
        let p = &l.pages[0].1;
        assert_eq!(get(p, 2, 2, 2) >> 4 & 15, 0, "封死的船舱是黑的");
        assert_eq!(get(p, 2, 7, 2) >> 4 & 15, 15, "外面露天");
        let mut lit = sec;
        lit.set(world::idx(2, 1, 2), torch);
        let l = ship_light(&[(IVec3::ZERO, lit)]);
        let p = &l.pages[0].1;
        assert!(get(p, 3, 2, 3) & 15 >= 12, "荧石照亮船舱：{}", get(p, 3, 2, 3) & 15);
    }
}
