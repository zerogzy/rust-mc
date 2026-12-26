//! 场景测试，编成一个程序：一种能力一个模块，跑一种能力用 `cargo test -p net --test scenario -- <能力>::`。
//! 新能力在这里加一行 `mod <能力>;`。确实不能和别的测试同一个进程的才单独留在 `tests/` 顶层，见 `test_layout.rs`。

#[path = "../common/mod.rs"]
mod common;
#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

mod net_channels;
mod net_connect;
mod net_limits;
mod net_session;
