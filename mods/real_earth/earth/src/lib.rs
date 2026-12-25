//! 真实地球：卫星高程、地表图、气候图 → 每一格多高、表面是什么。
//!
//! - 墨卡托投影，选的地点放在方块坐标 0,0；水平比例按那里的纬度修正过，所以出生点附近 1 格就是 `scale` 米。
//! - 陆地高度 = 海拔 ÷ 比例。海底 200 米以内按真实比例，更深的逐渐压缩，免得穿出世界底。
//! - 河、湖、海的形状和水面高度见 `water`；岸边的地会让到比水面高，水不会悬空也不会漏。
//! - 数据没下到就说“还没有”（并记一笔下载），绝不拿假地形顶上。

mod data;
pub mod net;
mod rivers;
mod tiff;
mod water;

pub use data::KOPPEN;
use data::*;
use net::Job;

/// 海平面：最上面一层水的 y 是 62，陆地从 63 起。
pub const SEA: f32 = 63.0;
/// 地面最低、最高能到哪（世界 0..2048，上下留点余地）。
const FLOOR: f32 = 5.0;
const CEIL: f32 = 2030.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub lat: f64,
    pub lon: f64,
    /// 一格是多少米。
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Grass,
    Sand,
    Gravel,
    Stone,
    Snow,
    Dirt,
    Clay,
    Mud,
}

/// 一格地面。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    /// 最上面那层实心方块的 y。
    pub top: i32,
    pub surface: Surface,
    /// 最上面一层水的 y；没有水 = −1。
    pub water: i32,
    /// 这水是海。
    pub sea: bool,
    /// 卫星地表图的类别（ESA WorldCover：10 树 20 灌木 30 草 40 庄稼 50 房子 60 裸地 70 雪 80 水 90 湿地 95 红树林 100 苔藓），0 = 没有。
    pub cover: u8,
}

impl Cell {
    pub fn wet(&self) -> bool {
        self.water > self.top
    }
}

/// 周围约 1 公里内高低差（米）小于这个就当平原压平，到两倍渐变回原样。
const PLAIN: f32 = 30.0;
/// 高低差小于这个算矮丘，表面抹顺，一半以下完全抹。
const LOW_HILLS: f32 = 150.0;
/// 压平时“周围的平均高度”用的级别：一个像素约 2.4 公里。
const REGIONAL_ZOOM: u8 = 5;
/// 平原边上、附近有山的地方：约 600 米。
const LOCAL_ZOOM: u8 = 7;

pub struct Earth {
    pub p: Params,
    ox: f64,
    oy: f64,
    /// 一格是多少墨卡托米。
    k: f64,
    water: net::Cache<(u8, i32, i32), water::Tile>,
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn hash(x: i64, z: i64, salt: u64) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ salt;
    h = (h ^ (h >> 33)).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h = (h ^ (h >> 33)).wrapping_mul(0xC4CE_B9FE_1A85_EC53);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// 值噪声，−1..1。
fn noise(x: f64, z: f64, salt: u64) -> f32 {
    let (x0, z0) = (x.floor(), z.floor());
    let (fx, fz) = (smooth((x - x0) as f32), smooth((z - z0) as f32));
    let h = |a: i64, b: i64| hash(x0 as i64 + a, z0 as i64 + b, salt);
    let a = h(0, 0) + (h(1, 0) - h(0, 0)) * fx;
    let b = h(0, 1) + (h(1, 1) - h(0, 1)) * fx;
    (a + (b - a) * fz) * 2.0 - 1.0
}

struct Ground {
    /// 地面高度（格，连续值）。
    y: f32,
    /// 附近的水（离岸多远、水面多高）。
    water: Option<water::Sample>,
}

impl Ground {
    fn wet(&self) -> bool {
        self.water.is_some_and(|w| w.d > 0.0)
    }
}

/// 一次取样要用到的几块水面。
struct Waters {
    px: f64,
    tx: i32,
    tz: i32,
    w: i32,
    tiles: Vec<Option<std::sync::Arc<water::Tile>>>,
}

impl Waters {
    fn at(&self, x: f64, z: f64) -> Option<water::Sample> {
        let t = self.px * water::CORE as f64;
        let (tx, tz) = ((x / t).floor(), (z / t).floor());
        let i = (tz as i32 - self.tz) * self.w + tx as i32 - self.tx;
        self.tiles[i as usize].as_ref()?.at((x - tx * t) / self.px, (z - tz * t) / self.px)
    }
}

impl Earth {
    pub fn new(p: Params) -> Self {
        let lat = p.lat.clamp(-85.0, 85.0).to_radians();
        Self { p, ox: p.lon.to_radians() * R, oy: R * (std::f64::consts::FRAC_PI_4 + lat / 2.0).tan().ln(), k: p.scale.max(0.5) / lat.cos(), water: net::Cache::new(256) }
    }

