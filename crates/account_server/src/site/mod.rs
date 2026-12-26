//! 业务规则：账号、角色、材质、令牌。都是同步方法，HTTP 和命令行都调它。

mod admin;
mod command;
mod library;
mod mail;
mod oauth;
mod players;
mod profile;
mod render;
mod search;
mod session;
mod textures;
mod tokens;
mod users;
mod web;

pub use admin::Receiver;
pub use command::{CommandError, command, command_usage, needs_password};
pub use library::{Failure, NewTexture, Search};
pub use mail::ResetLink;
pub use oauth::{AskError, Asked, SCOPES};
pub use profile::Review;
pub use render::AvatarOf;
pub use session::brief;
pub use textures::Upload;
pub use tokens::{Login, YggError};
pub use users::NewUser;
pub use web::{Entered, KEEP, WebLogin, csrf};

use std::collections::HashMap;
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use time::UtcOffset;

use crate::config::Clock;
use crate::db::Db;
use crate::signing::{Certificate, SigningKey};
use crate::{Config, StartError, lang, signing};

/// 做不成的原因。`key` 是 [`crate::lang`] 里的键，用谁的语言说由调用方定。
#[derive(Clone, Debug)]
pub struct Refusal {
    pub key: &'static str,
    pub args: Vec<(&'static str, String)>,
    /// blessing-skin 的接口里 `code` 的值。
    pub code: i64,
    /// 要回的 HTTP 状态码；业务上的不行在 blessing-skin 的接口里是 200。
    pub status: u16,
    /// 没有对应键的，直接给文字。
    text: Option<String>,
}

impl Refusal {
    pub fn new(key: &'static str) -> Refusal {
        Refusal { key, args: Vec::new(), code: 1, status: 200, text: None }
    }

    pub fn text(text: impl Into<String>) -> Refusal {
        Refusal { text: Some(text.into()), ..Refusal::new("") }
    }

    pub fn arg(mut self, name: &'static str, value: impl fmt::Display) -> Refusal {
        self.args.push((name, value.to_string()));
        self
    }

    pub fn code(mut self, code: i64) -> Refusal {
        self.code = code;
        self
    }

    pub fn status(mut self, status: u16) -> Refusal {
        self.status = status;
        self
    }

    /// 写盘失败。原因打到标准错误，不给用户看。
    pub(crate) fn storage(e: &dyn fmt::Display) -> Refusal {
        eprintln!("账号服务器写盘失败：{e}");
        Refusal::text("服务器内部错误").status(500)
    }

    pub fn message(&self, locale: &str) -> String {
        self.text.clone().unwrap_or_else(|| lang::text(locale, self.key, &self.args))
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(lang::LOCALES[0]))
    }
}

impl std::error::Error for Refusal {}

pub struct Site {
    pub(crate) db: Db,
    pub(crate) clock: Clock,
    pub(crate) key: SigningKey,
    pub(crate) textures_dir: PathBuf,
    /// 画过的头像和预览图，随时可以整个删掉。
    cache_dir: PathBuf,
    pub(crate) offset: UtcOffset,
    joins: Mutex<session::Joins>,
    fails: Mutex<tokens::Fails>,
    /// 角色编号 → 证书。只放内存，重启以后重新发。
    certificates: Mutex<HashMap<u64, Certificate>>,
    guests: Mutex<web::Guests>,
    web_fails: Mutex<web::WebFails>,
    codes: Mutex<oauth::Codes>,
    rates: Mutex<oauth::Rates>,
    mailer: Option<mail::Mailer>,
    links: mail::Links,
    sends: Mutex<mail::Sends>,
    recaptcha_url: String,
    setup_code: String,
}

