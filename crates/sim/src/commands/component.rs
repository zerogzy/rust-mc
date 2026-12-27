//! 文字组件，照原版 26.3 `network/chat/ComponentSerialization`、`network/chat/contents/*` 的写法（design.md D9）。
//! 支持 `text`、`translate`、`with`、`fallback`、`score`、`selector`、`nbt` 配 `storage`、`extra`、`color`；
//! 变成几段字、各带一种颜色（[`Line`]），别的样式忽略。

use super::args::Holder;
use super::dialog::Action;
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
use serde::{Deserialize, Serialize};
use std::ops::Range;

type Res<T> = Result<T, CommandError>;

/// 解析好的一行：几段字，各自的颜色 `0xRRGGBB`，None 是跟着外面的（openspec 变更 commands-scoreboard design.md D1）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "Stored")]
pub struct Line(pub Vec<(String, Option<u32>)>);

/// 存档里的样子；旧存档的名字只是一个字符串。
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    Plain(String),
    Runs(Vec<(String, Option<u32>)>),
}

impl From<Stored> for Line {
    fn from(s: Stored) -> Self {
        match s {
            Stored::Plain(s) => Line::from(s),
            Stored::Runs(v) => Line(v),
        }
    }
}

impl From<String> for Line {
    fn from(s: String) -> Self {
        Line(vec![(s, None)])
    }
}

impl std::fmt::Display for Line {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        self.0.iter().try_for_each(|r| f.write_str(&r.0))
    }
}

impl Line {
    fn push(&mut self, s: &str, color: Option<u32>) {
        match self.0.last_mut() {
            _ if s.is_empty() => {}
            Some(last) if last.1 == color => last.0.push_str(s),
            _ => self.0.push((s.to_string(), color)),
        }
    }

    pub fn append(&mut self, other: &Line) {
        other.0.iter().for_each(|(s, c)| self.push(s, *c));
    }

    /// 没有颜色的段换成这个颜色（`Component.withColor` 套在外层）。
    pub fn tinted(mut self, color: Option<u32>) -> Self {
        self.0.iter_mut().for_each(|r| r.1 = r.1.or(color));
        self
    }

    /// 第一个颜色：只能用一种颜色的地方（聊天栏、标题）用。
    pub fn color(&self) -> Option<u32> {
        self.0.iter().find_map(|r| r.1)
    }
}

/// `ChatFormatting`、`TextColor` 的颜色名和 `#rrggbb`。
pub(crate) fn color(s: &str) -> Option<u32> {
    if let Some(h) = s.strip_prefix('#') {
        return (h.len() <= 6 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| u32::from_str_radix(h, 16).ok())?;
    }
    COLORS.iter().find(|c| c.0 == s).map(|c| c.1)
}

/// 16 种有名字的颜色（`ChatFormatting`、`TeamColor`）。
pub(crate) const COLORS: [(&str, u32); 16] = [
    ("black", 0x000000),
    ("dark_blue", 0x0000AA),
    ("dark_green", 0x00AA00),
    ("dark_aqua", 0x00AAAA),
    ("dark_red", 0xAA0000),
    ("dark_purple", 0xAA00AA),
    ("gold", 0xFFAA00),
    ("gray", 0xAAAAAA),
    ("dark_gray", 0x555555),
    ("blue", 0x5555FF),
    ("green", 0x55FF55),
    ("aqua", 0x55FFFF),
    ("red", 0xFF5555),
    ("light_purple", 0xFF55FF),
    ("yellow", 0xFFFF55),
    ("white", 0xFFFFFF),
];

pub(crate) const COLOR_NAMES: &[&str] = &{
    let mut names = [""; COLORS.len()];
    let mut i = 0;
    while i < COLORS.len() {
        names[i] = COLORS[i].0;
        i += 1;
    }
    names
};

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
    let line = resolve_line(c, s, t)?;
    Ok((line.to_string(), line.color()))
}

