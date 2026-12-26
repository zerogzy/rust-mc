//! 群系、兴趣点、地物的命令：`locate biome`、`locate poi`、`fillbiome`、`place feature`，照抄原版 26.3 `LocateCommand`、
//! `FillBiomeCommand`、`PlaceCommand`（openspec 变更 commands-terrain，design.md D5～D8）。找结构、放结构的在 `structure.rs`。

use super::structure::{check_loaded, generator, pos_of, xyz};
use super::{Res, loaded_pos};
use crate::commands::args::Ty;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{err, full_id};
use ::world::blocks::reg;
use ::world::{AIR, BlockId, SECTIONS_PER_COLUMN};
use glam::IVec3;

const BIOMES: &str = "minecraft:worldgen/biome";
const POIS: &str = "minecraft:point_of_interest_type";
/// `LocateCommand.POI_SEARCH_RADIUS`
const POI_RADIUS: i32 = 256;

pub(super) fn locate_nodes() -> [Node; 2] {
    [lit("biome").then(arg("biome", Ty::IdOrTag).run(locate_biome)), lit("poi").then(arg("poi", Ty::IdOrTag).run(locate_poi))]
}

/// `ResourceOrTagArgument` 找不到时的报错。
fn unknown(tag: bool, id: &str, registry: &str) -> crate::commands::CommandError {
    err(if tag { "argument.resource_tag.not_found" } else { "argument.resource.not_found" }, &[id, registry])
}

/// `asPrintable`，标签后面带上找到的是哪个。
fn shown(tag: bool, id: &str, found: &str) -> String {
    if tag { format!("#{id} ({found})") } else { id.to_string() }
}

fn locate_biome(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (tag, id) = a.function("biome")?;
    let id = full_id(id);
    let name = if tag { format!("#{id}") } else { id.clone() };
    let from = s.pos.floor().as_ivec3();
    let found = {
        let Some((g, data)) = generator(c).and_then(|g| Some((g, g.biome_data()?))).filter(|(_, d)| d.knows(&name)) else { return Err(unknown(tag, &id, BIOMES)) };
        g.locate_biome(&|b| data.is(b, &name), from.to_array())
    };
    let Some((biome, [x, y, z])) = found else { return Err(err("commands.locate.biome.not_found", &[&name])) };
    // `showLocateResult`：带 y，距离是三维的，按 float 开方
    let distance = ((from - IVec3::new(x, y, z)).as_dvec3().length_squared() as f32).sqrt().floor() as i32;
    c.success(s, "commands.locate.biome.success", &[&shown(tag, &id, biome.name()), &format!("[{x}, {y}, {z}]"), &distance.to_string()]);
    Ok(distance)
}

// ---------------- 改群系 ----------------

/// `fillbiome`，照抄 `FillBiomeCommand`（design.md D5）。
pub(super) fn fillbiome_node() -> Node {
    lit("fillbiome").then(arg("from", Ty::BlockPos).then(arg("to", Ty::BlockPos).then(
        arg("biome", Ty::Id).run(fillbiome).then(lit("replace").then(arg("filter", Ty::IdOrTag).run(fillbiome))),
    )))
}

fn fillbiome(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = full_id(a.str("biome")?);
    let filter = if a.has("replace") { Some(a.function("filter")?) } else { None };
    let filter = filter.map(|(tag, f)| (tag, full_id(f)));
    // 群系的名字原版在读命令时就查，先于位置
    let data = generator(c).and_then(|g| g.biome_data()).cloned();
    let knows = |name: &str| data.as_ref().is_some_and(|d| d.knows(name));
    if !knows(&id) {
        return Err(unknown(false, &id, BIOMES));
    }
    let filter = match filter {
        Some((tag, f)) => {
            let name = if tag { format!("#{f}") } else { f.clone() };
            if !knows(&name) {
                return Err(unknown(tag, &f, BIOMES));
            }
            Some(name)
        }
        None => None,
    };
    let (from, to) = (loaded_pos(c, s, a.coords("from")?)?, loaded_pos(c, s, a.coords("to")?)?);
    // 两个角各自对齐到 4 格
    let (from, to) = (from & !3, to & !3);
    let (min, max) = (from.min(to), from.max(to));
    let size = (max - min + 1).as_i64vec3();
    let volume = size.x.saturating_mul(size.y).saturating_mul(size.z);
    let limit = c.host.level().game_rules.get(crate::gamerules::Rule::MAX_BLOCK_MODIFICATIONS) as i64;
    if volume > limit {
        return Err(err("commands.fillbiome.toobig", &[&limit.to_string(), &volume.to_string()]));
    }
    check_loaded(c, min, max)?;
    let (Some(g), Some(data)) = (generator(c), data) else { return Err(unknown(false, &id, BIOMES)) };
    let n = g.fill_biomes(min.to_array(), max.to_array(), &id, &|b| filter.as_ref().is_none_or(|f| data.is(b, f)));
    if n == 0 {
        return Err(err("commands.fillbiome.no_changes", &[]));
    }
    let args = [n as i32, min.x, min.y, min.z, max.x, max.y, max.z].map(|v| v.to_string());
    c.success(s, "commands.fillbiome.success.count", &args.each_ref().map(|v| v.as_str()));
    Ok(n as i32)
}

