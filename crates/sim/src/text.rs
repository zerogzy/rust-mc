//! 给玩家看的文字（`network/chat/Component`、`Style`、`TranslatableContents`；openspec 变更 net-text，design.md D1）。
//! 语言键一直留到客户端才翻译，服务端只在写控制台、日志、文件时 [`Text::render`]。没有点击、悬停、插入。

use crate::commands::nbt::Tag;
use crate::commands::text_color;
use crate::item::Stack;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value, json};
use std::borrow::Cow;

/// 语言键和参数换成字；没有这个键时返回键本身。
pub type Tr<'a> = &'a dyn Fn(&str, &[String]) -> String;

/// 文字的颜色（`ChatFormatting`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatFormatting {
    Black,
    DarkBlue,
    DarkGreen,
    DarkAqua,
    DarkRed,
    DarkPurple,
    Gold,
    Gray,
    DarkGray,
    Blue,
    Green,
    Aqua,
    Red,
    LightPurple,
    Yellow,
    White,
}

impl ChatFormatting {
    /// `getColor()`：0xRRGGBB。
    pub fn rgb(self) -> u32 {
        const RGB: [u32; 16] = [0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF, 0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF];
        RGB[self as usize]
    }
}

/// 样式（`Style`）；None 是没写，跟着外面的。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    /// `0xRRGGBB`。
    pub color: Option<u32>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underlined: Option<bool>,
    pub strikethrough: Option<bool>,
    /// 随机字。
    pub obfuscated: Option<bool>,
}

