//! 账号服务器场景测试的辅助：临时目录、起服务器、发请求、造图片、验签名。
//! 几个测试程序共用，每个只用到一部分，所以关掉没用到的警告。
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use account_server::{AccountServer, Clock, Config, NewUser, Site};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use rsa::pkcs8::{DecodePublicKey, EncodePrivateKey, LineEnding};
use rsa::{PrivateKey, PublicKey};
use serde_json::{Value, json};
use sha1::Sha1;

/// 手动时钟的起点：2026-12-26 00:00:00 UTC。
pub const START: i64 = 1_798_243_200;
pub const DAY: i64 = 24 * 60 * 60;
/// 测试用户的密码，没有特别说明的都用它。
pub const PASSWORD: &str = "correct horse";
pub const KEY_FILE: &str = "signing-key.pem";

pub const BAD_CREDENTIALS: &str = "Invalid credentials. Invalid username or password.";
pub const BAD_TOKEN: &str = "Invalid token.";
pub const FORBIDDEN: &str = "ForbiddenOperationException";
pub const ILLEGAL: &str = "IllegalArgumentException";

/// 整个测试程序共用的签名私钥（PKCS#8 PEM），第一次用时现生成。
pub fn shared_key_pem() -> &'static str {
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| {
        let key = PrivateKey::new(&mut getrandom::SysRng, 2048).expect("生成 RSA 私钥");
        key.to_pkcs8_pem(LineEnding::LF).expect("私钥写成 PEM").to_string()
    })
}

/// 系统临时目录下的新目录，丢掉时删除（断言失败时也会）。
pub struct TestDir(PathBuf);

impl TestDir {
    /// 空目录，没有私钥。
    pub fn empty() -> TestDir {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        loop {
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("rmc-test-{}-{n}", std::process::id()));
            match std::fs::create_dir(&path) {
                Ok(()) => return TestDir(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("建不了 {}：{e}", path.display()),
            }
        }
    }

    /// 已经放好共用私钥的目录。
    pub fn with_key() -> TestDir {
        let dir = TestDir::empty();
        std::fs::write(dir.path().join(KEY_FILE), shared_key_pem()).expect("写私钥");
        dir
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("删不掉测试目录 {}：{e}", self.0.display());
        }
    }
}

/// 测试用的配置：系统分配端口、2048 位私钥、手动时钟。
pub fn config(dir: &Path, clock: &Clock) -> Config {
    let mut config = Config::new(dir);
    config.bind = ([127, 0, 0, 1], 0).into();
    config.rsa_bits = 2048;
    config.clock = clock.clone();
    config
}

/// 一次响应。4xx、5xx 也在这里，不当错误。
#[derive(Debug, Clone)]
pub struct Reply {
    pub status: u16,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("响应不是 JSON（{e}），状态 {}：{}", self.status, self.text()))
    }

    /// 断言状态码，返回自己好接着用。
    #[track_caller]
    pub fn expect(self, status: u16) -> Reply {
        assert_eq!(self.status, status, "响应体：{}", self.text());
        self
    }

    /// 断言是 204，而且没有响应体。
    #[track_caller]
    pub fn expect_empty(self) {
        let reply = self.expect(204);
        assert!(reply.body.is_empty(), "204 不该有响应体：{}", reply.text());
    }

    /// 断言是接口的错误格式，返回 `errorMessage`。
    #[track_caller]
    pub fn expect_error(self, status: u16, error: &str) -> String {
        let reply = self.expect(status);
        assert_eq!(reply.header("content-type"), Some("application/json; charset=utf-8"));
        let body = reply.json();
        assert_eq!(body["error"], error, "{body}");
        let message = body["errorMessage"].as_str().unwrap_or_else(|| panic!("没有 errorMessage：{body}"));
        assert!(!message.is_empty(), "errorMessage 是空的");
        message.to_owned()
    }

    /// 断言是 403 `ForbiddenOperationException`，`errorMessage` 和给的一字不差。
    #[track_caller]
    pub fn expect_forbidden(self, message: &str) {
        assert_eq!(self.expect_error(403, FORBIDDEN), message);
    }
}

/// 发请求用的客户端：不跟重定向，不把 4xx 当错误。
pub struct Http(ureq::Agent);

impl Default for Http {
    fn default() -> Http {
        Http(ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(60)).build())
    }
}

