//! `data`，照抄原版 26.3 `server/commands/data/{DataCommands,StorageDataAccessor,EntityDataAccessor,BlockDataAccessor}`。

use super::compute::eval;
use super::{Res, loaded_pos};
use crate::commands::args::Ty;
use crate::commands::entity::EntityId;
use crate::hooks::command::Text;
use crate::commands::exec::Ctx;
use crate::commands::nbt::{self, Compound, Tag};
use crate::commands::numbers::Kind;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{block_nbt, entity_nbt, err, exec::Run};
use glam::IVec3;

/// `DataCommands.TARGET_PROVIDERS`（`target`）、`SOURCE_PROVIDERS`（`source`）：三种来源后面都接 `rest`；`run` 是接在来源后面就能执行的。
pub fn providers(name: &'static str, rest: &dyn Fn() -> Vec<Node>, run: Option<super::super::exec::Exec>) -> Vec<Node> {
    let end = |mut n: Node| {
        n.exec = run;
        n.then_all(rest())
    };
    let pos = if name == "target" { "targetPos" } else { "sourcePos" };
    vec![lit("entity").then(end(arg(name, Ty::ENTITY))), lit("block").then(end(arg(pos, Ty::BlockPos))), lit("storage").then(end(arg(name, Ty::Id)))]
}

/// NBT 放在哪（`DataAccessor`）。
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Place {
    Entity(EntityId),
    Block(IVec3),
    Storage(String),
}

impl Place {
    /// 读命令里写的那一个：`name` 是 `target` 或 `source`。实体要正好一个；方块那一格要有方块实体。
    pub fn read(c: &mut Ctx, s: &Source, a: &Args, name: &str) -> Res<Place> {
        let pos = if name == "target" { "targetPos" } else { "sourcePos" };
        if let Some(p) = a.opt_coords(pos) {
            let p = loaded_pos(c, s, p)?;
            let place = Place::Block(p);
            place.load(c)?;
            return Ok(place);
        }
        match a.opt_target(name) {
            Some(t) => Ok(Place::Entity(c.entity(s, t)?)),
            None => Ok(Place::Storage(a.str(name)?.to_string())),
        }
    }

    /// `getData`
    pub fn load(&self, c: &mut Ctx) -> Res<Tag> {
        Ok(match self {
            // 和选择器的 `nbt=` 是同一份（`NbtPredicate.getEntityTagToCompare`），玩家有 `SelectedItem`
            Place::Entity(e) => c.beside(*e, |c| {
                entity_nbt::for_test(c.cmds, c.host, *e).map(Tag::Compound).ok_or_else(|| err("argument.entity.notfound.entity", &[]))
            })?,
            Place::Block(p) => {
                let mut got = None;
                c.host.edit(&mut |e| got = block_nbt::save(e, *p));
                Tag::Compound(got.ok_or_else(|| err("commands.data.block.invalid", &[]))?)
            }
            // 没有写过是空的
            Place::Storage(id) => c.cmds.storage.get(id).cloned().unwrap_or_else(Tag::compound),
        })
    }

    /// `setData`
    pub fn store(&self, c: &mut Ctx, t: Tag) -> Res<()> {
        match self {
            Place::Entity(EntityId::Player(_)) => return Err(err("commands.data.entity.invalid", &[])),
            Place::Entity(e) => c.beside(*e, |c| {
                if crate::commands::entity::get(c.cmds, c.host, *e).is_none() {
                    return Err(err("argument.entity.notfound.entity", &[]));
                }
                entity_nbt::load(c.cmds, c.host, *e, t.as_compound().unwrap_or(&Compound::new()));
                Ok(())
            })?,
            Place::Block(p) => c.host.edit(&mut |e| block_nbt::load(e, *p, t.as_compound().unwrap_or(&Compound::new()))),
            Place::Storage(id) => {
                c.cmds.storage.insert(id.clone(), t);
            }
        }
        Ok(())
    }

    /// 反馈的语言键 `commands.data.<哪种>.<what>` 和开头的参数。
    fn words(&self, c: &Ctx, what: &str) -> (&'static str, Vec<Text>) {
        let key = |kind: &str| -> &'static str {
            match (kind, what) {
                ("entity", "modified") => "commands.data.entity.modified",
                ("entity", "query") => "commands.data.entity.query",
                ("entity", _) => "commands.data.entity.get",
                ("block", "modified") => "commands.data.block.modified",
                ("block", "query") => "commands.data.block.query",
                ("block", _) => "commands.data.block.get",
                (_, "modified") => "commands.data.storage.modified",
                (_, "query") => "commands.data.storage.query",
                _ => "commands.data.storage.get",
            }
        };
        match self {
            Place::Entity(e) => (key("entity"), vec![c.name(*e)]),
            Place::Block(p) => (key("block"), p.to_array().map(Text::from).to_vec()),
            Place::Storage(id) => (key("storage"), texts![id]),
        }
    }

    fn say(&self, c: &mut Ctx, s: &Source, what: &str, before: &[&str], after: &[&str]) {
        let (key, mid) = self.words(c, what);
        let own = |l: &[&str]| l.iter().map(|x| Text::from(*x)).collect::<Vec<_>>();
        c.success_with(s, key, [own(before), mid, own(after)].concat());
    }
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
        compute(),
        lit("value").then(end("value", Ty::Tag)),
    ]
}

