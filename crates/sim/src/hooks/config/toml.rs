//! 配置文件的 toml：读（`toml_edit`）成带注释的树，照 night-config 的格式写出来（mod-config-commands，design.md D3）。
//!
//! 照抄 night-config 3.9.0 `com/electronwill/nightconfig/toml/`：`TomlWriter`、`TableWriter`、`ValueWriter`、`StringWriter`、`ArrayWriter`（写）、
//! `TableParser`（注释归哪一项）。
//! 改动：表数组写成行内的（配置项里没有表数组，读到的会在改正时删掉）；日期时间只当作"别的值"。

use toml_edit::{DocumentMut, Item, TableLike};

/// 一个值。
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<Value>),
    Table(Table),
    /// 日期时间这些，配置项用不到，原样留着字面。
    Other(String),
}

/// 一项：名字、注释（不带 `#`，多行用 `\n` 接）、值。
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    pub comment: Option<String>,
    pub value: Value,
}

/// 一张表，按先后。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table(pub Vec<Entry>);

impl Table {
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Entry> {
        self.0.iter_mut().find(|e| e.key == key)
    }
}

// ---------------- 读 ----------------

/// 解析；不是合法的 toml 时返回原因。
pub(super) fn parse(text: &str) -> Result<Table, String> {
    let doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?;
    Ok(table(doc.as_table()))
}

fn table(t: &dyn TableLike) -> Table {
    let mut out = Table::default();
    for (key, item) in t.iter() {
        // 注释：这一项上面的若干行，加上同一行后面的（TableParser.parseNormal）
        let above = match item {
            Item::Table(t) if !t.is_dotted() => t.decor().prefix().and_then(|r| r.as_str()),
            _ => t.key(key).and_then(|k| k.leaf_decor().prefix()).and_then(|r| r.as_str()),
        };
        let after = match item {
            Item::Table(t) => t.decor().suffix().and_then(|r| r.as_str()),
            Item::Value(v) => v.decor().suffix().and_then(|r| r.as_str()),
            _ => None,
        };
        let lines: Vec<&str> = [above, after].into_iter().flatten().flat_map(comment_lines).collect();
        let comment = (!lines.is_empty()).then(|| lines.join("\n"));
        if let Some(value) = item_value(item) {
            out.0.push(Entry { key: key.to_string(), comment, value });
        }
    }
    out
}

/// 一段空白和注释里的注释行，去掉 `#`，后面的原样。
fn comment_lines(raw: &str) -> impl Iterator<Item = &str> {
    raw.lines().filter_map(|l| l.trim_start().strip_prefix('#'))
}

fn item_value(item: &Item) -> Option<Value> {
    Some(match item {
        Item::None => return None,
        Item::Value(v) => value(v),
        Item::Table(t) => Value::Table(table(t)),
        Item::ArrayOfTables(a) => Value::List(a.iter().map(|t| Value::Table(table(t))).collect()),
    })
}

fn value(v: &toml_edit::Value) -> Value {
    match v {
        toml_edit::Value::String(s) => Value::Str(s.value().clone()),
        toml_edit::Value::Integer(i) => Value::Int(*i.value()),
        toml_edit::Value::Float(f) => Value::Float(*f.value()),
        toml_edit::Value::Boolean(b) => Value::Bool(*b.value()),
        toml_edit::Value::Datetime(d) => Value::Other(d.value().to_string()),
        toml_edit::Value::Array(a) => Value::List(a.iter().map(value).collect()),
        toml_edit::Value::InlineTable(t) => Value::Table(table(t)),
    }
}

// ---------------- 写 ----------------

/// `NewlineStyle.system()`
const NEWLINE: &str = if cfg!(windows) { "\r\n" } else { "\n" };

/// `TomlWriter.write`
pub(super) fn write(t: &Table) -> String {
    let mut out = String::new();
    // currentIndentLevel 从 -1 开始，进根表加一变成 0
    with_header(t, None, false, &mut Vec::new(), &mut out, -1);
    out
}

fn indent(level: i32, out: &mut String) {
    for _ in 0..level {
        out.push('\t');
    }
}

