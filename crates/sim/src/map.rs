//! 地图（MapItem.update、MapItemSavedData）。全部地图放在 Level::maps，物品的 tag = 下标 + 1。
//!
//! 只有拿在手里的那张在画，每刻画十六分之一；大比例尺的一个像素盖很多格，隔几格取一个样，画一刻的花费和小地图差不多。

use crate::commands::nbt::Tag;
use crate::item::{Slot, Stack};
use crate::level::{Level, View};
use crate::rules::{LOCK, map_id};
use glam::{DVec3, IVec3};
use std::sync::LazyLock;
use world::blocks::{flag, reg};
use world::{AIR, BlockId};

/// 物品上带着标记的组件。
pub const DECORATIONS: &str = "minecraft:map_decorations";

pub const SIZE: usize = 128;
/// 最大放大到 1:16。
pub const MAX_SCALE: u8 = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct Map {
    /// 中心的世界坐标 (x, z)。
    pub center: [i32; 2],
    /// 一个像素 = 2^scale 格。
    pub scale: u8,
    /// 颜色编号 × 4 + 明暗；0 = 没画到。
    pub pixels: Vec<u8>,
    /// 改过几次（客户端靠它知道要不要重传贴图）。
    pub version: u32,
    step: u32,
    /// 右键加上去的旗帜标记（`bannerMarkers`）。
    pub banners: Vec<MapBanner>,
    /// 锁住的不再画（`MapItemSavedData.locked`）。
    pub locked: bool,
    /// 标记在图外多远都画在边上（`unlimitedTracking`），探险地图是这样。
    pub unlimited: bool,
}

/// 这叠东西是地图：`filled_map`，或者模组登记成地图的（`ItemProps::map`）。编号可能还是 0。
pub fn is_map(s: &Stack) -> bool {
    s.name() == "filled_map" || reg().item_of(s.id).is_some_and(|i| i.map)
}

/// 加在图上的一面旗帜（`MapBanner`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapBanner {
    pub pos: IVec3,
    /// `DyeColor` 的编号。
    pub color: u8,
    /// 起的名字，空的是没有。
    pub name: crate::item::Name,
}

impl MapBanner {
    fn center(&self) -> DVec3 {
        self.pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
    }

    /// `pos` 那一格是带方块实体的旗帜时，它的标记是什么（`MapBanner.fromWorld`）。
    pub fn from_world(pos: IVec3, state: BlockId, entity: Option<&crate::level::BlockEntity>) -> Option<Self> {
        let name = reg().block(state).name;
        let color = name.strip_suffix("_wall_banner").or_else(|| name.strip_suffix("_banner"))?;
        let color = crate::commands::block_nbt::DYES.iter().position(|c| *c == color)? as u8;
        crate::level::has_entity_at(state).then(|| Self { pos, color, name: entity.map_or_else(Default::default, |e| e.title.clone()) })
    }
}

/// `DyeColor` 的名字，按编号。
pub const COLORS16: [&str; 16] = crate::commands::block_nbt::DYES;

/// 图上记数的标记超过这么多就不再加旗帜（`isTrackedCountOverLimit`）。
const TRACKED_LIMIT: usize = 256;

/// 标记的种类，值是原版 `map_decoration_type` 注册表里的编号。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum MarkKind {
    Player = 0,
    Frame,
    RedMarker,
    BlueMarker,
    TargetX,
    TargetPoint,
    PlayerOffMap,
    PlayerOffLimits,
    WoodlandMansion,
    OceanMonument,
    WhiteBanner,
    OrangeBanner,
    MagentaBanner,
    LightBlueBanner,
    YellowBanner,
    LimeBanner,
    PinkBanner,
    GrayBanner,
    LightGrayBanner,
    CyanBanner,
    PurpleBanner,
    BlueBanner,
    BrownBanner,
    GreenBanner,
    RedBanner,
    BlackBanner,
    RedX,
    DesertVillage,
    PlainsVillage,
    SavannaVillage,
    SnowyVillage,
    TaigaVillage,
    JungleTemple,
    SwampHut,
    TrialChambers,
    AbandonedCamp,
    AncientCity,
    DesertPyramid,
    Mineshaft,
    OceanRuinWarm,
}

