// 照抄原版 26.3 net/minecraft/world/level/levelgen/feature/TemplateFeature.java、
// net/minecraft/world/level/levelgen/structure/templatesystem/{StructureTemplate,RuleProcessor,ProcessorRule}.java 用得到的部分
// 改动：没有实体和方块实体的内容；处理器只有 `rule`（官方地表的模板只用它），别的报不认识。

use std::collections::{BTreeSet, HashMap, HashSet};
use structure::nbt::{self, Compound, Tag};
use structure::{BlockPos, BoundingBox, Direction, Rotation};

use super::block_rules::update_from_neighbors;
use super::blocks::{B, State};
use super::data::{BlockSet, FeatureData, Loader};
use super::edge::{Shape, update_shape_at_edge};
use super::json::{Node, full_name};
use super::kinds::Feature;
use super::providers::Weighted;
use super::random::WorldgenRandom;
use super::world::{PosExt, World, WorldGenLevel};
use crate::{Error, RandomSource, mth};

/// 模板里的一格。
#[derive(Clone, Copy)]
pub struct TemplateBlock {
    pub pos: BlockPos,
    pub state: State,
    pub has_nbt: bool,
}

use TemplateBlock as Info;

/// 照模板的次序放一片已经定好位置、转好状态的方块（`StructureTemplate.placeInWorld` 里没有 `knownShape` 的那种）：
/// 灌水，再沿外皮和逐格照邻居更新形状。
pub fn place_blocks(data: &FeatureData, level: &mut dyn WorldGenLevel, blocks: &[TemplateBlock]) {
    write(&mut World { level, data }, blocks.iter().copied());
}

/// 一个结构模板：每个调色板一份方块。
pub(crate) struct Template {
    size: BlockPos,
    palettes: Vec<Vec<Info>>,
}

fn list<'a>(c: &'a Compound, name: &str) -> &'a [Tag] {
    c.get(name).and_then(Tag::as_list).unwrap_or(&[])
}

fn read_pos(list: &[Tag]) -> BlockPos {
    let at = |i: usize| list.get(i).and_then(Tag::as_int).unwrap_or(0);
    BlockPos::new(at(0), at(1), at(2))
}

fn read_state(tag: &Tag) -> Result<State, String> {
    let c = tag.as_compound().ok_or("调色板里有一项不是对象")?;
    // 26.3 的模板写 id、properties，旧的写 Name、Properties
    let field = |new: &str, old: &str| c.get(new).or_else(|| c.get(old));
    let name = full_name(field("id", "Name").and_then(Tag::as_str).ok_or("调色板里有一项没有名字")?);
    let mut state = State::by_name(&name).ok_or_else(|| format!("没有方块 {name}"))?;
    for (key, value) in field("properties", "Properties").and_then(Tag::as_compound).into_iter().flatten() {
        state = state.with(key, value.as_str().unwrap_or(""));
    }
    Ok(state)
}

impl Template {
    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        let root = nbt::read_compressed(bytes)?;
        let blocks = list(&root, "blocks");
        let palettes: Vec<&[Tag]> = match root.get("palettes").and_then(Tag::as_list) {
            Some(all) => all.iter().map(|p| p.as_list().unwrap_or(&[])).collect(),
            None => vec![list(&root, "palette")],
        };
        let load = |palette: &[Tag]| -> Result<Vec<Info>, String> {
            let states = palette.iter().map(read_state).collect::<Result<Vec<_>, _>>()?;
            let mut infos = Vec::new();
            for block in blocks.iter().filter_map(Tag::as_compound) {
                let index = block.get("state").and_then(Tag::as_int).unwrap_or(0);
                let state = states.get(index as usize).copied().unwrap_or(State::AIR);
                infos.push(Info { pos: read_pos(list(block, "pos")), state, has_nbt: block.contains_key("nbt") });
            }
            // 先是完整的方块，再是别的，最后是带数据的；各自按 y、x、z
            let group = |i: &Info| if i.has_nbt { 2 } else { !(0..6).all(|f| i.state.is_collision_full(super::state_provider::ALL[f])) as i32 };
            infos.sort_by_key(|i| (group(i), i.pos.y, i.pos.x, i.pos.z));
            Ok(infos)
        };
        Ok(Self { size: read_pos(list(&root, "size")), palettes: palettes.into_iter().map(load).collect::<Result<_, _>>()? })
    }

    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos, rotation: Rotation, rules: &[Rule]) -> bool {
        if self.palettes.is_empty() {
            return false;
        }
        let infos = &self.palettes[random.next_int_bounded(self.palettes.len() as i32) as usize];
        if infos.is_empty() || self.size.x < 1 || self.size.y < 1 || self.size.z < 1 {
            return false;
        }
        let mut blocks: Vec<Info> = infos.iter().map(|i| Info { pos: i.pos.rotate(rotation).add(origin), ..*i }).collect();
        for block in &mut blocks {
            apply_rules(world, rules, block);
        }
        write(world, blocks.into_iter().map(|b| Info { state: b.state.rotate(rotation), ..b }));
        true
    }
}

