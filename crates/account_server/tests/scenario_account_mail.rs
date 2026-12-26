//! 能力 `account-mail` 的场景测试：发信设置、找回密码、验证邮箱。
//! 每条起一个真的账号服务器和一个假的 SMTP 服务器，从收到的信里取出链接再打开。时间用手动时钟拨。
//!
//! 发信是同步的：接口回来时信已经在假服务器手里，所以都是直接看，不等。

mod common;
#[path = "common/web.rs"]
mod web;

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use account_server::{Config, Encryption, Mail, Permission};
use common::*;
use serde_json::{Value, json};
use web::*;

const HOUR: i64 = 60 * 60;
/// 找回密码每 180 秒一封。
const FORGOT_EVERY: i64 = 180;
/// 重发验证信每 60 秒一封。
const RESEND_EVERY: i64 = 60;
const NEW_PASSWORD: &str = "another good password";
const FROM: &str = "noreply@rmc-test.example";
/// 假 SMTP 服务器的账号和口令，测试里现写的。
const SMTP_USER: &str = "rmc-test-mailer";
const SMTP_PASSWORD: &str = "rmc-test-smtp-password";
/// 假 SMTP 服务器的每句回应里都有它，用来查细节有没有漏给用户。
const DETAIL: &str = "rmc-test-mail-room-7";

// ---------------------------------------------------------------- 假的 SMTP 服务器

/// 假服务器怎么回应。
#[derive(Clone, Default)]
struct Behavior {
    /// 说自己支持 STARTTLS。真来 STARTTLS 时回 454，不真的加密。
    starttls: bool,
    /// 说自己支持 AUTH，而且要用这个账号和口令登录才收信。
    login: Option<(&'static str, &'static str)>,
    /// 对 RCPT TO 回 550。
    refuse_recipient: bool,
    /// 收完 DATA 的内容以后回 550。
    refuse_data: bool,
}

#[derive(Default)]
struct Shared {
    behavior: Mutex<Behavior>,
    /// 收到的命令行，包括 AUTH 的后续行，不包括信的内容。
    commands: Mutex<Vec<String>>,
    letters: Mutex<Vec<Letter>>,
    /// 收过的连接，关服务器时用来叫醒还在读的线程。
    streams: Mutex<Vec<TcpStream>>,
    stop: AtomicBool,
}

/// 本机的假 SMTP 服务器，每个连接一个线程，丢掉时全部停下来。
struct FakeSmtp {
    addr: SocketAddr,
    shared: Arc<Shared>,
    /// 收连接的线程，结束时交出每个连接的线程。
    thread: Option<JoinHandle<Vec<JoinHandle<()>>>>,
}

impl FakeSmtp {
    fn start(behavior: Behavior) -> FakeSmtp {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("假 SMTP 监听");
        let addr = listener.local_addr().unwrap();
        let shared = Arc::new(Shared { behavior: Mutex::new(behavior), ..Shared::default() });
        let thread = std::thread::spawn({
            let shared = shared.clone();
            move || {
                let mut workers = Vec::new();
                for stream in listener.incoming() {
                    if shared.stop.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    shared.streams.lock().unwrap().push(stream.try_clone().expect("复制连接"));
                    let shared = shared.clone();
                    workers.push(std::thread::spawn(move || {
                        if let Err(e) = serve(stream, &shared)
                            && !shared.stop.load(Ordering::SeqCst)
                        {
                            eprintln!("假 SMTP 的连接断了：{e}");
                        }
                    }));
                }
                workers
            }
        });
        FakeSmtp { addr, shared, thread: Some(thread) }
    }

    /// 换一种回应，下一条命令起作用。
    fn behave(&self, behavior: Behavior) {
        *self.shared.behavior.lock().unwrap() = behavior;
    }

    /// 到现在收到的命令行。
    fn commands(&self) -> Vec<String> {
        self.shared.commands.lock().unwrap().clone()
    }

    /// 到现在收下的信。
    fn letters(&self) -> Vec<Letter> {
        self.shared.letters.lock().unwrap().clone()
    }

    fn count(&self) -> usize {
        self.shared.letters.lock().unwrap().len()
    }

    /// 最后一封信。
    #[track_caller]
    fn last(&self) -> Letter {
        self.letters().pop().expect("一封信都没收到")
    }

    /// 填进 `Config::mail` 的设置：不加密、不登录、不写发件人的名字。
    fn mail(&self) -> Mail {
        mail_to(self.addr.port())
    }
}

impl Drop for FakeSmtp {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // 连一下，让 accept 醒过来看到 stop。连不上就不等线程了，免得卡住。
        if TcpStream::connect(self.addr).is_err() {
            return;
        }
        let workers = self.thread.take().and_then(|t| t.join().ok()).unwrap_or_default();
        // 不会再有新连接，把还开着的都断掉，读的线程就结束了。
        for stream in self.shared.streams.lock().unwrap().iter() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
        for worker in workers {
            let _ = worker.join();
        }
    }
}

fn mail_to(port: u16) -> Mail {
    Mail {
        host: "127.0.0.1".to_owned(),
        port: Some(port),
        encryption: Encryption::None,
        username: None,
        password: None,
        from_address: FROM.to_owned(),
        from_name: None,
    }
}

/// 没人在听的端口，连上去会被拒绝。
fn unreachable_port() -> u16 {
    TcpListener::bind(("127.0.0.1", 0)).expect("找一个空端口").local_addr().unwrap().port()
}

/// 读一行，去掉行尾的换行；对方关了连接是 `None`。
fn read_line(reader: &mut impl BufRead) -> std::io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    if reader.read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    while matches!(line.last(), Some(b'\r' | b'\n')) {
        line.pop();
    }
    Ok(Some(line))
}

/// `MAIL FROM:<a@b> …` 里尖括号中间的地址。
fn angle(line: &str) -> String {
    let address = line.split_once('<').and_then(|(_, rest)| rest.split_once('>')).map(|(address, _)| address);
    address.unwrap_or_default().to_owned()
}

/// 解开客户端给的 Base64，不是 Base64 就当成空的（登录会不通过）。
fn login_text(encoded: &str) -> String {
    use base64::Engine;
    let raw = base64::engine::general_purpose::STANDARD.decode(encoded).unwrap_or_default();
    String::from_utf8_lossy(&raw).into_owned()
}

/// 读一行命令，记下来再返回。
fn next_command(reader: &mut impl BufRead, shared: &Shared) -> std::io::Result<Option<String>> {
    let line = read_line(reader)?.map(|line| String::from_utf8_lossy(&line).into_owned());
    shared.commands.lock().unwrap().extend(line.clone());
    Ok(line)
}

