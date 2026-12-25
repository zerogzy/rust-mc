//! 各种数据的读取：陆地高程（Mapterhorn）、海底高程（AWS Terrain Tiles）、地表图（ESA WorldCover）、柯本气候。

use crate::net::{Cache, Job, Look, Recent, cache_dir, fetch};
use crate::tiff::{Ifd, decode_tile, parse_tiff};
use std::cell::RefCell;
use std::sync::{Arc, LazyLock};

/// 墨卡托用的地球半径（米）。
pub const R: f64 = 6378137.0;
/// 墨卡托平面的半边长（米）。
pub const HALF: f64 = std::f64::consts::PI * R;

/// 后台下载线程做一件活。
pub fn load(job: Job) {
    match job {
        Job::Land(z, x, y) => drop(land_tile(z, x, y, true)),
        Job::Sea(z, x, y) => drop(sea_tile(z, x, y, true)),
        Job::Header(a, b) => drop(wc_header(a, b, true)),
        Job::Cover(a, b, l, t) => drop(wc_tile(a, b, l, t, true)),
        Job::Rivers(z, x, y) => drop(crate::rivers::lines(z, x, y, true)),
    }
}

// ---------- 高程 ----------
// 高度用 0.5 米一个单位的 i16 存。

pub const LAND_SIZE: u32 = 512;
/// 全球都有的最细一级（每像素约 19 米，赤道上）。
pub const LAND_MAX: u8 = 12;
const SEA_SIZE: u32 = 256;
/// 海底数据最细就到这一级（每像素约 150 米）。
pub const SEA_MAX: u8 = 10;

type Key = (u8, u32, u32);
static LAND: LazyLock<Cache<Key, Vec<i16>>> = LazyLock::new(|| Cache::new(256));
static SEA: LazyLock<Cache<Key, Vec<i16>>> = LazyLock::new(|| Cache::new(128));

thread_local! {
    static RECENT_LAND: RefCell<Recent<Key, Vec<i16>>> = const { RefCell::new(Recent::new()) };
    static RECENT_SEA: RefCell<Recent<Key, Vec<i16>>> = const { RefCell::new(Recent::new()) };
    static RECENT_REL: RefCell<Recent<(u32, u32), Vec<(f32, f32)>>> = const { RefCell::new(Recent::new()) };
    static RECENT_WC: RefCell<Recent<(i32, i32, u8, u32), Vec<u8>>> = const { RefCell::new(Recent::new()) };
    static RECENT_KOP: RefCell<Recent<u32, Vec<u8>>> = const { RefCell::new(Recent::new()) };
}

/// Terrarium 编码的像素 → 半米。
fn units(p: &[u8]) -> i16 {
    ((p[0] as f64 * 256.0 + p[1] as f64 + p[2] as f64 / 256.0 - 32768.0) * 2.0).round().clamp(-24000.0, 18000.0) as i16
}

fn land_tile(z: u8, x: u32, y: u32, net: bool) -> Look<Arc<Vec<i16>>> {
    let k = (z, x, y);
    if let Some(t) = RECENT_LAND.with(|r| r.borrow_mut().find(k)) {
        return Look::Have(t);
    }
    // 先在外面把文件下到硬盘：下载时不能占着缓存的锁，不然生成线程会跟着等网络
    let path = cache_dir().join("mapterhorn").join(format!("{z}/{x}/{y}.webp"));
    let url = format!("https://tiles.mapterhorn.com/{z}/{x}/{y}.webp");
    if net && fetch(&url, None, &path, true).is_err() {
        return Look::NotReady;
    }
    let got = LAND.get(&k, || {
        let Some(b) = fetch(&url, None, &path, false)? else { return Ok(None) };
        let img = (|| {
            let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(&b[..])).ok()?;
            let ch = if d.has_alpha() { 4 } else { 3 };
            let mut px = vec![0; d.output_buffer_size()?];
            (d.dimensions() == (LAND_SIZE, LAND_SIZE)).then_some(())?;
            d.read_image(&mut px).ok()?;
            Some(px.chunks_exact(ch).map(units).collect::<Vec<_>>())
        })();
        broken(img, &path)
    });
    if let Look::Have(t) = &got {
        RECENT_LAND.with(|r| r.borrow_mut().put(k, t.clone()));
    }
    got
}

/// 解不开的缓存文件删掉，下次重新下。
pub fn broken<T>(v: Option<T>, path: &std::path::Path) -> Result<Option<T>, ()> {
    if v.is_none() {
        let _ = std::fs::remove_file(path);
    }
    v.map(Some).ok_or(())
}