    fn merc(&self, x: f64, z: f64) -> (f64, f64) {
        (self.ox + x * self.k, self.oy - z * self.k)
    }

    /// (经度, 纬度)
    pub fn lonlat(&self, x: f64, z: f64) -> (f64, f64) {
        let (mx, my) = self.merc(x, z);
        ((mx / R).to_degrees(), (my / R).sinh().atan().to_degrees())
    }

    fn inside(&self, (mx, my): (f64, f64)) -> bool {
        mx.abs() < HALF && my.abs() < HALF
    }

    fn zoom(&self, res: f64) -> u8 {
        zoom_for(res.max(1.0) * self.k)
    }

    /// 用哪一级地表图。只看格子大小、不看当地纬度：下载的和取样的必须选到同一级。
    fn cover_level(&self, res: f64) -> u8 {
        wc_level(res.max(1.0) * self.p.scale)
    }

    /// 海拔（米）→ 高度（格）。
    fn land_y(&self, elev: f32) -> f32 {
        (SEA + elev / self.p.scale as f32).clamp(FLOOR, CEIL)
    }

    fn sea_y(&self, depth: f32) -> f32 {
        const SHELF: f32 = 200.0;
        let room = SEA - 1.0 - FLOOR;
        let shelf = (SHELF / self.p.scale as f32).min(room * 0.6);
        let d = depth.max(0.5);
        let down = if d <= SHELF { d / SHELF * shelf } else { shelf + (room - shelf) * (1.0 - (-(d - SHELF) / 1500.0).exp()) };
        (SEA - 1.0 - down).min(SEA - 1.5)
    }

    /// 一个点的海拔（米，平原已经压平）和周围 1 公里的高低差。None = 这里整块都是海。
    fn elevation(&self, mx: f64, my: f64, zoom: u8) -> Result<Option<(f32, f32)>, ()> {
        let Some(full) = land(mx, my, zoom)? else { return Ok(None) };
        let (rough, wide) = relief(mx, my)?;
        // 平原：用粗一点的高程，抹掉村子、树林这类小凸起
        let w = 1.0 - smooth(((rough - PLAIN) / PLAIN).clamp(0.0, 1.0));
        let mut elev = full;
        // 矮丘：去掉树和房子留下的小坑小包，只留山形
        let low = smooth(((LOW_HILLS - rough) / (LOW_HILLS / 2.0)).clamp(0.0, 1.0));
        if low > 0.0 && w < 1.0 {
            elev += (land_smooth(mx, my, zoom.saturating_sub(2).min(LAND_MAX - 2))? - elev) * low;
        }
        let full = elev;
        if w > 0.0 {
            let mut flat = land_smooth(mx, my, REGIONAL_ZOOM.min(zoom))?;
            // 附近有山：大范围的平均会被山带高，改用小一点的范围
            let hills = smooth(((wide - PLAIN) / PLAIN).clamp(0.0, 1.0));
            if hills > 0.0 {
                flat += (land_smooth(mx, my, LOCAL_ZOOM.min(zoom))? - flat) * hills;
            }
            elev = full + (flat - full) * w;
        }
        Ok(Some((elev, rough)))
    }

