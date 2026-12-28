//! 场景测试，编成一个程序：一种能力一个模块，跑一种能力用 `cargo test -p pointblank --test scenario -- <模块>::`。
//! 新模块在这里加一行 `mod <模块>;`。确实不能和别的测试同一个进程的才单独留在 `tests/` 顶层，见 `test_layout.rs`。

#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

// `src/testkit.rs` 里写的是 `crate::`
use pointblank::{RESOURCES, act, client, data, net, setup};

#[path = "../../src/testkit.rs"]
mod testkit;

mod guns;
mod players;
