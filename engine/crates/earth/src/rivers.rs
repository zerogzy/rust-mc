//! 河道中心线：OpenStreetMap（经 OpenFreeMap 的矢量瓦片）。卫星地表图里细到看不见、断掉的小河靠它接上。

use crate::data::{HALF, broken};
use crate::net::{Cache, Job, Look, cache_dir, fetch};
use std::sync::{Arc, LazyLock, Mutex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    River,
    Canal,
    Stream,
}

pub struct Line {
    pub kind: Kind,
    /// 墨卡托坐标（米）。
    pub pts: Vec<(f64, f64)>,
}

static LINES: LazyLock<Cache<(u8, u32, u32), Vec<Line>>> = LazyLock::new(|| Cache::new(256));

/// 瓦片地址里带着数据的版本号，每次运行先问一次现在是哪版；问不到用上次的。
fn address() -> Result<String, ()> {
    static URL: Mutex<Option<String>> = Mutex::new(None);
    let mut g = URL.lock().unwrap();
    if let Some(u) = &*g {
        return Ok(u.clone());
    }
    let dir = cache_dir().join("osm");
    let (new, old) = (dir.join("planet-new.json"), dir.join("planet.json"));
    let _ = std::fs::remove_file(&new);
    if fetch("https://tiles.openfreemap.org/planet", None, &new, true).is_ok_and(|b| b.is_some()) {
        let _ = std::fs::rename(&new, &old);
    }
    let text = std::fs::read_to_string(&old).map_err(|_| ())?;
    let at = text.find("\"tiles\"").ok_or(())?;
    let a = at + text[at..].find("http").ok_or(())?;
    let url = text[a..].split('"').next().unwrap().replace("\\/", "/");
    *g = Some(url.clone());
    Ok(url)
}

pub fn lines(z: u8, x: u32, y: u32, net: bool) -> Look<Arc<Vec<Line>>> {
    let path = cache_dir().join("osm").join(format!("{z}/{x}/{y}.pbf"));
    if net && !path.exists() && !path.with_extension("none").exists() {
        let Ok(url) = address() else { return Look::NotReady };
        let url = url.replace("{z}", &z.to_string()).replace("{x}", &x.to_string()).replace("{y}", &y.to_string());
        if fetch(&url, None, &path, true).is_err() {
            return Look::NotReady;
        }
    }
    LINES.get(&(z, x, y), || {
        let Some(mut b) = fetch("", None, &path, false)? else { return Ok(None) };
        if b.starts_with(&[0x1f, 0x8b]) {
            let mut raw = Vec::new();
            let ok = std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&b[..]), &mut raw).is_ok();
            b = broken(ok.then_some(raw), &path)?.unwrap_or_default();
        }
        broken(parse(&b, z, x, y), &path)
    })
}

/// 一片范围（墨卡托）里的河道线。没下到就报 Err。
pub fn around(z: u8, x0: f64, y0: f64, x1: f64, y1: f64) -> Result<Vec<Arc<Vec<Line>>>, ()> {
    let mut out = Vec::new();
    for (x, y) in tiles(z, x0, y0, x1, y1) {
        match lines(z, x, y, false) {
            Look::Have(t) => out.push(t),
            Look::Absent => {}
            Look::NotReady => return Err(()),
        }
    }
    Ok(out)
}

pub fn jobs(z: u8, x0: f64, y0: f64, x1: f64, y1: f64) -> impl Iterator<Item = Job> {
    tiles(z, x0, y0, x1, y1).into_iter().map(move |(x, y)| Job::Rivers(z, x, y))
}

