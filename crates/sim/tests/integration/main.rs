//! 场景测试以外的集成测试，用没装模组的注册表（引擎第一次取用时自动装的那份），编成一个程序：
//! 跑其中一个文件用 `cargo test -p sim --test integration -- <文件名>::`。
//! 要测试模组的放 `integration_mods/`：注册表一个进程只能装一次，这里的测试先取用了，那边就装不上。

mod machines;
mod tech_cc;
mod tech_machine;
mod tech_mek;
mod tech_multiblock;
mod tech_wire;
mod vanilla_numbers;
