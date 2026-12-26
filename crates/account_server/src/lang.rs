//! 界面文字。`lang/<语言>/<组>.yml` 照抄 blessing-skin 的，键是 `组.一级.二级`，`:名字` 是要填的参数。

use std::collections::HashMap;
use std::sync::OnceLock;

use yaml_rust2::{Yaml, YamlLoader};

/// 支持的语言，第一个是默认的。照 blessing-skin 的 `config/locales.php`。
pub const LOCALES: [&str; 5] = ["zh_CN", "zh_TW", "en", "es_ES", "ru_RU"];

/// 别的语言里没有的字用它的。
const FALLBACK: &str = "en";

macro_rules! files {
    ($($locale:literal: $($group:literal)*;)*) => {
        &[$($(($locale, $group, include_str!(concat!("../lang/", $locale, "/", $group, ".yml"))),)*)*]
    };
}

const FILES: &[(&str, &str, &str)] = files! {
    "zh_CN": "admin" "auth" "errors" "front-end" "general" "index" "options" "setup" "site" "skinlib" "user" "validation" "yggdrasil";
    "zh_TW": "admin" "auth" "errors" "front-end" "general" "index" "options" "setup" "site" "skinlib" "user" "validation";
    "en": "admin" "auth" "errors" "front-end" "general" "index" "options" "setup" "site" "skinlib" "user" "validation" "yggdrasil";
    "es_ES": "admin" "auth" "errors" "front-end" "general" "index" "options" "setup" "site" "skinlib" "user" "validation";
    "ru_RU": "admin" "auth" "errors" "front-end" "general" "index" "options" "setup" "site" "skinlib" "user" "validation";
};

type Lines = HashMap<String, String>;

fn table(locale: &str) -> &'static Lines {
    static TABLES: [OnceLock<Lines>; LOCALES.len()] = [const { OnceLock::new() }; LOCALES.len()];
    let i = LOCALES.iter().position(|l| *l == locale).unwrap_or(0);
    TABLES[i].get_or_init(|| {
        let mut out = Lines::new();
        for (_, group, text) in FILES.iter().filter(|(l, ..)| *l == LOCALES[i]) {
            let docs = YamlLoader::load_from_str(text).unwrap_or_else(|e| panic!("lang/{}/{group}.yml：{e}", LOCALES[i]));
            for doc in &docs {
                flatten(group, doc, &mut out);
            }
        }
        out
    })
}

fn flatten(prefix: &str, node: &Yaml, out: &mut Lines) {
    let text = match node {
        Yaml::Hash(map) => {
            for (key, value) in map {
                let key = match key {
                    Yaml::String(s) | Yaml::Real(s) => s.clone(),
                    Yaml::Integer(n) => n.to_string(),
                    Yaml::Boolean(b) => b.to_string(),
                    _ => continue,
                };
                flatten(&format!("{prefix}.{key}"), value, out);
            }
            return;
        }
        Yaml::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                flatten(&format!("{prefix}.{i}"), item, out);
            }
            return;
        }
        Yaml::String(s) | Yaml::Real(s) => s.clone(),
        Yaml::Integer(n) => n.to_string(),
        Yaml::Boolean(b) => b.to_string(),
        _ => return,
    };
    out.insert(prefix.into(), text);
}

/// 一条文字，没有这个键返回 `None`。依次找这个语言、英文、默认语言。
pub fn line(locale: &str, key: &str) -> Option<&'static str> {
    [locale, FALLBACK, LOCALES[0]].iter().find_map(|l| table(l).get(key)).map(String::as_str)
}

/// 一组的全部文字，键不带组名。
pub fn group(locale: &str, group: &str) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    // 后面的盖前面的，次序和 `line` 找的相反
    for l in [LOCALES[0], FALLBACK, locale] {
        for (key, text) in table(l) {
            if let Some(key) = key.strip_prefix(group).and_then(|k| k.strip_prefix('.')) {
                out.insert(key.to_owned(), text.clone());
            }
        }
    }
    out
}

/// 放进 HTML 前的转义，标签之间和引号括着的属性里都安全。
pub fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// 填好参数的文字；没有这个键就返回键本身，和 Laravel 的 `trans()` 一样。
pub fn text(locale: &str, key: &str, args: &[(&str, String)]) -> String {
    fill(line(locale, key).unwrap_or(key), args)
}

pub fn fill(line: &str, args: &[(&str, String)]) -> String {
    // 名字长的先换，免得 `:score` 吃掉 `:score-from` 的前半截
    let mut args: Vec<_> = args.iter().collect();
    args.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(':') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        match args.iter().find(|(name, _)| rest.starts_with(name)) {
            Some((name, value)) => {
                out.push_str(value);
                rest = &rest[name.len()..];
            }
            None => out.push(':'),
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_locale_loads() {
        for locale in LOCALES {
            assert!(table(locale).len() > 300, "{locale}");
            assert!(table(locale).contains_key("auth.login.title"), "{locale}");
        }
    }

    #[test]
    fn arguments() {
        assert_eq!(text("zh_CN", "user.player.add.success", &[("name", "Steve".into())]), "成功添加了角色 Steve");
        assert_eq!(fill(":a-b :a :c 1:2", &[("a", ":c".into()), ("a-b", "x".into())]), "x :c :c 1:2");
        assert_eq!(text("zh_CN", "no.such", &[]), "no.such");
    }

    #[test]
    fn missing_lines_fall_back_to_english() {
        assert_eq!(text("ru_RU", "yggdrasil.exceptions.user.banned", &[]), "You're banned.");
    }
}
