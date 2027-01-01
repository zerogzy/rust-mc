//! 结构模板（`StructureTemplate`）：一块方块和实体，从 gzip 的 NBT 读出来。

use crate::block::{BlockState, BlockTable, identifier};
use crate::geom::{BlockPos, BoundingBox, Direction, Rotation};
use crate::nbt::{self, Compound, Tag};
use crate::random::{LegacyRandom, position_seed};
use std::sync::Arc;

#[derive(Clone, PartialEq, Debug)]
pub struct StructureBlockInfo {
    pub pos: BlockPos,
    pub state: BlockState,
    /// 方块实体的数据，原样带着。
    pub nbt: Option<Arc<Compound>>,
}

#[derive(Clone, PartialEq, Debug)]
pub struct StructureEntityInfo {
    pub pos: [f64; 3],
    pub block_pos: BlockPos,
    /// 朝向（`yRot`），跟着模板翻、转；俯仰不变，在 `nbt` 里。
    pub yaw: f32,
    pub nbt: Arc<Compound>,
}

/// 一个拼图接口（`JigsawBlockInfo`）。
#[derive(Clone, Debug)]
pub struct JigsawBlockInfo {
    /// 转好以后相对片的位置。
    pub pos: BlockPos,
    pub front: Direction,
    pub top: Direction,
    pub rollable: bool,
    /// `feature` 元素的接口没有名字，什么都能接。
    pub name: Option<Arc<str>>,
    pub target: Arc<str>,
    pub pool: Arc<str>,
    pub placement_priority: i32,
    pub selection_priority: i32,
}

#[derive(Default, Debug)]
pub struct StructureTemplate {
    pub size: BlockPos,
    /// 每个调色板一份方块清单，次序照原版：整格方块、其他方块、带数据的方块，每段按 y、x、z 排。
    pub palettes: Vec<Vec<StructureBlockInfo>>,
    pub entities: Vec<StructureEntityInfo>,
    /// 存这个模板的原版数据版本；没写的是 500。
    pub data_version: i32,
    /// 每个调色板、每种旋转的拼图接口，次序同 `palettes`。
    jigsaws: Vec<[Vec<JigsawBlockInfo>; 4]>,
}

/// 尺寸和坐标不超过这么大；原版没有这个限制，超出的只可能是坏文件，限住以后的坐标计算都不会溢出。
const MAX_COORDINATE: i32 = 1 << 20;
/// 各调色板的方块加起来不超过这么多，免得很小的文件展开成很大的内存。
const MAX_BLOCKS: usize = 1 << 24;

impl StructureTemplate {
    pub fn read(blocks: &BlockTable, gzip: &[u8]) -> Result<StructureTemplate, String> {
        StructureTemplate::load(blocks, &nbt::read_compressed(gzip)?)
    }

