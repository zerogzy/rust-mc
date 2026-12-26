//! 命令改过的群系（openspec 变更 commands-terrain，design.md D1、D3）。
//!
//! 群系由种子算出来，存档只记改过的区块。改过的只影响"现在这里是什么群系"的查询（气候、刷怪、颜色、命令），
//! 不影响生成。

use levelgen::{BiomeKey, ChunkBiomes};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, RwLock};

type Col = (i32, i32);

/// 生成器手里的一份：改过的区块整个存着。
#[derive(Default)]
pub struct Edited {
    /// 每改一次加一；0 = 没改过，这时查群系只多读这一个数。
    version: AtomicU32,
    /// 上次存档以后有变化。
    dirty: AtomicBool,
    map: RwLock<HashMap<Col, Arc<ChunkBiomes>>>,
}

impl Edited {
    pub fn version(&self) -> u32 {
        self.version.load(Ordering::Acquire)
    }

    pub fn get(&self, c: Col) -> Option<Arc<ChunkBiomes>> {
        if self.version() == 0 {
            return None;
        }
        self.map.read().unwrap().get(&c).cloned()
    }

    /// 改过的区块。
    pub fn chunks(&self) -> Vec<Col> {
        if self.version() == 0 {
            return Vec::new();
        }
        self.map.read().unwrap().keys().copied().collect()
    }

    /// 换上这些区块。
    pub(crate) fn put(&self, chunks: Vec<(Col, ChunkBiomes)>, dirty: bool) {
        if chunks.is_empty() {
            return;
        }
        self.map.write().unwrap().extend(chunks.into_iter().map(|(c, b)| (c, Arc::new(b))));
        if dirty {
            self.dirty.store(true, Ordering::Release);
        }
        self.version.fetch_add(1, Ordering::AcqRel);
    }

    /// 要存的内容；上次存档以后没变化是 None。
    pub fn take_dirty(&self) -> Option<BiomeEdits> {
        if !self.dirty.swap(false, Ordering::AcqRel) {
            return None;
        }
        let map = self.map.read().unwrap();
        Some(BiomeEdits::new(map.iter().map(|(c, b)| (*c, b.cells()))))
    }

    /// 没写成，下次再写。
    pub fn mark_dirty(&self) {
        self.dirty.store(true, Ordering::Release);
    }
}

/// 存档里的样子（`biomes.json`）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BiomeEdits {
    palette: Vec<String>,
    /// 区块 → 照 [`ChunkBiomes::cells`] 的次序，(连着几格, 第几个群系)。
    chunks: HashMap<Col, Vec<(u32, u16)>>,
}

impl BiomeEdits {
    fn new<'a>(chunks: impl Iterator<Item = (Col, &'a [BiomeKey])>) -> Self {
        let mut out = Self::default();
        for (c, cells) in chunks {
            let mut runs: Vec<(u32, u16)> = Vec::new();
            for same in cells.chunk_by(|a, b| a == b) {
                let name = same[0].name();
                let i = out.palette.iter().position(|p| p == name).unwrap_or_else(|| {
                    out.palette.push(name.to_owned());
                    out.palette.len() - 1
                });
                runs.push((same.len() as u32, i as u16));
            }
            out.chunks.insert(c, runs);
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    /// 每个区块的格子，照存的次序的群系名。
    pub(crate) fn chunks(&self) -> impl Iterator<Item = (Col, impl Iterator<Item = &str>)> {
        self.chunks.iter().map(|(c, runs)| (*c, runs.iter().flat_map(|&(n, i)| std::iter::repeat_n(self.palette[i as usize].as_str(), n as usize))))
    }

    /// `{"version": 1, "palette": [群系…], "chunks": {"x,z": [[连着几格, 第几个]…]}}`
    pub fn encode(&self) -> Vec<u8> {
        let chunks: serde_json::Map<String, Value> = self.chunks.iter().map(|(c, runs)| (format!("{},{}", c.0, c.1), json!(runs))).collect();
        serde_json::to_vec(&json!({ "version": 1, "palette": self.palette, "chunks": chunks })).expect("都是字符串和数字")
    }

    pub fn decode(b: &[u8]) -> Result<Self, String> {
        let v: Value = serde_json::from_slice(b).map_err(|e| e.to_string())?;
        if v["version"] != 1 {
            return Err(format!("不认识的版本 {}", v["version"]));
        }
        let palette: Vec<String> = serde_json::from_value(v["palette"].clone()).map_err(|e| format!("palette：{e}"))?;
        let mut chunks = HashMap::new();
        for (k, l) in v["chunks"].as_object().ok_or("缺 chunks")? {
            let c = k.split_once(',').and_then(|(x, z)| Some((x.parse().ok()?, z.parse().ok()?))).ok_or_else(|| format!("区块“{k}”看不懂"))?;
            let runs: Vec<(u32, u16)> = serde_json::from_value(l.clone()).map_err(|e| format!("区块 {k}：{e}"))?;
            // 一个区块最多 4×4×1024 个四分之一格，再多就是坏的，别照着展开
            if runs.iter().any(|r| r.1 as usize >= palette.len()) || runs.iter().map(|r| r.0 as u64).sum::<u64>() > 16384 {
                return Err(format!("区块 {k} 的数据不对"));
            }
            chunks.insert(c, runs);
        }
        Ok(Self { palette, chunks })
    }
}
