//! 兼容桥（compat-bridge）在客户端这边的接法。

/// 命令行 `--no-java`：不跑 Java 模组。仓库根目录用来找 `run\java-home.txt`、`run\jre\`。
pub fn options() -> jvmbridge::Options {
    jvmbridge::Options { no_java: std::env::args().any(|a| a == "--no-java"), root: crate::paths::root(), homes: None }
}

/// 走桥模组自己的实体，玩家坐在上面（compat-bridge-3 design.md D7）。
pub struct Vehicles;

impl ::game::vehicle::Vehicles for Vehicles {
    fn set_riding(&mut self, entity: Option<i32>) {
        jvmbridge::set_riding(entity);
    }

    fn riding(&self) -> Option<i32> {
        jvmbridge::riding()
    }
}
