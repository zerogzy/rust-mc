//! 地物类型 `minecraft:ore`（openspec 变更 mod-worldgen，design.md D3、D4）。
//! 照原版 26.3 net/minecraft/world/level/levelgen/feature/{AbstractOreFeature,OreFeature}.java
//! 改动：只写落在一列、给定区段里的方块；每一格要用的随机数由（矿脉种子, 格子）算，不按顺序取，相邻两列才算得一样；
//! 地面往下超过 127 格的深处和最深处一样（`crate::ore` 的规矩）。

use super::{Depth, Grounds, LOW, Modifier, RandomSource, SPAN, Spot, walk};
use crate::blocks::Registry;
use crate::{AIR, BlockId, Column, WORLD_HEIGHT, idx, reg};
use glam::{DVec3, IVec3};
use std::sync::Arc;

/// `RuleTest`。方块、标签在解析时查好：每个方块一位太大，直接存方块下标的名单。
pub(super) enum Rule {
    Always,
    /// 这些方块（按方块下标，已排序）：`block_match`、`tag_match`。
    Blocks(Vec<u16>),
    State(BlockId),
    /// 原版的 y。
    Height(i32, i32),
    RandomBlock(u16, f32),
    All(Vec<Rule>),
    Any(Vec<Rule>),
    Not(Box<Rule>),
}

impl Rule {
    pub(super) fn test(&self, r: &Registry, id: BlockId, v: i32, random: &mut RandomSource) -> bool {
        let block = |id: BlockId| r.state(id).block;
        match self {
            Self::Always => true,
            Self::Blocks(b) => b.binary_search(&block(id)).is_ok(),
            Self::State(s) => *s == id,
            Self::Height(a, b) => (*a..=*b).contains(&v),
            Self::RandomBlock(b, p) => *b == block(id) && random.next_float() < *p,
            Self::All(l) => l.iter().all(|t| t.test(r, id, v, random)),
            Self::Any(l) => l.iter().any(|t| t.test(r, id, v, random)),
            Self::Not(t) => !t.test(r, id, v, random),
        }
    }
}

pub(super) struct Ore {
    pub targets: Vec<(Rule, BlockId)>,
    pub size: i32,
    pub discard: f32,
}

/// 往哪写：列 `c` 的这些区段（按位）。
pub(super) struct Target<'a, 'b> {
    pub col: &'a mut Column,
    pub c: (i32, i32),
    pub which: u128,
    pub ground: Option<&'a Grounds<'b>>,
}

/// 矿脉最多往上下伸出几格（size 64 时 2 + 4.5）。
const TALL: i32 = 8;

/// 走一遍修饰器，把碰得到这些区段的矿脉放进去。`seed` = 种子、起源列、步骤、地物。
pub(super) fn scatter(ore: &Ore, placement: &[Modifier], seed: &[u64; 5], top: i32, o: (i32, i32), t: &mut Target) {
    let depth = Depth::new(top);
    let start = Spot { x: o.0 * 16, z: o.1 * 16, v: None };
    // 太薄的地层（深海底）不把整份矿都塞进去
    let keep = (2.0 / depth.squeeze).min(1.0);
    let mut r = RandomSource::of(seed);
    walk(placement, start, &mut r, &mut |s, vein| {
        let y = match s.v {
            None => 0,
            Some(v) if v < LOW || depth.y(v) < 1 => return,
            Some(v) => depth.y(v),
        };
        if keep >= 1.0 || RandomSource::of(&[vein, 1]).next_float() < keep {
            place(ore, IVec3::new(s.x, y, s.z), vein, depth, t);
        }
    });
    // 更深的地方每 16 格一层，和最深的 16 格（原版 y −64 到 −49）一样
    let base = top - SPAN;
    for k in 0..((base - 1).max(0) + 15) / 16 {
        let low = base - 16 * (k + 1);
        if !touches(t.which, low, low + 15) {
            continue;
        }
        let [a, b, c, d, e] = *seed;
        let mut r = RandomSource::of(&[a, b, c, d, e, k as u64 + 1]);
        walk(placement, start, &mut r, &mut |s, vein| {
            if let Some(v) = s.v
                && (LOW..LOW + 16).contains(&v)
                && low + (v - LOW) >= 1
            {
                place(ore, IVec3::new(s.x, low + (v - LOW), s.z), vein, depth, t);
            }
        });
    }
}

