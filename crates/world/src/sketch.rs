//! 粗的地形（openspec 变更 remote-sketch）：服务器没给种子时，客户端的远景、地图和草木颜色从这里取。
//!
//! 一块 16×16 个点，服务器做（[`make`]），客户端存在 [`Sketched`] 里。`Sketched` 是一个生成器：有的就答，没有的说「还没到」，
//! 并记下要哪一块。编解在 `wire/sketch.rs`。

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::chunks::ColumnEdits;
use crate::fast::Map;
use crate::generator::ChunkGenerator;
use crate::height::{LevelHeight, uncell};
use crate::lod::{Crown, TopOverrides, crowns, put_top};
use crate::section::Section;
use crate::terrain_gen::{Ground, Terrain};
use crate::wire::{Incoming, WireError, decode_sketch, read_sheet};
use crate::{AIR, BlockId, Column};

type Col = (i32, i32);

/// 一块每边几个点。
pub const SIDE: usize = 16;
/// 点距 2^log 格：地面最细（再细要把整列生成出来，design.md D2）、颜色最细、最粗。
pub const FINEST: u8 = 2;
pub const FINEST_TINT: u8 = 4;
pub const COARSEST: u8 = 14;
/// 一块里最多套多少列改动。
pub const MAX_EDITED: usize = 64;

/// 最多存几块。
const KEEP: usize = 1 << 14;
/// 这么久没人再问的就不要了。
const STALE: Duration = Duration::from_secs(2);
/// 要了这么久没来，再要一次。
const AGAIN: Duration = Duration::from_secs(10);
/// 在路上的最多几块。
const FLYING: usize = 256;

/// 哪一块：盖住 x、z 各从 `x * 16 << log` 起的 `16 << log` 格。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Piece {
    /// 颜色，不是地面。
    pub tint: bool,
    pub log: u8,
    pub x: i32,
    pub z: i32,
}

impl Piece {
    /// 每边多少格。
    pub fn size(&self) -> i32 {
        (SIDE as i32) << self.log
    }

    /// 左上角。
    pub fn origin(&self) -> [i32; 2] {
        [self.x * self.size(), self.z * self.size()]
    }

    /// 粗细对、坐标乘得开。
    pub fn valid(&self) -> bool {
        let finest = if self.tint { FINEST_TINT } else { FINEST };
        (finest..=COARSEST).contains(&self.log) && (self.x.unsigned_abs().max(self.z.unsigned_abs()) as u64) << (self.log + 4) <= 1 << 29
    }

    /// 地面里取样取得到这一列（不管这一列在不在这一块里）。
    pub fn samples(log: u8, (cx, cz): Col) -> bool {
        let s = 1i64 << log;
        let hit = |c: i32| (c as i64 * 16 - s / 2).rem_euclid(s) == 0;
        s <= 16 || hit(cx) && hit(cz)
    }

    /// 这一列在哪一块里。
    pub fn of(log: u8, (cx, cz): Col) -> Piece {
        Piece { tint: false, log, x: cx >> log, z: cz >> log }
    }
}

/// 一块的内容，先 x 后 z。
#[derive(Clone, Debug, PartialEq)]
pub enum Sheet {
    Ground(Vec<(Ground, Crown)>),
    /// 草、树叶、水，sRGB 0xBBGGRR。
    Tint(Vec<[u32; 3]>),
}

/// 改过的一列：改动，和加载着的话它现在的样子。
pub type Edited = (Col, Arc<ColumnEdits>, Option<Arc<Column>>);

