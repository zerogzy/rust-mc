//! 结构的命令：`locate structure`、`place structure|jigsaw|template`，照抄原版 26.3 `LocateCommand`、`PlaceCommand`。
//! 找结构、拼结构在 `world` 的生成器里（`ChunkGenerator::locate_structure` 等），这里只管参数、查加载、写世界、回话。
//! `locate biome|poi`、`place feature` 在 `terrain.rs`。

use super::{Res, loaded_pos, terrain};
use crate::commands::args::Ty;
use crate::commands::exec::Ctx;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{err, full_id};
use ::world::generator::{BlockData, ChunkGenerator, Placed};
use glam::IVec3;
use std::collections::HashMap;

/// `LocateCommand.MAX_STRUCTURE_SEARCH_RADIUS`
const SEARCH_RADIUS: i32 = 100;

pub fn nodes() -> Vec<Node> {
    let template = arg("template", Ty::Id).run(place_template).then(
        arg("pos", Ty::BlockPos).run(place_template).then(
            arg("rotation", Ty::Word).run(place_template).then(
                arg("mirror", Ty::Word).run(place_template).then(
                    arg("integrity", Ty::Float(0.0, 1.0))
                        .run(place_template)
                        .then(arg("seed", Ty::INT).run(place_template).then(lit("strict").run(place_template))),
                ),
            ),
        ),
    );
    vec![
        lit("locate").then(lit("structure").then(arg("structure", Ty::IdOrTag).run(locate))).then_all(terrain::locate_nodes()),
        lit("place")
            .then(terrain::place_feature_node())
            .then(lit("jigsaw").then(arg("pool", Ty::Id).then(arg("target", Ty::Id).then(arg("max_depth", Ty::Int(1, 20)).run(place_jigsaw).then(arg("position", Ty::BlockPos).run(place_jigsaw))))))
            .then(lit("structure").then(arg("structure", Ty::Id).run(place_structure).then(arg("pos", Ty::BlockPos).run(place_structure))))
            .then(lit("template").then(template)),
    ]
}

/// 这个世界的生成器；宿主没有地形时是 None。
pub(super) fn generator<'a>(c: &'a Ctx) -> Option<&'a dyn ChunkGenerator> {
    c.host.terrain().map(|t| t.generator())
}

fn locate(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (tag, id) = a.function("structure")?;
    let id = full_id(id);
    let shown = if tag { format!("#{id}") } else { id.clone() };
    // `getHolders`：注册表里没有这个结构、这个标签
    let wanted: Option<Vec<String>> = generator(c).and_then(|g| g.structure_data()).and_then(|d| match tag {
        true => d.structure_tag(&id).map(|l| l.iter().map(|s| s.to_string()).collect()),
        false => d.all_structure_ids().contains(&id.as_str()).then(|| vec![id.clone()]),
    });
    let Some(wanted) = wanted else { return Err(err("commands.locate.structure.invalid", &[&shown])) };
    let from = s.pos.floor().as_ivec3();
    let list: Vec<&str> = wanted.iter().map(|s| s.as_str()).collect();
    let found = generator(c).and_then(|g| g.locate_structure(&list, from.to_array(), SEARCH_RADIUS));
    let Some((which, [x, _, z])) = found else { return Err(err("commands.locate.structure.not_found", &[&shown])) };
    // `showLocateResult`：不带 y，距离只算水平的，按 float 算再取整
    let (dx, dz) = (x - from.x, z - from.z);
    let distance = ((dx.wrapping_mul(dx).wrapping_add(dz.wrapping_mul(dz))) as f32).sqrt().floor() as i32;
    let name = if tag { format!("{shown} ({which})") } else { shown };
    c.success(s, "commands.locate.structure.success", &[&name, &format!("[{x}, ~, {z}]"), &distance.to_string()]);
    Ok(distance)
}

/// 命令里的位置：写了的要加载着、在世界里（`getLoadedBlockPos`）；没写时是执行位置所在的格子，不查。
pub(super) fn pos_of(c: &Ctx, s: &Source, a: &Args, name: &str) -> Res<IVec3> {
    a.opt_coords(name).map_or_else(|| Ok(s.pos.floor().as_ivec3()), |p| loaded_pos(c, s, p))
}

/// `PlaceCommand.checkLoaded`：这一片区块有一个没加载就报错。
pub(super) fn check_loaded(c: &Ctx, min: IVec3, max: IVec3) -> Res<()> {
    let v = c.host.view();
    for cz in min.z >> 4..=max.z >> 4 {
        for cx in min.x >> 4..=max.x >> 4 {
            if !v.loaded(cx, cz) {
                return Err(err("argument.pos.unloaded", &[]));
            }
        }
    }
    Ok(())
}

