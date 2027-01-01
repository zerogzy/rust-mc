//! 哪些区块已经生成过、生成时有哪些地物（openspec 变更 mod-worldgen，design.md D6）。
//!
//! 存档只记玩家改过的方块，没改过的区块每次按种子重新生成；后来装的地物不能进以前生成的区块，所以另外记这个。

use serde_json::{Value, json};
use std::collections::HashMap;

type Col = (i32, i32);

/// 一组地物名单（[`crate::worldgen::Table::set`]），已排序。
pub type Set = Vec<String>;

/// 32×32 列，一行一个数，x 是第几位。
type Bits = [u32; 32];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Generated {
    sets: Vec<Set>,
    /// 32×32 列的区域 → (第几组, 哪些列)。
    regions: HashMap<Col, Vec<(u16, Bits)>>,
    /// 新生成的列算哪一组。
    current: Option<u16>,
    /// 上次存档以后有变化。
    pub dirty: bool,
}

fn split(c: Col) -> (Col, usize, u32) {
    ((c.0 >> 5, c.1 >> 5), (c.1 & 31) as usize, 1 << (c.0 & 31))
}

impl Generated {
    /// 缺生成记录时按改过的区块补过标记。开世界时模组才划区，把区内的标记去掉。
    /// 按已有的区域截取位图，不逐列遍历整个矩形。
    pub(crate) fn forget_area(&mut self, (x, z): Col, (u, v): Col) {
        let (x0, x1, z0, z1) = (x.min(u), x.max(u), z.min(v), z.max(v));
        self.regions.retain(|&(rx, rz), sets| {
            if !(x0 >> 5..=x1 >> 5).contains(&rx) || !(z0 >> 5..=z1 >> 5).contains(&rz) {
                return true;
            }
            let start = if rx == x0 >> 5 { x0 & 31 } else { 0 };
            let end = if rx == x1 >> 5 { x1 & 31 } else { 31 };
            let mask = (u32::MAX << start) & (u32::MAX >> (31 - end));
            sets.retain_mut(|(_, bits)| {
                for (i, row) in bits.iter_mut().enumerate() {
                    if (z0..=z1).contains(&((rz << 5) + i as i32)) && *row & mask != 0 {
                        *row &= !mask;
                        self.dirty = true;
                    }
                }
                bits.iter().any(|&b| b != 0)
            });
            !sets.is_empty()
        });
    }

    /// 旧存档没有记录：这些列当作在没有地物时生成的。
    pub fn legacy(cols: impl IntoIterator<Item = Col>) -> Self {
        let mut g = Self::default();
        g.set_current(Set::new());
        for c in cols {
            g.mark(c);
        }
        g
    }

    /// 这次玩的时候新生成的列算这一组。
    pub fn set_current(&mut self, set: Set) {
        let i = self.sets.iter().position(|s| *s == set).unwrap_or_else(|| {
            self.sets.push(set);
            self.sets.len() - 1
        });
        self.current = Some(i as u16);
    }

    /// 有没有在记新生成的列（[`Self::set_current`] 设过）。
    pub fn tracking(&self) -> bool {
        self.current.is_some()
    }

    /// 记下生成了一列；记过的不变。
    pub fn mark(&mut self, c: Col) {
        let Some(now) = self.current else { return };
        if self.index_of(c).is_some() {
            return;
        }
        let (r, z, bit) = split(c);
        let l = self.regions.entry(r).or_default();
        let i = l.iter().position(|e| e.0 == now).unwrap_or_else(|| {
            l.push((now, [0; 32]));
            l.len() - 1
        });
        l[i].1[z] |= bit;
        self.dirty = true;
    }

    /// 这一列是不是用新生成的列那一组地物生成的；没有在记的时候都算是。
    pub fn is_current(&self, c: Col) -> bool {
        self.index_of(c).is_none_or(|i| Some(i) == self.current)
    }

    /// 全部名单。
    pub fn sets(&self) -> &[Set] {
        &self.sets
    }

    /// 这一列属于第几组；没生成过是 None。
    pub fn index_of(&self, c: Col) -> Option<u16> {
        let (r, z, bit) = split(c);
        self.regions.get(&r)?.iter().find(|e| e.1[z] & bit != 0).map(|e| e.0)
    }

    /// 这一列生成时的地物名单；没生成过是 None。
    pub fn set_of(&self, c: Col) -> Option<&Set> {
        self.index_of(c).map(|i| &self.sets[i as usize])
    }

