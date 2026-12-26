//! 方块表和方块状态。引擎的方块表去掉了一部分原版方块，拼图和处理器要对得上原版就不能用它，
//! 所以由调用方给一张完整的（design.md D2）。
//!
//! 状态编号照原版 `StateDefinition`：同一个方块的状态连续，第一个属性变得最慢。

use crate::geom::{Direction, Mirror, Rotation};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct BlockId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct BlockState(pub u32);

/// 一种方块。两个标记每个状态一个。
#[derive(Clone, Debug)]
pub struct BlockDef {
    pub id: String,
    /// 属性名和它的取值，次序照原版。
    pub properties: Vec<(String, Vec<String>)>,
    /// 默认状态是第几个。
    pub default: u32,
    /// 碰撞是整格、而且不是动态形状（模板里方块的次序按它分段）。
    pub collision_full: Vec<bool>,
    /// 外形是整格（`lava_submerged_block` 按它判断）。
    pub shape_full: Vec<bool>,
}

impl BlockDef {
    /// 读 `blocks.txt` 的一行：`id|属性=值,值;…|默认状态|碰撞整格|外形整格|旋转哈希`。两个标记只有一个字符时全部状态同值。
    /// 最后一栏（三种旋转的哈希，只有测试用）原样返回。
    pub fn parse_line(line: &str) -> Result<(BlockDef, &str), String> {
        let f: Vec<&str> = line.split('|').collect();
        if f.len() != 6 {
            return Err(format!("不是 6 栏：{line}"));
        }
        let mut properties: Vec<(String, Vec<String>)> = Vec::new();
        for p in f[1].split(';').filter(|p| !p.is_empty()) {
            let (name, values) = p.split_once('=').ok_or_else(|| format!("属性没有取值：{line}"))?;
            properties.push((name.to_string(), values.split(',').map(String::from).collect()));
        }
        let states = properties.iter().map(|p| p.1.len()).product::<usize>();
        let flags = |text: &str| -> Result<Vec<bool>, String> {
            match text.len() {
                1 => Ok(vec![text == "1"; states]),
                n if n == states => Ok(text.chars().map(|c| c == '1').collect()),
                _ => Err(format!("标记个数对不上 {states} 个状态：{line}")),
            }
        };
        let default = f[2].parse().map_err(|_| format!("默认状态不是数字：{line}"))?;
        Ok((BlockDef { id: f[0].into(), properties, default, collision_full: flags(f[3])?, shape_full: flags(f[4])? }, f[5]))
    }
}

#[derive(Clone)]
struct Entry {
    def: BlockDef,
    first: u32,
}

#[derive(Clone)]
pub struct BlockTable {
    blocks: Vec<Entry>,
    by_id: HashMap<String, BlockId>,
    /// 每个状态是哪个方块的。
    owner: Vec<BlockId>,
    /// 每个状态转 90°、180°、270° 以后的状态。
    rotated: Vec<[BlockState; 3]>,
    air: BlockState,
}

