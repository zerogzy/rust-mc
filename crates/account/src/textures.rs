//! 档案里的 `textures` 属性，照 authlib 的 `YggdrasilMinecraftSessionService.unpackTextures`、`TextureUrlChecker`。

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use protocol::{GameProfile, Property};
use ring::signature::{RSA_PKCS1_1024_8192_SHA1_FOR_LEGACY_USE_ONLY, UnparsedPublicKey};
use serde_json::Value;
use url::Url;

/// 属性是不是账号服务器签的，照 `SignatureState`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignatureState {
    #[default]
    Unsigned,
    Invalid,
    Signed,
}

/// 手臂粗细，照 `PlayerModelType`。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkinModel {
    #[default]
    Wide,
    Slim,
}

/// 一张材质。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    pub url: String,
}

impl Texture {
    /// 网址的文件名，去掉扩展名，照 `MinecraftProfileTexture.getHash`。规范保证内容不同这个就不同。
    pub fn hash(&self) -> &str {
        let path = self.url.split(['?', '#']).next().unwrap_or_default();
        let name = path.rsplit('/').next().unwrap_or_default();
        name.rsplit_once('.').map_or(name, |(n, _)| n)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Textures {
    pub skin: Option<Texture>,
    pub model: SkinModel,
    pub cape: Option<Texture>,
    pub elytra: Option<Texture>,
    pub signature: SignatureState,
}

impl Textures {
    /// 档案里的 `textures` 属性，照 `getPackedTextures`。
    pub fn packed(profile: &GameProfile) -> Option<&Property> {
        profile.properties.iter().find(|p| p.name == "textures")
    }

    /// 内容坏了，或者有一个网址不许用，就当没有材质。
    pub fn unpack(property: &Property, key: Option<&PublicKey>, domains: &[String]) -> Textures {
        let signature = match &property.signature {
            None => SignatureState::Unsigned,
            Some(s) if key.is_some_and(|k| k.verify(&property.value, s)) => SignatureState::Signed,
            Some(_) => SignatureState::Invalid,
        };
        let read = || -> Option<Textures> {
            let json: Value = serde_json::from_slice(&STANDARD.decode(&property.value).ok()?).ok()?;
            let all = json.get("textures")?.as_object()?;
            let texture = |k: &str| all.get(k).and_then(|t| t.get("url")?.as_str()).map(|u| Texture { url: u.to_owned() });
            let model = all.get("SKIN").and_then(|s| s.get("metadata")?.get("model")?.as_str());
            let t = Textures {
                skin: texture("SKIN"),
                model: if model == Some("slim") { SkinModel::Slim } else { SkinModel::Wide },
                cape: texture("CAPE"),
                elytra: texture("ELYTRA"),
                signature,
            };
            let all = [&t.skin, &t.cape, &t.elytra];
            let allowed = all.into_iter().flatten().all(|t| is_allowed_domain(&t.url, domains));
            allowed.then_some(t)
        };
        read().unwrap_or(Textures { signature, ..Textures::default() })
    }
}

/// 材质的网址能不能用，照规范「材质域名白名单」。
///
/// 规则以 `.` 开头时匹配它的子域名，含 `*` 时每个星号匹配任意一段，其余要完全相同。
pub fn is_allowed_domain(url: &str, domains: &[String]) -> bool {
    let Ok(url) = Url::parse(url) else { return false };
    let (true, Some(host)) = (matches!(url.scheme(), "http" | "https"), url.host_str()) else { return false };
    let builtin = [".minecraft.net", ".mojang.com"];
    builtin.into_iter().chain(domains.iter().map(String::as_str)).any(|rule| {
        let rule = rule.to_ascii_lowercase();
        if rule.starts_with('.') && !rule.contains('*') { host.ends_with(&rule) } else { matches_stars(&rule, host) }
    })
}

/// 不回头地找：第一段要在开头，最后一段要在结尾，中间的依次往后找最早的。
fn matches_stars(rule: &str, host: &str) -> bool {
    let Some((first, rest)) = rule.split_once('*') else { return rule == host };
    let Some(mut left) = host.strip_prefix(first) else { return false };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let last = parts.pop().unwrap_or_default();
    for p in parts {
        let Some(at) = left.find(p) else { return false };
        left = &left[at + p.len()..];
    }
    left.ends_with(last)
}

/// 账号服务器签材质用的公钥。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    /// PKCS #1 的 `RSAPublicKey`，`ring` 要这个。
    der: Vec<u8>,
}

impl PublicKey {
    /// 读 `-----BEGIN PUBLIC KEY-----` 的 PEM，照规范「API 元数据获取」。
    pub fn from_pem(pem: &str) -> Option<PublicKey> {
        let body = pem.trim().strip_prefix("-----BEGIN PUBLIC KEY-----")?.strip_suffix("-----END PUBLIC KEY-----")?;
        let body: String = body.split_whitespace().collect();
        rsa_key(&STANDARD.decode(body).ok()?).map(|k| PublicKey { der: k.to_vec() })
    }

