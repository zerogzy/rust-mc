//! 场景测试：会变的全局量都在名单里（openspec 变更 global-state，`specs/global-state/spec.md` 的「不再加这样的全局量」）。
//! 扫的是源码。世界和玩家的状态要放进 `Level`、`Game`、`Interact` 这些地方，几个世界、几个玩家、几个线程才不会互相串。

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// 类型里有这些字样的 `static` 会变。`OnceLock`、`LazyLock` 只定一次，不算。
const CHANGES: [&str; 5] = ["Mutex", "RwLock", "Atomic", "Cell", "Swap"];

const TABLE: &str = "只增的编号表：编号给出去就不变，几个世界共用一张也不会串";
const CACHE: &str = "缓存：同样的键总算出同样的内容，清掉也只是重算";
const START: &str = "启动时或换资源包时整份换掉，平时只读";
const LOCAL: &str = "本线程一次调用里用，不带到下一次";
const SCREEN: &str = "只有客户端写、只有画面和界面读，模拟一侧碰不到";
const COUNTER: &str = "只管发不重复的序号";

/// (crates 下的文件, 名字, 为什么不要紧)。
const ALLOWED: &[(&str, &str, &str)] = &[
    ("world/src/blocks/builder.rs", "GLOBAL", START),
    ("world/src/blocks/builder.rs", "IN_INIT", LOCAL),
    ("world/src/generator.rs", "THREAD", "只有测试设，产品里总是空的"),
    ("world/src/id.rs", "TABLE", TABLE),
    ("world/src/lod.rs", "NEXT", COUNTER),
    ("world/src/log.rs", "TAPS", "日志的旁听者，只有测试挂"),
    ("world/src/log.rs", "NEXT", COUNTER),
    ("world/src/log.rs", "SEEN", "同一句日志只报一次"),
    ("world/src/mesh.rs", "SPLIT", "出网格的方式，换光影包时由客户端改，改完全部重出"),
    ("world/src/vanilla.rs", "LOADED", CACHE),
    ("world/src/vanilla/structures.rs", "LOADED", CACHE),
    ("world/src/visual.rs", "FRAME", SCREEN),
    ("world/src/visual.rs", "VIS", START),
    ("world/src/visual.rs", "VERSION", START),
    ("sim/src/backpack.rs", "COLORS", TABLE),
    ("sim/src/backpack.rs", "COMPACT", CACHE),
    ("sim/src/behavior.rs", "ANY", START),
    ("sim/src/commands/dialog.rs", "READ", CACHE),
    ("sim/src/commands/numbers.rs", "READ", CACHE),
    ("sim/src/components.rs", "TABLE", TABLE),
    ("sim/src/damage_type.rs", "ALL", TABLE),
    ("sim/src/furniture/mod.rs", "MATS", TABLE),
    ("sim/src/item.rs", "TITLES", TABLE),
    ("sim/src/item.rs", "FIREWORKS", TABLE),
    ("sim/src/item_behavior.rs", "ANY", START),
    ("sim/src/player/parkour.rs", "BOXES", LOCAL),
    ("sim/src/tech/fluid.rs", "NAMES", TABLE),
    ("sim/src/tech/mod.rs", "DATA", TABLE),
    ("sim/src/tech/pipes.rs", "VALVE_BUSY", LOCAL),
    ("sim/src/tech/sorter.rs", "ROUTED", LOCAL),
    ("game/src/guns/stack.rs", "TABLE", TABLE),
    ("server/src/payloads.rs", "WORDS", "只增的字表：服务器发来的名字留成 'static，内容就是名字本身，几个世界共用也不会串"),
    ("server/src/world/save.rs", "N", "测试目录的序号"),
    ("client/src/border.rs", "TEXTURE", START),
    ("client/src/cc_hand.rs", "STATE", SCREEN),
    ("client/src/conveyor.rs", "CACHE", CACHE),
    ("client/src/entities.rs", "SPRITES", START),
    ("client/src/grilling.rs", "FLIPS", SCREEN),
    ("client/src/gui/mod.rs", "BITE", SCREEN),
    ("client/src/gui/mod.rs", "PULL", SCREEN),
    ("client/src/gui/mod.rs", "NOW", SCREEN),
    ("client/src/gui/mod.rs", "PACKS", SCREEN),
    ("client/src/gui/mod.rs", "PACK_LOOKS", SCREEN),
    ("client/src/gui/preview.rs", "CACHE", CACHE),
    ("client/src/guns/look.rs", "SHOP", SCREEN),
    ("client/src/guns/look.rs", "SKIN", SCREEN),
    ("client/src/guns/motion.rs", "SEED", SCREEN),
    ("client/src/guns/motion.rs", "LOOK", SCREEN),
    ("client/src/home/cc.rs", "LOOKS", SCREEN),
    ("client/src/home/mek.rs", "UNIT", SCREEN),
    ("client/src/home/panel.rs", "ONLY", SCREEN),
    ("client/src/ieanim.rs", "ANIM", SCREEN),
    ("client/src/kgrack.rs", "CAPS", SCREEN),
    ("client/src/main.rs", "CROSSHAIR", START),
    ("client/src/parkour.rs", "DIVE_OLD", SCREEN),
    ("client/src/particles.rs", "KINDS", START),
    ("client/src/pipe.rs", "CACHE", CACHE),
    ("client/src/player_model.rs", "OUTER_LAYERS", SCREEN),
    ("client/src/projector.rs", "PREVIEW", SCREEN),
    ("client/src/shaderpacks.rs", "CURRENT", START),
];