impl BlockTable {
    /// 原版 26.3 的全部方块（`blocks.txt`，由 `tools/结构导出` 从原版导出）。只解析一次；
    /// [`StructureData::load`](crate::StructureData::load) 要一份自己的，`BlockTable::vanilla().clone()`。
    pub fn vanilla() -> &'static BlockTable {
        static TABLE: OnceLock<BlockTable> = OnceLock::new();
        TABLE.get_or_init(|| {
            let lines = include_str!("blocks.txt").lines().map(|l| l.trim_end_matches('\r')).filter(|l| !l.is_empty());
            let defs = lines.map(|l| BlockDef::parse_line(l).map(|(def, _)| def));
            defs.collect::<Result<Vec<_>, _>>().and_then(BlockTable::new).expect("blocks.txt 是导出的，不该读不了")
        })
    }

    pub fn new(defs: Vec<BlockDef>) -> Result<BlockTable, String> {
        let mut t = BlockTable { blocks: Vec::with_capacity(defs.len()), by_id: HashMap::new(), owner: Vec::new(), rotated: Vec::new(), air: BlockState(0) };
        for def in defs {
            let count = def.properties.iter().try_fold(1usize, |n, (_, v)| n.checked_mul(v.len()).filter(|n| (1..=1 << 16).contains(n)));
            let count = count.ok_or_else(|| format!("{} 的状态数不对", def.id))?;
            if def.default as usize >= count || def.collision_full.len() != count || def.shape_full.len() != count {
                return Err(format!("{} 的默认状态或标记个数对不上 {count} 个状态", def.id));
            }
            let id = BlockId(t.blocks.len() as u32);
            if t.by_id.insert(def.id.clone(), id).is_some() {
                return Err(format!("{} 出现了两次", def.id));
            }
            t.blocks.push(Entry { def, first: t.owner.len() as u32 });
            t.owner.extend(std::iter::repeat_n(id, count));
        }
        t.air = t.default_state(t.block("minecraft:air").ok_or("方块表里没有 minecraft:air")?);
        t.rotated = (0..t.owner.len() as u32).map(|s| [Rotation::Clockwise90, Rotation::Clockwise180, Rotation::Counterclockwise90].map(|r| t.compute_rotation(BlockState(s), r))).collect();
        Ok(t)
    }

    pub fn block(&self, id: &str) -> Option<BlockId> {
        self.by_id.get(id).copied()
    }
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }
    pub fn block_name(&self, b: BlockId) -> &str {
        &self.entry(b).def.id
    }
    pub fn state_count(&self, b: BlockId) -> u32 {
        self.entry(b).def.collision_full.len() as u32
    }
    pub fn state_of(&self, b: BlockId, index: u32) -> BlockState {
        assert!(index < self.state_count(b));
        BlockState(self.entry(b).first + index)
    }
    pub fn default_state(&self, b: BlockId) -> BlockState {
        BlockState(self.entry(b).first + self.entry(b).def.default)
    }
    pub fn block_of(&self, s: BlockState) -> BlockId {
        self.owner[s.0 as usize]
    }
    pub fn index_in_block(&self, s: BlockState) -> u32 {
        s.0 - self.entry(self.block_of(s)).first
    }
    pub fn air(&self) -> BlockState {
        self.air
    }
    pub fn collision_full(&self, s: BlockState) -> bool {
        self.entry(self.block_of(s)).def.collision_full[self.index_in_block(s) as usize]
    }
    pub fn shape_full(&self, s: BlockState) -> bool {
        self.entry(self.block_of(s)).def.shape_full[self.index_in_block(s) as usize]
    }
    pub fn rotate(&self, s: BlockState, r: Rotation) -> BlockState {
        match r {
            Rotation::None => s,
            _ => self.rotated[s.0 as usize][r as usize - 1],
        }
    }

    fn entry(&self, b: BlockId) -> &Entry {
        &self.blocks[b.0 as usize]
    }
    /// 属性的（取值表、步长）。
    fn property(&self, b: BlockId, name: &str) -> Option<(&[String], u32)> {
        let props = &self.entry(b).def.properties;
        let i = props.iter().position(|(n, _)| n == name)?;
        let stride = props[i + 1..].iter().map(|(_, v)| v.len() as u32).product();
        Some((&props[i].1, stride))
    }
    pub fn get(&self, s: BlockState, property: &str) -> Option<&str> {
        let (values, stride) = self.property(self.block_of(s), property)?;
        Some(&values[(self.index_in_block(s) / stride) as usize % values.len()])
    }
    /// 没有这个属性、或者没有这个取值时 `None`。
    pub fn with(&self, s: BlockState, property: &str, value: &str) -> Option<BlockState> {
        let (values, stride) = self.property(self.block_of(s), property)?;
        let new = values.iter().position(|v| v == value)? as u32;
        let old = self.index_in_block(s) / stride % values.len() as u32;
        Some(BlockState(s.0 - old * stride + new * stride))
    }
    /// `Block.withPropertiesOf`：`source` 有的属性能抄的都抄过来。
    pub fn with_properties_of(&self, block: BlockId, source: BlockState) -> BlockState {
        let mut s = self.default_state(block);
        for (name, _) in &self.entry(self.block_of(source)).def.properties {
            s = self.with(s, name, self.get(source, name).unwrap()).unwrap_or(s);
        }
        s
    }
    pub fn text(&self, s: BlockState) -> String {
        let def = &self.entry(self.block_of(s)).def;
        if def.properties.is_empty() {
            return def.id.clone();
        }
        let props: Vec<String> = def.properties.iter().map(|(n, _)| format!("{n}={}", self.get(s, n).unwrap())).collect();
        format!("{}[{}]", def.id, props.join(","))
    }

    /// 旋转按属性名算，每个方块都和原版导出的结果核对过（tests/scenario/structure_templates.rs）。
    fn compute_rotation(&self, s: BlockState, r: Rotation) -> BlockState {
        let block = self.block_of(s);
        let def = &self.entry(block).def;
        if NOT_ROTATED.contains(&def.id.as_str()) {
            return s;
        }
        let mut out = s;
        let turn = |name: &str| Direction::by_name(name).map(|d| d.rotate(r).name());
        for (name, values) in &def.properties {
            let value = self.get(s, name).unwrap();
            let new: Option<String> = match name.as_str() {
                "facing" => turn(value).map(String::from),
                "orientation" => value.split_once('_').and_then(|(f, t)| Some(format!("{}_{}", turn(f)?, turn(t)?))),
                "axis" if r != Rotation::Clockwise180 => match value {
                    "x" => Some("z".into()),
                    "z" => Some("x".into()),
                    _ => None,
                },
                // 告示牌、旗帜、头颅：16 份一圈
                "rotation" => value.parse::<usize>().ok().map(|v| ((v + r as usize * 4) % 16).to_string()),
                "shape" if values.iter().any(|v| v == "north_south") => rail_shape(value, |d| d.rotate(r)),
                // 四面的连接：转过去以后那一面取原来这一面的值
                "north" | "east" | "south" | "west" => {
                    let from = Direction::by_name(name).unwrap();
                    let back = Direction::HORIZONTAL.into_iter().find(|d| d.rotate(r) == from).unwrap();
                    self.get(s, back.name()).map(String::from)
                }
                _ => None,
            };
            if let Some(new) = new {
                out = self.with(out, name, &new).unwrap_or(out);
            }
        }
        out
    }

    /// `BlockState.mirror`。只有命令放模板用，不像旋转那样先算好。按属性名算，每个方块都和原版导出的结果核对过
    /// （tests/scenario_structure_mirror.rs）。
    pub fn mirror(&self, s: BlockState, m: Mirror) -> BlockState {
        let def = &self.entry(self.block_of(s)).def;
        if m == Mirror::None || NOT_ROTATED.contains(&def.id.as_str()) || NOT_MIRRORED.contains(&def.id.as_str()) {
            return s;
        }
        let mut out = s;
        let turn = |name: &str| Direction::by_name(name).map(|d| m.direction(d).name());
        let facing = self.get(s, "facing").and_then(Direction::by_name);
        for (name, values) in &def.properties {
            let value = self.get(s, name).unwrap();
            let new: Option<String> = match name.as_str() {
                "facing" => turn(value).map(String::from),
                "orientation" => value.split_once('_').and_then(|(f, t)| Some(format!("{}_{}", turn(f)?, turn(t)?))),
                // `DoorBlock.mirror`：朝向变不变都换合页
                "hinge" => Some(if value == "left" { "right" } else { "left" }.into()),
                // `Mirror.mirror(rotation, 16)`
                "rotation" => value.parse::<i32>().ok().map(|v| if m == Mirror::LeftRight { (24 - v) % 16 } else { (16 - v) % 16 }.to_string()),
                "shape" if values.iter().any(|v| v == "north_south") => rail_shape(value, |d| m.direction(d)),
                // `StairBlock.mirror`：只有朝着翻的方向时才变，沿 x 翻时内角不变，照原版
                "shape" if values.iter().any(|v| v == "inner_left") && facing.is_some_and(|f| m.direction(f) != f) => match value {
                    "outer_left" => Some("outer_right".into()),
                    "outer_right" => Some("outer_left".into()),
                    "inner_left" if m == Mirror::LeftRight => Some("inner_right".into()),
                    "inner_right" if m == Mirror::LeftRight => Some("inner_left".into()),
                    _ => None,
                },
                "north" | "east" | "south" | "west" => {
                    let from = m.direction(Direction::by_name(name).unwrap());
                    self.get(s, from.name()).map(String::from)
                }
                _ => None,
            };
            if let Some(new) = new {
                out = self.with(out, name, &new).unwrap_or(out);
            }
        }
        out
    }

    /// `BlockStateParser.parseForBlock`：`id[属性=值,…]`，后面可以跟 `{数据}`（不看内容）。
    pub fn parse(&self, text: &str) -> Result<BlockState, String> {
        let mut p = Parser { text, at: 0 };
        let id_end = text.find(|c: char| !(c.is_ascii_alphanumeric() && !c.is_ascii_uppercase() || "_-./:".contains(c))).unwrap_or(text.len());
        let id = identifier(&text[..id_end]).ok_or_else(|| format!("{text:?} 里的方块名不对"))?;
        let block = self.block(&id).ok_or_else(|| format!("没有方块 {id}"))?;
        let mut state = self.default_state(block);
        p.at = id_end;
        if p.peek() != Some('[') {
            return Ok(state);
        }
        p.at += 1;
        p.skip_spaces();
        let mut seen: Vec<String> = Vec::new();
        while p.peek().is_some_and(|c| c != ']') {
            p.skip_spaces();
            let key = p.string()?;
            if self.property(block, &key).is_none() {
                return Err(format!("{id} 没有属性 {key}"));
            }
            if seen.contains(&key) {
                return Err(format!("{id} 的属性 {key} 写了两次"));
            }
            p.skip_spaces();
            if p.peek() != Some('=') {
                return Err(format!("{id} 的属性 {key} 没有值"));
            }
            p.at += 1;
            p.skip_spaces();
            let value = p.string()?;
            state = self.with(state, &key, &value).ok_or_else(|| format!("{id} 的属性 {key} 没有取值 {value}"))?;
            seen.push(key);
            p.skip_spaces();
            match p.peek() {
                Some(',') => p.at += 1,
                Some(']') => break,
                Some(_) => return Err(format!("{text:?} 的属性没有收尾")),
                None => {}
            }
        }
        if p.peek().is_none() {
            return Err(format!("{text:?} 的属性没有收尾"));
        }
        Ok(state)
    }
}

