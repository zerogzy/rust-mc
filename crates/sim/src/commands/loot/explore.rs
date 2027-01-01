//! `exploration_map`：把物品变成指着最近一座结构的地图，照原版 26.3 `ExplorationMapFunction`、`MapItem.renderBiomePreviewMap`
//! （openspec 变更 vanilla-extra-maps，design.md D4、D5）。

use super::func::Func;
use super::read::{R, boolean, id, ids, int, need, opt, unknown};
use super::{Env, Item};
use crate::commands::nbt::{Compound, Tag};
use crate::map::{DECORATIONS, MAX_SCALE, Map, MarkKind, SIZE};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;
use world::generator::ChunkGenerator;

/// `BiomeTags.WATER_ON_MAP_OUTLINES`
const WATER: &str = "#water_on_map_outlines";

struct Explore {
    /// 结构的 id，`#` 开头的是标签。
    destination: Vec<String>,
    decoration: String,
    zoom: u8,
    radius: i32,
    /// 跳过已经有地图指过的（`skip_existing_chunks`）。
    skip: bool,
}

pub(super) fn read(c: &Compound) -> R<Func> {
    let decoration = opt(c, "decoration", id)?.unwrap_or_else(|| "minecraft:mansion".to_string());
    if MarkKind::by_id(&decoration).is_none() {
        return unknown("map_decoration_type", &decoration);
    }
    let f = Explore {
        destination: ids(need(c, "destination")?)?,
        decoration,
        zoom: opt(c, "zoom", int)?.unwrap_or(2).clamp(0, MAX_SCALE as i32) as u8,
        radius: opt(c, "search_radius", int)?.unwrap_or(50),
        skip: opt(c, "skip_existing_chunks", boolean)?.unwrap_or(true),
    };
    Ok(Arc::new(move |e, i| f.run(e, i)))
}

impl Explore {
    /// 找不到、世界里没有结构时原样返回。
    fn run(&self, e: &mut Env, mut item: Item) -> Item {
        if item.empty() {
            return item;
        }
        let from = e.p.origin.floor().as_ivec3().to_array();
        let Some(g) = e.c.host.terrain().map(|t| t.generator()) else { return item };
        let wanted = self.wanted(g);
        let wanted: Vec<&str> = wanted.iter().map(String::as_str).collect();
        let claimed = &e.c.host.level().claimed_structures;
        // 战利品就在这种结构里的，不指它自己
        let here = if self.skip { g.structure_at(&wanted, from) } else { None };
        // 这一次新记上的
        let new = RefCell::new(BTreeSet::from_iter(here));
        let claim = |id: &str, chunk: (i32, i32)| {
            let one = (id.to_string(), chunk);
            !self.skip || !claimed.contains(&one) && new.borrow_mut().insert(one)
        };
        let found = g.locate_unclaimed_structure(&wanted, from, self.radius, &claim);
        let map = found.as_ref().map(|f| {
            let mut m = Map::new(f.pos[0] as f64, f.pos[2] as f64, self.zoom);
            m.unlimited = true;
            if let Some(water) = water(g, &m) {
                m.pixels = outline(&water);
            }
            m
        });
        let lv = e.c.host.level_mut();
        lv.claimed_structures.extend(new.into_inner());
        let (Some(f), Some(map)) = (found, map) else { return item };
        item.set("minecraft:map_id", Some(Tag::Int(lv.add_map(map) as i32)));
        let mark = Compound::from([
            ("type".to_string(), Tag::String(self.decoration.clone())),
            ("x".to_string(), Tag::Double(f.pos[0] as f64)),
            ("z".to_string(), Tag::Double(f.pos[2] as f64)),
            ("rotation".to_string(), Tag::Float(180.0)),
        ]);
        item.edit(DECORATIONS, |c| drop(c.insert("+".to_string(), Tag::Compound(mark))));
        item
    }

    /// 要找的结构；这个世界里没有的标签是空的。
    fn wanted(&self, g: &dyn ChunkGenerator) -> Vec<String> {
        let Some(data) = g.structure_data() else { return Vec::new() };
        let one = |id: &String| match id.strip_prefix('#') {
            Some(tag) => data.structure_tag(tag).unwrap_or_default().iter().map(|s| s.to_string()).collect(),
            None => vec![id.clone()],
        };
        self.destination.iter().flat_map(one).collect()
    }
}

/// 图上每个像素取的那一点是不是水，先行后列。没有群系的世界是 None。
fn water(g: &dyn ChunkGenerator, m: &Map) -> Option<Vec<bool>> {
    let data = g.biome_data()?;
    let (scale, half) = (1 << m.scale, SIZE as i32 / 2);
    let [x, z] = m.center.map(|c| (c / scale - half) * scale);
    let all = g.biome_layer(x, data.sea_level(), z, scale, SIZE as i32)?;
    // 相邻的点多半是同一种，标签不用每点查
    let mut last = None;
    let one = |b| match last {
        Some((was, wet)) if was == b => wet,
        _ => {
            let wet = data.is(b, WATER);
            last = Some((b, wet));
            wet
        }
    };
    Some(all.into_iter().map(one).collect())
}

/// `renderBiomePreviewMap` 画的水陆轮廓，最外一圈不画。
fn outline(water: &[bool]) -> Vec<u8> {
    // `MapColor` 的编号 × 4，加上 `Brightness` 的编号
    const ORANGE: u8 = 15 << 2;
    const BROWN: u8 = 26 << 2;
    const LOW: u8 = 0;
    const NORMAL: u8 = 1;
    const HIGH: u8 = 2;
    const LOWEST: u8 = 3;
    let mut out = vec![0; SIZE * SIZE];
    for z in 1..SIZE - 1 {
        // 隔一行画一条波浪
        let wave = (crate::commands::coords::sin(z as f32) * 7.0) as i32;
        for x in 1..SIZE - 1 {
            let i = z * SIZE + x;
            let own = water[i];
            let count = [i - SIZE, i, i + SIZE].iter().flat_map(|&c| &water[c - 1..=c + 1]).filter(|w| **w).count() - own as usize;
            out[i] = match (own, count) {
                (true, 8) if z % 2 == 0 => {
                    ORANGE
                        | match (x as i32 + wave) / 8 % 5 {
                            0 | 4 => LOW,
                            1 | 3 => NORMAL,
                            2 => HIGH,
                            _ => LOWEST,
                        }
                }
                (true, 8) | (false, 0) => 0,
                (true, 6..) => ORANGE | NORMAL,
                (true, 2..) => ORANGE | LOW,
                (true, _) => ORANGE | LOWEST,
                (false, 4..) => BROWN | NORMAL,
                (false, _) => BROWN | LOWEST,
            };
        }
    }
    out
}
