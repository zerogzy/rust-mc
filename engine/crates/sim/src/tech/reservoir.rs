//! 沉浸原油的地下油藏（ReservoirType / ReservoirHandler / FeatureReservoir / ReservoirPolygon / Reservoir）。
//!
//! 原版：PerlinSimplexNoise(WorldgenRandom(LegacyRandomSource(世界种子)), [0]) 在 (x/64, z/64) 取 |噪声|，
//! 超过 2/3 的连成一片 = 一个油藏；区块生成时按列扫，碰到还没登记的那片就从这一点洪水填充出边界多边形，
//! 按权重挑类型（水层 / 岩浆 / 原油）、储量在最小～最大之间随机。扫到已登记的那片就停（整个区块不再扫）。
//! 这里不在生成时做，改成有人问（钻井架、油井、勘测）时把问的那一块的区块补扫，记在 Level 里（存档）。
//! 只有主世界，生物群系表全是空的（=哪都行），所以不用看生物群系。

use crate::level::Level;
use crate::tech::mineral::Simplex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::LazyLock;
use world::blocks::Lcg;

/// Reservoir.MIN_MBPT / MAX_MBPT。
pub const MIN_MBPT: i32 = 15;
pub const MAX_MBPT: i32 = 2500;
pub const MAX_AMOUNT: i64 = 0xFFFF_FFFF;

/// ReservoirType（配方 immersivepetroleum:reservoirs）。
pub struct ResType {
    /// "reservoirs/oil"……（存档存这个）。
    pub id: String,
    pub name: String,
    pub fluid: u16,
    pub min: i32,
    pub max: i32,
    /// fluidtrace：低于平衡量时每刻回涨这么多。
    pub residual: i32,
    pub equilibrium: i32,
    pub weight: i32,
}

fn java_hash(s: &str) -> i32 {
    s.chars().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))
}

/// ReservoirType.map 是 HashMap<ResourceLocation, …>：按 Java 的桶顺序排（挑类型时按这个顺序减权重）。
pub static TYPES: LazyLock<Vec<ResType>> = LazyLock::new(|| {
    let raw = crate::tech::recipe::raw("immersivepetroleum:reservoirs");
    let mut v: Vec<(usize, usize, ResType)> = raw
        .iter()
        .enumerate()
        .filter_map(|(k, r)| {
            let id = r["_id"].as_str()?.to_string();
            let i = |n: &str| r[n].as_i64().unwrap_or(0) as i32;
            // 只有主世界：维度表拿来过滤（黑名单里没有主世界、白名单里有主世界才算）
            let d = &r["dimensions"];
            let list: Vec<&str> = d["list"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            let ow = list.contains(&"minecraft:overworld");
            let ok = if d["isBlacklist"].as_bool().unwrap_or(false) { !ow } else { list.is_empty() || ow };
            if !ok {
                return None;
            }
            let h = java_hash("immersivepetroleum").wrapping_mul(31).wrapping_add(java_hash(&id));
            let h = (h ^ ((h as u32) >> 16) as i32) as u32;
            let n = raw.len().next_power_of_two().max(16) as u32;
            let n = if raw.len() as f32 > n as f32 * 0.75 { n * 2 } else { n };
            Some(((h & (n - 1)) as usize, k, ResType {
                name: r["name"].as_str().unwrap_or("").to_string(),
                fluid: crate::tech::fluid::fluid(r["fluid"].as_str().unwrap_or("")),
                min: i("fluidminimum"),
                max: i("fluidcapacity"),
                residual: i("fluidtrace"),
                equilibrium: i("equilibrium"),
                weight: i("weight"),
                id,
            }))
        })
        .collect();
    v.sort_by_key(|x| (x.0, x.1));
    v.into_iter().map(|x| x.2).collect()
});

pub fn res_type(id: &str) -> Option<&'static ResType> {
    TYPES.iter().find(|t| t.id == id)
}

// ---------------- 多边形（ReservoirPolygon） ----------------

