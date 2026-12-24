//! `data`，照抄原版 26.3 `server/commands/data/{DataCommands,StorageDataAccessor}`。只有命令存储；实体、方块的 NBT 能解析，列为缺。

use super::{Res, never, undone};
use crate::commands::args::Ty;
use crate::commands::exec::Ctx;
use crate::commands::nbt::{self, Compound, Tag};
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{err, exec::Run};

/// `DataCommands.TARGET_PROVIDERS`（`target`）、`SOURCE_PROVIDERS`（`source`）：三种来源后面都接 `rest`；`run` 是接在来源后面就能执行的。
pub fn providers(name: &'static str, rest: &dyn Fn() -> Vec<Node>, run: Option<super::super::exec::Exec>) -> Vec<Node> {
    let end = |mut n: Node| {
        n.exec = run;
        n.then_all(rest())
    };
    let pos = if name == "target" { "targetPos" } else { "sourcePos" };
    vec![
        lit("entity").missing("实体的 NBT").then(end(arg(name, Ty::ENTITY))),
        lit("block").missing("方块的 NBT").then(end(arg(pos, Ty::BlockPos))),
        lit("storage").then(end(arg(name, Ty::Id))),
    ]
}

pub fn node() -> Node {
    let run = |f: Run| Some(super::super::exec::Exec::Run(f));
    lit("data")
        .then(lit("merge").then_all(providers("target", &|| vec![arg("nbt", Ty::Compound).run(merge)], None)))
        .then(lit("get").then_all(providers("target", &|| vec![arg("path", Ty::Path).run(get).then(arg("scale", Ty::Double).run(get_scaled))], run(get_all))))
        .then(lit("remove").then_all(providers("target", &|| vec![arg("path", Ty::Path).run(remove)], None)))
        .then(lit("modify").then_all(providers(
            "target",
            &|| {
                vec![
                    arg("targetPath", Ty::Path)
                        .then(lit("insert").then(arg("index", Ty::INT).then_all(sources())))
                        .then_all(["prepend", "append", "set", "merge"].map(|k| lit(k).then_all(sources()))),
                ]
            },
            None,
        )))
}

/// `decorateModification` 的来源。
fn sources() -> Vec<Node> {
    let run = Some(super::super::exec::Exec::Run(modify));
    let end = |n: &'static str, ty| arg(n, ty).run(modify);
    vec![
        lit("from").then_all(providers("source", &|| vec![end("sourcePath", Ty::Path)], run)),
        lit("string").then_all(providers("source", &|| vec![end("sourcePath", Ty::Path).then(end("start", Ty::INT).then(end("end", Ty::INT)))], run)),
        undone(lit("compute"), "data modify … compute").then(arg("args", Ty::Rest).run(never)),
        lit("value").then(end("value", Ty::Tag)),
    ]
}

/// `StorageDataAccessor.getData`：没有写过是空的。
fn load(c: &Ctx, a: &Args, name: &str) -> Res<Tag> {
    Ok(c.cmds.storage.get(a.str(name)?).cloned().unwrap_or_else(Tag::compound))
}

/// `setData` 加上反馈。
fn store(c: &mut Ctx, s: &Source, a: &Args, t: Tag) -> Res<()> {
    let id = a.str("target")?;
    c.cmds.storage.insert(id.to_string(), t);
    c.success(s, "commands.data.storage.modified", &[id]);
    Ok(())
}

fn unchanged() -> crate::hooks::command::CommandError {
    err("commands.data.merge.failed", &[])
}

fn merge(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let new = a.compound("nbt")?;
    if a.tag("nbt")?.too_deep(0) {
        return Err(err("arguments.nbtpath.too_deep", &[]));
    }
    let old = load(c, a, "target")?;
    let mut t = old.clone();
    if let Tag::Compound(t) = &mut t {
        nbt::merge(t, new);
    }
    if t == old {
        return Err(unchanged());
    }
    store(c, s, a, t)?;
    Ok(1)
}

fn get_all(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = load(c, a, "target")?;
    c.success(s, "commands.data.storage.query", &[a.str("target")?, &t.to_string()]);
    Ok(1)
}

/// `getSingleTag`
fn single(c: &Ctx, a: &Args, from: &str, path: &str) -> Res<Tag> {
    let mut v = a.path(path)?.get(&load(c, a, from)?)?;
    if v.len() > 1 {
        return Err(err("commands.data.get.multiple", &[]));
    }
    v.pop().ok_or_else(|| err("commands.data.get.unknown", &[a.path(path).map_or("", |p| p.as_str())]))
}

