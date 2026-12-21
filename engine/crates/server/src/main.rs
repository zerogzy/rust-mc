//! 专用服务器骨架（M0 只有固定 20 TPS 的主循环和 tick 耗时统计，没有玩法、没有网络）。
//!
//! 用法：server [--ticks N]   跑 N 个 tick 后打印统计退出；不给就一直跑，每 10 秒打印一次。

use std::time::{Duration, Instant};

const TPS: u32 = 20;

fn main() {
    profile::init();
    let mut max_ticks: Option<u64> = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--ticks" {
            max_ticks = it.next().and_then(|s| s.parse().ok());
        }
    }

    let topo = jobs::topology();
    jobs::pin_current_thread(&topo, &topo.performance);
    let pools = jobs::build_pools(&topo);
    println!("服务器启动：{} TPS，fast 池 {} 线程，background 池 {} 线程", TPS, pools.fast_threads, pools.background_threads);

    let step = Duration::from_secs(1) / TPS;
    let mut next = Instant::now();
    let mut tick: u64 = 0;
    let mut stats = profile::FrameStats::with_capacity(TPS as usize * 10);
    let mut report_at = Instant::now() + Duration::from_secs(10);

    loop {
        let start = Instant::now();
        {
            profile::zone!("tick");
            // 以后：处理网络包 → 世界逻辑 → 发送改动。
        }
        stats.push_frame(start.elapsed().as_secs_f32() * 1000.0);
        profile::frame_mark();
        tick += 1;

        if max_ticks.is_some_and(|m| tick >= m) {
            println!("{} 个 tick，tick 耗时 ms：{:?}", tick, stats.summary().frame);
            return;
        }
        if Instant::now() >= report_at {
            println!("tick {tick}，最近 10 秒 tick 耗时 ms：{:?}", stats.summary().frame);
            stats.clear();
            report_at += Duration::from_secs(10);
        }

        next += step;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else if now - next > step * 10 {
            // 落后太多就别追了，避免卡一下之后连续狂跑。
            next = now;
        }
    }
}
