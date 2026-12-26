//! 登录时验证账号，照 `ServerLoginPacketListenerImpl`、`ClientHandshakePacketListenerImpl` 和 `MinecraftSessionService`。
//!
//! 和原版不一样的地方：原版用 AES 密钥和服务器的 RSA 公钥算登记用的字符串，之后用 AES 加密整条连接。这里传输层已经加密，
//! 用它给的会话密钥（`net::ConnInfo::session`）代替这两样，一样防得住中间人转发（openspec 变更 account-login，design.md D1）。

use std::net::IpAddr;
use std::sync::mpsc::{Receiver, sync_channel};

use crate::component::Component;
use crate::uuid::GameProfile;

/// 账号服务器连不上，内容是给服主看的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unavailable(pub String);

/// 服务端问账号服务器。在单独的线程上调，可以等网络。
pub trait SessionVerifier: Send + Sync {
    /// 照 `hasJoinedServer`：这个名字的玩家用 `server_hash` 登记过没有，登记过就返回他的档案。
    fn has_joined(&self, name: &str, server_hash: &str, ip: Option<IpAddr>) -> Result<Option<GameProfile>, Unavailable>;
}

/// 客户端去账号服务器登记。在单独的线程上调，可以等网络。
pub trait SessionJoiner: Send + Sync {
    /// 照 `joinServer`。错误是断开时显示的原因。
    fn join(&self, server_hash: &str) -> Result<(), Component>;
}

/// 登记用的字符串：`SHA1(服务器 id ‖ 会话密钥 ‖ 挑战)`，写法照原版的 `new BigInteger(digest).toString(16)`。
pub(crate) fn server_hash(server_id: &str, session: &[u8; 32], challenge: &[u8]) -> String {
    let mut h = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
    [server_id.as_bytes(), session, challenge].into_iter().for_each(|p| h.update(p));
    signed_hex(h.finish().as_ref().try_into().expect("SHA-1 是 20 字节"))
}

/// 补码的有符号大整数写成十六进制：负的前面是 `-`，不留前导零。
fn signed_hex(mut n: [u8; 20]) -> String {
    let negative = n[0] & 0x80 != 0;
    if negative {
        let mut carry = true;
        for b in n.iter_mut().rev() {
            (*b, carry) = (!*b).overflowing_add(carry as u8);
        }
    }
    let hex: String = n.iter().map(|b| format!("{b:02x}")).collect();
    let digits = hex.trim_start_matches('0');
    format!("{}{}", if negative { "-" } else { "" }, if digits.is_empty() { "0" } else { digits })
}

/// 在单独的线程上做，结果从返回的这一头取。线程没起来或者崩了，取的时候是断开的。
pub(crate) fn in_background<T: Send + 'static>(name: &str, f: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (tx, rx) = sync_channel(1);
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// wiki.vg 给的原版对照值：对名字做 SHA-1。
    #[test]
    fn reference_values() {
        for (name, want) in [
            ("Notch", "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48"),
            ("jeb_", "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1"),
            ("simon", "88e16a1019277b15d58faf0541e11910eb756f6"),
        ] {
            let d = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, name.as_bytes());
            assert_eq!(signed_hex(d.as_ref().try_into().unwrap()), want);
        }
        assert_eq!(signed_hex([0; 20]), "0");
        assert_eq!(signed_hex([0xff; 20]), "-1");
    }

    #[test]
    fn every_input_matters() {
        let base = server_hash("", &[1; 32], &[1, 2, 3, 4]);
        assert_ne!(base, server_hash("", &[2; 32], &[1, 2, 3, 4]));
        assert_ne!(base, server_hash("", &[1; 32], &[1, 2, 3, 5]));
    }
}
