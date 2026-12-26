//! 场景测试，编成一个程序：一种能力一个模块，跑一种能力用 `cargo test -p modapi --test scenario -- <能力>::`。
//! 新能力在这里加一行 `mod <能力>;`。确实不能和别的测试同一个进程的才单独留在 `tests/` 顶层，见 `test_layout.rs`。

#[path = "../../../../tools/ci/test_layout.rs"]
mod test_layout;

mod client_extensions;
mod client_render_extensions;
mod entity_rendering;
mod mod_client_events;
