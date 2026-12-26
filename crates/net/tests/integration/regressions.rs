//! 开发中修过的问题的复现测试。
use crate::common;

use std::time::{Duration, Instant};

use common::*;
use net::netsim::{Conditions, TcpRelay, UdpRelay};
use net::{Channel, Scheme};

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

/// 要关的时候网断了：原因是自己给的，不是超时。空闲超时比关闭时限短才看得出来。
#[test]
fn closing_on_a_dead_line_is_local() {
    for kind in NETWORK {
        let l = listen(server_config());
        let mut c = client_config();
        c.limits.idle_timeout = Duration::from_millis(800);
        let (udp, tcp);
        let (scheme, addr) = match kind {
            Kind::Quic => {
                udp = UdpRelay::start(l.quic_addr().unwrap(), Conditions::default()).unwrap();
                tcp = None;
                (Scheme::Quic, udp.addr())
            }
            _ => {
                let r = TcpRelay::start(l.ws_addr().unwrap(), Conditions::default()).unwrap();
                let a = r.addr();
                tcp = Some(r);
                udp = UdpRelay::start(l.quic_addr().unwrap(), Conditions::default()).unwrap();
                (Scheme::Ws, a)
            }
        };
        let client = connect_to(vec![target(scheme, addr.port())], c).unwrap();
        udp.set_blackhole(true);
        tcp.iter().for_each(|r| r.set_blackhole(true));
        send(&*client, Channel::Reliable(0), vec![1; 1000]);
        client.close("走了");
        assert_eq!(wait_closed(&*client), net::CloseReason::Local("走了".into()), "{kind:?}");
    }
}
