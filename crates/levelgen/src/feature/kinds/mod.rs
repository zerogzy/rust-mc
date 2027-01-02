//! 地物的各种类型。一个类型一个结构体，json 里的 `type` 在 [`parse`] 里对过来。

mod coral;
mod ice;
mod mushroom;
mod plants;
mod sculk;
mod select;
mod tree;

use std::sync::Arc;

use structure::BlockPos;

use super::data::Loader;
use super::json::Node;
use super::random::WorldgenRandom;
use super::template::TemplateFeature;
use super::world::World;
use crate::Error;

/// 一个配好参数的地物（`Feature`）。
pub(crate) trait Feature: Send + Sync {
    /// 放成了返回 `true`。取随机数的次序要和原版逐次相同。
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool;
}

struct NoOp;

impl Feature for NoOp {
    fn place(&self, _: &mut World, _: &mut WorldgenRandom, _: BlockPos) -> bool {
        true
    }
}

/// 树、倒木、巨型蘑菇：放的时候告诉世界从头到尾写的方块是一组（[`super::WorldGenLevel::begin_plant`]）。
/// 这三种在原版里落到别的树冠顶上都长不出来（openspec 变更 feature-borders，proposal.md）。
struct Plant<F>(F);

impl<F: Feature> Feature for Plant<F> {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        world.level.begin_plant(origin);
        let placed = self.0.place(world, random, origin);
        world.level.end_plant();
        placed
    }
}

/// 原版有、这一版不做的类型：地下的、下界和末地的、主世界群系用不到的。
const UNDONE: [&str; 31] = [
    "bonus_chest",
    "chorus_plant",
    "delta_feature",
    "end_gateway",
    "end_island",
    "end_platform",
    "end_podium",
    "end_spike",
    "fill_layer",
    "fossil",
    "geode",
    "huge_fungus",
    "lake",
    "large_dripstone",
    "monster_room",
    "multiface_growth",
    "netherrack_replace_blobs",
    "ore",
    "projected_random_patchy_square",
    "random_neighbor_spread",
    "replace_single_block",
    "root_system",
    "scattered_ore",
    "single_block_pillar",
    "speleothem",
    "speleothem_cluster",
    "spring_feature",
    "stepped_column_cluster",
    "underwater_magma",
    "void_start_platform",
    "waterlogged_vegetation_patch",
];

pub(crate) fn parse<'a>(node: Node<'a>, l: &Loader<'a>) -> Result<Arc<dyn Feature>, Error> {
    Ok(match node.kind()? {
        "no_op" => Arc::new(NoOp),
        "random_selector" => Arc::new(select::RandomSelector::parse(node, l)?),
        "weighted_random_selector" => Arc::new(select::WeightedSelector::parse(node, l)?),
        "simple_random_selector" => Arc::new(select::SimpleSelector::parse(node, l)?),
        "random_boolean_selector" => Arc::new(select::BooleanSelector::parse(node, l)?),
        "overlay" => Arc::new(select::Overlay::parse(node, l)?),
        "sequence" => Arc::new(select::Sequence::parse(node, l)?),
        "simple_block" => Arc::new(plants::SimpleBlock::parse(node, l)?),
        "block_column" => Arc::new(plants::BlockColumn::parse(node, l)?),
        "bamboo" => Arc::new(plants::Bamboo::parse(node)?),
        "vines" => Arc::new(plants::Vines),
        "vegetation_patch" => Arc::new(plants::VegetationPatch::parse(node, l)?),
        "block_blob" => Arc::new(plants::BlockBlob::parse(node, l)?),
        "block_pile" => Arc::new(plants::BlockPile::parse(node, l)?),
        "disk" =>Arc::new(plants::Disk::parse(node, l)?),
        "huge_brown_mushroom" => Arc::new(Plant(mushroom::HugeMushroom::parse(node, l, false)?)),
        "huge_red_mushroom" => Arc::new(Plant(mushroom::HugeMushroom::parse(node, l, true)?)),
        "tree" => Arc::new(Plant(tree::Tree::parse(node, l)?)),
        "fallen_tree" => Arc::new(Plant(tree::FallenTree::parse(node, l)?)),
        "coral_tree" => Arc::new(coral::CoralTree::parse(node, l)?),
        "coral_claw" => Arc::new(coral::CoralClaw::parse(node, l)?),
        "freeze_top_layer" => Arc::new(ice::SnowAndFreeze),
        "spike" => Arc::new(ice::Spike::parse(node, l)?),
        "blue_ice" => Arc::new(ice::BlueIce),
        "iceberg" => Arc::new(ice::Iceberg::parse(node)?),
        "sculk_patch" => Arc::new(sculk::SculkPatch::parse(node)?),
        "template" => Arc::new(TemplateFeature::parse(node, l)?),
        // 原版有、这一版不做的（design.md 的清单）：读得进来，放的时候什么也不做
        kind if UNDONE.contains(&kind) => {
            l.note_undone(node);
            Arc::new(NoOp)
        }
        _ => return Err(node.unknown("地物")),
    })
}

#[cfg(test)]
mod tests {
    use crate::feature::FeatureData;

    #[test]
    fn undone_types_load_and_are_listed() {
        let files = [
            ("data/x/worldgen/placed_feature/ore.json", r#"{"feature": {"type": "minecraft:ore"}, "placement": []}"#),
            ("data/x/worldgen/placed_feature/none.json", r#"{"feature": {"type": "minecraft:no_op"}, "placement": []}"#),
        ];
        let data = FeatureData::from_files(files.map(|(path, text)| (path, text.as_bytes()))).unwrap();
        data.placed_feature("x:none").unwrap();
        assert!(data.undone().is_empty());
        data.placed_feature("x:ore").unwrap();
        assert_eq!(data.undone(), [("data/x/worldgen/placed_feature/ore.json".to_owned(), "minecraft:ore".to_owned())]);
    }
}
