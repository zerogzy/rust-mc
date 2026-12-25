//! 文字组件，照原版 26.3 `network/chat/ComponentSerialization`、`network/chat/contents/*` 的写法（design.md D9）。
//! 支持 `text`、`translate`、`with`、`fallback`、`score`、`selector`、`nbt` 配 `storage`、`extra`、`color`；
//! 变成一行字和一种颜色，别的样式忽略。

use super::args::Holder;
use super::exec::Ctx;
use super::function::TagBook;
use super::nbt::{Compound, Tag};
use super::path::NbtPath;
use super::selector::{self, Selector};
use super::source::Source;
use super::tree::Missing;
use super::{entity, err};
use crate::hooks::command::CommandError;
use crate::hooks::command::reader::Reader;

type Res<T> = Result<T, CommandError>;

/// `ChatFormatting`、`TextColor` 的颜色名和 `#rrggbb`。
pub(crate) fn color(s: &str) -> Option<u32> {
    if let Some(h) = s.strip_prefix('#') {
        return (h.len() <= 6 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| u32::from_str_radix(h, 16).ok())?;
    }
    Some(match s {
        "black" => 0x000000,
        "dark_blue" => 0x0000AA,
        "dark_green" => 0x00AA00,
        "dark_aqua" => 0x00AAAA,
        "dark_red" => 0xAA0000,
        "dark_purple" => 0xAA00AA,
        "gold" => 0xFFAA00,
        "gray" => 0xAAAAAA,
        "dark_gray" => 0x555555,
        "blue" => 0x5555FF,
        "green" => 0x55FF55,
        "aqua" => 0x55FFFF,
        "red" => 0xFF5555,
        "light_purple" => 0xFF55FF,
        "yellow" => 0xFFFF55,
        "white" => 0xFFFFFF,
        _ => return None,
    })
}

/// 解析时检查写法，记下支持不了的。不合格时返回原因。
pub(crate) fn check(t: &Tag, missing: &mut Missing) -> Result<(), String> {
    match t {
        Tag::String(_) => Ok(()),
        Tag::List(l) if !l.is_empty() => l.iter().try_for_each(|t| check(t, missing)),
        Tag::Compound(c) => {
            let text = |k: &str| c.get(k).is_some_and(|v| v.as_str().is_some());
            if text("nbt") {
                if !["storage", "entity", "block"].iter().any(|k| text(k)) {
                    return Err(format!("nbt 组件要有 storage、entity 或 block：{t}"));
                }
            } else if c.contains_key("object") || c.contains_key("keybind") {
                missing.ignored.push("文字组件的 keybind、object".into());
            } else if let Some(s) = c.get("score") {
                let s = s.as_compound().filter(|s| ["name", "objective"].iter().all(|k| s.get(*k).is_some_and(|v| v.as_str().is_some())));
                s.ok_or("score 要有 name 和 objective")?;
            } else if !["text", "translate", "selector"].iter().any(|k| text(k)) {
                return Err(format!("看不出是哪种组件：{t}"));
            }
            if let Some(s) = c.get("color") {
                s.as_str().and_then(color).ok_or_else(|| format!("没有颜色 {s}"))?;
            }
            for k in ["extra", "with"] {
                match c.get(k) {
                    None => {}
                    Some(Tag::List(l)) => l.iter().filter(|t| k == "extra" || !plain(t)).try_for_each(|t| check(t, missing))?,
                    Some(_) => return Err(format!("{k} 要是列表")),
                }
            }
            Ok(())
        }
        _ => Err(format!("不是文字组件：{t}")),
    }
}

/// `translate` 的参数可以直接写数。
fn plain(t: &Tag) -> bool {
    t.as_f64().is_some()
}

/// 变成 (字, 第一个颜色)（`ComponentUtils.updateForEntity`）。
pub(crate) fn resolve(c: &mut Ctx, s: &Source, t: &Tag) -> Res<(String, Option<u32>)> {
    let mut out = (String::new(), None);
    add(c, s, t, &mut out, 0)?;
    Ok(out)
}

/// `ComponentUtils.DECORATED_RESOLVE_DEPTH_LIMIT`
const MAX_DEPTH: usize = 100;

fn add(c: &mut Ctx, s: &Source, t: &Tag, out: &mut (String, Option<u32>), depth: usize) -> Res<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    match t {
        Tag::String(v) => out.0.push_str(v),
        Tag::List(l) => l.iter().try_for_each(|t| add(c, s, t, out, depth + 1))?,
        Tag::Compound(m) => {
            if out.1.is_none() {
                out.1 = m.get("color").and_then(Tag::as_str).and_then(color);
            }
            let body = content(c, s, m, out, depth)?;
            out.0.push_str(&body);
            if let Some(Tag::List(l)) = m.get("extra") {
                l.iter().try_for_each(|t| add(c, s, t, out, depth + 1))?;
            }
        }
        // interpret 出来的数
        t => out.0.push_str(&t.to_string()),
    }
    Ok(())
}