/// 有上面那些属性、但原版没重写 `rotate` 的方块。由导出数据查出来。
const NOT_ROTATED: &[&str] = &["minecraft:fire", "minecraft:chorus_plant"];

/// 能转但不能翻的：原版 `AnvilBlock` 重写了 `rotate`，没重写 `mirror`。
const NOT_MIRRORED: &[&str] = &["minecraft:anvil", "minecraft:chipped_anvil", "minecraft:damaged_anvil"];

/// 铁轨的形状，两头各自转到 `turn` 给的方向。
fn rail_shape(value: &str, turn: impl Fn(Direction) -> Direction) -> Option<String> {
    if let Some(d) = value.strip_prefix("ascending_") {
        return Some(format!("ascending_{}", turn(Direction::by_name(d)?).name()));
    }
    let (a, b) = value.split_once('_')?;
    let (a, b) = (turn(Direction::by_name(a)?), turn(Direction::by_name(b)?));
    let [n, e, s, w] = Direction::HORIZONTAL;
    // 南北在前；直的只有 north_south、east_west
    let (first, second) = match (a, b) {
        (x, y) if x == n || x == s && y != n => (x, y),
        (x, y) if y == n || y == s => (y, x),
        _ => (e, w),
    };
    Some(format!("{}_{}", first.name(), second.name()))
}