fn tiles(z: u8, x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<(u32, u32)> {
    let (a, b) = (crate::data::tile_at(x0.min(x1), y0.max(y1), z), crate::data::tile_at(x0.max(x1), y0.min(y1), z));
    let top = (1i64 << z) - 1;
    (a.1.max(0)..=b.1.min(top)).flat_map(|y| (a.0.max(0)..=b.0.min(top)).map(move |x| (x as u32, y as u32))).collect()
}

// ---------- 矢量瓦片（protobuf） ----------

fn varint(b: &[u8], p: &mut usize) -> Option<u64> {
    let (mut r, mut s) = (0u64, 0);
    loop {
        let c = *b.get(*p)?;
        *p += 1;
        r |= ((c & 127) as u64) << s;
        if c < 128 {
            return Some(r);
        }
        s += 7;
        if s > 63 {
            return None;
        }
    }
}

enum Field<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

/// 把一条消息拆成 (字段号, 内容)。
fn fields(b: &[u8]) -> Option<Vec<(u64, Field<'_>)>> {
    let (mut p, mut out) = (0, Vec::new());
    while p < b.len() {
        let k = varint(b, &mut p)?;
        let n = match k & 7 {
            0 => {
                out.push((k >> 3, Field::Int(varint(b, &mut p)?)));
                continue;
            }
            1 => 8,
            2 => varint(b, &mut p)? as usize,
            5 => 4,
            _ => return None,
        };
        out.push((k >> 3, Field::Bytes(b.get(p..p.checked_add(n)?)?)));
        p += n;
    }
    Some(out)
}

fn packed(b: &[u8]) -> Option<Vec<u32>> {
    let (mut p, mut out) = (0, Vec::new());
    while p < b.len() {
        out.push(varint(b, &mut p)? as u32);
    }
    Some(out)
}

fn parse(b: &[u8], z: u8, tx: u32, ty: u32) -> Option<Vec<Line>> {
    let mut out = Vec::new();
    for (f, v) in fields(b)? {
        let (3, Field::Bytes(layer)) = (f, v) else { continue };
        let layer = fields(layer)?;
        if !layer.iter().any(|f| matches!(f, (1, Field::Bytes(b"waterway")))) {
            continue;
        }
        let (mut keys, mut vals, mut extent) = (Vec::new(), Vec::new(), 4096.0);
        for (f, v) in &layer {
            match (f, v) {
                (3, Field::Bytes(k)) => keys.push(*k),
                (4, Field::Bytes(v)) => vals.push(fields(v)?.into_iter().next().map(|f| f.1)),
                (5, Field::Int(n)) => extent = *n as f64,
                _ => {}
            }
        }
        for (f, v) in &layer {
            let (2, Field::Bytes(feature)) = (f, v) else { continue };
            let (mut kind, mut skip, mut geom) = (None, false, Vec::new());
            for (f, v) in fields(feature)? {
                match (f, v) {
                    (2, Field::Bytes(t)) => {
                        for kv in packed(t)?.chunks_exact(2) {
                            match (*keys.get(kv[0] as usize)?, vals.get(kv[1] as usize)?) {
                                (b"class", Some(Field::Bytes(c))) => {
                                    kind = match *c {
                                        b"river" => Some(Kind::River),
                                        b"canal" => Some(Kind::Canal),
                                        b"stream" => Some(Kind::Stream),
                                        _ => None, // 水沟、排水渠不要
                                    }
                                }
                                (b"brunnel", Some(Field::Bytes(b"tunnel"))) => skip = true,
                                (b"intermittent", Some(Field::Int(n))) => skip |= *n != 0, // 一年里常干着的
                                _ => {}
                            }
                        }
                    }
                    (4, Field::Bytes(g)) => geom = packed(g)?,
                    _ => {}
                }
            }
            let Some(kind) = kind.filter(|_| !skip) else { continue };
            let world = 2.0 * HALF / (1u64 << z) as f64;
            let (mut i, mut x, mut y) = (0, 0i32, 0i32);
            while i < geom.len() {
                let (op, n) = (geom[i] & 7, (geom[i] >> 3) as usize);
                i += 1;
                if op == 7 {
                    continue;
                }
                for _ in 0..n {
                    let zig = |v: u32| (v >> 1) as i32 ^ -((v & 1) as i32);
                    (x, y) = (x.wrapping_add(zig(*geom.get(i)?)), y.wrapping_add(zig(*geom.get(i + 1)?)));
                    i += 2;
                    if op == 1 || out.is_empty() {
                        out.push(Line { kind, pts: Vec::new() });
                    }
                    let p = ((tx as f64 + x as f64 / extent) * world - HALF, HALF - (ty as f64 + y as f64 / extent) * world);
                    out.last_mut()?.pts.push(p);
                }
            }
        }
    }
    out.retain(|l| l.pts.len() > 1);
    Some(out)
}