// ---------------- 放地物 ----------------

/// `place feature`，照抄 `PlaceCommand.placeFeature`（design.md D8）。
pub(super) fn place_feature_node() -> Node {
    lit("feature").then(arg("feature", Ty::Id).run(place_feature).then(arg("pos", Ty::BlockPos).run(place_feature)))
}

fn place_feature(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = full_id(a.str("feature")?);
    if !generator(c).is_some_and(|g| g.has_feature(&id)) {
        return Err(err("argument.resource_or_id.no_such_element", &[&id, "minecraft:worldgen/feature"]));
    }
    let pos = pos_of(c, s, a, "pos")?;
    // 周围 3×3 个区块都要加载着
    let around = IVec3::new(16, 0, 16);
    check_loaded(c, pos - around, pos + around)?;
    let seed = (c.host.level_mut().random() as i64) << 32 | c.host.level_mut().random() as i64;
    let (placed, blocks) = {
        let v = c.host.view();
        let Some(g) = generator(c) else { return Err(err("commands.place.feature.failed", &[])) };
        g.place_feature(&id, pos.to_array(), seed, &|x, y, z| v.block(IVec3::new(x, y, z)))
    };
    c.host.edit(&mut |e| {
        for &(p, id) in &blocks {
            e.put(IVec3::from_array(p), id);
        }
    });
    if !placed {
        return Err(err("commands.place.feature.failed", &[]));
    }
    let [x, y, z] = xyz(pos);
    c.success(s, "commands.place.feature.success", &[&id, &x, &y, &z]);
    Ok(1)
}

// ---------------- 兴趣点 ----------------

/// `PoiTypes.bootstrap`：兴趣点和它的方块，照原版登记的先后。床、避雷针各有好几种，看 [`poi_of`]。
const POI: [(&str, &[&str]); 21] = [
    ("armorer", &["blast_furnace"]),
    ("butcher", &["smoker"]),
    ("cartographer", &["cartography_table"]),
    ("cleric", &["brewing_stand"]),
    ("farmer", &["composter"]),
    ("fisherman", &["barrel"]),
    ("fletcher", &["fletching_table"]),
    ("leatherworker", &["cauldron", "lava_cauldron", "water_cauldron", "powder_snow_cauldron"]),
    ("librarian", &["lectern"]),
    ("mason", &["stonecutter"]),
    ("shepherd", &["loom"]),
    ("toolsmith", &["smithing_table"]),
    ("weaponsmith", &["grindstone"]),
    ("home", &[]),
    ("meeting", &["bell"]),
    ("beehive", &["beehive"]),
    ("bee_nest", &["bee_nest"]),
    ("nether_portal", &["nether_portal"]),
    ("lodestone", &["lodestone"]),
    ("test_instance", &["test_instance_block"]),
    ("lightning_rod", &[]),
];

/// 原版 jar 里 `tags/point_of_interest_type` 的三个标签，成员展开了。
const POI_TAGS: [(&str, &[&str]); 3] = [
    (
        "minecraft:acquirable_job_site",
        &["armorer", "butcher", "cartographer", "cleric", "farmer", "fisherman", "fletcher", "leatherworker", "librarian", "mason", "shepherd", "toolsmith", "weaponsmith"],
    ),
    ("minecraft:bee_home", &["beehive", "bee_nest"]),
    (
        "minecraft:village",
        &[
            "armorer", "butcher", "cartographer", "cleric", "farmer", "fisherman", "fletcher", "leatherworker", "librarian", "mason", "shepherd", "toolsmith", "weaponsmith", "home",
            "meeting",
        ],
    ),
];