impl Http {
    pub fn send(&self, method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> Reply {
        let mut request = self.0.request(method, url);
        for (name, value) in headers {
            request = request.set(name, value);
        }
        let result = match body {
            Some(body) => request.send_bytes(body),
            None => request.call(),
        };
        let response = match result {
            Ok(response) | Err(ureq::Error::Status(_, response)) => response,
            Err(e) => panic!("{method} {url} 没有得到响应：{e}"),
        };
        let status = response.status();
        let headers = response
            .headers_names()
            .into_iter()
            .map(|name| {
                let value = response.header(&name).unwrap_or_default().to_owned();
                (name, value)
            })
            .collect();
        let mut body = Vec::new();
        std::io::Read::read_to_end(&mut response.into_reader(), &mut body).expect("读响应体");
        Reply { status, headers, body }
    }
}

/// 一个真的服务器加它的临时目录。字段按声明的顺序丢掉：先关服务器，再删目录。
pub struct TestServer {
    server: Option<AccountServer>,
    pub http: Http,
    pub clock: Clock,
    pub dir: TestDir,
}

impl TestServer {
    pub fn new() -> TestServer {
        TestServer::in_dir(TestDir::with_key())
    }

    /// 在现成的目录里启动。
    pub fn in_dir(dir: TestDir) -> TestServer {
        let clock = Clock::manual(START);
        let server = account_server::start(config(dir.path(), &clock)).expect("启动服务器");
        TestServer { server: Some(server), http: Http::default(), clock, dir }
    }

    /// 关掉，用同一个目录再启动。
    pub fn restart(&mut self) {
        self.stop();
        self.server = Some(account_server::start(config(self.dir.path(), &self.clock)).expect("重新启动服务器"));
    }

    pub fn stop(&mut self) {
        self.server = None;
    }

    /// 关掉，留下目录接着用。
    pub fn into_dir(mut self) -> TestDir {
        self.stop();
        self.dir
    }

    pub fn server(&self) -> &AccountServer {
        self.server.as_ref().expect("服务器已经关了")
    }

    pub fn site(&self) -> &Site {
        self.server().site()
    }

    /// 接口根下面的网址，`path` 不带开头的斜杠。
    pub fn api(&self, path: &str) -> String {
        format!("{}{path}", self.server().api_root())
    }

    /// 站点根下面的网址，`path` 不带开头的斜杠。
    pub fn page(&self, path: &str) -> String {
        format!("{}{path}", self.server().site_root())
    }

    /// GET 一个完整的网址。
    pub fn get(&self, url: &str) -> Reply {
        self.http.send("GET", url, &[], None)
    }

    pub fn get_api(&self, path: &str) -> Reply {
        self.get(&self.api(path))
    }

    pub fn get_page(&self, path: &str) -> Reply {
        self.get(&self.page(path))
    }

    /// 向接口根下面的路径 POST JSON。
    pub fn post(&self, path: &str, body: Value) -> Reply {
        let body = body.to_string();
        self.http.send("POST", &self.api(path), &[("Content-Type", "application/json")], Some(body.as_bytes()))
    }

    pub fn set_option(&self, name: &str, value: &str) {
        self.site().set_option(name, value).unwrap_or_else(|e| panic!("改设置 {name}：{e}"));
    }

    // ---- 建用户 ----

    /// 建用户，密码是 [`PASSWORD`]，返回用户编号。
    pub fn user(&self, email: &str, player: Option<&str>) -> u64 {
        self.site()
            .register(NewUser { email, password: PASSWORD, nickname: "tester", player, ip: None })
            .unwrap_or_else(|e| panic!("注册 {email}：{e}"))
    }

    pub fn add_player(&self, uid: u64, name: &str) -> u64 {
        self.site().add_player(uid, name).unwrap_or_else(|e| panic!("加角色 {name}：{e}"))
    }

    // ---- 登录和令牌 ----

    pub fn try_login(&self, username: &str, password: &str) -> Reply {
        self.post("authserver/authenticate", json!({"username": username, "password": password}))
    }

    /// 用 [`PASSWORD`] 登录，断言成功。
    #[track_caller]
    pub fn login(&self, username: &str) -> Session {
        Session::from(&self.try_login(username, PASSWORD).expect(200).json())
    }

    pub fn validate(&self, access: &str) -> Reply {
        self.post("authserver/validate", json!({"accessToken": access}))
    }

    pub fn refresh(&self, access: &str) -> Reply {
        self.post("authserver/refresh", json!({"accessToken": access}))
    }

    /// 刷新并选角色。
    pub fn refresh_with(&self, access: &str, id: &str, name: &str) -> Reply {
        self.post("authserver/refresh", json!({"accessToken": access, "selectedProfile": {"id": id, "name": name}}))
    }

    #[track_caller]
    pub fn assert_valid(&self, access: &str) {
        self.validate(access).expect_empty();
    }

    #[track_caller]
    pub fn assert_invalid(&self, access: &str) {
        self.validate(access).expect_forbidden(BAD_TOKEN);
    }

    // ---- 角色和材质 ----

