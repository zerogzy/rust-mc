//! 地名（Natural Earth，公有领域）和搜索。

use super::waypoints::Point;
use std::sync::LazyLock;

pub struct Place {
    /// A 大城市 C 城市 O 大洋 B 海湾海峡 M 山脉 D 沙漠平原 I 岛 K 大洲 P 山峰
    pub kind: u8,
    pub lat: f64,
    pub lon: f64,
    /// 网络地图放到第几级才出现。
    pub rank: f32,
    pub zh: &'static str,
    pub en: &'static str,
    low: String,
}

pub static PLACES: LazyLock<Vec<Place>> = LazyLock::new(|| {
    let mut v: Vec<Place> = include_str!("../../../../mods/real_earth/data/map/places.tsv")
        .lines()
        .filter_map(|l| {
            let f: Vec<&'static str> = l.split('\t').collect();
            Some(Place { kind: *f.first()?.as_bytes().first()?, lat: f.get(1)?.parse().ok()?, lon: f.get(2)?.parse().ok()?, rank: f.get(3)?.parse().ok()?, zh: f.get(4)?, en: f.get(5)?, low: f.get(5)?.to_lowercase() })
        })
        .collect();
    v.sort_by(|a, b| a.rank.total_cmp(&b.rank));
    v
});

pub fn kind_name(k: u8) -> &'static str {
    match k {
        b'A' | b'C' => "城市",
        b'O' => "海洋",
        b'B' => "海湾、海峡",
        b'M' => "山脉",
        b'D' => "沙漠、平原",
        b'I' => "岛屿",
        b'K' => "大洲",
        _ => "山峰",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Point(usize),
    Place(usize),
    Block(f64, f64),
    Degrees(f64, f64),
}

/// 两个数：经纬度或方块坐标。
fn numbers(s: &str, earth: bool) -> Option<Hit> {
    let comma = s.contains([',', '，']);
    let t = s.replace([',', '，', '°', 'N', 'E', 'n', 'e'], " ");
    let v: Vec<f64> = t.split_whitespace().map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let (a, b) = match v[..] {
        [a, b] => (a, b),
        [x, _, z] => return Some(Hit::Block(x, z)),
        _ => return None,
    };
    if earth && (comma || s.contains('.')) && a.abs() <= 85.0 && b.abs() <= 180.0 { Some(Hit::Degrees(a, b)) } else { Some(Hit::Block(a, b)) }
}

/// 最多 n 个结果，最像的在前。
pub fn search(q: &str, points: &[Point], earth: bool, n: usize) -> Vec<Hit> {
    let q = q.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let low = q.to_lowercase();
    let mut out: Vec<Hit> = numbers(q, earth).into_iter().collect();
    out.extend(points.iter().enumerate().filter(|(_, p)| p.name.to_lowercase().contains(&low)).map(|(i, _)| Hit::Point(i)).take(4));
    if earth {
        let mut v: Vec<(f32, usize)> = PLACES
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let s = if p.zh == q || p.low == low {
                    0.0
                } else if p.zh.starts_with(q) || p.low.starts_with(&low) {
                    20.0
                } else if p.zh.contains(q) || low.len() > 2 && p.low.contains(&low) {
                    40.0
                } else {
                    return None;
                };
                Some((s + p.rank, i))
            })
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.extend(v.into_iter().map(|x| Hit::Place(x.1)));
    }
    out.truncate(n);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_places_and_numbers() {
        let first = |q: &str| match search(q, &[], true, 8).first() {
            Some(Hit::Place(i)) => PLACES[*i].zh,
            _ => "",
        };
        assert_eq!(first("北京"), "北京");
        assert_eq!(first("beijing"), "北京");
        assert_eq!(first("珠穆朗玛"), "珠穆朗玛峰");
        assert_eq!(search("31.04, 109.57", &[], true, 8), [Hit::Degrees(31.04, 109.57)]);
        assert_eq!(search("120 -300", &[], true, 8), [Hit::Block(120.0, -300.0)]);
        assert_eq!(search("1.5,2", &[], false, 8), [Hit::Block(1.5, 2.0)]);
        assert!(PLACES.len() > 9000);
    }
}
