//! 远程控制台（RCON）。照 `server/rcon/thread/RconThread`、`RconClient`、`PktUtils`。
//!
//! 和原版不同：不另起线程，服务器每刻收发一次；包按长度切，拆成几段或几个连在一起到的都认（原版会断开）；
//! 连接数有上限，一直不报密码的会断开。

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

const AUTH: i32 = 3;
const EXEC: i32 = 2;
const RESPONSE: i32 = 0;
const AUTH_RESPONSE: i32 = 2;

/// 一个包除了开头的长度最多多少字节：原版一次最多读 1460 字节。
const MAX_PACKET: usize = 1456;
/// 一条回答最多多少个字，更长的分几条。
const MAX_ANSWER: usize = 4096;
const MAX_CLIENTS: usize = 32;
/// 连上以后多久之内要报对密码。
const AUTH_TIMEOUT: Duration = Duration::from_secs(10);
/// 对方不取回答，积到这么多就先不办他的命令。
const MAX_OUTPUT: usize = 1 << 20;
/// 一刻里从一个连接最多读多少。
const MAX_INPUT: usize = 64 * 1024;

pub(super) struct Rcon {
    listener: TcpListener,
    password: String,
    clients: Vec<Remote>,
}

struct Remote {
    stream: TcpStream,
    since: Instant,
    authed: bool,
    input: Vec<u8>,
    output: Vec<u8>,
}

impl Rcon {
    pub fn listen(addr: SocketAddr, password: &str) -> std::io::Result<Rcon> {
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;
        Ok(Rcon { listener, password: password.to_owned(), clients: Vec::new() })
    }

    pub fn addr(&self) -> Option<SocketAddr> {
        self.listener.local_addr().ok()
    }

    /// 收、办、答。`run` 执行一行命令，返回要回给对方的字。
    pub fn poll(&mut self, mut run: impl FnMut(&str) -> String) {
        for _ in 0..MAX_CLIENTS {
            let Ok((stream, _)) = self.listener.accept() else { break };
            if self.clients.len() < MAX_CLIENTS && stream.set_nonblocking(true).is_ok() {
                let _ = stream.set_nodelay(true);
                self.clients.push(Remote { stream, since: Instant::now(), authed: false, input: Vec::new(), output: Vec::new() });
            }
        }
        let password = &self.password;
        self.clients.retain_mut(|c| c.poll(password, &mut run).unwrap_or(false));
    }
}

impl Remote {
    /// 返回还留不留着；`Err` 是对方乱发或线路断了。
    fn poll(&mut self, password: &str, run: &mut impl FnMut(&str) -> String) -> std::io::Result<bool> {
        let mut open = true;
        let mut buf = [0; 4096];
        while self.input.len() < MAX_INPUT {
            match self.stream.read(&mut buf) {
                Ok(0) => {
                    open = false;
                    break;
                }
                Ok(n) => self.input.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        while self.output.len() < MAX_OUTPUT
            && let Some((id, kind, text)) = take_packet(&mut self.input)?
        {
            match kind {
                EXEC if self.authed => self.answer(id, &run(&text)),
                EXEC => self.send(-1, AUTH_RESPONSE, ""),
                AUTH => {
                    self.authed = !text.is_empty() && text == password;
                    self.send(if self.authed { id } else { -1 }, AUTH_RESPONSE, "");
                }
                kind => self.answer(id, &format!("Unknown request {kind:x}")),
            }
        }
        while !self.output.is_empty() {
            match self.stream.write(&self.output) {
                Ok(n) => drop(self.output.drain(..n)),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        Ok((open || !self.output.is_empty()) && (self.authed || self.since.elapsed() < AUTH_TIMEOUT))
    }

    fn send(&mut self, id: i32, kind: i32, text: &str) {
        let len = text.len() as i32 + 10;
        for n in [len, id, kind] {
            self.output.extend_from_slice(&n.to_le_bytes());
        }
        self.output.extend_from_slice(text.as_bytes());
        self.output.extend_from_slice(&[0, 0]);
    }

    /// 空的也回一条。
    fn answer(&mut self, id: i32, mut text: &str) {
        loop {
            let end = text.char_indices().nth(MAX_ANSWER).map_or(text.len(), |(i, _)| i);
            self.send(id, RESPONSE, &text[..end]);
            text = &text[end..];
            if text.is_empty() {
                return;
            }
        }
    }
}

/// 取出一个完整的包：编号、种类、文字。还没收全是 None。
fn take_packet(input: &mut Vec<u8>) -> std::io::Result<Option<(i32, i32, String)>> {
    let Some(len) = input.first_chunk::<4>() else { return Ok(None) };
    let len = usize::try_from(i32::from_le_bytes(*len)).unwrap_or(usize::MAX);
    if !(8..=MAX_PACKET).contains(&len) {
        return Err(std::io::ErrorKind::InvalidData.into());
    }
    if input.len() < 4 + len {
        return Ok(None);
    }
    let packet: Vec<u8> = input.drain(..4 + len).skip(4).collect();
    let int = |at: usize| i32::from_le_bytes(packet[at..at + 4].try_into().expect("四个字节"));
    // 到第一个 0 为止；没有 0 的话最后一个字节也不算（`stringFromByteArray`）
    let body = &packet[8..];
    let end = body.iter().position(|b| *b == 0).unwrap_or(body.len().saturating_sub(1));
    Ok(Some((int(0), int(4), String::from_utf8_lossy(&body[..end]).into_owned())))
}
