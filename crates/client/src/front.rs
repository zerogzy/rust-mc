//! 主线程和客户端逻辑线程的交接（openspec 变更 render-thread，design.md D8）。
//!
//! 主线程上只有 [`Front`]：winit 的事件循环，收到事件打上时刻就发走，再替逻辑线程做两件只有它能做的事（建窗口、结束事件循环）。
//! 它从不等逻辑线程：逻辑线程有的窗口调用会等主线程做完（抓鼠标、挪光标），两边都等就死了。
//! 逻辑线程上是原来的整个客户端，拿着 [`Line`]。

use crate::late::Mouse;
use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowAttributes, WindowId};

/// 逻辑线程的栈：和主线程一样大（`build.rs` 的 /STACK），原来都在主线程上跑。
const STACK: usize = 8 << 20;

/// 发给逻辑线程的。
#[derive(Debug)]
pub enum Event {
    Window(WindowEvent),
    /// 鼠标动了多少，和到达的时刻。[`Mouse`] 里已经加过。
    Moved([f64; 2], Instant),
    /// 渲染线程取走了一包，或者停了。
    Drawn,
}

/// 请主线程做的。
pub enum Ask {
    Window(Box<WindowAttributes>, Sender<Result<Window, String>>),
    /// `--test-mouse` 的假位移，和真的走同一条路。
    Mouse(f64, Instant),
    Quit,
}

/// 逻辑线程自己的"该退出了"。
#[derive(Default)]
pub struct Quit(Cell<bool>);

impl Quit {
    pub fn exit(&self) {
        self.0.set(true);
    }

    pub fn asked(&self) -> bool {
        self.0.get()
    }
}

/// 主线程这一头。
pub struct Front {
    to: Sender<Event>,
    mouse: Arc<Mouse>,
    /// 忙了多少纳秒，逻辑线程每帧取走。
    busy: Arc<AtomicU64>,
}

/// 逻辑线程这一头。
pub struct Line {
    pub from: Receiver<Event>,
    to: Sender<Event>,
    pub mouse: Arc<Mouse>,
    busy: Arc<AtomicU64>,
    ask: Option<EventLoopProxy<Ask>>,
}

/// 接好的两头。`ask` 没有就是测试，没有真的事件循环。
pub fn pair(ask: Option<EventLoopProxy<Ask>>) -> (Front, Line) {
    let (to, from) = channel();
    let (mouse, busy) = (Arc::<Mouse>::default(), Arc::<AtomicU64>::default());
    (Front { to: to.clone(), mouse: mouse.clone(), busy: busy.clone() }, Line { from, to, mouse, busy, ask })
}

impl Front {
    /// 逻辑线程已经停了就算了，事件循环马上也会结束。
    fn send(&self, e: Event) {
        let _ = self.to.send(e);
    }

    pub fn window(&self, e: WindowEvent) {
        // 重画由逻辑线程自己安排
        if !matches!(e, WindowEvent::RedrawRequested) {
            self.send(Event::Window(e));
        }
    }

    pub fn moved(&self, [dx, dy]: [f64; 2], at: Instant) {
        // 先加再发：逻辑线程用过的不会比累计的多
        self.mouse.add(dx, dy, at);
        self.send(Event::Moved([dx, dy], at));
    }

    fn timed(&self, f: impl FnOnce(&Self)) {
        let from = Instant::now();
        f(self);
        self.busy.fetch_add(from.elapsed().as_nanos() as u64, Relaxed);
    }
}

impl ApplicationHandler<Ask> for Front {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, e: WindowEvent) {
        self.timed(|f| f.window(e));
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, e: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = e {
            self.timed(|f| f.moved(delta.into(), Instant::now()));
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, ask: Ask) {
        match ask {
            Ask::Window(attrs, back) => _ = back.send(el.create_window(*attrs).map_err(|e| e.to_string())),
            Ask::Mouse(dx, at) => self.timed(|f| f.moved([dx, 0.0], at)),
            Ask::Quit => el.exit(),
        }
    }
}

