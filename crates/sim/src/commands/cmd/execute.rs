//! `execute`，照抄原版 26.3 `ExecuteCommand`。
//! 移植自 Horizon 833aa39ae，crates/horizon-client/src/game/administration/commands/execute.rs。
//! 比例计算取自同版本 crates/horizon-world/src/dimension_type.rs 的 teleportation_scale。
//! in 的坐标换算改用本局打开的维度类型，维度用 Identifier，不记录传送目标。

use super::item::{count_items, count_slots, providers};
use super::{Res, data, loaded_pos, world::summon};
use crate::commands::args::{Named, Ty};
use crate::commands::loot::{Kind, Params};
use crate::commands::coords::Anchor;
use crate::commands::entity;
use crate::commands::exec::{Ctx, Map, Modifier, Run};
use crate::commands::source::{Callback, Num, Source};
use crate::commands::tree::{Args, Node, To, arg, lit};
use crate::commands::{Host, err};
use ::world::blocks::{flag, reg};
use ::world::climate::Band;
use ::world::AIR;
use glam::{DVec3, IVec3};

const TO: To = To::Command("execute");

pub fn node() -> Node {
    let targets = |f: Map| arg("targets", Ty::ENTITIES).fork(f);
    lit("execute")
        .then(lit("run").to(To::Root))
        .then(conditions("if"))
        .then(conditions("unless"))
        .then(lit("as").then(targets(as_)))
        .then(lit("at").then(targets(at)))
        .then(lit("store").then(stores("result")).then(stores("success")))
        .then(
            lit("positioned")
                .then(arg("pos", Ty::Vec3).redirect(positioned))
                .then(lit("as").then(targets(positioned_as)))
                .then(lit("over").then(arg("heightmap", Ty::Heightmap).redirect(over))),
        )
        .then(lit("rotated").then(arg("rot", Ty::Rotation).redirect(rotated)).then(lit("as").then(targets(rotated_as))))
        .then(
            lit("facing")
                .then(lit("entity").then(arg("targets", Ty::ENTITIES).then(arg("anchor", Ty::Anchor).fork(facing_entity))))
                .then(arg("pos", Ty::Vec3).redirect(facing)),
        )
        .then(lit("align").then(arg("axes", Ty::Swizzle).redirect(align)))
        .then(lit("anchored").then(arg("anchor", Ty::Anchor).redirect(anchored)))
        .then(lit("in").then(arg("dimension", Ty::Dimension).redirect(in_dimension)))
        .then(lit("summon").then(arg("entity", Ty::Kind).redirect(summoned)))
        .then(super::on::node())
}

// ---------------- 换执行者 ----------------

/// 每个选到的实体一个。
fn each(c: &mut Ctx, s: &Source, a: &Args, f: impl Fn(&dyn Host, &entity::Entity, ::world::Identifier) -> Source) -> Res<Vec<Source>> {
    let found = c.find(s, a.target("targets")?)?;
    let mut out = Vec::new();
    for id in found {
        let dim = entity::resident(c.cmds, c.host, id);
        let live = c.in_dimension(dim, |c| Ok(entity::get(c.cmds, c.host, id)))?;
        if let Some((dim, e)) = live.map(|e| (dim, e)).or_else(|| s.snapshot(id)) {
            out.push(f(c.host, &e, dim));
        }
    }
    Ok(out)
}

fn as_(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    each(c, s, a, |_, e, dim| s.as_entity(dim, *e))
}
fn at(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    each(c, s, a, |_, e, dim| s.at(e).with(|s| s.dimension = dim))
}
fn positioned_as(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    each(c, s, a, |_, e, _| s.with(|s| s.pos = e.pos))
}
fn rotated_as(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    each(c, s, a, |_, e, _| s.with(|s| (s.yaw, s.pitch) = (e.yaw, e.pitch)))
}
fn facing_entity(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let anchor = a.anchor("anchor")?;
    each(c, s, a, |host, e, _| s.facing(host, crate::commands::coords::anchored(e, anchor)))
}
fn positioned(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let pos = a.coords("pos")?.pos(s, c.host);
    Ok(vec![s.with(|s| (s.pos, s.anchor) = (pos, Anchor::Feet))])
}
fn rotated(_: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let r = a.coords("rot")?.rotation(s);
    Ok(vec![s.with(|s| (s.yaw, s.pitch) = r)])
}
fn facing(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let to = a.coords("pos")?.pos(s, c.host);
    Ok(vec![s.facing(c.host, to)])
}
fn align(_: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let axes = a.str("axes")?;
    let f = |on: char, v: f64| if axes.contains(on) { v.floor() } else { v };
    Ok(vec![s.with(|s| s.pos = DVec3::new(f('x', s.pos.x), f('y', s.pos.y), f('z', s.pos.z)))])
}
fn anchored(_: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let anchor = a.anchor("anchor")?;
    Ok(vec![s.with(|s| s.anchor = anchor)])
}
/// CommandSourceStack.withLevel，只有水平坐标按两种维度的比例换算。
fn in_dimension(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let name = a.str("dimension")?;
    let (dimension, kind) = c.dimension(name)?;
    let scale = c.host.level().kind.coordinate_scale / kind.coordinate_scale;
    Ok(vec![Source {
        pos: DVec3::new(s.pos.x * scale, s.pos.y, s.pos.z * scale),
        dimension,
        ..s.clone()
    }])
}
fn summoned(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    // 没给物品的掉落物召唤出来就没了，后面的命令没有执行者可跑
    let id = summon(c, a.kind("entity")?, s.pos, &Default::default())?;
    Ok(id.and_then(|id| entity::get(c.cmds, c.host, id)).map(|e| s.as_entity(s.dimension, e)).into_iter().collect())
}

