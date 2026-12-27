//! 两端的编号对齐（openspec 变更 chunk-wire，design.md D3）。方块状态、群系的编号是各进程自己排的，
//! 服务器把名字列出来，客户端照名字换算成自己的。

use super::buf::{Reader, WireError, bad, put_str, put_var};
use crate::BlockId;
use crate::biome::Biomes;
use crate::blocks::reg;
use levelgen::BiomeKey;
use std::collections::HashMap;

/// 名字、属性名、取值最长多少字节。
const MAX_NAME: usize = 256;
const MAX_BLOCKS: usize = 1 << 16;
const MAX_BIOMES: usize = 1 << 12;
const MAX_STATES: u32 = 1 << 24;
const MAX_PROPS: usize = 64;
const MAX_VALUES: usize = 4096;
/// 整张表解压以后最多多少字节；现在两百多 KB。
const MAX_PACKED: usize = 16 << 20;

/// 一种方块的状态怎么排：两端这几样都一样，状态的次序才一样。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockName {
    /// 完整 id。
    pub id: String,
    /// 第一个状态的编号，一共几个状态。
    pub base: u32,
    pub count: u32,
    /// 属性名、隔几个状态换一个值、取值。
    pub props: Vec<(String, u32, Vec<String>)>,
}

/// 一端的名字表。
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Names {
    pub blocks: Vec<BlockName>,
    /// 群系的线上编号就是在这里的位置。没有群系的世界是空的。
    pub biomes: Vec<String>,
}

impl Names {
    /// 本机登记的方块，加这个世界的群系（按名字排）。
    pub fn local(biomes: Option<&Biomes>) -> Self {
        let blocks = reg().blocks.iter().map(|b| BlockName {
            id: b.ident.as_str().into(),
            base: b.base,
            count: b.count,
            props: b.props.iter().map(|p| (p.name.into(), p.stride, p.values.iter().map(|v| v.to_string()).collect())).collect(),
        });
        let mut biomes: Vec<String> = biomes.iter().flat_map(|b| b.keys()).map(|k| k.name().to_string()).collect();
        biomes.sort();
        Self { blocks: blocks.collect(), biomes }
    }

    /// 编好再压过，[`Self::unpack`] 还原。
    pub fn pack(&self) -> Vec<u8> {
        lz4_flex::compress_prepend_size(&self.encode())
    }

    pub fn unpack(bytes: &[u8]) -> Result<Self, WireError> {
        Self::decode(&super::inflate(bytes, MAX_PACKED)?)
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut o = Vec::new();
        put_var(&mut o, self.blocks.len() as u32);
        for b in &self.blocks {
            put_str(&mut o, &b.id);
            put_var(&mut o, b.base);
            put_var(&mut o, b.count);
            put_var(&mut o, b.props.len() as u32);
            for (name, stride, values) in &b.props {
                put_str(&mut o, name);
                put_var(&mut o, *stride);
                put_var(&mut o, values.len() as u32);
                values.iter().for_each(|v| put_str(&mut o, v));
            }
        }
        put_var(&mut o, self.biomes.len() as u32);
        self.biomes.iter().for_each(|b| put_str(&mut o, b));
        o
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, WireError> {
        let mut i = Reader(bytes);
        let mut out = Self::default();
        for _ in 0..i.count(MAX_BLOCKS)? {
            let id = i.str(MAX_NAME)?.to_string();
            let (base, count) = (i.var()?, i.var()?);
            if count == 0 || base.checked_add(count).is_none_or(|end| end > MAX_STATES) {
                return bad(format!("{id} 的状态从 {base} 起有 {count} 个"));
            }
            let mut props = Vec::new();
            for _ in 0..i.count(MAX_PROPS)? {
                let (name, stride) = (i.str(MAX_NAME)?.to_string(), i.var()?);
                let values = (0..i.count(MAX_VALUES)?).map(|_| i.str(MAX_NAME).map(String::from)).collect::<Result<_, _>>()?;
                props.push((name, stride, values));
            }
            out.blocks.push(BlockName { id, base, count, props });
        }
        for _ in 0..i.count(MAX_BIOMES)? {
            out.biomes.push(i.str(MAX_NAME)?.to_string());
        }
        i.end()?;
        Ok(out)
    }
}

/// 服务器编码用：方块用自己的编号，不换算；群系换成在 [`Names::biomes`] 里的位置。
#[derive(Clone, Debug)]
pub struct Outgoing {
    biomes: HashMap<BiomeKey, u32>,
}

impl Outgoing {
    pub fn new(names: &Names) -> Self {
        Self { biomes: names.biomes.iter().enumerate().map(|(i, n)| (BiomeKey::of(n), i as u32)).collect() }
    }