/// 同 [`resolve`]，算给 `reader` 看：分数的名字写 `*` 时是他（`withEntityOverride`）。
pub(crate) fn resolve_for(c: &mut Ctx, s: &Source, t: &Tag, reader: entity::EntityId) -> Res<(String, Option<u32>)> {
    let before = c.reader.replace(reader);
    let r = resolve(c, s, t);
    c.reader = before;
    r
}

/// 同 [`resolve`]，每段留着自己的颜色。
pub(crate) fn resolve_line(c: &mut Ctx, s: &Source, t: &Tag) -> Res<Line> {
    let mut out = Line::default();
    add(c, s, t, &mut out, None, 0)?;
    Ok(out)
}

/// `ComponentUtils.DECORATED_RESOLVE_DEPTH_LIMIT`
const MAX_DEPTH: usize = 100;

fn own_color(t: &Tag) -> Option<u32> {
    t.as_compound()?.get("color")?.as_str().and_then(color)
}

/// `outer`：外层的颜色，自己没写时用它。
fn add(c: &mut Ctx, s: &Source, t: &Tag, out: &mut Line, outer: Option<u32>, depth: usize) -> Res<()> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    match t {
        Tag::String(v) => out.push(v, outer),
        // 第一个是后面几个的外层
        Tag::List(l) => {
            let color = l.first().and_then(own_color).or(outer);
            l.iter().try_for_each(|t| add(c, s, t, out, color, depth + 1))?;
        }
        Tag::Compound(m) => {
            let color = own_color(t).or(outer);
            let body = content(c, s, m, color, depth)?;
            out.append(&body.tinted(color));
            if let Some(Tag::List(l)) = m.get("extra") {
                l.iter().try_for_each(|t| add(c, s, t, out, color, depth + 1))?;
            }
        }
        // interpret 出来的数
        t => out.push(&t.to_string(), outer),
    }
    Ok(())
}

fn content(c: &mut Ctx, s: &Source, m: &Compound, color: Option<u32>, depth: usize) -> Res<Line> {
    let text = |k: &str| m.get(k).and_then(Tag::as_str);
    if let Some(v) = text("text") {
        return Ok(v.to_string().into());
    }
    if let Some(key) = text("translate") {
        let mut args = Vec::new();
        // 参数里的颜色：语言表填好以后分不出哪段是谁的，整行用第一个
        let mut inner = None;
        if let Some(Tag::List(l)) = m.get("with") {
            for t in l {
                if plain(t) {
                    args.push(number(t));
                    continue;
                }
                let mut one = Line::default();
                add(c, s, t, &mut one, color, depth + 1)?;
                inner = inner.or(one.color());
                args.push(one.to_string());
            }
        }
        let shown = c.host.translate(key, &args);
        // 没有这个键时用 fallback
        let shown = match text("fallback") {
            Some(f) if shown == key => f.to_string(),
            _ => shown,
        };
        return Ok(Line(vec![(shown, color.or(inner))]));
    }
    if let Some(sel) = text("selector") {
        let found = parse_selector(sel)?.find(c.cmds, c.host, s, false)?;
        let names: Vec<String> = found.into_iter().map(|e| entity::display_name(c.cmds, c.host, e)).collect();
        return Ok(names.join(&separator(c, s, m, depth)?).into());
    }
    if let Some(score) = m.get("score").and_then(Tag::as_compound) {
        let get = |k: &str| score.get(k).and_then(Tag::as_str).unwrap_or_default();
        let holder = match get("name") {
            n if n.starts_with('@') => Holder::Target(std::sync::Arc::new(parse_selector(n)?)),
            n => Holder::Name(n.to_string()),
        };
        let name = match (c.reader, get("name")) {
            (Some(e), "*") => c.cmds.scoreboard_name(c.host, e),
            _ => match c.holder_optional(s, &holder)?.as_slice() {
                [] => get("name").to_string(),
                [one] => one.to_string(),
                _ => return Err(err("argument.entity.toomany", &[])),
            },
        };
        return Ok(c.cmds.scoreboard.get(&name, get("objective")).map_or(String::new(), |v| v.to_string()).into());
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
        let Ok(path) = NbtPath::parse(path) else { return Ok(Line::default()) };
        let found: Vec<Tag> = roots.iter().filter_map(|root| path.get(root).ok()).flatten().collect();
        let mut line = Line::default();
        for (i, t) in found.into_iter().enumerate() {
            if i > 0 {
                line.push(&separator(c, s, m, depth)?, color);
            }
            if m.get("interpret").is_some_and(|v| v.as_f64() == Some(1.0)) {
                add(c, s, &t, &mut line, color, depth + 1)?;
            } else {
                // 字符串也带引号（TextComponentTagVisitor.visitString）
                line.push(&t.to_string(), color);
            }
        }
        return Ok(line);
    }
    Ok(Line::default())
}

