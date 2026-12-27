//! 渲染线程（openspec 变更 render-thread，design.md D1～D4、D7）：渲染器在这条线程上建、用、销毁，别的线程只发帧包和
//! 要回话的操作。这里不认识 Vulkan：画的一方是 [`Draw`]，测试用假的。

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// 等回话时隔多久处理一次窗口消息。
const PUMP: Duration = Duration::from_millis(1);

/// 画帧包的一方。不要求 `Send`：它从头到尾只在渲染线程上。
pub trait Draw: 'static {
    type Frame: Send + 'static;
    fn draw(&mut self, frame: Self::Frame) -> Result<(), String>;
}

enum Msg<D: Draw> {
    Frame(D::Frame),
    Call(Box<dyn FnOnce(&mut D) + Send>),
}

#[derive(Default)]
struct Shared {
    /// 有一包等着，还没被取走。
    waiting: AtomicBool,
    stop: AtomicBool,
    /// 渲染线程为什么停了。
    fault: Mutex<Option<String>>,
}

impl Shared {
    fn fault(&self) -> Option<String> {
        self.fault.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// 先出的错是原因，后面的不盖掉它。
    fn fail(&self, why: String) {
        self.fault.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert(why);
    }
}

pub struct RenderHandle<D: Draw> {
    /// None = 已经停了。
    to: Option<Sender<Msg<D>>>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    /// 等渲染线程的时候反复调：处理别的线程发给窗口的消息，不然两边互等（D4）。
    pump: Box<dyn Fn()>,
}

impl<D: Draw> RenderHandle<D> {
    /// `make` 在渲染线程上建渲染器。`wake` 在取走一包、出错的时候从渲染线程调。
    pub fn spawn(make: impl FnOnce() -> Result<D, String> + Send + 'static, wake: impl Fn() + Send + 'static, pump: impl Fn() + 'static) -> std::io::Result<Self> {
        let shared = Arc::<Shared>::default();
        let (to, from) = channel();
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("render".into()).spawn(move || {
            run(make, from, &s, &wake);
            wake();
        })?;
        Ok(Self { to: Some(to), shared, thread: Some(thread), pump: Box::new(pump) })
    }

    /// 能不能发下一包：没有包在等。
    pub fn ready(&self) -> bool {
        self.to.is_some() && !self.shared.waiting.load(Ordering::Acquire)
    }

    /// 渲染线程停了的原因。
    pub fn fault(&self) -> Option<String> {
        self.shared.fault()
    }

    /// 发一包；位子没空，或者渲染线程停了，原样还回来。
    pub fn send(&self, frame: D::Frame) -> Result<(), D::Frame> {
        let Some(to) = self.to.as_ref().filter(|_| self.ready()) else { return Err(frame) };
        self.shared.waiting.store(true, Ordering::Release);
        to.send(Msg::Frame(frame)).map_err(|e| match e.0 {
            Msg::Frame(f) => f,
            Msg::Call(_) => unreachable!("发的是帧包"),
        })
    }

    /// 在渲染线程上做 `f`，等它做完；排在已经发出的帧包后面。渲染线程停了时返回原因。
    pub fn call<R: Send + 'static>(&self, f: impl FnOnce(&mut D) -> R + Send + 'static) -> Result<R, String> {
        let (back, answer) = channel();
        if let Some(to) = &self.to {
            // 停了的话 `back` 跟着操作一起扔掉，下面马上知道
            let _ = to.send(Msg::Call(Box::new(move |d| _ = back.send(f(d)))));
        } else {
            drop(back);
        }
        loop {
            match answer.recv_timeout(PUMP) {
                Ok(r) => return Ok(r),
                Err(RecvTimeoutError::Timeout) => (self.pump)(),
                Err(RecvTimeoutError::Disconnected) => return Err(self.fault().unwrap_or_else(|| "渲染线程已经停了".into())),
            }
        }
    }

    /// 停下：等着的不画了，返回时渲染器已经销毁。
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        self.to = None;
        let Some(t) = self.thread.take() else { return };
        while !t.is_finished() {
            (self.pump)();
            std::thread::sleep(PUMP);
        }
        // 里面的 panic 都接住了，记在 `fault` 里
        let _ = t.join();
    }
}