/// `TomlWriter.writeIndentedComment`
fn write_comment(comment: Option<&str>, level: i32, out: &mut String) {
    for l in comment.unwrap_or("").split('\n').filter(|_| comment.is_some_and(|c| !c.is_empty())) {
        indent(level, out);
        out.push('#');
        out.push_str(l.strip_suffix('\r').unwrap_or(l));
        out.push_str(NEWLINE);
    }
}

/// `TableWriter.writeWithHeader`。`level` 是调用时的 `currentIndentLevel`。
fn with_header(t: &Table, comment: Option<&str>, header: bool, path: &mut Vec<String>, out: &mut String, level: i32) {
    // prepareTable：空表写在行内，算简单值
    let is_sub = |e: &&Entry| matches!(&e.value, Value::Table(t) if !t.0.is_empty());
    let subs: Vec<&Entry> = t.0.iter().filter(is_sub).collect();
    let simples: Vec<&Entry> = t.0.iter().filter(|e| !is_sub(e)).collect();
    // canBeSkipped：没有注释、没有简单值、有子表的中间一级不写表头
    if comment.is_none_or(str::is_empty) && simples.is_empty() && !subs.is_empty() {
        sub_tables(&subs, path, out, level + 1);
        return;
    }
    write_comment(comment, level, out);
    if header {
        indent(level, out);
        out.push('[');
        out.push_str(&path.iter().map(|k| write_key(k)).collect::<Vec<_>>().join("."));
        out.push(']');
        out.push_str(NEWLINE);
    }
    for e in simples {
        write_comment(e.comment.as_deref(), level + 1, out);
        indent(level + 1, out);
        out.push_str(&write_key(&e.key));
        out.push_str(" = ");
        write_value(&e.value, out);
        out.push_str(NEWLINE);
    }
    if !subs.is_empty() {
        out.push_str(NEWLINE);
    }
    sub_tables(&subs, path, out, level + 1);
}

/// `TableWriter.writeSubTables`
fn sub_tables(subs: &[&Entry], path: &mut Vec<String>, out: &mut String, level: i32) {
    for (i, e) in subs.iter().enumerate() {
        let Value::Table(t) = &e.value else { continue };
        path.push(e.key.clone());
        with_header(t, e.comment.as_deref(), true, path, out, level);
        path.pop();
        if i + 1 < subs.len() {
            out.push_str(NEWLINE);
        }
    }
}

/// `TomlWriter.writeKey`
fn write_key(k: &str) -> String {
    let bare = !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if bare {
        return k.to_string();
    }
    let mut s = String::new();
    write_basic(k, &mut s);
    s
}

/// `ValueWriter.write`
fn write_value(v: &Value, out: &mut String) {
    match v {
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => out.push_str(&i.to_string()),
        Value::Float(f) if f.is_nan() => out.push_str("nan"),
        Value::Float(f) if f.is_infinite() => out.push_str(if *f > 0.0 { "+inf" } else { "-inf" }),
        Value::Float(f) => out.push_str(&java_double(*f)),
        Value::Str(s) if multiline(s) => write_basic_multiline(s, out),
        Value::Str(s) => write_basic(s, out),
        Value::List(l) => {
            out.push('[');
            for (i, v) in l.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_value(v, out);
            }
            out.push(']');
        }
        // TableWriter.writeInline
        Value::Table(t) => {
            out.push('{');
            for (i, e) in t.0.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&write_key(&e.key));
                out.push_str(" = ");
                write_value(&e.value, out);
            }
            out.push('}');
        }
        Value::Other(s) => out.push_str(s),
    }
}

/// `TomlWriter.writeStringMultilinePredicate`：没有 `\r`，而且有三个以上换行，或者第一个换行不在头尾。
fn multiline(s: &str) -> bool {
    let first = s.find('\n');
    !s.contains('\r') && (s.matches('\n').count() >= 3 || first.is_some_and(|i| i > 0 && i < s.len() - 1))
}

/// `Toml.isControlChar`
fn is_control(c: char) -> bool {
    c < ' ' || c == '\u{7f}'
}

/// `StringWriter.writeBasic`
fn write_basic(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if is_control(c) => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `StringWriter.writeBasicMultiline`。改动：引号一律转义（原件只在会和结尾混起来时转义，读回来一样）。
fn write_basic_multiline(s: &str, out: &mut String) {
    out.push_str("\"\"\"");
    for line in s.split('\n') {
        out.push_str(NEWLINE);
        for c in line.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                c if c != '\t' && is_control(c) => out.push_str(&format!("\\u{:04X}", c as u32)),
                c => out.push(c),
            }
        }
    }
    out.push_str("\"\"\"");
}

