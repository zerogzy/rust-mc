// 照抄原版 26.3 net/minecraft/world/level/biome/{Climate,MultiNoiseBiomeSource}.java
// 改动：搜索时"上一次的结果"由查询的人拿着，不放在线程里（design.md D5）。

use crate::{BiomeKey, overworld_biomes};

/// 一个群系占的气候范围，已经量化（乘 10000）：温度、湿度、大陆性、侵蚀度、深度、怪异度，各（最小，最大）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParameterPoint {
    pub space: [[i64; 2]; 6],
    pub offset: i64,
}

pub(crate) fn quantize(v: f32) -> i64 {
    (v * 10000.0) as i64
}

type Space = [[i64; 2]; 7];
pub(crate) type Target = [i64; 7];

pub(crate) struct Leaf {
    space: Space,
    biome: BiomeKey,
}

enum Node {
    Leaf(Leaf),
    Tree { space: Space, children: Vec<Node> },
}

const CHILDREN_PER_NODE: usize = 19;

impl Node {
    fn space(&self) -> &Space {
        match self {
            Self::Leaf(l) => &l.space,
            Self::Tree { space, .. } => space,
        }
    }

    fn search<'a>(&'a self, target: &Target, candidate: Option<&'a Leaf>) -> Option<&'a Leaf> {
        let children = match self {
            Self::Leaf(l) => return Some(l),
            Self::Tree { children, .. } => children,
        };
        let mut closest = candidate;
        let mut best = candidate.map_or(i64::MAX, |l| distance(&l.space, target));
        for child in children {
            if best > distance(child.space(), target) {
                let leaf = child.search(target, closest);
                let d = leaf.map_or(i64::MAX, |l| distance(&l.space, target));
                if best > d {
                    (best, closest) = (d, leaf);
                }
            }
        }
        closest
    }
}

fn distance(space: &Space, target: &Target) -> i64 {
    space.iter().zip(target).map(|(&[min, max], &t)| (t - max).max(min - t).max(0)).map(|d| d * d).sum()
}

fn center(p: [i64; 2]) -> i64 {
    (p[0] + p[1]) / 2
}

/// 从 `dimension` 起轮着比每一维的中点。
fn sort_by_centers<T>(nodes: &mut [T], space: impl Fn(&T) -> Space, dimension: usize, absolute: bool) {
    let key = |n: &T| -> Target {
        std::array::from_fn(|d| {
            let c = center(space(n)[(dimension + d) % 7]);
            if absolute { c.abs() } else { c }
        })
    };
    nodes.sort_by_cached_key(key);
}

fn bounds<'a>(mut spaces: impl Iterator<Item = &'a Space>) -> Space {
    let first = *spaces.next().unwrap();
    spaces.fold(first, |a, b| std::array::from_fn(|d| [a[d][0].min(b[d][0]), a[d][1].max(b[d][1])]))
}

fn build(mut leaves: Vec<Leaf>) -> Node {
    if leaves.len() == 1 {
        return Node::Leaf(leaves.pop().unwrap());
    }
    let space = bounds(leaves.iter().map(|l| &l.space));
    if leaves.len() <= CHILDREN_PER_NODE {
        leaves.sort_by_cached_key(|l| l.space.iter().map(|&p| center(p).abs()).sum::<i64>());
        return Node::Tree { space, children: leaves.into_iter().map(Node::Leaf).collect() };
    }
    let size = expected_children(leaves.len());
    // 每一维都试着切一遍，取总边长最小的。排序是稳定的，上一维排好的次序会带到下一维，照原版。
    let mut best = (i64::MAX, 0);
    let mut order: Vec<usize> = (0..leaves.len()).collect();
    let mut best_order = Vec::new();
    for d in 0..7 {
        sort_by_centers(&mut order, |&i| leaves[i].space, d, false);
        let cost = order.chunks(size).map(|b| bounds(b.iter().map(|&i| &leaves[i].space)).iter().map(|p| (p[1] - p[0]).abs()).sum::<i64>()).sum();
        if best.0 > cost {
            best = (cost, d);
            best_order = order.clone();
        }
    }
    let mut leaves: Vec<Option<Leaf>> = leaves.into_iter().map(Some).collect();
    let mut buckets: Vec<(Space, Vec<Leaf>)> = best_order
        .chunks(size)
        .map(|b| b.iter().map(|&i| leaves[i].take().unwrap()).collect::<Vec<_>>())
        .map(|b| (bounds(b.iter().map(|l| &l.space)), b))
        .collect();
    sort_by_centers(&mut buckets, |b| b.0, best.1, true);
    Node::Tree { space, children: buckets.into_iter().map(|(_, b)| build(b)).collect() }
}

/// 比节点数小的最大的 19 的幂。
fn expected_children(nodes: usize) -> usize {
    let mut size = CHILDREN_PER_NODE;
    while size * CHILDREN_PER_NODE < nodes {
        size *= CHILDREN_PER_NODE;
    }
    size
}

/// 按气候参数找最近的群系。
pub struct MultiNoiseBiomeSource {
    parameters: Vec<(ParameterPoint, BiomeKey)>,
    root: Node,
}

impl MultiNoiseBiomeSource {
    pub fn new(parameters: Vec<(ParameterPoint, BiomeKey)>) -> Self {
        assert!(!parameters.is_empty(), "群系参数表是空的");
        let leaf = |(p, biome): &(ParameterPoint, BiomeKey)| {
            let space = std::array::from_fn(|d| p.space.get(d).copied().unwrap_or([p.offset; 2]));
            Leaf { space, biome: *biome }
        };
        let root = build(parameters.iter().map(leaf).collect());
        Self { parameters, root }
    }

    /// 原版主世界的参数表。
    pub fn overworld() -> Self {
        Self::new(overworld_biomes::parameters())
    }

    pub fn parameters(&self) -> &[(ParameterPoint, BiomeKey)] {
        &self.parameters
    }

    /// `last` 是上一次的结果，距离并列时优先用它；单独查一次时给 `None`。
    pub(crate) fn find<'a>(&'a self, target: &Target, last: &mut Option<&'a Leaf>) -> BiomeKey {
        *last = self.root.search(target, *last);
        last.expect("参数表不是空的").biome
    }
}