/// 写方块、灌水、更新形状；`blocks` 的位置和状态都转好了。
fn write(world: &mut World, blocks: impl Iterator<Item = Info>) {
    let mut placed = Vec::new();
    let (mut to_fill, mut locked) = (Vec::new(), HashSet::new());
    for Info { pos, state, has_nbt } in blocks {
        let fluid = world.get(pos).fluid();
        if has_nbt {
            world.set_default(pos, B.barrier);
        }
        if !world.set(pos, state) {
            continue;
        }
        placed.push(pos);
        if state.fluid().source {
            locked.insert(pos);
        } else if state.get("waterlogged").is_some() {
            if fluid.water && fluid.source {
                world.set(pos, state.with_flag("waterlogged", true));
            }
            if !fluid.source {
                to_fill.push(pos);
            }
        }
    }
    fill_with_water(world, &to_fill, &locked);
    let Some(first) = placed.first() else { return };
    let bounds = placed.iter().fold(BoundingBox::from_corners(*first, *first), |b, p| b.union(&BoundingBox::from_corners(*p, *p)));
    let mut shape = Shape::new(bounds);
    placed.iter().for_each(|p| shape.fill(*p));
    update_shape_at_edge(world, &shape);
    for pos in placed {
        let old = world.get(pos);
        let new = update_from_neighbors(world, old, pos);
        if new != old {
            world.set(pos, new);
        }
    }
}

/// 能含水的方块从旁边（模板外）的水源灌上水，一直灌到没有变化。
fn fill_with_water(world: &mut World, to_fill: &[BlockPos], locked: &HashSet<BlockPos>) {
    let sides = [Direction::Up, Direction::North, Direction::East, Direction::South, Direction::West];
    // 原版每轮按模板顺序重扫。首轮保留所有出现次数，随后只重看邻居刚变成水源的格子。
    // 以轮次、原下标排序，不能按坐标去重：同一轮里第二次遇到它时水可能已经传到了。
    let mut waiting = HashMap::<BlockPos, Vec<usize>>::new();
    let mut ready = BTreeSet::new();
    let mut first = (0..to_fill.len()).map(|i| (0usize, i));
    while let Some((round, i)) = first.next().or_else(|| ready.pop_first()) {
        let pos = to_fill[i];
        let state = world.get(pos);
        if state.fluid().source || state.get("waterlogged").is_none() {
            continue;
        }
        // 第一个源即使是熔岩也结束这一项。到执行时才取邻居，保留上、北、东、南、西的优先级。
        let source = sides.iter().find_map(|&d| {
            let near = pos.relative(d);
            let fluid = world.get(near).fluid();
            (fluid.source && !locked.contains(&near)).then_some(fluid)
        });
        let Some(fluid) = source else {
            waiting.entry(pos).or_default().push(i);
            continue;
        };
        if !fluid.water || !world.set(pos, state.with_flag("waterlogged", true)) || locked.contains(&pos) {
            continue;
        }
        for d in sides {
            if let Some(indices) = waiting.remove(&pos.relative(d.opposite())) {
                for j in indices {
                    // 本轮已经扫过的下标等下一轮。水源不会消失，每项至多再查一次。
                    ready.insert((round + usize::from(j <= i), j));
                }
            }
        }
    }
}

/// 处理器规则里的方块测试（`RuleTest`）。
enum RuleTest {
    Always,
    Block(BlockSet, f32),
    State(State, f32),
}

