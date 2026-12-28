//! 收到还没放的声音、粒子和别的一次性表现（openspec 变更 net-effects D5）。怎么读在 `server::effects`。

use crate::game::Show;
use protocol::Received;
use server::effects::read;
use std::collections::VecDeque;

/// 攒着的最多多少件，多了丢最早的。平常当刻就放掉了，只有客户端不取的时候才会攒。
const MAX: usize = 4096;

#[derive(Default)]
pub struct Effects {
    shows: VecDeque<Show>,
}

impl Effects {
    /// 认不认这个包。读不出来的丢掉。
    pub fn packet(&mut self, p: &Received) -> bool {
        match read(p) {
            None => return false,
            Some(Ok(s)) => {
                if self.shows.len() == MAX {
                    self.shows.pop_front();
                }
                self.shows.push_back(s);
            }
            Some(Err(e)) => world::log::warn_once(format!("丢掉一个包：{}", e.0)),
        }
        true
    }

    /// 取走该放的，按收到的先后。
    pub fn take(&mut self) -> Vec<Show> {
        std::mem::take(&mut self.shows).into()
    }
}
