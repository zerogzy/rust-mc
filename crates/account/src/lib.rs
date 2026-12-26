//! 账号服务器的客户端这一侧，照 authlib-injector 的「Yggdrasil 服务端技术规范」。
//!
//! 客户端和专用服务器都只认一个接口根地址，对面是谁写的都行。[`Api`] 的函数都要等网络，不能在游戏线程上调；
//! 界面用 [`Login`]（登录、存令牌）和 [`Skins`]（皮肤、披风），它们把网络放在后台。

mod api;
#[cfg(feature = "fake-server")]
pub mod fake;
mod login;
mod secret;
mod server;
mod skins;
mod textures;

pub use api::{Api, Error, Meta, ProfileName, Session};
pub use login::{Account, Login, Problem, Server, Status};
pub use secret::Secret;
pub use server::{AccountServer, Joiner};
pub use skins::{Image, PlayerSkin, Skins, default_skin};
pub use textures::{PublicKey, SignatureState, SkinModel, Texture, Textures, is_allowed_domain};