fn sea_tile(z: u8, x: u32, y: u32, net: bool) -> Look<Arc<Vec<i16>>> {
    let k = (z, x, y);
    if let Some(t) = RECENT_SEA.with(|r| r.borrow_mut().find(k)) {
        return Look::Have(t);
    }
    let path = cache_dir().join("terrarium").join(format!("{z}/{x}/{y}.png"));
    let url = format!("https://s3.amazonaws.com/elevation-tiles-prod/terrarium/{z}/{x}/{y}.png");
    if net && fetch(&url, None, &path, true).is_err() {
        return Look::NotReady;
    }
    let got = SEA.get(&k, || {
        let Some(b) = fetch(&url, None, &path, false)? else { return Ok(None) };
        let img = (|| {
            let mut d = png::Decoder::new(&b[..]);
            d.set_transformations(png::Transformations::EXPAND);
            let mut r = d.read_info().ok()?;
            let mut px = vec![0; r.output_buffer_size()];
            let i = r.next_frame(&mut px).ok()?;
            (i.width == SEA_SIZE && i.height == SEA_SIZE && i.color_type.samples() >= 3).then_some(())?;
            Some(px.chunks_exact(i.color_type.samples()).map(units).collect::<Vec<_>>())
        })();
        broken(img, &path)
    });
    if let Look::Have(t) = &got {
        RECENT_SEA.with(|r| r.borrow_mut().put(k, t.clone()));
    }
    got
}

/// 墨卡托坐标（米）在某一级像素网格上的位置：左上像素和小数。
fn grid(mx: f64, my: f64, size: u32, z: u8) -> (i64, i64, f32, f32, i64) {
    let n = (size as u64) << z;
    let gx = (mx + HALF) / (2.0 * HALF) * n as f64 - 0.5;
    let gy = (HALF - my) / (2.0 * HALF) * n as f64 - 0.5;
    let (x0, y0) = (gx.floor(), gy.floor());
    (x0 as i64, y0 as i64, (gx - x0) as f32, (gy - y0) as f32, n as i64)
}