/// `compute` 来源：算一个数当来源（`LootContextSources`），比 `compute` 命令少一个 `scale`。
fn compute() -> Node {
    let with = |n: Node| {
        n.then_all([("float", Kind::Float), ("integer", Kind::Int)].map(|(k, kind)| lit(k).then(arg("provider", Ty::Provider(kind)).run(modify))))
    };
    lit("compute")
        .then(with(lit("default")))
        .then(lit("block").then(with(arg("computePos", Ty::BlockPos))))
        .then(lit("entity").then(with(arg("computeTarget", Ty::ENTITY))))
}

/// `compute` 来源的值：算不出来是 0（`getFloat`、`getInt`）。
fn computed(c: &mut Ctx, s: &Source, a: &Args) -> Res<Tag> {
    // `integer` 写在最后，目标那边没有这两个词
    Ok(if a.lits.last() == Some(&"integer") {
        Tag::Int(eval(c, s, a, |n, r| Ok(n.int_or_zero(r)))?.unwrap_or(0))
    } else {
        Tag::Float(eval(c, s, a, |n, r| Ok(n.float_or_zero(r)))?.unwrap_or(0.0))
    })
}

/// `setData` 加上反馈。
fn store(c: &mut Ctx, s: &Source, place: &Place, t: Tag) -> Res<()> {
    place.store(c, t)?;
    place.say(c, s, "modified", &[], &[]);
    Ok(())
}

fn unchanged() -> crate::hooks::command::CommandError {
    err("commands.data.merge.failed", &[])
}

fn merge(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let place = Place::read(c, s, a, "target")?;
    let new = a.compound("nbt")?;
    if a.tag("nbt")?.too_deep(0) {
        return Err(err("arguments.nbtpath.too_deep", &[]));
    }
    let old = place.load(c)?;
    let mut t = old.clone();
    if let Tag::Compound(t) = &mut t {
        nbt::merge(t, new);
    }
    if t == old {
        return Err(unchanged());
    }
    store(c, s, &place, t)?;
    Ok(1)
}

fn get_all(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let place = Place::read(c, s, a, "target")?;
    let t = place.load(c)?;
    place.say(c, s, "query", &[], &[&t.pretty()]);
    Ok(1)
}

/// `getSingleTag`
fn single(c: &mut Ctx, a: &Args, place: &Place, path: &str) -> Res<Tag> {
    let mut v = a.path(path)?.get(&place.load(c)?)?;
    if v.len() > 1 {
        return Err(err("commands.data.get.multiple", &[]));
    }
    v.pop().ok_or_else(|| err("commands.data.get.unknown", &[a.path(path).map_or("", |p| p.as_str())]))
}

fn get(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let place = Place::read(c, s, a, "target")?;
    let t = single(c, a, &place, "path")?;
    let n = match &t {
        Tag::Compound(m) => m.len() as i32,
        // String.length：按 UTF-16 数
        Tag::String(s) => s.encode_utf16().count() as i32,
        t => t.collection_len().map_or_else(|| t.as_f64().unwrap_or(0.0).floor() as i32, |n| n as i32),
    };
    place.say(c, s, "query", &[], &[&t.pretty()]);
    Ok(n)
}

fn get_scaled(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let place = Place::read(c, s, a, "target")?;
    let path = a.path("path")?.as_str();
    let scale = a.num("scale")?;
    let v = single(c, a, &place, "path")?.as_f64().ok_or_else(|| err("commands.data.get.invalid", &[path]))?;
    let n = (v * scale).floor() as i32;
    // String.format("%.2f")
    place.say(c, s, "get", &[path], &[&format!("{scale:.2}"), &n.to_string()]);
    Ok(n)
}

fn remove(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let place = Place::read(c, s, a, "target")?;
    let mut t = place.load(c)?;
    let n = a.path("path")?.remove(&mut t);
    if n == 0 {
        return Err(unchanged());
    }
    store(c, s, &place, t)?;
    Ok(n)
}

/// 来源的值（`getSingletonSource`、`resolveSourcePath`、`stringifyTagList`）。
fn values(c: &mut Ctx, s: &Source, a: &Args) -> Res<Vec<Tag>> {
    if let Some(t) = a.opt_tag("value") {
        return Ok(vec![(**t).clone()]);
    }
    if a.has("compute") {
        return Ok(vec![computed(c, s, a)?]);
    }
    let root = Place::read(c, s, a, "source")?.load(c)?;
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
    let place = Place::read(c, s, a, "target")?;
    let list = values(c, s, a)?;
    let path = a.path("targetPath")?;
    let mut t = place.load(c)?;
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
    store(c, s, &place, t)?;
    Ok(n)
}

/// `function` 命令的参数（`FunctionCommand` 的几个 `arguments`、`getArgumentTag`）。
pub fn function_arguments(c: &mut Ctx, s: &Source, a: &Args) -> Res<Option<Compound>> {
    if a.opt_tag("arguments").is_some() {
        return a.compound("arguments").map(|m| Some(m.clone()));
    }
    if !a.has("with") {
        return Ok(None);
    }
    let place = Place::read(c, s, a, "source")?;
    let t = match a.opt_path("path") {
        Some(_) => single(c, a, &place, "path")?,
        None => place.load(c)?,
    };
    match t {
        Tag::Compound(m) => Ok(Some(m)),
        t => Err(err("commands.function.error.argument_not_compound", &[t.type_name()])),
    }
}
