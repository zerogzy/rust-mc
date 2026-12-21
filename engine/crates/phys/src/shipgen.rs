//! 随机生成一艘船（测试和基准用）：空心船壳 + 甲板 + 船楼 + 桅杆，形状和材料随种子变。
//!
//! 船壳是半个椭球截出来的：长 L（z）、宽 B（x）、深 D（y，向下），只留外面一层；
//! 龙骨压一排石头/铁块当配重，甲板用另一种木板，船楼一圈玻璃窗。
//! 给一个目标方块数，按面积 ∝ 尺寸² 迭代缩放，结果在目标的 ±10% 以内。

use glam::IVec3;
use world::BlockId;

/// 小而快的确定性随机数（xorshift64*）。
#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// [0, 1)
    pub fn f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.f64()
    }

    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[(self.next_u64() % v.len() as u64) as usize]
    }
}

fn id(name: &str) -> BlockId {
    world::id_of(name).unwrap_or_else(|| panic!("方块表里没有 {name}"))
}

struct Shape {
    beam: f64,
    length: f64,
    depth: f64,
    /// 船头尖的程度。
    bow: f64,
}

fn build(rng: &mut Rng, s: &Shape) -> Vec<(IVec3, BlockId)> {
    let hulls = ["oak_planks", "spruce_planks", "dark_oak_planks", "birch_planks"];
    let decks = ["spruce_planks", "oak_planks", "jungle_planks"];
    let ballast = ["stone", "cobblestone", "iron_block"];
    let (hull, deck, keel) = (id(rng.pick(&hulls)), id(rng.pick(&decks)), id(rng.pick(&ballast)));
    let (glass, log, wool) = (id("glass"), id("spruce_log"), id("white_wool"));

    let (hb, hl, d) = (s.beam / 2.0, s.length / 2.0, s.depth);
    let (xi, zi, yi) = (hb.ceil() as i32 + 1, hl.ceil() as i32 + 1, d.ceil() as i32 + 1);
    // 船壳内部：y 从 −d 到 0（甲板在 y = 0）。z 越靠前越窄（船头）。
    let inside = |x: i32, y: i32, z: i32| -> bool {
        if y > 0 || y < -yi {
            return false;
        }
        let (fx, fy, fz) = ((x as f64 + 0.5) / hb, (y as f64 - 0.5) / d, (z as f64 + 0.5) / hl);
        let taper = if fz > 0.0 { 1.0 - s.bow * fz * fz } else { 1.0 - 0.3 * fz * fz };
        let w = fx / taper.max(0.05);
        w * w + fy * fy + fz * fz * 0.6 <= 1.0 && fz.abs() <= 1.0
    };
    let mut out = Vec::new();
    for x in -xi..=xi {
        for z in -zi..=zi {
            for y in -yi..=0 {
                if !inside(x, y, z) {
                    continue;
                }
                let shell = [(1, 0, 0), (-1, 0, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)].iter().any(|&(a, b, c)| !inside(x + a, y + b, z + c));
                if y == 0 {
                    out.push((IVec3::new(x, y, z), deck));
                } else if shell {
                    let low = !inside(x, y - 1, z) && x.abs() <= 1;
                    out.push((IVec3::new(x, y, z), if low { keel } else { hull }));
                }
            }
        }
    }
    // 船楼：船尾一个方盒子，四周玻璃。
    let (cw, cl, ch) = ((hb * 0.6) as i32, (hl * 0.25) as i32 + 1, 3 + (rng.f64() * 2.0) as i32);
    let cz = -(hl * 0.55) as i32;
    for x in -cw..=cw {
        for z in cz - cl..=cz + cl {
            for y in 1..=ch + 1 {
                let edge = x.abs() == cw || z == cz - cl || z == cz + cl;
                let roof = y == ch + 1;
                if roof {
                    out.push((IVec3::new(x, y, z), deck));
                } else if edge {
                    let window = y == 2 && (x + z) % 2 == 0;
                    out.push((IVec3::new(x, y, z), if window { glass } else { hull }));
                }
            }
        }
    }
    // 桅杆 + 帆。
    let mast_h = (s.length * 0.45) as i32 + 4;
    let mz = (hl * 0.2) as i32;
    for y in 1..=mast_h {
        out.push((IVec3::new(0, y, mz), log));
    }
    let sail_w = (hb * 0.9) as i32;
    for y in mast_h / 3..mast_h - 1 {
        for x in -sail_w..=sail_w {
            if x != 0 {
                out.push((IVec3::new(x, y, mz + 1), wool));
            }
        }
    }
    out.sort_by_key(|(p, _)| (p.x, p.y, p.z));
    out.dedup_by_key(|(p, _)| *p);
    out
}

/// 随机生成一艘约 `target` 个方块的船。局部坐标原点在甲板中间。
pub fn random_ship(seed: u64, target: usize) -> Vec<(IVec3, BlockId)> {
    let mut rng = Rng::new(seed);
    let beam_ratio = rng.range(0.22, 0.38);
    let depth_ratio = rng.range(0.12, 0.2);
    let bow = rng.range(0.4, 0.9);
    let style = rng.next_u64();
    // 方块数 ≈ k·L²，先猜一个 L，再迭代修正。
    let mut length = (target as f64 / 1.3).sqrt();
    let mut best = Vec::new();
    for _ in 0..6 {
        let shape = Shape { beam: length * beam_ratio, length, depth: length * depth_ratio, bow };
        let mut r = Rng::new(style);
        best = build(&mut r, &shape);
        let ratio = target as f64 / best.len().max(1) as f64;
        if (ratio - 1.0).abs() < 0.05 {
            break;
        }
        length *= ratio.sqrt();
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_close_to_target() {
        for seed in 0..20 {
            for target in [500, 3000, 20000] {
                let n = random_ship(seed, target).len();
                assert!((n as f64 / target as f64 - 1.0).abs() < 0.1, "种子 {seed} 目标 {target} 实际 {n}");
            }
        }
    }

    #[test]
    fn deterministic() {
        assert_eq!(random_ship(7, 3000), random_ship(7, 3000));
    }
}