impl<D: Draw> Drop for RenderHandle<D> {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 渲染线程做的事。返回时渲染器和没办的消息都已经扔掉。
fn run<D: Draw>(make: impl FnOnce() -> Result<D, String>, from: Receiver<Msg<D>>, shared: &Shared, wake: &impl Fn()) {
    let mut d = match guard(make) {
        Ok(d) => d,
        // `from` 在记下原因以后才扔：等回话的一方醒来时看得到原因
        Err(why) => return shared.fail(why),
    };
    while let Ok(m) = from.recv() {
        if shared.stop.load(Ordering::Acquire) {
            break;
        }
        let done = match m {
            Msg::Frame(f) => {
                shared.waiting.store(false, Ordering::Release);
                wake();
                guard(|| d.draw(f))
            }
            Msg::Call(f) => guard(|| {
                f(&mut d);
                Ok(())
            }),
        };
        if let Err(why) = done {
            shared.fail(why);
            // 先叫醒再销毁：销毁渲染器要等主线程放开后台在编的光影包
            wake();
            break;
        }
    }
    if let Err(why) = guard(move || {
        drop(d);
        Ok(())
    }) {
        shared.fail(why);
    }
}

/// panic 当成出错。
fn guard<R>(f: impl FnOnce() -> Result<R, String>) -> Result<R, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|p| Err(panic_text(&*p)))
}