    pub fn load(blocks: &BlockTable, root: &Compound) -> Result<StructureTemplate, String> {
        let list = |name: &str| root.get(name).and_then(Tag::as_list).unwrap_or_default();
        // 没写版本的当 1.13 以前的（NbtUtils.getDataVersion 的默认值 500）
        let version = root.get("DataVersion").and_then(Tag::as_int).unwrap_or(500);
        let size = position(list("size"))?;
        if size.x < 0 || size.y < 0 || size.z < 0 {
            return Err(format!("尺寸是负数：{size:?}"));
        }
        let mut raw = Vec::new();
        for b in list("blocks").iter().filter_map(Tag::as_compound) {
            let data = b.get("nbt").and_then(Tag::as_compound).and_then(|n| upgrade_block_entity(version, n)).map(Arc::new);
            let pos = position(b.get("pos").and_then(Tag::as_list).unwrap_or_default())?;
            raw.push((pos, b.get("state").and_then(Tag::as_int).unwrap_or(0), data));
        }
        raw.sort_by_key(|(p, _, _)| (p.y, p.x, p.z));
        let palettes: Vec<&[Tag]> = match root.get("palettes").and_then(Tag::as_list) {
            Some(all) => all.iter().map(|p| p.as_list().unwrap_or_default()).collect(),
            None => vec![list("palette")],
        };
        if palettes.len().saturating_mul(raw.len()) > MAX_BLOCKS {
            return Err(format!("{} 个调色板、{} 个方块，太大了", palettes.len(), raw.len()));
        }
        let mut out = StructureTemplate { size, data_version: version, ..Default::default() };
        for palette in palettes {
            let states: Vec<BlockState> = palette.iter().map(|t| t.as_compound().map_or(blocks.air(), |c| read_state(blocks, version, c))).collect();
            let (mut full, mut other, mut with_data) = (Vec::new(), Vec::new(), Vec::new());
            for (pos, state, nbt) in &raw {
                let state = usize::try_from(*state).ok().and_then(|i| states.get(i)).copied().unwrap_or(blocks.air());
                let info = StructureBlockInfo { pos: *pos, state, nbt: nbt.clone() };
                match () {
                    _ if info.nbt.is_some() => with_data.push(info),
                    _ if blocks.collision_full(state) => full.push(info),
                    _ => other.push(info),
                }
            }
            full.append(&mut other);
            full.append(&mut with_data);
            let jigsaws: Vec<JigsawBlockInfo> = full.iter().filter_map(|b| jigsaw(blocks, b)).collect();
            out.jigsaws.push(Rotation::ALL.map(|r| {
                let turn = |j: &JigsawBlockInfo| JigsawBlockInfo { pos: j.pos.rotate(r), front: j.front.rotate(r), top: j.top.rotate(r), ..j.clone() };
                jigsaws.iter().map(turn).collect()
            }));
            out.palettes.push(full);
        }
        for e in list("entities").iter().filter_map(Tag::as_compound) {
            let Some(data) = e.get("nbt").and_then(Tag::as_compound) else { continue };
            let pos = e.get("pos").and_then(Tag::as_list).unwrap_or_default();
            let at = |i: usize| pos.get(i).and_then(Tag::as_double).unwrap_or(0.0);
            let pos = [at(0), at(1), at(2)];
            let angles = data.get("Rotation").and_then(Tag::as_list).unwrap_or_default();
            let angle = |i: usize| angles.get(i).and_then(Tag::as_double).unwrap_or(0.0) as f32;
            let (yaw, pitch) = (angle(0), angle(1));
            // 实体的实际位置和整数锚点分别读取，两者都要限制在模板坐标范围内。
            if !pos.into_iter().all(|v| v.abs() <= f64::from(MAX_COORDINATE)) || !yaw.is_finite() || !pitch.is_finite() || !data.values().all(finite_tag) {
                continue;
            }
            let block_pos = e.get("blockPos").and_then(Tag::as_list).unwrap_or_default();
            // 浮点转整数会把 NaN 变成 0，先查锚点坐标再转换。
            if block_pos.iter().take(3).filter_map(Tag::as_double).any(|v| !v.is_finite()) {
                continue;
            }
            let Ok(block_pos) = position(block_pos) else { continue };
            out.entities.push(StructureEntityInfo { pos, block_pos, yaw, nbt: Arc::new(data.clone()) });
        }
        Ok(out)
    }

    /// 片放在 `position`、转了 `rotation` 时占的范围。尺寸是 0 的（缺文件的模板）照原版得到 2 格宽的盒子。
    pub fn bounding_box(&self, position: BlockPos, rotation: Rotation) -> BoundingBox {
        let far = self.size.offset(-1, -1, -1).rotate(rotation);
        let b = BoundingBox::from_corners(BlockPos::ZERO, far);
        b.moved(position.x, position.y, position.z)
    }

    /// 用哪个调色板由位置定（`StructurePlaceSettings.getRandomPalette`）。
    pub(crate) fn palette_at(&self, position: BlockPos) -> Option<usize> {
        match self.palettes.len() {
            0 => None,
            1 => Some(0),
            n => Some(LegacyRandom::new(position_seed(position.x, position.y, position.z)).next_int_bound(n as i32) as usize),
        }
    }

    pub(crate) fn jigsaws(&self, position: BlockPos, rotation: Rotation) -> &[JigsawBlockInfo] {
        self.palette_at(position).map_or(&[], |p| &self.jigsaws[p][rotation as usize])
    }
}

