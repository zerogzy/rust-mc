//! 证书：服务端的身份，客户端的三种验证方式（design.md D7）。

use std::collections::BTreeMap;
use std::fmt;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::client::WebPkiServerVerifier;
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, RootCertStore, SignatureScheme};

use crate::conn::ConnectError;

/// 证书（DER）的 SHA-256。写成 64 个十六进制小写字母。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub [u8; 32]);

/// 算一张 DER 证书的指纹。
pub fn fingerprint(cert_der: &[u8]) -> Fingerprint {
    let d = ring::digest::digest(&ring::digest::SHA256, cert_der);
    Fingerprint(d.as_ref().try_into().expect("SHA-256 是 32 字节"))
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}

impl fmt::Debug for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Fingerprint {
    type Err = CertError;

    fn from_str(s: &str) -> Result<Self, CertError> {
        let bad = || CertError(format!("不是指纹：{s}"));
        if s.len() != 64 || !s.is_ascii() {
            return Err(bad());
        }
        let mut out = [0u8; 32];
        for (i, b) in out.iter_mut().enumerate() {
            // from_str_radix 认 "+f"，先挡掉。
            let h = &s[i * 2..i * 2 + 2];
            if h.starts_with('+') {
                return Err(bad());
            }
            *b = u8::from_str_radix(h, 16).map_err(|_| bad())?;
        }
        Ok(Fingerprint(out))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CertError(pub String);

impl fmt::Display for CertError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CertError {}

/// 服务端的证书和私钥。
#[derive(Clone)]
pub struct Identity {
    chain: Vec<CertificateDer<'static>>,
    key: Arc<PrivateKeyDer<'static>>,
    pem: Arc<(String, String)>,
}

impl Identity {
    /// 从 PEM 读：证书链（服务器自己的在最前）和私钥。
    pub fn from_pem(chain_pem: &str, key_pem: &str) -> Result<Identity, CertError> {
        let chain: Vec<_> = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
            .collect::<Result<_, _>>()
            .map_err(|e| CertError(format!("证书读不了：{e}")))?;
        if chain.is_empty() {
            return Err(CertError("PEM 里没有证书".into()));
        }
        let key = PrivateKeyDer::from_pem_slice(key_pem.as_bytes())
            .map_err(|e| CertError(format!("私钥读不了：{e}")))?;
        let id = Identity {
            chain,
            key: Arc::new(key),
            pem: Arc::new((chain_pem.to_owned(), key_pem.to_owned())),
        };
        id.tls(&[])?; // 证书和私钥对不上时在这里就报，不等到监听
        Ok(id)
    }

    /// 生成一张自签名证书。`names` 是域名或 IP，认指纹时用不到，随便写。
    /// 要存下来下次接着用（`to_pem`），不然每次启动指纹都变，老玩家会连不上。
    pub fn self_signed(names: &[&str]) -> Result<Identity, CertError> {
        let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        let k = rcgen::generate_simple_self_signed(names).map_err(|e| CertError(format!("生成证书失败：{e}")))?;
        Identity::from_pem(&k.cert.pem(), &k.signing_key.serialize_pem())
    }

    /// （证书链，私钥）。私钥不能给别人。
    pub fn to_pem(&self) -> (String, String) {
        (*self.pem).clone()
    }

    pub fn fingerprint(&self) -> Fingerprint {
        fingerprint(&self.chain[0])
    }

    pub(crate) fn tls(&self, alpn: &[&[u8]]) -> Result<rustls::ServerConfig, CertError> {
        let mut c = rustls::ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .and_then(|b| b.with_no_client_auth().with_single_cert(self.chain.clone(), self.key.clone_key()))
            .map_err(|e| CertError(format!("证书不能用：{e}")))?;
        c.alpn_protocols = alpn.iter().map(|a| a.to_vec()).collect();
        Ok(c)
    }
}

/// 记指纹的地方，键是 `主机:端口`。
pub trait PinStore: Send + Sync {
    fn get(&self, host_port: &str) -> Option<Fingerprint>;
    /// 第一次连上一个服务器以后调用；已经有的不会再调。
    fn put(&self, host_port: &str, fingerprint: Fingerprint);
}

/// 只记在内存里。
#[derive(Default)]
pub struct MemoryPins(Mutex<BTreeMap<String, Fingerprint>>);

impl MemoryPins {
    /// 删掉一条（玩家确认服务器真的换了证书）。
    pub fn forget(&self, host_port: &str) {
        self.0.lock().unwrap().remove(host_port);
    }
}

impl PinStore for MemoryPins {
    fn get(&self, host_port: &str) -> Option<Fingerprint> {
        self.0.lock().unwrap().get(host_port).copied()
    }

    fn put(&self, host_port: &str, fingerprint: Fingerprint) {
        self.0.lock().unwrap().insert(host_port.to_owned(), fingerprint);
    }
}

/// 记在文本文件里，一行一条 `主机:端口 指纹`。
pub struct FilePins {
    path: PathBuf,
    pins: Mutex<BTreeMap<String, Fingerprint>>,
}

impl FilePins {
    /// 文件不存在当作空的；坏行跳过，下次写的时候就没了。
    pub fn open(path: impl AsRef<Path>) -> std::io::Result<FilePins> {
        let path = path.as_ref().to_path_buf();
        let text = match std::fs::read(&path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let pins = text
            .lines()
            .filter_map(|l| {
                let (h, f) = l.trim().split_once(' ')?;
                Some((h.to_owned(), f.trim().parse().ok()?))
            })
            .collect();
        Ok(FilePins { path, pins: Mutex::new(pins) })
    }

    /// 删掉一条（玩家确认服务器真的换了证书）。
    pub fn forget(&self, host_port: &str) -> std::io::Result<()> {
        let mut pins = self.pins.lock().unwrap();
        pins.remove(host_port);
        self.save(&pins)
    }

    fn save(&self, pins: &BTreeMap<String, Fingerprint>) -> std::io::Result<()> {
        let text: String = pins.iter().map(|(h, f)| format!("{h} {f}\n")).collect();
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &self.path)
    }
}

impl PinStore for FilePins {
    fn get(&self, host_port: &str) -> Option<Fingerprint> {
        self.pins.lock().unwrap().get(host_port).copied()
    }

    fn put(&self, host_port: &str, fingerprint: Fingerprint) {
        let mut pins = self.pins.lock().unwrap();
        pins.insert(host_port.to_owned(), fingerprint);
        if let Err(e) = self.save(&pins) {
            eprintln!("网络：指纹写不进 {}：{e}（这次运行里仍然记着）", self.path.display());
        }
    }
}

/// 客户端怎么验服务器的证书。`ws://` 没有证书，不看这个。
#[derive(Clone)]
pub enum ServerAuth {
    /// 正式证书：照公共根证书验，核对域名。`extra_roots` 是另外相信的根证书（DER）。
    Public { extra_roots: Vec<Bytes> },
    /// 认指纹：第一次记下，以后对不上就拒绝。给自签名的服务器用。
    Pinned(Arc<dyn PinStore>),
    /// 不验证。只许连回环地址。
    Insecure,
}


pub(crate) fn provider() -> Arc<CryptoProvider> {
    // 标成过时只是因为没有后量子算法；quinn 能用的另一个后端 aws-lc-rs 要新编 C（design.md D10）。
    #[allow(deprecated)]
    Arc::new(rustls::crypto::ring::default_provider())
}

/// 一次连接用的验证器。`rustls` 只把错误变成字符串往外传，具体原因留在 `failure` 里。
pub(crate) struct Verifier {
    mode: Mode,
    provider: Arc<CryptoProvider>,
    host_port: String,
    state: Mutex<VerifyState>,
}

enum Mode {
    Public(Arc<WebPkiServerVerifier>),
    Pinned(Arc<dyn PinStore>),
    Insecure,
}

#[derive(Default)]
struct VerifyState {
    seen: Option<Fingerprint>,
    failure: Option<ConnectError>,
}

impl Verifier {
    pub fn new(auth: &ServerAuth, host_port: String) -> Result<Arc<Verifier>, ConnectError> {
        let provider = provider();
        let mode = match auth {
            ServerAuth::Public { extra_roots } => {
                let mut roots = RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
                for r in extra_roots {
                    roots
                        .add(CertificateDer::from(r.to_vec()))
                        .map_err(|e| ConnectError::Config(format!("根证书不能用：{e}")))?;
                }
                let v = WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone())
                    .build()
                    .map_err(|e| ConnectError::Config(format!("根证书不能用：{e}")))?;
                Mode::Public(v)
            }
            ServerAuth::Pinned(p) => Mode::Pinned(p.clone()),
            ServerAuth::Insecure => Mode::Insecure,
        };
        Ok(Arc::new(Verifier { mode, provider, host_port, state: Mutex::default() }))
    }

    pub fn tls(self: &Arc<Self>, alpn: &[&[u8]]) -> rustls::ClientConfig {
        let mut c = rustls::ClientConfig::builder_with_provider(self.provider.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .expect("ring 支持 TLS 1.3")
            .dangerous()
            .with_custom_certificate_verifier(self.clone())
            .with_no_client_auth();
        c.alpn_protocols = alpn.iter().map(|a| a.to_vec()).collect();
        // 恢复会话时不再验证书，指纹和换证书就查不到了。
        c.resumption = rustls::client::Resumption::disabled();
        c
    }

    /// 连接失败以后看是不是证书的问题。
    pub fn take_failure(&self) -> Option<ConnectError> {
        self.state.lock().unwrap().failure.take()
    }

    /// 整个握手成功以后调：第一次见的服务器记下指纹。
    pub fn commit(&self) {
        if let Mode::Pinned(pins) = &self.mode
            && let Some(f) = self.state.lock().unwrap().seen
            && pins.get(&self.host_port).is_none()
        {
            pins.put(&self.host_port, f);
        }
    }

    fn fail(&self, e: ConnectError) -> rustls::Error {
        let text = e.to_string();
        self.state.lock().unwrap().failure = Some(e);
        rustls::Error::General(text)
    }
}

impl fmt::Debug for Verifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Verifier({})", self.host_port)
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let got = fingerprint(end_entity);
        self.state.lock().unwrap().seen = Some(got);
        match &self.mode {
            Mode::Public(v) => v
                .verify_server_cert(end_entity, intermediates, server_name, ocsp, now)
                .map_err(|e| self.fail(ConnectError::Certificate(e.to_string()))),
            Mode::Pinned(pins) => match pins.get(&self.host_port) {
                Some(expected) if expected != got => {
                    Err(self.fail(ConnectError::PinMismatch { host: self.host_port.clone(), expected, got }))
                }
                _ => Ok(ServerCertVerified::assertion()),
            },
            Mode::Insecure => Ok(ServerCertVerified::assertion()),
        }
    }