fn panic_text(p: &(dyn Any + Send)) -> String {
    let text = p.downcast_ref::<&str>().copied().or_else(|| p.downcast_ref::<String>().map(String::as_str));
    format!("渲染线程 panic：{}", text.unwrap_or("没有说明"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::thread::ThreadId;

    /// 等一件应当发生的事最多等多久；正常是几毫秒。
    const PATIENCE: Duration = Duration::from_secs(10);

    type Log = Arc<Mutex<Vec<(String, ThreadId)>>>;

    /// 记下做了什么、在哪条线程上。`gate` 有值时每画一包先等放行。
    struct Fake {
        log: Log,
        gate: Option<Receiver<()>>,
        /// 每包画多久。
        slow: Duration,
        begun: Sender<u32>,
    }

    impl Fake {
        fn note(&self, what: impl Into<String>) {
            self.log.lock().unwrap().push((what.into(), std::thread::current().id()));
        }
    }

    impl Draw for Fake {
        type Frame = u32;
        fn draw(&mut self, n: u32) -> Result<(), String> {
            let _ = self.begun.send(n);
            if let Some(g) = &self.gate {
                let _ = g.recv_timeout(PATIENCE);
            }
            std::thread::sleep(self.slow);
            self.note(format!("帧 {n}"));
            match n {
                1000 => Err("画不了".into()),
                1001 => panic!("画着画着崩了"),
                _ => Ok(()),
            }
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.note("销毁");
        }
    }

    struct Stage {
        r: RenderHandle<Fake>,
        log: Log,
        open: Sender<()>,
        begun: Receiver<u32>,
        woken: Arc<AtomicUsize>,
    }

    fn start(gated: bool) -> Stage {
        let (log, woken) = (Log::default(), Arc::new(AtomicUsize::new(0)));
        let (open, gate) = channel();
        let (begun_to, begun) = channel();
        let (l, w) = (log.clone(), woken.clone());
        let make = move || {
            let f = Fake { log: l, gate: gated.then_some(gate), slow: Duration::ZERO, begun: begun_to };
            f.note("建");
            Ok(f)
        };
        let r = RenderHandle::spawn(make, move || _ = w.fetch_add(1, Ordering::SeqCst), || {}).unwrap();
        Stage { r, log, open, begun, woken }
    }

    impl Stage {
        /// 等到能发再发。
        fn send(&self, n: u32) {
            until(|| self.r.ready());
            self.r.send(n).expect("位子空着，应当发得出去");
        }

        fn names(&self) -> Vec<String> {
            self.log.lock().unwrap().iter().map(|l| l.0.clone()).collect()
        }
    }

    fn until(ok: impl Fn() -> bool) {
        let t = std::time::Instant::now();
        while !ok() {
            assert!(t.elapsed() < PATIENCE, "等了太久");
            std::thread::sleep(Duration::from_micros(100));
        }
    }

    // render-thread / 渲染线程独占渲染器 / 在自己的线程上建和销毁
    #[test]
    fn 在自己的线程上() {
        let mut s = start(false);
        (1..=3).for_each(|n| s.send(n));
        s.r.call(|_| ()).unwrap();
        s.r.stop();
        assert_eq!(s.names(), ["建", "帧 1", "帧 2", "帧 3", "销毁"]);
        let log = s.log.lock().unwrap();
        assert!(log.iter().all(|l| l.1 == log[0].1) && log[0].1 != std::thread::current().id());
    }

    // render-thread / 渲染线程独占渲染器 / 操作和帧包不乱序
    #[test]
    fn 操作和帧包不乱序() {
        let mut s = start(false);
        s.send(1);
        let got = s.r.call(|f| {
            f.note("操作");
            7
        });
        s.send(2);
        s.r.call(|_| ()).unwrap();
        s.r.stop();
        assert_eq!(got, Ok(7));
        assert_eq!(s.names(), ["建", "帧 1", "操作", "帧 2", "销毁"]);
    }

    // render-thread / 帧包不丢、不积压 / 渲染慢的时候
    #[test]
    fn 渲染慢的时候() {
        let s = start(true);
        s.send(1);
        assert_eq!(s.begun.recv_timeout(PATIENCE), Ok(1), "前提：正在画第 1 包");
        s.send(2);
        assert!(!s.r.ready());
        assert_eq!(s.r.send(3), Err(3), "第 2 包还等着，马上还回来");
        let woken = s.woken.load(Ordering::SeqCst);
        s.open.send(()).unwrap();
        assert_eq!(s.begun.recv_timeout(PATIENCE), Ok(2));
        assert!(s.r.ready(), "第 2 包取走了");
        assert_eq!(s.woken.load(Ordering::SeqCst), woken + 1, "叫醒一次");
        s.open.send(()).unwrap();
    }

    // render-thread / 帧包不丢、不积压 / 增量都传到
    #[test]
    fn 增量都传到() {
        let mut s = start(false);
        s.r.call(|f| f.slow = Duration::from_millis(1)).unwrap();
        (0..100).for_each(|n| s.send(n));
        s.r.call(|_| ()).unwrap();
        s.r.stop();
        let want: Vec<String> = (0..100).map(|n| format!("帧 {n}")).collect();
        assert_eq!(s.names()[1..101], want);
    }

    // render-thread / 出错和退出 / 渲染线程出错
    #[test]
    fn 出错() {
        for (n, why) in [(1000, "画不了"), (1001, "渲染线程 panic：画着画着崩了")] {
            let s = start(false);
            s.send(n);
            until(|| s.r.fault().is_some());
            assert_eq!(s.r.fault().as_deref(), Some(why));
            assert_eq!(s.r.call(|_| ()), Err(why.to_string()), "马上返回，不会一直等");
            until(|| s.names().last().unwrap() == "销毁");
        }
        let r = RenderHandle::<Fake>::spawn(|| Err("没有显卡".into()), || {}, || {}).unwrap();
        assert_eq!(r.call(|_| ()), Err("没有显卡".to_string()), "建不起来也一样");
    }

    // render-thread / 出错和退出 / 正常退出
    #[test]
    fn 正常退出() {
        let mut s = start(true);
        s.send(1);
        assert_eq!(s.begun.recv_timeout(PATIENCE), Ok(1), "前提：正在画第 1 包");
        s.send(2);
        s.open.send(()).unwrap();
        s.open.send(()).unwrap();
        s.r.stop();
        assert_eq!(s.names().last().unwrap(), "销毁", "停止返回时渲染器已经销毁");
        assert!(!s.r.ready() && s.r.fault().is_none());
    }
}
