//! 哪里长什么树、什么花草：疏密看卫星地表图，种类看柯本气候，其余按坐标算随机数，所以远近、先后生成都一致。

use crate::terrain_gen::Ground;
use crate::trees::{Kind, STAGES, VARIANTS, hash, hash01};
use crate::{AIR, BlockId, GRASS, SAND, reg};
use glam::IVec3;
use std::sync::LazyLock;

/// 每 5×5 格里最多一棵树。
pub const GRID: i32 = 5;
/// 树冠最多伸出树根这么远（格）。
pub const REACH: i32 = 14;

/// 气候归成几类。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Zone {
    /// 热带雨林、季风林。
    Rain,
    /// 热带草原。
    Savanna,
    /// 热沙漠、热草原。
    Hot,
    /// 冷沙漠、冷草原。
    Steppe,
    /// 地中海。
    Dry,
    /// 亚热带湿润。
    Warm,
    /// 温带海洋。
    Mild,
    /// 暖夏大陆。
    Cool,
    /// 凉夏大陆、高山。
    Cold,
    /// 针叶林带。
    Taiga,
    /// 苔原、冰原。
    Polar,
}

pub fn zone(code: &str) -> Zone {
    match code {
        "Af" | "Am" => Zone::Rain,
        c if c.starts_with('A') => Zone::Savanna,
        "BWh" | "BSh" => Zone::Hot,
        c if c.starts_with('B') => Zone::Steppe,
        c if c.starts_with("Cs") => Zone::Dry,
        "Cfa" | "Cwa" => Zone::Warm,
        "Cfb" | "Cwb" => Zone::Mild,
        c if c.starts_with('C') => Zone::Cold,
        c if c.starts_with('E') => Zone::Polar,
        c if c.ends_with('a') => Zone::Cool,
        c if c.ends_with('b') => Zone::Cold,
        _ => Zone::Taiga,
    }
}

fn noise(x: i32, z: i32, wave: f32, salt: u32) -> f32 {
    let (fx, fz) = (x as f32 / wave, z as f32 / wave);
    let (x0, z0) = (fx.floor(), fz.floor());
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (tx, tz) = (s(fx - x0), s(fz - z0));
    let h = |a: i32, b: i32| hash01(x0 as i32 + a, z0 as i32 + b, salt);
    let a = h(0, 0) + (h(1, 0) - h(0, 0)) * tx;
    let b = h(0, 1) + (h(1, 1) - h(0, 1)) * tx;
    a + (b - a) * tz
}

/// 一棵自然长的树。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tree {
    pub x: i32,
    pub z: i32,
    /// 树根那一格。
    pub y: i32,
    pub kind: Kind,
    pub stage: u8,
    pub variant: u8,
    /// 树干上挂着蜂巢。
    pub nest: bool,
    /// 挂野葡萄藤（森罗酒馆 WildGrapevineDecorator）：(每片树叶的机会, 最多几条, 最长几格)；0 条 = 不挂。
    pub grape: (f32, u8, u8),
}

impl Tree {
    /// WildGrapevineDecorator.place：树叶从低到高一片片看，下面两格都空就往下挂一串茎（原模组藤头那格什么都没放，只有茎）。
    /// 空不空只看这棵树自己（树根那层往上），落地时再看那格是不是真的空着。
    pub fn grapevines(&self) -> Vec<IVec3> {
        let (chance, most, len) = self.grape;
        if most == 0 {
            return Vec::new();
        }
        let s = crate::trees::shape(self.kind, self.stage, self.variant);
        let taken: std::collections::HashSet<IVec3> = s.cells.iter().map(|c| c.0).collect();
        let air = |p: IVec3| p.y >= 0 && !taken.contains(&p);
        let mut leaves: Vec<IVec3> = s.cells[s.branches..].iter().map(|c| c.0).collect();
        leaves.sort_by_key(|p| p.y);
        let mut n = 0u32;
        let mut r = crate::trees::hash(self.x, self.z, 131);
        let mut next = || {
            r = crate::trees::hash(r as i32, self.y, 132);
            r
        };
        let want = next() % most as u32 + 1;
        let mut out = Vec::new();
        for l in leaves {
            if n >= want {
                break;
            }
            if ((next() >> 8) as f32 / (1u32 << 24) as f32) < chance && air(l - IVec3::Y) && air(l - IVec3::Y * 2) {
                let chain = next() % len as u32 + 1;
                let mut q = l - IVec3::Y;
                for i in 0..chain {
                    if !air(q) || i == chain - 1 || !air(q - IVec3::Y) {
                        break;
                    }
                    out.push(IVec3::new(self.x, self.y, self.z) + q);
                    q -= IVec3::Y;
                }
                n += 1;
            }
        }
        out
    }