/// 做一块。`edits` = 这一块里改过的列。慢，放在任务池里做。None = 地形的数据还没下到。
pub fn make(terrain: &Terrain, piece: Piece, edits: &[Edited]) -> Option<Sheet> {
    profile::zone!("sketch_make");
    let ([x0, z0], s) = (piece.origin(), 1i32 << piece.log);
    if piece.tint {
        if let Some(c) = crate::tint::biome_area(terrain, [x0, z0], s, SIDE, SIDE) {
            return Some(Sheet::Tint(c));
        }
        let plains = crate::visual::visuals().plains;
        return Some(Sheet::Tint(match terrain.climate_tint([x0, z0], s, SIDE) {
            Some(c) => c.iter().map(crate::tint::pack).collect(),
            None => vec![[plains[0], plains[1], crate::tint::PLAIN_WATER]; SIDE * SIDE],
        }));
    }
    let mut overrides = TopOverrides::new();
    for (c, edits, loaded) in edits {
        let col = match loaded {
            Some(col) => col.clone(),
            None => {
                let mut col = terrain.column(c.0, c.1, 0)?;
                let m = Arc::make_mut(&mut col);
                for (&k, &id) in edits.iter() {
                    let (x, y, z) = uncell(k);
                    m.set(x, y, z, id);
                }
                col
            }
        };
        let at: HashSet<(usize, usize)> = edits.keys().map(|&k| uncell(k)).map(|(x, _, z)| (x, z)).collect();
        for (x, z) in at {
            let (wx, wz) = (c.0 * 16 + x as i32, c.1 * 16 + z as i32);
            if (wx - s / 2).rem_euclid(s) == 0 && (wz - s / 2).rem_euclid(s) == 0 {
                overrides.insert((wx, wz), col.top(x, z));
            }
        }
    }
    let mut ground = terrain.grounds(x0, z0, s, SIDE)?;
    let mut over = crowns(terrain, SIDE, &mut ground, piece.log as u32, x0, z0, &overrides);
    for ((x, z), (h, id)) in overrides {
        let (i, j) = (x - x0, z - z0);
        if (0..piece.size()).contains(&i) && (0..piece.size()).contains(&j) {
            let k = (j >> piece.log) as usize * SIDE + (i >> piece.log) as usize;
            put_top(&mut ground[k], &mut over[k], h, id);
        }
    }
    Some(Sheet::Ground(ground.into_iter().zip(over).collect()))
}

#[derive(Default)]
struct Inner {
    /// 收到的（还没解开的样子，省内存）和最后一次用到是第几次。
    sheets: Map<Piece, (Arc<[u8]>, u64)>,
    clock: u64,
    /// 有人问过、还没有的：第一次问的先后，最后一次问的时刻。
    wanted: Map<Piece, (u64, Instant)>,
    /// 向服务器要过、还没来的。
    flying: Map<Piece, Instant>,
    /// 手里的真的列。
    near: Map<Col, Arc<Column>>,
}

pub struct Sketched {
    height: LevelHeight,
    names: Arc<Incoming>,
    inner: Mutex<Inner>,
}

/// 从 `x0` 起 n 个点各落在哪一格。
fn cells(x0: i32, step: i32, n: usize, log: u8) -> Vec<i32> {
    (0..n as i64).map(|i| ((x0 as i64 + i * step as i64 + step as i64 / 2) >> log) as i32).collect()
}

/// 要的那几块，一排几块。
struct Pieces {
    list: Vec<Piece>,
    wide: usize,
    x: Vec<i32>,
    z: Vec<i32>,
}

impl Sketched {
    pub fn new(height: LevelHeight, names: Arc<Incoming>) -> Arc<Self> {
        Arc::new(Self { height, names, inner: Default::default() })
    }

    /// 从这里取的地形。
    pub fn terrain(self: &Arc<Self>) -> Result<Terrain, String> {
        Terrain::sketched(self.height, Box::new(Here(self.clone())))
    }

    /// 收到一包。返回来了哪几块、以前有没有。
    pub fn put(&self, bytes: &[u8]) -> Result<Vec<(Piece, bool)>, WireError> {
        let list = decode_sketch(bytes, &self.names)?;
        let mut inner = self.inner.lock().unwrap();
        let clock = inner.clock;
        let out = list
            .into_iter()
            .map(|(p, raw)| {
                inner.wanted.remove(&p);
                inner.flying.remove(&p);
                (p, inner.sheets.insert(p, (raw, clock)).is_some())
            })
            .collect();
        if inner.sheets.len() > KEEP {
            let mut used: Vec<u64> = inner.sheets.values().map(|s| s.1).collect();
            let quarter = used.len() / 4;
            let line = *used.select_nth_unstable(quarter).1;
            inner.sheets.retain(|_, s| s.1 > line);
        }
        Ok(out)
    }

    /// 该向服务器要哪几块，先问的在前，最多 `max` 块。
    pub fn take_wanted(&self, max: usize) -> Vec<Piece> {
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap();
        let Inner { wanted, flying, .. } = &mut *inner;
        flying.retain(|_, t| now - *t < AGAIN);
        wanted.retain(|_, w| now - w.1 < STALE);
        let room = FLYING.saturating_sub(flying.len()).min(max);
        if room == 0 {
            return Vec::new();
        }
        let mut list: Vec<(u64, Piece)> = wanted.iter().filter(|(p, _)| !flying.contains_key(p)).map(|(p, w)| (w.0, *p)).collect();
        list.sort_unstable_by_key(|l| l.0);
        list.truncate(room);
        list.into_iter().map(|(_, p)| p).inspect(|p| _ = flying.insert(*p, now)).collect()
    }