/// ColumnPos.hashCode = ChunkPos.hash。
fn col_hash(x: i32, z: i32) -> i32 {
    let i = 1664525i32.wrapping_mul(x).wrapping_add(1013904223);
    let j = 1664525i32.wrapping_mul(z ^ -559038737).wrapping_add(1013904223);
    i ^ j
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Polygon {
    pub pts: Vec<[i32; 2]>,
    /// xMin, zMin, xMax, zMax。
    pub bounds: [i32; 4],
}

impl Polygon {
    /// ReservoirPolygon(level, start)：洪水填充出一片，留边上的点，连成一圈，去掉共线的点。
    fn make(lv: &Level, sx: i32, sz: i32) -> Polygon {
        // scan：递归 4 邻（右、左、下、上），这里用栈按同样的先序走
        let mut seen: HashSet<(i32, i32)> = HashSet::new();
        let mut order: Vec<(i32, i32, bool)> = Vec::new();
        let mut stack = vec![(sx, sz)];
        while let Some((x, z)) = stack.pop() {
            if seen.contains(&(x, z)) || lv.res_value(x, z) == -1.0 {
                continue;
            }
            let n = [(x + 1, z), (x - 1, z), (x, z + 1), (x, z - 1)];
            let edge = n.iter().any(|&(a, b)| lv.res_value(a, b) == -1.0);
            seen.insert((x, z));
            order.push((x, z, edge));
            for &p in n.iter().rev() {
                stack.push(p);
            }
        }
        // TEMP 是 HashSet(2600)：第一个元素 = 最小的桶（桶内按插入顺序）
        let mut cap = 4096usize;
        while order.len() > cap * 3 / 4 {
            cap *= 2;
        }
        let bucket = |x: i32, z: i32| {
            let h = col_hash(x, z);
            ((h ^ ((h as u32) >> 16) as i32) as u32 as usize) & (cap - 1)
        };
        let mut temp: HashSet<(i32, i32)> = order.iter().filter(|o| o.2).map(|o| (o.0, o.1)).collect();
        let Some(first) = order.iter().enumerate().filter(|(_, o)| o.2).min_by_key(|(i, o)| (bucket(o.0, o.1), *i)).map(|(_, o)| (o.0, o.1)) else {
            return Polygon::default();
        };
        // makeDirectional
        temp.remove(&first);
        let mut poly = vec![first];
        let mut cur = first;
        const DIRS: [(i32, i32); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (-1, -1), (-1, 1), (1, -1), (1, 1)];
        while !temp.is_empty() {
            let Some(next) = DIRS.iter().map(|d| (cur.0 + d.0, cur.1 + d.1)).find(|p| temp.remove(p)) else { break };
            poly.push(next);
            cur = next;
        }
        let mut poly: Vec<[i32; 2]> = poly.into_iter().map(|p| [p.0, p.1]).collect();
        cull_lines(&mut poly);
        let mut b = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for p in &poly {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        Polygon { pts: poly, bounds: b }
    }

    pub fn is_empty(&self) -> bool {
        self.pts.is_empty()
    }

    /// contains：先看外框，再看多边形（边上算里面）。
    pub fn contains(&self, x: i32, z: i32) -> bool {
        let b = self.bounds;
        if x < b[0] || x > b[2] || z < b[1] || z > b[3] {
            return false;
        }
        let mut ret = false;
        let n = self.pts.len();
        let mut j = n.wrapping_sub(1);
        let (xf, zf) = (x as f32, z as f32);
        for i in 0..n {
            let (a, bb) = (self.pts[i], self.pts[j]);
            let (ax, az, bx, bz) = (a[0] as f32, a[1] as f32, bb[0] as f32, bb[1] as f32);
            if ax == xf && az == zf {
                return true;
            } else if ax == xf && bx == xf && ((zf > bz && zf < az) || (zf > az && zf < bz)) {
                return true;
            } else if az == zf && bz == zf && ((xf > ax && xf < bx) || (xf > bx && xf < ax)) {
                return true;
            }
            if ((az < zf && bz >= zf) || (bz < zf && az >= zf)) && (ax <= xf || bx <= xf) {
                let f0 = ax + (zf - az) / (bz - az) * (bx - ax);
                ret ^= f0 < xf;
            }
            j = i;
        }
        ret
    }
}

/// cullLines：同一行 / 同一列 / 45° 斜线上连着的点只留两头。照原版逐行搬（包括它绕回开头的那一段）。
fn cull_lines(poly: &mut Vec<[i32; 2]>) {
    let mut end_index = 0i32;
    let mut end = false;
    let mut start_index = 0i32;
    while (start_index as usize) < poly.len() {
        let size = poly.len() as i32;
        let s = poly[start_index as usize];
        for j in 1..64 {
            let index = (start_index + j) % size;
            if s[1] != poly[index as usize][1] {
                break;
            }
            end_index = index;
            end = true;
        }
        for j in 1..64 {
            let index = (start_index + j) % size;
            if s[0] != poly[index as usize][0] {
                break;
            }
            end_index = index;
            end = true;
        }
        for j in 1..64 {
            let index = (start_index + j) % size;
            let p = poly[index as usize];
            if (p[0] - s[0]).abs() != (p[1] - s[1]).abs() {
                break;
            }
            end_index = index;
            end = true;
        }
        if end {
            let len = end_index - start_index;
            if len > 1 {
                let index = start_index + 1;
                for _ in index..end_index {
                    let k = index % poly.len() as i32;
                    poly.remove(k as usize);
                }
            } else if len < 0 {
                let len = len + poly.len() as i32 - 1;
                if len > 1 {
                    let index = start_index + 1;
                    for _ in 0..len {
                        let k = index % poly.len() as i32;
                        poly.remove(k as usize);
                    }
                }
            }
            end = false;
        }
        start_index += 1;
    }
}

// ---------------- 油藏（Reservoir） ----------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reservoir {
    /// 类型的 id（"reservoirs/oil"）。
    pub ty: String,
    pub amount: i64,
    pub capacity: i64,
    pub poly: Polygon,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub infinite: bool,
    #[serde(default)]
    pub inf_flow: i32,
    /// 上次回涨的游戏刻（lastEquilibriumTick，不存档）。
    #[serde(skip, default = "never")]
    pub last_eq: i64,
}

fn never() -> i64 {
    -1
}

/// getFlow：压力 0..1 → 15..2500 mB/刻。
pub fn flow(pressure: f32) -> i32 {
    MIN_MBPT + ((MAX_MBPT - MIN_MBPT) as f32 * pressure.clamp(0.0, 1.0)).floor() as i32
}

impl Reservoir {
    pub fn kind(&self) -> Option<&'static ResType> {
        res_type(&self.ty)
    }

    pub fn fluid(&self) -> u16 {
        self.kind().map_or(0, |t| t.fluid)
    }

    /// belowHydrostaticEquilibrium + equalizeHydrostaticPressure（每个游戏刻最多一次）。
    pub fn equalize(&mut self, time: u64) {
        let Some(t) = self.kind() else { return };
        if self.infinite || t.residual <= 0 {
            return;
        }
        if self.amount <= t.equilibrium as i64 && self.last_eq != time as i64 {
            self.last_eq = time as i64;
            self.amount += t.residual as i64;
        }
    }

    /// extract（exec = false 只算）。
    pub fn extract(&mut self, amount: i32, exec: bool) -> i32 {
        if self.infinite {
            return self.inf_flow;
        }
        if self.amount <= 0 {
            return 0;
        }
        let e = (amount as i64).min(self.amount) as i32;
        if exec {
            self.amount -= e as i64;
        }
        e
    }

    /// getPressure：储量过半才有压力，乘上这一列的噪声值。
    pub fn pressure(&self, value: f64) -> f32 {
        if value > 0.0 {
            let half = self.capacity as f64 * 0.5;
            let alt = self.amount as f64 - half;
            if alt > 0.0 {
                return (alt / half * value) as f32;
            }
        }
        0.0
    }
}

