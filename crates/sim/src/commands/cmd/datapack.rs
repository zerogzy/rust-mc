//! `datapack`，照抄原版 26.3 `DataPackCommand`、`util/FileUtil`。

use super::Res;
use super::chat::version::DATA_PACK;
use crate::commands::args::Ty;
use crate::commands::exec::Ctx;
use crate::commands::nbt::Tag;
use crate::commands::source::Source;
use crate::commands::tree::{Args, Node, arg, lit};
use crate::commands::{component, err, packs};
use crate::hooks::command::PermissionLevel;
use serde_json::{Value, json};
use std::path::Path;

pub fn node() -> Node {
    let existing = |k: &'static str| lit(k).then(arg("existing", Ty::Pack { enabled: true }).run(enable));
    let place = |k: &'static str| lit(k).run(enable);
    lit("datapack")
        .then(lit("enable").then(
            arg("name", Ty::Pack { enabled: false }).run(enable).then(existing("after")).then(existing("before")).then(place("last")).then(place("first")),
        ))
        .then(lit("disable").then(arg("name", Ty::Pack { enabled: true }).run(disable)))
        .then(
            lit("list")
                .run(|c, s, _| Ok(list_enabled(c, s) + list_available(c, s)))
                .then(lit("available").run(|c, s, _| Ok(list_available(c, s))))
                .then(lit("enabled").run(|c, s, _| Ok(list_enabled(c, s)))),
        )
        .then(lit("create").level(PermissionLevel::Owners).then(arg("id", Ty::Str).then(arg("description", Ty::Component).run(create))))
}

/// `getPack`：要存在、启用的状态对得上、特性开着。
fn pack(c: &Ctx, id: &str, enabling: bool) -> Res<()> {
    let all = &c.cmds.packs;
    if !all.exists(id) {
        return Err(err("commands.datapack.unknown", &[id]));
    }
    match (enabling, all.is_enabled(id)) {
        (true, true) => return Err(err("commands.datapack.enable.failed", &[id])),
        (false, false) => return Err(err("commands.datapack.disable.failed", &[id])),
        _ => {}
    }
    match packs::missing_feature(id) {
        Some(f) => Err(err("commands.datapack.enable.failed.no_flags", &[id, f])),
        None => Ok(()),
    }
}

fn enable(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("name")?;
    pack(c, id, true)?;
    let mut ids = c.cmds.packs.enabled().to_vec();
    let at = if let Some(existing) = a.opt_str("existing") {
        pack(c, existing, false)?;
        let i = ids.iter().position(|x| x == existing).unwrap_or(0);
        i + a.has("after") as usize
    } else if a.has("first") || (id == packs::VANILLA && !a.has("last")) {
        // 原版的包默认放在最下面（`VANILLA_SELECTION_CONFIG`）
        0
    } else {
        ids.len()
    };
    ids.insert(at, id.to_string());
    apply(c, s, "commands.datapack.modify.enable", id, ids)
}

fn disable(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("name")?;
    pack(c, id, false)?;
    let ids = c.cmds.packs.enabled().iter().filter(|x| *x != id).cloned().collect();
    apply(c, s, "commands.datapack.modify.disable", id, ids)
}

/// 反馈、换名单、重读（`ReloadCommand.reloadPacks`）。
fn apply(c: &mut Ctx, s: &Source, key: &'static str, id: &str, ids: Vec<String>) -> Res<i32> {
    let n = ids.len() as i32;
    let shown = link(c, id);
    c.success(s, key, &[&shown]);
    c.cmds.packs.set(ids);
    let hooks = c.host.level().hooks.clone();
    c.cmds.read_packs(&hooks);
    Ok(n)
}

/// `Pack.getChatLink`
fn link(c: &Ctx, id: &str) -> String {
    let name = match packs::source_key(id) {
        Some(k) => c.host.translate("pack.nameAndSource", &[id.to_string(), c.host.translate(k, &[])]),
        None => id.to_string(),
    };
    format!("[{name}]")
}

fn list_available(c: &mut Ctx, s: &Source) -> i32 {
    c.cmds.packs.scan();
    let ids: Vec<String> = c.cmds.packs.unselected().map(str::to_string).collect();
    list(c, s, &ids, ["commands.datapack.list.available.none", "commands.datapack.list.available.success"])
}

fn list_enabled(c: &mut Ctx, s: &Source) -> i32 {
    c.cmds.packs.scan();
    let ids = c.cmds.packs.enabled().to_vec();
    list(c, s, &ids, ["commands.datapack.list.enabled.none", "commands.datapack.list.enabled.success"])
}