    /// 一个点的地面。`res` = 这个采样代表多少格（越大用越粗的数据）。
    fn ground(&self, waters: &Waters, x: f64, z: f64, res: f64) -> Result<Ground, ()> {
        let (mx, my) = self.merc(x, z);
        if !self.inside((mx, my)) {
            return Ok(Ground { y: self.sea_y(5000.0), water: Some(water::Sample { d: 1e3, level: SEA - 1.0, sea: true }) });
        }
        let zoom = self.zoom(res);
        let near = waters.at(x, z);
        if let Some(w) = near.filter(|w| w.d > 0.0) {
            // 水底：越往中间越深，河湖最深三十多格
            let d = w.d;
            let mut depth = 1.5 + 0.7 * d.min(22.0) + 0.35 * (d - 22.0).clamp(0.0, 60.0);
            if w.sea {
                depth = 1.2 + 0.3 * d.min(24.0) + 0.1 * (d - 24.0).clamp(0.0, 60.0);
                let zs = zoom.saturating_add(1).min(SEA_MAX);
                let real = SEA - 1.0 - self.sea_y(-sea(mx, my, zs)?);
                depth = (depth * 0.6).max(real.min(1.0 + 0.25 * d + 0.01 * d * d));
            }
            let rough = (noise(x / 23.0, z / 23.0, 31) * 0.7 + noise(x / 9.0, z / 9.0, 32) * 0.3) * (depth - 1.2).clamp(0.0, 2.5);
            return Ok(Ground { y: (w.level - (depth + rough).max(1.05)).max(FLOOR - 4.0), water: near });
        }
        let (elev, rough) = self.elevation(mx, my, zoom)?.unwrap_or((0.0, 0.0));
        // 高程约 6 格才有一个点，中间的小起伏自己补；越陡的地方越多，平原没有
        let amp = ((rough - PLAIN * 2.0) / 220.0).clamp(0.0, 1.0);
        let mut bump = 0.0;
        if amp > 0.0 {
            for (wave, a, salt) in [(46.0, 2.2, 1u64), (19.0, 1.2, 2), (8.0, 0.6, 3)] {
                if res * 2.0 <= wave {
                    bump += noise(x / wave, z / wave, salt) * a;
                }
            }
        }
        let mut y = (self.land_y(elev) + bump * amp).max(if elev >= 0.0 { SEA } else { FLOOR });
        if let Some(w) = near {
            // 岸：贴着水的地方刚好高出水面，往外越来越不管。太高的往下削成坡，太低的垫成堤
            let d = -w.d;
            let bank = w.level + 1.0;
            let t = (d - 3.0).max(0.0);
            // 三次方那项：离远了很快就完全放开
            let far = (d - 14.0).max(0.0).powi(3) * 0.02;
            y = y.min(bank + 0.3 * d + 0.06 * d * d + far).max(bank - 0.15 * t - 0.03 * t * t - far);
        }
        Ok(Ground { y, water: near })
    }

    /// 地表类别；不在地表图范围里（南极）是 None。
    fn cover(&self, x: f64, z: f64, res: f64) -> Result<Option<u8>, ()> {
        let (lon, lat) = self.lonlat(x, z);
        if !(WC_BOTTOM..WC_TOP).contains(&lat) {
            return Ok(None);
        }
        let level = self.cover_level(res);
        let w = WC_W[level as usize] as f64;
        // 像素边界上抖一下，免得是一格格的锯齿
        let (jx, jz) = if level == 0 { (hash(x as i64, z as i64, 11) as f64 - 0.5, hash(x as i64, z as i64, 12) as f64 - 0.5) } else { (0.0, 0.0) };
        let gx = ((lon + 180.0) / 3.0 * w + jx).floor() as i64;
        let gy = ((WC_TOP - lat) / 3.0 * w + jz).floor() as i64;
        wc_px(level, gx, gy).map(Some)
    }

    /// 柯本气候代号。
    pub fn climate(&self, x: f64, z: f64) -> &'static str {
        KOPPEN[self.climate_index(x, z) as usize]
    }

    /// 同上，KOPPEN 里的序号（0 = 海上）。
    pub fn climate_index(&self, x: f64, z: f64) -> u8 {
        // 把坐标扭一扭，气候带边缘不会是方格
        let wave = 12000.0 / self.p.scale;
        let amp = 1500.0 / self.p.scale;
        let wx = x + (noise(x / wave, z / wave, 21) * amp as f32) as f64;
        let wz = z + (noise(x / wave, z / wave, 22) * amp as f32) as f64;
        let (lon, lat) = self.lonlat(wx, wz);
        koppen_px(((lon + 180.0) / KOPPEN_PIX).floor() as i64, ((90.0 - lat) / KOPPEN_PIX).floor() as i64)
    }