/// 中心在 lo..=hi 高度的矿脉碰不碰得到这些区段。
fn touches(which: u128, lo: i32, hi: i32) -> bool {
    let sec = |y: i32| y.clamp(0, WORLD_HEIGHT - 1) >> 4;
    (sec(lo - TALL)..=sec(hi + TALL)).any(|s| which >> s & 1 != 0)
}

/// `OreFeature.place` 和 `doPlace`。
fn place(ore: &Ore, at: IVec3, seed: u64, depth: Depth, t: &mut Target) {
    let spread = ore.size as f64 / 8.0;
    let wide = spread.ceil() as i32 + 5;
    let (x0, z0) = (t.c.0 * 16, t.c.1 * 16);
    let off = |p: i32, lo: i32| p + wide < lo || p - wide > lo + 15;
    if off(at.x, x0) || off(at.z, z0) || !touches(t.which, at.y, at.y) {
        return;
    }
    let mut r = RandomSource::new(seed);
    let dir = r.next_float() as f64 * std::f64::consts::PI;
    let side = DVec3::new(dir.sin(), 0.0, dir.cos()) * spread;
    let mut tilt = || r.next_int(3) as f64 - 2.0;
    let (a, b) = (at.as_dvec3() + side + DVec3::Y * tilt(), at.as_dvec3() - side + DVec3::Y * tilt());
    let size = ore.size;
    let mut balls: Vec<(DVec3, f64)> = (0..size)
        .map(|i| {
            let step = i as f32 / size as f32;
            let ss = r.next_double() * size as f64 / 16.0;
            (a.lerp(b, step as f64), (((std::f32::consts::PI * step).sin() as f64 + 1.0) * ss + 1.0) / 2.0)
        })
        .collect();
    // 整个被别的球包住的不要
    for i in 0..balls.len() {
        for j in i + 1..balls.len() {
            let (p, q) = (balls[i], balls[j]);
            if p.1 <= 0.0 {
                break;
            }
            let dr = p.1 - q.1;
            if q.1 > 0.0 && dr * dr > (p.0 - q.0).length_squared() {
                balls[if dr > 0.0 { j } else { i }].1 = -1.0;
            }
        }
    }
    let reg = reg();
    // 每格只试一次：换成矿以后不能再拿矿去试
    let mut tested = std::collections::HashSet::new();
    for (c, rad) in balls.into_iter().filter(|b| b.1 > 0.0) {
        let (lo, hi) = ((c - rad).floor().as_ivec3(), (c + rad).floor().as_ivec3());
        for x in lo.x.max(x0)..=hi.x.min(x0 + 15) {
            for z in lo.z.max(z0)..=hi.z.min(z0 + 15) {
                for y in lo.y.max(0)..=hi.y.min(WORLD_HEIGHT - 1) {
                    let p = IVec3::new(x, y, z);
                    if (p.as_dvec3() + 0.5 - c).length_squared() >= rad * rad || t.which >> (y >> 4) & 1 == 0 || !tested.insert(p) {
                        continue;
                    }
                    let Some(s) = &mut t.col.sections[(y >> 4) as usize] else { continue };
                    let i = idx((x & 15) as usize, (y & 15) as usize, (z & 15) as usize);
                    let mut random = RandomSource::of(&[seed, x as u64, y as u64, z as u64]);
                    let hit = ore.targets.iter().find(|(rule, _)| {
                        rule.test(reg, s[i], depth.v(y), &mut random) && (skip_air_check(&mut random, ore.discard) || !near_air(t.ground, p))
                    });
                    if let Some(&(_, id)) = hit {
                        Arc::make_mut(s).set(i, id);
                    }
                }
            }
        }
    }
}

/// `AbstractOreFeature.shouldSkipAirCheck`。
fn skip_air_check(r: &mut RandomSource, discard: f32) -> bool {
    discard <= 0.0 || discard < 1.0 && r.next_float() >= discard
}

fn near_air(g: Option<&Grounds>, p: IVec3) -> bool {
    g.is_some_and(|g| [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z].into_iter().any(|d| {
        let q = p + d;
        g.at(q.x, q.z).is_some_and(|c| c.block_at(q.y) == AIR)
    }))
}