    /// 蜂巢在哪：树冠底下、贴着树干的南面（BeehiveDecorator）。
    pub fn nest(&self) -> Option<IVec3> {
        if !self.nest {
            return None;
        }
        let s = crate::trees::shape(self.kind, self.stage, self.variant);
        let wood = |p: IVec3| s.cells[..s.branches].iter().any(|c| c.0 == p);
        let q = (2..s.low.max(3)).rev().map(|y| IVec3::new(0, y, 1)).find(|&q| !wood(q) && wood(q - IVec3::Z))?;
        Some(IVec3::new(self.x, self.y, self.z) + q)
    }
}

/// 第 (gx, gz) 格里的树站在哪。
pub fn place(gx: i32, gz: i32) -> (i32, i32) {
    let h = hash(gx, gz, 101);
    (gx * GRID + (h % 4) as i32, gz * GRID + (h >> 8) as i32 % 4)
}

/// 这种地表上每个 5×5 里有一棵树的可能。
pub fn density(cover: u8, zone: Zone) -> f32 {
    let d = match cover {
        10 => 0.9,
        20 => 0.13,
        30 => 0.02,
        40 => 0.012,
        50 => 0.05,
        90 => 0.07,
        95 => 0.85,
        _ => 0.0,
    };
    d * match zone {
        Zone::Polar => 0.05,
        Zone::Savanna | Zone::Hot if cover == 10 => 0.55,
        Zone::Steppe if cover != 10 => 0.5,
        _ => 1.0,
    }
}

/// 某一点长什么树：成片的（噪声）加一点零散的（hash）。
pub fn species(zone: Zone, cover: u8, x: i32, z: i32, h: f32) -> Kind {
    use Kind::*;
    if cover == 95 {
        return Mangrove;
    }
    // 累计概率表
    let table: &[(f32, Kind)] = match zone {
        Zone::Rain => &[(0.84, Jungle), (1.0, BigJungle)],
        Zone::Savanna => &[(0.7, Acacia), (1.0, Jungle)],
        Zone::Hot => &[(1.0, Acacia)],
        Zone::Steppe => &[(0.5, Oak), (0.75, Poplar), (1.0, Spruce)],
        Zone::Dry => &[(0.8, Oak), (0.9, DarkOak), (1.0, Spruce)],
        Zone::Warm => &[(0.52, Oak), (0.7, Birch), (0.84, DarkOak), (0.87, Cherry), (1.0, Oak)],
        Zone::Mild => &[(0.48, Oak), (0.7, Birch), (0.85, DarkOak), (1.0, Spruce)],
        Zone::Cool => &[(0.4, Oak), (0.62, Birch), (0.8, Poplar), (1.0, Spruce)],
        Zone::Cold => &[(0.12, Oak), (0.4, Birch), (0.5, Poplar), (0.94, Spruce), (1.0, BigSpruce)],
        Zone::Taiga | Zone::Polar => &[(0.14, Birch), (0.92, Spruce), (1.0, BigSpruce)],
    };
    // 噪声集中在中间，拉开一点
    let n = ((noise(x, z, 70.0, 5) - 0.5) * 1.7 + 0.5).clamp(0.0, 0.999);
    let t = n * 0.65 + h * 0.35;
    table.iter().find(|r| t < r.0).map_or(Oak, |r| r.1)
}

