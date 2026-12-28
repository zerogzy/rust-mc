//! `engine.dll`（openspec 变更 mod-dll，design.md D1）。自己没有代码，只把下面这些装进一个动态库。
//!
//! 可执行程序要写一句 `use engine as _;` 才会连它；没写的（各 crate 的测试）照旧全部静态连接。

pub use {glam, modapi, rayon, serde, serde_json, sim, world};
