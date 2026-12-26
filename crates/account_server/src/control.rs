//! 服务器开着时，数据目录被它占着，命令行就把命令转给它做。
//!
//! 服务器在本机回环上另外听一个端口，端口和口令写在数据目录的 `control.json` 里，能读它的人本来就能读旁边的数据。
//! 一个连接一条命令：发一行 JSON（[`Ask`]），收一行 JSON（[`Reply`]）。

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::{sleep, timeout};

use crate::site::{CommandError, Site, command, write_file};
use crate::{StartError, secret};

const FILE: &str = "control.json";
/// 一条命令最长多少字节，多久要发完。
const LINE_MAX: u64 = 64 * 1024;
const LINE_WAIT: Duration = Duration::from_secs(10);
/// 同时最多几个连接。
const CONNECTIONS: usize = 8;
/// 命令行等多久：发信每一步最多 10 秒，留够。
const ANSWER_WAIT: Duration = Duration::from_secs(120);

#[derive(Serialize, Deserialize)]
struct Address {
    port: u16,
    token: String,
}

#[derive(Serialize, Deserialize)]
struct Ask {
    token: String,
    args: Vec<String>,
    password: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Reply {
    ok: bool,
    /// 没做成是因为写法不对。
    usage: bool,
    text: String,
}

/// 正在听的，丢掉时删掉文件。
pub struct Control(PathBuf);

impl Drop for Control {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// 开始听。听不了时只说一声，服务器照样能用。要在 tokio 运行时里调。
pub async fn listen(dir: &Path, site: Arc<Site>) -> Option<Control> {
    let path = dir.join(FILE);
    // 上次断电留下的
    let _ = std::fs::remove_file(&path);
    let token = secret::new_token();
    let opened = async {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let address = Address { port: listener.local_addr()?.port(), token: token.clone() };
        write_file(&path, serde_json::to_string(&address)?.as_bytes())?;
        io::Result::Ok(listener)
    };
    match opened.await {
        Ok(listener) => {
            tokio::spawn(accept(listener, token, site));
            Some(Control(path))
        }
        Err(e) => {
            eprintln!("开着服务器时用不了命令行管理：{e}");
            None
        }
    }
}

async fn accept(listener: TcpListener, token: String, site: Arc<Site>) {
    let free = Arc::new(Semaphore::new(CONNECTIONS));
    loop {
        let slot = free.clone().acquire_owned().await.expect("信号量不会关");
        let Ok((stream, _)) = listener.accept().await else {
            sleep(Duration::from_millis(200)).await;
            continue;
        };
        let (token, site) = (token.clone(), site.clone());
        tokio::spawn(async move {
            let _slot = slot;
            // 对方断开、口令不对都不用管
            let _ = answer(stream, &token, site).await;
        });
    }
}

/// 口令不对、发来的看不懂，就不回话直接断开。
async fn answer(mut stream: TcpStream, token: &str, site: Arc<Site>) -> io::Result<()> {
    let mut line = String::new();
    let (read, _) = stream.split();
    let mut read = tokio::io::BufReader::new(read).take(LINE_MAX);
    timeout(LINE_WAIT, read.read_line(&mut line)).await??;
    let Ok(ask) = serde_json::from_str::<Ask>(&line) else { return Ok(()) };
    // 比哈希，花的时间和猜对几个字无关
    if secret::sha256_hex(ask.token.as_bytes()) != secret::sha256_hex(token.as_bytes()) {
        return Ok(());
    }
    let work = move || {
        let args: Vec<&str> = ask.args.iter().map(String::as_str).collect();
        command(&site, &args, ask.password.as_deref())
    };
    let reply = match tokio::task::spawn_blocking(work).await? {
        Ok(text) => Reply { ok: true, usage: false, text },
        Err(CommandError::Refused(text)) => Reply { ok: false, usage: false, text },
        Err(CommandError::Usage(text)) => Reply { ok: false, usage: true, text },
    };
    let mut text = serde_json::to_string(&reply)?;
    text.push('\n');
    stream.write_all(text.as_bytes()).await?;
    stream.shutdown().await
}

/// 把命令发给正在用这个目录的服务器。
fn send(dir: &Path, args: &[&str], password: Option<&str>) -> io::Result<Reply> {
    let address: Address = serde_json::from_slice(&std::fs::read(dir.join(FILE))?)?;
    let to = SocketAddr::from((Ipv4Addr::LOCALHOST, address.port));
    let mut stream = std::net::TcpStream::connect_timeout(&to, Duration::from_secs(5))?;
    stream.set_write_timeout(Some(LINE_WAIT))?;
    stream.set_read_timeout(Some(ANSWER_WAIT))?;
    let args = args.iter().map(|a| (*a).to_owned()).collect();
    let mut line = serde_json::to_string(&Ask { token: address.token, args, password: password.map(str::to_owned) })?;
    line.push('\n');
    if line.len() as u64 > LINE_MAX {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "命令太长"));
    }
    stream.write_all(line.as_bytes())?;
    let mut reply = String::new();
    BufReader::new(stream).take(16 * 1024 * 1024).read_line(&mut reply)?;
    if reply.is_empty() {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(serde_json::from_str(&reply)?)
}

/// 对一个数据目录做一条管理命令：没人用着就直接开，服务器开着就交给它做。
pub fn command_in(dir: &Path, args: &[&str], password: Option<&str>) -> Result<String, CommandError> {
    let refused = |e: StartError| CommandError::Refused(e.to_string());
    let config = crate::Config::load(dir).map_err(refused)?;
    match Site::open(&config) {
        Ok(site) => command(&site, args, password),
        Err(e) if e.is_in_use() => match send(dir, args, password) {
            Ok(Reply { ok: true, text, .. }) => Ok(text),
            Ok(Reply { usage: true, text, .. }) => Err(CommandError::Usage(text)),
            Ok(Reply { text, .. }) => Err(CommandError::Refused(text)),
            Err(why) => Err(CommandError::Refused(format!("{e}，又联系不上它：{why}"))),
        },
        Err(e) => Err(refused(e)),
    }
}
