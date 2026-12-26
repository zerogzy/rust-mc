//! 启动用的配置：数据目录里的 `config.json`，或者嵌进别的程序时直接填 [`Config`]。
//! 站点名、积分这些能在网页上改的是站点设置，在 [`crate::options`]。

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::StartError;

/// 现在几点（Unix 秒）。测试用 [`Clock::manual`] 拨快，不真的等。
#[derive(Clone)]
pub struct Clock(Option<Arc<AtomicI64>>);

impl Clock {
    pub fn system() -> Clock {
        Clock(None)
    }

    /// 从 `start` 秒开始、只有 [`Clock::advance`] 才会走的时钟。克隆出来的是同一个。
    pub fn manual(start: i64) -> Clock {
        Clock(Some(Arc::new(AtomicI64::new(start))))
    }

    /// 拨快。系统时钟拨不动，调了会 panic。
    pub fn advance(&self, seconds: i64) {
        self.0.as_ref().expect("系统时钟不能拨").fetch_add(seconds, Ordering::SeqCst);
    }

    pub fn now(&self) -> i64 {
        self.now_ms() / 1000
    }

    pub fn now_ms(&self) -> i64 {
        match &self.0 {
            Some(t) => t.load(Ordering::SeqCst) * 1000,
            None => SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64),
        }
    }
}

/// TLS 用的 PEM 文件。
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TlsFiles {
    pub cert: PathBuf,
    pub key: PathBuf,
}

#[derive(Clone)]
pub struct Config {
    /// 数据都在这里：`data.redb`、`textures/`、`signing-key.pem`。没有就建。
    pub data_dir: PathBuf,
    /// 监听地址，端口给 0 由系统分配。
    pub bind: SocketAddr,
    pub tls: Option<TlsFiles>,
    /// 信不信 `X-Forwarded-For`、`X-Forwarded-Proto`、`X-Forwarded-Host`。只在前面有自己的反向代理时打开，
    /// 不然谁都能伪造 IP。
    pub trust_proxy: bool,
    /// 时区，相对 UTC 的分钟数；`None` 用系统的。
    pub utc_offset_minutes: Option<i32>,
    /// 新生成的签名私钥有几位；已经有的私钥不受影响。
    pub rsa_bits: usize,
    pub clock: Clock,
    /// 核对 reCAPTCHA 的地址。只有测试才换，不在 `config.json` 里。
    pub recaptcha_url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    bind: Option<SocketAddr>,
    tls: Option<TlsFiles>,
    #[serde(default)]
    trust_proxy: bool,
    utc_offset_minutes: Option<i32>,
}

impl Config {
    pub const FILE: &'static str = "config.json";

    pub fn new(data_dir: impl Into<PathBuf>) -> Config {
        Config {
            data_dir: data_dir.into(),
            bind: SocketAddr::from(([127, 0, 0, 1], 8180)),
            tls: None,
            trust_proxy: false,
            utc_offset_minutes: None,
            rsa_bits: 4096,
            clock: Clock::system(),
            recaptcha_url: "https://www.recaptcha.net/recaptcha/api/siteverify".into(),
        }
    }

    /// 读数据目录里的 `config.json`，没有就全用默认值。TLS 的相对路径相对数据目录。
    pub fn load(data_dir: impl AsRef<Path>) -> Result<Config, StartError> {
        let dir = data_dir.as_ref();
        let mut config = Config::new(dir);
        let path = dir.join(Config::FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(config),
            Err(e) => return Err(StartError::io(&path, e)),
        };
        let file: File = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| StartError::new(format!("{} 读不出来：{e}", path.display())))?;
        if let Some(bind) = file.bind {
            config.bind = bind;
        }
        config.tls = file.tls.map(|t| TlsFiles { cert: dir.join(t.cert), key: dir.join(t.key) });
        config.trust_proxy = file.trust_proxy;
        if file.utc_offset_minutes.is_some_and(|m| m.abs() >= 24 * 60) {
            return Err(StartError::new(format!("{} 里的 utc_offset_minutes 超出一天", path.display())));
        }
        config.utc_offset_minutes = file.utc_offset_minutes;
        Ok(config)
    }
}
