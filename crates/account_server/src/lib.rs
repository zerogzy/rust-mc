//! 账号服务器：账号、角色、皮肤，游戏客户端和游戏服务器用的 Yggdrasil 接口。
//!
//! 接口照《Yggdrasil 服务端技术规范》（authlib-injector）和 blessing-skin 的 `yggdrasil-api` 插件，
//! 只认一个接口根地址，所以换成 blessing-skin、LittleSkin 也能用。
//! 单独跑：`account_server serve <目录>`；嵌进别的程序：[`start`]。

pub mod config;
mod control;
mod db;
mod http;
mod image;
mod lang;
mod model;
mod options;
mod secret;
mod server;
mod signing;
mod site;

pub use config::{Clock, Config, Encryption, Mail, TlsFiles};
pub use control::command_in;
pub use model::{Permission, TextureKind};
pub use server::{AccountServer, start};
pub use site::{CommandError, NewUser, Refusal, Site, command, command_usage, needs_password};

use std::fmt;
use std::path::Path;

/// 起不来的原因，给人看的。
#[derive(Debug)]
pub struct StartError {
    why: String,
    in_use: bool,
}

impl StartError {
    pub(crate) fn new(why: impl Into<String>) -> StartError {
        StartError { why: why.into(), in_use: false }
    }

    pub(crate) fn io(path: &Path, e: std::io::Error) -> StartError {
        StartError::new(format!("{}：{e}", path.display()))
    }

    pub(crate) fn in_use(path: &Path) -> StartError {
        StartError { why: format!("{} 正被另一个账号服务器用着", path.display()), in_use: true }
    }

    /// 数据目录正被另一个进程用着。
    pub fn is_in_use(&self) -> bool {
        self.in_use
    }
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for StartError {}
