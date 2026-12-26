//! 树苗长成原版的树（openspec 变更 trees-mod，design.md D1）。
//!
//! 照抄 26.3 net/minecraft/world/level/block/grower/TreeGrower.java
//! 改动：地物按名字从 `Level::plants` 摆；`hasFlowers` 等都直接读这边的世界。

use crate::place::{Edits, tag};
use glam::IVec3;
use world::BlockId;
use world::blocks::reg;

/// 带权重的一张表。
type List = &'static [(&'static str, i32)];

struct TreeGrower {
    name: &'static str,
    trees: List,
    mega: List,
    flower: List,
    shortest: Option<&'static str>,
}

const fn one(name: &'static str, trees: List, shortest: &'static str) -> TreeGrower {
    TreeGrower { name, trees, mega: &[], flower: &[], shortest: Some(shortest) }
}

const GROWERS: [TreeGrower; 11] = [
    TreeGrower { flower: &[("oak_bees_005", 9), ("fancy_oak_bees_005", 1)], ..one("oak", &[("oak", 9), ("fancy_oak", 1)], "oak") },
    TreeGrower { mega: &[("mega_spruce", 1), ("mega_pine", 1)], ..one("spruce", &[("spruce", 1)], "spruce") },
    one("mangrove", &[("mangrove", 15), ("tall_mangrove", 85)], "mangrove"),
    one("azalea", &[("azalea_tree", 1)], "azalea_tree"),
    TreeGrower { flower: &[("birch_bees_005", 1)], ..one("birch", &[("birch", 1)], "birch") },
    TreeGrower { mega: &[("mega_jungle_tree", 1)], ..one("jungle", &[("jungle_tree_no_vine", 1)], "jungle_tree_no_vine") },
    one("acacia", &[("acacia", 1)], "acacia"),
    TreeGrower { flower: &[("cherry_bees_005", 1)], ..one("cherry", &[("cherry", 1)], "cherry") },
    TreeGrower { name: "dark_oak", trees: &[], mega: &[("dark_oak", 1)], flower: &[], shortest: None },
    TreeGrower { name: "pale_oak", trees: &[], mega: &[("pale_oak_bonemeal", 1)], flower: &[], shortest: None },
    one("poplar", &[("red_poplar", 1), ("orange_poplar", 1), ("yellow_poplar", 1)], "red_poplar"),
];

/// 2×2 的四格，次序照 `getSurroundingBlockStates`。
const SQUARE: [(i32, i32); 4] = [(0, 0), (1, 0), (0, 1), (1, 1)];

fn grower_of(id: BlockId) -> Option<&'static TreeGrower> {
    let name = match reg().block(id).name {
        "azalea" | "flowering_azalea" => "azalea",
        "mangrove_propagule" => "mangrove",
        n => n.strip_suffix("_sapling")?,
    };
    GROWERS.iter().find(|g| g.name == name)
}

impl Edits<'_> {
    /// `WeightedList.getRandom`。
    fn draw(&mut self, list: List) -> Option<&'static str> {
        let mut k = self.int(list.iter().map(|e| e.1).sum());
        list.iter().find(|e| {
            k -= e.1;
            k < 0
        }).map(|e| e.0)
    }

    /// `findTwoByTwoSaplingPos`：2×2 里 x、z 最小的那一格。
    fn sapling_square(&self, p: IVec3, id: BlockId) -> Option<IVec3> {
        let same = |q: IVec3| SQUARE.iter().all(|&(x, z)| reg().same_block(self.get(q + IVec3::new(x, 0, z)), id));
        [(0, 0), (0, -1), (-1, 0), (-1, -1)].into_iter().map(|(x, z)| p + IVec3::new(x, 0, z)).find(|&q| same(q))
    }

    /// `hasFlowers`。
    fn flowers_near(&self, p: IVec3) -> bool {
        (-2..=2).any(|x| (-1..=1).any(|y| (-2..=2).any(|z| tag(self.get(p + IVec3::new(x, y, z)), "flowers"))))
    }

    /// `TreeGrower.growTree`：拿掉树苗再摆树，摆不成放回去。
    pub(crate) fn grow_vanilla_tree(&mut self, p: IVec3) -> bool {
        let id = self.get(p);
        let Some(g) = grower_of(id) else { return false };
        if let Some(mega) = self.draw(g.mega)
            && let Some(o) = self.sapling_square(p, id)
        {
            return self.place_over(mega, o, &SQUARE.map(|(x, z)| o + IVec3::new(x, 0, z)));
        }
        let list = if !g.flower.is_empty() && self.flowers_near(p) { g.flower } else { g.trees };
        let Some(tree) = self.draw(list) else { return false };
        self.place_over(tree, p, &[p])
    }

    fn place_over(&mut self, tree: &str, o: IVec3, saplings: &[IVec3]) -> bool {
        let was: Vec<(IVec3, BlockId)> = saplings.iter().map(|&q| (q, self.get(q))).collect();
        let plants = self.lv.plants.clone();
        let seed = (self.lv.random() as i64) << 32 | self.lv.random() as i64;
        // 树苗当成已经拿掉了；真拿掉等摆成了再说，摆不成就什么都没变
        let block = |x: i32, y: i32, z: i32| {
            let q = IVec3::new(x, y, z);
            was.iter().find(|s| s.0 == q).map_or_else(|| self.get(q), |s| self.leftover(s.1))
        };
        let (placed, blocks) = plants.place(tree, o.to_array(), seed, self.height, &block);
        if !placed {
            return false;
        }
        for &(q, id) in &was {
            let left = self.leftover(id);
            self.put(q, left);
        }
        for (q, id) in blocks {
            self.put(IVec3::from_array(q), id);
        }
        true
    }

    /// 骨粉能不能用（`SaplingBlock`、`AzaleaBlock` 的 `isValidBonemealTarget`）。
    pub(crate) fn sapling_takes_bone_meal(&self, p: IVec3) -> bool {
        let id = self.get(p);
        // 模组接管时长不长得下由它看
        let Some(g) = grower_of(id).filter(|_| self.lv.hooks.tree_rules().is_none()) else { return true };
        let azalea = g.name == "azalea";
        if azalea && reg().state(self.get(p + IVec3::Y)).fluid != 0 || g.trees.is_empty() && self.sapling_square(p, id).is_none() {
            return false;
        }
        let base = g.shortest.and_then(|t| self.lv.plants.base_height(t)).unwrap_or(0);
        self.height.ys().contains(&(p.y + base + if azalea { 2 } else { 0 }))
    }
}