/// 几个名字之间的分隔（`ComponentUtils.DEFAULT_SEPARATOR_TEXT`）。
fn separator(c: &mut Ctx, s: &Source, m: &Compound, depth: usize) -> Res<String> {
    let Some(t) = m.get("separator") else { return Ok(", ".into()) };
    let mut one = Line::default();
    add(c, s, t, &mut one, None, depth + 1)?;
    Ok(one.to_string())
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

/// 画在客户端界面上的组件（对话框里的），照原版不先解析：选择器原样写出来，分数和 NBT 是空的。
pub fn shown(t: &Tag, translate: &dyn Fn(&str, &[String]) -> String) -> Line {
    clickable(t, translate).0
}

/// 同上，还有第几个字到第几个字点了做什么（`Style.clickEvent`）。
pub fn clickable(t: &Tag, translate: &dyn Fn(&str, &[String]) -> String) -> (Line, Vec<(Range<usize>, Action)>) {
    let mut out = Shown::default();
    show(t, translate, &mut out, Look { color: None, click: None }, 0);
    (out.line, out.clicks)
}

#[derive(Default)]
struct Shown {
    line: Line,
    chars: usize,
    clicks: Vec<(Range<usize>, Action)>,
}

/// 从外层继承的样子。
#[derive(Clone, Copy)]
struct Look<'a> {
    color: Option<u32>,
    click: Option<&'a Tag>,
}

impl<'a> Look<'a> {
    fn inside(self, t: &'a Tag) -> Self {
        Self { color: own_color(t).or(self.color), click: t.as_compound().and_then(|c| c.get("click_event")).or(self.click) }
    }
}

impl Shown {
    fn push(&mut self, s: &str, look: Look) {
        let from = self.chars;
        self.chars += s.chars().count();
        self.line.push(s, look.color);
        if let Some(Ok(a)) = look.click.map(Action::click) {
            self.clicks.push((from..self.chars, a));
        }
    }
}

fn show(t: &Tag, tr: &dyn Fn(&str, &[String]) -> String, out: &mut Shown, outer: Look, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    let m = match t {
        Tag::List(l) => {
            // 第一个是后面几个的外层
            let look = l.first().map_or(outer, |t| outer.inside(t));
            return l.iter().for_each(|t| show(t, tr, out, look, depth + 1));
        }
        Tag::Compound(m) => m,
        Tag::String(s) => return out.push(s, outer),
        t => return out.push(&number(t), outer),
    };
    let color = outer.inside(t);
    let text = |k: &str| m.get(k).and_then(Tag::as_str);
    if let Some(s) = text("text").or_else(|| text("selector")) {
        out.push(s, color);
    } else if let Some(key) = text("translate") {
        let args: Vec<String> = match m.get("with") {
            Some(Tag::List(l)) => l.iter().map(|t| shown(t, tr).to_string()).collect(),
            _ => Vec::new(),
        };
        let s = tr(key, &args);
        out.push(text("fallback").filter(|_| s == key).unwrap_or(&s), color);
    }
    if let Some(Tag::List(l)) = m.get("extra") {
        l.iter().for_each(|t| show(t, tr, out, color, depth + 1));
    }
}