impl Level {
    /// ReservoirHandler.getValueOf：-1 = 这里没有；0..1 = 有。
    pub fn res_value(&self, x: i32, z: i32) -> f64 {
        let g = self.res_noise.get_or_init(|| Simplex::new(&mut Lcg::new(self.seed as i64)));
        let n = g.get(x as f64 * 0.015625, z as f64 * 0.015625).abs();
        if n > 2.0 / 3.0 {
            (n - 2.0 / 3.0) / (1.0 / 3.0)
        } else {
            -1.0
        }
    }

    fn res_find(&self, x: i32, z: i32) -> Option<usize> {
        self.reservoirs.iter().position(|r| r.poly.contains(x, z))
    }

    /// FeatureReservoir.scanChunkForNewReservoirs。随机数按区块定（原版是那一刻的地物随机数）。
    fn res_scan_chunk(&mut self, cx: i32, cz: i32) {
        if !self.res_chunks.insert((cx, cz)) {
            return;
        }
        let mut rng = {
            // WorldgenRandom.setDecorationSeed
            let mut r = Lcg::new(self.seed as i64);
            let (a, b) = (r.next_long() | 1, r.next_long() | 1);
            Lcg::new(((cx * 16) as i64).wrapping_mul(a).wrapping_add(((cz * 16) as i64).wrapping_mul(b)) ^ self.seed as i64)
        };
        let total: i32 = TYPES.iter().map(|t| t.weight).sum();
        for j in 0..16 {
            for i in 0..16 {
                let (x, z) = (cx * 16 + i, cz * 16 + j);
                if self.res_value(x, z) <= -1.0 {
                    continue;
                }
                if self.res_find(x, z).is_some() {
                    return;
                }
                if total <= 0 {
                    continue;
                }
                let mut w = (rng.next_bits(32) % total).abs();
                let Some(t) = TYPES.iter().find(|t| {
                    w -= t.weight;
                    w < 0
                }) else {
                    continue;
                };
                let poly = Polygon::make(self, x, z);
                if !poly.is_empty() {
                    let f = rng.next_bits(24) as f32 / (1 << 24) as f32;
                    let amount = (t.min as f32 + f * (t.max - t.min) as f32) as i32 as i64;
                    self.reservoirs.push(Reservoir { ty: t.id.clone(), amount, capacity: amount, poly, infinite: false, inf_flow: MIN_MBPT, last_eq: -1 });
                }
            }
        }
    }

