//! 警告日志：写到 stderr，同时交给正在收集的测试（design.md D13「日志收集器」）。
//!
//! 读存档时认不得的方块、物品这类不该让游戏停下、但要让人知道的事走这里。

use std::sync::Mutex;

/// 正在收集的人：(编号, 收到的警告)。并行的测试各收各的，但都能看到所有线程写的警告。
static TAPS: Mutex<Vec<(u64, Vec<String>)>> = Mutex::new(Vec::new());
static NEXT: Mutex<u64> = Mutex::new(0);

/// 写一条警告。
pub fn warn(msg: impl Into<String>) {
    let msg = msg.into();
    eprintln!("警告：{msg}");
    let mut taps = TAPS.lock().unwrap_or_else(|e| e.into_inner());
    for t in taps.iter_mut() {
        t.1.push(msg.clone());
    }
}

/// 从建好到丢掉之间写的全部警告（所有线程的）。测试用：并行的测试会看到别人的警告，
/// 所以断言按"有一条含某个名字"查，不按条数查。
pub struct Capture(u64);

impl Capture {
    pub fn start() -> Self {
        let id = {
            let mut n = NEXT.lock().unwrap_or_else(|e| e.into_inner());
            *n += 1;
            *n
        };
        TAPS.lock().unwrap_or_else(|e| e.into_inner()).push((id, Vec::new()));
        Self(id)
    }

    /// 到现在为止收到的警告。
    pub fn lines(&self) -> Vec<String> {
        let taps = TAPS.lock().unwrap_or_else(|e| e.into_inner());
        taps.iter().find(|t| t.0 == self.0).map(|t| t.1.clone()).unwrap_or_default()
    }

    /// 有没有一条警告含有 `s`。
    pub fn has(&self, s: &str) -> bool {
        self.lines().iter().any(|l| l.contains(s))
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        TAPS.lock().unwrap_or_else(|e| e.into_inner()).retain(|t| t.0 != self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_from_other_threads_until_dropped() {
        let c = Capture::start();
        warn("rmc-test 前");
        std::thread::spawn(|| warn("rmc-test 别的线程")).join().unwrap();
        assert!(c.has("rmc-test 前") && c.has("rmc-test 别的线程"));
        let later = Capture::start();
        drop(c);
        warn("rmc-test 后");
        assert!(later.has("rmc-test 后") && !later.has("rmc-test 前"));
    }
}
