//! 场景测试：game-directory 的「指定游戏目录」「漏写目录」「单独指定的目录优先」「程序自带的数据」
//! （openspec 变更 launcher-support，specs/game-directory/spec.md）。
//!
//! 每个测试函数上面的注释写「game-directory / 需求名 / 场景名」。只用 `Dirs` 算路径，不起客户端；
//! 当前目录、exe 所在目录、仓库根目录都是临时目录里的，不碰真的 `run`。最后一条是守门测试（tasks.md 1.4）。

use crate::paths::Dirs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// 测试自己的临时目录，丢掉就删。
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rmc-test-game-dir-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("建临时目录");
        TempDir(dir)
    }

    /// 在里面建一个子目录。
    fn sub(&self, name: &str) -> PathBuf {
        let p = self.0.join(name);
        std::fs::create_dir_all(&p).expect("建子目录");
        p
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

fn text(p: &Path) -> &str {
    p.to_str().expect("临时目录的路径是 UTF-8")
}

// ---------------- 指定游戏目录 ----------------

// game-directory / 指定游戏目录 / 各种文件都在游戏目录里
#[test]
fn everything_is_in_the_game_dir() {
    let tmp = TempDir::new();
    let (repo, game) = (tmp.sub("repo"), tmp.sub("game"));
    // 当前目录就是仓库，漏用参数的位置会落到仓库里
    let d = Dirs::new(&args(&["--preset", "上次", "--game-dir", text(&game), "--offscreen"]), &repo, None, &repo).expect("目录给了，应成功");
    assert_eq!(d.game(), game);
    // 别的规格里写的 `run/…` 是游戏目录里的同名位置
    let places = [
        ("存档", d.saves(), "saves"),
        ("存档备份", d.backups(), "backups"),
        ("设置", d.options(), "options.json"),
        ("账号", d.account(), "account.json"),
        ("服务器列表", d.multiplayer(), ""),
        ("光影预设", d.presets(), "presets"),
        ("截图", d.screenshots(), "screenshots"),
        ("调试文件", d.debug(), "debug"),
        ("跑分报告", d.bench(), "bench-results"),
        ("缓存", d.cache(), "cache"),
        ("皮肤缓存", d.skins(), "cache/skins"),
        ("模组", d.mods(), "mods"),
        ("配置", d.config(), "config"),
        ("资源包", d.resource_packs(), "resourcepacks"),
        ("光影包", d.shader_packs(), "shaderpacks"),
    ];
    // 全部看完再断言，一处不对不盖住别的
    let bad: Vec<String> = places
        .iter()
        .filter(|(_, got, name)| *got != game.join(name) || got.starts_with(repo.join("run")))
        .map(|(what, got, name)| format!("{what}应是游戏目录里的 {name:?}，实际是 {}", got.display()))
        .collect();
    assert!(bad.is_empty(), "游戏目录是 {}：\n{}", game.display(), bad.join("\n"));
}

// game-directory / 指定游戏目录 / 不给参数
#[test]
fn default_is_run_in_the_repo() {
    let tmp = TempDir::new();
    let (repo, cwd) = (tmp.sub("repo"), tmp.sub("cwd"));
    for a in [args(&[]), args(&["--preset", "上次", "--offscreen"])] {
        let d = Dirs::new(&a, &cwd, None, &repo).expect("没有 --game-dir 时应成功");
        assert_eq!(d.game(), repo.join("run"), "参数 {a:?}");
        assert_eq!(d.mods(), repo.join("run").join("mods"), "参数 {a:?}");
    }
}

// game-directory / 指定游戏目录 / 目录还没有
#[test]
fn missing_game_dir_is_created() {
    let tmp = TempDir::new();
    // 上一级也没有
    let game = tmp.0.join("还没有").join("game");
    let d = Dirs::new(&args(&["--game-dir", text(&game)]), &tmp.0, None, &tmp.0).expect("目录不存在也应成功");
    assert!(!tmp.0.join("还没有").exists(), "对照：算路径时不建目录");
    d.create().expect("应建得出来");
    assert!(game.is_dir(), "启动后应有 {}", game.display());
    // 已经有了再启动一次，里面的东西还在
    std::fs::write(game.join("options.json"), "{}").unwrap();
    d.create().expect("已经有了也应成功");
    assert_eq!(std::fs::read_to_string(game.join("options.json")).unwrap(), "{}");
}

// game-directory / 指定游戏目录 / 相对路径
#[test]
fn relative_game_dir_is_from_cwd() {
    let tmp = TempDir::new();
    let (cwd, repo) = (tmp.sub("cwd"), tmp.sub("repo"));
    let d = Dirs::new(&args(&["--game-dir", "game"]), &cwd, None, &repo).expect("应成功");
    assert!(d.game().is_absolute(), "应是绝对路径，实际是 {}", d.game().display());
    assert_eq!(d.game(), cwd.join("game"));
}

// ---------------- 漏写目录 ----------------

// game-directory / 漏写目录 / 参数在最后
#[test]
fn game_dir_without_value_fails() {
    let tmp = TempDir::new();
    // 空字符串是 design.md D1 写的
    for a in [
        args(&["--game-dir"]),
        args(&["--preset", "上次", "--game-dir"]),
        args(&["--game-dir", "--offscreen"]),
        args(&["--game-dir", "--config", text(&tmp.0)]),
        args(&["--game-dir", ""]),
    ] {
        match Dirs::new(&a, &tmp.0, None, &tmp.0) {
            Ok(d) => panic!("参数 {a:?} 漏写了目录，应返回错误，实际用了 {}", d.game().display()),
            Err(e) => assert!(e.contains("--game-dir"), "参数 {a:?} 的错误里应含有 --game-dir，实际是：{e}"),
        }
    }
}

// ---------------- 单独指定的目录优先 ----------------

// game-directory / 单独指定的目录优先 / 两个都给
#[test]
fn config_arg_wins_over_game_dir() {
    let tmp = TempDir::new();
    let (a, b, repo) = (tmp.sub("A"), tmp.sub("B"), tmp.sub("repo"));
    for list in [args(&["--game-dir", text(&a), "--config", text(&b)]), args(&["--config", text(&b), "--game-dir", text(&a)])] {
        assert_eq!(crate::modconfig::dir(&list).as_ref(), Ok(&b), "参数 {list:?} 的配置目录");
        let d = Dirs::new(&list, &repo, None, &repo).expect("应成功");
        assert_eq!(d.mods(), a.join("mods"), "参数 {list:?} 的模组目录");
    }
}

// ---------------- 程序自带的数据 ----------------

// game-directory / 程序自带的数据 / 打包后的程序
#[test]
fn packaged_data_is_next_to_the_exe() {
    let tmp = TempDir::new();
    let (repo, exe, game) = (tmp.sub("repo"), tmp.sub("exe"), tmp.sub("game"));
    // 仓库里也有，看是不是优先用 exe 旁边的
    for d in ["repo/shaders", "repo/rules", "exe/shaders", "exe/rules"] {
        tmp.sub(d);
    }
    // 自带的数据和游戏目录在哪没有关系
    for a in [args(&[]), args(&["--game-dir", text(&game)])] {
        let d = Dirs::new(&a, &tmp.0, Some(&exe), &repo).expect("应成功");
        assert_eq!((d.shaders(), d.rules()), (exe.join("shaders"), exe.join("rules")), "参数 {a:?}");
        assert_eq!(d.test_data("crates/x"), exe.join("crates/x"), "测试视图的数据也在 exe 旁边，参数 {a:?}");
    }
}

// game-directory / 程序自带的数据 / 开发时
#[test]
fn incomplete_data_falls_back_to_the_repo() {
    let cases: [&[&str]; 3] = [&[], &["shaders"], &["rules"]];
    for has in cases {
        let tmp = TempDir::new();
        let (repo, exe) = (tmp.sub("repo"), tmp.sub("exe"));
        for name in ["repo/shaders", "repo/rules"] {
            tmp.sub(name);
        }
        for name in has {
            std::fs::create_dir(exe.join(name)).unwrap();
        }
        let d = Dirs::new(&args(&[]), &exe, Some(&exe), &repo).expect("应成功");
        assert_eq!((d.shaders(), d.rules()), (repo.join("shaders"), repo.join("rules")), "exe 旁边只有 {has:?}");
        assert_eq!(d.test_data("crates/x"), repo.join("crates/x"), "exe 旁边只有 {has:?}");
    }
}

// ---------------- 守门 ----------------

/// 这一行自己拼了 `run` 目录吗。注释不算，给人看的文字也不算（只认拿去当路径的写法）。
fn builds_run(line: &str) -> bool {
    let line = line.trim_start();
    let code = if line.starts_with("//") { "" } else { line.split(" //").next().unwrap() };
    let calls = ["join(", "push(", "Path::new(", "PathBuf::from("];
    let names = ["\"run\"", "\"run/", "\"run\\\\", "r\"run\\"];
    calls.iter().any(|c| names.iter().any(|n| code.contains(&format!("{c}{n}")))) || code.contains("../run/") || code.contains("../run\"")
}

/// 去掉文件里的单元测试（`#[cfg(test)]` 的 `mod … { }`），剩下的 (第几行, 内容)。
fn without_tests(text: &str) -> Vec<(usize, &str)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i] == "#[cfg(test)]" && lines.get(i + 1).is_some_and(|l| l.starts_with("mod ") && l.ends_with('{')) {
            // 顶格的右括号是模块的结尾
            while i < lines.len() && lines[i] != "}" {
                i += 1;
            }
        } else {
            out.push((i + 1, lines[i]));
        }
        i += 1;
    }
    out
}