fn content(c: &mut Ctx, s: &Source, m: &Compound, out: &mut (String, Option<u32>), depth: usize) -> Res<String> {
    let text = |k: &str| m.get(k).and_then(Tag::as_str);
    if let Some(v) = text("text") {
        return Ok(v.to_string());
    }
    if let Some(key) = text("translate") {
        let mut args = Vec::new();
        if let Some(Tag::List(l)) = m.get("with") {
            for t in l {
                let mut one = (String::new(), out.1);
                if plain(t) {
                    one.0 = number(t);
                } else {
                    add(c, s, t, &mut one, depth + 1)?;
                }
                out.1 = one.1;
                args.push(one.0);
            }
        }
        let shown = c.host.translate(key, &args);
        // 没有这个键时用 fallback
        return Ok(match text("fallback") {
            Some(f) if shown == key => f.to_string(),
            _ => shown,
        });
    }
    if let Some(sel) = text("selector") {
        let found = parse_selector(sel)?.find(c.cmds, c.host, s, false)?;
        let names: Vec<String> = found.into_iter().map(|e| entity::display_name(c.cmds, c.host, e)).collect();
        return Ok(names.join(&separator(c, s, m, depth)?));
    }
    if let Some(score) = m.get("score").and_then(Tag::as_compound) {
        let get = |k: &str| score.get(k).and_then(Tag::as_str).unwrap_or_default();
        let holder = match get("name") {
            n if n.starts_with('@') => Holder::Target(std::sync::Arc::new(parse_selector(n)?)),
            n => Holder::Name(n.to_string()),
        };
        let name = match c.holder_optional(s, &holder)?.as_slice() {
            [] => get("name").to_string(),
            [one] => one.to_string(),
            _ => return Err(err("argument.entity.toomany", &[])),
        };
        return Ok(c.cmds.scoreboard.get(&name, get("objective")).map_or(String::new(), |v| v.to_string()));
    }
    if let Some(path) = text("nbt") {
        // 来源（`StorageDataSource`、`EntityDataSource`、`BlockDataSource`）：每个来源一份 NBT，路径在每份里各取
        let roots: Vec<Tag> = if let Some(id) = text("storage") {
            c.cmds.storage.get(&super::full_id(id)).cloned().into_iter().collect()
        } else if let Some(sel) = text("entity") {
            let found = parse_selector(sel)?.find(c.cmds, c.host, s, false)?;
            found.into_iter().filter_map(|e| super::entity_nbt::for_test(c.cmds, c.host, e)).map(Tag::Compound).collect()
        } else if let Some(pos) = text("block") {
            let chars: Vec<char> = pos.chars().collect();
            let p = super::coords::read(&mut Reader { text: &chars, cursor: 0 }, true, false)?.block(s, c.host);
            let mut got = None;
            if c.host.view().loaded(p.x >> 4, p.z >> 4) {
                c.host.edit(&mut |e| got = super::block_nbt::save(e, p));
            }
            got.map(Tag::Compound).into_iter().collect()
        } else {
            Vec::new()
        };
        let Ok(path) = NbtPath::parse(path) else { return Ok(String::new()) };
        let found: Vec<Tag> = roots.iter().filter_map(|root| path.get(root).ok()).flatten().collect();
        let mut parts = Vec::new();
        for t in found {
            if m.get("interpret").is_some_and(|v| v.as_f64() == Some(1.0)) {
                let mut one = (String::new(), out.1);
                add(c, s, &t, &mut one, depth + 1)?;
                out.1 = one.1;
                parts.push(one.0);
            } else {
                // 字符串也带引号（TextComponentTagVisitor.visitString）
                parts.push(t.to_string());
            }
        }
        return Ok(parts.join(&separator(c, s, m, depth)?));
    }
    Ok(String::new())
}

/// 几个名字之间的分隔（`ComponentUtils.DEFAULT_SEPARATOR_TEXT`）。
fn separator(c: &mut Ctx, s: &Source, m: &Compound, depth: usize) -> Res<String> {
    let Some(t) = m.get("separator") else { return Ok(", ".into()) };
    let mut one = (String::new(), None);
    add(c, s, t, &mut one, depth + 1)?;
    Ok(one.0)
}

fn number(t: &Tag) -> String {
    t.to_string().trim_end_matches(['b', 's', 'L', 'f', 'd']).to_string()
}

fn parse_selector(s: &str) -> Res<Selector> {
    let text: Vec<char> = s.chars().collect();
    let mut missing = Missing::default();
    let sel = selector::read(&mut Reader { text: &text, cursor: 0 }, &TagBook::default(), &mut missing)?;
    match missing.fatal.first() {
        Some(m) => Err(err("command.exception", &[&format!("还没有：{m}")])),
        None => Ok(sel),
    }
}
