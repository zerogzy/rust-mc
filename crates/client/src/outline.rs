//! 选中框：把方块的几个盒子并成一个形状，只留外面的棱（原版 VoxelShape.forAllEdges）。

use glam::{DVec3, IVec3};
use world::BlockId;
use world::blocks::reg;

/// 最多多少条棱（和 prelude.wgsl 的 frame.lines 一致）。
const MAX: usize = 96;

fn cuts(boxes: &[[f32; 6]], a: usize) -> Vec<f32> {
    let mut v: Vec<f32> = boxes.iter().flat_map(|b| [b[a], b[a + 3]]).collect();
    v.sort_by(f32::total_cmp);
    v.dedup_by(|x, y| (*x - *y).abs() < 1e-6);
    v
}

/// 形状的棱（方块坐标）。
fn edges(boxes: &[[f32; 6]]) -> Vec<[[f32; 3]; 2]> {
    let c = [cuts(boxes, 0), cuts(boxes, 1), cuts(boxes, 2)];
    let n = [c[0].len(), c[1].len(), c[2].len()];
    let full = |i: [isize; 3]| {
        if (0..3).any(|a| i[a] < 0 || i[a] as usize + 1 >= n[a]) {
            return false;
        }
        let m: [f32; 3] = std::array::from_fn(|a| (c[a][i[a] as usize] + c[a][i[a] as usize + 1]) / 2.0);
        boxes.iter().any(|b| (0..3).all(|a| b[a] < m[a] && m[a] < b[a + 3]))
    };
    let mut out = Vec::new();
    for a in 0..3 {
        let (u, v) = ((a + 1) % 3, (a + 2) % 3);
        for i in 0..n[u] {
            for j in 0..n[v] {
                let mut start = None;
                for k in 0..n[a] {
                    let cell = |du: isize, dv: isize| {
                        let mut q = [0isize; 3];
                        (q[a], q[u], q[v]) = (k as isize, i as isize + du, j as isize + dv);
                        full(q)
                    };
                    let s = [cell(-1, -1), cell(0, -1), cell(-1, 0), cell(0, 0)];
                    let on = match s.iter().filter(|x| **x).count() {
                        1 | 3 => true,
                        2 => s[0] == s[3],
                        _ => false,
                    };
                    match (on, start) {
                        (true, None) => start = Some(k),
                        (false, Some(b)) => {
                            let p = |k: usize| {
                                let mut q = [0.0; 3];
                                (q[a], q[u], q[v]) = (c[a][k], c[u][i], c[v][j]);
                                q
                            };
                            out.push([p(b), p(k)]);
                            start = None;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    out.truncate(MAX);
    out
}

/// 准星指着的方块的选中框，坐标相对相机。
pub fn lines(id: BlockId, pos: IVec3, cam: DVec3) -> Vec<[[f32; 3]; 2]> {
    let r = reg();
    let o = r.shape_offset(id, pos.x, pos.z);
    let d = pos.as_dvec3() - cam;
    let at = |p: [f32; 3]| std::array::from_fn(|i| (d[i] + (p[i] + o[i]) as f64) as f32);
    edges(r.outline(id)).into_iter().map(|e| e.map(at)).collect()
}

#[cfg(test)]
mod tests {
    use super::edges;

    #[test]
    fn merged() {
        assert_eq!(edges(&[[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]).len(), 12);
        // 两个半砖拼成整块：中间没有棱
        assert_eq!(edges(&[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0], [0.0, 0.5, 0.0, 1.0, 1.0, 1.0]]).len(), 12);
        // 楼梯：8 个顶点的 L 形柱体，18 条棱
        assert_eq!(edges(&[[0.0, 0.0, 0.0, 1.0, 0.5, 1.0], [0.0, 0.5, 0.0, 1.0, 1.0, 0.5]]).len(), 18);
    }
}