    /// 存进文件用的写法。
    pub(crate) fn to_base64(&self) -> String {
        STANDARD.encode(&self.der)
    }

    pub(crate) fn from_base64(s: &str) -> Option<PublicKey> {
        STANDARD.decode(s).ok().map(|der| PublicKey { der })
    }

    /// SHA1withRSA。`signature` 是 Base64。
    fn verify(&self, value: &str, signature: &str) -> bool {
        let Ok(signature) = STANDARD.decode(signature) else { return false };
        let key = UnparsedPublicKey::new(&RSA_PKCS1_1024_8192_SHA1_FOR_LEGACY_USE_ONLY, &self.der);
        key.verify(value.as_bytes(), &signature).is_ok()
    }
}

/// 从 `SubjectPublicKeyInfo`（RFC 5280）里取出 RSA 公钥。
fn rsa_key(der: &[u8]) -> Option<&[u8]> {
    const SEQUENCE: u8 = 0x30;
    const BIT_STRING: u8 = 0x03;
    /// `rsaEncryption`，1.2.840.113549.1.1.1。
    const RSA: [u8; 11] = [0x06, 0x09, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
    let (info, rest) = der_value(der, SEQUENCE)?;
    let (algorithm, key) = der_value(info, SEQUENCE)?;
    let (bits, end) = der_value(key, BIT_STRING)?;
    (rest.is_empty() && end.is_empty() && algorithm.starts_with(&RSA)).then_some(())?;
    // 第一个字节是末尾有几位不用
    bits.strip_prefix(&[0])
}

/// 读一个 DER 值，返回（内容，后面剩下的）。
fn der_value(data: &[u8], tag: u8) -> Option<(&[u8], &[u8])> {
    let (&[t, n], mut data) = data.split_first_chunk::<2>()?;
    if t != tag {
        return None;
    }
    let mut len = n as usize;
    if n & 0x80 != 0 {
        let (bytes, rest) = data.split_at_checked((n & 0x7f) as usize).filter(|(b, _)| (1..=4).contains(&b.len()))?;
        len = bytes.iter().fold(0, |a, b| a << 8 | *b as usize);
        data = rest;
    }
    data.split_at_checked(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_the_file_name() {
        let hash = |u: &str| Texture { url: u.into() }.hash().to_owned();
        assert_eq!(hash("https://a.b/textures/e051c2"), "e051c2");
        assert_eq!(hash("https://a.b/textures/e051c2.png?x=/y"), "e051c2");
        assert_eq!(hash("https://a.b/"), "");
    }

    #[test]
    fn stars() {
        for (rule, host, want) in [
            ("*", "anything", true),
            ("*.example.com", "a.example.com", true),
            ("*.example.com", "b.a.example.com", true),
            ("*.example.com", "example.com", false),
            ("a*b*c", "axxbyyc", true),
            ("a*b*c", "axxc", false),
            ("ab*ba", "aba", false),
            ("a.b", "a.b", true),
        ] {
            assert_eq!(matches_stars(rule, host), want, "{rule} {host}");
        }
    }

    #[test]
    fn broken_keys_are_none() {
        for bad in ["", "x", "-----BEGIN PUBLIC KEY----------END PUBLIC KEY-----", "-----BEGIN PUBLIC KEY-----MIIB-----END PUBLIC KEY-----"] {
            assert_eq!(PublicKey::from_pem(bad), None, "{bad}");
        }
        for n in 0..=255u8 {
            let _ = rsa_key(&[0x30, n, 0x30, n, 0x84, 0xff, 0xff, 0xff, 0xff]);
        }
    }
}
