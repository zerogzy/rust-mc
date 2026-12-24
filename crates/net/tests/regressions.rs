//! 开发中修过的问题的复现测试。
mod common;

use std::time::{Duration, Instant};

use common::*;

/// 没有待发消息时关闭，对端应当马上知道。原来 QUIC 有一半会白等 3 秒的关闭时限。
#[test]
fn idle_close_is_prompt() {
    for kind in NETWORK {
        for i in 0..20 {
            let p = pair(kind);
            let t = Instant::now();
            p.client.close("走了");
            assert_eq!(wait_closed(&*p.server), net::CloseReason::Remote("走了".into()));
            assert_eq!(wait_closed(&*p.client), net::CloseReason::Local("走了".into()));
            assert!(t.elapsed() < Duration::from_secs(1), "{kind:?} 第 {i} 次用了 {:?}", t.elapsed());
        }
    }
}

/// 刚连上就能查到 QUIC 的往返时间。原来要等后台任务跑起来。
#[test]
fn quic_rtt_is_there_at_once() {
    for _ in 0..50 {
        let p = pair(Kind::Quic);
        assert!(p.client.stats().rtt.is_some() && p.server.stats().rtt.is_some());
    }
}
