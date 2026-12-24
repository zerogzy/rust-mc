//! 展开 `#include`，记住每一行来自哪个文件的哪一行。
//! 照 Iris 82c5f0ad net/irisshaders/iris/shaderpack/include/*.java。改动：出错只坏用到它的程序，不坏整个包。

use crate::{Error, Result, err};
use std::collections::HashMap;
use std::sync::Arc;

/// 展开后的总行数上限：互相包含很多次会指数增长。
const MAX_LINES: usize = 2_000_000;

/// 展开后的源码。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub lines: Vec<Line>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// 相对 `shaders/` 的路径
    pub file: Arc<str>,
    /// 从 1 起
    pub line: u32,
}

impl Text {
    pub fn new(file: &str, source: &str) -> Text {
        let file: Arc<str> = file.into();
        Text { lines: source.lines().enumerate().map(|(i, l)| Line { text: l.into(), file: file.clone(), line: i as u32 + 1 }).collect() }
    }

    /// 不带来源的文本。
    pub fn plain(&self) -> String {
        self.lines.iter().fold(String::new(), |mut s, l| {
            s.push_str(&l.text);
            s.push('\n');
            s
        })
    }
}

/// `#include` 指向哪里：`/` 开头从 `shaders` 算起，其余从 `from` 所在目录算起；`..` 不越过根（照 AbsolutePackPath）。
pub fn resolve(from: &str, target: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if !target.starts_with('/') {
        parts.extend(from.split('/'));
        parts.pop();
    }
    for p in target.split('/') {
        match p {
            "" | "." => {}
            ".." => drop(parts.pop()),
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// 一行是不是 `#include`，是的话给出路径。
pub fn target(line: &str) -> Option<&str> {
    let t = line.trim().strip_prefix("#include ")?.trim();
    let t = t.strip_prefix('"').unwrap_or(t);
    Some(t.strip_suffix('"').unwrap_or(t))
}

/// 从 `start` 起找出全部会被包含的文件（含自己）；缺文件的跳过，展开时再报。
pub fn reachable(start: impl IntoIterator<Item = String>, get: &dyn Fn(&str) -> Option<String>) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    let mut todo: Vec<String> = start.into_iter().collect();
    while let Some(p) = todo.pop() {
        if out.contains_key(&p) {
            continue;
        }
        let Some(text) = get(&p) else { continue };
        let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
        todo.extend(lines.iter().filter_map(|l| target(l)).map(|t| resolve(&p, t)));
        out.insert(p, lines);
    }
    out
}

/// 展开 `path`。
pub fn expand(path: &str, files: &HashMap<String, Vec<String>>) -> Result<Text> {
    let mut out = Text::default();
    let mut stack = Vec::new();
    walk(path, files, &mut stack, &mut out)?;
    Ok(out)
}

fn walk(path: &str, files: &HashMap<String, Vec<String>>, stack: &mut Vec<String>, out: &mut Text) -> Result<()> {
    let lines = files.get(path).ok_or_else(|| Error(format!("找不到文件 {path}")))?;
    stack.push(path.to_string());
    let file: Arc<str> = path.into();
    for (i, l) in lines.iter().enumerate() {
        let line = i as u32 + 1;
        match target(l) {
            Some(t) => {
                let p = resolve(path, t);
                if stack.contains(&p) {
                    return err(format!("{path}:{line}: include 成环：{} → {p}", stack.join(" → ")));
                }
                if !files.contains_key(&p) {
                    return err(format!("{path}:{line}: include 找不到文件 {p}"));
                }
                walk(&p, files, stack, out)?;
            }
            None => {
                if out.lines.len() >= MAX_LINES {
                    return err(format!("{path}:{line}: 展开后太长"));
                }
                out.lines.push(Line { text: l.clone(), file: file.clone(), line });
            }
        }
    }
    stack.pop();
    Ok(())
}
