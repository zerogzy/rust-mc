//! 客户端主线程的栈要大一点：Windows 默认 1 MiB，而函数文件、命令存储里的 SNBT 照原版能套 512 层，
//! 逐层递归解析要将近 1 MiB（openspec 变更 vanilla-commands），撑爆了整个游戏直接退出。

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/STACK:8388608");
    }
}