    // 三种方式都验签名：证明对方真的有这张证书的私钥。
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
            .map_err(|e| self.fail(ConnectError::Certificate(e.to_string())))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
            .map_err(|e| self.fail(ConnectError::Certificate(e.to_string())))
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

pub(crate) fn server_name(host: &str) -> Result<ServerName<'static>, ConnectError> {
    if let Ok(ip) = host.parse::<IpAddr>() {
        return Ok(ServerName::IpAddress(ip.into()));
    }
    ServerName::try_from(host.to_owned()).map_err(|_| ConnectError::Config(format!("主机名不对：{host}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_text() {
        let f = fingerprint(b"abc");
        assert_eq!(f.to_string(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(f.to_string().parse::<Fingerprint>().unwrap(), f);
        for bad in ["", "ab", &"+f".repeat(32), &"zz".repeat(32), &"中".repeat(32)] {
            assert!(bad.parse::<Fingerprint>().is_err(), "{bad}");
        }
    }

    #[test]
    fn identity_round_trip() {
        let a = Identity::self_signed(&["localhost"]).unwrap();
        let (c, k) = a.to_pem();
        assert_eq!(Identity::from_pem(&c, &k).unwrap().fingerprint(), a.fingerprint());
        let b = Identity::self_signed(&["localhost"]).unwrap();
        assert_ne!(a.fingerprint(), b.fingerprint());
        assert!(Identity::from_pem(&c, &b.to_pem().1).is_err(), "证书和私钥对不上");
        assert!(Identity::from_pem("", &k).is_err());
        assert!(Identity::from_pem(&c, "x").is_err());
    }
}
