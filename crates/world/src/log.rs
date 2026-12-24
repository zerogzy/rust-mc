//! 警告和错误日志：写到 stderr，同时交给正在收集的测试（design.md D13「日志收集器」）。
//!
//! 读存档时认不得的方块、物品这类不该让游戏停下、但要让人知道的事走 [`warn`]；
//! 马上要让游戏崩溃的（模组的事件处理器 panic，openspec 变更 vanilla-parity 的 design.md D1）走 [`error`]。

use std::sync::Mutex;

/// 正在收集的人：(编号, 收到的警告)。并行的测试各收各的，但都能看到所有线程写的警告。
static TAPS: Mutex<Vec<(u64, Vec<String>)>> = Mutex::new(Vec::new());
static NEXT: Mutex<u64> = Mutex::new(0);

/// 写一条警告。
pub fn warn(msg: impl Into<String>) {
    write("警告", msg.into());
}

/// 写一条警告；一样的话这个进程里只写一次（每种没有的生物、粒子只提醒一次，mod-effects-particles design.md D7、D9）。
pub fn warn_once(msg: impl Into<String>) {
    static SEEN: Mutex<std::collections::BTreeSet<String>> = Mutex::new(std::collections::BTreeSet::new());
    let msg = msg.into();
    if SEEN.lock().unwrap_or_else(|e| e.into_inner()).insert(msg.clone()) {
        warn(msg);
    }
}

/// 写一条错误。收集的测试和警告收在一起（[`Capture`] 不分级别）。
pub fn error(msg: impl Into<String>) {
    write("错误", msg.into());
}

fn write(level: &str, msg: String) {
    eprintln!("{level}：{msg}");
    let mut taps = TAPS.lock().unwrap_or_else(|e| e.into_inner());
    for t in taps.iter_mut() {
        t.1.push(msg.clone());
    }
}

/// 从建好到丢掉之间写的全部警告和错误（所有线程的）。测试用：并行的测试会看到别人的警告，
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

    #[test]
    fn captures_errors() {
        let c = Capture::start();
        error("rmc-test 错误");
        assert!(c.has("rmc-test 错误"));
    }
}
