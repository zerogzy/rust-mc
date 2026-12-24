//! 模板池和它的元素（`StructureTemplatePool`、`StructurePoolElement` 各子类）、池的别名（`PoolAliasBinding`）。

use crate::geom::{BlockPos, BoundingBox, Rotation};
use crate::json::*;
use crate::processor::StructureProcessorList;
use crate::provider::WeightedList;
use crate::random::LegacyRandom;
use crate::registry::{Loader, StructureData, TemplateId};
use crate::template::JigsawBlockInfo;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Projection {
    /// 每一列都贴着地面。
    TerrainMatching,
    Rigid,
}

impl Projection {
    pub fn name(self) -> &'static str {
        match self {
            Projection::TerrainMatching => "terrain_matching",
            Projection::Rigid => "rigid",
        }
    }
    fn parse(v: &Value) -> R<Projection> {
        match text(field(v, "projection")?)? {
            "terrain_matching" => Ok(Projection::TerrainMatching),
            "rigid" => Ok(Projection::Rigid),
            other => Err(format!("没有投影 {other}")),
        }
    }
}

/// 放的时候原来有水的地方要不要含水。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LiquidSettings {
    IgnoreWaterlogging,
    ApplyWaterlogging,
}

impl LiquidSettings {
    pub(crate) fn parse(v: Option<&Value>) -> R<Option<LiquidSettings>> {
        v.map(|v| match text(v)? {
            "ignore_waterlogging" => Ok(LiquidSettings::IgnoreWaterlogging),
            "apply_waterlogging" => Ok(LiquidSettings::ApplyWaterlogging),
            other => Err(format!("没有含水方式 {other}")),
        })
        .transpose()
    }
}

#[derive(Debug)]
pub enum StructurePoolElement {
    Single(SinglePoolElement),
    /// 地物：只记 id，放不放由世界生成决定。
    Feature { feature: Arc<str>, projection: Projection },
    /// 几个元素叠在同一个位置，接口用第一个的。
    List { elements: Vec<StructurePoolElement>, projection: Projection },
    Empty,
}

#[derive(Debug)]
pub struct SinglePoolElement {
    pub(crate) template: TemplateId,
    pub(crate) location: String,
    /// `legacy_single`：不放空气。
    pub(crate) legacy: bool,
    pub(crate) processors: Arc<StructureProcessorList>,
    pub(crate) projection: Projection,
    pub(crate) override_liquid_settings: Option<LiquidSettings>,
}

impl StructurePoolElement {
    pub(crate) fn parse(v: &Value, loader: &mut Loader) -> R<StructurePoolElement> {
        Ok(match kind(v, "element_type")?.as_str() {
            "empty_pool_element" => StructurePoolElement::Empty,
            "feature_pool_element" => StructurePoolElement::Feature { feature: id(field(v, "feature")?)?.into(), projection: Projection::parse(v)? },
            "list_pool_element" => {
                let mut elements = list(v, "elements")?.iter().map(|e| StructurePoolElement::parse(e, loader)).collect::<R<Vec<_>>>()?;
                if elements.iter().all(|e| matches!(e, StructurePoolElement::Empty)) {
                    return Err("list_pool_element 里没有东西".into());
                }
                let projection = Projection::parse(v)?;
                elements.iter_mut().for_each(|e| e.set_projection(projection));
                StructurePoolElement::List { elements, projection }
            }
            other @ ("single_pool_element" | "legacy_single_pool_element") => {
                let location = id(field(v, "location")?)?;
                StructurePoolElement::Single(SinglePoolElement {
                    template: loader.template_id(&location),
                    location,
                    legacy: other == "legacy_single_pool_element",
                    processors: loader.processors(field(v, "processors")?)?,
                    projection: Projection::parse(v)?,
                    override_liquid_settings: LiquidSettings::parse(opt(v, "override_liquid_settings"))?,
                })
            }
            other => return Err(format!("不认识的模板池元素 {other}")),
        })
    }

    fn set_projection(&mut self, to: Projection) {
        match self {
            StructurePoolElement::Single(s) => s.projection = to,
            StructurePoolElement::Feature { projection, .. } => *projection = to,
            StructurePoolElement::List { elements, projection } => {
                *projection = to;
                elements.iter_mut().for_each(|e| e.set_projection(to));
            }
            StructurePoolElement::Empty => {}
        }
    }

