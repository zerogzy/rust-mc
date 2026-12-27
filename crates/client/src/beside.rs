//! 单人的服务端在自己的线程上（`--server-thread`，openspec 变更 server-thread D7）：进世界、每帧的来往、退世界。
//!
//! 这时单人走的就是连别人服务器的那条路：`Game` 是影子，挖、放、移动先预测，画面从副本读。只有这里写的几样不一样：
//! 光照、远景、地图的数据由服务端直接递过来（[`Extras`]），能暂停，退出时等它存完。

use crate::gui::menu::NewWorld;
use crate::replica::{Replica, chunk, deliver, down};
use crate::{App, hooks, paths, session, who};
use ::game::Game;
use ::game::access::Any;
use glam::DVec3;
use protocol::ClientConnection;
use server::integrated::{Extras, Opening, Started};
use server::world::StoreEdit;
use server::world::session::Place;
use server::{IntegratedServer, Lan, WorldSetup};
use sim::player::GameMode;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use world::lod::LodStreamer;
use world::stream::Streamer;

/// 服务端开好以后，等它说自己是谁、在哪，最多多久。只是防止卡死。
const LOGIN: Duration = Duration::from_secs(60);

/// 同进程、在自己线程上的服务端。丢掉时存盘、关掉。
pub struct Beside {
    server: IntegratedServer,
    extras: Receiver<Extras>,
    paused: bool,
}

impl Beside {
    pub fn new(server: IntegratedServer, extras: Receiver<Extras>) -> Beside {
        Beside { server, extras, paused: false }
    }

    /// 要不要停；变了才说。对局域网开放着的由服务端自己决定不停。
    pub fn pause(&mut self, on: bool) {
        if std::mem::replace(&mut self.paused, on) != on {
            self.server.pause(on);
        }
    }

    /// 这一帧的包都发了，叫它办。
    pub fn wake(&self) {
        self.server.wake();
    }

    /// 取出递过来的。要在收包之前取，收完包再用：里面说的列那时一定都到了。
    pub fn take(&self) -> Vec<Extras> {
        self.extras.try_iter().collect()
    }

    pub fn set_view(&self, view: i32, far: i32) {
        self.server.set_view(view, sim_radius(view), far);
    }

    /// 在服务端的线程上跑一段，等结果。平常的一帧里不许调，`scenario_beside.rs` 扫源码守着。
    pub fn on_server<R: Send + 'static>(&self, f: impl FnOnce(&mut Game, &mut StoreEdit) -> R + Send + 'static) -> Option<R> {
        self.server.with(f)
    }

    /// 同上，不等。
    pub fn post(&self, f: impl FnOnce(&mut Game, &mut StoreEdit) + Send + 'static) {
        self.server.post(f);
    }

    /// 存好、关掉，都做完了才返回。
    pub fn close(self) {
        self.server.close();
    }
}

fn sim_radius(view: i32) -> i32 {
    view.min(10)
}

/// 收包，等到知道自己是谁、在哪。
pub(crate) fn wait_login(server: &IntegratedServer, connection: &mut ClientConnection, replica: &mut Replica) -> Result<(), String> {
    let end = Instant::now() + LOGIN;
    loop {
        deliver(connection, replica);
        if let Some(why) = replica.lost.take() {
            return Err(why.to_string());
        }
        if replica.ready() {
            return Ok(());
        }
        if Instant::now() > end {
            return Err("服务端一直没有让玩家进到世界里".into());
        }
        server.wake();
        std::thread::sleep(Duration::from_millis(1));
    }
}

