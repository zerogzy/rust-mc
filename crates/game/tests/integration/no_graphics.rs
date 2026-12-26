//! 场景测试：权威逻辑不依赖图形（openspec 变更 game-crate，`specs/game-authority/spec.md`）。

use std::collections::{HashMap, HashSet};

/// `Cargo.lock` 里每个包直接依赖哪些包（只看名字）。
fn graph() -> HashMap<String, Vec<String>> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock");
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("读不了 {path}：{e}"));
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for block in text.replace('\r', "").split("[[package]]").skip(1) {
        let name = block.lines().find_map(|l| l.strip_prefix("name = \"")?.strip_suffix('"')).expect("包应有名字");
        // 依赖一行一个：` "名字",` 或 ` "名字 版本",`
        let deps = block.lines().filter_map(|l| l.strip_prefix(" \"")).map(|l| l.split(['"', ' ']).next().unwrap().to_string());
        out.entry(name.to_string()).or_default().extend(deps);
    }
    out
}

fn reach(g: &HashMap<String, Vec<String>>, from: &str) -> HashSet<String> {
    let mut seen = HashSet::new();
    let mut todo = vec![from.to_string()];
    while let Some(n) = todo.pop() {
        if seen.insert(n.clone()) {
            todo.extend(g.get(&n).unwrap_or_else(|| panic!("Cargo.lock 里没有 {n}")).iter().cloned());
        }
    }
    seen
}

// game-authority / 权威逻辑不依赖图形 / 依赖里没有图形
#[test]
fn 依赖里没有图形声音窗口() {
    const BANNED: [&str; 7] = ["client", "gfx", "audio", "winit", "ash", "cpal", "kira"];
    let g = graph();
    let client = reach(&g, "client");
    for n in ["gfx", "audio", "winit", "game"] {
        assert!(client.contains(n), "前提：client 应依赖 {n}（查法失效了？）");
    }
    let game = reach(&g, "game");
    assert!(game.contains("sim") && game.contains("glam"), "前提：game 应依赖 sim，间接依赖也要查到");
    let bad: Vec<_> = BANNED.into_iter().filter(|n| game.contains(*n)).collect();
    assert!(bad.is_empty(), "game 不许依赖 {bad:?}");
}