impl MarkKind {
    /// 各色旗帜的标记，按 `DyeColor` 的次序。
    pub const BANNERS: [MarkKind; 16] = {
        use MarkKind::*;
        [
            WhiteBanner, OrangeBanner, MagentaBanner, LightBlueBanner, YellowBanner, LimeBanner, PinkBanner, GrayBanner, LightGrayBanner, CyanBanner, PurpleBanner, BlueBanner, BrownBanner, GreenBanner,
            RedBanner, BlackBanner,
        ]
    };

    /// 旗帜以外的种类在注册表里的名字（`MapDecorationTypes`）。
    const NAMES: [(MarkKind, &str); 24] = {
        use MarkKind::*;
        [
            (Player, "player"),
            (Frame, "frame"),
            (RedMarker, "red_marker"),
            (BlueMarker, "blue_marker"),
            (TargetX, "target_x"),
            (TargetPoint, "target_point"),
            (PlayerOffMap, "player_off_map"),
            (PlayerOffLimits, "player_off_limits"),
            (WoodlandMansion, "mansion"),
            (OceanMonument, "monument"),
            (RedX, "red_x"),
            (DesertVillage, "village_desert"),
            (PlainsVillage, "village_plains"),
            (SavannaVillage, "village_savanna"),
            (SnowyVillage, "village_snowy"),
            (TaigaVillage, "village_taiga"),
            (JungleTemple, "jungle_temple"),
            (SwampHut, "swamp_hut"),
            (TrialChambers, "trial_chambers"),
            (AbandonedCamp, "abandoned_camp"),
            (AncientCity, "ancient_city"),
            (DesertPyramid, "desert_pyramid"),
            (Mineshaft, "mineshaft"),
            (OceanRuinWarm, "ocean_ruin_warm"),
        ]
    };

    /// 注册表里叫 `id`（完整 id）的那一种。
    pub fn by_id(id: &str) -> Option<Self> {
        let name = id.strip_prefix("minecraft:")?;
        match name.strip_prefix("banner_") {
            Some(color) => COLORS16.iter().position(|c| *c == color).map(|i| Self::BANNERS[i]),
            None => Self::NAMES.iter().find(|(_, n)| *n == name).map(|(k, _)| *k),
        }
    }
}

/// 物品上带的标记（组件 `minecraft:map_decorations`）：(键, 种类, 世界坐标, 朝向)。种类认不出的不要。
pub fn static_marks(s: &Stack) -> Vec<(String, MarkKind, DVec3, f64)> {
    let Some(Tag::Compound(all)) = crate::components::get(s, DECORATIONS) else { return Vec::new() };
    let one = |(key, v): (&String, &Tag)| {
        let c = v.as_compound()?;
        let number = |k: &str| c.get(k).and_then(Tag::as_f64);
        let kind = MarkKind::by_id(&crate::commands::full_id(c.get("type")?.as_str()?))?;
        Some((key.clone(), kind, DVec3::new(number("x")?, 0.0, number("z")?), number("rotation")?))
    };
    all.iter().filter_map(one).collect()
}

/// 图上的一个标记（MapDecoration）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub kind: MarkKind,
    /// -128～127 对应图的一边到另一边。
    pub x: i8,
    pub y: i8,
    /// 转了几个 1/16 圈。
    pub rot: u8,
}

fn inside(x: f32, y: f32) -> bool {
    x.abs() <= 63.0 && y.abs() <= 63.0
}

/// clampMapCoordinate
fn clamp(d: f32) -> i8 {
    if d <= -63.0 { -128 } else if d >= 63.0 { 127 } else { (d * 2.0 + 0.5) as i8 }
}

