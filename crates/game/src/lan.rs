//! 单人世界对局域网开放（openspec 变更 open-to-lan）。照 26.3 `IntegratedServer.{publishServer,unpublishServer,setGuestCommandAccess,setForceGameMode}`。
//! 端口和连接在 `server` 那一侧，这里只有接口和不进存档的几个值。

use crate::Game;

/// 开端口的那一侧（`server::Lan`）。都是当场做完的。
pub trait LanHost: Send {
    /// 开放着的端口。
    fn port(&self) -> Option<u16>;
    /// `port` 是 0 时由系统分配，得到真正的端口。
    fn publish(&mut self, port: u16) -> Result<u16, String>;
    /// 断开来客，放掉端口。本来就没开放是 false。
    fn unpublish(&mut self) -> bool;
}

pub struct Lan {
    /// 专用服务器、测试里没有。
    pub host: Option<Box<dyn LanHost>>,
    /// 来客有没有 2 级命令权限（`guestCommandAccess`）。
    pub guest_commands: bool,
    /// 没有 2 级权限的玩家固定用世界的默认模式（`forceGameMode`）。
    pub force_mode: bool,
}

impl Default for Lan {
    fn default() -> Self {
        Self { host: None, guest_commands: false, force_mode: true }
    }
}

impl Lan {
    pub fn port(&self) -> Option<u16> {
        self.host.as_ref()?.port()
    }
}

impl Game {
    /// 得到端口；开不了或者已经开着是 None。
    pub fn publish(&mut self, port: u16) -> Option<u16> {
        let host = self.lan.host.as_mut().filter(|h| h.port().is_none())?;
        host.publish(port).inspect_err(|e| eprintln!("对局域网开放失败：{e}")).ok()
    }

    pub fn unpublish(&mut self) -> bool {
        self.lan.host.as_mut().is_some_and(|h| h.unpublish())
    }

    pub fn set_guest_commands(&mut self, on: bool) {
        self.lan.guest_commands = on;
        self.update_game_mode_based_on_permission();
    }

    pub fn set_force_mode(&mut self, on: bool) {
        self.lan.force_mode = on;
        self.update_game_mode_based_on_permission();
    }
}