// 守门（tasks.md 1.4）：除了 paths.rs 和测试，不许自己拼 `run` 目录，否则 `--game-dir` 管不到那一处
#[test]
fn only_paths_builds_run() {
    for l in ["let d = root().join(\"run\");", "    .join(\"run/mods\")", "Path::new(\"run\")", "p.push(\"run\\\\cache\");", "concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../run/mods\")"] {
        assert!(builds_run(l), "对照：{l} 应认得出");
    }
    for l in ["// 以前是 root().join(\"run\")", "let d = paths::mods(); // 不用 join(\"run\")", "\"放在 run/shaderpacks/ 里\"", "d.join(\"runes\")"] {
        assert!(!builds_run(l), "对照：{l} 不该算");
    }
    let sample = without_tests("a\n#[cfg(test)]\nmod tests {\n    b\n}\nc\n");
    assert_eq!(sample, [(1, "a"), (6, "c")], "对照：单元测试去得掉，后面的还在");

    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let (mut files, mut bad) = (0, Vec::new());
    let mut dirs = vec![src.clone()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                dirs.push(p);
                continue;
            }
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            if !name.ends_with(".rs") || name.starts_with("scenario_") || p == src.join("paths.rs") {
                continue;
            }
            files += 1;
            let text = std::fs::read_to_string(&p).unwrap();
            let at = p.strip_prefix(&src).unwrap().display();
            bad.extend(without_tests(&text).into_iter().filter(|(_, l)| builds_run(l)).map(|(i, l)| format!("{at}:{i}: {}", l.trim())));
        }
    }
    assert!(files > 50, "前提：扫到了源码，只有 {files} 个文件");
    assert!(bad.is_empty(), "游戏目录里的位置要从 paths 取，不自己拼 run：\n{}", bad.join("\n"));
}