    /// 给人看的写法：`single:t:hall`、`list[single:a:b;empty]`。
    pub fn text(&self) -> String {
        match self {
            StructurePoolElement::Single(s) => format!("{}:{}", if s.legacy { "legacy" } else { "single" }, s.location),
            StructurePoolElement::Feature { feature, .. } => format!("feature:{feature}"),
            StructurePoolElement::List { elements, .. } => format!("list[{}]", elements.iter().map(|e| e.text()).collect::<Vec<_>>().join(";")),
            StructurePoolElement::Empty => "empty".into(),
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(self, StructurePoolElement::Empty)
    }

    pub fn projection(&self) -> Projection {
        match self {
            StructurePoolElement::Single(s) => s.projection,
            StructurePoolElement::Feature { projection, .. } | StructurePoolElement::List { projection, .. } => *projection,
            StructurePoolElement::Empty => Projection::TerrainMatching,
        }
    }

    pub(crate) fn bounding_box(&self, data: &StructureData, position: BlockPos, rotation: Rotation) -> BoundingBox {
        match self {
            StructurePoolElement::Single(s) => data.template_at(s.template).bounding_box(position, rotation),
            StructurePoolElement::List { elements, .. } => {
                let boxes = elements.iter().filter(|e| !e.is_empty()).map(|e| e.bounding_box(data, position, rotation));
                boxes.reduce(|a, b| a.union(&b)).unwrap_or(BoundingBox { min: position, max: position })
            }
            _ => BoundingBox { min: position, max: position },
        }
    }

    /// 打乱、再按选择优先级从高到低排好的接口，位置是相对片的。`position` 只用来挑调色板。
    pub(crate) fn shuffled_jigsaws<'a>(&'a self, data: &'a StructureData, position: BlockPos, rotation: Rotation, random: &mut LegacyRandom, out: &mut Vec<&'a JigsawBlockInfo>) {
        out.clear();
        match self {
            StructurePoolElement::Single(s) => {
                out.extend(data.template_at(s.template).jigsaws(position, rotation));
                random.shuffle(out);
                out.sort_by_key(|j| std::cmp::Reverse(j.selection_priority));
            }
            StructurePoolElement::Feature { .. } => out.push(data.feature_jigsaw()),
            StructurePoolElement::List { elements, .. } => elements[0].shuffled_jigsaws(data, position, rotation, random, out),
            StructurePoolElement::Empty => {}
        }
    }
}

#[derive(Debug)]
pub struct StructureTemplatePool {
    /// (元素, 权重)，次序照文件。
    pub elements: Vec<(Arc<StructurePoolElement>, u32)>,
    /// 按权重展开成的元素下标。
    pub(crate) expanded: Vec<u32>,
    /// 后备池是第几个池。
    pub(crate) fallback: usize,
    max_size: OnceLock<i32>,
}

impl StructureTemplatePool {
    pub(crate) fn new(elements: Vec<(Arc<StructurePoolElement>, u32)>, fallback: usize) -> StructureTemplatePool {
        let expanded = elements.iter().enumerate().flat_map(|(i, (_, w))| std::iter::repeat_n(i as u32, *w as usize)).collect();
        StructureTemplatePool { elements, expanded, fallback, max_size: OnceLock::new() }
    }
    pub(crate) fn random_element(&self, random: &mut LegacyRandom) -> Option<&Arc<StructurePoolElement>> {
        if self.expanded.is_empty() {
            return None;
        }
        Some(&self.elements[self.expanded[random.next_int_bound(self.expanded.len() as i32) as usize] as usize].0)
    }
    /// 最高的元素有多高（`getMaxSize`）。
    pub(crate) fn max_size(&self, data: &StructureData) -> i32 {
        let tall = |(e, _): &(Arc<StructurePoolElement>, u32)| (!e.is_empty()).then(|| e.bounding_box(data, BlockPos::ZERO, Rotation::None).y_span());
        *self.max_size.get_or_init(|| self.elements.iter().filter_map(tall).max().unwrap_or(0))
    }
}

/// 池的别名：一个结构里把某个池的名字临时换成另一个。
#[derive(Debug)]
pub enum PoolAliasBinding {
    Direct { alias: String, target: String },
    Random { alias: String, targets: WeightedList<String> },
    RandomGroup(WeightedList<Vec<PoolAliasBinding>>),
}

impl PoolAliasBinding {
    pub(crate) fn parse(v: &Value) -> R<PoolAliasBinding> {
        Ok(match kind(v, "type")?.as_str() {
            "direct" => PoolAliasBinding::Direct { alias: id(field(v, "alias")?)?, target: id(field(v, "target")?)? },
            "random" => PoolAliasBinding::Random { alias: id(field(v, "alias")?)?, targets: WeightedList::parse(v, "targets", id)? },
            "random_group" => PoolAliasBinding::RandomGroup(WeightedList::parse(v, "groups", |g| {
                g.as_array().ok_or("别名组不是列表")?.iter().map(PoolAliasBinding::parse).collect()
            })?),
            other => return Err(format!("不认识的别名 {other}")),
        })
    }

    pub(crate) fn resolve<'a>(&'a self, random: &mut LegacyRandom, out: &mut HashMap<&'a str, &'a str>) {
        match self {
            PoolAliasBinding::Direct { alias, target } => drop(out.insert(alias, target)),
            PoolAliasBinding::Random { alias, targets } => drop(out.insert(alias, targets.pick(random))),
            PoolAliasBinding::RandomGroup(groups) => groups.pick(random).iter().for_each(|b| b.resolve(random, out)),
        }
    }
}
