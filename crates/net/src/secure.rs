//! 会话密钥，和 WebSocket 上的端到端加密（`account-login` 的 design.md D1）。
//!
//! 两端各出一个临时 X25519 公钥，放在握手的 hello、welcome 里。算出来的密钥只有两端知道：中间人不换公钥就看不到内容，
//! 换了两边算出来的就不一样，登录验证（`protocol`）会发现。

use bytes::BytesMut;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::agreement::{EphemeralPrivateKey, UnparsedPublicKey, X25519, agree_ephemeral};
use ring::{digest, hkdf, rand};

pub(crate) const PUBLIC_KEY: usize = 32;
/// 每一帧加密以后长这么多。
pub(crate) const TAG: usize = 16;

/// 自己这边的临时密钥。
pub(crate) struct Exchange {
    private: EphemeralPrivateKey,
    pub public: [u8; PUBLIC_KEY],
}

/// 一个方向的密钥。一帧用掉一个计数，所以重放、调换、漏掉都解不开。
pub(crate) struct Key {
    key: LessSafeKey,
    count: u64,
}

pub(crate) struct Secrets {
    pub session: [u8; 32],
    pub send: Key,
    pub recv: Key,
}

impl Exchange {
    pub fn new() -> Result<Exchange, String> {
        let bad = |_| "取不到随机数".to_owned();
        let private = EphemeralPrivateKey::generate(&X25519, &rand::SystemRandom::new()).map_err(bad)?;
        let public = private.compute_public_key().map_err(bad)?;
        let public = public.as_ref().try_into().expect("X25519 的公钥是 32 字节");
        Ok(Exchange { private, public })
    }

    /// `hello`、`welcome` 是两条握手数据的原样字节；`exported` 是外面那层加密的导出密钥，没有就空着。
    pub fn finish(
        self,
        client: bool,
        peer: &[u8; PUBLIC_KEY],
        hello: &[u8],
        welcome: &[u8],
        exported: &[u8],
    ) -> Result<Secrets, String> {
        let mut h = digest::Context::new(&digest::SHA256);
        for part in [hello, welcome, exported] {
            h.update(&(part.len() as u64).to_le_bytes());
            h.update(part);
        }
        let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, h.finish().as_ref());
        let secret = agree_ephemeral(self.private, &UnparsedPublicKey::new(&X25519, peer), |s| salt.extract(s))
            .map_err(|_| "对方的公钥不对".to_owned())?;
        let expand = |info: &str| {
            let mut out = [0; 32];
            let info = [info.as_bytes()];
            let okm = secret.expand(&info, hkdf::HKDF_SHA256).expect("32 字节不超过上限");
            okm.fill(&mut out).expect("长度就是 32");
            out
        };
        let (to_server, to_client) = (Key::new(&expand("rmc to server")), Key::new(&expand("rmc to client")));
        let (send, recv) = if client { (to_server, to_client) } else { (to_client, to_server) };
        Ok(Secrets { session: expand("rmc session"), send, recv })
    }
}

impl Key {
    fn new(key: &[u8; 32]) -> Key {
        let key = UnboundKey::new(&AES_256_GCM, key).expect("长度就是 32");
        Key { key: LessSafeKey::new(key), count: 0 }
    }

    /// 每个计数只用一次。64 位用不完。
    fn nonce(&mut self) -> Nonce {
        let mut n = [0; 12];
        n[..8].copy_from_slice(&self.count.to_le_bytes());
        self.count += 1;
        Nonce::assume_unique_for_key(n)
    }

    /// 就地加密，后面接上校验。
    pub fn seal(&mut self, frame: &mut BytesMut) {
        let nonce = self.nonce();
        self.key.seal_in_place_append_tag(nonce, Aad::empty(), frame).expect("一帧远小于 64 GiB");
    }

    /// 就地解密，去掉校验。
    pub fn open(&mut self, frame: &mut BytesMut) -> Result<(), String> {
        let nonce = self.nonce();
        let n = self.key.open_in_place(nonce, Aad::empty(), frame).map_err(|_| "数据被改过或次序不对".to_owned())?.len();
        frame.truncate(n);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(change: impl Fn(&mut Vec<u8>)) -> (Secrets, Secrets) {
        let (c, s) = (Exchange::new().unwrap(), Exchange::new().unwrap());
        let (cp, sp) = (c.public, s.public);
        let mut hello = b"hello".to_vec();
        let client = c.finish(true, &sp, &hello, b"welcome", b"").unwrap();
        change(&mut hello);
        (client, s.finish(false, &cp, &hello, b"welcome", b"").unwrap())
    }

    #[test]
    fn both_ends_agree() {
        let (mut c, mut s) = pair(|_| {});
        assert_eq!(c.session, s.session);
        for i in 0..3u8 {
            let mut f = BytesMut::from(&[i; 100][..]);
            c.send.seal(&mut f);
            assert_eq!(f.len(), 100 + TAG);
            assert!(!f.windows(4).any(|w| w == [i; 4]));
            s.recv.open(&mut f).unwrap();
            assert_eq!(f[..], [i; 100]);
        }
        // 反方向是另一把
        let mut f = BytesMut::from(&b"x"[..]);
        s.send.seal(&mut f);
        assert!(s.recv.open(&mut f.clone()).is_err());
        c.recv.open(&mut f).unwrap();
    }

    #[test]
    fn changed_handshake_changes_the_session() {
        let (c, s) = pair(|h| h[0] ^= 1);
        assert_ne!(c.session, s.session);
    }

    #[test]
    fn replayed_changed_or_short_frames_fail() {
        let (mut c, mut s) = pair(|_| {});
        let mut f = BytesMut::from(&b"abc"[..]);
        c.send.seal(&mut f);
        s.recv.open(&mut f.clone()).unwrap();
        assert!(s.recv.open(&mut f).is_err(), "重放");
        let mut f = BytesMut::from(&b"abc"[..]);
        c.send.seal(&mut f);
        c.send.seal(&mut f);
        f[1] ^= 1;
        assert!(s.recv.open(&mut f).is_err(), "改过");
        assert!(s.recv.open(&mut BytesMut::from(&b"abc"[..])).is_err(), "比校验还短");
    }

    #[test]
    fn bad_public_key_is_an_error() {
        assert!(Exchange::new().unwrap().finish(true, &[0; 32], b"", b"", b"").is_err());
    }
}