impl App {
    /// 开一个单人的世界，服务端在自己的线程上。`dir` = 存档的目录名，None 是不读写存档。
    pub(crate) fn start_beside(&mut self, new: Option<&NewWorld>, dir: Option<&str>) -> Result<(), String> {
        let hooks = hooks::shared();
        let login = self.gui.as_ref().and_then(|g| g.login.as_ref());
        let me = login.map_or_else(|| protocol::GameProfile::offline(sim::hooks::command::PLAYER_NAME), who);
        let lan = Lan::new(self.lan_options());
        let (preset, settings) = self.args.world();
        let bench = self.args.bench.is_some();
        let created = dir.is_none_or(|d| !paths::saves().join(d).join("world.json").exists());
        let mode = if bench { GameMode::Spectator } else { GameMode::Creative };
        let opening = Opening {
            setup: WorldSetup { hooks: hooks.clone(), jar: paths::jar(), pools: self.pools.clone(), words: self.gui.as_ref().map(|g| (*g.words()).clone()).unwrap_or_default() },
            saves: dir.map(|_| paths::saves()),
            dir_name: dir.unwrap_or_default().into(),
            new: new.map_or_else(
                || server::world::session::Create { name: dir.unwrap_or_default().into(), seed: self.args.seed, mode, allow_commands: !bench, preset: preset.into(), settings },
                session::create,
            ),
            extra_packs: session::EXTRA_PACKS.get().cloned().unwrap_or_default(),
            debug: Some(paths::debug()),
            place: match self.args.start {
                // 没给位置的先放着，知道地面多高了再挪，见下面
                at if bench => Place::Bench(at.unwrap_or([0.5, 150.0, 0.5, 0.0, 20.0])),
                Some(at) => Place::At(at),
                None => Place::Last,
            },
            time: self.args.time.or((created && new.is_none()).then_some(3000.0)),
            view: self.view,
            sim_radius: sim_radius(self.view),
            // 不问 `lod_reach`：手里的 `lod` 还是上一个世界的
            far: if self.lod_levels == 0 { 0 } else { world::lod::radius(((self.view - 1) * 16) as f32, self.lod_levels) as i32 },
            me,
            client: server::payloads::client_registry(&hooks, down)?,
            lan: Some(lan.clone()),
        };
        let Started { server, mut connection, extras, terrain, seed, name } = IntegratedServer::start(opening)?;
        if bench && self.args.start.is_none() {
            // 镜头放在地面上方
            let y = loop {
                match terrain.grounds(0, 0, 1, 1) {
                    Some(g) => break g[0].top.max(g[0].water) as f64 + self.args.eye,
                    None => std::thread::sleep(Duration::from_millis(50)),
                }
            };
            server.post(move |g, _| g.place(DVec3::new(0.5, y, 0.5), 0.0, 20.0));
        }
        // 面板上的倍速换世界不变
        let (speed, still) = (self.camera.game.time.speed, self.args.time.is_some()); // 权威的那一份
        server.post(move |g, _| (g.time.speed, g.time.paused) = (speed, still));
        let mut replica = Replica { chunk: chunk::Chunks::beside(terrain.height()), ..Default::default() };
        wait_login(&server, &mut connection, &mut replica)?;

        let mut o = self.shadow_world(self.view)?;
        (o.seed, o.name) = (seed, name);
        o.streamer = Streamer::beside(terrain.clone(), self.view, self.pools.clone());
        o.lod = LodStreamer::new(terrain.clone(), ((self.view - 1) * 16) as f32, self.lod_levels, self.pools.clone());
        o.terrain = terrain;
        o.camera.join(connection, replica);
        // 界面和暂停看它现在开没开放
        o.camera.game.lan.host = Some(Box::new(lan));
        o.camera.local.beside = Some(Beside::new(server, extras));
        self.map.reset(dir.map(|d| paths::saves().join(d)).as_deref());
        self.enter_world(o)
    }

    /// 递过来的用掉。它说的那些列已经收进来了。
    pub(crate) fn use_extras(&mut self, extras: Vec<Extras>) {
        for e in extras {
            self.streamer.give(e.lights, e.tops, e.edits);
            for (kind, value) in &e.payloads {
                self.camera.game.lv.hooks.handle_client_payload(*kind, value);
            }
            if let Some(net) = e.wires {
                self.camera.game.lv.wirenet = net;
            }
        }
    }

    /// 世界选项页显示的现值。只在玩家按下鼠标、键盘时问，不是每帧。
    pub(crate) fn world_options(&self) -> ::game::world_options::WorldOptions {
        let there = self.camera.local.beside.as_ref().and_then(|b| b.on_server(|g, _| g.world_options()));
        there.unwrap_or_else(|| self.camera.game.world_options())
    }

    /// 世界选项、游戏规则页上点了应用。
    pub(crate) fn on_world(&mut self, f: impl FnOnce(&mut Game, &mut Any) + Send + 'static) {
        match &self.camera.local.beside {
            Some(b) => b.post(move |g, w| f(g, &mut Any(w))),
            None => f(&mut self.camera.game, &mut Any(&mut crate::WorldEdit(&mut self.streamer, &self.lod))),
        }
    }
}
