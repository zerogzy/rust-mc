//! 结构处理器：放模板之前逐个方块改（`StructureProcessor` 和它的规则、判断、方块实体改写）。
//! 随机数的种子和取数次序都照原版，改一处就要重跑和导出数据的对照。

use crate::block::{BlockId, BlockState, BlockTable};
use crate::geom::{BlockPos, BoundingBox, Direction, Rotation};
use crate::json::*;
use crate::nbt::{Compound, Tag};
use crate::provider::IntProvider;
use crate::random::{LegacyRandom, position_seed};
use crate::registry::{StructureData, Tags};
use crate::template::{StructureBlockInfo, StructureTemplate};
use crate::{Heightmap, WorldView};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub type StructureProcessorList = Vec<StructureProcessor>;

#[derive(Debug)]
pub enum StructureProcessor {
    BlockIgnore(Vec<BlockId>),
    BlockRot { rottable: Option<Arc<HashSet<BlockId>>>, integrity: f32 },
    Rule(Vec<ProcessorRule>),
    Capped { delegate: Box<StructureProcessor>, limit: IntProvider },
    Gravity { heightmap: Heightmap, offset: i32 },
    ProtectedBlocks(Arc<HashSet<BlockId>>),
    LavaSubmergedBlock { lava: BlockId },
    BlackstoneReplace(HashMap<BlockId, BlockId>),
    BlockAge(Box<BlockAge>),
    JigsawReplacement { jigsaw: BlockId, structure_void: BlockId },
    Nop,
}

pub struct StructurePlaceSettings<'a> {
    pub rotation: Rotation,
    /// 只处理这个范围里的；有 `capped` 时照原版整片都处理，由调用方再筛。
    pub bounding_box: Option<BoundingBox>,
    pub processors: Vec<&'a StructureProcessor>,
}

/// `StructureTemplate.processBlockInfos`。结果的位置已经转好、平移好，状态还没转。
pub fn process_block_infos(
    data: &StructureData,
    world: &dyn WorldView,
    template: &StructureTemplate,
    position: BlockPos,
    reference: BlockPos,
    settings: &StructurePlaceSettings,
) -> Vec<StructureBlockInfo> {
    let Some(palette) = template.palette_at(position) else { return Vec::new() };
    let blocks = data.blocks();
    let whole = settings.processors.iter().any(|p| matches!(p, StructureProcessor::Capped { .. }));
    let bounds = settings.bounding_box.filter(|_| !whole);
    let mut out = Vec::new();
    let mut original: Vec<BlockPos> = Vec::new();
    'blocks: for b in &template.palettes[palette] {
        let pos = b.pos.rotate(settings.rotation).add(position);
        if bounds.is_some_and(|bb| !bb.contains(pos)) {
            continue;
        }
        let mut info = StructureBlockInfo { pos, state: b.state, nbt: b.nbt.clone() };
        for p in &settings.processors {
            match p.process(blocks, world, reference, b.pos, info) {
                Some(next) => info = next,
                None => continue 'blocks,
            }
        }
        out.push(info);
        original.push(b.pos);
    }
    for p in &settings.processors {
        if let StructureProcessor::Capped { delegate, limit } = p {
            finalize_capped(blocks, world, delegate, limit, position, reference, &original, &mut out);
        }
    }
    out
}

/// `CappedProcessor.finalizeProcessing`：打乱次序逐个试，改够个数就停。
#[allow(clippy::too_many_arguments)]
fn finalize_capped(
    blocks: &BlockTable,
    world: &dyn WorldView,
    delegate: &StructureProcessor,
    limit: &IntProvider,
    position: BlockPos,
    reference: BlockPos,
    original: &[BlockPos],
    out: &mut [StructureBlockInfo],
) {
    if limit.max() == 0 || out.is_empty() {
        return;
    }
    let mut random = LegacyRandom::new(world.seed()).fork_at(position.x, position.y, position.z);
    let most = limit.sample(&mut random).min(out.len() as i32);
    if most < 1 {
        return;
    }
    let mut order: Vec<u32> = (0..out.len() as u32).collect();
    random.shuffle(&mut order);
    let mut replaced = 0;
    for i in order {
        if replaced >= most {
            break;
        }
        let i = i as usize;
        let Some(new) = delegate.process(blocks, world, reference, original[i], out[i].clone()) else { continue };
        // append_static 在原版里直接改原来那份数据，所以只改了数据的不算改过（ProcessorRule、CompoundTag.merge）
        if out[i].nbt.is_some() && new.pos == out[i].pos && new.state == out[i].state && delegate.merges_in_place(blocks, world, reference, original[i], &out[i]) {
            out[i] = new;
        } else if new != out[i] {
            out[i] = new;
            replaced += 1;
        }
    }
}

