//! 兼容桥（compat-bridge）在客户端这边的选项。

/// 命令行 `--no-java`：不跑 Java 模组。仓库根目录用来找 `run\java-home.txt`、`run\jre\`。
pub fn options() -> jvmbridge::Options {
    jvmbridge::Options { no_java: std::env::args().any(|a| a == "--no-java"), root: crate::paths::root(), homes: None }
}