    /// `{"version": 1, "sets": [[地物…]…], "regions": {"x,z": [[第几组, 256 个十六进制数字]…]}}`，一行 8 个数字，z 从 0 起。
    pub fn encode(&self) -> Vec<u8> {
        let regions: serde_json::Map<String, Value> = self
            .regions
            .iter()
            .map(|(r, l)| {
                let l = l.iter().map(|(s, b)| json!([s, b.iter().map(|w| format!("{w:08x}")).collect::<String>()])).collect();
                (format!("{},{}", r.0, r.1), Value::Array(l))
            })
            .collect();
        serde_json::to_vec(&json!({ "version": 1, "sets": self.sets, "regions": regions })).expect("都是字符串和数字")
    }

    pub fn decode(b: &[u8]) -> Result<Self, String> {
        let v: Value = serde_json::from_slice(b).map_err(|e| e.to_string())?;
        if v["version"] != 1 {
            return Err(format!("不认识的版本 {}", v["version"]));
        }
        let sets: Vec<Set> = serde_json::from_value(v["sets"].clone()).map_err(|e| format!("sets：{e}"))?;
        let mut regions = HashMap::new();
        for (k, l) in v["regions"].as_object().ok_or("缺 regions")? {
            let r = k.split_once(',').and_then(|(x, z)| Some((x.parse().ok()?, z.parse().ok()?))).ok_or_else(|| format!("区域“{k}”看不懂"))?;
            let one = |e: &Value| -> Option<(u16, Bits)> {
                let (s, h) = (u16::try_from(e.get(0)?.as_u64()?).ok()?, e.get(1)?.as_str()?);
                if s as usize >= sets.len() || h.len() != 256 || !h.is_ascii() {
                    return None;
                }
                let mut b = [0; 32];
                for (i, w) in b.iter_mut().enumerate() {
                    *w = u32::from_str_radix(&h[i * 8..i * 8 + 8], 16).ok()?;
                }
                Some((s, b))
            };
            let l = l.as_array().and_then(|l| l.iter().map(one).collect::<Option<Vec<_>>>()).ok_or_else(|| format!("区域“{k}”坏了"))?;
            regions.insert(r, l);
        }
        Ok(Self { sets, regions, current: None, dirty: false })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forget_area_across_regions() {
        let keep = [(-34, -1), (32, 0), (0, 2), (0, -33)];
        let clear = [(-33, -32), (-32, -1), (0, 0), (31, 1)];
        let mut g = Generated::legacy(keep.into_iter().chain(clear));
        g.dirty = false;
        g.forget_area((31, 1), (-33, -32));
        assert!(g.dirty);
        let back = Generated::decode(&g.encode()).unwrap();
        for c in keep {
            assert!(back.set_of(c).is_some(), "{c:?}");
        }
        for c in clear {
            assert!(back.set_of(c).is_none(), "{c:?}");
        }
    }

    #[test]
    fn write_and_read_back() {
        let mut g = Generated::legacy([(3, 3), (-1, -40)]);
        g.set_current(vec!["a:b".into(), "!minecraft:ore_coal_lower".into()]);
        for c in [(3, 3), (4, 3), (-33, 31), (i32::MAX, i32::MIN)] {
            g.mark(c);
        }
        assert!(g.dirty);
        let back = Generated::decode(&g.encode()).unwrap();
        for c in [(3, 3), (-1, -40), (4, 3), (-33, 31), (i32::MAX, i32::MIN), (5, 3), (0, 0)] {
            assert_eq!(back.set_of(c), g.set_of(c), "{c:?}");
        }
        assert_eq!(back.set_of((3, 3)), Some(&Set::new()), "记过的不改成新的一组");
        assert_eq!(back.set_of((4, 3)).unwrap().len(), 2);
        assert_eq!((back.set_of((5, 3)), back.dirty), (None, false));
        assert_eq!((&back.sets, &back.regions), (&g.sets, &g.regions));
    }

    #[test]
    fn broken_files_are_errors() {
        let ok = Generated::legacy([(0, 0)]).encode();
        assert!(Generated::decode(&ok).is_ok());
        let s = String::from_utf8(ok).unwrap();
        for bad in ["乱码".to_string(), "{}".into(), s.replace("\"version\":1", "\"version\":2"), s.replace("[[0,", "[[9,"), s.replace("0000\"", "000\""), s.replace("0,0", "0;0")] {
            assert_ne!(bad, s, "前提：真的改坏了");
            assert!(Generated::decode(bad.as_bytes()).is_err(), "{bad}");
        }
    }
}