    /// 柯本气候代号；海上没有记录，按纬度给一个。
    pub fn climate_or_sea(&self, x: f64, z: f64) -> &'static str {
        match self.climate(x, z) {
            "" => match self.lonlat(x, z).1.abs() {
                v if v < 23.5 => "Af",
                v if v < 35.0 => "Cfa",
                v if v < 50.0 => "Cfb",
                v if v < 60.0 => "Cfc",
                v if v < 72.0 => "ET",
                _ => "EF",
            },
            c => c,
        }
    }

    /// slope = 每走一格升多少格。
    fn surface(&self, g: &Ground, cover: Option<u8>, x: f64, z: f64, slope: f32) -> Surface {
        let patch = |wave: f64, salt| noise(x / wave, z / wave, salt);
        if let Some(w) = g.water {
            if w.d > 0.0 {
                // 水底
                return if slope > 1.6 {
                    Surface::Stone
                } else if w.sea {
                    if g.y > 38.0 + patch(60.0, 41) * 8.0 { Surface::Sand } else { Surface::Gravel }
                } else {
                    match patch(14.0, 42) + patch(5.0, 43) * 0.35 {
                        v if v > 0.45 => Surface::Clay,
                        v if v > 0.05 => Surface::Sand,
                        v if v > -0.5 => Surface::Gravel,
                        _ => Surface::Dirt,
                    }
                };
            }
            // 沙滩：平缓的海边；冷的地方是砾石
            let edge = -w.d + patch(17.0, 44) * 5.0;
            if w.sea && edge < 12.0 && g.y < w.level + 4.0 && slope < 0.7 && cover != Some(95) {
                return match self.climate_or_sea(x, z) {
                    "ET" | "EF" | "Dfc" | "Dfd" | "Dwc" | "Dwd" | "Cfc" => Surface::Gravel,
                    _ => Surface::Sand,
                };
            }
            // 河滩：一段一段的
            if !w.sea && -w.d < 5.0 && slope < 1.0 && patch(37.0, 45) > 0.2 {
                return if patch(11.0, 46) > 0.0 { Surface::Sand } else { Surface::Gravel };
            }
        }
        match cover {
            None | Some(70) if slope < 2.2 => Surface::Snow,
            _ if slope > 1.25 => Surface::Stone,
            None => Surface::Snow,
            Some(60) => match self.climate(x, z) {
                "BWh" | "BWk" | "BSh" => Surface::Sand,
                _ if slope > 0.6 => Surface::Stone,
                _ => Surface::Gravel,
            },
            Some(95) => Surface::Mud,
            _ => Surface::Grass,
        }
    }

    /// 一片 n×n 的格子，第 (i, j) 格取 (x0 + i·step + step/2, z0 + j·step + step/2) 那一点。
    /// 数据还没下到返回 None，并且已经叫人去下了。
    pub fn cells(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Cell>> {
        let r = self.try_cells(x0, z0, step, n);
        if r.is_err() {
            self.want(x0, z0, step, n);
        }
        r.ok()
    }

    /// 叫人去下 `cells` 同样参数要用的数据。
    pub fn want(&self, x0: i32, z0: i32, step: i32, n: usize) {
        let e = step * (n as i32 + 3) + 3;
        let o = step * 3 + 3;
        let mut want = self.jobs((x0 - o) as f64, (z0 - o) as f64, (x0 + e) as f64, (z0 + e) as f64, step as f64);
        let (g, _, (tx0, tz0), (tx1, tz1)) = self.water_tiles(x0 - o, z0 - o, x0 + e, z0 + e, step);
        for tz in tz0..=tz1 {
            for tx in tx0..=tx1 {
                water::jobs(self, g, tx, tz, &mut want);
            }
        }
        net::request(want);
    }

    /// 一片范围压在哪几块水面上：(级, 像素多大, 左上块, 右下块)。
    fn water_tiles(&self, x0: i32, z0: i32, x1: i32, z1: i32, step: i32) -> (u8, i32, (i32, i32), (i32, i32)) {
        let (g, px) = water::pixel(step);
        let t = |v: i32| v.div_euclid(px * water::CORE as i32);
        (g, px, (t(x0), t(z0)), (t(x1), t(z1)))
    }

    fn waters(&self, x0: i32, z0: i32, x1: i32, z1: i32, step: i32) -> Result<Waters, ()> {
        let (g, px, (tx0, tz0), (tx1, tz1)) = self.water_tiles(x0, z0, x1, z1, step);
        let mut tiles = Vec::new();
        for tz in tz0..=tz1 {
            for tx in tx0..=tx1 {
                tiles.push(match self.water.get(&(g, tx, tz), || water::build(self, g, tx, tz).map(Some)) {
                    net::Look::Have(t) => Some(t),
                    net::Look::Absent => None,
                    net::Look::NotReady => return Err(()),
                });
            }
        }
        Ok(Waters { px: px as f64, tx: tx0, tz: tz0, w: tx1 - tx0 + 1, tiles })
    }

    fn try_cells(&self, x0: i32, z0: i32, step: i32, n: usize) -> Result<Vec<Cell>, ()> {
        // 坡度看前后各 m 个格子（约 30 米），免得被小起伏带偏
        let m = (3 / step).max(1) as usize;
        let w = n + 2 * m;
        let res = step as f64;
        let edge = m as i32 * step;
        let waters = self.waters(x0 - edge, z0 - edge, x0 + (n as i32) * step + edge, z0 + (n as i32) * step + edge, step)?;
        let at = |i: usize, o: i32| o as f64 + (i as f64 - m as f64) * res + if step > 1 { res / 2.0 } else { 0.5 };
        let mut g = Vec::with_capacity(w * w);
        for j in 0..w {
            for i in 0..w {
                g.push(self.ground(&waters, at(i, x0), at(j, z0), res)?);
            }
        }
        let run = (2 * m) as f32 * step as f32;
        let mut out = Vec::with_capacity(n * n);
        for j in m..m + n {
            for i in m..m + n {
                let c = &g[j * w + i];
                let gx = (g[j * w + i + m].y - g[j * w + i - m].y) / run;
                let gz = (g[(j + m) * w + i].y - g[(j - m) * w + i].y) / run;
                let slope = (gx * gx + gz * gz).sqrt();
                let cover = if c.wet() { None } else { self.cover(at(i, x0), at(j, z0), res)? };
                let surface = self.surface(c, cover, at(i, x0), at(j, z0), slope);
                let top = c.y.floor() as i32;
                let water = if c.wet() { c.water.map_or(-1, |w| w.level.floor() as i32) } else { -1 };
                // 挨着水的地不能比水面低（陡坡上的溪流水面落得快，会漏出来）
                let top = if c.wet() {
                    top
                } else {
                    [j * w + i - 1, j * w + i + 1, (j - 1) * w + i, (j + 1) * w + i]
                        .iter()
                        .filter(|&&q| g[q].wet())
                        .filter_map(|&q| g[q].water)
                        .fold(top, |t, s| t.max(s.level.floor() as i32))
                };
                out.push(Cell { top: if water >= 0 { top.min(water - 1) } else { top }, surface, water, sea: water >= 0 && c.water.is_some_and(|w| w.sea), cover: cover.unwrap_or(0) });
            }
        }
        Ok(out)
    }

    /// 地图的远处用：不压平、不算河道，直接读高程和地表图，一块只要几个文件。别的同 `cells`。
    pub fn sketch(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Cell>> {
        let r = self.try_sketch(x0, z0, step, n);
        if r.is_err() {
            let (a, b) = (step as f64, step as f64 * (n as f64 + 1.0));
            let (x0, z0, x1, z1) = (x0 as f64 - a, z0 as f64 - a, x0 as f64 + b, z0 as f64 + b);
            let mut want = Vec::new();
            self.land_jobs(self.zoom(a), 0, x0, z0, x1, z1, &mut want);
            self.cover_jobs(x0, z0, x1, z1, a, &mut want);
            net::request(want);
        }
        r.ok()
    }

    fn try_sketch(&self, x0: i32, z0: i32, step: i32, n: usize) -> Result<Vec<Cell>, ()> {
        let (w, res) = (n + 2, step as f64);
        let at = |i: usize, o: i32| o as f64 + (i as f64 - 0.5) * res;
        let zoom = self.zoom(res);
        let mut g = Vec::with_capacity(w * w);
        for j in 0..w {
            for i in 0..w {
                let (x, z) = (at(i, x0), at(j, z0));
                // 出了世界的边就用边上的，免得最外面一圈是海
                let (mx, my) = self.merc(x, z);
                let (mx, my) = (mx.clamp(1.0 - HALF, HALF - 1.0), my.clamp(1.0 - HALF, HALF - 1.0));
                let lat = self.lonlat(x, z).1;
                let cover = match self.cover(x, z, res)? {
                    // 地表图最北只到 82.75°：再往北的陆地是冰原
                    Some(0) if lat > 82.7 => Some(70),
                    c => c,
                };
                let open = matches!(cover, None | Some(0));
                let h = land(mx, my, zoom)?;
                let deep = |sea: bool, level: f32, y: f32| (Ground { y, water: Some(water::Sample { d: 99.0, level, sea }) }, cover);
                g.push(match h {
                    _ if lat < -84.0 => (Ground { y: self.land_y(h.filter(|h| *h > 50.0).unwrap_or(2000.0)), water: None }, None),
                    // 里海比海面低，海底数据又缺几块：也当湖
                    Some(h) if cover == Some(80) && !(-3.0..=0.5).contains(&h) => deep(false, self.land_y(h) - 1.0, self.land_y(h) - 6.0),
                    Some(h) if !(cover == Some(80) || (open || cover == Some(70)) && (-2.0..=0.5).contains(&h)) => (Ground { y: self.land_y(h), water: None }, cover),
                    _ => {
                        // 北极有几块的“海底”比海面还高，是错的
                        let d = -sea(mx, my, (zoom + 1).min(SEA_MAX))?;
                        deep(true, SEA - 1.0, self.sea_y(if d < -3.0 || d < 10.0 && lat > 80.0 { 200.0 } else { d }))
                    }
                });
            }
        }
        let mut out = Vec::with_capacity(n * n);
        for j in 1..=n {
            for i in 1..=n {
                let (c, cover) = &g[j * w + i];
                let d = |a: usize, b: usize| (g[a].0.y - g[b].0.y) / (2.0 * step as f32);
                let (gx, gz) = (d(j * w + i + 1, j * w + i - 1), d((j + 1) * w + i, (j - 1) * w + i));
                let surface = self.surface(c, *cover, at(i, x0), at(j, z0), (gx * gx + gz * gz).sqrt());
                let water = c.water.map_or(-1, |w| w.level.floor() as i32);
                let top = c.y.floor() as i32;
                out.push(Cell { top: if water >= 0 { top.min(water - 1) } else { top }, surface, water, sea: c.water.is_some_and(|w| w.sea), cover: cover.unwrap_or(0) });
            }
        }
        Ok(out)
    }

    /// 这一片要用的全部文件（海底除外，用到才下）。
    fn jobs(&self, x0: f64, z0: f64, x1: f64, z1: f64, res: f64) -> Vec<Job> {
        let mut out = Vec::new();
        let full = self.zoom(res);
        let mut zooms = vec![(full, 0), (full.saturating_sub(2).min(LAND_MAX - 2), 0), (REGIONAL_ZOOM.min(full), 0), (LOCAL_ZOOM.min(full), 0), (RELIEF_ZOOM, 1)];
        zooms.dedup_by_key(|z| z.0);
        for (z, ring) in zooms {
            self.land_jobs(z, ring, x0, z0, x1, z1, &mut out);
        }
        self.cover_jobs(x0, z0, x1, z1, res, &mut out);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn land_jobs(&self, z: u8, ring: i64, x0: f64, z0: f64, x1: f64, z1: f64, out: &mut Vec<Job>) {
        let (ax, ay) = self.merc(x0, z0);
        let (bx, by) = self.merc(x1, z1);
        let px = 4.0 * HALF / ((LAND_SIZE as u64) << z) as f64; // 插值会读到隔壁两个像素
        let (tx0, ty0) = tile_at(ax - px, ay + px, z);
        let (tx1, ty1) = tile_at(bx + px, by - px, z);
        let top = (1i64 << z) - 1;
        for y in (ty0 - ring).max(0)..=(ty1 + ring).min(top) {
            for x in (tx0 - ring).max(0)..=(tx1 + ring).min(top) {
                out.push(Job::Land(z, x as u32, y as u32));
            }
        }
    }

    fn cover_jobs(&self, x0: f64, z0: f64, x1: f64, z1: f64, res: f64, out: &mut Vec<Job>) {
        let (lon0, lat1) = self.lonlat(x0, z0);
        let (lon1, lat0) = self.lonlat(x1, z1);
        let level = self.cover_level(res);
        let w = WC_W[level as usize] as f64;
        let gx = |lon: f64| ((lon + 180.0) / 3.0 * w).floor() as i64;
        let gy = |lat: f64| ((WC_TOP - lat) / 3.0 * w).floor() as i64;
        // 每个文件最边上那一条不满 1024 像素，步子要比它窄，不然会整条跨过去
        let stride = (WC_W[level as usize] as usize % 1024).min(512);
        let steps = |a: i64, b: i64| (a..=b).step_by(stride).chain([b]).collect::<Vec<_>>();
        for y in steps(gy(lat1) - 1, gy(lat0) + 1) {
            for x in steps(gx(lon0) - 1, gx(lon1) + 1) {
                let Some((la, lo, tile)) = wc_locate(level, x, y) else { continue };
                let j = match wc_header(la, lo, false) {
                    net::Look::Have(_) => Job::Cover(la, lo, level, tile),
                    net::Look::Absent => continue,
                    net::Look::NotReady => Job::Header(la, lo),
                };
                if !out.contains(&j) {
                    out.push(j);
                }
            }
        }
    }

    /// 世界的四条边（方块坐标：西、北、东、南）。
    pub fn edges(&self) -> [f64; 4] {
        [(-HALF - self.ox) / self.k, (self.oy - HALF) / self.k, (HALF - self.ox) / self.k, (self.oy + HALF) / self.k]
    }

    /// 经纬度 → 方块坐标。
    pub fn block_of(&self, lat: f64, lon: f64) -> (f64, f64) {
        let my = R * (std::f64::consts::FRAC_PI_4 + lat.clamp(-85.05, 85.05).to_radians() / 2.0).tan().ln();
        ((lon.to_radians() * R - self.ox) / self.k, (self.oy - my) / self.k)
    }
}

fn zoom_for(meters: f64) -> u8 {
    ((2.0 * HALF / (LAND_SIZE as f64 * meters)).log2().round() as i64).clamp(0, LAND_MAX as i64) as u8
}

/// 常去的地点：名字、纬度、经度。
pub const PLACES: &[(&str, f64, f64)] = &[
    ("成都平原西边", 30.9, 103.6),
    ("珠穆朗玛峰", 27.96, 86.83),
    ("贡嘎山", 29.6, 101.95),
    ("梅里雪山", 28.45, 98.8),
    ("桂林漓江", 24.92, 110.52),
    ("张家界", 29.35, 110.45),
    ("长江三峡", 31.04, 109.57),
    ("泰山", 36.2, 117.1),
    ("北京", 40.05, 116.2),
    ("台湾玉山", 23.47, 120.957),
    ("富士山", 35.43, 138.75),
    ("马特洪峰", 46.01, 7.74),
    ("科罗拉多大峡谷", 36.06, -112.11),
    ("优胜美地", 37.73, -119.6),
    ("挪威峡湾", 61.2, 6.8),
    ("撒哈拉沙漠", 23.4162, 25.6628),
    ("夏威夷", 19.6, -155.5),
    ("新西兰南阿尔卑斯", -43.6, 170.2),
    ("巴塔哥尼亚", -50.98, -72.9),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let e = Earth::new(Params { lat: 30.9, lon: 103.6, scale: 5.0 });
        let (lon, lat) = e.lonlat(0.0, 0.0);
        assert!((lon - 103.6).abs() < 1e-9 && (lat - 30.9).abs() < 1e-9);
        // 往北 1000 格 = 5 公里
        let (_, n) = e.lonlat(0.0, -1000.0);
        assert!(((n - 30.9) * 111_000.0 - 5000.0).abs() < 60.0, "{n}");
        let (x, z) = e.block_of(n, 103.6);
        assert!(x.abs() < 1e-3 && (z + 1000.0).abs() < 1e-3);
        let [w, t, r, b] = e.edges();
        assert!(w < 0.0 && t < 0.0 && ((r - w) - (b - t)).abs() < 1.0);
    }
}