    /// 手里的列来了、变了、走了（None）。
    pub fn set_near(&self, c: Col, col: Option<Arc<Column>>) {
        let mut inner = self.inner.lock().unwrap();
        match col {
            Some(col) => _ = inner.near.insert(c, col),
            None => _ = inner.near.remove(&c),
        }
    }

    /// n×n 个点落在哪几块里；给不了的（太粗、不是 2 的幂、太远）是 None。
    fn pieces(&self, tint: bool, x0: i32, z0: i32, step: i32, n: usize) -> Option<Pieces> {
        if step <= 0 || !step.cast_unsigned().is_power_of_two() || n == 0 {
            return None;
        }
        let log = (step.ilog2() as u8).max(if tint { FINEST_TINT } else { FINEST });
        let (x, z) = (cells(x0, step, n, log), cells(z0, step, n, log));
        let range = |c: &[i32]| c[0] >> 4..=c[n - 1] >> 4;
        let list: Vec<Piece> = range(&z).flat_map(|z| range(&x).map(move |x| Piece { tint, log, x, z })).collect();
        let wide = range(&x).count();
        list.iter().all(Piece::valid).then_some(Pieces { list, wide, x, z })
    }

    /// 都有了就拿出来；缺的记下来，返回 None。
    fn fetch(&self, list: &[Piece]) -> Option<Vec<Arc<[u8]>>> {
        let mut inner = self.inner.lock().unwrap();
        inner.clock += 1;
        let clock = inner.clock;
        let mut out = Vec::with_capacity(list.len());
        for p in list {
            match inner.sheets.get_mut(p) {
                Some(s) => {
                    s.1 = clock;
                    out.push(s.0.clone());
                }
                None => inner.wanted.entry(*p).or_insert((clock, Instant::now())).1 = Instant::now(),
            }
        }
        (out.len() == list.len()).then_some(out)
    }

    fn points<T>(&self, tint: bool, x0: i32, z0: i32, step: i32, n: usize, of: impl Fn(&Sheet, usize) -> T) -> Option<Vec<T>> {
        let p = self.pieces(tint, x0, z0, step, n)?;
        let sheets: Vec<Sheet> = self.fetch(&p.list)?.iter().map(|raw| read_sheet(raw, tint, &self.names).expect("收的时候解开过")).collect();
        let (first_x, first_z) = (p.x[0] >> 4, p.z[0] >> 4);
        let mut out = Vec::with_capacity(n * n);
        for z in &p.z {
            for x in &p.x {
                let sheet = &sheets[((z >> 4) - first_z) as usize * p.wide + ((x >> 4) - first_x) as usize];
                out.push(of(sheet, (z & 15) as usize * SIDE + (x & 15) as usize));
            }
        }
        Some(out)
    }

    fn surface(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<(Ground, Crown)>> {
        self.points(false, x0, z0, step, n, |s, k| match s {
            Sheet::Ground(g) => g[k],
            Sheet::Tint(_) => unreachable!("要的是地面"),
        })
    }

    /// 照粗的地面堆一列。
    fn pile(&self, cx: i32, cz: i32) -> Option<Column> {
        let g = self.surface(cx * 16, cz * 16, 1, 16)?;
        let mut col = Column::with_height(self.height);
        let min_y = self.height.min_y();
        let end = g.iter().map(|(g, c)| g.top.max(g.water).max(c.hi)).max().unwrap_or(min_y);
        let block = |k: usize, y: i32| -> BlockId {
            let (g, c) = &g[k];
            if y <= g.top.max(g.water) {
                g.block_from(min_y, y)
            } else if c.is_none() || y > c.hi {
                AIR
            } else if y >= c.lo {
                c.leaf
            } else {
                c.trunk
            }
        };
        for i in 0..self.height.sections() {
            let y0 = self.height.section_y(i) * 16;
            if y0 > end {
                break;
            }
            col.sections[i] = Some(Arc::new(Section::from_fn(|k| block(k & 255, y0 + (k >> 8) as i32))));
        }
        Some(col)
    }
}

/// `Terrain` 要自己拿着生成器，外面也要用它。
struct Here(Arc<Sketched>);

impl ChunkGenerator for Here {
    fn column(&self, cx: i32, cz: i32, _open: u128) -> Option<Arc<Column>> {
        let near = self.0.inner.lock().unwrap().near.get(&(cx, cz)).cloned();
        near.or_else(|| self.0.pile(cx, cz).map(Arc::new))
    }