/// 第 (gx, gz) 格里有没有树。`g` = 那一点的地面，`code` = 那里的柯本气候。
pub fn tree(gx: i32, gz: i32, g: &Ground, code: &str) -> Option<Tree> {
    let (x, z) = place(gx, gz);
    if g.water > g.top || !(g.id == GRASS || g.cover == 95 && g.id != SAND) {
        return None;
    }
    let zone = zone(code);
    let d = density(g.cover, zone);
    if d == 0.0 {
        return None;
    }
    // 树林里有疏有密
    let d = if g.cover == 10 { d * (0.45 + 0.75 * noise(x, z, 45.0, 6)).min(1.0) } else { d * 2.0 * noise(x, z, 60.0, 7) };
    if hash01(gx, gz, 102) >= d {
        return None;
    }
    let h = hash(gx, gz, 103);
    let mut kind = species(zone, g.cover, x, z, (h & 0xffff) as f32 / 65536.0);
    // 粗干的大树冠宽，隔一格才长
    if kind.big() && (gx + gz) & 1 != 0 {
        if matches!(kind, Kind::DarkOak | Kind::PaleOak) {
            return None;
        }
        kind = if kind == Kind::BigSpruce { Kind::Spruce } else { Kind::Jungle };
    }
    let age = (h >> 16 & 0xff) as u8;
    let stage = match age {
        0..=12 => 2,
        13..=50 => 3,
        _ => STAGES,
    };
    let stage = if kind.big() { STAGES } else { stage };
    // 野地里的树、樱花树上蜂巢多，密林里少
    let p = match kind {
        Kind::Cherry => 0.05,
        Kind::Mangrove => 0.01,
        Kind::Oak | Kind::Birch if g.cover == 10 => 0.004,
        Kind::Oak | Kind::Birch => 0.05,
        _ => 0.0,
    };
    // 密林里的橡树、桦树按 *_bees_0002 那套（0.002，3 条，3 格），野地里的按 *_bees_005（0.05，1 条，3 格）
    let grape = match kind {
        Kind::Oak | Kind::Birch if stage == STAGES && g.cover == 10 => (0.002, 3, 3),
        Kind::Oak | Kind::Birch if stage == STAGES => (0.05, 1, 3),
        _ => (0.0, 0, 0),
    };
    Some(Tree { x, z, y: g.top + 1, kind, stage, variant: (h >> 24) as u8 % VARIANTS, nest: stage == STAGES && hash01(gx, gz, 104) < p, grape })
}

struct Ids {
    grass: BlockId,
    tall: BlockId,
    fern: BlockId,
    large_fern: BlockId,
    bush: BlockId,
    firefly: BlockId,
    dry: BlockId,
    tall_dry: BlockId,
    dead: BlockId,
    cactus: BlockId,
    cane: BlockId,
    lily: BlockId,
    seagrass: BlockId,
    litter: [BlockId; 4],
    mushrooms: [BlockId; 2],
    meadow: Vec<BlockId>,
    woods: Vec<BlockId>,
    wet: BlockId,
    tall_flowers: Vec<BlockId>,
}

static IDS: LazyLock<Ids> = LazyLock::new(|| {
    let f = |n: &str| reg().default_of(n).unwrap_or(AIR);
    let low = |n: &str| reg().with(f(n), "half", "lower");
    Ids {
        grass: f("short_grass"),
        tall: low("tall_grass"),
        fern: f("fern"),
        large_fern: low("large_fern"),
        bush: f("bush"),
        firefly: f("firefly_bush"),
        dry: f("short_dry_grass"),
        tall_dry: f("tall_dry_grass"),
        dead: f("dead_bush"),
        cactus: f("cactus"),
        cane: f("sugar_cane"),
        lily: f("lily_pad"),
        seagrass: f("seagrass"),
        litter: ["1", "2", "3", "4"].map(|n| reg().with(f("leaf_litter"), "segment_amount", n)),
        mushrooms: ["brown_mushroom", "red_mushroom"].map(f),
        meadow: ["dandelion", "poppy", "azure_bluet", "oxeye_daisy", "cornflower", "allium", "red_tulip", "orange_tulip", "white_tulip", "pink_tulip", "wildflowers"].iter().map(|n| f(n)).collect(),
        woods: ["lily_of_the_valley", "wildflowers", "azure_bluet", "poppy"].iter().map(|n| f(n)).collect(),
        wet: f("blue_orchid"),
        tall_flowers: ["lilac", "rose_bush", "peony", "sunflower"].iter().map(|n| low(n)).collect(),
    }
});

/// 两格高的另一半。
pub fn upper(id: BlockId) -> BlockId {
    reg().with(id, "half", "upper")
}