/// calculateRotation：截断，不是取整。
fn rotation(yaw: f64) -> u8 {
    let yaw = if yaw < 0.0 { yaw - 8.0 } else { yaw + 8.0 };
    ((yaw * 16.0 / 360.0) as i32 & 15) as u8
}

struct Colors {
    rgb: Vec<[u8; 3]>,
    /// 每种方块是哪个颜色。
    of: Vec<u8>,
}

static COLORS: LazyLock<Colors> = LazyLock::new(|| {
    let mut lines = include_str!("../../world/data/mapcolor.txt").lines();
    let rgb = lines.next().unwrap().trim_start_matches('#').split_whitespace().map(|h| u32::from_str_radix(h, 16).unwrap_or(0).to_be_bytes()).map(|b| [b[1], b[2], b[3]]).collect();
    let table: std::collections::HashMap<&str, u8> = lines.filter_map(|l| l.rsplit_once(' ')).filter_map(|(n, c)| Some((n, c.parse().ok()?))).collect();
    // 自己加的方块（枝干……）：按木头算
    let wood = table.get("oak_log").copied().unwrap_or(13);
    let of = reg().blocks.iter().map(|b| table.get(b.name).copied().unwrap_or(wood)).collect();
    Colors { rgb, of }
});

/// 一个像素的颜色（MapColor.calculateARGBColor）；没画到的是透明。
pub fn rgba(p: u8) -> [u8; 4] {
    const LIGHT: [u32; 4] = [180, 220, 255, 135];
    let c = COLORS.rgb.get(p as usize >> 2).copied().unwrap_or([0; 3]);
    if p < 4 {
        return [0; 4];
    }
    let [r, g, b] = c.map(|v| (v as u32 * LIGHT[p as usize & 3] / 255) as u8);
    [r, g, b, 255]
}

const WATER: u8 = 12;

/// 方块的地图底色（MapColor.col），不带明暗。
pub fn base_rgb(id: BlockId) -> [u8; 3] {
    COLORS.rgb.get(color(id) as usize).copied().unwrap_or([0; 3])
}

fn color(id: BlockId) -> u8 {
    COLORS.of[reg().state(id).block as usize]
}

impl Map {
    /// MapItemSavedData.createFresh：中心对齐到格子。
    pub fn new(x: f64, z: f64, scale: u8) -> Self {
        let size = (SIZE as i32) << scale;
        let c = |v: f64| ((v + 64.0) / size as f64).floor() as i32 * size + size / 2 - 64;
        Self::at([c(x), c(z)], scale)
    }

    pub fn at(center: [i32; 2], scale: u8) -> Self {
        Self { center, scale: scale.min(MAX_SCALE), pixels: vec![0; SIZE * SIZE], version: 1, step: 0, banners: Vec::new(), locked: false, unlimited: false }
    }

    /// 世界坐标在图上的哪（−64..64 在图里）。
    pub fn spot(&self, p: DVec3) -> [f32; 2] {
        let k = 1.0 / (1u32 << self.scale) as f64;
        [((p.x - self.center[0] as f64) * k) as f32, ((p.z - self.center[1] as f64) * k) as f32]
    }

    /// 世界坐标 `p` 上的一个标记（`calculateDecorationLocationAndType`）：图外的只有 [`Self::unlimited`] 的图画，画在边上；
    /// 玩家在图外换成另外两种，不限距离的图多远都有。
    pub fn mark(&self, kind: MarkKind, p: DVec3, yaw: f64) -> Option<Mark> {
        let [x, y] = self.spot(p);
        let kind = match kind {
            _ if inside(x, y) => kind,
            MarkKind::Player if x.abs() < 320.0 && y.abs() < 320.0 => MarkKind::PlayerOffMap,
            _ if !self.unlimited => return None,
            MarkKind::Player => MarkKind::PlayerOffLimits,
            _ => kind,
        };
        Some(Mark { kind, x: clamp(x), y: clamp(y), rot: rotation(yaw) })
    }

