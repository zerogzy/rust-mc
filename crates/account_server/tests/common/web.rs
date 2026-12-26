//! 网页场景测试的辅助：带 cookie 的网页客户端、能改配置的服务器、建用户并登录、假的 reCAPTCHA 服务器。
//! 在测试文件里这样引入（`common` 也要引入，这里用它的临时目录和配置）：
//!
//! ```ignore
//! mod common;
//! #[path = "common/web.rs"]
//! mod web;
//! ```
//!
//! 几个测试程序共用，每个只用到一部分，所以关掉没用到的警告。
#![allow(dead_code)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use account_server::{AccountServer, Clock, Config, NewUser, Permission, Site};
use serde_json::{Value, json};

use crate::common::{PASSWORD, START, TestDir, TestServer, config};

/// 会话 cookie 的名字（design D2）。
pub const SESSION: &str = "rmc_session";
/// [`WebHost::install`] 建的超级管理员。
pub const SUPER_EMAIL: &str = "super@example.com";

// ---------------------------------------------------------------- 响应

/// 网页的一次响应。和 `common::Reply` 的差别是同名的头（`Set-Cookie`）全都留着。
#[derive(Debug, Clone)]
pub struct WebReply {
    pub status: u16,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// 站点根，不带末尾的斜杠，[`WebReply::location`] 用。
    root: String,
}

impl WebReply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    /// 所有叫这个名字的头。
    pub fn headers(&self, name: &str) -> Vec<&str> {
        self.headers.iter().filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str()).collect()
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    #[track_caller]
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("响应不是 JSON（{e}），状态 {}：{}", self.status, self.text()))
    }

    /// 断言状态码，返回自己好接着用。
    #[track_caller]
    pub fn expect(self, status: u16) -> WebReply {
        assert_eq!(self.status, status, "响应体：{}", self.text());
        self
    }

    /// 断言业务成功：200，`code` 是 0。返回整个 JSON。
    #[track_caller]
    pub fn ok(self) -> Value {
        let body = self.expect(200).json();
        assert_eq!(body["code"], 0, "{body}");
        body
    }

    /// 断言业务上不行：200，`code` 是非 0 的数。返回整个 JSON。
    #[track_caller]
    pub fn refused(self) -> Value {
        let body = self.expect(200).json();
        let code = body["code"].as_i64().unwrap_or_else(|| panic!("没有 code：{body}"));
        assert_ne!(code, 0, "不该成功：{body}");
        body
    }

    /// 断言是 422，格式是 `{"message", "errors": {字段: [文字]}}`，而且 `errors` 里有 `field`。
    #[track_caller]
    pub fn invalid(self, field: &str) -> Value {
        let body = self.expect(422).json();
        assert!(body["message"].is_string(), "没有 message：{body}");
        let texts = body["errors"][field].as_array().unwrap_or_else(|| panic!("errors 里没有 {field}：{body}"));
        assert!(!texts.is_empty() && texts.iter().all(Value::is_string), "{field} 应该是一组文字：{body}");
        body
    }

    /// 是不是业务成功。只在"怎么拒绝"规格没写明时用，写明了的用上面几个。
    pub fn succeeded(&self) -> bool {
        self.status == 200 && serde_json::from_slice::<Value>(&self.body).is_ok_and(|b| b["code"] == 0)
    }

    pub fn is_redirect(&self) -> bool {
        matches!(self.status, 301 | 302 | 303 | 307 | 308)
    }

    /// 断言是跳转，返回跳到站内的哪个路径（以 `/` 开头，带着查询串）。`Location` 写完整网址或只写路径都行。
    #[track_caller]
    pub fn location(&self) -> String {
        assert!(self.is_redirect(), "应该是跳转，状态 {}：{}", self.status, self.text());
        let to = self.header("location").expect("跳转没有 Location");
        let path = to.strip_prefix(&self.root).unwrap_or(to);
        if path.is_empty() {
            return "/".to_owned();
        }
        assert!(path.starts_with('/'), "跳到站外去了：{to}");
        path.to_owned()
    }

    /// 断言跳到 `path`，不看查询串。
    #[track_caller]
    pub fn redirects_to(&self, path: &str) {
        let to = self.location();
        assert_eq!(to.split('?').next().unwrap(), path, "Location 是 {to}");
    }
}

// ---------------------------------------------------------------- 浏览器

#[derive(Debug, Clone)]
struct Cookie {
    value: String,
    /// 带 `Max-Age` 或 `Expires`，关掉浏览器还在。
    persistent: bool,
}

