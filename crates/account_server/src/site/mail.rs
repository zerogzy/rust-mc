//! 发信、找回密码、验证邮箱。照 blessing-skin 的 `AuthController`、`UserController@sendVerificationEmail`，
//! 不一样的地方见 account-mail 的 design.md。

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::PoisonError;
use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use lettre::message::header::{HeaderName, HeaderValue};
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::transport::smtp::extension::ClientId;
use lettre::{Address, Message, SmtpTransport, Transport};
use sha2::Sha256;

use super::users::{check_password, is_email, revoke_tokens};
use super::web::drop_sessions;
use super::{Refusal, Site};
use crate::config::{Encryption, Mail};
use crate::lang::{self, esc};
use crate::model::{User, UserKey, fold};
use crate::secret;

/// 连接、每一步最多等多久。
const TIMEOUT: Duration = Duration::from_secs(10);
/// 重设密码的链接多久过期。
const RESET_LIFE: i64 = 3600;
/// 找回密码、重发验证信隔多久才能再来一次。
const FORGOT_GAP: i64 = 180;
const VERIFY_GAP: i64 = 60;
/// 次数最多记多少条。
const SENT_MAX: usize = 10_000;

// ---------------------------------------------------------------- 发信

/// 查过的发信设置。
pub(super) struct Mailer {
    smtp: SmtpTransport,
    from: Address,
    from_name: Option<String>,
}

impl Mailer {
    pub fn new(mail: &Mail) -> Result<Mailer, String> {
        let from: Address = mail.from_address.parse().map_err(|_| "from_address 不是邮箱地址".to_owned())?;
        if mail.host.is_empty() {
            return Err("host 是空的".into());
        }
        let params = || TlsParameters::new(mail.host.clone()).map_err(|e| format!("host 不能用来核对证书：{e}"));
        let (tls, port) = match mail.encryption {
            Encryption::Tls => (Tls::Wrapper(params()?), 465),
            // 对方不支持时就失败，不退回明文
            Encryption::StartTls => (Tls::Required(params()?), 587),
            Encryption::None => (Tls::None, 25),
        };
        let mut smtp = SmtpTransport::builder_dangerous(&mail.host)
            .port(mail.port.unwrap_or(port))
            .tls(tls)
            .timeout(Some(TIMEOUT))
            // 不报本机的主机名
            .hello_name(ClientId::Domain(from.domain().to_owned()));
        match (&mail.username, &mail.password) {
            (Some(name), Some(password)) => smtp = smtp.credentials(Credentials::new(name.clone(), password.clone())),
            (None, None) => {}
            _ => return Err("username 和 password 要么都写，要么都不写".into()),
        }
        Ok(Mailer { smtp: smtp.build(), from, from_name: mail.from_name.clone() })
    }

    fn send(&self, to: &str, letter: Letter) -> Result<(), Box<dyn std::error::Error>> {
        let name = self.from_name.as_deref().unwrap_or(&letter.site_name);
        let id = format!("<{}@{}>", secret::hex(&secret::random::<16>()), self.from.domain());
        let mut message = Message::builder()
            .from(Mailbox::new(Some(one_line(name)), self.from.clone()))
            .to(Mailbox::new(None, to.parse()?))
            .subject(one_line(&letter.subject))
            .message_id(Some(id))
            .multipart(MultiPart::alternative_plain_html(letter.text, letter.html))?;
        let name = HeaderName::new_from_ascii_str("Auto-Submitted");
        message.headers_mut().insert_raw(HeaderValue::new(name, "auto-generated".into()));
        self.smtp.send(&message)?;
        Ok(())
    }
}

