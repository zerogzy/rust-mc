//! 场景测试以外的集成测试，编成一个程序：跑其中一个文件用 `cargo test -p mousetweaks --test integration -- <文件名>::`。

#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

mod jar_mousetweaks;
