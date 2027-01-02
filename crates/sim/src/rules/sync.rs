//! 只同步界面能用的成品和已展开的材料。不让服务端给客户端传文件或调用配方解析器。

use super::*;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

pub const MAX_BYTES: usize = 8 << 20;
pub(super) const MAX_ROWS: usize = 65536;
const STATIONS: [&str; 4] = ["furnace", "blast_furnace", "smoker", "campfire"];

#[derive(Serialize, Deserialize)]
struct Product(BlockId, u8, Option<String>);

fn item(id: BlockId) -> bool {
    reg().item_id(id) == Some(id)
}

impl Product {
    fn from_stack(s: &Stack) -> Self {
        Self(s.id, s.count, crate::tech::workbench::category(s).map(str::to_owned))
    }

    fn stack(self) -> Option<Stack> {
        if !item(self.0) || !(1..=99).contains(&self.1) {
            return None;
        }
        let Some(cat) = self.2 else { return Some(Stack::new(self.0, self.1)) };
        // 只有内置蓝图带类别，不能让对端任意增加组件表。
        rules().book.iter().map(|r| r.out).find(|s| s.id == self.0 && s.count == self.1
            && crate::tech::workbench::category(s) == Some(cat.as_str()))
    }
}

#[derive(Serialize, Deserialize)]
struct Row(usize, usize, Vec<Ids>, Product, i32, String, String, Option<u8>);

#[derive(Serialize, Deserialize)]
struct Table {
    generation: u32,
    // 配方书里依次为有形、无序、转换、浸泡和烧炼。
    groups: [usize; 4],
    book: Vec<Row>,
    split: bool,
    speeds: [Option<f32>; 3],
    fast_base: Vec<(u8, BlockId)>,
    cut: Vec<(BlockId, Vec<Product>)>,
    smelt: Vec<(BlockId, (BlockId, u16))>,
    camp: Vec<(BlockId, (BlockId, u16))>,
    cook: Vec<(u8, BlockId, Product, i32)>,
    fuel: Vec<(BlockId, [i32; 3])>,
    tags: Vec<(String, Vec<BlockId>)>,
}

fn sorted<K: Copy + Ord, V, T>(map: &HashMap<K, V>, f: impl Fn(K, &V) -> T) -> Vec<T> {
    let mut rows: Vec<_> = map.iter().collect();
    rows.sort_unstable_by_key(|(k, _)| **k);
    rows.into_iter().map(|(&k, v)| f(k, v)).collect()
}

fn station(name: &str) -> u8 {
    STATIONS.iter().position(|&n| n == name).unwrap_or(STATIONS.len()) as u8
}

impl WorldRules {
    /// 每份表只排序、编码一次，多个玩家共用。
    pub fn recipe_bytes(&self) -> Option<&[u8]> {
        self.encoded.get_or_init(|| self.encode_recipes()).as_deref()
    }

    pub fn encode_recipes(&self) -> Option<Vec<u8>> {
        // 原有标签里可能有多个名字指同一物品，收发两端都保留第一次出现的位置。
        let mut tags: Vec<_> = self.tags.iter().map(|(k, v)| {
            let mut seen = std::collections::HashSet::new();
            (k.clone(), v.iter().copied().filter(|id| seen.insert(*id)).collect())
        }).collect();
        tags.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut fast_base: Vec<_> = self.fast_base.iter().map(|&(s, id)| (station(s), id)).collect();
        fast_base.sort_unstable();
        let t = Table {
            generation: self.generation,
            groups: [self.shaped.len(), self.loose.len(), self.transmute.len(), self.imbue.len()],
            book: self.book.iter().map(|r| Row(r.w, r.h, r.key.clone(), Product::from_stack(&r.out),
                r.cook, r.page.clone(), r.group.clone(), r.station.map(station))).collect(),
            split: self.split_cooking,
            speeds: [0, 1, 2].map(|i| self.speeds.get(STATIONS[i]).copied()),
            fast_base,
            cut: sorted(&self.cut, |id, v| (id, v.iter().map(Product::from_stack).collect())),
            smelt: sorted(&self.smelt, |id, &v| (id, v)),
            camp: sorted(&self.campfire, |id, &v| (id, v)),
            cook: sorted(&self.jar_cook, |(s, id), (out, time)| (station(s), id, Product::from_stack(out), *time)),
            fuel: sorted(&self.fuel, |id, _| (id, [0, 1, 2].map(|i| self.fuel_in(STATIONS[i], id)))),
            tags,
        };
        if !t.bounded() { return None }
        serde_json::to_vec(&t).ok().filter(|v| v.len() <= MAX_BYTES)
    }