    /// 一个玩家的标记。
    pub fn player_mark(&self, p: DVec3, yaw: f32) -> Option<Mark> {
        self.mark(MarkKind::Player, p, yaw as f64)
    }

    /// 挂着这张图的展示框的标记。`dir` 是框朝哪（我们的方向编号）。
    pub fn frame_mark(&self, pos: IVec3, dir: usize) -> Option<Mark> {
        // Direction.get2DDataValue × 90；朝上朝下的是 -1
        const YAW: [f64; 6] = [270.0, 90.0, -90.0, -90.0, 0.0, 180.0];
        self.mark(MarkKind::Frame, pos.as_dvec3(), YAW[dir])
    }

    /// 一面旗帜的标记和名字。
    pub fn banner_mark(&self, b: &MapBanner) -> Option<(Mark, crate::item::Name)> {
        Some((self.mark(MarkKind::BANNERS[b.color as usize & 15], b.center(), 180.0)?, b.name.clone()))
    }

    /// 拿着图右键一面旗帜（`toggleBanner`）：已经有一样的去掉，没有的加上；什么都没变是假。图外的加不上，不限距离的图也一样。
    pub fn toggle_banner(&mut self, b: MapBanner) -> bool {
        let [x, y] = self.spot(b.center());
        if !inside(x, y) {
            return false;
        }
        if let Some(i) = self.banners.iter().position(|o| *o == b) {
            self.banners.remove(i);
            return true;
        }
        // 和原版一样是"超过"才不加，所以能到 257 个
        if self.banners.len() > TRACKED_LIMIT {
            return false;
        }
        match self.banners.iter_mut().find(|o| o.pos == b.pos) {
            Some(o) => *o = b,
            None => self.banners.push(b),
        }
        true
    }

    /// 这一刻（上次 [`Self::update`]）画到的格子里，去掉已经不在、换了颜色或名字的旗帜（`checkBanners`）。
    /// `now` 给一格现在的样子；没加载的格子不看。
    pub fn check_banners(&mut self, v: &impl View, at: DVec3, now: impl Fn(IVec3) -> Option<MapBanner>) {
        if self.banners.is_empty() {
            return;
        }
        let scale = 1i32 << self.scale;
        let [cx, cz] = self.center;
        let pixel = |x: i32, z: i32| [(x - cx).div_euclid(scale) + 64, (z - cz).div_euclid(scale) + 64];
        let [px, py] = pixel(at.x.floor() as i32, at.z.floor() as i32);
        let (radius, step) = (128 / scale, (self.step & 15) as i32);
        self.banners.retain(|b| {
            let [ix, iy] = pixel(b.pos.x, b.pos.z);
            let drawn = ix & 15 == step && ix > px - radius && ix < px + radius && iy >= py - radius - 1 && iy < py + radius;
            !drawn || !v.loaded(b.pos.x >> 4, b.pos.z >> 4) || now(b.pos) == Some(b.clone())
        });
    }

    /// 接下来画的是第几刻的（`HoldingPlayer.step`）：几个人拿着同一张图时，每个人都要 16 刻轮完所有列，不能你一刻我一刻地分。
    /// `tick` 是玩家的刻数，每走一刻正好加一。
    pub fn at_tick(&mut self, tick: u64) {
        self.step = tick as u32;
    }

