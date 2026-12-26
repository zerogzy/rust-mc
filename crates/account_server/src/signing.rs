//! 角色属性的签名密钥和玩家证书。

use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use getrandom::SysRng;
use rsa::PrivateKey;
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey, LineEnding};
use sha1::Sha1;
use sha2::{Digest, Sha256};

use crate::StartError;

pub const FILE: &str = "signing-key.pem";

/// 签名用的 RSA 私钥，SHA1withRSA。
pub struct SigningKey {
    key: PrivateKey,
    public_der: Vec<u8>,
    public_pem: String,
}

impl SigningKey {
    /// 读数据目录里的私钥，没有就生成一把存进去。读不出来的不覆盖：换了密钥，所有客户端手里的公钥都会对不上。
    pub fn open(dir: &Path, bits: usize) -> Result<SigningKey, StartError> {
        let path = dir.join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(pem) => SigningKey::from_pem(&pem).map_err(|e| StartError::new(format!("{} 不是能用的私钥：{e}", path.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let key = generate(bits);
                let pem = key.to_pkcs8_pem(LineEnding::LF).expect("刚生成的私钥编得出来");
                crate::site::write_file(&path, pem.as_bytes()).map_err(|e| StartError::io(&path, e))?;
                Ok(SigningKey::new(key))
            }
            Err(e) => Err(StartError::io(&path, e)),
        }
    }

    pub fn from_pem(pem: &str) -> Result<SigningKey, String> {
        PrivateKey::from_pkcs8_pem(pem.trim()).map(SigningKey::new).map_err(|e| e.to_string())
    }

    fn new(key: PrivateKey) -> SigningKey {
        let public = key.to_public_key();
        let public_der = public.to_public_key_der().expect("公钥编得出来").into_vec();
        let public_pem = public.to_public_key_pem(LineEnding::LF).expect("公钥编得出来");
        SigningKey { key, public_der, public_pem }
    }

    /// 元数据里的公钥，PEM。
    pub fn public_pem(&self) -> &str {
        &self.public_pem
    }

    /// 公钥 DER 的 Base64。
    pub fn public_base64(&self) -> String {
        STANDARD.encode(&self.public_der)
    }

    /// 信里的链接签名用的密钥，从私钥算出来：重启不变，也不用另外存。
    pub fn link_key(&self) -> [u8; 32] {
        let der = self.key.to_pkcs8_der().expect("私钥编得出来");
        Sha256::new().chain_update(b"rust-mc account links\0").chain_update(der.as_bytes()).finalize().into()
    }

    /// Base64 的签名。
    pub fn sign(&self, data: &[u8]) -> String {
        STANDARD.encode(self.key.pkcs1v15_sign::<Sha1>(data).expect("密钥比摘要长，签得出来"))
    }
}

fn generate(bits: usize) -> PrivateKey {
    PrivateKey::new(&mut SysRng, bits).expect("生成 RSA 密钥")
}

/// 玩家聊天签名用的一对密钥，格式照原版（authlib 的 `KeyPairResponse`、`Crypt` 里的 PEM 头）。
#[derive(Clone)]
pub struct Certificate {
    pub private_pem: String,
    pub public_pem: String,
    /// 对 `ProfilePublicKey.Data.signedPayload` 的签名，Base64。
    pub signature_v2: String,
    /// Unix 秒。
    pub expires_at: i64,
    pub refreshed_after: i64,
}

/// 证书 48 小时过期、36 小时以后可以换。
const EXPIRES: i64 = 48 * 3600;
const REFRESH: i64 = 36 * 3600;

impl Certificate {
    /// `uuid` 是无符号 UUID。
    pub fn issue(signer: &SigningKey, uuid: &str, now: i64) -> Certificate {
        let key = generate(2048);
        let private = key.to_pkcs8_der().expect("刚生成的私钥编得出来");
        let public = key.to_public_key().to_public_key_der().expect("公钥编得出来");
        let expires_at = now + EXPIRES;
        let mut payload = u128::from_str_radix(uuid, 16).expect("库里的 UUID 都是十六进制").to_be_bytes().to_vec();
        payload.extend((expires_at * 1000).to_be_bytes());
        payload.extend(public.as_bytes());
        Certificate {
            private_pem: pem("RSA PRIVATE KEY", private.as_bytes()),
            public_pem: pem("RSA PUBLIC KEY", public.as_bytes()),
            signature_v2: signer.sign(&payload),
            expires_at,
            refreshed_after: now + REFRESH,
        }
    }
}

/// 原版的头写的是 `RSA …`，里面却是 PKCS#8 和 X.509 的 DER，所以自己拼。
fn pem(label: &str, der: &[u8]) -> String {
    let text = STANDARD.encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for line in text.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(line).expect("Base64 是 ASCII"));
        out.push('\n');
    }
    out + &format!("-----END {label}-----\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::site::testing::TempDir;

    #[test]
    fn key_is_kept_and_bad_key_is_not_replaced() {
        let dir = TempDir::new();
        let a = SigningKey::open(dir.path(), 2048).unwrap();
        let b = SigningKey::open(dir.path(), 2048).unwrap();
        assert_eq!(a.public_pem(), b.public_pem());
        assert!(a.public_pem().starts_with("-----BEGIN PUBLIC KEY-----\n"));
        assert_eq!(a.sign(b"x"), b.sign(b"x"));
        let path = dir.path().join(FILE);
        std::fs::write(&path, "坏的").unwrap();
        assert!(SigningKey::open(dir.path(), 2048).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "坏的");
    }
}
