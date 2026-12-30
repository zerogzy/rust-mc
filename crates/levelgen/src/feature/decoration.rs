// 照抄原版 26.3 net/minecraft/world/level/biome/FeatureSorter.java、net/minecraft/util/Graph.java、
// net/minecraft/world/level/chunk/ChunkGenerator.java 的 applyBiomeDecoration
// 改动：不生成结构；不做的地物占着编号跳过（design.md D3）；成环时直接报出环上的地物，不去缩小范围。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use structure::BlockPos;

use super::data::FeatureData;
use super::placement::PlacedFeature;
use super::random::WorldgenRandom;
use super::world::WorldGenLevel;
use crate::{BiomeKey, Error};

/// 地物的总次序：每个装饰阶段一串放置配置的名字。`sources` 是每个群系的清单，次序有影响。
pub fn sort_features(sources: &[&[Vec<String>]]) -> Result<Vec<Vec<String>>, Error> {
    // 每个地物按第一次出现的先后编号；同名就是同一个
    let mut names: Vec<&str> = Vec::new();
    let mut indices: HashMap<&str, usize> = HashMap::new();
    // 键是（阶段，编号）
    let mut edges: BTreeMap<(usize, usize), BTreeSet<(usize, usize)>> = BTreeMap::new();
    for steps in sources {
        let mut list = Vec::new();
        for (step, features) in steps.iter().enumerate() {
            for name in features {
                let index = *indices.entry(name).or_insert_with(|| {
                    names.push(name);
                    names.len() - 1
                });
                list.push((step, index));
            }
        }
        for (i, node) in list.iter().enumerate() {
            edges.entry(*node).or_default().extend(list.get(i + 1));
        }
    }
    // 深度优先的后序反过来就是总次序。用显式的栈，数据包里的清单再长也不会爆栈
    let mut sorted = Vec::new();
    let mut done = BTreeSet::new();
    for start in edges.keys() {
        if done.contains(start) {
            continue;
        }
        let mut visiting = BTreeSet::from([*start]);
        let mut stack = vec![(*start, edges[start].iter())];
        while let Some((node, next)) = stack.last_mut() {
            match next.next() {
                Some(to) if visiting.contains(to) => {
                    let ring: Vec<&str> = stack.iter().map(|(n, _)| *n).skip_while(|n| n != to).map(|(_, i)| names[i]).collect();
                    return Err(Error(format!("地物的先后次序成环：{}", ring.join(" → "))));
                }
                Some(to) if done.contains(to) => {}
                Some(to) => {
                    visiting.insert(*to);
                    stack.push((*to, edges[to].iter()));
                }
                None => {
                    let node = *node;
                    visiting.remove(&node);
                    done.insert(node);
                    sorted.push(node);
                    stack.pop();
                }
            }
        }
    }
    let steps = sources.iter().map(|s| s.len()).max().unwrap_or(0);
    let mut out = vec![Vec::new(); steps];
    for (step, index) in sorted.into_iter().rev() {
        out[step].push(names[index].to_owned());
    }
    Ok(out)
}

/// 只放在地下（或者归洞穴）的放置配置，这一版不做；`ore_` 开头的矿脉也算。
const UNDERGROUND: [&str; 28] = [
    "lake_lava_surface",
    "lake_lava_underground",
    "rooted_sulfur_spring",
    "sulfur_pool",
    "amethyst_geode",
    "large_dripstone",
    "fossil_lower",
    "fossil_upper",
    "monster_room",
    "monster_room_deep",
    "underwater_magma",
    "cave_vines",
    "classic_vines_cave_feature",
    "glow_lichen",
    "lush_caves_ceiling_vegetation",
    "lush_caves_clay",
    "lush_caves_vegetation",
    "rooted_azalea_tree",
    "spore_blossom",
    "dripstone_cluster",
    "pointed_dripstone",
    "sculk_patch_deep_dark",
    "sculk_vein",
    "sulfur_spike",
    "sulfur_spike_cluster",
    "spring_lava",
    "spring_lava_frozen",
    "spring_water",
];

/// 官方的放置配置里，这个是不是属于"地下的不做"。
pub fn is_underground(name: &str) -> bool {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    name.starts_with("ore_") || UNDERGROUND.contains(&name)
}