    pub fn decode_recipes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_BYTES { return None }
        let t: Table = serde_json::from_slice(bytes).ok()?;
        if !t.bounded() { return None }
        let mut r = Rules { generation: t.generation, split_cooking: t.split, remain: rules().remain.clone(), compost: rules().compost.clone(), ..Default::default() };
        let [a, b, c, d] = t.groups;
        for (name, speed) in STATIONS.into_iter().zip(t.speeds) {
            if let Some(speed) = speed {
                if !speed.is_finite() { return None }
                r.speeds.insert(name, speed);
            }
        }
        for (s, id) in t.fast_base {
            if !matches!(s, 1 | 2) || !item(id) { return None }
            r.fast_base.insert((STATIONS[s as usize], id));
        }
        if a + b + c + d > t.book.len() { return None }
        for (i, Row(w, h, key, out, cook, page, group, s)) in t.book.into_iter().enumerate() {
            if key.is_empty() || key.len() > 9 || key.iter().any(|ids| !valid(ids))
                || key.iter().all(|ids| ids.is_empty()) || i >= a && key.iter().any(|ids| ids.is_empty())
                || page.len() > 256 || group.len() > 32767 || w > 3 || h > 3 {
                return None;
            }
            let out = out.stack()?;
            let station = match s {
                Some(k @ 0..=2) if cook > 0 => Some(STATIONS[k as usize]),
                Some(_) => return None,
                None => None,
            };
            if i < a + b + c + d && cook != 0 { return None }
            match i {
                _ if i < a && w * h == key.len() => r.shaped.push(Shaped { w, h, key: key.clone(), out }),
                _ if i < a => return None,
                _ if i < a + b && (w, h) == (0, 0) => r.loose.push(Loose { items: key.clone(), out }),
                _ if i < a + b => return None,
                _ if i < a + b + c && (w, h, key.len()) == (0, 0, 2) => r.transmute.push((key[0].clone(), key[1].clone(), out.id)),
                _ if i < a + b + c => return None,
                _ if i < a + b + c + d && (w, h, key.len()) == (3, 3, 9) => r.imbue.push((key[4].clone(), key[0].clone(), out)),
                _ if i < a + b + c + d => return None,
                _ if cook > 0 && (w, h, key.len()) == (0, 0, 1) => {}
                _ => return None,
            }
            r.book.push(Recipe { w, h, key, out, cook, page, group, station });
        }
        for (id, outputs) in t.cut {
            if !item(id) || outputs.len() > MAX_ROWS { return None }
            r.cut.insert(id, outputs.into_iter().map(Product::stack).collect::<Option<_>>()?);
        }
        for (rows, dest) in [(t.smelt, &mut r.smelt), (t.camp, &mut r.campfire)] {
            for (id, (out, ticks)) in rows {
                if !item(id) || !item(out) || ticks == 0 { return None }
                dest.insert(id, (out, ticks));
            }
        }
        for (s, id, out, ticks) in t.cook {
            if !item(id) || ticks <= 0 { return None }
            r.jar_cook.insert((*STATIONS.get(s as usize)?, id), (out.stack()?, ticks));
        }
        for (id, times) in t.fuel {
            if !item(id) || times.iter().any(|&v| v < 0) { return None }
            for (name, ticks) in STATIONS.into_iter().zip(times) {
                r.set_fuel(name, id, ticks);
            }
        }
        for (tag, mut ids) in t.tags {
            if tag.len() > 32767 || !valid(&ids) { return None }
            let mut seen = std::collections::HashSet::new();
            ids.retain(|&id| seen.insert(id));
            r.tags.insert(tag, ids);
        }
        Some(Self(Some(Arc::new(r))))
    }
}

fn valid(ids: &[BlockId]) -> bool {
    ids.len() <= MAX_ROWS && ids.iter().copied().all(item)
}

impl Table {
    fn bounded(&self) -> bool {
        self.groups.iter().all(|&n| n <= MAX_ROWS)
            && self.book.iter().all(|row| row.5.len() <= 256 && row.6.len() <= 32767
                && row.2.iter().all(|ids| ids.len() <= MAX_ROWS))
            && self.cut.iter().all(|(_, list)| list.len() <= MAX_ROWS)
            && self.tags.iter().all(|(name, ids)| name.len() <= 32767 && ids.len() <= MAX_ROWS)
            && self.fast_base.len() <= MAX_ROWS
            && self.tags.iter().try_fold(0usize, |n, (_, ids)| n.checked_add(ids.len())).is_some_and(|n| n <= 1 << 20)
            && [self.book.len(), self.smelt.len(), self.camp.len(), self.cook.len(), self.cut.len(), self.tags.len(), self.fuel.len()]
                .into_iter().all(|n| n <= MAX_ROWS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let bytes = WorldRules::default().encode_recipes().unwrap();
        let r = WorldRules::decode_recipes(&bytes).unwrap();
        assert_eq!(r.encode_recipes().unwrap(), bytes);
        assert!(WorldRules::decode_recipes(&bytes[..bytes.len() - 1]).is_none());
        let mut t: Table = serde_json::from_slice(&bytes).unwrap();
        let row = t.book.iter_mut().find(|r| r.4 > 0).unwrap();
        row.2[0] = Box::default();
        assert!(WorldRules::decode_recipes(&serde_json::to_vec(&t).unwrap()).is_none());
        let mut t: Table = serde_json::from_slice(&bytes).unwrap();
        t.book[0].3.0 = u32::MAX;
        assert!(WorldRules::decode_recipes(&serde_json::to_vec(&t).unwrap()).is_none());
        t.groups[0] = usize::MAX;
        assert!(!t.bounded());
    }
}
