//! 配置阶段的任务，照 `ConfigurationTask` 和 NeoForge 的 `ICustomConfigurationTask`、`RegisterConfigurationTasksEvent`。

use world::id::Identifier;

use crate::connection::ConnectionHandle;

/// 配置阶段要做完才能进游戏的一件事。
///
/// 做完的办法有两种：`tick` 返回真，或者对端回答的那条消息的处理器调 `PayloadContext::finish_current_task`。
pub trait ConfigurationTask: Send {
    /// 任务的名字，照 `ConfigurationTask.Type`。
    fn task_type(&self) -> Identifier;

    /// 轮到它时调一次，用 `connection` 发消息。返回错误时断开。
    fn start(&mut self, connection: &ConnectionHandle) -> Result<(), String>;

    /// 每次 `tick` 调一次，返回真表示做完了。
    fn tick(&mut self, connection: &ConnectionHandle) -> Result<bool, String> {
        let _ = connection;
        Ok(false)
    }
}

/// 收集任务，按加入的次序执行。
pub struct RegisterConfigurationTasksEvent {
    pub(crate) connection: ConnectionHandle,
    pub(crate) tasks: Vec<Box<dyn ConfigurationTask>>,
}

impl RegisterConfigurationTasksEvent {
    pub fn register(&mut self, task: impl ConfigurationTask + 'static) {
        self.tasks.push(Box::new(task));
    }

    /// 是哪条连接在配置，可以用 `has_channel` 看对端有没有装这个模组。
    pub fn connection(&self) -> &ConnectionHandle {
        &self.connection
    }
}