// 实体的血量、属性等也会进存档。非有限值序列化成 null，再打开世界时读不回来。
fn finite_tag(tag: &Tag) -> bool {
    match tag {
        Tag::Float(n) => n.is_finite(),
        Tag::Double(n) => n.is_finite(),
        Tag::List(l) => l.iter().all(finite_tag),
        Tag::Compound(c) => c.values().all(finite_tag),
        _ => true,
    }
}

fn position(list: &[Tag]) -> Result<BlockPos, String> {
    let at = |i: usize| list.get(i).and_then(Tag::as_int).unwrap_or(0);
    let p = BlockPos::new(at(0), at(1), at(2));
    if [p.x, p.y, p.z].iter().any(|v| v.unsigned_abs() > MAX_COORDINATE as u32) {
        return Err(format!("坐标太大：{p:?}"));
    }
    Ok(p)
}

/// `JigsawBlockInfo.parse`。没有数据的拼图方块原版会崩，这里当它不是接口。
fn jigsaw(blocks: &BlockTable, b: &StructureBlockInfo) -> Option<JigsawBlockInfo> {
    if blocks.block_name(blocks.block_of(b.state)) != "minecraft:jigsaw" {
        return None;
    }
    let nbt = b.nbt.as_ref()?;
    let (front, top) = blocks.get(b.state, "orientation")?.split_once('_')?;
    let (front, top) = (Direction::by_name(front)?, Direction::by_name(top)?);
    let id = |name: &str| -> Arc<str> { nbt.get(name).and_then(Tag::as_str).and_then(identifier).unwrap_or_else(|| "minecraft:empty".into()).into() };
    let number = |name: &str| nbt.get(name).and_then(Tag::as_int).unwrap_or(0);
    let rollable = match nbt.get("joint").and_then(Tag::as_str) {
        Some("rollable") => true,
        Some("aligned") => false,
        _ => matches!(front, Direction::Up | Direction::Down),
    };
    Some(JigsawBlockInfo {
        pos: b.pos,
        front,
        top,
        rollable,
        name: Some(id("name")),
        target: id("target"),
        pool: id("pool"),
        placement_priority: number("placement_priority"),
        selection_priority: number("selection_priority"),
    })
}

/// `NbtUtils.readBlockState`：认不出的方块当空气，认不出的属性和取值不管。
fn read_state(blocks: &BlockTable, version: i32, tag: &Compound) -> BlockState {
    // 5006 起叫 id / properties，以前叫 Name / Properties
    let get = |new: &str, old: &str| tag.get(new).or_else(|| tag.get(old));
    let Some(name) = get("id", "Name").and_then(Tag::as_str).and_then(identifier) else { return blocks.air() };
    let empty = Compound::new();
    let props = get("properties", "Properties").and_then(Tag::as_compound).unwrap_or(&empty);
    let prop = |name: &str| props.get(name).and_then(Tag::as_str);
    let mut extra = None;
    let name = match name.as_str() {
        "minecraft:cauldron" if version < 2679 && prop("level").unwrap_or("0") != "0" => "minecraft:water_cauldron",
        "minecraft:creaking_heart" if version < 4294 => {
            extra = Some(("creaking_heart_state", if prop("active") == Some("true") { "awake" } else { "uprooted" }));
            &name
        }
        _ => renamed(version, &name),
    };
    let Some(block) = blocks.block(name) else { return blocks.air() };
    let mut state = blocks.default_state(block);
    for (key, value) in props.iter().filter_map(|(k, v)| Some((k.as_str(), v.as_str()?))).chain(extra) {
        state = blocks.with(state, key, value).unwrap_or(state);
    }
    state
}

/// 1.16 正式版以后改过名的方块（`DataFixers`，design.md D4）。
fn renamed(version: i32, name: &str) -> &str {
    match name {
        "minecraft:grass_path" if version < 2680 => "minecraft:dirt_path",
        "minecraft:grass" if version < 3692 => "minecraft:short_grass",
        "minecraft:chain" if version < 4541 => "minecraft:iron_chain",
        _ => name,
    }
}