fn serve(mut out: TcpStream, shared: &Shared) -> std::io::Result<()> {
    out.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(out.try_clone()?);
    // 每句回应后面都带着 DETAIL。
    let mut say = |answer: &str| out.write_all(format!("{answer} {DETAIL}\r\n").as_bytes());

    say("220")?;
    let (mut from, mut to, mut logged_in) = (String::new(), Vec::new(), false);
    while let Some(line) = next_command(&mut reader, shared)? {
        let behavior = shared.behavior.lock().unwrap().clone();
        let mut words = line.split(' ');
        match words.next().unwrap_or_default().to_ascii_uppercase().as_str() {
            "EHLO" => {
                let mut answer = "250-rmc-test\r\n".to_owned();
                if behavior.starttls {
                    answer += "250-STARTTLS\r\n";
                }
                if behavior.login.is_some() {
                    answer += "250-AUTH PLAIN LOGIN\r\n";
                }
                say(&(answer + "250-8BITMIME\r\n250"))?;
            }
            "HELO" | "NOOP" => say("250")?,
            "STARTTLS" => say("454")?,
            "AUTH" => {
                let method = words.next().unwrap_or_default().to_ascii_uppercase();
                let mut given = words.next().map(str::to_owned);
                if given.is_none() {
                    // LOGIN 的提示是 Base64 的 "Username:"。
                    say(if method == "LOGIN" { "334 VXNlcm5hbWU6" } else { "334" })?;
                    given = next_command(&mut reader, shared)?;
                }
                let given = login_text(&given.unwrap_or_default());
                let (user, password) = if method == "LOGIN" {
                    // "Password:"
                    say("334 UGFzc3dvcmQ6")?;
                    (given, login_text(&next_command(&mut reader, shared)?.unwrap_or_default()))
                } else {
                    // \0账号\0口令
                    let mut parts = given.split('\0').skip(1).map(str::to_owned);
                    (parts.next().unwrap_or_default(), parts.next().unwrap_or_default())
                };
                logged_in = behavior.login == Some((user.as_str(), password.as_str()));
                say(if logged_in { "235" } else { "535" })?;
            }
            "MAIL" if behavior.login.is_some() && !logged_in => say("530")?,
            "MAIL" => {
                from = angle(&line);
                to.clear();
                say("250")?;
            }
            "RCPT" if behavior.refuse_recipient => say("550")?,
            "RCPT" => {
                to.push(angle(&line));
                say("250")?;
            }
            "DATA" if to.is_empty() => say("503")?,
            "DATA" => {
                say("354")?;
                let mut raw = Vec::new();
                loop {
                    // 信的内容不算命令，不记进 `commands`。
                    let Some(line) = read_line(&mut reader)? else { return Ok(()) };
                    if line == b"." {
                        break;
                    }
                    raw.extend(line.strip_prefix(b".").unwrap_or(&line));
                    raw.extend(b"\r\n");
                }
                if behavior.refuse_data {
                    say("550")?;
                } else {
                    let letter = Letter { from: from.clone(), to: std::mem::take(&mut to), raw };
                    shared.letters.lock().unwrap().push(letter);
                    say("250")?;
                }
            }
            "RSET" => {
                to.clear();
                say("250")?;
            }
            "QUIT" => return say("221"),
            _ => say("502")?,
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- 收到的信

#[derive(Debug, Clone)]
struct Letter {
    /// `MAIL FROM` 和 `RCPT TO` 的地址。
    from: String,
    to: Vec<String>,
    /// 信的原文。
    raw: Vec<u8>,
}

/// 信的一段：整封，或者 multipart 里的一块。
struct Part {
    headers: Vec<(String, String)>,
    body: String,
}

impl Part {
    /// 原文里不是 ASCII 的字节按 UTF-8 读，读不了就算错。
    #[track_caller]
    fn parse(raw: &str) -> Part {
        // 没有头的块以空行开头。
        let (head, body) = match raw.strip_prefix("\r\n") {
            Some(body) => ("", body),
            None => raw.split_once("\r\n\r\n").unwrap_or((raw, "")),
        };
        // 折行的头接回一行。
        let head = head.replace("\r\n ", " ").replace("\r\n\t", " ");
        let headers = head
            .split("\r\n")
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
            .collect();
        Part { headers, body: body.to_owned() }
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// `Content-Type` 的种类，小写，不带参数。
    fn kind(&self) -> String {
        let kind = self.header("content-type").unwrap_or("text/plain");
        kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase()
    }

    /// 拆到不是 multipart 为止，放进 `out`。
    #[track_caller]
    fn leaves(self, out: &mut Vec<Part>) {
        if !self.kind().starts_with("multipart/") {
            out.push(self);
            return;
        }
        let kind = self.header("content-type").unwrap_or_default();
        let boundary = kind
            .split(';')
            .filter_map(|p| p.trim().split_once('='))
            .find(|(name, _)| name.eq_ignore_ascii_case("boundary"))
            .map(|(_, value)| value.trim_matches('"').to_owned())
            .unwrap_or_else(|| panic!("multipart 没有 boundary：{kind}"));
        let body = format!("\r\n{}", self.body);
        // 第一块是分隔线前面的话，不要；分隔线后面跟着 `--` 的是结尾。
        for piece in body.split(&format!("\r\n--{boundary}")).skip(1) {
            if piece.starts_with("--") {
                return;
            }
            let (_, piece) = piece.split_once("\r\n").expect("分隔线后面没有换行");
            Part::parse(piece).leaves(out);
        }
        panic!("multipart 没有结尾：{}", self.body);
    }

    /// 解开传输编码以后的文字。
    #[track_caller]
    fn decoded(&self) -> String {
        let bytes = match self.header("content-transfer-encoding").unwrap_or("7bit").to_ascii_lowercase().as_str() {
            "base64" => decode64(&self.body.split_whitespace().collect::<String>()),
            "quoted-printable" => quoted_printable(&self.body),
            _ => self.body.clone().into_bytes(),
        };
        String::from_utf8(bytes).expect("信的正文不是 UTF-8")
    }
}

impl Letter {
    #[track_caller]
    fn root(&self) -> Part {
        Part::parse(std::str::from_utf8(&self.raw).expect("信的原文不是 UTF-8"))
    }

    /// 解开编码以后的头。
    #[track_caller]
    fn header(&self, name: &str) -> String {
        let root = self.root();
        decode_words(root.header(name).unwrap_or_else(|| panic!("信里没有 {name}：{:?}", root.headers)))
    }

    /// 正好一份的那种正文。
    #[track_caller]
    fn body(&self, kind: &str) -> String {
        let mut leaves = Vec::new();
        self.root().leaves(&mut leaves);
        let found: Vec<_> = leaves.iter().filter(|p| p.kind() == kind).collect();
        assert_eq!(found.len(), 1, "{kind} 应该正好一份：{}", String::from_utf8_lossy(&self.raw));
        found[0].decoded()
    }

    #[track_caller]
    fn text(&self) -> String {
        self.body("text/plain")
    }

    #[track_caller]
    fn html(&self) -> String {
        self.body("text/html")
    }

    /// 纯文本里带 `path` 的完整网址；顺便断言 HTML 里的链接是同一个。
    #[track_caller]
    fn link(&self, path: &str) -> String {
        let text = self.text();
        let link = text
            .split(|c: char| c.is_whitespace() || "<>\"'()".contains(c))
            .filter(|word| word.contains(path))
            // 网址前面可能紧挨着全角冒号。
            .find_map(|word| word.find("http").map(|at| word[at..].to_owned()))
            .unwrap_or_else(|| panic!("信里没有 {path} 的链接：{text}"));
        let html = self.html().replace("&amp;", "&").replace("&#38;", "&");
        assert!(html.contains(&format!("href=\"{link}\"")), "HTML 里没有同一个链接 {link}：{html}");
        link
    }
}

fn quoted_printable(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let (mut out, mut at) = (Vec::new(), 0);
    while at < bytes.len() {
        if bytes[at] != b'=' {
            out.push(bytes[at]);
            at += 1;
        } else if bytes[at + 1..].starts_with(b"\r\n") {
            // 软换行。
            at += 3;
        } else {
            let digits = bytes.get(at + 1..at + 3).and_then(|d| std::str::from_utf8(d).ok()).expect("= 后面不够两位");
            out.push(u8::from_str_radix(digits, 16).expect("= 后面不是十六进制"));
            at += 3;
        }
    }
    out
}

/// 解开开头的一个 RFC 2047 编码词，返回内容和它占多长；不是编码词是 `None`。
fn encoded_word(text: &str) -> Option<(Vec<u8>, usize)> {
    let mut parts = text.strip_prefix("=?")?.splitn(3, '?');
    let (charset, encoding, rest) = (parts.next()?, parts.next()?, parts.next()?);
    let content = &rest[..rest.find("?=")?];
    assert!(charset.eq_ignore_ascii_case("utf-8"), "头的编码不是 UTF-8：{text}");
    let bytes = match encoding.to_ascii_lowercase().as_str() {
        "b" => decode64(content),
        "q" => quoted_printable(&content.replace('_', " ")),
        _ => return None,
    };
    // `=?`、两个 `?`、`?=` 一共 6 个字节。
    Some((bytes, charset.len() + encoding.len() + content.len() + 6))
}

/// 解开头里的 RFC 2047 编码词。相邻两个编码词中间的空白不算，一个字可能拆在两个词里。
fn decode_words(text: &str) -> String {
    let (mut out, mut rest, mut after_word) = (Vec::new(), text, false);
    while let Some(start) = rest.find("=?") {
        let gap = &rest[..start];
        if let Some((bytes, length)) = encoded_word(&rest[start..]) {
            if !(after_word && gap.trim().is_empty()) {
                out.extend(gap.as_bytes());
            }
            out.extend(bytes);
            rest = &rest[start + length..];
            after_word = true;
        } else {
            out.extend(&rest.as_bytes()[..start + 2]);
            rest = &rest[start + 2..];
            after_word = false;
        }
    }
    out.extend(rest.as_bytes());
    String::from_utf8(out).expect("解开的头不是 UTF-8")
}

// ---------------------------------------------------------------- 账号服务器这一边

/// 站点根，末尾没有斜杠。
fn root(s: &WebServer) -> String {
    s.host().site_root().trim_end_matches('/').to_owned()
}

/// 起一个装好的服务器：`site_url` 是它自己的地址，用昵称注册，信发到 `mail`。
fn site(mail: Option<Mail>, change: impl FnOnce(&mut Config)) -> WebServer {
    let s = WebServer::start(|config| {
        config.mail = mail;
        change(config);
    });
    s.install();
    s.set_option("site_url", &root(&s));
    s.set_option("site_name", "Test Site");
    s.set_option("register_with_player_name", "false");
    s
}

/// 能正常发信的一对。
fn mailing() -> (WebServer, FakeSmtp) {
    let smtp = FakeSmtp::start(Behavior::default());
    (site(Some(smtp.mail()), |_| ()), smtp)
}

/// 同上，而且信 `X-Forwarded-For`，能换来访地址。
fn mailing_behind_proxy() -> (WebServer, FakeSmtp) {
    let smtp = FakeSmtp::start(Behavior::default());
    (site(Some(smtp.mail()), |config| config.trust_proxy = true), smtp)
}

/// 同 [`mailing`]，开着 `require_verification`。
fn verifying() -> (WebServer, FakeSmtp) {
    let (s, smtp) = mailing();
    s.set_option("require_verification", "true");
    (s, smtp)
}

/// 用正确的验证码要求发重设密码的信。
#[track_caller]
fn forgot_from(s: &WebServer, browser: &Browser, email: &str) -> WebReply {
    let captcha = s.captcha(browser);
    browser.post("/auth/forgot", json!({"email": email, "captcha": captcha}))
}

#[track_caller]
fn forgot(s: &WebServer, email: &str) -> WebReply {
    forgot_from(s, &s.browser(), email)
}

/// 断言业务上不行，而且 `code` 是这个数。
#[track_caller]
fn refused_with(reply: WebReply, code: i64) -> Value {
    let body = reply.refused();
    assert_eq!(body["code"], code, "{body}");
    body
}

/// 信里的链接去掉站点根，剩下能给 [`Browser`] 的路径。
#[track_caller]
fn path_in(s: &WebServer, letter: &Letter, path: &str) -> String {
    let link = letter.link(path);
    link.strip_prefix(&root(s)).unwrap_or_else(|| panic!("链接不在本站：{link}")).to_owned()
}

/// 要一封重设密码的信，返回信里链接的路径。
#[track_caller]
fn reset_path(s: &WebServer, smtp: &FakeSmtp, email: &str) -> String {
    let before = smtp.count();
    forgot(s, email).ok();
    assert_eq!(smtp.count(), before + 1, "应该正好发了一封");
    path_in(s, &smtp.last(), "/auth/reset/")
}

/// 用新开的浏览器打开链接设新密码。
#[track_caller]
fn reset(s: &WebServer, path: &str, password: &str) -> WebReply {
    s.browser().post(path, json!({"password": password}))
}

/// 断言重设密码的链接打不开、也设不了密码。
#[track_caller]
fn assert_dead_reset_link(s: &WebServer, path: &str) {
    s.browser().page(path).expect(403);
    reset(s, path, "password from a dead link").expect(403);
}

/// 取一张验证码，用昵称注册，密码是 [`PASSWORD`]。
#[track_caller]
fn register(s: &WebServer, browser: &Browser, email: &str) -> WebReply {
    let captcha = s.captcha(browser);
    let body = json!({"email": email, "password": PASSWORD, "nickname": "newbie", "captcha": captcha});
    browser.post("/auth/register", body)
}

/// 注册一个用户，返回他的浏览器和验证信里链接的路径。
#[track_caller]
fn register_and_get_link(s: &WebServer, smtp: &FakeSmtp, email: &str) -> (Browser, String) {
    let (browser, before) = (s.browser(), smtp.count());
    register(s, &browser, email).ok();
    assert_eq!(smtp.count(), before + 1, "注册以后应该正好发一封验证信");
    let letter = smtp.last();
    assert_eq!(letter.to, [email]);
    (browser, path_in(s, &letter, "/auth/verify/"))
}

/// 像没有 JS 的浏览器那样提交验证页的表单。
#[track_caller]
fn submit_verify(browser: &Browser, path: &str, email: &str) -> WebReply {
    let token = browser.token();
    let headers = [
        ("Accept", "text/html,application/xhtml+xml"),
        ("Content-Type", "application/x-www-form-urlencoded"),
        ("X-CSRF-TOKEN", token.as_str()),
    ];
    let body = format!("email={}", email.replace('@', "%40"));
    browser.send("POST", path, &headers, Some(body.as_bytes()))
}

/// 登录着的用户验证过没有：没验证的看不了角色列表。
#[track_caller]
fn is_verified(browser: &Browser) -> bool {
    let reply = browser.get("/user/player/list");
    match reply.status {
        200 => true,
        403 => false,
        _ => panic!("没想到的状态 {}：{}", reply.status, reply.text()),
    }
}

#[track_caller]
fn resend(browser: &Browser) -> WebReply {
    browser.post("/user/email-verification", json!({}))
}

/// 向游戏的登录接口发请求。
#[track_caller]
fn game(s: &WebServer, action: &str, body: Value) -> Reply {
    let url = format!("{}authserver/{action}", s.host().api_root());
    let headers = [("Content-Type", "application/json")];
    Http::default().send("POST", &url, &headers, Some(body.to_string().as_bytes()))
}

/// 查询串里 `name` 的值。
#[track_caller]
fn param(path: &str, name: &str) -> String {
    let query = path.split_once('?').unwrap_or_else(|| panic!("链接没有查询串：{path}")).1;
    let found = query.split('&').filter_map(|p| p.split_once('=')).find(|(n, _)| *n == name);
    found.unwrap_or_else(|| panic!("链接里没有 {name}：{path}")).1.to_owned()
}

/// 把查询串里的 `name` 换成别的值。
#[track_caller]
fn with_param(path: &str, name: &str, value: &str) -> String {
    let old = param(path, name);
    path.replacen(&format!("{name}={old}"), &format!("{name}={value}"), 1)
}

/// 签名只改第一个字。
#[track_caller]
fn with_broken_signature(path: &str) -> String {
    let signature = param(path, "signature");
    let first = if signature.starts_with('0') { '1' } else { '0' };
    with_param(path, "signature", &format!("{first}{}", &signature[1..]))
}

/// 断言给用户看的话里没有邮件服务器的地址、账号、口令和它说的话。
#[track_caller]
fn assert_no_details(text: &str, port: u16) {
    for secret in ["127.0.0.1", &port.to_string(), SMTP_USER, SMTP_PASSWORD, DETAIL] {
        assert!(!text.contains(secret), "漏出了 {secret}：{text}");
    }
}

// ---------------------------------------------------------------- 发信设置

/// account-mail / 发信设置 / 没配发信
#[test]
fn without_mail_forgot_is_unavailable() {
    let s = site(None, |_| ());
    s.create("a@example.com", None, Permission::Normal);
    // 验证码在有没有配发信前面查（design D4）。
    let browser = s.browser();
    s.captcha(&browser);
    browser.post("/auth/forgot", json!({"email": "a@example.com", "captcha": "wrong!"})).invalid("captcha");

    let body = refused_with(forgot(&s, "a@example.com"), 1);
    assert!(string(&body["message"]).contains("已关闭重置密码功能"), "{body}");
    let html = s.browser().page("/auth/login").expect(200).text();
    assert!(!html.contains("/auth/forgot"), "登录页有忘记密码：{html}");
    let html = s.browser().page("/auth/forgot").text();
    assert!(html.contains("已关闭重置密码功能"), "{html}");

    // 验证邮箱也不可用，注册照常。
    s.set_option("require_verification", "true");
    let browser = s.browser();
    register(&s, &browser, "b@example.com").ok();
    let body = resend(&browser).refused();
    assert!(string(&body["message"]).contains("已关闭邮箱验证功能"), "{body}");
}

/// account-mail / 发信设置 / 没配发信（反过来：配了就有入口）
/// 登录着的打开忘记密码转到用户中心（design D4）。
#[test]
fn with_mail_login_page_links_to_forgot() {
    let (s, _smtp) = mailing();
    let html = s.browser().page("/auth/login").expect(200).text();
    assert!(html.contains("/auth/forgot"), "登录页没有忘记密码：{html}");
    s.browser().page("/auth/forgot").expect(200);
    s.super_admin().page("/auth/forgot").redirects_to("/user");
}

/// account-mail / 发信设置 / 对方不支持 STARTTLS
/// 另外一种：说支持、真要用时又说不行，也不能退回明文。
#[test]
fn starttls_never_falls_back_to_plain_text() {
    for starttls in [false, true] {
        let login = Some((SMTP_USER, SMTP_PASSWORD));
        let smtp = FakeSmtp::start(Behavior { starttls, login, ..Behavior::default() });
        let send = |encryption: Encryption| {
            let (username, password) = (Some(SMTP_USER.to_owned()), Some(SMTP_PASSWORD.to_owned()));
            let s = site(Some(Mail { encryption, username, password, ..smtp.mail() }), |_| ());
            s.create("a@example.com", None, Permission::Normal);
            forgot(&s, "a@example.com")
        };
        refused_with(send(Encryption::StartTls), 2);
        let commands = smtp.commands();
        assert!(!commands.is_empty(), "根本没连过，这条测不到要测的");
        let harmless = |line: &String| {
            let verb = line.split(' ').next().unwrap_or_default().to_ascii_uppercase();
            ["EHLO", "HELO", "STARTTLS", "NOOP", "RSET", "QUIT"].contains(&verb.as_str())
        };
        assert!(commands.iter().all(harmless), "用明文说了不该说的：{commands:?}");
        assert_eq!(smtp.count(), 0);

        // 同一个服务器，设成不加密就发得出去。
        send(Encryption::None).ok();
        assert_eq!(smtp.count(), 1);
    }
}

/// account-mail / 发信设置 / 账号和口令（需求正文，没有单独的场景）
/// 写了就登录，对方不认就发不出去；没写就不登录。
#[test]
fn logs_in_to_the_mail_server() {
    let login = Some((SMTP_USER, SMTP_PASSWORD));
    let smtp = FakeSmtp::start(Behavior { login, ..Behavior::default() });
    let send = |login: Option<(&str, &str)>| {
        let (username, password) = login.map(|(u, p)| (u.to_owned(), p.to_owned())).unzip();
        let s = site(Some(Mail { username, password, ..smtp.mail() }), |_| ());
        s.create("a@example.com", None, Permission::Normal);
        forgot(&s, "a@example.com")
    };
    refused_with(send(Some((SMTP_USER, "rmc-test-not-the-password"))), 2);
    assert_eq!(smtp.count(), 0);
    send(login).ok();
    assert_eq!(smtp.count(), 1);

    smtp.behave(Behavior::default());
    let before = smtp.commands().len();
    send(None).ok();
    assert_eq!(smtp.count(), 2);
    let commands = smtp.commands().split_off(before);
    assert!(!commands.iter().any(|line| line.to_ascii_uppercase().starts_with("AUTH")), "{commands:?}");
}

/// account-mail / 发信设置 / `Mail` 的 `Debug` 不打出口令（design D1）
#[test]
fn debug_hides_the_password() {
    let mail = Mail { password: Some(SMTP_PASSWORD.to_owned()), ..mail_to(25) };
    let text = format!("{mail:?}");
    assert!(text.contains(FROM), "这条测不到要测的：{text}");
    assert!(!text.contains(SMTP_PASSWORD), "{text}");
}

// ---------------------------------------------------------------- 找回密码

/// account-mail / 找回密码 / 找回密码
/// 需求正文：游戏令牌也失效。
#[test]
fn reset_password() {
    let (s, smtp) = mailing();
    let (uid, old_session) = s.normal_user("a@example.com", Some("Steve"));
    let login = json!({"username": "a@example.com", "password": PASSWORD});
    let token = string(&game(&s, "authenticate", login).expect(200).json()["accessToken"]);
    let validate = || game(&s, "validate", json!({"accessToken": token}));

    let path = reset_path(&s, &smtp, "a@example.com");
    assert_eq!(smtp.last().to, ["a@example.com"]);
    assert!(path.starts_with(&format!("/auth/reset/{uid}?")), "{path}");
    s.browser().page(&path).expect(200);
    // 只要了信、打开了页面，什么都还没变。
    assert!(old_session.is_logged_in());
    validate().expect_empty();

    reset(&s, &path, NEW_PASSWORD).ok();
    assert!(s.can_log_in("a@example.com", NEW_PASSWORD), "新密码登录不了");
    assert!(!s.can_log_in("a@example.com", PASSWORD), "旧密码还能登录");
    assert!(!old_session.is_logged_in(), "原来的会话还在");
    validate().expect_forbidden(BAD_TOKEN);
}

/// account-mail / 找回密码 / 链接只能用一次
#[test]
fn reset_link_works_once() {
    let (s, smtp) = mailing();
    s.create("a@example.com", None, Permission::Normal);
    let path = reset_path(&s, &smtp, "a@example.com");
    reset(&s, &path, NEW_PASSWORD).ok();
    assert_dead_reset_link(&s, &path);
    assert!(s.can_log_in("a@example.com", NEW_PASSWORD), "密码又变了");
}

/// account-mail / 找回密码 / 链接只能用一次
/// 自己在用户中心改过密码，以前要的链接也失效（design D3）。
#[test]
fn changing_password_kills_reset_links() {
    let (s, smtp) = mailing();
    let (_, browser) = s.normal_user("a@example.com", None);
    let path = reset_path(&s, &smtp, "a@example.com");
    s.browser().page(&path).expect(200);
    let change = json!({"action": "password", "current_password": PASSWORD, "new_password": NEW_PASSWORD});
    browser.post("/user/profile", change).ok();
    assert_dead_reset_link(&s, &path);
    assert!(s.can_log_in("a@example.com", NEW_PASSWORD), "密码又变了");
}

/// account-mail / 找回密码 / 链接过期
#[test]
fn reset_link_expires_in_an_hour() {
    let (s, smtp) = mailing();
    s.create("a@example.com", None, Permission::Normal);
    let path = reset_path(&s, &smtp, "a@example.com");
    s.clock.advance(HOUR - 1);
    s.browser().page(&path).expect(200);
    s.clock.advance(2);
    assert_dead_reset_link(&s, &path);
    assert!(s.can_log_in("a@example.com", PASSWORD), "密码变了");
}

/// account-mail / 找回密码 / 链接被改过（需求正文，没有单独的场景）
#[test]
fn tampered_reset_links_are_403() {
    let (s, smtp) = mailing();
    let uid = s.create("a@example.com", None, Permission::Normal);
    let victim = s.create("b@example.com", None, Permission::Normal);
    let path = reset_path(&s, &smtp, "a@example.com");
    let expires: i64 = param(&path, "expires").parse().expect("expires 不是数");
    let for_user = |other: u64| path.replacen(&format!("/{uid}?"), &format!("/{other}?"), 1);
    let bare = path.split('?').next().unwrap();
    let tampered = [
        with_broken_signature(&path),
        with_param(&path, "signature", ""),
        with_param(&path, "expires", &(expires + DAY).to_string()),
        for_user(victim),
        for_user(987_654),
        bare.to_owned(),
        format!("{bare}?expires={expires}"),
    ];
    for link in &tampered {
        assert_ne!(*link, path, "没改到，这条测不到要测的");
        assert_dead_reset_link(&s, link);
    }
    for email in ["a@example.com", "b@example.com"] {
        assert!(s.can_log_in(email, PASSWORD), "{email} 的密码变了");
    }
    // 没改过的那个是好的，上面不是因为别的原因打不开。
    reset(&s, &path, NEW_PASSWORD).ok();
}

/// account-mail / 找回密码 / 新密码 8～32 个字符（design D4）
#[test]
fn reset_checks_password_length() {
    let (s, smtp) = mailing();
    s.create("a@example.com", None, Permission::Normal);
    let path = reset_path(&s, &smtp, "a@example.com");
    reset(&s, &path, "1234567").invalid("password");
    reset(&s, &path, &"x".repeat(33)).invalid("password");
    s.browser().post(&path, json!({})).invalid("password");
    assert!(s.can_log_in("a@example.com", PASSWORD), "密码变了");
    // 没设成不算用过。
    reset(&s, &path, "12345678").ok();
    assert!(s.can_log_in("a@example.com", "12345678"));
}

/// account-mail / 找回密码 / 发得太勤
#[test]
fn one_letter_per_address_every_180_seconds() {
    let (s, smtp) = mailing_behind_proxy();
    s.create("a@example.com", None, Permission::Normal);
    s.create("b@example.com", None, Permission::Normal);
    let from = |ip: &str, email: &str| forgot_from(&s, &s.browser().from_address(ip), email);
    from("192.0.2.1", "a@example.com").ok();
    assert_eq!(smtp.count(), 1);
    refused_with(from("192.0.2.1", "a@example.com"), 2);
    // 换个收信的人也不行，按来访地址算。
    refused_with(from("192.0.2.1", "b@example.com"), 2);
    s.clock.advance(FORGOT_EVERY - 1);
    refused_with(from("192.0.2.1", "b@example.com"), 2);
    assert_eq!(smtp.count(), 1, "发了第二封");

    // 被挡下来的几次不会让等的时间变长。
    s.clock.advance(2);
    from("192.0.2.1", "b@example.com").ok();
    assert_eq!(smtp.count(), 2);
}

/// account-mail / 找回密码 / 发得太勤
/// 同一个收信邮箱也是 180 秒一封，换来访地址没用。
#[test]
fn one_letter_per_recipient_every_180_seconds() {
    let (s, smtp) = mailing_behind_proxy();
    s.create("a@example.com", None, Permission::Normal);
    s.create("b@example.com", None, Permission::Normal);
    let from = |ip: &str, email: &str| forgot_from(&s, &s.browser().from_address(ip), email);
    from("192.0.2.1", "a@example.com").ok();
    refused_with(from("192.0.2.2", "a@example.com"), 2);
    assert_eq!(smtp.count(), 1, "给同一个人发了第二封");
    // 这个地址能给别人发，上面是因为收信的人。
    from("192.0.2.3", "b@example.com").ok();
    assert_eq!(smtp.count(), 2);

    s.clock.advance(FORGOT_EVERY + 1);
    from("192.0.2.4", "a@example.com").ok();
    assert_eq!(smtp.count(), 3);
}

/// account-mail / 找回密码 / 没注册的邮箱（design D4）
/// 没发出去，不占次数。
#[test]
fn unregistered_email_gets_no_letter() {
    let (s, smtp) = mailing();
    s.create("a@example.com", None, Permission::Normal);
    refused_with(forgot(&s, "nobody@example.com"), 1);
    assert_eq!(smtp.count(), 0);
    forgot(&s, "a@example.com").ok();
    assert_eq!(smtp.count(), 1);
}

/// account-mail / 找回密码 / 核对验证码（需求正文，没有单独的场景）
#[test]
fn forgot_checks_fields_and_captcha() {
    let (s, smtp) = mailing();
    s.create("a@example.com", None, Permission::Normal);
    let browser = s.browser();
    let captcha = s.captcha(&browser);
    browser.post("/auth/forgot", json!({"captcha": captcha})).invalid("email");
    let captcha = s.captcha(&browser);
    browser.post("/auth/forgot", json!({"email": "not an email", "captcha": captcha})).invalid("email");
    browser.post("/auth/forgot", json!({"email": "a@example.com"})).invalid("captcha");
    let wrong = format!("{}x", s.captcha(&browser));
    browser.post("/auth/forgot", json!({"email": "a@example.com", "captcha": wrong})).invalid("captcha");
    assert_eq!(smtp.count(), 0);

    forgot_from(&s, &browser, "a@example.com").ok();
    assert_eq!(smtp.count(), 1);
}

/// account-mail / 找回密码 / 没发出去（design D4、D7）
/// `code` 2，不占次数，不把细节给用户看。
#[test]
fn failed_letters_do_not_count() {
    let login = Some((SMTP_USER, SMTP_PASSWORD));
    let good = Behavior { login, ..Behavior::default() };
    let smtp = FakeSmtp::start(good.clone());
    let (username, password) = (Some(SMTP_USER.to_owned()), Some(SMTP_PASSWORD.to_owned()));
    let s = site(Some(Mail { username, password, ..smtp.mail() }), |_| ());
    s.create("a@example.com", None, Permission::Normal);
    let failures = [
        Behavior { refuse_recipient: true, ..good.clone() },
        Behavior { refuse_data: true, ..good.clone() },
        Behavior { login: Some((SMTP_USER, "rmc-test-changed")), ..good.clone() },
    ];
    for behavior in failures {
        smtp.behave(behavior);
        let body = refused_with(forgot(&s, "a@example.com"), 2);
        assert_no_details(&body.to_string(), smtp.addr.port());
    }
    assert_eq!(smtp.count(), 0);

    // 时钟没走，前面几次要是占了次数，这里就发不了。
    smtp.behave(good);
    forgot(&s, "a@example.com").ok();
    assert_eq!(smtp.count(), 1);
}

/// account-mail / 找回密码 / 邮件服务器连不上（design D7）
#[test]
fn unreachable_mail_server_is_not_described() {
    let port = unreachable_port();
    let s = site(Some(mail_to(port)), |_| ());
    s.create("a@example.com", None, Permission::Normal);
    let body = refused_with(forgot(&s, "a@example.com"), 2);
    assert_no_details(&body.to_string(), port);
}

/// account-mail / 找回密码 / 伪造主机名
/// 站点设置里的地址故意不是服务器自己的，这样用监听地址拼的也会被发现。
#[test]
fn links_ignore_the_host_header() {
    const SITE: &str = "http://skin.example.org";
    let (s, smtp) = mailing_behind_proxy();
    s.set_option("site_url", SITE);
    s.set_option("require_verification", "true");
    for (n, header) in ["Host", "X-Forwarded-Host"].into_iter().enumerate() {
        let email = format!("user{n}@example.com");
        s.create(&email, None, Permission::Normal);
        let browser = || s.browser().from_address(&format!("192.0.2.{n}")).with_header(header, "evil.example");

        forgot_from(&s, &browser(), &email).ok();
        assert_eq!(smtp.last().to, [email]);
        let link = smtp.last().link("/auth/reset/");
        assert!(link.starts_with(&format!("{SITE}/auth/reset/")), "{header}：{link}");

        let email = format!("new{n}@example.com");
        register(&s, &browser(), &email).ok();
        assert_eq!(smtp.last().to, [email]);
        let link = smtp.last().link("/auth/verify/");
        assert!(link.starts_with(&format!("{SITE}/auth/verify/")), "{header}：{link}");
    }
    for letter in smtp.letters() {
        assert!(!format!("{}{}", letter.text(), letter.html()).contains("evil.example"), "{}", letter.html());
    }
}

/// account-mail / 找回密码 / 没设站点地址时不发（需求正文，没有单独的场景）
/// 重设密码和验证邮箱都不发，注册照常。
#[test]
fn nothing_is_sent_without_site_url() {
    let (s, smtp) = verifying();
    s.set_option("site_url", "");
    s.create("a@example.com", None, Permission::Normal);
    let body = forgot(&s, "a@example.com").refused();
    assert!(string(&body["message"]).contains("站点地址"), "没说要填什么：{body}");
    let browser = s.browser();
    register(&s, &browser, "b@example.com").ok();
    assert!(browser.is_logged_in(), "注册后没有登录");
    resend(&browser).refused();
    assert_eq!(smtp.count(), 0, "没设站点地址也发了信");
    assert!(smtp.commands().is_empty(), "{:?}", smtp.commands());

    // 填上就都发得出去。
    s.set_option("site_url", &root(&s));
    forgot(&s, "a@example.com").ok();
    s.clock.advance(RESEND_EVERY + 1);
    resend(&browser).ok();
    assert_eq!(smtp.count(), 2);
}

// ---------------------------------------------------------------- 验证邮箱

/// account-mail / 验证邮箱 / 注册后验证
/// 打开链接不用登录（design D5）。
#[test]
fn register_then_verify() {
    let (s, smtp) = verifying();
    let (browser, path) = register_and_get_link(&s, &smtp, "a@example.com");
    browser.post("/user/player", json!({"name": "Alex"})).expect(403);
    assert!(!is_verified(&browser));

    let visitor = s.browser();
    visitor.page(&path).expect(200);
    assert!(!is_verified(&browser), "只打开页面就算验证了");
    submit_verify(&visitor, &path, "a@example.com").redirects_to("/user");
    browser.post("/user/player", json!({"name": "Alex"})).ok();
}

/// account-mail / 验证邮箱 / 邮箱填错
#[test]
fn verify_with_another_email() {
    let (s, smtp) = verifying();
    let (browser, path) = register_and_get_link(&s, &smtp, "a@example.com");
    // 别人真的在用的邮箱也不行。
    for wrong in ["b@example.com", SUPER_EMAIL] {
        let visitor = s.browser();
        let reply = submit_verify(&visitor, &path, wrong);
        // 可以直接给出页面，也可以照原版转回去再说。
        let html = if reply.is_redirect() { visitor.page(&reply.location()) } else { reply }.text();
        assert!(html.contains("邮箱不匹配"), "没说邮箱不对：{html}");
        assert!(!is_verified(&browser), "填 {wrong} 也算验证了");
    }
    submit_verify(&s.browser(), &path, "a@example.com").redirects_to("/user");
    assert!(is_verified(&browser));
}

/// account-mail / 验证邮箱 / 邮件服务器连不上
/// 拒收也一样，响应里都不带细节。
#[test]
fn registration_survives_mail_failure() {
    let smtp = FakeSmtp::start(Behavior { refuse_recipient: true, ..Behavior::default() });
    for port in [unreachable_port(), smtp.addr.port()] {
        let s = site(Some(mail_to(port)), |_| ());
        s.set_option("require_verification", "true");
        let browser = s.browser();
        let reply = register(&s, &browser, "a@example.com");
        assert_no_details(&reply.text(), port);
        reply.ok();
        assert!(browser.is_logged_in(), "注册后没有登录");
        assert!(s.can_log_in("a@example.com", PASSWORD), "没有建账号");

        s.clock.advance(RESEND_EVERY + 1);
        let body = resend(&browser).refused();
        assert_no_details(&body.to_string(), port);
    }
    // 真的试着发过，不是根本没发。
    assert!(smtp.commands().iter().any(|line| line.starts_with("RCPT")), "{:?}", smtp.commands());
}

/// account-mail / 验证邮箱 / 重发，每 60 秒最多一封（需求正文，没有单独的场景）
/// 按用户算：同一个人换个会话也不行，别人不受影响。
#[test]
fn resend_once_a_minute() {
    let (s, smtp) = verifying();
    let (_, browser) = s.normal_user("a@example.com", None);
    let (_, other) = s.normal_user("b@example.com", None);
    // 建用户时要是也发了信，等它的 60 秒过去。
    s.clock.advance(RESEND_EVERY + 1);
    let before = smtp.count();

    resend(&browser).ok();
    assert_eq!(smtp.count(), before + 1);
    assert_eq!(smtp.last().to, ["a@example.com"]);
    let path = path_in(&s, &smtp.last(), "/auth/verify/");
    resend(&browser).refused();
    resend(&s.log_in("a@example.com")).refused();
    s.clock.advance(RESEND_EVERY - 1);
    resend(&browser).refused();
    assert_eq!(smtp.count(), before + 1, "60 秒内又发了一封");
    resend(&other).ok();
    assert_eq!(smtp.last().to, ["b@example.com"]);

    s.clock.advance(2);
    resend(&browser).ok();
    assert_eq!(smtp.count(), before + 3);
    assert_eq!(smtp.last().to, ["a@example.com"]);

    // 重发的链接是能用的。
    submit_verify(&s.browser(), &path, "a@example.com").redirects_to("/user");
    assert!(is_verified(&browser));
}

/// account-mail / 验证邮箱 / 没开、已经验证过的都不发（design D5）
#[test]
fn no_letter_when_not_needed() {
    let (s, smtp) = mailing();
    let browser = s.browser();
    register(&s, &browser, "a@example.com").ok();
    resend(&browser).refused();
    assert_eq!(smtp.count(), 0, "没开 require_verification 也发了信");

    s.set_option("require_verification", "true");
    s.clock.advance(RESEND_EVERY + 1);
    resend(&browser).ok();
    assert_eq!(smtp.count(), 1);

    submit_verify(&s.browser(), &path_in(&s, &smtp.last(), "/auth/verify/"), "a@example.com").redirects_to("/user");
    assert!(is_verified(&browser));
    s.clock.advance(RESEND_EVERY + 1);
    resend(&browser).refused();
    assert_eq!(smtp.count(), 1, "验证过了还发");
}

/// account-mail / 验证邮箱 / 改了邮箱以后旧链接失效（需求正文，没有单独的场景）
#[test]
fn changing_email_kills_verify_links() {
    let (s, smtp) = verifying();
    let (browser, path) = register_and_get_link(&s, &smtp, "a@example.com");
    s.browser().page(&path).expect(200);
    let change = json!({"action": "email", "email": "b@example.com", "password": PASSWORD});
    browser.post("/user/profile", change).ok();

    s.browser().page(&path).expect(403);
    for email in ["a@example.com", "b@example.com"] {
        submit_verify(&s.browser(), &path, email).expect(403);
    }
    assert!(!is_verified(&s.log_in("b@example.com")));
}

/// account-mail / 验证邮箱 / 链接被改过回 403，不会过期（design D3）
#[test]
fn verify_links_are_signed_and_do_not_expire() {
    let (s, smtp) = verifying();
    let (_, path) = register_and_get_link(&s, &smtp, "a@example.com");
    let victim = s.create("b@example.com", None, Permission::Normal);
    let (bare, query) = path.split_once('?').expect("链接没有查询串");
    // 重设密码的签名不能拿来验证邮箱。
    let other_use = param(&reset_path(&s, &smtp, "a@example.com"), "signature");
    let tampered = [
        with_broken_signature(&path),
        with_param(&path, "signature", ""),
        with_param(&path, "signature", &other_use),
        bare.to_owned(),
        format!("/auth/verify/{victim}?{query}"),
        format!("/auth/verify/987654?{query}"),
    ];
    for link in &tampered {
        assert_ne!(*link, path, "没改到，这条测不到要测的");
        s.browser().page(link).expect(403);
        submit_verify(&s.browser(), link, "a@example.com").expect(403);
        submit_verify(&s.browser(), link, "b@example.com").expect(403);
    }
    for email in ["a@example.com", "b@example.com"] {
        assert!(!is_verified(&s.log_in(email)), "{email} 被改过的链接验证了");
    }

    s.clock.advance(30 * DAY);
    submit_verify(&s.browser(), &path, "a@example.com").redirects_to("/user");
    assert!(is_verified(&s.log_in("a@example.com")));
}

// ---------------------------------------------------------------- 信的样子（design D6，没有单独的场景）

/// account-mail / 信的样子 / 发件人、收件人、`Auto-Submitted`、HTML 和纯文本各一份
#[test]
fn letter_headers_and_bodies() {
    let smtp = FakeSmtp::start(Behavior::default());
    for (from_name, shown) in [(None, "Test Site"), (Some("账号中心"), "账号中心")] {
        let s = site(Some(Mail { from_name: from_name.map(str::to_owned), ..smtp.mail() }), |_| ());
        s.create("a@example.com", None, Permission::Normal);
        forgot(&s, "a@example.com").ok();
        let letter = smtp.last();
        assert_eq!((letter.from.as_str(), &letter.to[..]), (FROM, &["a@example.com".to_owned()][..]));
        let from = letter.header("From");
        assert!(from.contains(shown) && from.contains(&format!("<{FROM}>")), "{from}");
        assert!(letter.header("To").contains("a@example.com"), "{}", letter.header("To"));
        assert_eq!(letter.header("Auto-Submitted"), "auto-generated");
        assert_eq!(letter.root().kind(), "multipart/alternative");

        // `link` 会断言两份里是同一个链接；网址里的 & 在 HTML 里要转义。
        let link = letter.link("/auth/reset/");
        assert!(link.contains('&'), "这条测不到要测的：{link}");
        assert!(!letter.html().contains(&link), "网址没有转义：{}", letter.html());
        assert!(!letter.text().contains("<a "), "纯文本里有 HTML：{}", letter.text());
    }
}

/// account-mail / 信的样子 / 站名放进 HTML 前转义
#[test]
fn site_name_is_escaped_in_html() {
    let (s, smtp) = verifying();
    s.set_option("site_name", "<b>rmc</b> & Co");
    s.create("a@example.com", None, Permission::Normal);
    forgot(&s, "a@example.com").ok();
    register(&s, &s.browser(), "b@example.com").ok();
    let letters = smtp.letters();
    assert_eq!(letters.len(), 2);
    for letter in letters {
        let html = letter.html();
        assert!(html.contains("&lt;b&gt;rmc"), "{html}");
        assert!(!html.contains("<b>rmc"), "站名没有转义：{html}");
        // 标题和纯文本不是 HTML，照原样写。
        let (subject, text) = (letter.header("Subject"), letter.text());
        assert!(subject.contains("<b>rmc</b> & Co"), "{subject}");
        assert!(text.contains("<b>rmc</b> & Co"), "{text}");
    }
}

/// account-mail / 信的样子 / 按账号存的语言发，和请求的语言无关
/// 文字照 `lang/*/auth.yml` 的 `forgot.mail`。
#[test]
fn letters_use_the_language_of_the_account() {
    const LETTERS: [(&str, &str, &str); 5] = [
        ("zh_CN", "重置您在 Test Site 上的账户密码", "您收到这封邮件"),
        ("zh_TW", "重設您在 Test Site 的密碼", "您之所以收到此電子郵件"),
        ("en", "Reset your password on Test Site", "You are receiving this email"),
        ("es_ES", "Restablezca su contraseña en Test Site", "Está recibiendo este correo electrónico"),
        ("ru_RU", "Сброс пароля на Test Site", "Вы получаете это письмо"),
    ];
    let (s, smtp) = mailing();
    let uid = s.create("a@example.com", None, Permission::Normal);
    for (n, (locale, subject, message)) in LETTERS.into_iter().enumerate() {
        s.web_site().set_locale(uid, locale).unwrap_or_else(|e| panic!("设语言 {locale}：{e}"));
        // 请求用的是另一种语言。
        let asked = LETTERS[(n + 1) % LETTERS.len()].0.replace('_', "-");
        forgot_from(&s, &s.browser().with_header("Accept-Language", &asked), "a@example.com").ok();
        let letter = smtp.last();
        assert_eq!(letter.header("Subject"), subject);
        assert!(letter.text().contains(message), "{locale}：{}", letter.text());
        assert!(letter.html().contains(message), "{locale}：{}", letter.html());
        s.clock.advance(FORGOT_EVERY + 1);
    }
    assert_eq!(smtp.count(), LETTERS.len());
}

/// account-mail / 信的样子 / 账号没存语言时用请求的
#[test]
fn letters_fall_back_to_the_language_of_the_request() {
    let (s, smtp) = verifying();
    s.create("a@example.com", None, Permission::Normal);
    let english = || s.browser().with_header("Accept-Language", "en");
    forgot_from(&s, &english(), "a@example.com").ok();
    assert_eq!(smtp.last().header("Subject"), "Reset your password on Test Site");
    register(&s, &english(), "b@example.com").ok();
    assert_eq!(smtp.last().header("Subject"), "Verify Your Account on Test Site");
    register(&s, &s.browser(), "c@example.com").ok();
    assert_eq!(smtp.last().header("Subject"), "验证您在 Test Site 上的账户邮箱");
}