fn random_at(p: BlockPos) -> LegacyRandom {
    LegacyRandom::new(position_seed(p.x, p.y, p.z))
}

impl StructureProcessor {
    /// `processBlock`。`template_pos` 是模板里没转过的位置。
    fn process(&self, blocks: &BlockTable, world: &dyn WorldView, reference: BlockPos, template_pos: BlockPos, mut info: StructureBlockInfo) -> Option<StructureBlockInfo> {
        let block = blocks.block_of(info.state);
        match self {
            StructureProcessor::BlockIgnore(ignored) => {
                if ignored.contains(&block) {
                    return None;
                }
            }
            StructureProcessor::BlockRot { rottable, integrity } => {
                if rottable.as_ref().is_none_or(|r| r.contains(&block)) && random_at(info.pos).next_float() > *integrity {
                    return None;
                }
            }
            StructureProcessor::Rule(rules) => {
                let mut random = random_at(info.pos);
                if let Some(rule) = rules.iter().find(|r| r.test(blocks, world, info.state, template_pos, info.pos, reference, &mut random)) {
                    info.state = rule.output;
                    info.nbt = rule.modifier.apply(&mut random, info.nbt);
                }
            }
            // 只在最后统一处理
            StructureProcessor::Capped { .. } | StructureProcessor::Nop => {}
            StructureProcessor::Gravity { heightmap, offset } => {
                let ground = world.height(*heightmap, info.pos.x, info.pos.z).wrapping_add(*offset);
                info.pos.y = ground.wrapping_add(template_pos.y);
            }
            StructureProcessor::ProtectedBlocks(kept) => {
                if kept.contains(&blocks.block_of(world.block(info.pos))) {
                    return None;
                }
            }
            StructureProcessor::LavaSubmergedBlock { lava } => {
                if blocks.block_of(world.block(info.pos)) == *lava && !blocks.shape_full(info.state) {
                    info.state = blocks.default_state(*lava);
                }
            }
            StructureProcessor::BlackstoneReplace(map) => {
                if let Some(new) = map.get(&block) {
                    let old = info.state;
                    info.state = blocks.default_state(*new);
                    for name in ["facing", "half", "type"] {
                        if let Some(v) = blocks.get(old, name) {
                            info.state = blocks.with(info.state, name, v).unwrap_or(info.state);
                        }
                    }
                }
            }
            StructureProcessor::BlockAge(age) => {
                if let Some(new) = age.replace(blocks, info.state, &mut random_at(info.pos)) {
                    info.state = new;
                }
            }
            StructureProcessor::JigsawReplacement { jigsaw, structure_void } => {
                if block == *jigsaw
                    && let Some(nbt) = &info.nbt
                {
                    let text = nbt.get("final_state").and_then(Tag::as_str).unwrap_or("minecraft:air");
                    info.state = blocks.parse(text).ok()?;
                    info.nbt = None;
                    if blocks.block_of(info.state) == *structure_void {
                        return None;
                    }
                }
            }
        }
        Some(info)
    }

    /// 这个方块上生效的那条规则是不是 `append_static`。
    fn merges_in_place(&self, blocks: &BlockTable, world: &dyn WorldView, reference: BlockPos, template_pos: BlockPos, info: &StructureBlockInfo) -> bool {
        let StructureProcessor::Rule(rules) = self else { return false };
        let mut random = random_at(info.pos);
        let hit = rules.iter().find(|r| r.test(blocks, world, info.state, template_pos, info.pos, reference, &mut random));
        hit.is_some_and(|r| matches!(r.modifier, RuleBlockEntityModifier::AppendStatic(_)))
    }

