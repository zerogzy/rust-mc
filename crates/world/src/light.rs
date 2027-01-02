//! 天空光 / 方块光（原版规则，照 SkyLightEngine、BlockLightEngine、ChunkSkyLightSources）。
//!
//! 天空光：从世界顶部往下，一路不挡光的格子都是 15；然后向四周扩散，每格减 max(1, 减光值)。
//! 方块光：从发光方块向四周扩散，同样的减法。台阶、楼梯这类方块按面的形状判断挡不挡光。
//!
//! 只算有内容的那一段高度：上面全是露天，下面全是实心地底，不用存。
//! 结果打包成 u16：bit 0..4 方块光，bit 4..8 天空光，
//! bit 8 = 平滑光照里当暗格（AO 亮度 0.2），bit 9 = 不透光（AO 对角判断用）。
//! 用 3×3 列算，光最多传 15 格，所以结果是准的。

use crate::blocks::{flag, reg};
use crate::mesh::Neighborhood;
use crate::*;
use std::sync::LazyLock;

pub const SHADE_BIT: u16 = 1 << 8;
pub const DENSE_BIT: u16 = 1 << 9;
/// 世界最上面那样的格子：露天、没有方块光。
pub const OPEN: u16 = 0xF0;
const W: usize = 48;
/// 实心地底：没有光，算 AO 时当暗格。
pub const DARK: u16 = SHADE_BIT | DENSE_BIT;

/// 一列的光照：从 base 往上 h 格，按 [z][y][x]（x 最快）排列。
pub struct ColumnLight {
    pub base: i32,
    pub h: i32,
    /// 世界的最低一层。
    pub min_y: i32,
    /// 最高一段以上的空气是否有天空光。
    pub skylight: bool,
    pub data: Vec<u16>,
}

impl ColumnLight {
    #[inline]
    pub fn get(&self, x: usize, y: i32, z: usize) -> u16 {
        // 虚空里没有方块，光和最低一层那一格一样（SkyLightSectionStorage.getLightValue 往上找最近的一层）
        if y < self.min_y {
            return self.get(x, self.min_y, z) & 0xFF;
        }
        let y = y - self.base;
        if y >= self.h {
            if self.skylight { OPEN } else { 0 }
        } else if y < 0 {
            DARK
        } else {
            self.data[((z as i32 * self.h + y) * 16) as usize + x]
        }
    }
}

/// 每个状态：减光值、发光等级、要不要按形状挡光、给 AO 的两个位。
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

/// a 换成 b，光照和平滑光照会不会不一样（`LightEngine.hasDifferentLightProperties`，另加 AO 的两个位）。
/// [`light_column`] 用到的方块属性都在这里比，那边多用一样，这里也要加。
pub fn differs(a: BlockId, b: BlockId) -> bool {
    let (x, y) = (&INFO[a as usize], &INFO[b as usize]);
    let occ = |i: &Info, id: BlockId| i.shaped.then(|| reg().states[id as usize].occ);
    (x.damp, x.emit, x.bits) != (y.damp, y.emit, y.bits) || occ(x, a) != occ(y, b)
}

/// 从 a 朝 dir 走到 b，中间那个面是不是被两边的形状盖满。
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

struct Area {
    ids: Vec<BlockId>,
    h: usize,
}

const DY: usize = W * W;
/// 朝向 → 下标增量（东西上下南北）。
const STEP: [isize; 6] = [1, -1, DY as isize, -(DY as isize), W as isize, -(W as isize)];

impl Area {
    #[inline]
    fn next(&self, i: usize, d: usize) -> Option<usize> {
        let x = i % W;
        let z = i / W % W;
        let y = i / DY;
        let ok = match d {
            0 => x + 1 < W,
            1 => x > 0,
            2 => y + 1 < self.h,
            3 => y > 0,
            4 => z + 1 < W,
            _ => z > 0,
        };
        ok.then(|| (i as isize + STEP[d]) as usize)
    }

