//! 真实地球远景和地图上的树冠。

use super::flora;
use super::planet::Planet;
use crate::lod::{Crown, TopOverrides, is_leaf};
use crate::terrain_gen::Ground;
use crate::{AIR, BlockId, GRASS, reg, trees};
use std::collections::HashMap;

fn log_of(k: trees::Kind) -> BlockId {
    reg().default_of(&format!("{}_log", k.wood())).unwrap_or(AIR)
}

/// n×n 格上的树，cell = 一格宽 2^cell。前三级（1、2、4 格）和近处是同一棵树（按坐标算，位置、种类都一样）；再远的一格比一棵树还宽，按疏密铺树冠。
pub fn crowns(e: &Planet, n: usize, ground: &[Ground], cell: u32, x0: i32, z0: i32, overrides: &TopOverrides) -> Vec<Crown> {
    let mut crowns = vec![Crown::NONE; n * n];
    if ground.iter().all(|g| g.cover == 0) {
        return crowns;
    }
    let s = 1i32 << cell;
    let span = s * n as i32;
    if cell <= 2 {
        let g0 = |v: i32| v.div_euclid(flora::GRID);
        // 同一列的气候一样
        let mut codes: HashMap<(i32, i32), &'static str> = HashMap::new();
        for gz in g0(z0 - 8)..=g0(z0 + span + 8) {
            for gx in g0(x0 - 8)..=g0(x0 + span + 8) {
                let (x, z) = flora::place(gx, gz);
                let at = |v: i32, o: i32| ((v - o) >> cell).clamp(0, n as i32 - 1) as usize;
                let g = &ground[at(z, z0) * n + at(x, x0)];
                if g.cover == 0 || e.cleared(x, z) {
                    continue;
                }
                let code = *codes.entry((x >> 4, z >> 4)).or_insert_with(|| e.code(x, z));
                let Some(t) = flora::tree(gx, gz, g, code) else { continue };
                // 砍掉了的
                if overrides.get(&(x, z)).is_some_and(|o| o.0 < t.y + 2 || !is_leaf(o.1)) {
                    continue;
                }
                let shape = trees::shape(t.kind, t.stage, t.variant);
                let leaf = shape.cells[shape.branches].1;
                for &[cx, cz, lo, hi] in &shape.crown {
                    let (px, pz) = (x + cx as i32 - x0 - s / 2, z + cz as i32 - z0 - s / 2);
                    if px < 0 || pz < 0 || (px | pz) & (s - 1) != 0 || px >= span || pz >= span {
                        continue;
                    }
                    let c = &mut crowns[(pz >> cell) as usize * n + (px >> cell) as usize];
                    let (lo, hi) = (t.y + lo as i32, t.y + hi as i32);
                    *c = if c.is_none() { Crown { lo, hi, leaf, trunk: c.trunk } } else { Crown { lo: c.lo.min(lo), hi: c.hi.max(hi), ..*c } };
                }
                if cell <= 1 && (0..span).contains(&(x - x0)) && (0..span).contains(&(z - z0)) {
                    let c = &mut crowns[at(z, z0) * n + at(x, x0)];
                    c.trunk = log_of(t.kind);
                    if c.is_none() {
                        (c.lo, c.hi, c.leaf) = (t.y + shape.low, t.y + shape.high, leaf);
                    }
                }
            }
        }
        if cell == 2 {
            // 一公里外看不见树冠底下：一直填到地面，少画树冠底和被盖住的地
            crowns.iter_mut().zip(ground).filter(|(c, _)| !c.is_none()).for_each(|(c, g)| c.lo = g.top + 1);
        }
        return crowns;
    }
    let code = e.code(x0 + span / 2, z0 + span / 2);
    let zone = flora::zone(code);
    for (k, g) in ground.iter().enumerate() {
        let (x, z) = (x0 + (k % n) as i32 * s + s / 2, z0 + (k / n) as i32 * s + s / 2);
        let d = flora::density(g.cover, zone);
        // 稀稀拉拉的树再远就看不见了
        if d == 0.0 || g.water > g.top || g.id != GRASS && g.cover != 95 || cell > 3 && d < 0.3 {
            continue;
        }
        // 四格一簇，一样高、一样的树：连成整片画，边少
        let (bx, bz) = (x >> (cell + 1), z >> (cell + 1));
        let h = trees::hash01(bx, bz, 301);
        if h >= if d > 0.3 { d } else { d * 1.6 } {
            continue;
        }
        let kind = flora::species(zone, g.cover, bx << (cell + 1), bz << (cell + 1), trees::hash01(bx, bz, 302));
        let shape = trees::shape(kind, trees::STAGES, (h * 997.0) as u8);
        let top = g.top + (shape.high as f32 * (0.6 + 0.35 * trees::hash01(bx, bz, 303))) as i32;
        crowns[k] = Crown { lo: g.top + 1, hi: top, leaf: shape.cells[shape.branches].1, trunk: AIR };
    }
    crowns
}