    /// 按名字查角色的 UUID，没有就是 `None`。
    #[track_caller]
    pub fn find(&self, name: &str) -> Option<String> {
        let reply = self.get_api(&format!("api/users/profiles/minecraft/{name}"));
        if reply.status == 204 {
            return None;
        }
        Some(string(&reply.expect(200).json()["id"]))
    }

    #[track_caller]
    pub fn uuid(&self, name: &str) -> String {
        self.find(name).unwrap_or_else(|| panic!("没有角色 {name}"))
    }

    /// 查档案，不带签名。
    #[track_caller]
    pub fn profile(&self, uuid: &str) -> Value {
        self.get_api(&format!("sessionserver/session/minecraft/profile/{uuid}")).expect(200).json()
    }

    /// 档案里 `textures` 属性解开以后的 `textures` 对象。
    #[track_caller]
    pub fn textures(&self, uuid: &str) -> Value {
        decode_textures(&self.profile(uuid))["textures"].clone()
    }

    /// 上传材质。`token` 给 `None` 就不带认证头，`model` 给 `None` 就不带这一项。
    pub fn upload(&self, token: Option<&str>, uuid: &str, kind: &str, model: Option<&str>, file: &[u8]) -> Reply {
        let (content_type, body) = multipart(model, file);
        let bearer = token.map(|t| format!("Bearer {t}"));
        let mut headers = vec![("Content-Type", content_type.as_str())];
        if let Some(bearer) = &bearer {
            headers.push(("Authorization", bearer));
        }
        self.http.send("PUT", &self.api(&format!("api/user/profile/{uuid}/{kind}")), &headers, Some(&body))
    }

    pub fn clear(&self, token: Option<&str>, uuid: &str, kind: &str) -> Reply {
        let bearer = token.map(|t| format!("Bearer {t}"));
        let headers: Vec<_> = bearer.iter().map(|b| ("Authorization", b.as_str())).collect();
        self.http.send("DELETE", &self.api(&format!("api/user/profile/{uuid}/{kind}")), &headers, None)
    }

    // ---- 公钥 ----

    /// 元数据里的公钥，PEM 原文。
    #[track_caller]
    pub fn public_pem(&self) -> String {
        string(&self.get_api("").expect(200).json()["signaturePublickey"])
    }

    /// 验一条属性的签名（SHA1withRSA，签的是 `value` 的原文）。
    #[track_caller]
    pub fn assert_signed(&self, property: &Value) {
        let key = PublicKey::from_public_key_pem(&self.public_pem()).expect("公钥解析不了");
        let signature = decode64(&string(&property["signature"]));
        key.pkcs1v15_verify::<Sha1>(string(&property["value"]).as_bytes(), &signature)
            .unwrap_or_else(|e| panic!("签名验不过（{e}）：{property}"));
    }
}

/// 登录或刷新的结果里常用的几样。
#[derive(Debug, Clone)]
pub struct Session {
    pub access: String,
    pub client: String,
    /// 绑定的角色 (UUID, 名字)。
    pub selected: Option<(String, String)>,
}

impl From<&Value> for Session {
    #[track_caller]
    fn from(body: &Value) -> Session {
        Session {
            access: string(&body["accessToken"]),
            client: string(&body["clientToken"]),
            selected: body.get("selectedProfile").map(|p| (string(&p["id"]), string(&p["name"]))),
        }
    }
}

impl Session {
    #[track_caller]
    pub fn uuid(&self) -> &str {
        &self.selected.as_ref().expect("令牌没有绑角色").0
    }
}

// ---- JSON 和编码 ----

#[track_caller]
pub fn string(value: &Value) -> String {
    value.as_str().unwrap_or_else(|| panic!("应该是字符串：{value}")).to_owned()
}

#[track_caller]
pub fn decode64(text: &str) -> Vec<u8> {
    STANDARD.decode(text).unwrap_or_else(|e| panic!("不是 Base64（{e}）：{text}"))
}

/// 是不是 `len` 位小写十六进制。
pub fn is_hex(text: &str, len: usize) -> bool {
    text.len() == len && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn from_hex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("十六进制")).collect()
}

/// 档案里叫 `name` 的属性。
#[track_caller]
pub fn property(profile: &Value, name: &str) -> Value {
    let properties = profile["properties"].as_array().unwrap_or_else(|| panic!("没有 properties：{profile}"));
    let found: Vec<_> = properties.iter().filter(|p| p["name"] == name).collect();
    assert_eq!(found.len(), 1, "属性 {name} 应该正好一条：{profile}");
    found[0].clone()
}

/// 解开档案的 `textures` 属性。
#[track_caller]
pub fn decode_textures(profile: &Value) -> Value {
    let raw = decode64(&string(&property(profile, "textures")["value"]));
    serde_json::from_slice(&raw).expect("textures 属性不是 JSON")
}