/// 一个浏览器：记 cookie、自己带防跨站令牌、不跟跳转、不把 4xx 当错误。
/// 克隆出来的带着当时的 cookie，之后各管各的，用来试"旧会话还能不能用"。
#[derive(Clone)]
pub struct Browser {
    agent: ureq::Agent,
    root: String,
    /// 每个请求都带的头。
    headers: Vec<(String, String)>,
    cookies: RefCell<BTreeMap<String, Cookie>>,
    /// 当前会话的防跨站令牌，会话号变了就作废。
    token: RefCell<Option<String>>,
}

impl Browser {
    /// `root` 是站点根，末尾有没有斜杠都行。
    pub fn new(root: &str) -> Browser {
        Browser {
            agent: ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(60)).build(),
            root: root.trim_end_matches('/').to_owned(),
            headers: Vec::new(),
            cookies: RefCell::default(),
            token: RefCell::default(),
        }
    }

    /// 以后每个请求都带上这个头。
    pub fn with_header(mut self, name: &str, value: &str) -> Browser {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// 假装从 `ip` 来，服务器要开着 `trust_proxy`。
    pub fn from_address(self, ip: &str) -> Browser {
        self.with_header("X-Forwarded-For", ip)
    }

    // ---- 请求 ----

    /// 发一个请求，什么都不自动加，除了 cookie 和默认的 `Accept: application/json`。`path` 以 `/` 开头。
    #[track_caller]
    pub fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> WebReply {
        assert!(path.starts_with('/'), "路径要以 / 开头：{path}");
        let mut request = self.agent.request(method, &format!("{}{path}", self.root)).set("Accept", "application/json");
        for (name, value) in &self.headers {
            request = request.set(name, value);
        }
        let cookies: Vec<_> = self.cookies.borrow().iter().map(|(n, c)| format!("{n}={}", c.value)).collect();
        if !cookies.is_empty() {
            request = request.set("Cookie", &cookies.join("; "));
        }
        for (name, value) in headers {
            request = request.set(name, value);
        }
        let result = match body {
            Some(body) => request.send_bytes(body),
            None => request.call(),
        };
        let response = match result {
            Ok(response) | Err(ureq::Error::Status(_, response)) => response,
            Err(e) => panic!("{method} {path} 没有得到响应：{e}"),
        };
        let status = response.status();
        let mut names = response.headers_names();
        names.sort();
        names.dedup();
        let headers: Vec<(String, String)> = names
            .iter()
            .flat_map(|name| response.all(name).into_iter().map(move |value| (name.clone(), value.to_owned())))
            .collect();
        let mut body = Vec::new();
        response.into_reader().read_to_end(&mut body).expect("读响应体");
        let reply = WebReply { status, headers, body, root: self.root.clone() };
        for line in reply.headers("set-cookie") {
            self.store(line);
        }
        reply
    }

    /// GET，要 JSON。
    #[track_caller]
    pub fn get(&self, path: &str) -> WebReply {
        self.send("GET", path, &[], None)
    }

    /// GET，像浏览器打开页面那样要 HTML。
    #[track_caller]
    pub fn page(&self, path: &str) -> WebReply {
        self.send("GET", path, &[("Accept", "text/html,application/xhtml+xml")], None)
    }

    /// 打开页面，跟着站内的跳转走到底。
    #[track_caller]
    pub fn follow(&self, path: &str) -> WebReply {
        let mut path = path.to_owned();
        for _ in 0..5 {
            let reply = self.page(&path);
            if !reply.is_redirect() {
                return reply;
            }
            path = reply.location();
        }
        panic!("跳转没完没了，最后要去 {path}");
    }

    #[track_caller]
    pub fn post(&self, path: &str, body: Value) -> WebReply {
        self.change("POST", path, body)
    }

    #[track_caller]
    pub fn put(&self, path: &str, body: Value) -> WebReply {
        self.change("PUT", path, body)
    }

    #[track_caller]
    pub fn delete(&self, path: &str, body: Value) -> WebReply {
        self.change("DELETE", path, body)
    }

    /// 发 JSON，带 `X-CSRF-TOKEN`。没有字段的给 `json!({})`。
    #[track_caller]
    fn change(&self, method: &str, path: &str, body: Value) -> WebReply {
        let token = self.token();
        self.send_json(method, path, &[("X-CSRF-TOKEN", &token)], body)
    }

    /// 发 JSON，不带防跨站令牌。
    #[track_caller]
    pub fn post_without_token(&self, path: &str, body: Value) -> WebReply {
        self.send_json("POST", path, &[], body)
    }

    #[track_caller]
    pub fn send_json(&self, method: &str, path: &str, headers: &[(&str, &str)], body: Value) -> WebReply {
        let mut all = vec![("Content-Type", "application/json")];
        all.extend(headers);
        self.send(method, path, &all, Some(body.to_string().as_bytes()))
    }

    /// 当前会话的防跨站令牌。手上没有就打开登录页取；没装过会跳到 `/setup`、登录了会跳到用户中心，
    /// 每个页面都有令牌，所以跟着走。
    #[track_caller]
    pub fn token(&self) -> String {
        let known = self.token.borrow().clone();
        if let Some(token) = known {
            return token;
        }
        let token = csrf_token(&self.follow("/auth/login").text());
        *self.token.borrow_mut() = Some(token.clone());
        token
    }

    // ---- cookie ----

    pub fn cookie(&self, name: &str) -> Option<String> {
        self.cookies.borrow().get(name).map(|c| c.value.clone())
    }

    /// 会话 cookie 的值，`Site::captcha_answer` 要用。
    pub fn session(&self) -> Option<String> {
        self.cookie(SESSION)
    }

    /// 关掉浏览器再打开：没写期限的 cookie 都没了。
    pub fn reopen(&self) {
        self.cookies.borrow_mut().retain(|_, c| c.persistent);
        *self.token.borrow_mut() = None;
    }

    /// 照一行 `Set-Cookie` 改手上的 cookie。时钟是手动的，所以期限只分"删掉"和"留着"，不真的算到期。
    #[track_caller]
    fn store(&self, line: &str) {
        let mut parts = line.split(';').map(str::trim);
        let (name, value) =
            parts.next().and_then(|p| p.split_once('=')).unwrap_or_else(|| panic!("Set-Cookie 不对：{line}"));
        let (mut persistent, mut gone) = (false, value.is_empty());
        for (key, setting) in parts.filter_map(|p| p.split_once('=')) {
            if key.eq_ignore_ascii_case("max-age") {
                persistent = true;
                gone |= setting.parse::<i64>().unwrap_or_else(|_| panic!("Max-Age 不是数：{line}")) <= 0;
            } else if key.eq_ignore_ascii_case("expires") {
                persistent = true;
                gone |= setting.contains("1970");
            }
        }
        let new = (!gone).then(|| Cookie { value: value.to_owned(), persistent });
        let mut cookies = self.cookies.borrow_mut();
        let old = match new.clone() {
            Some(cookie) => cookies.insert(name.to_owned(), cookie),
            None => cookies.remove(name),
        };
        if name == SESSION && old.map(|c| c.value) != new.map(|c| c.value) {
            *self.token.borrow_mut() = None;
        }
    }

    // ---- 登录 ----

    /// 发登录请求，不带验证码。`who` 是邮箱或角色名。
    #[track_caller]
    pub fn try_log_in(&self, who: &str, password: &str) -> WebReply {
        self.post("/auth/login", json!({"identification": who, "password": password, "keep": false}))
    }

    /// 能不能打开 `/user`。打不开的必须是转到登录页，别的结果算错。
    #[track_caller]
    pub fn is_logged_in(&self) -> bool {
        let reply = self.page("/user");
        if reply.status == 200 {
            return true;
        }
        reply.redirects_to("/auth/login");
        false
    }
}

