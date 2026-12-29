//! 接到登录流程上：专用服务器查登记，客户端去登记。

use std::net::IpAddr;
use std::sync::{Arc, Mutex};

use protocol::{Component, GameProfile, SessionJoiner, SessionVerifier, Unavailable, Uuid};

use crate::api::{Api, Error, Meta};
use crate::secret::Secret;

/// 配置里写的一个账号服务器。用到时才去找它的接口，找到以后记住。
#[derive(Debug)]
pub struct AccountServer {
    address: String,
    found: Mutex<Option<Arc<(Api, Meta)>>>,
}

impl AccountServer {
    pub fn new(address: impl Into<String>) -> AccountServer {
        AccountServer { address: address.into(), found: Mutex::default() }
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    /// 没找到过就去找。找的时候不拿着锁，几个人一起来最多各找一次。
    pub fn get(&self) -> Result<Arc<(Api, Meta)>, Error> {
        if let Some(f) = &*self.found.lock().unwrap() {
            return Ok(f.clone());
        }
        let found = Arc::new(Api::discover(&self.address)?);
        *self.found.lock().unwrap() = Some(found.clone());
        Ok(found)
    }
}

impl SessionVerifier for AccountServer {
    fn has_joined(&self, name: &str, server_hash: &str, ip: Option<IpAddr>) -> Result<Option<GameProfile>, Unavailable> {
        self.get().and_then(|s| s.0.has_joined(name, server_hash, ip)).map_err(|e| Unavailable(e.to_string()))
    }
}

/// 用一个角色去登记。
#[derive(Clone, Debug)]
pub struct Joiner {
    pub api: Api,
    pub access_token: Secret,
    pub profile: Uuid,
}

/// 登记不成时给玩家看的原因，照 `ClientHandshakePacketListenerImpl.authenticateServer`。
pub(crate) fn refused(e: Error) -> Component {
    let why = match e {
        Error::Rejected { .. } => Component::translatable("disconnect.loginFailedInfo.invalidSession"),
        _ => Component::translatable("disconnect.loginFailedInfo.serversUnavailable"),
    };
    Component::translatable_with("disconnect.loginFailedInfo", [why])
}

impl SessionJoiner for Joiner {
    fn join(&self, server_hash: &str) -> Result<(), Component> {
        self.api.join(&self.access_token, self.profile, server_hash).map_err(refused)
    }
}