fn get(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let t = single(c, a, "target", "path")?;
    let n = match &t {
        Tag::Compound(m) => m.len() as i32,
        // String.length：按 UTF-16 数
        Tag::String(s) => s.encode_utf16().count() as i32,
        t => t.collection_len().map_or_else(|| t.as_f64().unwrap_or(0.0).floor() as i32, |n| n as i32),
    };
    c.success(s, "commands.data.storage.query", &[a.str("target")?, &t.to_string()]);
    Ok(n)
}

fn get_scaled(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let path = a.path("path")?.as_str();
    let scale = a.num("scale")?;
    let v = single(c, a, "target", "path")?.as_f64().ok_or_else(|| err("commands.data.get.invalid", &[path]))?;
    let n = (v * scale).floor() as i32;
    // String.format("%.2f")
    c.success(s, "commands.data.storage.get", &[path, a.str("target")?, &format!("{scale:.2}"), &n.to_string()]);
    Ok(n)
}

fn remove(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let mut t = load(c, a, "target")?;
    let n = a.path("path")?.remove(&mut t);
    if n == 0 {
        return Err(unchanged());
    }
    store(c, s, a, t)?;
    Ok(n)
}

/// 来源的值（`getSingletonSource`、`resolveSourcePath`、`stringifyTagList`）。
fn values(c: &Ctx, a: &Args) -> Res<Vec<Tag>> {
    if let Some(t) = a.opt_tag("value") {
        return Ok(vec![(**t).clone()]);
    }
    let root = load(c, a, "source")?;
    let list = match a.opt_path("sourcePath") {
        Some(p) => p.get(&root)?,
        None => vec![root],
    };
    if !a.has("string") {
        return Ok(list);
    }
    list.iter()
        .map(|t| {
            let text = match t {
                Tag::String(s) => s.clone(),
                t if t.as_f64().is_some() => t.to_string(),
                t => return Err(err("commands.data.modify.expected_value", &[&t.to_string()])),
            };
            substring(&text, a.opt_int("start"), a.opt_int("end")).map(Tag::String)
        })
        .collect()
}

/// `substring`：负的从后往前数。位置按 UTF-16 数。
fn substring(s: &str, start: Option<i32>, end: Option<i32>) -> Res<String> {
    let Some(start) = start else { return Ok(s.to_string()) };
    let text: Vec<u16> = s.encode_utf16().collect();
    let len = text.len() as i32;
    let at = |i: i32| if i >= 0 { i } else { len + i };
    let (from, to) = (at(start), end.map_or(len, at));
    if from < 0 || to > len || from > to {
        return Err(err("commands.data.modify.invalid_substring", &[&from.to_string(), &to.to_string()]));
    }
    Ok(String::from_utf16_lossy(&text[from as usize..to as usize]))
}

/// `manipulateData`
fn modify(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let list = values(c, a)?;
    let path = a.path("targetPath")?;
    let mut t = load(c, a, "target")?;
    let n = if a.has("insert") {
        path.insert(&mut t, a.int("index")?, &list)?
    } else if a.has("prepend") {
        path.insert(&mut t, 0, &list)?
    } else if a.has("append") {
        path.insert(&mut t, -1, &list)?
    } else if a.has("set") {
        path.set(&mut t, list.last().ok_or_else(unchanged)?)?
    } else {
        let mut all = Compound::new();
        for v in &list {
            if v.too_deep(0) {
                return Err(err("arguments.nbtpath.too_deep", &[]));
            }
            nbt::merge(&mut all, v.as_compound().ok_or_else(|| err("commands.data.modify.expected_object", &[&v.to_string()]))?);
        }
        path.merge(&mut t, &all)?
    };
    if n == 0 {
        return Err(unchanged());
    }
    store(c, s, a, t)?;
    Ok(n)
}

/// `function` 命令的参数（`FunctionCommand` 的几个 `arguments`、`getArgumentTag`）。
pub fn function_arguments(c: &Ctx, a: &Args) -> Res<Option<Compound>> {
    if a.opt_tag("arguments").is_some() {
        return a.compound("arguments").map(|m| Some(m.clone()));
    }
    if !a.has("with") {
        return Ok(None);
    }
    let t = match a.opt_path("path") {
        Some(_) => single(c, a, "source", "path")?,
        None => load(c, a, "source")?,
    };
    match t {
        Tag::Compound(m) => Ok(Some(m)),
        t => Err(err("commands.function.error.argument_not_compound", &[t.type_name()])),
    }
}
