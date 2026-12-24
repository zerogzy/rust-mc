//! 读本机的两个试点光影包（Derivative、iterationT）。名字以 `jar_` 开头：要本机文件，CI 上不跑（tools/ci/test.ps1）。
//! 找不到包就失败，不跳过。找法：环境变量 `RMC_SHADERPACKS`，再是工作区的 `reference/参考光影`，再是主工作区的。

use shaderpack::{Env, Pack, Source, Stage};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut tried = Vec::new();
    let mut dirs: Vec<PathBuf> = std::env::var_os("RMC_SHADERPACKS").map(PathBuf::from).into_iter().collect();
    dirs.push(here.join("reference/参考光影"));
    // worktree 的 .git 是一个文件，写着主工作区的位置
    if let Ok(t) = std::fs::read_to_string(here.join(".git")) {
        let main = t.trim().trim_start_matches("gitdir:").trim().split("/.git/").next().unwrap_or("").to_string();
        dirs.push(Path::new(&main).join("reference/参考光影"));
    }
    for d in dirs {
        if d.join("Derivative").is_dir() && d.join("iterationT").is_dir() {
            return d;
        }
        tried.push(d);
    }
    panic!("找不到试点光影包，找过 {tried:?}；可以用环境变量 RMC_SHADERPACKS 指定");
}

/// 包的根：`shaders` 目录在哪一层都行。
fn open(name: &str) -> (Source, PathBuf) {
    fn find(d: &Path, depth: u32) -> Option<PathBuf> {
        if d.join("shaders").is_dir() {
            return Some(d.into());
        }
        let mut subs: Vec<_> = std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        subs.sort();
        (depth > 0).then(|| subs.iter().find_map(|s| find(s, depth - 1)))?
    }
    let dir = find(&root().join(name), 2).unwrap_or_else(|| panic!("{name} 里没有 shaders 目录"));
    let source = Source::open(&dir).unwrap_or_else(|e| panic!("{name}: {e}"));
    (source, dir.join("shaders"))
}

fn load(name: &str) -> (Pack, PathBuf) {
    let (source, dir) = open(name);
    let pack = Pack::load(&source, &BTreeMap::new(), &Env::default()).unwrap_or_else(|e| panic!("{name}: {e}"));
    (pack, dir)
}

/// 磁盘上一个目录里的程序名（自己数，不用被测的代码）。
fn on_disk(dir: &Path) -> BTreeSet<String> {
    let Ok(list) = std::fs::read_dir(dir) else { return BTreeSet::new() };
    let mut out = BTreeSet::new();
    for f in list.flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let Some((stem, "vsh" | "fsh" | "gsh" | "csh")) = name.rsplit_once('.') else { continue };
        let b = stem.as_bytes();
        let letter = name.ends_with(".csh") && b.len() > 2 && b[b.len() - 2] == b'_';
        out.insert(if letter { stem[..stem.len() - 2].into() } else { stem.into() });
    }
    out
}

fn check(name: &str, warnings: &[String]) {
    let (pack, dir) = load(name);
    for (d, set) in &pack.sets {
        let got: BTreeSet<String> = set.programs.keys().cloned().collect();
        assert_eq!(got, on_disk(&dir.join(d)), "{name} 的目录「{d}」");
        for p in set.programs.values() {
            for (stage, text) in &p.stages {
                assert!(text.is_ok(), "{name} {} {stage:?}：{}", p.path(), text.as_ref().unwrap_err());
            }
            assert!(p.stages.contains_key(&Stage::Fragment) || !p.compute.is_empty(), "{}", p.path());
        }
    }
    assert_eq!(pack.warnings, warnings, "{name} 的警告");
}

#[test]
fn derivative_loads() {
    check("Derivative", &[]);
}

#[test]
fn iteration_t_loads() {
    // 都是包自己写错的：键里多了 `program.`；界面里列了没有被 #ifdef 引用、不算选项的开关（Iris 里是一格空位）
    let mut want = Vec::new();
    for dim in ["world-1", "world1"] {
        want.extend((9..=13).map(|i| format!("shaders.properties 的 program.{dim}/program.composite{i}.enabled = 1：没有这样的程序名")));
    }
    want.extend(["DEBUG_COUNTER", "SODIUM_TEMPFIX"].map(|o| format!("screen.DEBUG 里的 {o} 不是选项")));
    check("iterationT", &want);
}
