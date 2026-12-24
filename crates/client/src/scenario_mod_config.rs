//! 场景测试：mod-config 的「客户端的配置目录」（openspec 变更 mod-config-commands，specs/mod-config/spec.md）。
//!
//! 每个测试函数上面的注释写「mod-config / 需求名 / 场景名」。只测命令行参数解析出哪个目录，不加载、不写文件。

use crate::modconfig::dir;
use modtest::ConfigDir;
use std::path::Path;

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

// mod-config / 客户端的配置目录 / 换配置目录
#[test]
fn config_arg_changes_dir() {
    let tmp = ConfigDir::new();
    let path = tmp.path().to_str().expect("临时目录的路径是 UTF-8");
    assert_eq!(dir(&args(&["--config", path])).as_deref(), Ok(tmp.path()));
    // 夹在别的参数中间也一样
    assert_eq!(dir(&args(&["--preset", "上次", "--config", path, "--offscreen"])).as_deref(), Ok(tmp.path()));
    // 没有这个参数时是 run/config
    for a in [args(&[]), args(&["--preset", "上次"])] {
        let got = dir(&a).expect("没有 --config 时应成功");
        assert!(got.ends_with(Path::new("run").join("config")), "参数 {a:?} 应得到 run/config，实际是 {}", got.display());
    }
}

// mod-config / 客户端的配置目录 / 没给目录
#[test]
fn config_arg_without_dir_fails() {
    for a in [args(&["--config"]), args(&["--preset", "上次", "--config"])] {
        let err = dir(&a).expect_err("--config 后面没有目录，应返回错误");
        assert!(err.contains("--config"), "错误里应含有 --config，实际是：{err}");
    }
}
