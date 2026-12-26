//! 收到还没放的声音、粒子和别的一次性表现（openspec 变更 net-effects D5）。怎么读在 `server::effects`。

use crate::game::Show;
use crate::game::guns::shoot::Flying;
use protocol::Received;
use server::effects::{Effect, read};
use std::collections::VecDeque;

/// 攒着的最多多少件，多了丢最早的。平常当刻就放掉了，只有客户端不取的时候才会攒。
const MAX: usize = 4096;

#[derive(Default)]
pub struct Effects {
    shows: VecDeque<Show>,
    /// 飞着的榴弹、火箭、手雷现在的样子，没有新的是 None。
    missiles: Option<Vec<Flying>>,
}

impl Effects {
    /// 认不认这个包。读不出来的丢掉。
    pub fn packet(&mut self, p: &Received) -> bool {
        match read(p) {
            None => return false,
            Some(Ok(Effect::Show(s))) => {
                if self.shows.len() == MAX {
                    self.shows.pop_front();
                }
                self.shows.push_back(s);
            }
            Some(Ok(Effect::Missiles(m))) => self.missiles = Some(m),
            Some(Err(e)) => world::log::warn_once(format!("丢掉一个包：{}", e.0)),
        }
        true
    }

    /// 取走该放的，按收到的先后。
    pub fn take(&mut self) -> Vec<Show> {
        std::mem::take(&mut self.shows).into()
    }

    /// 取走飞行物的新样子。
    pub fn take_missiles(&mut self) -> Option<Vec<Flying>> {
        self.missiles.take()
    }
}