fn list(c: &mut Ctx, s: &Source, ids: &[String], [none, some]: [&'static str; 2]) -> i32 {
    if ids.is_empty() {
        c.success(s, none, &[]);
    } else {
        let names: Vec<String> = ids.iter().map(|id| link(c, id)).collect();
        c.success(s, some, &[&ids.len().to_string(), &names.join(", ")]);
    }
    ids.len() as i32
}

fn create(c: &mut Ctx, s: &Source, a: &Args) -> Res<i32> {
    let id = a.str("id")?;
    let t = a.tag("description")?;
    // 有选择器、分数这些的先算出来；算不出来先报这个
    let (text, _) = component::resolve(c, s, t)?;
    if !valid_segment(id) {
        return Err(err("commands.datapack.create.invalid_name", &[id]));
    }
    if !portable(id) {
        return Err(err("commands.datapack.create.invalid_full_name", &[id]));
    }
    let failed = || err("commands.datapack.create.io_failure", &[id]);
    let dir = c.cmds.packs.dir().ok_or_else(failed)?.to_path_buf();
    let root = dir.join(id);
    // 链接断了的也算已经有了
    if root.symlink_metadata().is_ok() {
        return Err(err("commands.datapack.create.already_exists", &[id]));
    }
    let description = json_of(t).unwrap_or(Value::String(text));
    write(&dir, &root, description).map_err(|e| {
        world::log::warn(format!("建不了数据包 {id}：{e}"));
        failed()
    })?;
    c.success(s, "commands.datapack.create.success", &[id]);
    Ok(1)
}

fn write(dir: &Path, root: &Path, description: Value) -> std::io::Result<()> {
    // 新世界还没有 datapacks 目录（原版打开世界时就建好）
    std::fs::create_dir_all(dir)?;
    std::fs::create_dir(root)?;
    std::fs::create_dir(root.join("data"))?;
    let (major, minor) = DATA_PACK.split_once('.').unwrap_or((DATA_PACK, "0"));
    let [major, minor] = [major, minor].map(|n| n.parse::<u32>().unwrap_or(0));
    // `PackFormat.BOTTOM_CODEC`、`TOP_CODEC`：次版本是默认的就只写主版本
    let min = if minor == 0 { json!(major) } else { json!([major, minor]) };
    let meta = json!({ "pack": { "description": description, "min_format": min, "max_format": major } });
    std::fs::write(root.join("pack.mcmeta"), serde_json::to_string_pretty(&meta)?)
}

/// 文字组件原样写成 json；里面有要当场算的（选择器、分数、NBT）是 None。
fn json_of(t: &Tag) -> Option<Value> {
    Some(match t {
        Tag::Byte(n) => json!(*n != 0),
        Tag::Short(n) => json!(n),
        Tag::Int(n) => json!(n),
        Tag::Long(n) => json!(n),
        Tag::Float(n) => json!(n),
        Tag::Double(n) => json!(n),
        Tag::String(v) => json!(v),
        Tag::ByteArray(l) => json!(l),
        Tag::IntArray(l) => json!(l),
        Tag::LongArray(l) => json!(l),
        Tag::List(l) => Value::Array(l.iter().map(json_of).collect::<Option<_>>()?),
        Tag::Compound(m) => {
            if ["selector", "score", "nbt"].iter().any(|k| m.get(*k).is_some()) {
                return None;
            }
            // 只有字的写成一个字符串（`tryCollapseToString`）
            if let (1, Some(Tag::String(v))) = (m.iter().count(), m.get("text")) {
                return Some(json!(v));
            }
            Value::Object(m.iter().map(|(k, v)| Some((k.to_string(), json_of(v)?))).collect::<Option<_>>()?)
        }
    })
}

/// `FileUtil.isValidPathSegment`
fn valid_segment(s: &str) -> bool {
    !matches!(s, "" | "." | "..") && s.bytes().all(|b| matches!(b, b'-' | b'.' | b'_' | b'a'..=b'z' | b'0'..=b'9'))
}

/// `FileUtil.isPathPartPortable`：不是 Windows 保留的名字，不以点结尾。
fn portable(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or(s).to_ascii_uppercase();
    let numbered = |p: &str| stem.strip_prefix(p).is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']));
    !(s.ends_with('.') || matches!(stem.as_str(), "COM" | "CLOCK$" | "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT"))
}