    fn grounds(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<Ground>> {
        Some(self.0.surface(x0, z0, step, n)?.into_iter().map(|p| p.0).collect())
    }

    /// 改过的地表服务器已经套上了，雪和冰也是。
    fn cover(&self, x0: i32, z0: i32, step: i32, n: usize, _ground: &mut [Ground], _overrides: &TopOverrides) -> Option<Vec<Crown>> {
        Some(self.0.surface(x0, z0, step, n)?.into_iter().map(|p| p.1).collect())
    }

    fn climate_tint(&self, [x0, z0]: [i32; 2], texel: i32, size: usize) -> Option<Vec<[f32; 9]>> {
        self.0.points(true, x0, z0, texel, size, |s, k| match s {
            Sheet::Tint(c) => std::array::from_fn(|i| (c[k][i / 3] >> (8 * (i % 3)) & 255) as f32),
            Sheet::Ground(_) => unreachable!("要的是颜色"),
        })
    }

    fn tint_ready(&self, [x0, z0]: [i32; 2], texel: i32, size: usize) -> bool {
        self.0.pieces(true, x0, z0, texel, size).is_none_or(|p| self.0.fetch(&p.list).is_some())
    }

    fn tint_texel(&self) -> i32 {
        crate::tint::BIOME_TEXEL
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::{Names, encode_sketch};
    use crate::{GRASS, reg};

    fn sketched(height: LevelHeight) -> Arc<Sketched> {
        Sketched::new(height, Arc::new(Incoming::new(&Names::local(None)).unwrap()))
    }

    /// 要什么给什么，直到不要了。
    fn serve(s: &Sketched, terrain: &Terrain, edits: &[Edited]) -> usize {
        let mut n = 0;
        loop {
            let list = s.take_wanted(16);
            if list.is_empty() {
                return n;
            }
            n += list.len();
            let made: Vec<_> = list.into_iter().map(|p| (p, make(terrain, p, edits).unwrap())).collect();
            s.put(&encode_sketch(&made)).unwrap();
        }
    }

    #[test]
    fn asks_once_then_answers() {
        let flat = Terrain::flat();
        let s = sketched(flat.height());
        let t = s.terrain().unwrap();
        // 跨四块，负坐标
        assert!(t.grounds(-72, -72, 8, 18).is_none() && !t.tint_ready([-64, 0], 32, 4));
        assert!(t.grounds(-72, -72, 8, 18).is_none(), "还没来");
        assert_eq!(s.take_wanted(3).len(), 3);
        assert_eq!(s.take_wanted(64).len(), 3, "要过的不再要：四块地面，两块颜色");
        let s = sketched(flat.height());
        let t = s.terrain().unwrap();
        assert!(t.grounds(-72, -72, 8, 18).is_none());
        assert_eq!(serve(&s, &flat, &[]), 4);
        assert_eq!(t.grounds(-72, -72, 8, 18), flat.grounds(-72, -72, 8, 18));
        // 太粗的、不是 2 的幂的：不要，也不出错
        assert!(t.grounds(0, 0, 1 << 16, 4).is_none() && t.grounds(0, 0, 12, 4).is_none());
        assert!(s.take_wanted(64).is_empty());
    }

    #[test]
    fn edits_show_on_sampled_points() {
        let flat = Terrain::flat();
        let gold = reg().default_of("gold_block").unwrap();
        let edits: ColumnEdits = (0..256).map(|k| (crate::height::cell(k & 15, 90, k >> 4), gold)).collect();
        let edits = [((1, 0), Arc::new(edits), None)];
        let s = sketched(flat.height());
        let t = s.terrain().unwrap();
        for step in [1, 4, 16] {
            while t.grounds(0, 0, step, 32).is_none() {
                assert!(serve(&s, &flat, &edits) > 0);
            }
            for (i, g) in t.grounds(0, 0, step, 32).unwrap().iter().enumerate() {
                let (x, z) = ((i as i32 % 32) * step + step / 2, (i as i32 / 32) * step + step / 2);
                let want = if (16..32).contains(&x) && z < 16 { (90, gold) } else { (63, GRASS) };
                assert_eq!((g.top, g.id), want, "点距 {step}，{x} {z}");
            }
        }
        // 没有真的列时照粗的堆，有了就用真的
        assert_eq!(t.column(1, 0, 0).unwrap().top(3, 3), (90, gold));
        s.set_near((1, 0), flat.column(1, 0, 0));
        assert_eq!(t.column(1, 0, 0).unwrap().top(3, 3), (63, GRASS));
    }

    #[test]
    fn sampled_columns() {
        assert!(Piece::samples(4, (7, -3)));
        // 点距 64：取样在 32、96……，也就是第 2、6 列
        assert!(Piece::samples(6, (2, -2)) && !Piece::samples(6, (3, 2)));
        assert_eq!(Piece::of(6, (-1, 65)), Piece { tint: false, log: 6, x: -1, z: 1 });
    }
}