/// 兴趣点标签和成员（测试拿它和原版 jar 核对）。
pub fn poi_tags() -> impl Iterator<Item = (&'static str, &'static [&'static str])> {
    POI_TAGS.into_iter()
}

/// 这个方块状态是哪种兴趣点（`PoiTypes.forState`）。
fn poi_of(id: BlockId) -> Option<&'static str> {
    if id == AIR {
        return None;
    }
    let full = full_id(&reg().block(id).name);
    let name = full.strip_prefix("minecraft:")?;
    // `Blocks.BED`：16 种颜色，只算床头；`Blocks.LIGHTNING_ROD`：各种锈的、打过蜡的
    if name.ends_with("_bed") {
        return (reg().get(id, "part") == Some("head")).then_some("home");
    }
    if name == "lightning_rod" || name.ends_with("_lightning_rod") {
        return Some("lightning_rod");
    }
    POI.iter().find(|p| p.1.contains(&name)).map(|p| p.0)
}

/// `PoiManager.findClosestWithType`：半径里最近的；一样近的取先扫到的（区块先 z 后 x，再从下往上）。
fn closest_poi(c: &Ctx, wanted: &[&str], from: IVec3) -> Option<(&'static str, IVec3)> {
    let r = POI_RADIUS;
    let chunks = r.div_euclid(16) + 1;
    let mut best: Option<(i64, &'static str, IVec3)> = None;
    // 一种方块状态只判断一次
    let mut known = std::collections::HashMap::<BlockId, Option<&'static str>>::new();
    let mut kind = |id: BlockId| *known.entry(id).or_insert_with(|| poi_of(id).filter(|k| wanted.contains(k)));
    for cz in (from.z >> 4) - chunks..=(from.z >> 4) + chunks {
        for cx in (from.x >> 4) - chunks..=(from.x >> 4) + chunks {
            let Some(col) = c.host.column(cx, cz) else { continue };
            for i in 0..SECTIONS_PER_COLUMN {
                let Some(section) = &col.sections[i] else { continue };
                if !section.palette().iter().any(|&id| kind(id).is_some()) {
                    continue;
                }
                let y0 = col.height.section_y(i) * 16;
                for y in 0..16 {
                    for z in 0..16 {
                        for x in 0..16 {
                            let Some(k) = kind(section[::world::idx(x, y, z)]) else { continue };
                            let p = IVec3::new(cx * 16 + x as i32, y0 + y as i32, cz * 16 + z as i32);
                            let d = (p - from).as_i64vec3().length_squared();
                            if d <= (r * r) as i64 && best.is_none_or(|b| d < b.0) {
                                best = Some((d, k, p));
                            }
                        }
                    }
                }
            }
        }
    }
    best.map(|b| (b.1, b.2))
}

fn locate_poi(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (tag, id) = a.function("poi")?;
    let id = full_id(id);
    let wanted: Option<Vec<&str>> = match tag {
        true => POI_TAGS.iter().find(|t| t.0 == id).map(|t| t.1.to_vec()),
        false => POI.iter().find(|p| id.strip_prefix("minecraft:") == Some(p.0)).map(|p| vec![p.0]),
    };
    let Some(wanted) = wanted else { return Err(unknown(tag, &id, POIS)) };
    let from = s.pos.floor().as_ivec3();
    let Some((kind, p)) = closest_poi(c, &wanted, from) else {
        return Err(err("commands.locate.poi.not_found", &[&if tag { format!("#{id}") } else { id }]));
    };
    // `showLocateResult`：不带 y，距离只算水平的
    let (dx, dz) = (p.x - from.x, p.z - from.z);
    let distance = ((dx * dx + dz * dz) as f32).sqrt().floor() as i32;
    c.success(s, "commands.locate.poi.success", &[&shown(tag, &id, &format!("minecraft:{kind}")), &format!("[{}, ~, {}]", p.x, p.z), &distance.to_string()]);
    Ok(distance)
}