    /// 画一刻：人周围 128 格里的几列像素。
    pub fn update(&mut self, v: &impl View, at: DVec3) {
        let scale = 1i32 << self.scale;
        let [cx, cz] = self.center;
        let px = (at.x.floor() as i32 - cx).div_euclid(scale) + 64;
        let py = (at.z.floor() as i32 - cz).div_euclid(scale) + 64;
        let radius = 128 / scale;
        self.step = self.step.wrapping_add(1);
        // 一个像素里隔几格取样
        let skip = (scale / 4).max(1);
        let n = (scale / skip) * (scale / skip);
        let mut changed = false;
        for ix in (px - radius + 1).max(0)..(px + radius).min(SIZE as i32) {
            if ix & 15 != (self.step & 15) as i32 {
                continue;
            }
            let mut last = 0.0f64;
            for iy in (py - radius - 1).max(-1)..(py + radius).min(SIZE as i32) {
                let d2 = (ix - px).pow(2) + (iy - py).pow(2);
                let (x0, z0) = ((ix - 64) * scale + cx, (iy - 64) * scale + cz);
                if !v.loaded(x0 >> 4, z0 >> 4) || !v.loaded((x0 + scale - 1) >> 4, (z0 + scale - 1) >> 4) {
                    continue;
                }
                let (mut deep, mut high) = (0, 0.0);
                let mut seen: [(u8, u16); 16] = [(0, 0); 16];
                for x in (0..scale).step_by(skip as usize) {
                    for z in (0..scale).step_by(skip as usize) {
                        let (c, y, depth) = top(v, x0 + x, z0 + z);
                        deep += depth;
                        high += y as f64;
                        if let Some(s) = seen.iter_mut().find(|s| s.1 == 0 || s.0 == c) {
                            *s = (c, s.1 + 1);
                        }
                    }
                }
                let (deep, high) = (deep / n, high / n as f64);
                let mut best = seen[0];
                for s in seen {
                    if s.1 > best.1 {
                        best = s;
                    }
                }
                let odd = (ix + iy & 1) as f64;
                let light = if best.0 == WATER {
                    let d = deep as f64 * 0.1 + odd * 0.2;
                    if d < 0.5 { 2 } else if d > 0.9 { 0 } else { 1 }
                } else {
                    let d = (high - last) * 4.0 / (scale + 4) as f64 + (odd - 0.5) * 0.4;
                    if d > 0.6 { 2 } else if d < -0.6 { 0 } else { 1 }
                };
                last = high;
                // 边上一圈一格隔一格地画
                if iy >= 0 && d2 < radius * radius && (d2 <= (radius - 2) * (radius - 2) || odd != 0.0) {
                    let (i, p) = (iy as usize * SIZE + ix as usize, if best.0 == 0 { 0 } else { best.0 << 2 | light });
                    if self.pixels[i] != p {
                        self.pixels[i] = p;
                        changed = true;
                    }
                }
            }
        }
        self.version += changed as u32;
    }
}

/// 从天上看下去第一个有颜色的：(颜色, 高度, 水深)。
fn top(v: &impl View, x: i32, z: i32) -> (u8, i32, i32) {
    let get = |y: i32| v.block(IVec3::new(x, y, z));
    // roof 不算花草，所以先看它上面一格
    let mut y = v.roof(x, z);
    let mut id = get(y);
    for _ in 0..8 {
        if id != AIR && color(id) != 0 {
            break;
        }
        y -= 1;
        id = get(y);
    }
    let s = reg().state(id);
    if s.fluid == 0 {
        return (color(id), y, 0);
    }
    let mut deep = 1;
    while deep < 12 && reg().state(get(y - deep)).fluid != 0 {
        deep += 1;
    }
    // 泡着水的方块（水草）算水
    (if s.water() && !s.flag(flag::BLOCKS_MOTION) { WATER } else { color(id) }, y, deep)
}

impl Level {
    /// 编号 → 地图。
    pub fn map(&self, tag: u32) -> Option<&Map> {
        self.maps.get(map_id(tag).checked_sub(1)? as usize)
    }

    /// 拿着编号 `tag` 的地图右键 `pos` 的旗帜（`MapItem.useOn`）：图没有时什么都不做，返回真。
    pub fn toggle_map_banner(&mut self, tag: u32, pos: IVec3, state: BlockId) -> bool {
        let b = MapBanner::from_world(pos, state, self.entities.get(&pos));
        let Some(m) = map_id(tag).checked_sub(1).and_then(|i| self.maps.get_mut(i as usize)) else { return true };
        b.is_some_and(|b| m.toggle_banner(b))
    }