impl Line {
    fn ask(&self, a: Ask) -> Result<(), String> {
        let gone = || "窗口线程已经停了".to_string();
        self.ask.as_ref().ok_or_else(gone)?.send_event(a).map_err(|_| gone())
    }

    /// 请主线程建窗口，等它建好。
    pub fn open_window(&self, attrs: WindowAttributes) -> Result<Window, String> {
        let (back, got) = channel();
        self.ask(Ask::Window(Box::new(attrs), back))?;
        got.recv().map_err(|_| "窗口线程已经停了".to_string())?
    }

    /// 从别的线程叫醒逻辑线程。
    pub fn waker(&self) -> impl Fn() + Send + use<> {
        let to = self.to.clone();
        move || _ = to.send(Event::Drawn)
    }

    /// 送假鼠标位移用的。
    pub fn proxy(&self) -> Option<EventLoopProxy<Ask>> {
        self.ask.clone()
    }

    /// 上次问过以后主线程忙了多久。
    pub fn take_busy(&self) -> Duration {
        Duration::from_nanos(self.busy.swap(0, Relaxed))
    }
}

/// 逻辑线程不管怎么结束（退出、出错、panic），都让主线程的事件循环跟着结束。
struct EndLoop(EventLoopProxy<Ask>);

impl Drop for EndLoop {
    fn drop(&mut self) {
        let _ = self.0.send_event(Ask::Quit);
    }
}

/// 在逻辑线程上跑 `client`，这条线程（要是主线程）收事件，直到它结束。返回 `client` 的结果；它 panic 就接着往外抛。
pub fn run(client: impl FnOnce(Line) -> Result<(), String> + Send + 'static) -> Result<(), String> {
    let event_loop = EventLoop::with_user_event().build().map_err(|e| format!("创建事件循环失败：{e}"))?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let (mut front, line) = pair(Some(proxy.clone()));
    let logic = std::thread::Builder::new()
        .name("client".into())
        .stack_size(STACK)
        .spawn(move || {
            let _end = EndLoop(proxy);
            client(line)
        })
        .map_err(|e| format!("开不了客户端线程：{e}"))?;
    event_loop.run_app(&mut front).map_err(|e| format!("事件循环出错：{e}"))?;
    // 原因 panic 的时候已经打印过，这里只为了退出码不变
    logic.join().unwrap_or_else(|p| std::panic::resume_unwind(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::event::Ime;

    // render-thread / 主线程只收事件 / 逻辑卡住时窗口还有反应
    #[test]
    fn 逻辑卡住时窗口还有反应() {
        const STUCK: Duration = Duration::from_secs(2);
        let (front, line) = pair(None);
        let (began, begin) = channel();
        let logic = std::thread::spawn(move || {
            began.send(()).unwrap();
            // 一帧卡住
            std::thread::sleep(STUCK);
            let mut got = Vec::new();
            while let Ok(e) = line.from.recv_timeout(Duration::from_secs(10)) {
                match e {
                    Event::Window(WindowEvent::CloseRequested) => break,
                    Event::Window(WindowEvent::Ime(Ime::Commit(s))) => got.push(s),
                    Event::Moved([x, _], _) => got.push(format!("动 {x}")),
                    e => panic!("没发过 {e:?}"),
                }
            }
            (got, line.mouse.total())
        });
        begin.recv().unwrap();
        let from = Instant::now();
        let mut want = Vec::new();
        for i in 0..1000 {
            front.window(WindowEvent::Ime(Ime::Commit(i.to_string())));
            front.window(WindowEvent::RedrawRequested);
            front.moved([i as f64, 0.0], Instant::now());
            want.extend([i.to_string(), format!("动 {i}")]);
        }
        assert_eq!(front.mouse.total(), [499_500.0, 0.0], "鼠标累计当场就有");
        assert!(from.elapsed() < STUCK / 2, "转发不等逻辑线程，用了 {:?}", from.elapsed());
        front.window(WindowEvent::CloseRequested);
        let (got, total) = logic.join().unwrap();
        assert_eq!(got, want, "一个不少，次序不变");
        assert_eq!(total, [499_500.0, 0.0]);
    }
}