    /// ReservoirHandler.getReservoir：这一列所在的油藏（下标）。没扫过的先扫：先扫这一列的区块，
    /// 还没有就把这一片的外框盖住的区块都扫一遍（原版里这一片总会被某个区块扫到，除非那些区块都先碰到了别的油藏）。
    pub fn reservoir_at(&mut self, x: i32, z: i32) -> Option<usize> {
        if self.res_value(x, z) == -1.0 {
            return None;
        }
        if let Some(i) = self.res_find(x, z) {
            return Some(i);
        }
        if self.res_none.contains(&(x, z)) {
            return None;
        }
        self.res_scan_chunk(x >> 4, z >> 4);
        if let Some(i) = self.res_find(x, z) {
            return Some(i);
        }
        let b = Polygon::make(self, x, z).bounds;
        if b[0] <= b[2] {
            for cz in (b[1] >> 4)..=(b[3] >> 4) {
                for cx in (b[0] >> 4)..=(b[2] >> 4) {
                    self.res_scan_chunk(cx, cz);
                }
            }
        }
        let r = self.res_find(x, z);
        if r.is_none() {
            self.res_none.insert((x, z));
        }
        r
    }

    /// getPressure(level, x, z)。
    pub fn res_pressure(&self, i: usize, x: i32, z: i32) -> f32 {
        self.reservoirs[i].pressure(self.res_value(x, z))
    }

    /// extractWithPressure。
    pub fn res_extract_pressure(&mut self, i: usize, x: i32, z: i32) -> i32 {
        let r = &self.reservoirs[i];
        if r.infinite {
            return 0;
        }
        let p = self.res_pressure(i, x, z);
        let r = &mut self.reservoirs[i];
        if !(p > 0.0) || r.amount <= 0 {
            return 0;
        }
        let f = (flow(p) as i64).min(r.amount) as i32;
        r.amount -= f as i64;
        f
    }
}

// ---------------- 勘测（SurveyScan / ReservoirInfo） ----------------

pub const SCAN_RADIUS: i32 = 32;
pub const SCAN_SIZE: usize = (SCAN_RADIUS * 2 + 1) as usize;