    /// 名字表里没有的群系是服务器自己的错：表是照这个世界的群系列的。
    pub(super) fn biome(&self, key: BiomeKey) -> u32 {
        *self.biomes.get(&key).unwrap_or_else(|| panic!("名字表里没有群系 {}", key.name()))
    }
}

/// 客户端解码用：线上的编号 → 自己的编号。
#[derive(Clone, Debug)]
pub struct Incoming {
    /// None = 两端一样，不用换算。
    blocks: Option<Vec<BlockId>>,
    /// 服务器的编号都小于它。
    end: u32,
    pub(super) biomes: Vec<BiomeKey>,
    /// 反过来：自己的编号 → 线上的。`blocks` 是 None 时是空的。
    wire_blocks: Vec<u32>,
    wire_biomes: HashMap<BiomeKey, u32>,
}

const GAP: BlockId = BlockId::MAX;

impl Incoming {
    /// 照服务器的名字表建换算表。缺方块、属性对不上时返回错误，写明是哪些：两端装的内容不一样，不能进。
    pub fn new(server: &Names) -> Result<Self, WireError> {
        let mine = Names::local(None);
        let Some(biomes) = server.biomes.iter().map(|n| BiomeKey::of_foreign(n)).collect::<Option<Vec<BiomeKey>>>() else {
            return bad("服务器们给过的群系名太多了，重开游戏再连");
        };
        let wire_biomes = biomes.iter().enumerate().map(|(i, k)| (*k, i as u32)).collect();
        let end = server.blocks.iter().map(|b| b.base + b.count).max().unwrap_or(0);
        if server.blocks == mine.blocks {
            return Ok(Self { blocks: None, end, biomes, wire_blocks: Vec::new(), wire_biomes });
        }
        let known: HashMap<&str, &BlockName> = mine.blocks.iter().map(|b| (b.id.as_str(), b)).collect();
        let (mut missing, mut differ, mut same) = (Vec::new(), Vec::new(), Vec::new());
        for b in &server.blocks {
            match known.get(b.id.as_str()) {
                None => missing.push(b.id.as_str()),
                Some(m) if m.count != b.count || m.props != b.props => differ.push(b.id.as_str()),
                Some(m) => same.push((b.base, m.base, b.count)),
            }
        }
        if !missing.is_empty() || !differ.is_empty() {
            let list = |what: &str, names: &[&str]| match names.len() {
                0 => String::new(),
                n => format!("{what} {n} 种方块：{}{}。", names[..n.min(10)].join("、"), if n > 10 { "……" } else { "" }),
            };
            return bad(format!("和服务器装的内容不一样。{}{}", list("缺", &missing), list("属性对不上的有", &differ)));
        }
        // 编号要从 0 起连着排、不重叠。先比总数再申请内存：几个字节就能声明一个很大的编号
        if same.iter().map(|s| s.2 as u64).sum::<u64>() != end as u64 {
            return bad("名字表里的方块编号不连着");
        }
        let mut map = vec![GAP; end as usize];
        for (from, to, n) in same {
            for k in 0..n {
                let slot = &mut map[(from + k) as usize];
                if *slot != GAP {
                    return bad("名字表里的方块编号重叠");
                }
                *slot = to + k;
            }
        }
        let most = map.iter().max().map_or(0, |m| *m as usize + 1);
        let mut wire_blocks = vec![GAP; most];
        map.iter().enumerate().for_each(|(wire, &id)| wire_blocks[id as usize] = wire as u32);
        Ok(Self { blocks: Some(map), end, biomes, wire_blocks, wire_biomes })
    }

    /// 自己的一个方块编号换成线上的；服务器没有的是 [`GAP`]。
    pub(super) fn wire_block(&self, id: BlockId) -> u32 {
        match &self.blocks {
            None => id,
            Some(_) => self.wire_blocks.get(id as usize).copied().unwrap_or(GAP),
        }
    }

    pub(super) fn wire_biome(&self, key: BiomeKey) -> u32 {
        self.wire_biomes.get(&key).copied().unwrap_or(GAP)
    }

    /// 线上的一个方块编号换成自己的。
    pub fn block(&self, wire: u32) -> Result<BlockId, WireError> {
        let id = match &self.blocks {
            _ if wire >= self.end => GAP,
            None => wire,
            Some(map) => map[wire as usize],
        };
        if id == GAP { bad(format!("没有编号是 {wire} 的方块")) } else { Ok(id) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 本机的名字表，编号倒着排：两端不一样，要建换算表。
    fn turned() -> Names {
        let mut names = Names::local(None);
        names.blocks.reverse();
        let mut base = 0;
        for b in &mut names.blocks {
            b.base = base;
            base += b.count;
        }
        names
    }

    /// 算哈希时要把自己的编号换回线上的（openspec 变更 gen-delta）。
    #[test]
    fn numbers_turn_back() {
        let mut server = turned();
        server.biomes = vec!["rmc_test:b".into(), "rmc_test:a".into()];
        let i = Incoming::new(&server).unwrap();
        assert!((0..i.end).any(|w| i.block(w).unwrap() != w), "前提：两端的编号不一样");
        assert!((0..i.end).all(|w| i.wire_block(i.block(w).unwrap()) == w));
        assert_eq!([0, 1].map(|k| i.wire_biome(i.biomes[k])), [0, 1]);
        assert_eq!(i.wire_biome(BiomeKey::of("rmc_test:c")), GAP);
    }

    #[test]
    fn block_numbers_must_be_dense() {
        assert!(Incoming::new(&turned()).is_ok());
        // 一种方块的编号写得很大
        let mut far = turned();
        far.blocks.last_mut().unwrap().base = MAX_STATES - 4096;
        assert!(Incoming::new(&far).unwrap_err().0.contains("不连着"));
        // 总数对得上，两种方块占同一段编号
        let mut twice = turned();
        let i = twice.blocks.windows(2).position(|w| w[0].count == w[1].count).unwrap();
        twice.blocks[i + 1].base = twice.blocks[i].base;
        assert!(Incoming::new(&twice).unwrap_err().0.contains("重叠"));
    }
}