    /// 从 queue 里的格子开始扩散，一层一层（亮的先走）。
    fn spread(&self, info: &[Info], level: &mut [u8], mut queue: Vec<u32>) {
        let mut next = Vec::new();
        while !queue.is_empty() {
            for &i in &queue {
                let i = i as usize;
                let l = level[i];
                if l <= 1 {
                    continue;
                }
                let id = self.ids[i];
                for d in 0..6 {
                    let Some(j) = self.next(i, d) else { continue };
                    if level[j] + 1 >= l {
                        continue;
                    }
                    let to = self.ids[j];
                    let k = l.saturating_sub(info[to as usize].damp.max(1));
                    if k > level[j] && !blocked(info, id, to, d) {
                        level[j] = k;
                        next.push(j as u32);
                    }
                }
            }
            queue.clear();
            std::mem::swap(&mut queue, &mut next);
        }
    }
}

pub fn light_column(n: &Neighborhood) -> ColumnLight {
    dimension_light(n, true)
}

pub(crate) fn dimension_light(n: &Neighborhood, skylight: bool) -> ColumnLight {
    profile::zone!("light_column");
    let info: &[Info] = &INFO;
    // 最高的非空区段往上再留一段空气，更高的地方全是露天。
    let top = n.0.iter().flatten().filter_map(|c| c.sections.iter().rposition(|s| s.is_some())).max().map_or(0, |s| s + 1);
    let height = n.center().height;
    let top = (top + 1).min(height.sections());
    let low = n.0.iter().flatten().filter_map(|c| c.sections.iter().position(|s| !crate::terrain_gen::buried(s))).min().unwrap_or(0).min(top - 1);
    let h = (top - low) * 16;
    let mut a = Area { ids: vec![AIR; DY * h], h };
    for (gz, row) in n.0.iter().enumerate() {
        for (gx, c) in row.iter().enumerate() {
            for (sy, s) in c.sections[low..top].iter().enumerate() {
                let Some(s) = s else { continue };
                for y in 0..16 {
                    for z in 0..16 {
                        let at = (sy * 16 + y) * DY + (gz * 16 + z) * W + gx * 16;
                        s.copy_to(idx(0, y, z), &mut a.ids[at..at + 16]);
                    }
                }
            }
        }
    }

    let mut sky = vec![0u8; a.ids.len()];
    let mut block = vec![0u8; a.ids.len()];
    // 露天的格子：往下走到第一个挡光的面为止。
    let mut floor = vec![0usize; DY];
    for c in 0..if skylight { DY } else { 0 } {
        let mut above = AIR;
        let mut y = h;
        while y > 0 {
            let id = a.ids[(y - 1) * DY + c];
            if id != AIR || above != AIR {
                let i = &info[id as usize];
                if i.damp != 0 || blocked(info, above, id, 3) {
                    break;
                }
            }
            sky[(y - 1) * DY + c] = 15;
            above = id;
            y -= 1;
        }
        floor[c] = y;
    }
    // 种子：露天柱子里，旁边柱子的露天部分比它高的那一段，和最下面一格。
    let mut queue = Vec::new();
    for c in 0..if skylight { DY } else { 0 } {
        let (x, z) = (c % W, c / W);
        let f = floor[c];
        if f >= h {
            continue;
        }
        queue.push((f * DY + c) as u32);
        let mut hi = f;
        for (ok, o) in [(x > 0, -1isize), (x + 1 < W, 1), (z > 0, -(W as isize)), (z + 1 < W, W as isize)] {
            if ok {
                hi = hi.max(floor[(c as isize + o) as usize]);
            }
        }
        queue.extend((f + 1..hi.min(h)).map(|y| (y * DY + c) as u32));
    }
    a.spread(info, &mut sky, queue);

    let mut queue = Vec::new();
    for (i, &id) in a.ids.iter().enumerate() {
        if id != AIR && info[id as usize].emit > 0 {
            block[i] = info[id as usize].emit;
            queue.push(i as u32);
        }
    }
    a.spread(info, &mut block, queue);

    // 取出中心列。
    let mut out = vec![OPEN; 16 * h * 16];
    for z in 0..16 {
        for y in 0..h {
            for x in 0..16 {
                let i = y * DY + (16 + z) * W + 16 + x;
                out[(z * h + y) * 16 + x] = block[i] as u16 | (sky[i] as u16) << 4 | info[a.ids[i] as usize].bits;
            }
        }
    }
    ColumnLight { base: height.section_y(low) * 16, h: h as i32, min_y: height.min_y(), skylight, data: out }
}