    pub(crate) fn parse(v: &Value, blocks: &BlockTable, tags: &Tags) -> R<StructureProcessor> {
        let need = |id: &str| known(blocks, &format!("minecraft:{id}"));
        Ok(match kind(v, "processor_type")?.as_str() {
            "block_ignore" => StructureProcessor::BlockIgnore(list(v, "blocks")?.iter().map(|b| Ok(blocks.block_of(state(b, blocks)?))).collect::<R<_>>()?),
            "block_rot" => {
                let integrity = float(field(v, "integrity")?)?;
                if !(0.0..=1.0).contains(&integrity) {
                    return Err(format!("integrity 是 {integrity}，要在 0～1"));
                }
                StructureProcessor::BlockRot { rottable: opt(v, "rottable_blocks").map(|b| tags.block_set(b, blocks)).transpose()?, integrity }
            }
            "rule" => StructureProcessor::Rule(list(v, "rules")?.iter().map(|r| ProcessorRule::parse(r, blocks, tags)).collect::<R<_>>()?),
            "capped" => {
                let limit = IntProvider::parse(field(v, "limit")?)?;
                if limit.min() < 1 {
                    return Err("limit 要是正数".into());
                }
                StructureProcessor::Capped { delegate: Box::new(StructureProcessor::parse(field(v, "delegate")?, blocks, tags)?), limit }
            }
            "gravity" => {
                let heightmap = match opt(v, "heightmap") {
                    Some(h) => Heightmap::by_name(text(h)?).ok_or_else(|| format!("没有高度图 {h}"))?,
                    None => Heightmap::WorldSurfaceWg,
                };
                StructureProcessor::Gravity { heightmap, offset: int_or(v, "offset", 0)? }
            }
            "protected_blocks" => StructureProcessor::ProtectedBlocks(tags.block_set(field(v, "value")?, blocks)?),
            "lava_submerged_block" => StructureProcessor::LavaSubmergedBlock { lava: need("lava")? },
            "blackstone_replace" => StructureProcessor::BlackstoneReplace(BLACKSTONE.iter().map(|(a, b)| Ok((need(a)?, need(b)?))).collect::<R<_>>()?),
            "block_age" => StructureProcessor::BlockAge(Box::new(BlockAge::new(float(field(v, "mossiness")?)?, blocks, tags)?)),
            "jigsaw_replacement" => StructureProcessor::jigsaw_replacement(blocks)?,
            "nop" => StructureProcessor::Nop,
            other => return Err(format!("不认识的处理器 {other}")),
        })
    }

    pub(crate) fn jigsaw_replacement(blocks: &BlockTable) -> R<StructureProcessor> {
        Ok(StructureProcessor::JigsawReplacement { jigsaw: known(blocks, "minecraft:jigsaw")?, structure_void: known(blocks, "minecraft:structure_void")? })
    }

    /// 处理器列表：`{"processors": […]}` 或直接一个列表。
    pub(crate) fn parse_list(v: &Value, blocks: &BlockTable, tags: &Tags) -> R<StructureProcessorList> {
        let items = v.get("processors").unwrap_or(v).as_array().ok_or("处理器列表不是列表")?;
        items.iter().map(|p| StructureProcessor::parse(p, blocks, tags)).collect()
    }
}