/// 改拼图方块的 `final_state` 里的方块名（`LegacyBlockRenameFix`），去掉床的数据（`RemoveBlockEntityTagFix`：
/// 床后来不是方块实体了，带不带数据决定它在清单里的次序）。别的方块实体数据不升级。
fn upgrade_block_entity(version: i32, nbt: &Compound) -> Option<Compound> {
    let id = nbt.get("id").and_then(Tag::as_str).and_then(identifier);
    if version < 4885 && id.as_deref() == Some("minecraft:bed") {
        return None;
    }
    let mut out = nbt.clone();
    if id.as_deref() == Some("minecraft:jigsaw")
        && let Some(Tag::String(text)) = out.get_mut("final_state")
    {
        let end = text.find(['[', '{']).unwrap_or(text.len());
        if let Some(id) = identifier(&text[..end]) {
            let new = renamed(version, &id);
            if new != id {
                *text = format!("{new}{}", &text[end..]);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_entities_are_skipped_when_loading_a_template() {
        let doubles = |values: &[f64]| Tag::List(values.iter().copied().map(Tag::Double).collect());
        let entity = |pos: [f64; 3], block_pos: Tag, angles: [f64; 2]| {
            Tag::Compound(Compound::from([
                ("pos".into(), doubles(&pos)),
                ("blockPos".into(), block_pos),
                ("nbt".into(), Tag::Compound(Compound::from([("Rotation".into(), doubles(&angles))]))),
            ]))
        };
        let pos = [1.25, 2.0, 3.75];
        let block_pos = Tag::List(vec![Tag::Int(1), Tag::Int(2), Tag::Int(3)]);
        let angles = [45.0, -15.0];
        let mut entities = Vec::new();
        let mut bad_health = entity(pos, block_pos.clone(), angles);
        if let Tag::Compound(e) = &mut bad_health && let Some(Tag::Compound(data)) = e.get_mut("nbt") {
            data.insert("Health".into(), Tag::Float(f32::NAN));
        }
        entities.push(bad_health);
        for (axis, value) in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY].into_iter().enumerate() {
            let mut bad_pos = pos;
            bad_pos[axis] = value;
            entities.push(entity(bad_pos, block_pos.clone(), angles));
        }
        entities.extend([
            entity([1.0, -f64::MAX, 3.0], block_pos.clone(), angles),
            entity([f64::from(MAX_COORDINATE) + 0.5, 2.0, 3.0], block_pos.clone(), angles),
            entity(pos, block_pos.clone(), [f64::NAN, angles[1]]),
            entity(pos, block_pos.clone(), [f64::MAX, angles[1]]),
            entity(pos, block_pos.clone(), [angles[0], -f64::MAX]),
            entity(pos, doubles(&[f64::NAN, 2.0, 3.0]), angles),
            entity(pos, doubles(&[f64::from(MAX_COORDINATE + 1), 2.0, 3.0]), angles),
            entity(pos, block_pos, angles),
        ]);
        let root = Compound::from([("entities".into(), Tag::List(entities))]);
        let template = StructureTemplate::load(BlockTable::vanilla(), &root).unwrap();
        let [valid] = template.entities.as_slice() else { panic!("应当只留下一个有效实体") };
        assert_eq!(valid.pos, pos);
        assert_eq!(valid.block_pos, BlockPos::new(1, 2, 3));
        assert_eq!(valid.yaw, 45.0);
        assert_eq!(valid.nbt.get("Rotation"), Some(&doubles(&angles)));
    }

    #[test]
    fn beds_lose_their_data_when_upgraded() {
        let nbt = |id: &str| Compound::from([("id".to_string(), Tag::String(id.into()))]);
        assert_eq!(upgrade_block_entity(4884, &nbt("minecraft:bed")), None);
        assert_eq!(upgrade_block_entity(4885, &nbt("minecraft:bed")), Some(nbt("minecraft:bed")));
        assert_eq!(upgrade_block_entity(4884, &nbt("minecraft:chest")), Some(nbt("minecraft:chest")));
    }
}