/// `Level.getHeight`：最上面算数的方块上面一格的 y。
fn over(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let kind = a.str("heightmap")?;
    let (x, z) = (s.pos.x.floor() as i32, s.pos.z.floor() as i32);
    let view = c.host.view();
    if !view.loaded(x >> 4, z >> 4) {
        return Err(err("argument.pos.unloaded", &[]));
    }
    let counts = |y: &i32| {
        let id = view.block(IVec3::new(x, *y, z));
        let st = reg().state(id);
        let solid = st.flag(flag::BLOCKS_MOTION);
        match kind {
            "world_surface" => id != AIR,
            "ocean_floor" => solid,
            "motion_blocking" => solid || st.fluid != 0,
            _ => (solid || st.fluid != 0) && !reg().tag(id, "leaves"),
        }
    };
    let height = view.height();
    let y = height.ys().rev().find(counts).map_or(height.min_y(), |y| y + 1);
    Ok(vec![s.with(|s| s.pos.y = y as f64)])
}

// ---------------- store ----------------

fn stores(what: &'static str) -> Node {
    let data = |n: Node| {
        n.then_all(["int", "float", "short", "long", "double", "byte"].map(|t| lit(t).then(arg("scale", Ty::Double).redirect(store_data))))
    };
    let bar = |k| lit(k).redirect(store_bar);
    lit(what)
        .then(lit("score").then(arg("targets", Ty::Holder { multiple: true }).then(arg("objective", Ty::Objective).redirect(store_score))))
        .then(lit("bossbar").then(arg("id", Ty::Named(Named::BossBar)).then(bar("value")).then(bar("max"))))
        .then_all(data::providers("target", &|| vec![data(arg("path", Ty::Path))], None))
}

fn store_score(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let names = c.holders(s, a.holder("targets")?, true)?;
    let objective = super::scoreboard::objective(c, a, "objective")?;
    let result = a.has("result");
    Ok(vec![s.with(|s| s.callbacks.push(Callback::Score { names: names.into(), objective: objective.into(), result }))])
}

fn store_bar(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    super::bossbar::find(c, a)?;
    let cb = Callback::Bar { id: a.str("id")?.into(), max: a.has("max"), result: a.has("result") };
    Ok(vec![s.with(|s| s.callbacks.push(cb))])
}

fn store_data(c:&mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let place = data::Place::read(c, s, a, "target")?;
    let num = [("int", Num::Int), ("float", Num::Float), ("short", Num::Short), ("long", Num::Long), ("double", Num::Double)]
        .into_iter()
        .find(|n| a.has(n.0))
        .map_or(Num::Byte, |n| n.1);
    let cb = Callback::Data {
        dimension: s.dimension,
        place: place.into(),
        path: std::rc::Rc::new((**a.path("path")?).clone()),
        num,
        scale: a.num("scale")?,
        result: a.has("result"),
    };
    Ok(vec![s.with(|s| s.callbacks.push(cb))])
}

// ---------------- if / unless ----------------

