//! 兼容桥（compat-bridge）在客户端这边的接法。

/// 命令行 `--no-java`：不跑 Java 模组。`java-home.txt`、`jre\` 在游戏目录里找。
pub fn options() -> jvmbridge::Options {
    jvmbridge::Options { no_java: std::env::args().any(|a| a == "--no-java"), java_dir: crate::paths::game(), ..Default::default() }
}
