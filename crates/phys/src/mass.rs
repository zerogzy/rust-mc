//! 质量属性：总质量、重心、惯性张量。加一个方块、减一个方块都是 O(1)。
//!
//! 只累加三个量（局部坐标，原点是格子原点）：
//! - M = Σ m
//! - F = Σ m·c（一阶矩，c 是方块中心）
//! - S = Σ m·c·cᵀ（二阶矩）
//!
//! 每个方块自身当作边长 1 的实心立方体，绕自己中心的转动惯量是 m/6（每个主轴），和 Sable 一样。
//! 绕重心的惯性张量 = Σ[m(|c|²I − ccᵀ) + m/6·I] − M(|g|²I − ggᵀ)，g = F/M。
//! 用平行轴定理一次算出，不用遍历方块。
//!
//! 大物体（几万格、坐标几百）累加时会有抵消误差：用双精度，并且坐标相对一个固定参考点（格子原点附近）累加，误差在 1e-9 量级。

use glam::{DMat3, DVec3};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MassSums {
    pub m: f64,
    pub first: DVec3,
    /// 二阶矩（对称），按 xx, yy, zz, xy, xz, yz 存。
    pub second: [f64; 6],
}

impl MassSums {
    /// 在格子 (x,y,z) 加（m > 0）或减（m < 0）质量 m。
    #[inline]
    pub fn add(&mut self, cell: glam::IVec3, m: f64) {
        let c = cell.as_dvec3() + 0.5;
        self.m += m;
        self.first += c * m;
        let s = &mut self.second;
        s[0] += m * c.x * c.x;
        s[1] += m * c.y * c.y;
        s[2] += m * c.z * c.z;
        s[3] += m * c.x * c.y;
        s[4] += m * c.x * c.z;
        s[5] += m * c.y * c.z;
    }

    pub fn merge(&mut self, o: &MassSums) {
        self.m += o.m;
        self.first += o.first;
        for i in 0..6 {
            self.second[i] += o.second[i];
        }
    }

    /// 重心（局部坐标）。没有质量时返回 None。
    pub fn center(&self) -> Option<DVec3> {
        (self.m > 1e-12).then(|| self.first / self.m)
    }

    /// 绕重心的惯性张量（局部坐标）。
    pub fn inertia(&self) -> DMat3 {
        let Some(g) = self.center() else { return DMat3::ZERO };
        let s = &self.second;
        // 绕原点：Σ m(|c|²I − ccᵀ) + Σ m/6·I
        let tr = s[0] + s[1] + s[2];
        let own = self.m / 6.0;
        let origin = DMat3::from_cols(
            DVec3::new(tr - s[0] + own, -s[3], -s[4]),
            DVec3::new(-s[3], tr - s[1] + own, -s[5]),
            DVec3::new(-s[4], -s[5], tr - s[2] + own),
        );
        // 平行轴定理移到重心。
        let gg = g.dot(g);
        let shift = DMat3::from_cols(
            DVec3::new(gg - g.x * g.x, -g.x * g.y, -g.x * g.z),
            DVec3::new(-g.y * g.x, gg - g.y * g.y, -g.y * g.z),
            DVec3::new(-g.z * g.x, -g.z * g.y, gg - g.z * g.z),
        ) * self.m;
        origin - shift
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    fn close(a: DMat3, b: DMat3) -> bool {
        (a - b).to_cols_array().iter().all(|v| v.abs() < 1e-9)
    }

    #[test]
    fn one_block() {
        let mut s = MassSums::default();
        s.add(IVec3::new(100, -40, 7), 3.0);
        assert_eq!(s.center(), Some(DVec3::new(100.5, -39.5, 7.5)));
        assert!(close(s.inertia(), DMat3::from_diagonal(DVec3::splat(0.5))));
    }

    #[test]
    fn two_blocks_parallel_axis() {
        // 两个 1 质量的格子沿 x 相邻：绕 y、z 轴各多 2·0.5² = 0.5。
        let mut s = MassSums::default();
        s.add(IVec3::new(0, 0, 0), 1.0);
        s.add(IVec3::new(1, 0, 0), 1.0);
        let i = s.inertia();
        let want = DMat3::from_diagonal(DVec3::new(2.0 / 6.0, 2.0 / 6.0 + 0.5, 2.0 / 6.0 + 0.5));
        assert!(close(i, want), "{i:?}");
    }

    #[test]
    fn add_remove_matches_rebuild() {
        let mut inc = MassSums::default();
        let cells: Vec<IVec3> = (0..200).map(|i| IVec3::new(i % 7 + 300, i / 7 % 5 - 20, i / 35)).collect();
        for c in &cells {
            inc.add(*c, 1.5);
        }
        for c in cells.iter().step_by(3) {
            inc.add(*c, -1.5);
        }
        let mut fresh = MassSums::default();
        for (i, c) in cells.iter().enumerate() {
            if i % 3 != 0 {
                fresh.add(*c, 1.5);
            }
        }
        assert!((inc.m - fresh.m).abs() < 1e-9);
        assert!((inc.center().unwrap() - fresh.center().unwrap()).length() < 1e-9);
        assert!(close(inc.inertia(), fresh.inertia()));
    }
}
