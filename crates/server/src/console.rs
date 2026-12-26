//! 从标准输入读命令。

use std::io::BufRead;
use std::sync::mpsc::{Receiver, channel};

/// 后台线程读到的行。输入关了以后就再也没有新的行，服务器照常跑（原版也是）。
pub struct Console(Receiver<String>);

impl Console {
    pub fn stdin() -> Console {
        Console::new(std::io::BufReader::new(std::io::stdin()))
    }

    pub fn new(mut input: impl BufRead + Send + 'static) -> Console {
        let (tx, rx) = channel();
        // 线程可能一直停在读输入上，进程退出时跟着结束，不用等它
        std::thread::Builder::new()
            .name("Server console handler".into())
            .spawn(move || {
                let mut line = Vec::new();
                // 按字节读：不是 UTF-8 的一行换掉坏字符，不能让整个控制台停掉
                while matches!(input.read_until(b'\n', &mut line), Ok(n) if n > 0) {
                    if tx.send(String::from_utf8_lossy(&line).trim().to_owned()).is_err() {
                        break;
                    }
                    line.clear();
                }
            })
            .expect("起不了控制台线程");
        Console(rx)
    }

    /// 已经读到的下一行。
    pub fn next_line(&self) -> Option<String> {
        self.0.try_recv().ok()
    }
}