/// Java 的 `Double.toString`：绝对值在 [0.001, 10000000) 里写小数，至少一位小数；别的写成 `1.0E10`。
pub(super) fn java_double(d: f64) -> String {
    if d.is_nan() {
        return "NaN".into();
    }
    if d.is_infinite() {
        return if d > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let a = d.abs();
    if a == 0.0 || (1e-3..1e7).contains(&a) {
        let s = format!("{d}");
        return if s.contains('.') { s } else { format!("{s}.0") };
    }
    let s = format!("{d:e}");
    let (m, e) = s.split_once('e').expect("科学计数法里有 e");
    let m = if m.contains('.') { m.to_string() } else { format!("{m}.0") };
    format!("{m}E{e}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_double_like_java() {
        for (d, s) in [
            (0.0, "0.0"),
            (1.0, "1.0"),
            (-2.5, "-2.5"),
            (0.65, "0.65"),
            (0.001, "0.001"),
            (0.0001, "1.0E-4"),
            (9999999.0, "9999999.0"),
            (1e7, "1.0E7"),
            (f64::MAX, "1.7976931348623157E308"),
            (123456789.5, "1.234567895E8"),
        ] {
            assert_eq!(java_double(d), s);
        }
    }

    #[test]
    fn strings_survive_a_round_trip() {
        for s in ["", "plain", "a \"b\" \\ c", "tab\there", "bell\u{7}\u{7f}", "一\n二", "end\n", "\n\n\n", "a\n\"\"\"\"b\"", "cr\r\nlf", "minecraft:chest[type]"] {
            let t = Table(vec![Entry { key: "k".into(), comment: None, value: Value::Str(s.into()) }]);
            let text = write(&t);
            let back = parse(&text).unwrap_or_else(|e| panic!("{s:?} 写成 {text:?} 读不回来：{e}"));
            // 多行字符串里的换行按系统的写，读回来统一成 \n 再比
            let Value::Str(got) = &back.0[0].value else { panic!("{text:?}") };
            assert_eq!(if multiline(s) { got.replace("\r\n", "\n") } else { got.clone() }, s, "{text:?}");
        }
    }

    #[test]
    fn nested_tables_like_night_config() {
        let e = |key: &str, comment: Option<&str>, value: Value| Entry { key: key.into(), comment: comment.map(str::to_string), value };
        let t = Table(vec![
            e("top", Some("一行"), Value::Int(1)),
            // 中间一级没有自己的值也没有注释：不写表头
            e("mid", None, Value::Table(Table(vec![e("in ner", Some("说明\n第二行"), Value::Table(Table(vec![e("x", None, Value::Bool(true))])))]))),
            e("empty", None, Value::Table(Table::default())),
            e("last", None, Value::Table(Table(vec![e("y", None, Value::List(vec![]))]))),
        ]);
        let text = write(&t).replace(NEWLINE, "\n");
        assert_eq!(
            text,
            "#一行\ntop = 1\nempty = {}\n\n\t#说明\n\t#第二行\n\t[mid.\"in ner\"]\n\t\tx = true\n\n[last]\n\ty = []\n"
        );
        let back = parse(&text).unwrap();
        let Value::Table(mid) = &back.0.iter().find(|e| e.key == "mid").unwrap().value else { panic!() };
        assert_eq!(mid.0[0].comment.as_deref(), Some("说明\n第二行"));
    }

    #[test]
    fn comments_belong_to_the_next_entry() {
        let t = parse("# 头\n\n#a 的\na = 1 # 尾巴\nb = 2\n\n#表的\n[t] #表尾\n\t#c 的\r\n\tc = 3\n#没主的\n").unwrap();
        assert_eq!(t.0[0].comment.as_deref(), Some(" 头\na 的\n 尾巴"));
        assert_eq!(t.0[1].comment, None);
        assert_eq!(t.0[2].comment.as_deref(), Some("表的\n表尾"));
        let Value::Table(sub) = &t.0[2].value else { panic!() };
        assert_eq!(sub.0[0].comment.as_deref(), Some("c 的"));
        assert!(parse("[general").is_err());
    }
}
