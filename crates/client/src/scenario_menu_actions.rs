//! 场景测试：界面代码不直接改背包和世界（openspec 变更 menu-actions，`specs/game-authority/spec.md`，design.md D6）。
//! 直接读源码查：界面要改东西只能经 `game::menu::Port` 发动作。

use std::path::{Path, PathBuf};

/// 整个文件都算界面的。
const FILES: [&str; 6] = ["gui", "backpack", "home", "kgrack.rs", "projector.rs", "guns/ui.rs"];
/// `main.rs` 里处理界面输入和按键的函数。
const FNS: [&str; 25] = [
    "key_ui", "key_act", "hotbar", "do_act", "open_inventory", "open_block", "open_page", "open_toolbox", "open_manual", "open_backpack", "close_page", "page_frame", "page_out", "home_do", "home_local", "page_input", "check_screen",
    "check_menu", "close_sign", "chat_input", "sign_input", "close_screen", "screen_actions", "screen_input", "bind_event",
];
/// 规则还在 `client`、能直接说把哪几格换成什么的老界面（design.md D5 的 `Slots`）。
const SLOTS: [&str; 4] = ["guns/ui.rs", "projector.rs", "warborn.rs", "main.rs"];
/// 改的是 `Port::slots` 给的副本，不是真的那份：(文件, 函数开头)。
const COPY: [(&str, &str); 1] = [("guns/ui.rs", "    fn input(&mut self, g: &Gui, inv: &mut Inventory, e: In, now: f64, out: &mut Vec<Out>) {")];

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn walk(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        for e in std::fs::read_dir(p).unwrap() {
            walk(&e.unwrap().path(), out);
        }
    } else if p.extension().is_some_and(|e| e == "rs") {
        out.push(p.to_path_buf());
    }
}

/// (相对 `src` 的路径, 去掉文件末尾测试的源码)。
fn read(p: &Path) -> (String, String) {
    let name = p.strip_prefix(src()).unwrap().to_string_lossy().replace('\\', "/");
    let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("读不了 {name}：{e}")).replace('\r', "");
    // 只认带花括号的：`#[cfg(test)] mod 名字;` 是引用别的文件
    let tests = text.match_indices("\n#[cfg(test)]\nmod ").map(|m| m.0).find(|&i| text[i + 1..].lines().nth(1).is_some_and(|l| l.ends_with('{')));
    let text = text[..tests.unwrap_or(text.len())].to_string();
    (name, text)
}

/// 这一行直接改背包或世界吗。
fn writes(line: &str) -> bool {
    let code = line.split("//").next().unwrap();
    const TYPES: [&str; 8] = ["&mut Inventory", "&mut crate::inventory::Inventory", "&mut Level", "&mut sim::level::Level", "&mut Edits", "&mut sim::place::Edits", "&mut Game", "&mut ::game::Game"];
    if TYPES.iter().any(|t| code.contains(t)) {
        return true;
    }
    for field in ["game.inv", "game.lv"] {
        for (i, _) in code.match_indices(field) {
            // 整条路径：往前到 `&mut ` 或空白，往后到运算符
            let head = &code[..i];
            let start = head.rfind(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).map_or(0, |k| k + 1);
            if head[..start].ends_with("&mut ") {
                return true;
            }
            let tail = &code[i + field.len()..];
            let mut deep = 0;
            let end = tail
                .find(|c: char| {
                    match c {
                        '[' => deep += 1,
                        ']' => deep -= 1,
                        _ => {}
                    }
                    deep == 0 && !(c.is_alphanumeric() || matches!(c, '_' | '.' | ']'))
                })
                .unwrap_or(tail.len());
            let op = tail[end..].trim_start();
            if [" = ", "+= ", "-= ", "^= ", "|= "].iter().any(|o| op.starts_with(o.trim_start())) {
                return true;
            }
            if [".take()", ".get_mut(", ".iter_mut(", ".insert(", ".remove(", ".clear(", ".add(", ".restore(", ".push("].iter().any(|m| tail.contains(m)) {
                return true;
            }
        }
    }
    false
}

/// `main.rs` 里一个函数的源码。
fn body<'a>(text: &'a str, name: &str) -> &'a str {
    let i = text.find(&format!("\n    fn {name}(")).unwrap_or_else(|| panic!("main.rs 里没有 {name}（改名了就改这张表）"));
    let rest = &text[i + 1..];
    &rest[..rest.find("\n    }\n").expect("函数应有结尾")]
}

#[test]
fn 查法认得出直接写() {
    for bad in [
        "    pub fn click(&mut self, inv: &mut Inventory) {",
        "        let lv = &mut self.camera.game.lv;",
        "        self.camera.game.inv.carried = None;",
        "        c.game.inv.items[c.game.inv.selected] = s;",
        "        h.lv.day += 1.0; c.game.lv.day += 1.0;",
        "        let s = c.game.inv.carried.take();",
    ] {
        assert!(writes(bad), "应认出：{bad}");
    }
    for ok in ["        let inv = &self.camera.game.inv;", "        if c.game.inv.carried == None {", "        // &mut Inventory", "        let n = c.game.inv.items[3].is_some();", "        let x = port.inv().carried;"] {
        assert!(!writes(ok), "不该算：{ok}");
    }
}

// game-authority / 界面代码不直接改背包和世界 / 读源码检查
#[test]
fn 读源码检查() {
    let mut files = Vec::new();
    FILES.iter().for_each(|f| walk(&src().join(f), &mut files));
    assert!(files.len() > 40, "前提：应找到界面的源文件，只有 {}", files.len());
    let mut bad = Vec::new();
    let mut copies = 0;
    for f in &files {
        let (name, text) = read(f);
        for (n, line) in text.lines().enumerate() {
            if COPY.contains(&(name.as_str(), line)) {
                copies += 1;
            } else if writes(line) {
                bad.push(format!("{name}:{} {}", n + 1, line.trim()));
            }
        }
    }
    assert_eq!(copies, COPY.len(), "COPY 表里有对不上的，删掉或改正");
    let (_, main) = read(&src().join("main.rs"));
    for f in FNS {
        bad.extend(body(&main, f).lines().filter(|l| writes(l)).map(|l| format!("main.rs {f}: {}", l.trim())));
    }
    assert!(bad.is_empty(), "界面代码直接改了背包或世界，改成发动作：\n{}", bad.join("\n"));
}

// game-authority / 界面代码不直接改背包和世界 / 读源码检查
#[test]
fn 直接指定格子的动作只有老界面用() {
    let mut files = Vec::new();
    walk(&src(), &mut files);
    let mut used: Vec<String> = Vec::new();
    for f in &files {
        let (name, text) = read(f);
        if !name.starts_with("scenario_") && (text.contains(".slots(|") || text.contains("UiAct::Slots")) {
            used.push(name);
        }
    }
    used.sort();
    let mut want = SLOTS.map(String::from);
    want.sort();
    assert_eq!(used, want);
}