/// 一个文件里：会变的 `static` 的名字；只给测试用的 `mod x;` 的名字。
fn scan(text: &str) -> (Vec<String>, Vec<String>) {
    let lines: Vec<&str> = text.lines().map(|l| l.split("//").next().unwrap_or("")).collect();
    let (mut found, mut tests) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        // 只给测试编的那一项整个跳过：一行的，或者到同样缩进的右括号
        if line.trim() == "#[cfg(test)]" {
            let end = format!("{}}}", &line[..line.len() - line.trim_start().len()]);
            i += 1;
            while lines.get(i).is_some_and(|l| l.trim().is_empty() || l.trim_start().starts_with("#[")) {
                i += 1;
            }
            let item = lines.get(i).map_or("", |l| l.trim());
            if let Some(name) = item.strip_suffix(';').and_then(|l| l.split("mod ").nth(1)) {
                tests.push(name.to_string());
            } else if !item.ends_with([';', '}']) {
                while lines.get(i).is_some_and(|l| l.trim_end() != end) {
                    i += 1;
                }
            }
            i += 1;
            continue;
        }
        for (at, _) in line.match_indices("static ") {
            // `&'static str` 不是
            if line[..at].ends_with(|c: char| c == '\'' || c == '_' || c.is_alphanumeric()) {
                continue;
            }
            let rest = [&line[at + 7..]].into_iter().chain(lines[i + 1..].iter().take(4).copied()).collect::<Vec<_>>().join(" ");
            let Some((name, rest)) = rest.trim_start_matches("mut ").split_once(':') else { continue };
            let ty = rest.split(" = ").next().unwrap_or("");
            if name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') && CHANGES.iter().any(|w| ty.contains(w)) {
                found.push(name.to_string());
            }
        }
        i += 1;
    }
    (found, tests)
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("列不了 {}：{e}", dir.display())) {
        let p = e.expect("列目录").path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "rs") {
            out.push(p);
        }
    }
}

/// 五个 crate 的产品代码里全部会变的全局量：(文件, 名字)。
fn all() -> BTreeSet<(String, String)> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("在 crates 下");
    let mut files = Vec::new();
    for c in ["world", "sim", "game", "server", "client"] {
        rs_files(&crates.join(c).join("src"), &mut files);
    }
    assert!(files.len() > 300, "前提：找到了源码，只有 {} 个文件", files.len());
    let (mut found, mut tests) = (Vec::new(), Vec::new());
    for f in &files {
        let (names, mods) = scan(&std::fs::read_to_string(f).expect("读源码"));
        let stem = f.file_stem().and_then(|s| s.to_str()).expect("文件名是 UTF-8");
        let dir = f.parent().expect("有上一层");
        let dir = if matches!(stem, "main" | "lib" | "mod") { dir.to_path_buf() } else { dir.join(stem) };
        tests.extend(mods.iter().map(|m| dir.join(m)));
        found.extend(names.into_iter().map(|n| (f, n)));
    }
    // 只给测试编的模块，连它下面的；`scenario_*.rs` 有的用 `#[path]` 引，按文件名认
    let scenario = |f: &Path| f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("scenario_"));
    found.retain(|(f, _)| !scenario(f) && !tests.iter().any(|t| f.with_extension("") == *t || f.starts_with(t)));
    let short = |f: &Path| f.strip_prefix(crates).expect("在 crates 下").to_str().expect("路径是 UTF-8").replace('\\', "/");
    found.into_iter().map(|(f, n)| (short(f), n)).collect()
}

fn allowed() -> BTreeSet<(String, String)> {
    ALLOWED.iter().map(|(f, n, _)| (f.to_string(), n.to_string())).collect()
}

/// 现在的代码全在名单里，名单里也没有已经删掉的。
#[test]
fn 会变的全局量都在名单里() {
    let (all, allowed) = (all(), allowed());
    let new: Vec<_> = all.difference(&allowed).collect();
    assert!(new.is_empty(), "这些全局量会变、不在名单里：{new:?}。世界的放进 `Level`，玩家的放进 `Interact`；确实不要紧的加进 ALLOWED，写明原因");
    let gone: Vec<_> = allowed.difference(&all).collect();
    assert!(gone.is_empty(), "名单里这些已经没有了，删掉：{gone:?}");
}

// global-state / 不再加这样的全局量 / 名单以外的会被查出来
#[test]
fn 名单以外的会被查出来() {
    let names = |s: &str| scan(s).0;
    assert_eq!(names("static X: Mutex<u32> = Mutex::new(0);"), ["X"]);
    assert_eq!(names("fn f() {\n    pub(crate) static A_1: std::sync::LazyLock<\n        std::sync::RwLock<u8>,\n    > = Default::default();\n}"), ["A_1"]);
    assert_eq!(names("thread_local!(static C: Cell<u8> = const { Cell::new(0) });"), ["C"]);
    assert_eq!(names("#[cfg(test)]\nmod tests {\n    static T: AtomicU8 = AtomicU8::new(0);\n}\nstatic Y: AtomicU8 = AtomicU8::new(0);"), ["Y"], "测试模块后面的照查");
    // 不会变的、注释里的不算
    assert_eq!(names("static N: OnceLock<u8> = OnceLock::new();\nfn g(m: &'static Mutex<u8>) {}\n// static Z: Mutex<u8> = x;"), [""; 0]);
    assert_eq!(scan("#[cfg(test)]\nmod scenario_x;\nstatic B: Swap<u8> = Swap::new();"), (vec!["B".into()], vec!["scenario_x".into()]));
}