/// PEM 去掉头尾两行和换行，顺便断言头尾是给的那种。
#[track_caller]
pub fn pem_body(pem: &str, label: &str) -> String {
    pem.trim_end()
        .strip_prefix(&format!("-----BEGIN {label}-----"))
        .and_then(|s| s.strip_suffix(&format!("-----END {label}-----")))
        .unwrap_or_else(|| panic!("PEM 的头尾不是 {label}"))
        .replace(['\r', '\n'], "")
}

/// `2026-12-26T00:00:00.123Z` 换成 Unix 毫秒。只认 UTC。
#[track_caller]
pub fn parse_instant_ms(text: &str) -> i64 {
    let bad = || -> ! { panic!("不是 UTC 的 ISO 8601 时间：{text}") };
    let Some((date, time)) = text.strip_suffix('Z').and_then(|t| t.split_once('T')) else { bad() };
    let (time, fraction) = time.split_once('.').unwrap_or((time, ""));
    let numbers = |s: &str, sep: char| -> Vec<i64> { s.split(sep).map(|n| n.parse().unwrap_or_else(|_| bad())).collect() };
    let (date, time) = (numbers(date, '-'), numbers(time, ':'));
    let (&[year, month, day], &[hour, minute, second]) = (&date[..], &time[..]) else { bad() };
    let millis: i64 = format!("{fraction:0<3}")[..3].parse().unwrap_or_else(|_| bad());
    // 公历日期换成从 1970-01-01 起的天数，一年从 3 月算起。
    let y = if month <= 2 { year - 1 } else { year };
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = 365 * y + y / 4 - y / 100 + y / 400 + day_of_year - 719_468;
    ((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000 + millis
}

// ---- 图片 ----

/// RGBA8 图片。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl Image {
    /// 每个像素都不一样的图，透明度也有变化。`seed` 不同图就不同。
    pub fn pattern(width: u32, height: u32, seed: u8) -> Image {
        let mut pixels = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let alpha = ((x + y) % 4 * 85) as u8;
                pixels.extend([x as u8, y as u8, seed, alpha]);
            }
        }
        Image { width, height, pixels }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * self.width + x) * 4) as usize;
        self.pixels[at..at + 4].try_into().unwrap()
    }

    pub fn png(&self) -> Vec<u8> {
        self.png_with_text(None)
    }

    /// 编码成 PNG，可以带一个 `tEXt` 块（关键字、内容）。
    pub fn png_with_text(&self, text: Option<(&str, &str)>) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        if let Some((keyword, text)) = text {
            encoder.add_text_chunk(keyword.to_owned(), text.to_owned()).expect("加 tEXt");
        }
        let mut writer = encoder.write_header().expect("写 PNG 头");
        writer.write_image_data(&self.pixels).expect("写像素");
        writer.finish().expect("写 PNG 尾");
        out
    }

    /// 解码，不管文件里是什么颜色格式都换成 RGBA8。
    #[track_caller]
    pub fn decode(bytes: &[u8]) -> Image {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
        let mut reader = decoder.read_info().expect("不是 PNG");
        let mut buffer = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buffer).expect("PNG 解不开");
        buffer.truncate(info.buffer_size());
        let pixels = match info.color_type {
            png::ColorType::Rgba => buffer,
            png::ColorType::GrayscaleAlpha => buffer.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            other => panic!("没想到的颜色格式 {other:?}"),
        };
        Image { width: info.width, height: info.height, pixels }
    }
}

/// 一张真的小 PNG，头里的尺寸改成别的（校验和也跟着改对）。
pub fn png_claiming(width: u32, height: u32) -> Vec<u8> {
    let mut png = Image::pattern(64, 64, 0).png();
    // 8 字节文件头、4 字节长度、4 字节 "IHDR"，然后是宽、高；块内容 13 字节，后面是校验和。
    assert_eq!(&png[12..16], b"IHDR");
    png[16..20].copy_from_slice(&width.to_be_bytes());
    png[20..24].copy_from_slice(&height.to_be_bytes());
    let crc = crc32(&png[12..29]);
    png[29..33].copy_from_slice(&crc.to_be_bytes());
    png
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { crc >> 1 ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// 材质上传的请求体，返回 (`Content-Type`, 内容)。
pub fn multipart(model: Option<&str>, file: &[u8]) -> (String, Vec<u8>) {
    const BOUNDARY: &str = "rmc-test-boundary-5f0c1d";
    let mut body = Vec::new();
    if let Some(model) = model {
        body.extend(
            format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n").as_bytes(),
        );
    }
    body.extend(
        format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"test.png\"\r\n\
             Content-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend(file);
    body.extend(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={BOUNDARY}"), body)
}
