//! 场景测试，编成一个程序：一种能力一个模块，跑一种能力用 `cargo test -p modload --test scenario -- <能力>::`。

#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

mod mods_folder;