    pub fn add_map(&mut self, m: Map) -> u32 {
        self.maps.push(m);
        self.maps.len() as u32
    }

    /// 刚拿到手的“放大一级”“锁住”：这时候才建一张新的（`MapItem.onCraftedPostProcess`）。
    pub fn settle_map(&mut self, s: &mut Slot) {
        let Some(s) = s.as_mut().filter(|s| s.pending_map()) else { return };
        let lock = s.tag & LOCK != 0;
        s.tag = map_id(s.tag);
        let Some(m) = self.map(s.tag) else { return };
        let new = if lock {
            Map { locked: true, ..m.clone() }
        } else if m.scale < MAX_SCALE {
            Map { unlimited: m.unlimited, ..Map::new(m.center[0] as f64, m.center[1] as f64, m.scale + 1) }
        } else {
            return;
        };
        s.tag = self.add_map(new);
    }
}

impl Stack {
    /// 是结果格里那种还没建新图的地图：编号带着标记位（[`ZOOM`](crate::rules::ZOOM)、[`LOCK`]）。
    pub fn pending_map(&self) -> bool {
        self.tag != map_id(self.tag) && is_map(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::ZOOM;

    #[test]
    fn draws_and_zooms() {
        let water = reg().default_of("water").unwrap();
        let w = move |p: IVec3| match p.y {
            64.. => AIR,
            60.. if p.x < 0 => water,
            _ if p.x >= 20 => reg().default_of("sand").unwrap(),
            _ => world::GRASS,
        };
        let mut lv = Level::new(1);
        let id = lv.add_map(Map::new(5.0, 5.0, 0));
        let at = DVec3::new(5.0, 64.0, 5.0);
        for _ in 0..16 {
            lv.maps[0].update(&w, at);
        }
        let m = lv.map(id).unwrap();
        assert_eq!(m.center, [0, 0]);
        let px = |x: i32, z: i32| m.pixels[((z + 64) * 128 + x + 64) as usize] >> 2;
        assert_eq!((px(5, 5), px(-9, 5), px(30, 0)), (1, WATER, 2));
        let mark = |kind, x, y, rot| Some(Mark { kind, x, y, rot });
        // 差 × 2 + 0.5 截断；(180 + 8) × 16 / 360 = 8.36
        assert_eq!(m.player_mark(DVec3::new(10.0, 0.0, -4.0), 180.0), mark(MarkKind::Player, 20, -7, 8));
        // (-90 - 8) × 16 / 360 = -4.36 → -4 → 12
        assert_eq!(m.player_mark(DVec3::new(0.0, 0.0, 0.0), -90.0), mark(MarkKind::Player, 0, 0, 12));
        assert_eq!(m.player_mark(DVec3::new(100.0, 0.0, -64.0), 0.0), mark(MarkKind::PlayerOffMap, 127, -128, 0));
        assert_eq!(m.player_mark(DVec3::new(400.0, 0.0, 0.0), 0.0), None);
        assert_eq!(m.frame_mark(IVec3::new(3, 70, 5), 1), mark(MarkKind::Frame, 6, 10, 4));
        assert_eq!(m.frame_mark(IVec3::new(64, 70, 5), 1), None);
        let mut s = Stack::named("filled_map", 1).map(|s| Stack { tag: id | ZOOM, ..s });
        lv.settle_map(&mut s);
        let big = lv.map(s.clone().unwrap().tag).unwrap();
        assert_eq!((s.unwrap().tag, big.scale, big.center), (2, 1, [64, 64]));
        for _ in 0..16 {
            lv.maps[1].update(&w, at);
        }
        assert_eq!(lv.maps[1].pixels[(64 - 32) * 128 + (64 - 32) + 3] >> 2, 1);
        assert_eq!(rgba(1 << 2 | 2), [0x7f, 0xb2, 0x38, 255]);
    }
}