/// 写进世界：方块照先后放（不看邻居、不通知邻居，和世界生成时一样），再载入方块实体的数据，
/// 引擎有的生物放下去、不会自己消失。`roll_loot`：容器的战利品种子取世界的随机数，不用 `placed` 里的。
fn put(c: &mut Ctx, placed: &Placed, roll_loot: bool) {
    let last: HashMap<_, _> = placed.entities.iter().enumerate().map(|(i, d)| (d.pos, i)).collect();
    c.host.edit(&mut |e| {
        for &(p, id) in &placed.blocks {
            let at = IVec3::from_array(p);
            // 要载入数据的格子不留原来的方块实体（`placeInWorld` 先放一个屏障）
            if last.contains_key(&p) && e.lv.entities.contains_key(&at) {
                super::clone::blank(e, at, id);
            }
            e.put(at, id);
        }
        for (i, d) in placed.entities.iter().enumerate() {
            let mut roll = || e.lv.random() as i64;
            let loot_seed = d.loot_seed.map(|s| if roll_loot { roll() << 32 | roll() } else { s });
            if last[&d.pos] == i {
                crate::commands::load_structure_data(e, &BlockData { loot_seed, ..d.clone() });
            }
        }
    });
    for m in &placed.mobs {
        c.cmds.load_structure_mob(c.host, m);
    }
}

pub(super) fn xyz(p: IVec3) -> [String; 3] {
    [p.x.to_string(), p.y.to_string(), p.z.to_string()]
}

fn place_structure(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = full_id(a.str("structure")?);
    let pos = pos_of(c, s, a, "pos")?;
    // `ResourceKeyArgument.getStructure`：注册表里没有
    if !generator(c).and_then(|g| g.structure_data()).is_some_and(|d| d.all_structure_ids().contains(&id.as_str())) {
        return Err(err("commands.place.structure.invalid", &[&id]));
    }
    let Some(placed) = generator(c).and_then(|g| g.place_structure(&id, pos.to_array())) else { return Err(err("commands.place.structure.failed", &[])) };
    check_loaded(c, IVec3::from_array(placed.min), IVec3::from_array(placed.max))?;
    // 替换模板的尺寸可能比实际内容小。清空容器和抽随机数之前，先查所有实际落点。
    let view = c.host.view();
    let cells = placed.blocks.iter().map(|b| b.0).chain(placed.entities.iter().map(|d| d.pos));
    if cells.into_iter().any(|[x, _, z]| !view.loaded(x >> 4, z >> 4))
        || placed.mobs.iter().any(|m| !view.loaded(m.pos[0].floor() as i32 >> 4, m.pos[2].floor() as i32 >> 4))
    {
        return Err(err("argument.pos.unloaded", &[]));
    }
    if generator(c).and_then(|g| g.structure_data()).is_some_and(|d| d.is_beached_ship(&id)) {
        // ShipwreckPiece.postProcess 在模板前抽一次下沉量。船底高度仍按生成时的固定次序算。
        c.host.edit(&mut |e| {
            e.lv.random();
        });
    }
    put(c, &placed, true);
    let [x, y, z] = xyz(pos);
    c.success(s, "commands.place.structure.success", &[&id, &x, &y, &z]);
    Ok(1)
}

fn place_jigsaw(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let (pool, target) = (full_id(a.str("pool")?), full_id(a.str("target")?));
    let pos = pos_of(c, s, a, "position")?;
    if !generator(c).and_then(|g| g.structure_data()).is_some_and(|d| d.pool(&pool).is_some()) {
        return Err(err("commands.place.jigsaw.invalid", &[&pool]));
    }
    // 原版只查 `position` 所在的区块，片伸到没加载的区块里也照放
    check_loaded(c, pos, pos)?;
    let depth = a.int("max_depth")?;
    let Some(placed) = generator(c).and_then(|g| g.place_jigsaw(&pool, &target, depth, pos.to_array())) else {
        return Err(err("commands.place.jigsaw.failed", &[]));
    };
    put(c, &placed, true);
    let [x, y, z] = xyz(pos);
    c.success(s, "commands.place.jigsaw.success", &[&x, &y, &z]);
    Ok(1)
}

fn place_template(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = full_id(a.str("template")?);
    let pos = pos_of(c, s, a, "pos")?;
    // `TemplateRotationArgument`、`TemplateMirrorArgument`
    let rotation = match a.opt_str("rotation").unwrap_or("none") {
        "none" => 0,
        "clockwise_90" => 1,
        "180" => 2,
        "counterclockwise_90" => 3,
        other => return Err(err("argument.enum.invalid", &[other])),
    };
    let mirror = match a.opt_str("mirror").unwrap_or("none") {
        "none" => 0,
        "left_right" => 1,
        "front_back" => 2,
        other => return Err(err("argument.enum.invalid", &[other])),
    };
    let integrity = a.opt_num("integrity").unwrap_or(1.0) as f32;
    let seed = a.opt_int("seed").unwrap_or(0) as i64;
    // `StructureBlockEntity.createRandom`：种子是 0 时用现在的时间
    let seed = if seed == 0 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) } else { seed };
    let Some(size) = generator(c).and_then(|g| g.template_size(&id)) else { return Err(err("commands.place.template.invalid", &[&id])) };
    // 原版查的是没转的尺寸
    check_loaded(c, pos, pos + IVec3::from_array(size))?;
    let Some(placed) = generator(c).and_then(|g| g.place_template(&id, pos.to_array(), mirror, rotation, integrity, seed)) else {
        return Err(err("commands.place.template.failed", &[]));
    };
    put(c, &placed, false);
    let [x, y, z] = xyz(pos);
    c.success(s, "commands.place.template.success", &[&id, &x, &y, &z]);
    Ok(1)
}