/// 勘测结果（survey_result 物品上带的）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Survey {
    /// 就在油藏上：流体、储量占比 %、储量、预计流量。
    Info { x: i32, z: i32, percentage: i8, amount: i64, fluid: String, expected: i32 },
    /// 附近 65×65 的图（0..255）+ 哪些格子确实有油藏（MessageSurveyResultDetails 的 BitSet）。
    Scan { x: i32, z: i32, data: Vec<u8>, found: Vec<u64> },
}

impl Level {
    /// SeismicSurveyTileEntity.interact 开枪后：在油藏上给 ReservoirInfo，不然扫一张图。
    pub fn survey(&mut self, x: i32, z: i32) -> Survey {
        if let Some(i) = self.reservoir_at(x, z) {
            let p = self.res_pressure(i, x, z);
            let r = &self.reservoirs[i];
            return Survey::Info {
                x,
                z,
                percentage: (r.amount as f32 / r.capacity as f32 * 100.0) as i32 as i8,
                amount: r.amount,
                fluid: crate::tech::fluid::fluid_name(r.fluid()).to_string(),
                expected: flow(p),
            };
        }
        let sqrt2048 = ((SCAN_RADIUS * SCAN_RADIUS * 2) as f64).sqrt();
        let mut data = vec![0u8; SCAN_SIZE * SCAN_SIZE];
        let mut found = vec![0u64; (SCAN_SIZE * SCAN_SIZE).div_ceil(64)];
        for (a, j) in (-SCAN_RADIUS..=SCAN_RADIUS).enumerate() {
            for (b, i) in (-SCAN_RADIUS..=SCAN_RADIUS).enumerate() {
                let (wx, wz) = (x - i, z - j);
                let mut d = 0.0;
                let cur = self.res_value(wx, wz);
                if cur != -1.0 && self.reservoir_at(wx, wz).is_some() {
                    d = (255.0 * cur).clamp(0.0, 255.0) as i32 as f64;
                    let k = a * SCAN_SIZE + b;
                    found[k / 64] |= 1 << (k % 64);
                }
                let noise = (31 + (127.0 * self.float() as f64) as i32) as f64;
                let blend = ((i * i + j * j) as f64).sqrt() / sqrt2048;
                // Mth.clampedLerp
                let l = if blend < 0.0 { d } else if blend > 1.0 { noise } else { d + blend * (noise - d) };
                data[a * SCAN_SIZE + b] = (l as i32 & 0xFF) as u8;
            }
        }
        // normalizeScanData
        let max = data.iter().copied().max().unwrap_or(0).max(1) as f32;
        for v in &mut data {
            *v = (255.0 * (*v as f32 / max)) as i32 as u8;
        }
        Survey::Scan { x, z, data, found }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_order() {
        let ids: Vec<&str> = TYPES.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(ids, ["lava", "aquifer", "oil"]);
    }

    #[test]
    fn reservoirs_generate() {
        let mut lv = Level::new(12345);
        // 找一列有油藏的
        let mut hit = None;
        'o: for z in (-2000..2000).step_by(7) {
            for x in (-2000..2000).step_by(7) {
                if lv.res_value(x, z) > 0.3 {
                    hit = Some((x, z));
                    break 'o;
                }
            }
        }
        let (x, z) = hit.expect("附近应该有油藏");
        let i = lv.reservoir_at(x, z).expect("这一片该有油藏");
        let r = &lv.reservoirs[i];
        assert!(r.poly.pts.len() > 4, "{:?}", r.poly);
        assert!(r.capacity > 0 && r.amount == r.capacity);
        // 边界框里噪声是 -1 的地方大多不在多边形里
        let b = r.poly.bounds;
        let (mut out_in, mut out) = (0, 0);
        for zz in b[1]..=b[3] {
            for xx in b[0]..=b[2] {
                if lv.res_value(xx, zz) == -1.0 {
                    out += 1;
                    out_in += r.poly.contains(xx, zz) as i32;
                }
            }
        }
        assert!(out_in * 10 <= out.max(1), "{out_in}/{out}");
        // 压力：满的时候有
        let p = lv.res_pressure(i, x, z);
        assert!(p > 0.0);
        assert!(flow(p) > MIN_MBPT);
    }
}