/// 控制字符换成空格：信头里、一行一个的列表里不能有换行。
pub(super) fn one_line(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

struct Letter {
    site_name: String,
    subject: String,
    html: String,
    text: String,
}

/// 去掉文字模板里的标签。
fn strip_tags(line: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in line.chars() {
        match c {
            '<' => inside = true,
            '>' if inside => inside = false,
            _ if !inside => out.push(c),
            _ => {}
        }
    }
    out
}

// ---------------------------------------------------------------- 次数

#[derive(Clone, PartialEq, Eq, Hash)]
enum Sent {
    ForgotBy(IpAddr),
    ForgotTo(String),
    Verify(u64),
}

/// 最近给谁、替谁发过信，值是什么时候可以再来。
#[derive(Default)]
pub(super) struct Sends(HashMap<Sent, i64>);

impl Sends {
    /// 都没有发得太勤时一起占上。先占再发，同时来的几个请求只有一个能发。
    fn claim(&mut self, keys: &[Sent], gap: i64, now: i64) -> bool {
        if keys.iter().any(|k| self.0.get(k).is_some_and(|until| now < *until)) {
            return false;
        }
        if self.0.len() + keys.len() > SENT_MAX {
            self.0.retain(|_, until| now < *until);
            while self.0.len() + keys.len() > SENT_MAX
                && let Some(oldest) = self.0.iter().min_by_key(|(_, until)| **until).map(|(k, _)| k.clone())
            {
                self.0.remove(&oldest);
            }
        }
        self.0.extend(keys.iter().map(|k| (k.clone(), now + gap)));
        true
    }

    fn release(&mut self, keys: &[Sent]) {
        for key in keys {
            self.0.remove(key);
        }
    }
}

// ---------------------------------------------------------------- 签名

/// 链接上的签名，密钥见 [`crate::signing::SigningKey::link_key`]。
pub(super) struct Links([u8; 32]);

impl Links {
    pub fn new(key: [u8; 32]) -> Links {
        Links(key)
    }

    fn mac(&self, parts: &[&dyn fmt::Display]) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.0).expect("HMAC 的密钥多长都行");
        for part in parts {
            // 每段前面写上长度，两段拼起来不会和别的两段一样
            let part = part.to_string();
            mac.update(&(part.len() as u64).to_le_bytes());
            mac.update(part.as_bytes());
        }
        mac
    }

    fn sign(&self, parts: &[&dyn fmt::Display]) -> String {
        secret::hex(&self.mac(parts).finalize().into_bytes())
    }

    fn check(&self, parts: &[&dyn fmt::Display], given: &str) -> bool {
        let Some(given) = unhex(given) else { return false };
        self.mac(parts).verify_slice(&given).is_ok()
    }
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || text.len() % 2 != 0 {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

/// 找回密码的链接上带的东西。
pub struct ResetLink<'a> {
    pub uid: u64,
    pub expires: i64,
    pub signature: &'a str,
}

fn bad_reset() -> Refusal {
    Refusal::new("auth.reset.invalid").status(403)
}

fn bad_verify() -> Refusal {
    Refusal::new("auth.verify.invalid").status(403)
}

impl Site {
    /// 配没配发信。
    pub fn can_mail(&self) -> bool {
        self.mailer.is_some()
    }