impl RuleTest {
    fn parse(node: Node, l: &Loader) -> Result<Self, Error> {
        let kind = full_name(node.field("predicate_type")?.str()?);
        let chance = || node.field("probability")?.float();
        let block = || l.block_set(node.field("block")?);
        let state = || node.field("block_state")?.state();
        Ok(match kind.as_str() {
            "minecraft:always_true" => Self::Always,
            "minecraft:block_match" => Self::Block(block()?, 1.0),
            "minecraft:random_block_match" => Self::Block(block()?, chance()?),
            "minecraft:tag_match" => Self::Block(l.block_tag(node, node.field("tag")?.str()?)?, 1.0),
            "minecraft:blockstate_match" => Self::State(state()?, 1.0),
            "minecraft:random_blockstate_match" => Self::State(state()?, chance()?),
            _ => return Err(node.error(format!("不认识的方块测试类型 {kind}"))),
        })
    }

    fn test(&self, state: State, random: &mut RandomSource) -> bool {
        let (matches, chance) = match self {
            Self::Always => return true,
            Self::Block(blocks, chance) => (blocks.has(state), *chance),
            Self::State(s, chance) => (*s == state, *chance),
        };
        matches && (chance == 1.0 || random.next_float() < chance)
    }
}

struct Rule {
    input: RuleTest,
    location: RuleTest,
    output: State,
}

/// 第一条对得上的规则换掉方块。随机数按位置取，不动地物的随机数。
fn apply_rules(world: &World, rules: &[Rule], block: &mut Info) {
    if rules.is_empty() {
        return;
    }
    let mut random = RandomSource::legacy(mth::get_seed(block.pos.x, block.pos.y, block.pos.z));
    let mut matches = |r: &&Rule| r.input.test(block.state, &mut random) && r.location.test(world.get(block.pos), &mut random);
    if let Some(rule) = rules.iter().find(|r| matches(r)) {
        block.state = rule.output;
    }
}

pub(crate) struct TemplateFeature {
    templates: Weighted<(Template, Vec<Rotation>)>,
    rules: Vec<Rule>,
}

impl TemplateFeature {
    pub fn parse(node: Node, l: &Loader) -> Result<Self, Error> {
        let entry = |n: Node| {
            let rotation = |n: Node| {
                let name = n.str()?;
                Rotation::ALL.into_iter().find(|r| r.name() == name).ok_or_else(|| n.wrong("旋转"))
            };
            let rotations = match n.get("rotations") {
                Some(list) => list.list()?.map(rotation).collect::<Result<Vec<_>, _>>()?,
                None => Rotation::ALL.to_vec(),
            };
            if rotations.is_empty() {
                return Err(n.error("rotations 是空的"));
            }
            Ok((l.template(n.field("id")?)?, rotations))
        };
        let mut rules = Vec::new();
        if let Some(processors) = node.get("processors") {
            let list = processors.get("processors").unwrap_or(processors).list()?;
            let many = list.len() > 1;
            for p in list {
                let kind = full_name(p.field("processor_type")?.str()?);
                if kind != "minecraft:rule" || many {
                    return Err(p.error(format!("地物模板的处理器只支持一个 minecraft:rule，这里是 {kind}")));
                }
                for r in p.field("rules")?.list()? {
                    if r.get("position_predicate").is_some() {
                        return Err(r.error("地物模板的规则不支持 position_predicate"));
                    }
                    let test = |name: &str| RuleTest::parse(r.field(name)?, l);
                    rules.push(Rule { input: test("input_predicate")?, location: test("location_predicate")?, output: r.field("output_state")?.state()? });
                }
            }
        }
        Ok(Self { templates: Weighted::parse(node.field("templates")?, entry)?, rules })
    }
}

impl Feature for TemplateFeature {
    fn place(&self, world: &mut World, random: &mut WorldgenRandom, origin: BlockPos) -> bool {
        let (template, rotations) = self.templates.pick(random);
        let rotation = random.pick(rotations);
        let pos = origin
            .step(Direction::West.rotate(rotation), template.size.x / 2)
            .step(Direction::North.rotate(rotation), template.size.z / 2);
        template.place(world, random, pos, rotation, &self.rules)
    }
}