/// 地面上（或水面上、水底）长的东西：(从地面上一格数起第几格, 方块)，最多几格由它自己决定。
/// `shore` = 东西南北有没有和地面一样高的水。
pub fn plants(x: i32, z: i32, g: &Ground, zone: Zone, shore: bool, mut put: impl FnMut(i32, BlockId)) {
    let i = &*IDS;
    let r = hash01(x, z, 201);
    let h = hash(x, z, 202);
    let pick = |n: usize| (h >> 4) as usize % n;
    let warm = !matches!(zone, Zone::Cold | Zone::Taiga | Zone::Polar);
    if g.water > g.top {
        let depth = g.water - g.top;
        let calm = !g.sea && warm && depth <= 4;
        if calm && noise(x, z, 19.0, 211) > 0.66 && r < 0.22 {
            put(depth + 1, i.lily);
        }
        if depth >= 2 && depth <= 9 && noise(x, z, 15.0, 212) > 0.62 && hash01(x, z, 203) < 0.3 {
            put(1, i.seagrass);
        }
        return;
    }
    if shore && warm && matches!(g.id, GRASS | SAND | crate::DIRT) && zone != Zone::Polar && noise(x, z, 13.0, 213) > 0.5 && r < 0.75 {
        for k in 1..=1 + (h >> 10) as i32 % 3 {
            put(k, i.cane);
        }
        return;
    }
    if g.id == SAND {
        if !matches!(zone, Zone::Hot | Zone::Steppe) || g.sea {
            return;
        }
        match r {
            r if r < 0.0016 && zone == Zone::Hot => {
                // 仙人掌旁边不能挨着东西：只放在 3 的倍数的格子上
                if x.rem_euclid(3) == 0 && z.rem_euclid(3) == 0 {
                    (1..=1 + (h >> 10) as i32 % 3).for_each(|k| put(k, i.cactus));
                }
            }
            r if r < 0.009 => put(1, i.dead),
            r if r < 0.02 => put(1, i.dry),
            _ => {}
        }
        // 仙人掌太稀，格子限制之后补一点
        if zone == Zone::Hot && r > 0.988 && x.rem_euclid(3) == 0 && z.rem_euclid(3) == 0 {
            (1..=1 + (h >> 10) as i32 % 3).for_each(|k| put(k, i.cactus));
        }
        return;
    }
    if g.id != GRASS {
        return;
    }
    let mut two = |id: BlockId| {
        put(1, id);
        put(2, upper(id));
    };
    let lush = noise(x, z, 24.0, 214);
    let flowery = noise(x, z, 33.0, 215);
    // 一片地方只开一两种花
    let patch = hash(x.div_euclid(11) + (noise(x, z, 7.0, 216) * 1.5) as i32, z.div_euclid(11), 204) as usize;
    if matches!(zone, Zone::Hot | Zone::Steppe) && g.cover != 10 {
        let k = if zone == Zone::Hot { 0.6 } else { 1.0 };
        return match r {
            r if r < 0.12 * k => put(1, i.dry),
            r if r < 0.17 * k => put(1, i.tall_dry),
            r if r < 0.17 * k + 0.08 * lush => put(1, i.grass),
            r if r > 0.993 => put(1, i.dead),
            _ => {}
        };
    }
    let green = |r: f32, short: f32, tall: f32, fern: f32| -> u8 {
        if r < short {
            1
        } else if r < short + tall {
            2
        } else if r < short + tall + fern {
            3
        } else if r < short + tall + fern * 1.3 {
            4
        } else {
            0
        }
    };
    let cool = matches!(zone, Zone::Cold | Zone::Taiga | Zone::Mild | Zone::Rain);
    let what = match g.cover {
        10 => {
            if r > 0.86 && !matches!(zone, Zone::Taiga | Zone::Cold | Zone::Rain) {
                return put(1, i.litter[pick(4)]);
            }
            // 针叶林和雨林没有落叶那一档，别让蘑菇把空出来的全占了
            if r > 0.855 && r < 0.86 {
                return put(1, i.mushrooms[pick(2)]);
            }
            if r > 0.835 && flowery > 0.55 {
                return put(1, i.woods[patch % i.woods.len()]);
            }
            if r > 0.82 {
                return put(1, i.bush);
            }
            green(r, 0.04 + 0.1 * lush, 0.02 * lush, if cool { 0.11 * lush } else { 0.015 })
        }
        20 => {
            if r > 0.93 {
                return put(1, i.bush);
            }
            green(r, 0.1 + 0.2 * lush, 0.05 * lush, if cool { 0.03 } else { 0.0 })
        }
        90 => {
            if r > 0.985 {
                return put(1, if warm { i.firefly } else { i.bush });
            }
            if r > 0.965 && warm {
                return put(1, i.wet);
            }
            green(r, 0.15 + 0.25 * lush, 0.14 * lush, 0.02)
        }
        40 => green(r, 0.05 * lush, 0.0, 0.0),
        50 => green(r, 0.06 * lush, 0.0, 0.0),
        100 => green(r, 0.14 * lush, 0.0, 0.03),
        _ => {
            if flowery > 0.6 && r > 0.9 {
                if patch % 13 == 0 && zone != Zone::Polar {
                    return two(i.tall_flowers[patch / 13 % i.tall_flowers.len()]);
                }
                return put(1, i.meadow[patch % i.meadow.len()]);
            }
            let k = if zone == Zone::Polar { 0.4 } else { 1.0 };
            green(r, (0.08 + 0.34 * lush) * k, 0.07 * lush * k, if cool { 0.015 } else { 0.0 })
        }
    };
    match what {
        1 => put(1, i.grass),
        2 => two(i.tall),
        3 => put(1, i.fern),
        4 => two(i.large_fern),
        _ => {}
    }
}
