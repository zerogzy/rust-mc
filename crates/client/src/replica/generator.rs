//! 自己生成地形（openspec 变更 gen-handshake，design.md D3）：服务器给了种子、两边的指纹一样时，在后台建好地形，
//! 放在这里等别的功能取用。服务端的那一半在 `server/src/world/recipe.rs`。

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use protocol::Received;
use protocol::game::chunk::ClientboundLevelGenerator;
use server::world::recipe::Here;
use world::LevelHeight;
use world::terrain_gen::Terrain;

#[derive(Default)]
enum State {
    /// 服务器没给种子。
    #[default]
    None,
    Building(Receiver<Result<Arc<Terrain>, String>>),
    Ready(Arc<Terrain>),
    Refused(String),
}

#[derive(Default)]
pub struct Generator {
    state: State,
    /// 本机生成地形用的东西；None = 这个客户端装着的。测试换成自己的。
    pub here: Option<Here>,
    /// 生成区块放在哪里做；None = 公共的线程池。
    pub pools: Option<Arc<jobs::Pools>>,
}

/// 这个客户端装着的：官方 jar、模组 jar 里的数据、模组。
fn installed() -> Here {
    let mods = crate::hooks::shared().mod_ids().iter().map(|id| id.to_string()).collect();
    Here { jar: crate::paths::jar(), packs: sim::commands::packs::Packs::open(None, None).paths(), mods }
}

impl Generator {
    /// 收一个包；不认的返回 false。
    pub fn packet(&mut self, p: &Received) -> bool {
        let Some(g) = p.get::<ClientboundLevelGenerator>() else { return false };
        // 只认第一次的：再来的不能叫客户端一遍遍地建
        if matches!(self.state, State::None) {
            let (here, g) = (self.here.clone().unwrap_or_else(installed), g.clone());
            let (tx, rx) = channel();
            std::thread::spawn(move || _ = tx.send(here.terrain(&g)));
            self.state = State::Building(rx);
        }
        true
    }

    /// 收后台建好的，`height` 是服务器说的世界高度。刚好在这一次有结果的返回建好了没有，要告诉服务器。
    pub fn poll(&mut self, height: Option<LevelHeight>) -> Option<bool> {
        let (State::Building(rx), Some(height)) = (&self.state, height) else { return None };
        let built = match rx.try_recv() {
            Ok(built) => built,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("建地形的线程出错了".into()),
        };
        self.state = match built {
            Ok(t) if t.height() == height => State::Ready(t),
            Ok(_) => State::Refused("生成器的高度和服务器的世界不一样".into()),
            Err(why) => State::Refused(why),
        };
        if let State::Refused(why) = &self.state {
            eprintln!("不自己生成地形，全由服务器发：{why}");
        }
        Some(matches!(self.state, State::Ready(_)))
    }

    /// 重新进游戏：从头来。
    pub fn reset(&mut self) {
        self.state = State::None;
    }

    /// 在后台做一件生成区块的事，先交的先做。
    pub fn spawn(&self, job: impl FnOnce() + Send + 'static) {
        match &self.pools {
            Some(p) => p.background.spawn_fifo(job),
            None => rayon::spawn_fifo(job),
        }
    }

    /// 和服务器一样的地形；还没建好、不能用的是 None。
    pub fn terrain(&self) -> Option<&Arc<Terrain>> {
        if let State::Ready(t) = &self.state { Some(t) } else { None }
    }

    /// 给了种子但不能用：为什么。
    pub fn refused(&self) -> Option<&str> {
        if let State::Refused(why) = &self.state { Some(why) } else { None }
    }

    /// 当作地形已经建好了。
    #[cfg(test)]
    pub fn set(&mut self, terrain: Arc<Terrain>) {
        self.state = State::Ready(terrain);
    }

    /// 服务器给过种子没有。
    pub fn offered(&self) -> bool {
        !matches!(self.state, State::None)
    }
}
