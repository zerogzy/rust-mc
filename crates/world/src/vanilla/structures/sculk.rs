//! 远古城市的幽匿。原版的地物片跨区块读写，独立放置再合并会同时改变脉络和随机数。
//! 同一座城按起点向外、同圈先 z 后 x 放（vanilla-structures 设计 D8）。

use super::super::decor::Patch;
use super::{Built, Gen, Structures, Task, nine};
use levelgen::feature::{FeatureChunk, Region, WorldGenLevel, WorldgenRandom};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;
use structure::StructureStart;
use structure::pool::StructurePoolElement;

type Coord = (i32, i32);

fn has_feature(element: &StructurePoolElement) -> bool {
    match element {
        StructurePoolElement::Feature { .. } => true,
        StructurePoolElement::List { elements, .. } => elements.iter().any(has_feature),
        _ => false,
    }
}

fn centers(start: &StructureStart) -> impl Iterator<Item = Coord> + '_ {
    // 数据包能把地物换掉或放进列表。重放的是整项任务，必须包括耗用同一随机源的所有地物。
    let (cx, cz) = (start.chunk.x, start.chunk.z);
    start.pieces.iter().filter(|p| has_feature(&p.element)).flat_map(move |piece| {
        // 列表里的地物会在片的包围盒碰到的每个区块各放一次，与 parts 的调用范围相同。
        let b = piece.bounding_box;
        let xs = (b.min.x >> 4).max(cx - super::REACH)..=(b.max.x >> 4).min(cx + super::REACH);
        let zs = (b.min.z >> 4).max(cz - super::REACH)..=(b.max.z >> 4).min(cz + super::REACH);
        zs.flat_map(move |z| xs.clone().map(move |x| (x, z)))
    })
}

fn distance(a: Coord, b: Coord) -> u32 {
    a.0.abs_diff(b.0).max(a.1.abs_diff(b.1))
}

pub(super) fn near_patch(start: &StructureStart, x: i32, z: i32) -> bool {
    &*start.structure == "minecraft:ancient_city" && centers(start).any(|p| distance(p, (x, z)) <= 1)
}

pub(super) struct Patches(BTreeMap<Coord, Patch>);

impl Patches {
    pub(super) fn bytes(&self) -> usize {
        self.0.values().map(|p| size_of::<Patch>() + size_of_val(&*p.cells) + size_of_val(&*p.loot)).sum()
    }

    pub(super) fn chunk(&self, x: i32, z: i32) -> Option<&Patch> {
        self.0.get(&(x, z))
    }
}

impl Structures {
    pub(super) fn patches(&self, g: &Gen, x: i32, z: i32) -> Option<Arc<Patches>> {
        let mut city = None;
        let mut overlap = false;
        self.touching(g, [x - 1, z - 1], [x + 1, z + 1], |s| {
            if near_patch(s, x, z) {
                overlap |= city.is_some();
                city = Some(s.clone());
            }
        });
        // 自定义结构集允许两座城的地物重叠。此时走普通的逐列装饰，不能拿其中一座的结果代替另一座。
        if overlap {
            return None;
        }
        let city = city?;
        let job = self.loaded.data.placement_index(&city.structure)?;
        let start = (city.chunk.x, city.chunk.z);
        let order = |&(x, z): &Coord| (distance(start, (x, z)), z, x);
        // 两片各自的九个区块没有交集，也没有第三片连起来时，互不影响。
        let mut remaining: BTreeSet<_> = centers(&city).collect();
        let mut group = vec![*remaining.iter().find(|&&p| distance(p, (x, z)) <= 1)?];
        remaining.remove(&group[0]);
        let mut i = 0;
        while i < group.len() {
            let at = group[i];
            remaining.retain(|&p| {
                if distance(p, at) > 2 {
                    return true;
                }
                group.push(p);
                false
            });
            i += 1;
        }
        let &(cx, cz) = group.iter().min_by_key(|&p| order(p))?;
        // 缓存键同时区分城市起点和组内第一片。每个方向最多偏移八个区块。
        let key = |s: i32, c: i32| s * (2 * super::REACH + 1) + (c - s);
        let (kx, kz) = (key(start.0, cx), key(start.1, cz));
        if let Some(result) = self.sculk.peek(kx, kz) {
            return Some(result);
        }
        let mut area: Vec<_> = group.iter().flat_map(|&(a, b)| nine(a, b)).collect();
        area.sort_unstable_by_key(order);
        area.dedup();
        // 另一座城的斑块只碰到这组的边缘时，中心也要和边缘一起退回普通装饰。
        let (mut lo, mut hi) = ([cx, cz], [cx, cz]);
        for &(a, b) in &group {
            lo = [lo[0].min(a - 2), lo[1].min(b - 2)];
            hi = [hi[0].max(a + 2), hi[1].max(b + 2)];
        }
        self.touching(g, lo, hi, |s| {
            if s.structure == city.structure && s.chunk != city.chunk {
                overlap |= centers(s).any(|p| group.iter().any(|&q| distance(p, q) <= 2));
            }
        });
        if overlap {
            return Some(self.sculk.get(kx, kz, || Patches(BTreeMap::new())));
        }
        // 只取下层的地形和模板，不取装饰清单。占缓存位置以前把依赖备齐。
        let mut chunks = BTreeMap::new();
        let mut builds = BTreeMap::new();
        for &(a, b) in &area {
            let terrain = if let Some(built) = self.built(g, a, b) {
                let terrain = built.before.as_ref().unwrap_or(&built.chunk).clone();
                builds.insert((a, b), built);
                terrain
            } else {
                g.bare(a, b)
            };
            chunks.insert((a, b), terrain);
        }
        // 同正常装饰一样，中心区块从延迟模板前开始，邻块读放好模板的地形。
        // 先放的地物能改变宝藏的支撑和高度。只取中心区块，邻块和容器各由自己的装饰清单负责。
        let mut prior = BTreeMap::new();
        for (&(a, b), built) in &builds {
            let end = built.jobs.partition_point(|j| (j.step, j.index) < job);
            let earlier = &built.jobs[..end];
            if !earlier.iter().flat_map(|j| &j.tasks).any(|t| matches!(t, Task::Feature(..) | Task::Treasure { .. } | Task::Template(_))) {
                continue;
            }
            let mut around = nine(a, b).map(|(x, z)| self.terrain(g, x, z));
            around[4] = chunks[&(a, b)].clone();
            let biome = |x, y, z| g.noise.noise_biome(x, y, z);
            let mut level = Region::new(&g.features, around, g.seed as i64, g.sea_level, &biome);
            let mut random = WorldgenRandom::new(0);
            let seed = random.set_decoration_seed(g.seed as i64, a * 16, b * 16);
            let (mut loot, mut chests) = (Vec::new(), Vec::new());
            for j in earlier {
                level.begin_step(j.step as usize);
                j.place(&g.features, &mut level, &mut random, seed, &mut loot, &mut chests);
            }
            prior.insert((a, b), level.center_writes().collect());
        }
        Some(self.sculk.get(kx, kz, || replay(g, job, area, &group, builds, chunks, prior)))
    }
}