/// 照 `StringReader`。
struct Parser<'a> {
    text: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.text[self.at..].chars().next()
    }
    fn skip_spaces(&mut self) {
        while let Some(c) = self.peek().filter(|c| c.is_whitespace()) {
            self.at += c.len_utf8();
        }
    }
    /// 带引号的，或者一段字母、数字、`_-.+`。
    fn string(&mut self) -> Result<String, String> {
        let mut out = String::new();
        if let Some(quote) = self.peek().filter(|c| *c == '"' || *c == '\'') {
            self.at += 1;
            let mut escaped = false;
            while let Some(c) = self.peek() {
                self.at += c.len_utf8();
                match c {
                    _ if escaped && (c == quote || c == '\\') => (out.push(c), escaped = false).1,
                    _ if escaped => return Err(format!("{:?} 里的转义不对", self.text)),
                    '\\' => escaped = true,
                    _ if c == quote => return Ok(out),
                    _ => out.push(c),
                }
            }
            return Err(format!("{:?} 的引号没有收尾", self.text));
        }
        while let Some(c) = self.peek().filter(|c| c.is_ascii_alphanumeric() || "_-.+".contains(*c)) {
            out.push(c);
            self.at += 1;
        }
        Ok(out)
    }
}

/// 补上 `minecraft:`，不合法的 `None`（`Identifier.parse`）。
pub fn identifier(text: &str) -> Option<String> {
    let (ns, path) = match text.split_once(':') {
        Some(("", p)) => ("minecraft", p),
        Some(x) => x,
        None => ("minecraft", text),
    };
    let ok = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || "_-.".contains(c);
    (ns.chars().all(ok) && path.chars().all(|c| ok(c) || c == '/')).then(|| format!("{ns}:{path}"))
}
