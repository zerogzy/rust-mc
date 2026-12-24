//! Java 的 properties 格式（`java.util.Properties`）。

/// 按文件里的次序；同一个键后写的盖掉先写的（留在先写的位置）。
pub fn parse(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut index = std::collections::HashMap::new();
    let mut lines = text.split('\n');
    while let Some(first) = lines.next() {
        let first = first.trim_start_matches(is_blank);
        if first.is_empty() || first.starts_with(['#', '!']) {
            continue;
        }
        // 行尾奇数个反斜杠：接上下一行（去掉开头的空白）
        let mut line = first.to_string();
        while line.bytes().rev().take_while(|&b| b == b'\\').count() % 2 == 1 {
            line.pop();
            match lines.next() {
                Some(l) => line.push_str(l.trim_start_matches(is_blank)),
                None => break,
            }
        }
        let (k, v) = split(&line);
        let (k, v) = (unescape(k), unescape(v));
        match index.get(&k) {
            Some(&i) => {
                let e: &mut (String, String) = &mut out[i];
                e.1 = v;
            }
            None => {
                index.insert(k.clone(), out.len());
                out.push((k, v));
            }
        }
    }
    out
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\x0c')
}

/// 键到第一个没转义的 `=`、`:` 或空白为止。
fn split(line: &str) -> (&str, &str) {
    let mut escaped = false;
    let mut end = line.len();
    for (i, c) in line.char_indices() {
        if !escaped && (c == '=' || c == ':' || is_blank(c)) {
            end = i;
            break;
        }
        escaped = c == '\\' && !escaped;
    }
    let rest = line[end..].trim_start_matches(is_blank);
    let rest = rest.strip_prefix(['=', ':']).unwrap_or(rest);
    (&line[..end], rest.trim_start_matches(is_blank))
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\x0c'),
            Some('u') => {
                let hex: String = it.clone().take(4).collect();
                match u32::from_str_radix(&hex, 16).ok().filter(|_| hex.len() == 4).and_then(char::from_u32) {
                    Some(c) => {
                        out.push(c);
                        it.nth(3);
                    }
                    None => out.push('u'),
                }
            }
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

/// 写成 `Properties.store` 那样的文本，按键排序，不写日期注释。
pub fn write<'a>(entries: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut v: Vec<_> = entries.into_iter().collect();
    v.sort();
    let esc = |s: &str, key: bool| {
        let mut o = String::new();
        for (i, c) in s.chars().enumerate() {
            match c {
                ' ' if key || i == 0 => o.push_str("\\ "),
                '\t' => o.push_str("\\t"),
                '\n' => o.push_str("\\n"),
                '\r' => o.push_str("\\r"),
                '\x0c' => o.push_str("\\f"),
                '\\' | '=' | ':' | '#' | '!' => o.extend(['\\', c]),
                ' '..='~' => o.push(c),
                _ => c.encode_utf16(&mut [0; 2]).iter().for_each(|u| o.push_str(&format!("\\u{u:04X}"))),
            }
        }
        o
    };
    v.iter().map(|(k, v)| format!("{}={}\n", esc(k, true), esc(v, false))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_rules() {
        let t = "# c\n  a = 1 \\\n   2\nb:x=y\n! no\nc\\ d  e\nempty\na=3\nu=\\u4e2d\\\\\n";
        let p: Vec<_> = parse(t);
        let want = [("a", "3"), ("b", "x=y"), ("c d", "e"), ("empty", ""), ("u", "中\\")];
        assert_eq!(p, want.map(|(a, b)| (a.to_string(), b.to_string())));
        assert_eq!(parse("a = 1 \\\n   2 "), [("a".to_string(), "1 2 ".to_string())]);
    }

    #[test]
    fn write_then_parse() {
        let e = [("k =", " v: \\ 中"), ("a", "b c")];
        let mut back = parse(&write(e));
        back.sort();
        assert_eq!(back, [("a".into(), "b c".into()), ("k =".into(), " v: \\ 中".into())]);
    }
}
