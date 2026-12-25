//! 搜索地名、路标、坐标。地名由世界的数据来源给（`MapSource::places`）。

use super::waypoints::Point;
use modapi::client::map_source::{MapSource, PlaceKind};

pub fn kind_name(k: PlaceKind) -> &'static str {
    match k {
        PlaceKind::Metropolis | PlaceKind::City => "城市",
        PlaceKind::Ocean => "海洋",
        PlaceKind::Bay => "海湾、海峡",
        PlaceKind::Range => "山脉",
        PlaceKind::Plain => "沙漠、平原",
        PlaceKind::Island => "岛屿",
        PlaceKind::Continent => "大洲",
        PlaceKind::Peak => "山峰",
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

/// 最多 n 个结果，最像的在前。`source` = 世界的数据来源，没有的不搜地名、不认经纬度。
pub fn search(q: &str, points: &[Point], source: Option<&dyn MapSource>, n: usize) -> Vec<Hit> {
    let q = q.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let low = q.to_lowercase();
    let mut out: Vec<Hit> = numbers(q, source.is_some()).into_iter().collect();
    out.extend(points.iter().enumerate().filter(|(_, p)| p.name.to_lowercase().contains(&low)).map(|(i, _)| Hit::Point(i)).take(4));
    if let Some(s) = source {
        let mut v: Vec<(f32, usize)> = s
            .places()
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let s = if p.name == q || p.lower() == low {
                    0.0
                } else if p.name.starts_with(q) || p.lower().starts_with(&low) {
                    20.0
                } else if p.name.contains(q) || low.len() > 2 && p.lower().contains(&low) {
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
        let mods = modlist::selected(Some(&["real_earth"])).unwrap();
        let hooks = sim::hooks::build(&mods, &Default::default()).unwrap();
        let earth = modapi::client::ClientContent::of(&hooks).map_sources().create(world::Identifier::parse("real_earth:earth").unwrap(), &serde_json::json!({}));
        let earth = earth.as_deref();
        let places = earth.expect("真实地球有数据来源").places();
        let first = |q: &str| match search(q, &[], earth, 8).first() {
            Some(Hit::Place(i)) => places[*i].name.as_str(),
            _ => "",
        };
        assert_eq!(first("北京"), "北京");
        assert_eq!(first("beijing"), "北京");
        assert_eq!(first("珠穆朗玛"), "珠穆朗玛峰");
        assert_eq!(search("31.04, 109.57", &[], earth, 8), [Hit::Degrees(31.04, 109.57)]);
        assert_eq!(search("120 -300", &[], earth, 8), [Hit::Block(120.0, -300.0)]);
        assert_eq!(search("1.5,2", &[], None, 8), [Hit::Block(1.5, 2.0)]);
        assert!(places.len() > 9000);
    }
}