fn conditions(name: &'static str) -> Node {
    let test = |n: Node, map: Map, run: Run| n.fork(map).run(run);
    let pos = |n| arg(n, Ty::BlockPos);
    let target = |n| arg(n, Ty::Holder { multiple: false });
    let compare = |op| lit(op).then(target("source").then(test(arg("sourceObjective", Ty::Objective), if_score, end_score)));
    let blocks = |m| test(lit(m), if_blocks, end_blocks);
    lit(name)
        .then(lit("block").then(pos("pos").then(test(arg("block", Ty::BlockTest), if_block, end_block))))
        .then(lit("biome").then(pos("pos").then(test(arg("biome", Ty::Biome), if_biome, end_biome))))
        .then(lit("loaded").then(test(pos("pos"), if_loaded, end_loaded)))
        .then(lit("dimension").then(test(arg("dimension", Ty::Dimension), if_dimension, end_dimension)))
        .then(lit("score").then(target("target").then(
            arg("targetObjective", Ty::Objective)
                .then_all(["=", "<", "<=", ">", ">="].map(compare))
                .then(lit("matches").then(test(arg("range", Ty::IntRange), if_score, end_score))),
        )))
        .then(lit("blocks").then(pos("start").then(pos("end").then(pos("destination").then(blocks("all")).then(blocks("masked"))))))
        .then(lit("entity").then(test(arg("entities", Ty::ENTITIES), if_entity, end_entity)))
        .then(lit("predicate").then(test(arg("predicate", Ty::Loot(Kind::Predicate)), if_predicate, end_predicate)))
        .then(lit("function").then(arg("name", Ty::Function).modifier(TO, Modifier::IfFunction { expected: name == "if" }, true)))
        .then(lit("stopwatch").then(arg("id", Ty::Named(Named::Stopwatch)).then(test(arg("range", Ty::FloatRange), if_stopwatch, end_stopwatch))))
        .then(lit("data").then_all(data::providers("source", &|| vec![test(arg("path", Ty::Path), if_data, end_data)], None)))
        .then(lit("items").then_all(providers("source", &|| vec![arg("slots", Ty::SlotSource).then(test(arg("item_predicate", Ty::ItemTest), if_items, end_items))])))
        .then(lit("slots").then_all(providers("source", &|| vec![test(arg("slots", Ty::SlotSource), if_slots, end_slots)])))
}

/// `expect`
fn expect(s: &Source, a: &Args, ok: bool) -> Res<Vec<Source>> {
    Ok(if ok == a.has("if") { vec![s.clone()] } else { Vec::new() })
}

/// `addConditional` 的执行
fn end_test(c: &mut Ctx, s: &Source, a: &Args, ok: bool) -> Res<i32> {
    if ok != a.has("if") {
        return Err(err("commands.execute.conditional.fail", &[]));
    }
    c.success(s, "commands.execute.conditional.pass", &[]);
    Ok(1)
}

/// `createNumericConditionalHandler`
fn end_count(c: &mut Ctx, s: &Source, a: &Args, n: i32) -> Res<i32> {
    match (a.has("if"), n) {
        (true, 1..) => {
            c.success(s, "commands.execute.conditional.pass_count", &[&n.to_string()]);
            Ok(n)
        }
        (false, 1..) => Err(err("commands.execute.conditional.fail_count", &[&n.to_string()])),
        _ => end_test(c, s, a, false),
    }
}

/// 一个条件函数写成修饰（后面还有）和执行（在行尾）两个。
macro_rules! conditions {
    ($($test:ident => $map:ident, $run:ident;)*) => { $(
        fn $map(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
            let ok = $test(c, s, a)?;
            expect(s, a, ok)
        }
        fn $run(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
            let ok = $test(c, s, a)?;
            end_test(c, s, a, ok)
        }
    )* };
}
macro_rules! counts {
    ($($count:ident => $map:ident, $run:ident;)*) => { $(
        fn $map(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
            let n = $count(c, s, a)?;
            expect(s, a, n > 0)
        }
        fn $run(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
            let n = $count(c, s, a)?;
            end_count(c, s, a, n)
        }
    )* };
}
conditions! {
    block => if_block, end_block;
    biome => if_biome, end_biome;
    loaded => if_loaded, end_loaded;
    dimension => if_dimension, end_dimension;
    score => if_score, end_score;
    predicate => if_predicate, end_predicate;
    stopwatch => if_stopwatch, end_stopwatch;
}
counts! {
    entities => if_entity, end_entity;
    matching => if_data, end_data;
    count_items => if_items, end_items;
    count_slots => if_slots, end_slots;
}

fn block(c: &mut Ctx, s: &Source, a: &Args) -> Res<bool> {
    let p = loaded_pos(c, s, a.coords("pos")?)?;
    let test = a.block_test("block")?;
    if !test.needs_nbt() {
        return Ok(test.has(c.host.view().block(p)));
    }
    let mut ok = false;
    c.host.edit(&mut |e| ok = test.has_at(e, p));
    Ok(ok)
}