    fn sends<R>(&self, look: impl FnOnce(&mut Sends) -> R) -> R {
        look(&mut self.sends.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// 信里的网址用站点设置里的地址。跟着请求的主机名走的话，别人伪造一个就能让收信人点进他的网站。
    fn link(&self, path: &str) -> Result<String, Refusal> {
        let root = self.option("site_url");
        if root.is_empty() { Err(Refusal::new("site.mail-needs-url")) } else { Ok(root + path) }
    }

    fn write_letter(&self, locale: &str, group: &str, url: &str) -> Letter {
        let site_name = self.localized("site_name", locale);
        let line = |name: &str| self.tr(locale, &format!("{group}.mail.{name}"), &[]);
        let lines = ["message", "reset", "ignore"].map(line);
        let args = |name: String, url: String| [("sitename", name), ("url", url)];
        let html_args = args(esc(&site_name), esc(url));
        let text_args = args(site_name.clone(), url.to_owned());
        Letter {
            subject: lang::fill(&line("title"), &text_args),
            html: lines.iter().map(|l| format!("<p>{}</p>\n", lang::fill(l, &html_args))).collect(),
            text: lines.iter().map(|l| lang::fill(&strip_tags(l), &text_args) + "\n\n").collect(),
            site_name,
        }
    }

    /// 发一封。`group` 是文字在哪一组；没发出去的原因打到标准错误，不给用户看。
    fn mail(&self, user: &User, locale: &str, group: &str, url: &str) -> Result<(), ()> {
        let mailer = self.mailer.as_ref().ok_or(())?;
        let locale = user.locale.as_deref().unwrap_or(locale);
        mailer.send(&user.email, self.write_letter(locale, group, url)).map_err(|e| eprintln!("账号服务器发信失败：{e}"))
    }

    /// 管理员试发信设置对不对。原因照实给。
    pub(super) fn test_mail(&self, to: &str) -> Result<(), String> {
        let mailer = self.mailer.as_ref().ok_or("没有配发信：config.json 里没有 mail")?;
        let site_name = self.localized("site_name", lang::LOCALES[0]);
        let text = format!("这是 {site_name} 发出的测试信。收到它，说明发信设置是对的。");
        let letter = Letter { subject: format!("{site_name} 的测试信"), html: format!("<p>{}</p>\n", esc(&text)), text, site_name };
        mailer.send(to, letter).map_err(|e| format!("没发出去：{e}"))
    }

    fn not_sent(&self, key: &'static str, locale: &str) -> Refusal {
        Refusal::new(key).arg("msg", self.tr(locale, "site.mail-not-accepted", &[])).code(2)
    }

    /// 找回密码：核对验证码，发一个链接。
    pub fn forgot_password(&self, email: &str, captcha: Option<&str>, session: &str, ip: IpAddr, locale: &str) -> Result<(), Refusal> {
        if !is_email(email) {
            return Err(Refusal::new("validation.email").arg("attribute", "email").status(422));
        }
        self.check_captcha(session, captcha)?;
        if !self.can_mail() {
            return Err(Refusal::new("auth.forgot.disabled"));
        }
        self.link("")?;
        let keys = [Sent::ForgotBy(ip.to_canonical()), Sent::ForgotTo(fold(email))];
        let now = self.clock.now();
        if !self.sends(|s| s.claim(&keys, FORGOT_GAP, now)) {
            return Err(Refusal::new("auth.forgot.frequent-mail").code(2));
        }
        let result = (|| {
            let user = self.db.read(|d| d.users.one(&UserKey::Email(fold(email))).cloned());
            let user = user.ok_or_else(|| Refusal::new("auth.forgot.unregistered"))?;
            let expires = now + RESET_LIFE;
            let signature = self.links.sign(&[&"reset", &user.id, &expires, &user.password]);
            let url = self.link(&format!("/auth/reset/{}?expires={expires}&signature={signature}", user.id))?;
            self.mail(&user, locale, "auth.forgot", &url).map_err(|()| self.not_sent("auth.forgot.failed", locale))
        })();
        if result.is_err() {
            self.sends(|s| s.release(&keys));
        }
        result
    }

    /// 找回密码的链接是给谁的。改过、用过、过期的都不认。
    pub fn reset_target(&self, link: &ResetLink) -> Result<User, Refusal> {
        let user = self.user(link.uid).ok_or_else(bad_reset)?;
        if !self.links.check(&[&"reset", &link.uid, &link.expires, &user.password], link.signature) {
            return Err(bad_reset());
        }
        if self.clock.now() >= link.expires {
            return Err(Refusal::new("auth.reset.expired").status(403));
        }
        Ok(user)
    }

    pub fn reset_password(&self, link: &ResetLink, password: &str) -> Result<(), Refusal> {
        let old = self.reset_target(link)?.password;
        check_password(password)?;
        let hash = secret::hash_password(password);
        self.db.write(|d| {
            // 算哈希时没拿着锁，同一个链接同时用两次的只算先到的
            if d.users.get(link.uid).is_none_or(|u| u.password != old) {
                return Err(bad_reset());
            }
            d.users.update(link.uid, |u| u.password = hash);
            revoke_tokens(d, link.uid);
            drop_sessions(d, link.uid);
            Ok(())
        })
    }

    fn send_verification(&self, user: &User, locale: &str) -> Result<(), Refusal> {
        let signature = self.links.sign(&[&"verify", &user.id, &user.email]);
        let url = self.link(&format!("/auth/verify/{}?signature={signature}", user.id))?;
        self.mail(user, locale, "user.verification", &url).map_err(|()| self.not_sent("user.verification.failed", locale))
    }

    /// 刚注册的用户，要验证邮箱时发一封。发不出去不影响注册，用户能自己重发。
    pub fn greet(&self, user: &User, locale: &str) {
        if self.can_mail() && self.option("require_verification") == "true" {
            let _ = self.send_verification(user, locale);
        }
    }

    pub fn resend_verification(&self, user: &User, locale: &str) -> Result<(), Refusal> {
        if !self.can_mail() || self.option("require_verification") != "true" {
            return Err(Refusal::new("user.verification.disabled"));
        }
        if user.verified {
            return Err(Refusal::new("user.verification.verified"));
        }
        let keys = [Sent::Verify(user.id)];
        if !self.sends(|s| s.claim(&keys, VERIFY_GAP, self.clock.now())) {
            return Err(Refusal::new("user.verification.frequent-mail"));
        }
        let result = self.send_verification(user, locale);
        if result.is_err() {
            self.sends(|s| s.release(&keys));
        }
        result
    }

    /// 验证邮箱的链接对不对。改了邮箱以后，旧链接不认。
    pub fn verify_target(&self, uid: u64, signature: &str) -> Result<User, Refusal> {
        let user = self.user(uid).ok_or_else(bad_verify)?;
        if self.links.check(&[&"verify", &uid, &user.email], signature) { Ok(user) } else { Err(bad_verify()) }
    }

    /// 填对邮箱以后标成已验证。
    pub fn verify_email(&self, uid: u64, signature: &str, email: &str) -> Result<(), Refusal> {
        let user = self.verify_target(uid, signature)?;
        if fold(email) != fold(&user.email) {
            return Err(Refusal::new("auth.verify.not-matched"));
        }
        self.db.write(|d| {
            if d.users.get(uid).is_none_or(|u| u.email != user.email) {
                return Err(bad_verify());
            }
            d.users.update(uid, |u| u.verified = true);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mail() -> Mail {
        Mail {
            host: "smtp.example.com".into(),
            port: None,
            encryption: Encryption::Tls,
            username: None,
            password: None,
            from_address: "skin@example.com".into(),
            from_name: None,
        }
    }

    #[test]
    fn settings_are_checked() {
        let why = |mail: Mail| Mailer::new(&mail).err().unwrap_or_default();
        assert_eq!(why(mail()), "");
        assert_eq!(why(Mail { encryption: Encryption::StartTls, ..mail() }), "");
        assert!(why(Mail { from_address: "skin".into(), ..mail() }).contains("from_address"));
        assert!(why(Mail { host: String::new(), ..mail() }).contains("host"));
        assert!(why(Mail { username: Some("a".into()), ..mail() }).contains("password"));
        assert!(why(Mail { password: Some("b".into()), ..mail() }).contains("username"));
    }

    #[test]
    fn signatures() {
        let links = Links::new([7; 32]);
        let good = links.sign(&[&"reset", &1, &"ab"]);
        assert!(links.check(&[&"reset", &1, &"ab"], &good));
        // 同样的字，分段不同就不是一个签名
        assert!(!links.check(&[&"reset", &"1a", &"b"], &good));
        assert!(!links.check(&[&"verify", &1, &"ab"], &good));
        assert!(!Links::new([8; 32]).check(&[&"reset", &1, &"ab"], &good));
        for bad in ["", "ab", "é", &good[1..], &good[2..]] {
            assert!(!links.check(&[&"reset", &1, &"ab"], bad), "{bad}");
        }
    }

    #[test]
    fn sending_too_often() {
        let ip = |n: u32| Sent::ForgotBy(IpAddr::from(n.to_be_bytes()));
        let to = |s: &str| Sent::ForgotTo(s.into());
        let mut sends = Sends::default();
        assert!(sends.claim(&[ip(1), to("a")], 180, 0));
        assert!(!sends.claim(&[ip(1), to("b")], 180, 179));
        assert!(!sends.claim(&[ip(2), to("a")], 180, 179));
        // 没占成的不留下记录
        assert!(sends.claim(&[ip(2), to("b")], 180, 179));
        assert!(sends.claim(&[ip(1), to("a")], 180, 180));
        sends.release(&[ip(1), to("a")]);
        assert!(sends.claim(&[ip(1), to("a")], 180, 180));
        for n in 0..SENT_MAX as u32 + 10 {
            sends.claim(&[ip(n + 10)], 180, 200);
        }
        assert_eq!(sends.0.len(), SENT_MAX);
    }

    #[test]
    fn letters_are_escaped() {
        let site = super::super::testing::site();
        site.set_option("site_name", "<b>站</b>").unwrap();
        for locale in lang::LOCALES {
            for group in ["auth.forgot", "user.verification"] {
                let letter = site.write_letter(locale, group, "https://a.example/x?a=1&b=2");
                assert!(letter.html.contains("&lt;b&gt;站&lt;/b&gt;") && !letter.html.contains("<b>"), "{}", letter.html);
                assert!(letter.html.contains(r#"href="https://a.example/x?a=1&amp;b=2""#), "{}", letter.html);
                assert!(letter.text.contains("https://a.example/x?a=1&b=2") && !letter.text.contains("href"), "{}", letter.text);
                assert!(letter.text.contains("<b>站</b>") && letter.subject.contains("<b>站</b>"), "{}", letter.subject);
            }
        }
        assert_eq!(one_line("a\r\nBcc: x"), "a  Bcc: x");
    }
}