impl Style {
    pub fn color(rgb: u32) -> Self {
        Self { color: Some(rgb), ..Self::default() }
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// 自己没写的用外面的（`Style.applyTo`）。
    pub fn over(self, outer: Self) -> Self {
        Self {
            color: self.color.or(outer.color),
            bold: self.bold.or(outer.bold),
            italic: self.italic.or(outer.italic),
            underlined: self.underlined.or(outer.underlined),
            strikethrough: self.strikethrough.or(outer.strikethrough),
            obfuscated: self.obfuscated.or(outer.obfuscated),
        }
    }

    fn flags(&self) -> [(&'static str, Option<bool>); 5] {
        [("bold", self.bold), ("italic", self.italic), ("underlined", self.underlined), ("strikethrough", self.strikethrough), ("obfuscated", self.obfuscated)]
    }

    /// 文字组件上写的样式；不认识的颜色当没写。
    pub(crate) fn of_tag(t: &Tag) -> Self {
        let Tag::Compound(c) = t else { return Self::default() };
        let flag = |k: &str| c.get(k).and_then(Tag::as_f64).map(|v| v != 0.0);
        Self {
            color: c.get("color").and_then(Tag::as_str).and_then(text_color),
            bold: flag("bold"),
            italic: flag("italic"),
            underlined: flag("underlined"),
            strikethrough: flag("strikethrough"),
            obfuscated: flag("obfuscated"),
        }
    }
}

/// 一段文字（`Component`）。没有 `Display`：要变成字得说清楚用谁的语言。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Text {
    Literal(String),
    /// 语言键和参数。
    Translatable { key: Cow<'static, str>, args: Vec<String> },
    /// 同上，参数本身也是文字。
    TranslatableWith { key: Cow<'static, str>, args: Vec<Text> },
    /// 接在一起的几段。
    Joined(Vec<Text>),
    /// 有样式的，用 [`Text::color`]、[`Text::styled`] 建。
    Styled { style: Style, text: Box<Text> },
    /// `text` 是语言键；没有这个键时拿 `fallback` 当译文，照样填参数（`TranslatableContents.fallback`）。
    OrElse { text: Box<Text>, fallback: String },
    /// 物品的名字（`ItemStack.getHoverName`）。
    ItemName(Stack),
}

/// 几样东西各变成一段 [`Text`]。
#[macro_export]
macro_rules! texts {
    ($($e:expr),* $(,)?) => { vec![$($crate::text::Text::from($e)),*] };
}

impl From<String> for Text {
    fn from(s: String) -> Self {
        Self::Literal(s)
    }
}

impl From<&String> for Text {
    fn from(s: &String) -> Self {
        Self::Literal(s.clone())
    }
}

impl From<&str> for Text {
    fn from(s: &str) -> Self {
        Self::Literal(s.into())
    }
}

impl From<&Text> for Text {
    fn from(t: &Text) -> Self {
        t.clone()
    }
}

impl From<i32> for Text {
    fn from(n: i32) -> Self {
        Self::Literal(n.to_string())
    }
}

impl From<usize> for Text {
    fn from(n: usize) -> Self {
        Self::Literal(n.to_string())
    }
}

impl Default for Text {
    fn default() -> Self {
        Self::Literal(String::new())
    }
}

/// 参数在译文里的位置；译文里不会有这个字符。
const MARK: char = '\0';

impl Text {
    pub fn literal(s: impl Into<String>) -> Self {
        Self::Literal(s.into())
    }

    pub fn translatable(key: &'static str, args: &[&str]) -> Self {
        Self::Translatable { key: key.into(), args: args.iter().map(|s| s.to_string()).collect() }
    }

    /// 没有参数的语言键，运行时才知道是哪个。
    pub fn key(key: impl Into<Cow<'static, str>>) -> Self {
        Self::Translatable { key: key.into(), args: Vec::new() }
    }

    /// 参数是文字的；全是原文时和 [`Self::translatable`] 一样。
    pub fn with(key: impl Into<Cow<'static, str>>, args: Vec<Text>) -> Self {
        let key = key.into();
        if args.iter().all(|a| matches!(a, Text::Literal(_))) {
            let args = args.into_iter().map(|a| if let Text::Literal(s) = a { s } else { unreachable!() }).collect();
            return Self::Translatable { key, args };
        }
        Self::TranslatableWith { key, args }
    }

    /// 几段接起来，空的不要。
    pub fn joined(parts: Vec<Text>) -> Self {
        let mut parts: Vec<Text> = parts.into_iter().filter(|p| !p.is_empty()).collect();
        match parts.len() {
            0 => Self::default(),
            1 => parts.remove(0),
            _ => Self::Joined(parts),
        }
    }

    /// 几个名字用 `, ` 隔开（`ComponentUtils.formatList`）。
    pub fn list(names: impl IntoIterator<Item = Text>) -> Self {
        Self::separated(names, &", ".into())
    }

    pub fn separated(names: impl IntoIterator<Item = Text>, by: &Text) -> Self {
        let mut parts = Vec::new();
        for (i, n) in names.into_iter().enumerate() {
            if i > 0 {
                parts.push(by.clone());
            }
            parts.push(n);
        }
        Self::joined(parts)
    }

    /// `[文字]`（`ComponentUtils.wrapInSquareBrackets`）。
    pub fn bracketed(self) -> Self {
        Self::joined(vec!["[".into(), self, "]".into()])
    }

    /// `withStyle(ChatFormatting)`。
    pub fn color(self, color: ChatFormatting) -> Self {
        self.styled(Style::color(color.rgb()))
    }

    /// `color` 是 None 时不变。
    pub fn tinted(self, color: Option<u32>) -> Self {
        self.styled(Style { color, ..Style::default() })
    }

    pub fn styled(self, style: Style) -> Self {
        if style.is_empty() { self } else { Self::Styled { style, text: Box::new(self) } }
    }

    fn is_empty(&self) -> bool {
        matches!(self, Self::Literal(s) if s.is_empty())
    }

    /// 最外面那层的颜色（0xRRGGBB）；没有是 None。
    pub fn outer_color(&self) -> Option<u32> {
        if let Self::Styled { style, .. } = self { style.color } else { None }
    }

    /// 去掉外面的样式。
    pub(crate) fn plain(&self) -> &Text {
        if let Self::Styled { text, .. } = self { text.plain() } else { self }
    }

    /// 变成字。
    pub fn render(&self, tr: Tr) -> String {
        self.runs(tr).into_iter().map(|r| r.0).collect()
    }

    /// 变成几段字，各带自己的样式；样式一样的连成一段。
    pub fn runs(&self, tr: Tr) -> Vec<(String, Style)> {
        let mut out = Vec::new();
        self.walk(tr, Style::default(), None, &mut out);
        out
    }

    fn walk(&self, tr: Tr, style: Style, fallback: Option<&str>, out: &mut Vec<(String, Style)>) {
        match self {
            Self::Literal(s) => push(out, s, style),
            Self::Translatable { key, args } => push(out, &template(tr, key, args, fallback), style),
            Self::TranslatableWith { key, args } => {
                let holes: Vec<String> = args.iter().enumerate().map(|(i, a)| if let Self::Literal(s) = a { s.clone() } else { format!("{MARK}{i}{MARK}") }).collect();
                // 单数的是参数的编号
                for (k, part) in template(tr, key, &holes, fallback).split(MARK).enumerate() {
                    match part.parse::<usize>().ok().filter(|_| k % 2 == 1).and_then(|i| args.get(i)) {
                        Some(a) => a.walk(tr, style, None, out),
                        None => push(out, part, style),
                    }
                }
            }
            Self::Joined(v) => v.iter().for_each(|t| t.walk(tr, style, None, out)),
            Self::Styled { style: own, text } => text.walk(tr, own.over(style), fallback, out),
            Self::OrElse { text, fallback } => text.walk(tr, style, Some(fallback), out),
            Self::ItemName(s) => match crate::components::name_text(s) {
                Some(t) => t.walk(tr, style, None, out),
                None => {
                    let named = ["item", "block"].iter().find_map(|kind| {
                        let key = item_key(kind, s.name());
                        Some(tr(&key, &[])).filter(|t| *t != key)
                    });
                    push(out, &named.unwrap_or_else(|| s.name().to_string()), style);
                }
            },
        }
    }

    /// 客户端用：服务端不知道一种物品是不是方块，都发 `item.…`，没有这一条时查 `block.…`；有的生物没有自己的名字，
    /// 用刷怪蛋的。写了备用文字的不动。
    pub fn named(self, tr: Tr) -> Self {
        match self {
            Self::Translatable { key, args } if args.is_empty() && (key.starts_with("item.") || key.starts_with("entity.")) => match other_name(&key, tr) {
                Some(s) => Self::Literal(s),
                None => Self::Translatable { key, args },
            },
            Self::TranslatableWith { key, args } => Self::TranslatableWith { key, args: args.into_iter().map(|a| a.named(tr)).collect() },
            Self::Joined(v) => Self::Joined(v.into_iter().map(|t| t.named(tr)).collect()),
            Self::Styled { style, text } => Self::Styled { style, text: Box::new(text.named(tr)) },
            t => t,
        }
    }

    /// 文字组件（`ComponentSerialization.CODEC`）。选择器、分数、NBT 要执行者才算得出来，这里是空的。
    pub fn of_tag(t: &Tag) -> Self {
        let never = &mut |_: &crate::commands::nbt::Compound, _: usize| Ok::<_, std::convert::Infallible>(None);
        match build(t, never, 0) {
            Ok(t) => t,
            Err(e) => match e {},
        }
    }

    /// 同 [`Self::of_tag`]，从 JSON 读。
    pub fn of_json(v: &Value) -> Self {
        Self::of_tag(&crate::components::of_json(v))
    }

    /// 写成文字组件的 JSON，[`Self::of_tag`] 的反面。
    pub fn to_json(&self) -> Value {
        match self {
            Self::Literal(s) => json!(s),
            t => Value::Object(t.object()),
        }
    }

    fn object(&self) -> Map<String, Value> {
        let o = |v: Value| if let Value::Object(m) = v { m } else { Map::new() };
        match self {
            Self::Literal(s) => o(json!({ "text": s })),
            Self::Translatable { key, args } if args.is_empty() => o(json!({ "translate": key })),
            Self::Translatable { key, args } => o(json!({ "translate": key, "with": args })),
            Self::TranslatableWith { key, args } => o(json!({ "translate": key, "with": args.iter().map(Text::to_json).collect::<Vec<_>>() })),
            Self::Joined(v) => o(json!({ "text": "", "extra": v.iter().map(Text::to_json).collect::<Vec<_>>() })),
            Self::Styled { style, text } => {
                // 里面还有一层样式的不能写在同一处
                let mut m = if matches!(**text, Self::Styled { .. } | Self::ItemName(_)) { o(json!({ "text": "", "extra": [text.to_json()] })) } else { text.object() };
                if let Some(c) = style.color {
                    m.insert("color".into(), json!(format!("#{c:06X}")));
                }
                for (k, v) in style.flags() {
                    v.map(|v| m.insert(k.into(), json!(v)));
                }
                m
            }
            Self::OrElse { text, fallback } => {
                let mut m = text.object();
                m.insert("fallback".into(), json!(fallback));
                m
            }
            Self::ItemName(s) => crate::components::name_text(s).unwrap_or_else(|| Self::key(item_key("item", s.name()))).object(),
        }
    }
}

/// 照 `StringUtil.isAllowedChatCharacter`。
pub fn is_allowed_chat_character(c: char) -> bool {
    c != '§' && c >= ' ' && c != '\x7f'
}

/// 物品、方块的语言键（`Util.makeDescriptionId`）。
pub fn item_key(kind: &str, name: &str) -> String {
    let (ns, path) = name.split_once(':').unwrap_or(("minecraft", name));
    format!("{kind}.{ns}.{}", path.replace('/', "."))
}

fn push(out: &mut Vec<(String, Style)>, s: &str, style: Style) {
    match out.last_mut() {
        _ if s.is_empty() => {}
        // 自己写着 § 码的不接别的：码只管到这一段完（`StringDecomposer.iterateFormatted` 逐段来）
        Some(last) if last.1 == style && !last.0.contains('§') => last.0.push_str(s),
        _ => out.push((s.to_string(), style)),
    }
}

fn template(tr: Tr, key: &str, args: &[String], fallback: Option<&str>) -> String {
    match fallback {
        Some(f) if tr(key, &[]) == key => fill(f.to_string(), args),
        _ => tr(key, args),
    }
}

fn other_name(key: &str, tr: Tr) -> Option<String> {
    let has = |key: &str| Some(tr(key, &[])).filter(|s| s != key);
    if has(key).is_some() {
        return None;
    }
    if let Some(name) = key.strip_prefix("item.") {
        return Some(has(&format!("block.{name}")).unwrap_or_else(|| name.strip_prefix("minecraft.").unwrap_or(name).to_string()));
    }
    let egg = has(&format!("item.{}_spawn_egg", key.strip_prefix("entity.")?))?;
    Some(egg.trim_end_matches("刷怪蛋").trim_end_matches(" Spawn Egg").to_string())
}

/// 填参数：`%s` 依次换，`%1$s` 换第几个，`%%` 是 `%`；没有那个参数时原样留着（`TranslatableContents.decomposeTemplate`）。
pub fn fill(s: String, args: &[impl AsRef<str>]) -> String {
    let mut out = String::with_capacity(s.len());
    let mut next = 0;
    let mut rest = s.as_str();
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let nth = rest[..digits].parse::<usize>().ok().filter(|_| rest[digits..].starts_with("$s") || rest[digits..].starts_with("$d"));
        let (arg, len) = if rest.starts_with('%') {
            (Some("%"), 1)
        } else if rest.starts_with(['s', 'd']) {
            next += 1;
            (args.get(next - 1).map(AsRef::as_ref), 1)
        } else if let Some(n) = nth {
            (n.checked_sub(1).and_then(|n| args.get(n)).map(AsRef::as_ref), digits + 2)
        } else {
            (None, 0)
        };
        out.push_str(arg.unwrap_or("%"));
        rest = &rest[if arg.is_some() { len } else { 0 }..];
    }
    out + rest
}

/// `ComponentUtils.DECORATED_RESOLVE_DEPTH_LIMIT`
const MAX_DEPTH: usize = 100;

/// 文字组件变成 [`Text`]；要执行者才算得出来的内容交给 `live`，它不认的是空的。
pub(crate) fn build<E>(t: &Tag, live: &mut dyn FnMut(&crate::commands::nbt::Compound, usize) -> Result<Option<Text>, E>, depth: usize) -> Result<Text, E> {
    if depth > MAX_DEPTH {
        return Ok(Text::default());
    }
    let (style, parts) = pieces(t, live, depth)?;
    Ok(Text::joined(parts).styled(style))
}

/// 外面的样式，和里面依次的几段。
#[allow(clippy::type_complexity)]
fn pieces<E>(t: &Tag, live: &mut dyn FnMut(&crate::commands::nbt::Compound, usize) -> Result<Option<Text>, E>, depth: usize) -> Result<(Style, Vec<Text>), E> {
    let mut parts = Vec::new();
    match t {
        Tag::String(s) => parts.push(Text::from(s)),
        // 第一个是后面几个的外层
        Tag::List(l) => {
            let Some((first, rest)) = l.split_first() else { return Ok((Style::default(), parts)) };
            if depth >= MAX_DEPTH {
                return Ok((Style::default(), parts));
            }
            let (style, mut parts) = pieces(first, live, depth + 1)?;
            for t in rest {
                parts.push(build(t, live, depth + 1)?);
            }
            return Ok((style, parts));
        }
        Tag::Compound(m) => {
            let word = |k: &str| m.get(k).and_then(Tag::as_str);
            if let Some(s) = word("text") {
                parts.push(Text::from(s));
            } else if let Some(key) = word("translate") {
                let mut args = Vec::new();
                if let Some(Tag::List(l)) = m.get("with") {
                    for t in l {
                        args.push(build(t, live, depth + 1)?);
                    }
                }
                let text = Text::with(key.to_string(), args);
                parts.push(match word("fallback") {
                    Some(f) => Text::OrElse { text: Box::new(text), fallback: f.into() },
                    None => text,
                });
            } else if let Some(t) = live(m, depth)? {
                parts.push(t);
            }
            if let Some(Tag::List(l)) = m.get("extra") {
                for t in l {
                    parts.push(build(t, live, depth + 1)?);
                }
            }
        }
        // `with` 里可以直接写数
        t => parts.push(t.to_string().trim_end_matches(['b', 's', 'L', 'f', 'd']).into()),
    }
    Ok((Style::of_tag(t), parts))
}

/// 存档里是文字组件的 JSON。旧存档是一个字符串，或者 `[[字, 颜色]…]`。
impl Serialize for Text {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_json().serialize(s)
    }
}

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        if let Ok(runs) = Vec::<(String, Option<u32>)>::deserialize(&v) {
            return Ok(Self::joined(runs.into_iter().map(|(s, c)| Self::Literal(s).tinted(c)).collect()));
        }
        Ok(Self::of_tag(&crate::components::of_json(&v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tr(key: &str, args: &[String]) -> String {
        let s = match key {
            "ab" => "a %s b %s",
            "swap" => "%2$s-%1$s",
            "item.minecraft.stick" => "木棍",
            "block.minecraft.stone" => "石头",
            "item.minecraft.pig_spawn_egg" => "猪刷怪蛋",
            k => k,
        };
        fill(s.into(), args)
    }

    fn runs(t: &Text) -> Vec<(String, Style)> {
        t.runs(&tr)
    }

    const GRAY: Style = Style { color: Some(0xAAAAAA), italic: Some(true), bold: None, underlined: None, strikethrough: None, obfuscated: None };

    #[test]
    fn styled_arguments_keep_their_own_style() {
        let gold = Style::color(0xFFAA00);
        let t = Text::with("ab", vec![Text::from("x").styled(GRAY), 5.into()]).styled(gold);
        assert_eq!(runs(&t), [("a ".into(), gold), ("x".into(), GRAY), (" b 5".into(), gold)]);
        let t = Text::with("swap", vec![Text::from("x").styled(GRAY), Text::key("item.minecraft.stick")]);
        assert_eq!(runs(&t), [("木棍-".into(), Style::default()), ("x".into(), GRAY)]);
        // 里面写了不要的，不跟外面
        let off = Style { italic: Some(false), ..Style::default() };
        let t = Text::joined(vec!["一".into(), Text::from("二").styled(off), "三".into()]).styled(GRAY);
        assert_eq!(runs(&t).iter().map(|r| r.1.italic).collect::<Vec<_>>(), [Some(true), Some(false), Some(true)]);
    }

    #[test]
    fn fallback_is_a_template() {
        let or = |key: &'static str| Text::OrElse { text: Box::new(Text::with(key, vec![Text::from("x").styled(GRAY)])), fallback: "备用 %s".into() };
        assert_eq!(runs(&or("no.such")), [("备用 ".into(), Style::default()), ("x".into(), GRAY)]);
        assert_eq!(or("ab").render(&tr), "a x b %s");
    }

    #[test]
    fn names_fall_back_to_blocks_and_eggs() {
        let name = |k: &'static str| Text::key(k).named(&tr).render(&tr);
        assert_eq!(name("item.minecraft.stick"), "木棍");
        assert_eq!(name("item.minecraft.stone"), "石头");
        assert_eq!(name("item.minecraft.nope"), "nope");
        assert_eq!(name("item.some_mod.nope"), "some_mod.nope");
        assert_eq!(name("entity.minecraft.pig"), "猪");
        assert_eq!(name("entity.minecraft.nope"), "entity.minecraft.nope");
        // 自己写了备用的用自己的
        let own = Text::OrElse { text: Box::new(Text::key("item.x.y")), fallback: "自己的".into() };
        assert_eq!(own.named(&tr).render(&tr), "自己的");
    }

    #[test]
    fn json_round_trips() {
        let red = Style { color: Some(0xFF5555), bold: Some(true), italic: Some(false), underlined: Some(true), strikethrough: Some(true), obfuscated: Some(false) };
        let list = [
            Text::from("x"),
            Text::default(),
            Text::from("x").styled(red),
            Text::from("x").styled(red).styled(GRAY),
            Text::with("k", vec![Text::from("x").styled(red), "y".into()]),
            Text::with("k", vec!["y".into()]).styled(GRAY),
            Text::joined(vec!["a".into(), Text::key("b").styled(red)]).styled(GRAY),
            Text::OrElse { text: Box::new(Text::key("k")), fallback: "f %s".into() }.styled(red),
        ];
        for t in list {
            let saved = serde_json::to_value(&t).unwrap();
            assert_eq!(serde_json::from_value::<Text>(saved.clone()).unwrap(), t, "{saved}");
        }
    }

    #[test]
    fn old_saves_are_read() {
        let read = |v: Value| serde_json::from_value::<Text>(v).unwrap();
        assert_eq!(read(json!("旧名")), "旧名".into());
        assert_eq!(read(json!([["红", 0xFF5555], ["尾", null]])), Text::joined(vec![Text::from("红").tinted(Some(0xFF5555)), "尾".into()]));
        assert_eq!(read(json!([])), Text::default());
    }

    /// 第一个是后面几个的外层；`with` 里可以直接写数。
    #[test]
    fn lists_inherit_from_the_first() {
        let list = |v: Value| Text::of_tag(&crate::components::of_json(&v));
        let t = list(json!([{ "text": "红", "color": "red", "bold": true }, { "text": "蓝", "color": "blue" }, "尾"]));
        let red = Style { bold: Some(true), ..Style::color(0xFF5555) };
        assert_eq!(runs(&t), [("红".into(), red), ("蓝".into(), Style { color: Some(0x5555FF), ..red }), ("尾".into(), red)]);
        assert_eq!(list(json!({ "translate": "ab", "with": [1, { "text": "z" }] })).render(&tr), "a 1 b z");
    }
}