/// 从页面里取 `<meta name="csrf-token" content="…">`。
#[track_caller]
pub fn csrf_token(html: &str) -> String {
    let token = html.split('<').filter(|tag| tag.starts_with("meta ")).find_map(|tag| {
        let tag = tag.split('>').next()?;
        if !tag.contains("name=\"csrf-token\"") {
            return None;
        }
        tag.split_once("content=\"")?.1.split_once('"').map(|(token, _)| token)
    });
    let token = token.unwrap_or_else(|| panic!("页面里没有防跨站令牌：{html}"));
    assert!(!token.is_empty(), "防跨站令牌是空的");
    token.to_owned()
}

// ---------------------------------------------------------------- 服务器

/// 能改配置的服务器。不用改配置的测试用 `common::TestServer`，两种都有 [`WebHost`] 的方法。
/// 字段按声明的顺序丢掉：先关服务器，再删目录。
pub struct WebServer {
    server: AccountServer,
    pub clock: Clock,
    pub dir: TestDir,
}

impl WebServer {
    /// 启动前让 `change` 改配置。
    pub fn start(change: impl FnOnce(&mut Config)) -> WebServer {
        let dir = TestDir::with_key();
        let clock = Clock::manual(START);
        let mut config = config(dir.path(), &clock);
        change(&mut config);
        let server = account_server::start(config).expect("启动服务器");
        WebServer { server, clock, dir }
    }

    pub fn set_option(&self, name: &str, value: &str) {
        self.server.site().set_option(name, value).unwrap_or_else(|e| panic!("改设置 {name}：{e}"));
    }
}

/// 起一个装好的服务器（已经有超级管理员 [`SUPER_EMAIL`]），配置用默认的。
pub fn installed() -> TestServer {
    let s = TestServer::new();
    s.install();
    s
}