fn stopwatch(c: &mut Ctx, _: &Source, a: &Args) -> Res<bool> {
    Ok(a.doubles("range")?.has(super::display::seconds(c, a)?))
}

/// 原版地形的世界按真正的群系；别的世界没有群系，只认气候带的标签。
fn biome(c: &mut Ctx, s: &Source, a: &Args) -> Res<bool> {
    let p = loaded_pos(c, s, a.coords("pos")?)?;
    let (tag, id) = a.function("biome")?;
    Ok(is_biome(c, p, &format!("{}{id}", if tag { "#" } else { "" })))
}

/// 这一格是不是这个群系；`#` 开头的是标签。
pub(in crate::commands) fn is_biome(c: &Ctx, p: IVec3, id: &str) -> bool {
    if let Some(is) = c.host.view().is_biome(p, id) {
        return is;
    }
    let band = Band::of(&c.host.view().climate(p.x, p.z), p.y);
    id.strip_prefix('#').is_some_and(|tag| band.tags().contains(&tag))
}

fn loaded(c: &mut Ctx, s: &Source, a: &Args) -> Res<bool> {
    let p = a.coords("pos")?.block(s, c.host);
    Ok(c.host.view().loaded(p.x >> 4, p.z >> 4))
}

fn dimension(c: &mut Ctx, s: &Source, a: &Args) -> Res<bool> {
    Ok(c.dimension(a.str("dimension")?)?.0 == s.dimension)
}

fn score(c: &mut Ctx, s: &Source, a: &Args) -> Res<bool> {
    let mut read = |holder, objective| -> Res<Option<i32>> {
        let name = c.holder(s, a.holder(holder)?)?;
        let o = super::scoreboard::objective(c, a, objective)?;
        Ok(c.cmds.scoreboard.get(&name, &o))
    };
    let target = read("target", "targetObjective")?;
    if let Some(range) = a.opt_ints("range") {
        return Ok(target.is_some_and(|v| range.has(v)));
    }
    let Some((x, y)) = target.zip(read("source", "sourceObjective")?) else { return Ok(false) };
    Ok(match a.lits.last() {
        Some(&"=") => x == y,
        Some(&"<") => x < y,
        Some(&"<=") => x <= y,
        Some(&">") => x > y,
        _ => x >= y,
    })
}

/// `checkRegions`：全都一样时是比了几格，否则 None。
fn regions(c: &mut Ctx, s: &Source, a: &Args) -> Res<Option<i32>> {
    let (p, q, d) = (loaded_pos(c, s, a.coords("start")?)?, loaded_pos(c, s, a.coords("end")?)?, loaded_pos(c, s, a.coords("destination")?)?);
    let (min, max) = (p.min(q), p.max(q));
    let size = (max - min + 1).as_i64vec3();
    let area = size.x * size.y * size.z;
    if area > 32768 {
        return Err(err("commands.execute.blocks.toobig", &["32768", &area.to_string()]));
    }
    let view = c.host.view();
    let mut n = 0;
    for z in min.z..=max.z {
        for y in min.y..=max.y {
            for x in min.x..=max.x {
                let at = IVec3::new(x, y, z);
                let id = view.block(at);
                if a.has("masked") && id == AIR {
                    continue;
                }
                if id != view.block(at - min + d) {
                    return Ok(None);
                }
                n += 1;
            }
        }
    }
    Ok(Some(n))
}
fn if_blocks(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Source>> {
    let ok = regions(c, s, a)?.is_some();
    expect(s, a, ok)
}
/// `checkIfRegions`、`checkUnlessRegions`：比了 0 格也算一样。
fn end_blocks(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    match (regions(c, s, a)?, a.has("if")) {
        (Some(n), true) => {
            c.success(s, "commands.execute.conditional.pass_count", &[&n.to_string()]);
            Ok(n)
        }
        (Some(n), false) => Err(err("commands.execute.conditional.fail_count", &[&n.to_string()])),
        (None, _) => end_test(c, s, a, false),
    }
}

fn entities(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    Ok(c.find(s, a.target("entities")?)?.len() as i32)
}

fn matching(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = data::Place::read(c, s, a, "source")?.load(c)?;
    Ok(a.path("path")?.count(&t) as i32)
}

/// `checkCustomPredicate`
fn predicate(c: &mut Ctx, s: &Source, a: &Args) -> Res<bool> {
    let test = a.loot("predicate")?.cond()?;
    Ok(c.test_loot(&test, Params { origin: s.pos, this: s.entity, ..Params::default() }))
}
