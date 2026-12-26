//! 场景测试：一刻走完以后本地的那一段不改权威状态（openspec 变更 game-tick，design.md D7）。直接读源码查。
//!
//! 权威的步骤都在 `Game::tick` 里；`camera.rs` 的 `ticked` 是它之后本地的声音、粒子、动画，只许读 `self.game`。

/// `camera.rs` 里 `fn ticked` 和它调的 `fn world_ticked` 的函数体。
fn ticked_body() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/camera.rs");
    let text = std::fs::read_to_string(path).unwrap().replace('\r', "");
    let body = |head: &str| {
        let start = text.find(head).unwrap_or_else(|| panic!("camera.rs 里应有 {head}"));
        let end = start + 1 + text[start + 1..].find("\n    }\n").expect("函数应有结尾");
        text[start..end].to_string()
    };
    body("\n    fn ticked(") + &body("\n    pub(crate) fn world_ticked(")
}

/// 这一行直接改权威状态吗：可变借用 `self.game`，或者给它的字段赋值、调会改它的方法。
fn writes(line: &str) -> bool {
    let code = line.split("//").next().unwrap();
    if code.contains("&mut self.game") {
        return true;
    }
    for (i, _) in code.match_indices("self.game.") {
        let tail = &code[i..];
        // 整条路径，带下标：`self.game.inv.items[0]`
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
        if ["= ", "+= ", "-= ", "^= ", "|= "].iter().any(|o| op.starts_with(o)) && !op.starts_with("==") {
            return true;
        }
        let path = &tail[..end];
        if [".take", ".push", ".clear", ".insert", ".remove", ".drain", ".set", ".act", ".tick", ".place", ".teleport"].iter().any(|m| path.ends_with(m)) && tail[end..].starts_with('(') {
            return true;
        }
    }
    false
}

// game-authority / 一刻由一个入口推进 / 查法认得出直接写
#[test]
fn 查法认得出直接写() {
    for bad in ["self.game.player.pos = at;", "let p = &mut self.game.player;", "self.game.inv.items[0] = None;", "self.game.lv.events.push(e);", "self.game.hands_on.events.clear();", "self.game.ticks += 1;", "f(&mut self.game.inv)"] {
        assert!(writes(bad), "应当认出这是直接写：{bad}");
    }
    for ok in ["let p = &self.game.player;", "fx.loops(&self.game.player);", "if self.game.ticks == 3 {", "self.hands.shake = self.game.hands_on.eating.map(|e| e.left);", "// self.game.inv.items[0] = None;"] {
        assert!(!writes(ok), "这不是直接写：{ok}");
    }
}

// game-authority / 一刻由一个入口推进 / 本地的那一段不改权威状态
#[test]
fn 一刻之后本地的那一段只读() {
    let body = ticked_body();
    assert!(body.lines().count() > 30, "前提：读到了 fn ticked 的函数体");
    let bad: Vec<&str> = body.lines().filter(|l| writes(l)).collect();
    assert!(bad.is_empty(), "camera.rs 的 ticked 直接改了权威状态：\n{}", bad.join("\n"));
}
