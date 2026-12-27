//! 看门狗：一刻走得太久就当死机，写报告、结束程序，好让外面的脚本重开。照 `ServerWatchdog`。

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::clock;
use crate::lists::Date;

/// 正常退出卡住时最多再等多久。
const MAX_SHUTDOWN_TIME: Duration = Duration::from_secs(10);

/// 服务器线程报进度，看门狗来看。
#[derive(Default)]
pub(super) struct Progress(Mutex<Doing>);

#[derive(Clone, Default)]
struct Doing {
    /// 这一刻本该什么时候开始；还没跑起来是 None。
    due: Option<Instant>,
    stage: &'static str,
    command: String,
}

impl Progress {
    pub fn due(&self, at: Instant) {
        self.0.lock().unwrap().due = Some(at);
    }

    /// 接着做什么，写进报告里。
    pub fn stage(&self, stage: &'static str) {
        self.0.lock().unwrap().stage = stage;
    }

    /// 控制台、远程控制台最后一条命令。
    pub fn command(&self, line: &str) {
        let mut doing = self.0.lock().unwrap();
        (doing.stage, doing.command) = ("执行控制台的命令", line.to_owned());
    }
}

/// 丢掉就不看了。
pub(super) struct Watchdog {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watchdog {
    /// 落后超过 `max` 时调 `trip` 一次，给它报告。
    pub fn start(progress: Arc<Progress>, max: Duration, trip: impl FnOnce(String) + Send + 'static) -> Watchdog {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("Server Watchdog".into())
            .spawn(move || {
                while !stopped.load(Ordering::Acquire) {
                    let doing = progress.0.lock().unwrap().clone();
                    let late = doing.due.map_or(Duration::ZERO, |due| due.elapsed());
                    if late > max {
                        return trip(report(&doing, late));
                    }
                    std::thread::park_timeout((max - late).max(Duration::from_millis(1)));
                }
            })
            .expect("起不了看门狗线程");
        Watchdog { stop, thread: Some(thread) }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

fn report(doing: &Doing, late: Duration) -> String {
    let command = if doing.command.is_empty() { "（没有）" } else { &doing.command };
    format!(
        "---- 服务器崩溃报告 ----\n\n时间：{}\n说明：看门狗：一刻走了 {:.2} 秒还没走完，当成死机\n版本：{}\n系统：{} {}\n\n卡在：{}\n控制台最后一条命令：{command}\n",
        Date::now().format(),
        late.as_secs_f64(),
        protocol::GAME_VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        doing.stage,
    )
}

/// 写 `crash-reports/crash-<时间>-server.txt`，返回写到哪了。
fn save(dir: &Path, report: &str) -> std::io::Result<PathBuf> {
    let dir = dir.join("crash-reports");
    std::fs::create_dir_all(&dir)?;
    // `2026-12-27 17:20:00 +0800` → `2026-12-27_17.20.00`
    let time: String = Date::now().format().chars().take(19).map(|c| if c == ' ' { '_' } else if c == ':' { '.' } else { c }).collect();
    let path = dir.join(format!("crash-{time}-server.txt"));
    std::fs::write(&path, report)?;
    Ok(path)
}

/// 写报告、结束整个程序，退出码 1。世界不再存：服务器线程正卡着，手里的东西可能只改了一半。
pub(super) fn crash(dir: &Path, report: &str) -> ! {
    // 先安排好：下面写日志、退出都可能被卡着的线程挡住
    std::thread::spawn(|| {
        std::thread::sleep(MAX_SHUTDOWN_TIME);
        std::process::abort();
    });
    let saved = match save(dir, report) {
        Ok(path) => format!("报告在 {}", path.display()),
        Err(e) => format!("报告写不了：{e}"),
    };
    println!("[{}] [Server Watchdog/FATAL]: 一刻走得太久，当成死机了，强行结束服务器。{saved}\n{report}", clock());
    std::process::exit(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    /// dedicated-server / 看门狗：按时走的不管，停下以后报一次。
    #[test]
    fn trips_only_when_late() {
        let progress = Arc::new(Progress::default());
        let (tx, rx) = channel();
        let max = Duration::from_secs(2);
        let watchdog = Watchdog::start(progress.clone(), max, move |r| tx.send(r).unwrap());
        // 还没跑起来不算晚；跑起来以后每次都推后
        for _ in 0..20 {
            assert!(rx.recv_timeout(Duration::from_millis(5)).is_err(), "没有晚就报了");
            progress.due(Instant::now());
        }
        progress.command("fill 很大");
        let start = Instant::now();
        let report = rx.recv_timeout(Duration::from_secs(20)).expect("一直没有报");
        assert!(start.elapsed() > max / 2, "报得太早");
        assert!(report.contains("执行控制台的命令") && report.contains("fill 很大"), "{report}");
        drop(watchdog);
    }

    #[test]
    fn stops_at_once_when_dropped() {
        let progress = Arc::new(Progress::default());
        progress.due(Instant::now());
        let start = Instant::now();
        drop(Watchdog::start(progress, Duration::from_secs(600), |_| panic!("不该报")));
        assert!(start.elapsed() < Duration::from_secs(60), "停不下来");
    }
}