/// 写死在 `BlackstoneReplaceProcessor` 里的对照。
const BLACKSTONE: [(&str, &str); 23] = [
    ("cobblestone", "blackstone"),
    ("mossy_cobblestone", "blackstone"),
    ("stone", "polished_blackstone"),
    ("stone_bricks", "polished_blackstone_bricks"),
    ("mossy_stone_bricks", "polished_blackstone_bricks"),
    ("cobblestone_stairs", "blackstone_stairs"),
    ("mossy_cobblestone_stairs", "blackstone_stairs"),
    ("stone_stairs", "polished_blackstone_stairs"),
    ("stone_brick_stairs", "polished_blackstone_brick_stairs"),
    ("mossy_stone_brick_stairs", "polished_blackstone_brick_stairs"),
    ("cobblestone_slab", "blackstone_slab"),
    ("mossy_cobblestone_slab", "blackstone_slab"),
    ("smooth_stone_slab", "polished_blackstone_slab"),
    ("stone_slab", "polished_blackstone_slab"),
    ("stone_brick_slab", "polished_blackstone_brick_slab"),
    ("mossy_stone_brick_slab", "polished_blackstone_brick_slab"),
    ("stone_brick_wall", "polished_blackstone_brick_wall"),
    ("mossy_stone_brick_wall", "polished_blackstone_brick_wall"),
    ("cobblestone_wall", "blackstone_wall"),
    ("mossy_cobblestone_wall", "blackstone_wall"),
    ("chiseled_stone_bricks", "chiseled_polished_blackstone"),
    ("cracked_stone_bricks", "cracked_polished_blackstone_bricks"),
    ("iron_bars", "iron_chain"),
];

/// `BlockAgeProcessor`：石头类的方块随机变旧、长苔。
#[derive(Debug)]
pub struct BlockAge {
    mossiness: f32,
    stone: [BlockId; 3],
    stairs: Arc<HashSet<BlockId>>,
    slabs: Arc<HashSet<BlockId>>,
    walls: Arc<HashSet<BlockId>>,
    obsidian: BlockId,
    crying_obsidian: BlockState,
    cracked_bricks: BlockState,
    mossy_bricks: BlockState,
    brick_stairs: BlockId,
    mossy_stairs: BlockId,
    mossy_slab: BlockId,
    mossy_wall: BlockId,
    plain_slabs: [BlockState; 2],
}

impl BlockAge {
    fn new(mossiness: f32, blocks: &BlockTable, tags: &Tags) -> R<BlockAge> {
        let block = |id: &str| known(blocks, &format!("minecraft:{id}"));
        let state = |id: &str| block(id).map(|b| blocks.default_state(b));
        let tag = |id: &str| tags.block_tag(&format!("minecraft:{id}")).unwrap_or_default();
        Ok(BlockAge {
            mossiness,
            stone: [block("stone_bricks")?, block("stone")?, block("chiseled_stone_bricks")?],
            stairs: tag("stairs"),
            slabs: tag("slabs"),
            walls: tag("walls"),
            obsidian: block("obsidian")?,
            crying_obsidian: state("crying_obsidian")?,
            cracked_bricks: state("cracked_stone_bricks")?,
            mossy_bricks: state("mossy_stone_bricks")?,
            brick_stairs: block("stone_brick_stairs")?,
            mossy_stairs: block("mossy_stone_brick_stairs")?,
            mossy_slab: block("mossy_stone_brick_slab")?,
            mossy_wall: block("mossy_stone_brick_wall")?,
            plain_slabs: [state("stone_slab")?, state("stone_brick_slab")?],
        })
    }

    fn replace(&self, blocks: &BlockTable, old: BlockState, r: &mut LegacyRandom) -> Option<BlockState> {
        let block = blocks.block_of(old);
        if self.stone.contains(&block) {
            if r.next_float() >= 0.5 {
                return None;
            }
            // 两种楼梯的朝向都先抽出来，不管用不用得上
            let plain = [self.cracked_bricks, random_stairs(blocks, self.brick_stairs, r)];
            let mossy = [self.mossy_bricks, random_stairs(blocks, self.mossy_stairs, r)];
            Some(self.pick(r, plain, mossy))
        } else if self.stairs.contains(&block) {
            if r.next_float() >= 0.5 {
                return None;
            }
            let mossy = [blocks.with_properties_of(self.mossy_stairs, old), blocks.default_state(self.mossy_slab)];
            Some(self.pick(r, self.plain_slabs, mossy))
        } else if self.slabs.contains(&block) {
            (r.next_float() < self.mossiness).then(|| blocks.with_properties_of(self.mossy_slab, old))
        } else if self.walls.contains(&block) {
            (r.next_float() < self.mossiness).then(|| blocks.with_properties_of(self.mossy_wall, old))
        } else if block == self.obsidian {
            (r.next_float() < 0.15).then_some(self.crying_obsidian)
        } else {
            None
        }
    }