struct Step {
    /// 总次序里的放置配置；`None` 是不做的。
    features: Vec<Option<Arc<PlacedFeature>>>,
    /// 每个群系在这个阶段要放哪几个（下标）。
    by_biome: HashMap<BiomeKey, Vec<usize>>,
}

/// 一个阶段里放结构的那一段：(阶段, 装饰种子, 随机数, 世界)，见 [`Decorator::decorate_with`]。
pub type PlaceStructures<'a> = dyn FnMut(usize, i64, &mut WorldgenRandom, &mut dyn WorldGenLevel) + 'a;

/// 整套装饰：照群系的地物清单给一个区块放上全部地表的地物。可以多线程共用。
pub struct Decorator {
    data: Arc<FeatureData>,
    order: Vec<Vec<String>>,
    steps: Vec<Step>,
}

impl Decorator {
    /// `biomes` 是群系源里的全部群系，按第一次出现的先后（影响地物的总次序）；
    /// 主世界的可以从 [`crate::MultiNoiseBiomeSource::parameters`] 去重得来。
    pub fn new(data: Arc<FeatureData>, biomes: &[BiomeKey]) -> Result<Self, Error> {
        let list = |b: &BiomeKey| data.biome_features(*b).ok_or_else(|| Error(format!("没有群系 {} 的数据", b.name())));
        let sources = biomes.iter().map(list).collect::<Result<Vec<_>, _>>()?;
        let order = sort_features(&sources)?;
        let mut steps = Vec::new();
        for (i, names) in order.iter().enumerate() {
            let load = |n: &String| if is_underground(n) { Ok(None) } else { data.placed_feature(n).map(Some) };
            let features = names.iter().map(load).collect::<Result<_, _>>()?;
            let index: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (n.as_str(), i)).collect();
            let wanted = |s: &[Vec<String>]| s.get(i).into_iter().flatten().map(|n| index[n.as_str()]).collect();
            steps.push(Step { features, by_biome: biomes.iter().zip(&sources).map(|(b, s)| (*b, wanted(s))).collect() });
        }
        Ok(Self { data, order, steps })
    }

    /// 每个装饰阶段的地物，按总次序；含不做的。
    pub fn order(&self) -> &[Vec<String>] {
        &self.order
    }

    pub fn data(&self) -> &Arc<FeatureData> {
        &self.data
    }

    /// 装饰一个区块。`level` 要以这个区块为中心；`biomes` 是它和周围一圈区块里有的群系，不在群系源里的不算。
    pub fn decorate(&self, level: &mut dyn WorldGenLevel, cx: i32, cz: i32, biomes: impl IntoIterator<Item = BiomeKey>) {
        self.decorate_with(level, cx, cz, biomes, &mut |_, _, _, _| {});
    }

    /// 同 [`Self::decorate`]，每个阶段先叫一次 `structures(阶段, 装饰种子, 随机数, 世界)` 放结构、再放地物，照原版的先后
    /// （openspec 变更 vanilla-extra-villages，design.md D2）。11 个阶段都叫，没有地物的也叫。
    pub fn decorate_with(&self, level: &mut dyn WorldGenLevel, cx: i32, cz: i32, biomes: impl IntoIterator<Item = BiomeKey>, structures: &mut PlaceStructures<'_>) {
        let mut possible: Vec<BiomeKey> = Vec::new();
        for b in biomes {
            if possible.last() != Some(&b) && !possible.contains(&b) {
                possible.push(b);
            }
        }
        let origin = BlockPos::new(cx * 16, level.min_y(), cz * 16);
        let mut random = WorldgenRandom::new(0);
        let seed = random.set_decoration_seed(level.seed(), origin.x, origin.z);
        for step in 0..self.steps.len().max(structure::GENERATION_STEPS.len()) {
            level.begin_step(step);
            structures(step, seed, &mut random, &mut *level);
            let Some(s) = self.steps.get(step) else { continue };
            let mut wanted: Vec<usize> = possible.iter().filter_map(|b| s.by_biome.get(b)).flatten().copied().collect();
            wanted.sort_unstable();
            wanted.dedup();
            for index in wanted {
                if let Some(feature) = &s.features[index] {
                    random.set_feature_seed(seed, index as i32, step as i32);
                    feature.place_with_biome_check(&self.data, &mut *level, &mut random, origin);
                }
            }
        }
    }
}
