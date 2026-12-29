//! 启动器传来的账号，照原版的 `net.minecraft.client.User`，加上 `Minecraft.profileFuture`（launcher-account 的 design.md D3）。
//!
//! 名字和 UUID 建好就有；皮肤在别的线程上查一次。不登录、不刷新、不吊销，令牌也不写到哪里去，那些是启动器的事。

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use protocol::{Component, GameProfile, Property, SessionJoiner, Uuid};

use crate::api::{Api, Error, Meta};
use crate::secret::Secret;
use crate::server::{AccountServer, Joiner, refused};

/// 找到的账号服务器。
pub type Server = Arc<(Api, Meta)>;

/// 在后台查到的：账号服务器和角色的属性。
type Found = Result<(Server, Vec<Property>), Error>;

/// 这次启动玩的是谁。
#[derive(Debug)]
pub struct User {
    profile: GameProfile,
    online: Option<Online>,
}

#[derive(Debug)]
struct Online {
    at: Arc<AccountServer>,
    access: Secret,
    asked: Option<Receiver<Found>>,
    server: Option<Server>,
}

impl User {
    /// 没有账号。
    pub fn offline(id: Uuid, name: &str) -> User {
        User { profile: GameProfile { id, name: name.into(), properties: Vec::new() }, online: None }
    }

    /// 有账号：`root` 是账号服务器的接口根地址。马上返回，皮肤在后台查。
    pub fn online(id: Uuid, name: &str, root: &str, access: Secret) -> User {
        let at = Arc::new(AccountServer::new(root));
        let (tx, rx) = channel();
        let server = at.clone();
        let _ = std::thread::Builder::new().name("account".into()).spawn(move || {
            let find = || {
                let server = server.get()?;
                let found = server.0.profile(id)?;
                Ok((server, found.filter(|p| p.id == id).map(|p| p.properties).unwrap_or_default()))
            };
            let _ = tx.send(find());
        });
        User { online: Some(Online { at, access, asked: Some(rx), server: None }), ..User::offline(id, name) }
    }

    /// 现在知道的档案，不等。皮肤查到以前没有属性。
    pub fn profile(&self) -> &GameProfile {
        &self.profile
    }

    /// 等皮肤查完再给，照 `Minecraft.getGameProfile`。最多等到请求自己的时限。
    pub fn game_profile(&mut self) -> GameProfile {
        if let Some(rx) = self.online.as_mut().and_then(|o| o.asked.take())
            && let Ok(found) = rx.recv()
        {
            self.found(found);
        }
        self.profile.clone()
    }

    /// 每帧一次：收后台查到的。
    pub fn poll(&mut self) {
        let Some(online) = &mut self.online else { return };
        match online.asked.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => {}
            Some(Err(TryRecvError::Disconnected)) => online.asked = None,
            Some(Ok(found)) => {
                online.asked = None;
                self.found(found);
            }
        }
    }

    fn found(&mut self, found: Found) {
        match found {
            Ok((server, properties)) => {
                self.profile.properties = properties;
                if let Some(o) = &mut self.online {
                    o.server = Some(server);
                }
            }
            Err(e) => eprintln!("没能从账号服务器查到自己的皮肤：{e}"),
        }
    }

    /// 有没有账号。
    pub fn is_online(&self) -> bool {
        self.online.is_some()
    }

    /// 账号服务器和它的介绍；离线的、还没查到的没有。
    pub fn server(&self) -> Option<&Server> {
        self.online.as_ref()?.server.as_ref()
    }

    /// 对局域网开放时向它查来客登记过没有。离线的没有。
    pub fn account_server(&self) -> Option<Arc<AccountServer>> {
        Some(self.online.as_ref()?.at.clone())
    }

    /// 进服务器时用它去登记。离线的没有。
    pub fn joiner(&self) -> Option<Arc<dyn SessionJoiner>> {
        let o = self.online.as_ref()?;
        Some(Arc::new(Join { at: o.at.clone(), access: o.access.clone(), profile: self.profile.id }))
    }
}

/// 登记的时候才找接口：启动时账号服务器关着、后来开了，照样能进服务器。
struct Join {
    at: Arc<AccountServer>,
    access: Secret,
    profile: Uuid,
}

impl SessionJoiner for Join {
    fn join(&self, server_hash: &str) -> Result<(), Component> {
        let server = self.at.get().map_err(refused)?;
        Joiner { api: server.0.clone(), access_token: self.access.clone(), profile: self.profile }.join(server_hash)
    }
}