    fn pick(&self, r: &mut LegacyRandom, plain: [BlockState; 2], mossy: [BlockState; 2]) -> BlockState {
        let from = if r.next_float() < self.mossiness { mossy } else { plain };
        from[r.next_int_bound(2) as usize]
    }
}

fn random_stairs(blocks: &BlockTable, stairs: BlockId, r: &mut LegacyRandom) -> BlockState {
    let facing = Direction::HORIZONTAL[r.next_int_bound(4) as usize].name();
    let half = ["top", "bottom"][r.next_int_bound(2) as usize];
    let s = blocks.default_state(stairs);
    let s = blocks.with(s, "facing", facing).unwrap_or(s);
    blocks.with(s, "half", half).unwrap_or(s)
}

#[derive(Debug)]
pub struct ProcessorRule {
    input: RuleTest,
    location: RuleTest,
    position: PosRuleTest,
    output: BlockState,
    modifier: RuleBlockEntityModifier,
}

impl ProcessorRule {
    fn parse(v: &Value, blocks: &BlockTable, tags: &Tags) -> R<ProcessorRule> {
        Ok(ProcessorRule {
            input: RuleTest::parse(field(v, "input_predicate")?, blocks, tags)?,
            location: RuleTest::parse(field(v, "location_predicate")?, blocks, tags)?,
            // 这两个写错了照原版当没写（lenientOptionalFieldOf）
            position: opt(v, "position_predicate").and_then(|p| PosRuleTest::parse(p).ok()).unwrap_or(PosRuleTest::AlwaysTrue),
            output: state(field(v, "output_state")?, blocks)?,
            modifier: opt(v, "block_entity_modifier").and_then(|m| RuleBlockEntityModifier::parse(m).ok()).unwrap_or(RuleBlockEntityModifier::Passthrough),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn test(&self, blocks: &BlockTable, world: &dyn WorldView, input: BlockState, _template_pos: BlockPos, pos: BlockPos, reference: BlockPos, r: &mut LegacyRandom) -> bool {
        self.input.test(blocks, input, pos, r) && self.location.test_world(blocks, world, pos, r) && self.position.test(pos, reference, r)
    }
}

#[derive(Debug)]
pub enum RuleTest {
    AlwaysTrue,
    BlockMatch(BlockId),
    BlockStateMatch(BlockState),
    TagMatch(Arc<HashSet<BlockId>>),
    RandomBlockMatch(BlockId, f32),
    RandomBlockStateMatch(BlockState, f32),
    HeightMatch(i32, i32),
    AllOf(Vec<RuleTest>),
    AnyOf(Vec<RuleTest>),
    Not(Box<RuleTest>),
}

impl RuleTest {
    fn parse(v: &Value, blocks: &BlockTable, tags: &Tags) -> R<RuleTest> {
        let block = || known(blocks, &id(field(v, "block")?)?);
        let probability = || float(field(v, "probability")?);
        let rules = || list(v, "rules")?.iter().map(|r| RuleTest::parse(r, blocks, tags)).collect::<R<Vec<_>>>();
        Ok(match kind(v, "predicate_type")?.as_str() {
            "always_true" => RuleTest::AlwaysTrue,
            "block_match" => RuleTest::BlockMatch(block()?),
            "blockstate_match" => RuleTest::BlockStateMatch(state(field(v, "block_state")?, blocks)?),
            // 标签不存在时原版照样加载，只是谁都不匹配
            "tag_match" => RuleTest::TagMatch(tags.block_tag(&id(field(v, "tag")?)?).unwrap_or_default()),
            "random_block_match" => RuleTest::RandomBlockMatch(block()?, probability()?),
            "random_blockstate_match" => RuleTest::RandomBlockStateMatch(state(field(v, "block_state")?, blocks)?, probability()?),
            "height_match" => RuleTest::HeightMatch(int(field(v, "min_inclusive")?)?, int(field(v, "max_inclusive")?)?),
            "all_of" => RuleTest::AllOf(rules()?),
            "any_of" => RuleTest::AnyOf(rules()?),
            "not" => RuleTest::Not(Box::new(RuleTest::parse(field(v, "rule")?, blocks, tags)?)),
            other => return Err(format!("不认识的规则判断 {other}")),
        })
    }

    /// 判断世界里原有的方块；用不着看的不去读世界。
    fn test_world(&self, blocks: &BlockTable, world: &dyn WorldView, pos: BlockPos, r: &mut LegacyRandom) -> bool {
        matches!(self, RuleTest::AlwaysTrue) || self.test(blocks, world.block(pos), pos, r)
    }

    fn test(&self, blocks: &BlockTable, s: BlockState, pos: BlockPos, r: &mut LegacyRandom) -> bool {
        match self {
            RuleTest::AlwaysTrue => true,
            RuleTest::BlockMatch(b) => blocks.block_of(s) == *b,
            RuleTest::BlockStateMatch(want) => s == *want,
            RuleTest::TagMatch(set) => set.contains(&blocks.block_of(s)),
            RuleTest::RandomBlockMatch(b, p) => blocks.block_of(s) == *b && r.next_float() < *p,
            RuleTest::RandomBlockStateMatch(want, p) => s == *want && r.next_float() < *p,
            RuleTest::HeightMatch(min, max) => (*min..=*max).contains(&pos.y),
            RuleTest::AllOf(rules) => rules.iter().all(|t| t.test(blocks, s, pos, r)),
            RuleTest::AnyOf(rules) => rules.iter().any(|t| t.test(blocks, s, pos, r)),
            RuleTest::Not(rule) => !rule.test(blocks, s, pos, r),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum PosRuleTest {
    AlwaysTrue,
    /// `axis` 是 `None` 时按曼哈顿距离，否则只看一个轴。
    Linear { min_chance: f32, max_chance: f32, min_dist: i32, max_dist: i32, axis: Option<Direction> },
}

impl PosRuleTest {
    fn parse(v: &Value) -> R<PosRuleTest> {
        let axis = match kind(v, "predicate_type")?.as_str() {
            "always_true" => return Ok(PosRuleTest::AlwaysTrue),
            "linear_pos" => None,
            "axis_aligned_linear_pos" => Some(match opt(v, "axis").map_or(Ok("y"), text)? {
                "x" => Direction::East,
                "y" => Direction::Up,
                "z" => Direction::South,
                other => return Err(format!("没有轴 {other}")),
            }),
            other => return Err(format!("不认识的位置判断 {other}")),
        };
        let (min_dist, max_dist) = (int_or(v, "min_dist", 0)?, int_or(v, "max_dist", 0)?);
        if min_dist >= max_dist {
            return Err(format!("距离范围 {min_dist}～{max_dist} 不对"));
        }
        Ok(PosRuleTest::Linear { min_chance: float_or(v, "min_chance", 0.0)?, max_chance: float_or(v, "max_chance", 0.0)?, min_dist, max_dist, axis })
    }

    fn test(&self, pos: BlockPos, reference: BlockPos, r: &mut LegacyRandom) -> bool {
        let PosRuleTest::Linear { min_chance, max_chance, min_dist, max_dist, axis } = *self else { return true };
        let d = pos.sub(reference);
        let dist = match axis {
            None => d.x.wrapping_abs().wrapping_add(d.y.wrapping_abs()).wrapping_add(d.z.wrapping_abs()),
            Some(Direction::East) => (d.x as f32).abs() as i32,
            Some(Direction::Up) => (d.y as f32).abs() as i32,
            Some(_) => (d.z as f32).abs() as i32,
        };
        let roll = r.next_float();
        let t = (dist as f32 - min_dist as f32) / (max_dist as f32 - min_dist as f32);
        // Mth.clampedLerp
        let chance = if t < 0.0 {
            min_chance
        } else if t > 1.0 {
            max_chance
        } else {
            min_chance + t * (max_chance - min_chance)
        };
        roll <= chance
    }
}

#[derive(Debug)]
pub enum RuleBlockEntityModifier {
    Passthrough,
    Clear,
    AppendStatic(Compound),
    AppendLoot(String),
}

impl RuleBlockEntityModifier {
    fn parse(v: &Value) -> R<RuleBlockEntityModifier> {
        Ok(match kind(v, "type")?.as_str() {
            "passthrough" => RuleBlockEntityModifier::Passthrough,
            "clear" => RuleBlockEntityModifier::Clear,
            "append_static" => match json_to_nbt(field(v, "data")?) {
                Some(Tag::Compound(c)) => RuleBlockEntityModifier::AppendStatic(c),
                _ => return Err("data 不是对象".into()),
            },
            "append_loot" => RuleBlockEntityModifier::AppendLoot(id(field(v, "loot_table")?)?),
            other => return Err(format!("不认识的方块实体改写 {other}")),
        })
    }

    fn apply(&self, r: &mut LegacyRandom, old: Option<Arc<Compound>>) -> Option<Arc<Compound>> {
        match self {
            RuleBlockEntityModifier::Passthrough => old,
            RuleBlockEntityModifier::Clear => Some(Arc::default()),
            RuleBlockEntityModifier::AppendStatic(add) => {
                let mut c = old.map(Arc::unwrap_or_clone).unwrap_or_default();
                merge(&mut c, add);
                Some(Arc::new(c))
            }
            RuleBlockEntityModifier::AppendLoot(table) => {
                let mut c = old.map(Arc::unwrap_or_clone).unwrap_or_default();
                c.insert("LootTable".into(), Tag::String(table.clone()));
                c.insert("LootTableSeed".into(), Tag::Long(r.next_long()));
                Some(Arc::new(c))
            }
        }
    }
}

/// `CompoundTag.merge`。
fn merge(into: &mut Compound, add: &Compound) {
    for (k, v) in add {
        match (into.get_mut(k), v) {
            (Some(Tag::Compound(a)), Tag::Compound(b)) => merge(a, b),
            _ => drop(into.insert(k.clone(), v.clone())),
        }
    }
}

/// `JsonOps` 转 `NbtOps`：整数取放得下的最小类型，小数能用 float 精确表示就用 float。`null` 没有对应的。
fn json_to_nbt(v: &Value) -> Option<Tag> {
    Some(match v {
        Value::Null => return None,
        Value::Bool(b) => Tag::Byte(*b as i8),
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(a) => Tag::List(a.iter().filter_map(json_to_nbt).collect()),
        Value::Object(o) => Tag::Compound(o.iter().filter_map(|(k, v)| Some((k.clone(), json_to_nbt(v)?))).collect()),
        Value::Number(n) => {
            let d = n.as_f64()?;
            let whole = n.as_i64().or_else(|| (d.fract() == 0.0 && d.abs() < 9e18).then_some(d as i64));
            match whole {
                Some(i) if i as i8 as i64 == i => Tag::Byte(i as i8),
                Some(i) if i as i16 as i64 == i => Tag::Short(i as i16),
                Some(i) if i as i32 as i64 == i => Tag::Int(i as i32),
                Some(i) => Tag::Long(i),
                None if d as f32 as f64 == d => Tag::Float(d as f32),
                None => Tag::Double(d),
            }
        }
    })
}

pub(crate) fn known(blocks: &BlockTable, id: &str) -> R<BlockId> {
    blocks.block(id).ok_or_else(|| format!("没有方块 {id}"))
}

/// `BlockState.CODEC`：一个 id，或者 `{"id": …, "properties": {…}}`。没写的、写错的属性取默认值。
fn state(v: &Value, blocks: &BlockTable) -> R<BlockState> {
    let name = if v.is_string() { v } else { field(v, "id")? };
    let mut s = blocks.default_state(known(blocks, &id(name)?)?);
    if let Some(props) = opt(v, "properties").and_then(Value::as_object) {
        for (k, value) in props {
            if let Some(value) = value.as_str() {
                s = blocks.with(s, k, value).unwrap_or(s);
            }
        }
    }
    Ok(s)
}