fn replay(
    g: &Gen, job: (u8, u32), area: Vec<Coord>, group: &[Coord], builds: BTreeMap<Coord, Arc<Built>>, mut chunks: BTreeMap<Coord, Arc<FeatureChunk>>,
    prior: BTreeMap<Coord, Vec<(structure::BlockPos, levelgen::feature::State)>>,
) -> Patches {
    let mut patches: BTreeMap<_, _> = area.iter().map(|&c| (c, Patch { job, cells: Vec::new(), loot: Vec::new() })).collect();
    let mut touched = HashSet::new();
    let biome = |x, y, z| g.noise.noise_biome(x, y, z);
    for at @ (cx, cz) in area {
        let Some(built) = builds.get(&at) else { continue };
        // 本区块的前序任务也要等轮到它才可见。只写动过的格子，保留其他格子上已经蔓延过来的幽匿。
        let chunk = chunks.get_mut(&at).unwrap();
        for &(p, s) in prior.get(&at).into_iter().flatten() {
            Arc::make_mut(chunk).set(&g.features, p.x, p.y, p.z, s);
        }
        let Some(tasks) = built.jobs.iter().find(|j| (j.step, j.index) == job) else { continue };
        // 没有斑块的区块也得等轮到它再放模板，盖住前面从邻居蔓延过来的幽匿。
        if !group.contains(&at) {
            let chunk = chunks.get_mut(&at).unwrap();
            for task in &tasks.tasks {
                if let Task::Template(cells) = task {
                    for &(p, s) in cells {
                        Arc::make_mut(chunk).set(&g.features, p.x, p.y, p.z, s);
                        if built.jobs.len() > 1 {
                            touched.insert(p);
                        }
                    }
                }
            }
        }
        let mut random = WorldgenRandom::new(0);
        let seed = random.set_decoration_seed(g.seed as i64, cx * 16, cz * 16);
        random.set_feature_seed(seed, job.1 as i32, job.0 as i32);
        let mut region = group.contains(&at).then(|| {
            Region::new(&g.features, nine(cx, cz).map(|p| chunks[&p].clone()), g.seed as i64, g.sea_level, &biome)
        });
        let patch = patches.get_mut(&at).unwrap();
        for task in &tasks.tasks {
            match task {
                Task::Container => patch.loot.push(random.next_long()),
                Task::Feature(f, pos) => {
                    if let Some(level) = &mut region {
                        f.place(&g.features, level, &mut random, *pos);
                    }
                }
                Task::Template(cells) => {
                    if let Some(level) = &mut region {
                        for &(p, s) in cells {
                            level.set_block(p, s);
                            touched.insert(p);
                        }
                    }
                }
                Task::Sink | Task::Treasure { .. } => unreachable!("远古城市是拼图结构"),
            }
        }
        if let Some(region) = region {
            touched.extend(region.changes().into_iter().map(|(p, _)| p));
            chunks.extend(nine(cx, cz).into_iter().zip(region.into_chunks()));
        }
    }
    for p in touched {
        let at = (p.x >> 4, p.z >> 4);
        let state = chunks[&at].get(p.x, p.y, p.z);
        // 混合任务还要在城市那一步写回模板，即使它恰好等于所有结构放完后的状态。
        if builds.get(&at).is_none_or(|b| b.jobs.len() > 1 || b.chunk.get(p.x, p.y, p.z) != state) {
            patches.get_mut(&at).unwrap().cells.push((p, state));
        }
    }
    for p in patches.values_mut() {
        p.cells.sort_unstable_by_key(|(p, _)| (p.x, p.z, p.y));
    }
    Patches(patches)
}
