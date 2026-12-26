//! 场景测试以外的集成测试，编成一个程序：跑其中一个文件用 `cargo test -p structure --test integration -- <文件名>::`。

#[path = "../common/mod.rs"]
mod common;

mod jar_structure_jigsaw;
mod jar_structure_templates;
