//! 场景测试以外的集成测试，编成一个程序：跑其中一个文件用 `cargo test -p jvmbridge --test integration -- <文件名>::`。

#[path = "../common/mod.rs"]
mod common;

mod bench_bridge;
mod bench_bridge_waddles;
mod jar_compat_bridge;
mod jar_compat_bridge_foods;
mod jar_compat_bridge_furniture;
mod jar_compat_bridge_waddles;
