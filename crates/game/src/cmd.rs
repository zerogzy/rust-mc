//! 原版命令的状态。执行和宿主在 `command.rs`。

use sim::commands::{Commands, Titled};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

/// 命令引擎，和命令要改、但不归玩家控制器管的东西：攒着，由 `App` 每帧取走。
#[derive(Default)]
pub struct State {
    pub engine: Commands,
    /// 和 `engine.me` 一样：命令跑着的时候引擎不在这里。用 [`crate::Game::set_me`] 改。
    pub me: sim::commands::Me,
    /// 世界的名字。
    pub world: String,
    /// `/debug function` 的文件放哪；None 时那条命令报写不了。
    pub debug_dir: Option<PathBuf>,
    /// 换成本地时间（年月日时分秒），要系统接口，由外面给；None 时用 UTC。
    pub local_time: Option<fn(SystemTime) -> [u16; 6]>,
    /// 当前语言的文字（`Gui::words`），每帧换成最新的。
    pub words: Arc<HashMap<String, String>>,
    /// 聊天栏要多出来的几行，由看的一方翻译。
    pub chat: Vec<sim::hooks::command::Text>,
    /// 说给所有人、手边没有服务器来记日志的（函数里、进度的奖励里），等它来取。
    pub log: Vec<sim::hooks::command::Text>,
    pub titles: Vec<Titled>,
    /// 要打开的对话框，None 是关掉；依次来。
    pub dialogs: Vec<Option<Arc<sim::commands::dialog::Dialog>>>,
}