/// 双线性插值。tile 按 (z, 瓦片 x, 瓦片 y) 给一整块。`Ok(None)` = 没有数据。
fn bilinear(mx: f64, my: f64, size: u32, z: u8, tile: impl Fn(u8, u32, u32) -> Look<Arc<Vec<i16>>>) -> Result<Option<f32>, ()> {
    let (x0, y0, fx, fy, n) = grid(mx, my, size, z);
    let (s, sh) = (size as i64, size.trailing_zeros());
    let mut c = [0f32; 4];
    let at = |t: &[i16], x: i64, y: i64| t[((y & (s - 1)) * s + (x & (s - 1))) as usize] as f32 * 0.5;
    // 四个角在同一块里就只查一次
    if x0 >= 0 && y0 >= 0 && x0 + 1 < n && y0 + 1 < n && x0 & (s - 1) != s - 1 && y0 & (s - 1) != s - 1 {
        match tile(z, (x0 >> sh) as u32, (y0 >> sh) as u32) {
            Look::Have(t) => c = [at(&t, x0, y0), at(&t, x0 + 1, y0), at(&t, x0, y0 + 1), at(&t, x0 + 1, y0 + 1)],
            Look::Absent => return Ok(None),
            Look::NotReady => return Err(()),
        }
    } else {
        for (k, (dx, dy)) in [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().enumerate() {
            let (x, y) = ((x0 + dx).clamp(0, n - 1), (y0 + dy).clamp(0, n - 1));
            match tile(z, (x >> sh) as u32, (y >> sh) as u32) {
                Look::Have(t) => c[k] = at(&t, x, y),
                Look::Absent => c[k] = 0.0, // 隔壁整块都是海
                Look::NotReady => return Err(()),
            }
        }
    }
    let a = c[0] + (c[1] - c[0]) * fx;
    let b = c[2] + (c[3] - c[2]) * fx;
    Ok(Some(a + (b - a) * fy))
}

/// 陆地海拔（米），z = 哪一级。`Ok(None)` = 这里整块都是海。
pub fn land(mx: f64, my: f64, z: u8) -> Result<Option<f32>, ()> {
    bilinear(mx, my, LAND_SIZE, z, |z, x, y| land_tile(z, x, y, false))
}

/// 陆地海拔，用三次 B 样条（很顺，没有折角；给平原用）。四次双线性取样拼出来。
pub fn land_smooth(mx: f64, my: f64, z: u8) -> Result<f32, ()> {
    let px = 2.0 * HALF / ((LAND_SIZE as u64) << z) as f64;
    let split = |m: f64| {
        let g = m / px - 0.5;
        let f = g - g.floor();
        let (w0, w1) = ((1.0 - f).powi(3) / 6.0, (3.0 * f * f * f - 6.0 * f * f + 4.0) / 6.0);
        let w3 = f * f * f / 6.0;
        let w2 = 1.0 - w0 - w1 - w3;
        let (a, b) = (w0 + w1, w2 + w3);
        ((g.floor() - 1.0 + w1 / a + 0.5) * px, a as f32, (g.floor() + 1.0 + w3 / b + 0.5) * px, b as f32)
    };
    let (x0, ax, x1, bx) = split(mx);
    let (y0, ay, y1, by) = split(my);
    let at = |x: f64, y: f64| Ok::<f32, ()>(land(x, y, z)?.unwrap_or(0.0));
    Ok((at(x0, y0)? * ax + at(x1, y0)? * bx) * ay + (at(x0, y1)? * ax + at(x1, y1)? * bx) * by)
}

/// 海底深度（米，负数）。
pub fn sea(mx: f64, my: f64, z: u8) -> Result<f32, ()> {
    let tile = |z, x, y| {
        let t = sea_tile(z, x, y, false);
        if let Look::NotReady = t {
            crate::net::request([Job::Sea(z, x, y)]); // 内陆用不到，所以用到时才下
        }
        t
    };
    Ok(bilinear(mx, my, SEA_SIZE, z, tile)?.unwrap_or(0.0))
}

/// 这一点在某一级落在哪块瓦片的哪个像素附近（给下载用）。
pub fn tile_at(mx: f64, my: f64, z: u8) -> (i64, i64) {
    let n = (1u64 << z) as f64;
    (((mx + HALF) / (2.0 * HALF) * n).floor() as i64, ((HALF - my) / (2.0 * HALF) * n).floor() as i64)
}

/// 判断平原用的级别：一个像素约 300 米，3×3 个像素 ≈ 1 公里，再大范围看 11×11（约 3 公里）有没有山。
pub const RELIEF_ZOOM: u8 = 8;
static RELIEF: LazyLock<Cache<(u32, u32), Vec<(f32, f32)>>> = LazyLock::new(|| Cache::new(64));

/// 每个像素的 (周围 3×3 的高低差, 周围 11×11 里最大的高低差)，米，都抹匀过。整块瓦片算一次存起来。
fn relief_tile(x: u32, y: u32) -> Look<Arc<Vec<(f32, f32)>>> {
    if let Some(t) = RECENT_REL.with(|r| r.borrow_mut().find((x, y))) {
        return Look::Have(t);
    }
    let got = RELIEF.get(&(x, y), || {
        const S: usize = LAND_SIZE as usize;
        const E: usize = 10; // 四周多读几个像素
        const W: usize = S + 2 * E;
        let n = (LAND_SIZE as i64) << RELIEF_ZOOM;
        let mut h = vec![0f32; W * W];
        for j in 0..W {
            for i in 0..W {
                let px = (x as i64 * S as i64 + i as i64 - E as i64).clamp(0, n - 1);
                let py = (y as i64 * S as i64 + j as i64 - E as i64).clamp(0, n - 1);
                h[j * W + i] = match land_tile(RELIEF_ZOOM, (px >> 9) as u32, (py >> 9) as u32, false) {
                    Look::Have(t) => (t[((py & 511) * 512 + (px & 511)) as usize] as f32 * 0.5).max(0.0),
                    Look::Absent => 0.0,
                    Look::NotReady => return Err(()),
                };
            }
        }
        // 横着一遍、竖着一遍
        let each = |v: &[f32], r: usize, f: &dyn Fn(&[f32]) -> f32| {
            let mut v = v.to_vec();
            let mut line = [0f32; W];
            for (step, row) in [(1, W), (W, 1)] {
                for a in 0..W {
                    (0..W).for_each(|b| line[b] = v[a * row + b * step]);
                    (r..W - r).for_each(|b| v[a * row + b * step] = f(&line[b - r..=b + r]));
                }
            }
            v
        };
        let hi = each(&h, 1, &|w| w.iter().copied().fold(f32::MIN, f32::max));
        let lo = each(&h, 1, &|w| w.iter().copied().fold(f32::MAX, f32::min));
        let diff: Vec<f32> = hi.iter().zip(&lo).map(|(a, b)| a - b).collect();
        // 抹一抹，不然平原的边是方的
        let near = each(&diff, 2, &|w| (w[0] + 4.0 * w[1] + 6.0 * w[2] + 4.0 * w[3] + w[4]) / 16.0);
        let wide = each(&diff, 5, &|w| w.iter().copied().fold(f32::MIN, f32::max));
        let wide = each(&wide, 3, &|w| w.iter().sum::<f32>() / 7.0);
        Ok(Some((0..S * S).map(|k| (k / S + E) * W + k % S + E).map(|k| (near[k], wide[k])).collect()))
    });
    if let Look::Have(t) = &got {
        RECENT_REL.with(|r| r.borrow_mut().put((x, y), t.clone()));
    }
    got
}

/// 周围约 1 公里、约 3 公里的高低差（米），像素之间插值，不然平原边界会是一个个方块。
pub fn relief(mx: f64, my: f64) -> Result<(f32, f32), ()> {
    let (x0, y0, fx, fy, n) = grid(mx, my, LAND_SIZE, RELIEF_ZOOM);
    let px = |x: i64, y: i64| {
        let (x, y) = (x.clamp(0, n - 1), y.clamp(0, n - 1));
        match relief_tile((x >> 9) as u32, (y >> 9) as u32) {
            Look::Have(t) => Ok(t[((y & 511) * 512 + (x & 511)) as usize]),
            Look::Absent => Ok((0.0, 0.0)),
            Look::NotReady => Err(()),
        }
    };
    let (a, b, c, d) = (px(x0, y0)?, px(x0 + 1, y0)?, px(x0, y0 + 1)?, px(x0 + 1, y0 + 1)?);
    let mix = |a: f32, b: f32, c: f32, d: f32| {
        let (p, q) = (a + (b - a) * fx, c + (d - c) * fx);
        p + (q - p) * fy
    };
    Ok((mix(a.0, b.0, c.0, d.0), mix(a.1, b.1, c.1, d.1)))
}

// ---------- 地表图：ESA WorldCover（3°×3° 一个 COG，7 级金字塔，按块取） ----------

/// 每级的边长（像素）。
pub const WC_W: [u32; 7] = [36000, 18000, 9000, 4500, 2250, 1125, 562];
pub const WC_TOP: f64 = 84.0;
pub const WC_BOTTOM: f64 = -60.0;

static WC_HEADERS: LazyLock<Cache<(i32, i32), Vec<Ifd>>> = LazyLock::new(|| Cache::new(1024));
static WC_TILES: LazyLock<Cache<(i32, i32, u8, u32), Vec<u8>>> = LazyLock::new(|| Cache::new(128));

fn wc_name(lat_s: i32, lon_w: i32) -> String {
    format!("{}{:02}{}{:03}", if lat_s < 0 { 'S' } else { 'N' }, lat_s.abs(), if lon_w < 0 { 'W' } else { 'E' }, lon_w.abs())
}

fn wc_url(name: &str) -> String {
    format!("https://esa-worldcover.s3.eu-central-1.amazonaws.com/v200/2021/map/ESA_WorldCover_10m_2021_v200_{name}_Map.tif")
}

pub fn wc_header(lat_s: i32, lon_w: i32, net: bool) -> Look<Arc<Vec<Ifd>>> {
    let name = wc_name(lat_s, lon_w);
    let path = cache_dir().join("worldcover").join(format!("{name}.hdr"));
    let range = Some((0, 65535));
    if net && fetch(&wc_url(&name), range, &path, true).is_err() {
        return Look::NotReady;
    }
    WC_HEADERS.get(&(lat_s, lon_w), || {
        let Some(head) = fetch("", range, &path, false)? else { return Ok(None) };
        broken(parse_tiff(&head).filter(|v| v.len() >= WC_W.len()), &path)
    })
}

fn wc_tile(lat_s: i32, lon_w: i32, level: u8, tile: u32, net: bool) -> Look<Arc<Vec<u8>>> {
    let key = (lat_s, lon_w, level, tile);
    if let Some(t) = RECENT_WC.with(|r| r.borrow_mut().find(key)) {
        return Look::Have(t);
    }
    let hdr = match wc_header(lat_s, lon_w, net) {
        Look::Have(h) => h,
        Look::Absent => return Look::Absent,
        Look::NotReady => return Look::NotReady,
    };
    let ifd = &hdr[level as usize];
    let (Some(&off), Some(&cnt)) = (ifd.offsets.get(tile as usize), ifd.counts.get(tile as usize)) else { return Look::Absent };
    let name = wc_name(lat_s, lon_w);
    let path = cache_dir().join("worldcover").join(&name).join(format!("L{level}_{tile}.bin"));
    let range = Some((off, off + cnt.max(1) - 1));
    if net && cnt > 0 && fetch(&wc_url(&name), range, &path, true).is_err() {
        return Look::NotReady;
    }
    let got = WC_TILES.get(&key, || {
        if cnt == 0 {
            return Ok(Some(vec![0; (ifd.tile_w * ifd.tile_h) as usize]));
        }
        let Some(b) = fetch("", range, &path, false)? else { return Ok(None) };
        broken(decode_tile(ifd, &b), &path)
    });
    if let Look::Have(t) = &got {
        RECENT_WC.with(|r| r.borrow_mut().put(key, t.clone()));
    }
    got
}

/// 全球像素网格（从北纬 84°、西经 180° 起算）上的像素在哪个文件的哪一块。
pub fn wc_locate(level: u8, gx: i64, gy: i64) -> Option<(i32, i32, u32)> {
    let w = WC_W[level as usize] as i64;
    if !(0..48 * w).contains(&gy) || !(0..120 * w).contains(&gx) {
        return None;
    }
    let (px, py) = ((gx % w) as u32, (gy % w) as u32);
    let tile = (py / 1024) * (w as u32).div_ceil(1024) + px / 1024;
    Some(((WC_TOP as i64 - 3 * (gy / w) - 3) as i32, (-180 + 3 * (gx / w)) as i32, tile))
}

/// 地表图的一个像素。0 = 没有数据（大洋）。
pub fn wc_px(level: u8, gx: i64, gy: i64) -> Result<u8, ()> {
    let Some((lat, lon, tile)) = wc_locate(level, gx, gy) else { return Ok(0) };
    let w = WC_W[level as usize] as i64;
    match wc_tile(lat, lon, level, tile, false) {
        Look::Have(t) => Ok(t[(((gy % w) % 1024) * 1024 + (gx % w) % 1024) as usize]),
        Look::Absent => Ok(0),
        Look::NotReady => Err(()),
    }
}

pub fn wc_level(meters_per_sample: f64) -> u8 {
    let pixel = 3.0 / 36000.0 * 111_319.49;
    ((meters_per_sample / pixel).max(1.0).log2().floor() as i64).clamp(0, 6) as u8
}

// ---------- 柯本气候（随程序带的 1 公里图） ----------

pub const KOPPEN: [&str; 31] = [
    "", "Af", "Am", "Aw", "BWh", "BWk", "BSh", "BSk", "Csa", "Csb", "Csc", "Cwa", "Cwb", "Cwc", "Cfa", "Cfb", "Cfc", "Dsa", "Dsb", "Dsc", "Dsd", "Dwa", "Dwb", "Dwc",
    "Dwd", "Dfa", "Dfb", "Dfc", "Dfd", "ET", "EF",
];
pub const KOPPEN_PIX: f64 = 1.0 / 120.0;

static KOPPEN_FILE: &[u8] = include_bytes!("../data/koppen_geiger_0p00833333.tif");
static KOPPEN_IFD: LazyLock<Option<Ifd>> = LazyLock::new(|| parse_tiff(KOPPEN_FILE).and_then(|v| v.into_iter().next()));
static KOPPEN_TILES: LazyLock<Cache<u32, Vec<u8>>> = LazyLock::new(|| Cache::new(512));

pub fn koppen_px(gx: i64, gy: i64) -> u8 {
    let Some(ifd) = KOPPEN_IFD.as_ref() else { return 0 };
    if !(0..ifd.width as i64).contains(&gx) || !(0..ifd.height as i64).contains(&gy) {
        return 0;
    }
    let (gx, gy) = (gx as u32, gy as u32);
    let tile = (gy / ifd.tile_h) * ifd.tiles_across() + gx / ifd.tile_w;
    let t = RECENT_KOP.with(|r| r.borrow_mut().find(tile)).or_else(|| {
        let (off, cnt) = (ifd.offsets[tile as usize] as usize, ifd.counts[tile as usize] as usize);
        match KOPPEN_TILES.get(&tile, || Ok(KOPPEN_FILE.get(off..off + cnt).and_then(|d| decode_tile(ifd, d)))) {
            Look::Have(t) => {
                RECENT_KOP.with(|r| r.borrow_mut().put(tile, t.clone()));
                Some(t)
            }
            _ => None,
        }
    });
    let v = t.map_or(0, |t| t[((gy % ifd.tile_h) * ifd.tile_w + gx % ifd.tile_w) as usize]);
    if (v as usize) < KOPPEN.len() { v } else { 0 }
}
