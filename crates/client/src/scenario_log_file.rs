//! 场景测试：game-directory 的「输出写进文件」（openspec 变更 launcher-support，specs/game-directory/spec.md，design.md D9）。
//!
//! 每个测试函数上面的注释写「game-directory / 需求名 / 场景名」。`redirect` 换的是整个进程的标准输出和标准错误，
//! 所以只在子进程里调，父进程看文件。

use crate::logfile::file;

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

// game-directory / 输出写进文件 / 漏写文件
#[test]
fn log_without_file_fails() {
    let cwd = std::env::temp_dir();
    for a in [args(&["--log"]), args(&["--preset", "上次", "--log"]), args(&["--log", "--offscreen"]), args(&["--log", ""])] {
        let err = file(&a, &cwd).expect_err("--log 后面没有文件，应返回错误");
        assert!(err.contains("--log"), "参数 {a:?} 的错误里应含有 --log，实际是：{err}");
    }
}

// game-directory / 输出写进文件（需求正文：相对路径按启动时的当前目录算；没有这个参数时照旧）
#[test]
fn relative_log_is_from_cwd() {
    // 只算路径，不建文件
    let cwd = std::env::temp_dir().join("rmc-test-log-cwd");
    assert_eq!(file(&args(&["--offscreen", "--log", "logs/client.log"]), &cwd), Ok(Some(cwd.join("logs/client.log"))));
    let absolute = std::env::temp_dir().join("rmc-test-log-other").join("client.log");
    assert_eq!(file(&args(&["--log", absolute.to_str().expect("临时目录的路径是 UTF-8")]), &cwd), Ok(Some(absolute.clone())));
    assert_eq!(file(&args(&["--preset", "上次"]), &cwd), Ok(None));
}

/// 真的换掉输出，design.md D9 只做 Windows。
#[cfg(windows)]
mod redirected {
    use super::args;
    use crate::logfile::{file, redirect};
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// 子进程里的环境变量：日志文件；这一次启动写的字。
    const LOG: &str = "RMC_TEST_LOG_FILE";
    const WORD: &str = "RMC_TEST_LOG_WORD";

    /// 测试自己的临时目录，丢掉就删。
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!("rmc-test-log-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("建临时目录");
            TempDir(dir)
        }

        /// 命令行 `--log <临时目录>/logs/client.log` 得到的文件。
        fn log(&self) -> PathBuf {
            let given = self.0.join("logs").join("client.log");
            let a = args(&["--log", given.to_str().expect("临时目录的路径是 UTF-8")]);
            assert_eq!(file(&a, &self.0), Ok(Some(given.clone())));
            given
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 标准输出、标准错误各写的那一行。
    fn lines(word: &str) -> [String; 2] {
        [format!("{word}，写到标准输出"), format!("{word}，写到标准错误")]
    }

    /// 在子进程里：换掉输出，两边各写一行，返回 true。在父进程里什么也不做。
    fn child() -> bool {
        let Some(log) = std::env::var_os(LOG) else { return false };
        redirect(Path::new(&log)).expect("应换得成");
        let [out, err] = lines(&std::env::var(WORD).expect("父进程应给要写的字"));
        println!("{out}");
        eprintln!("{err}");
        true
    }

    /// 启动一次：把这个测试程序再跑一遍，只跑 `test`，返回文件的内容。
    /// 不用 `testkit::in_child`：它在子进程的标准输出里找 `1 passed`，换掉以后那一行也进了文件。
    fn launch(test: &str, log: &Path, word: &str) -> String {
        // 测试程序里的测试名不带 crate 名
        let name = test.split_once("::").map_or(test, |(_, rest)| rest);
        let out = Command::new(std::env::current_exe().expect("找不到测试程序"))
            .args([name, "--exact", "--nocapture", "--test-threads=1"])
            .env(LOG, log)
            .env(WORD, word)
            .output()
            .expect("跑不起子进程");
        let piped = format!("{}\n{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let bytes = std::fs::read(log).unwrap_or_else(|e| panic!("{} 读不到：{e}\n子进程的输出：{piped}", log.display()));
        assert!(out.status.success(), "子进程失败了，{}\n文件：{}\n子进程的输出：{piped}", out.status, String::from_utf8_lossy(&bytes));
        let text = String::from_utf8(bytes).expect("文件应是 UTF-8");
        for l in lines(word) {
            assert!(text.lines().any(|t| t == l), "文件里应有一行「{l}」，实际是：\n{text}");
            assert!(!piped.contains(&l), "「{l}」不该还写到原来的输出：\n{piped}");
        }
        text
    }

    // game-directory / 输出写进文件 / 写进文件
    #[test]
    fn both_outputs_go_to_the_file() {
        if child() {
            return;
        }
        let tmp = TempDir::new("both");
        let log = tmp.log();
        assert!(!tmp.0.join("logs").exists(), "前提：上级目录还不存在");
        launch(concat!(module_path!(), "::both_outputs_go_to_the_file"), &log, "中文");
    }

    // game-directory / 输出写进文件 / 再启动一次
    #[test]
    fn next_launch_starts_over() {
        if child() {
            return;
        }
        let tmp = TempDir::new("again");
        let log = tmp.log();
        let test = concat!(module_path!(), "::next_launch_starts_over");
        // 上一次写得长得多，只从头覆盖、不清掉的话后面会剩下
        launch(test, &log, &"上一次".repeat(500));
        let text = launch(test, &log, "这一次");
        assert!(!text.contains("上一次"), "文件里还有上一次启动写的：\n{text}");
    }
}