/// 网页测试要的服务器操作。
pub trait WebHost {
    fn host(&self) -> &AccountServer;

    fn web_site(&self) -> &Site {
        self.host().site()
    }

    /// 一个新开的浏览器，什么 cookie 都没有。
    fn browser(&self) -> Browser {
        Browser::new(&self.host().site_root())
    }

    /// 建用户并设权限，不占每个地址的注册数。昵称是 `tester`，密码是 [`PASSWORD`]。
    #[track_caller]
    fn create(&self, email: &str, player: Option<&str>, permission: Permission) -> u64 {
        let new = NewUser { email, password: PASSWORD, nickname: "tester", player, ip: None };
        let uid = self.web_site().register(new).unwrap_or_else(|e| panic!("注册 {email}：{e}"));
        self.web_site().set_permission(uid, permission).unwrap_or_else(|e| panic!("设 {email} 的权限：{e}"));
        uid
    }

    /// 建超级管理员 [`SUPER_EMAIL`]，有了就算装过。
    #[track_caller]
    fn install(&self) -> u64 {
        self.create(SUPER_EMAIL, None, Permission::SuperAdmin)
    }

    /// 新开一个浏览器，用 [`PASSWORD`] 登录，断言成功。
    #[track_caller]
    fn log_in(&self, who: &str) -> Browser {
        let browser = self.browser();
        browser.try_log_in(who, PASSWORD).ok();
        browser
    }

    /// 建普通用户并登录。
    #[track_caller]
    fn normal_user(&self, email: &str, player: Option<&str>) -> (u64, Browser) {
        (self.create(email, player, Permission::Normal), self.log_in(email))
    }

    /// 建管理员并登录。
    #[track_caller]
    fn admin_user(&self, email: &str) -> (u64, Browser) {
        (self.create(email, None, Permission::Admin), self.log_in(email))
    }

    /// 登录 [`WebHost::install`] 建的超级管理员。
    #[track_caller]
    fn super_admin(&self) -> Browser {
        self.log_in(SUPER_EMAIL)
    }

    /// 新开一个浏览器试着登录，看有没有这个账号。会算进登录错误的次数，只试一两次。
    #[track_caller]
    fn can_log_in(&self, who: &str, password: &str) -> bool {
        self.browser().try_log_in(who, password).succeeded()
    }

    /// 让浏览器取一张验证码，返回答案。
    #[track_caller]
    fn captcha(&self, browser: &Browser) -> String {
        browser.get("/auth/captcha").expect(200);
        let session = browser.session().expect("取验证码以后没有会话 cookie");
        self.web_site().captcha_answer(&session).expect("会话里没有验证码的答案")
    }
}

impl WebHost for TestServer {
    fn host(&self) -> &AccountServer {
        self.server()
    }
}

impl WebHost for WebServer {
    fn host(&self) -> &AccountServer {
        &self.server
    }
}

// ---------------------------------------------------------------- 假的 reCAPTCHA

/// 本机的假核对服务器，不管问什么都回同一个 `success`，记下收到的请求体。
pub struct FakeRecaptcha {
    addr: SocketAddr,
    bodies: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl FakeRecaptcha {
    pub fn start(success: bool) -> FakeRecaptcha {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("假 reCAPTCHA 监听");
        let addr = listener.local_addr().unwrap();
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let (bodies, stop) = (bodies.clone(), stop.clone());
            move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let served = stream.and_then(|stream| FakeRecaptcha::serve(stream, success, &bodies));
                    if let Err(e) = served {
                        eprintln!("假 reCAPTCHA 处理请求出错：{e}");
                    }
                }
            }
        });
        FakeRecaptcha { addr, bodies, stop, thread: Some(thread) }
    }

    /// 填进 `Config::recaptcha_url` 的地址。
    pub fn url(&self) -> String {
        format!("http://{}/recaptcha/api/siteverify", self.addr)
    }

    /// 到现在收到的请求体。
    pub fn requests(&self) -> Vec<String> {
        self.bodies.lock().unwrap().clone()
    }

    /// 没人在听的地址，连上去会被拒绝。
    pub fn unreachable_url() -> String {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("找一个空端口");
        format!("http://{}/recaptcha/api/siteverify", listener.local_addr().unwrap())
    }

    fn serve(mut stream: TcpStream, success: bool, bodies: &Mutex<Vec<String>>) -> std::io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut length: usize = 0;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse().map_err(std::io::Error::other)?;
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body)?;
        bodies.lock().unwrap().push(String::from_utf8_lossy(&body).into_owned());
        let answer = json!({"success": success}).to_string();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        )
    }
}

impl Drop for FakeRecaptcha {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // 连一下，让 accept 醒过来看到 stop。连不上就不等线程了，免得卡住。
        if TcpStream::connect(self.addr).is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}
