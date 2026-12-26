//! 原版命令的状态。命令执行时要借整个控制器的宿主还在 `client` 的 `vanilla_commands`。

use sim::commands::{Commands, TitleCmd};
use std::collections::HashMap;
use std::sync::Arc;

/// 命令引擎，和命令要改、但不归玩家控制器管的东西：攒着，由 `App` 每帧取走。
#[derive(Default)]
pub struct State {
    pub engine: Commands,
    /// 世界的名字。
    pub world: String,
    /// 当前语言的文字（`Gui::words`），每帧换成最新的。
    pub words: Arc<HashMap<String, String>>,
    /// 聊天栏要多出来的几行（文字、颜色）。
    pub chat: Vec<(String, u32)>,
    pub titles: Vec<TitleCmd>,
}