impl Site {
    /// 打开数据目录，没有就建。
    pub fn open(config: &Config) -> Result<Site, StartError> {
        let dir = &config.data_dir;
        let mailer = config.mail.as_ref().map(mail::Mailer::new).transpose();
        let mailer = mailer.map_err(|why| StartError::new(format!("发信设置不对：{why}")))?;
        let textures_dir = dir.join("textures");
        std::fs::create_dir_all(&textures_dir).map_err(|e| StartError::io(&textures_dir, e))?;
        // 先开库：目录正被别的进程用着时，不去碰它的私钥
        let db = Db::open(&dir.join("data.redb"))?;
        let key = signing::SigningKey::open(dir, config.rsa_bits)?;
        let offset = match config.utc_offset_minutes {
            Some(m) => UtcOffset::from_whole_seconds(m * 60).map_err(|_| StartError::new("时区超出范围"))?,
            None => UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC),
        };
        Ok(Site {
            db,
            clock: config.clock.clone(),
            mailer,
            links: mail::Links::new(key.link_key()),
            sends: Mutex::default(),
            key,
            textures_dir,
            cache_dir: dir.join("cache"),
            offset,
            joins: Mutex::default(),
            fails: Mutex::default(),
            certificates: Mutex::default(),
            guests: Mutex::default(),
            web_fails: Mutex::default(),
            codes: Mutex::default(),
            rates: Mutex::default(),
            recaptcha_url: config.recaptcha_url.clone(),
            setup_code: crate::secret::hex(&crate::secret::random::<8>()),
        })
    }

    /// 改站点设置。没有这一项、值不对时拒绝。
    pub fn set_option(&self, name: &str, value: &str) -> Result<(), Refusal> {
        self.db.write(|d| d.set_opt(name, value))
    }

    pub fn option(&self, name: &str) -> String {
        self.db.read(|d| d.opt(name).to_owned())
    }

    /// 站点设置在这种语言下的值；不分语言的就是它本身。
    pub fn localized(&self, name: &str, locale: &str) -> String {
        self.db.read(|d| d.opt_localized(name, locale).to_owned())
    }

    /// 签到得多少积分，最少和最多。
    pub fn sign_score(&self) -> (i64, i64) {
        self.db.read(|d| d.sign_score())
    }

    pub fn user(&self, uid: u64) -> Option<crate::model::User> {
        self.db.read(|d| d.users.get(uid).cloned())
    }

    /// 站点时区现在是哪一年。
    pub fn year(&self) -> i32 {
        self.local(self.clock.now()).year()
    }

    /// 一条界面文字，管理员改过的优先。
    pub fn tr(&self, locale: &str, key: &str, args: &[(&'static str, String)]) -> String {
        let changed = self.db.read(|d| d.lines.one(&key.to_owned()).and_then(|l| l.text.get(locale).cloned()));
        match changed {
            Some(line) => lang::fill(&line, args),
            None => lang::text(locale, key, args),
        }
    }

    /// 把做不成的原因说给用户听，字段名换成这种语言的叫法。
    pub fn say(&self, why: &Refusal, locale: &str) -> String {
        if let Some(text) = &why.text {
            return text.clone();
        }
        let mut args = why.args.clone();
        for (_, value) in args.iter_mut().filter(|(name, _)| *name == "attribute") {
            let key = format!("validation.attributes.{value}");
            let name = self.tr(locale, &key, &[]);
            if name != key {
                *value = name;
            }
        }
        self.tr(locale, why.key, &args)
    }
}

/// 写文件：先写到旁边的临时文件再改名，读的一方看不到写了一半的。
pub(crate) fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", crate::secret::hex(&crate::secret::random::<8>())));
    let tmp = PathBuf::from(tmp);
    let done = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

#[cfg(test)]
pub(crate) mod testing {
    use std::path::{Path, PathBuf};
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::Site;
    use crate::{Clock, Config, signing};

    /// 用完就删的目录。
    pub struct TempDir(PathBuf);

    impl TempDir {
        pub fn new() -> TempDir {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let name = format!("rmc-test-{}-unit-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
            let dir = std::env::temp_dir().join(name);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// 私钥全部测试共用一把，省得每次生成。
    fn key() -> &'static str {
        static KEY: OnceLock<String> = OnceLock::new();
        KEY.get_or_init(|| {
            let dir = TempDir::new();
            signing::SigningKey::open(dir.path(), 2048).unwrap();
            std::fs::read_to_string(dir.path().join(signing::FILE)).unwrap()
        })
    }

    pub fn put_key(dir: &Path) {
        std::fs::write(dir.join(signing::FILE), key()).unwrap();
    }

    pub struct TestSite {
        pub site: Site,
        // 字段按顺序析构：先关库再删目录
        _dir: TempDir,
    }

    impl std::ops::Deref for TestSite {
        type Target = Site;

        fn deref(&self) -> &Site {
            &self.site
        }
    }

    pub fn site() -> TestSite {
        let dir = TempDir::new();
        put_key(dir.path());
        let clock = Clock::manual(1_790_000_000);
        let config = Config { clock, utc_offset_minutes: Some(0), ..Config::new(dir.path()) };
        TestSite { site: Site::open(&config).unwrap(), _dir: dir }
    }
}
