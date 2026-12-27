//! 单人的服务端在自己的线程上（openspec 变更 server-thread D7、server-thread-default）：进世界、每帧的来往、退世界。
//!
//! 这时单人走的就是连别人服务器的那条路：`Game` 是影子，挖、放、移动先预测，画面从副本读。只有这里写的几样不一样：
//! 光照、远景、地图的数据由服务端直接递过来（[`Extras`]），能暂停，退出时等它存完。

use crate::camera::Controller;
use crate::gui::menu::NewWorld;
use crate::replica::{Replica, chunk, deliver, down};
use crate::{App, hooks, paths, session, who};
use ::game::Game;
use ::game::access::Any;
use glam::DVec3;
use protocol::ClientConnection;
use server::integrated::{Extras, Opening, Speakers, Started};
use server::world::StoreEdit;
use server::world::session::Place;
use server::{IntegratedServer, Lan, WorldSetup};
use sim::player::GameMode;
use sim::weather::Weather;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use world::lod::LodStreamer;
use world::stream::Streamer;

/// 服务端开好以后，等它说自己是谁、在哪，最多多久。只是防止卡死。
const LOGIN: Duration = Duration::from_secs(60);

/// 联机时还缺功能的模组：（编号，缺什么）。装着其中任何一个，单人就还在同一条线程上走，谁都不丢功能。
/// 补好一条就删一条；一个模组的几条都删了，装着它也走新路。细节在 `docs/待办.md`「模组联机时缺的」。
pub const GAPS: &[(&str, &str)] = &[
    // 椅子、沙发、马桶坐上去没有坐姿，人还能走
    ("refurbished_furniture", "坐姿"),
    // 扳手指着接线点不高亮，也没有连线预览
    ("refurbished_furniture", "接线点"),
    // 凳子、长椅、垃圾桶
    ("kaleidoscope_cookery", "坐姿"),
    // 厨具架快捷键总说找不到
    ("kaleidoscope_cookery", "厨具架"),
    // 酒馆的座位
    ("kaleidoscope_tavern", "坐姿"),
    // 工具箱、工程师手册、勘测结果右键打不开
    ("immersiveengineering", "随身界面"),
    // 电压表没有读数
    ("immersiveengineering", "电压表"),
    // 投影仪右键打不开
    ("immersivepetroleum", "随身界面"),
    // 指着蜂箱时的三行字总说 0 只
    ("farmers_dislikes", "蜂箱"),
    // 右键和按键打开的背包。debase 说已经做了，复查过再删
    ("sophisticatedbackpacks", "背包"),
    // 搬不起来。debase 说已经做了，复查过再删
    ("carryon", "搬东西"),
];

/// `mods` 里有没有联机时还缺功能的。
pub fn has_gap(mods: &[&str]) -> bool {
    GAPS.iter().any(|(id, _)| mods.contains(id))
}

/// 同进程、在自己线程上的服务端。丢掉时存盘、关掉。
pub struct Beside {
    server: IntegratedServer,
    extras: Receiver<Extras>,
    paused: bool,
    /// 世界里开着的电脑，放它们的声音用。
    pub speakers: Option<Speakers>,
}

impl Beside {
    pub fn new(server: IntegratedServer, extras: Receiver<Extras>) -> Beside {
        Beside { server, extras, paused: false, speakers: None }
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

/// 开发面板能改的时刻和天气。
#[derive(Clone)]
pub(crate) struct PanelWorld {
    pub time: ::game::time::Time,
    pub weather: Weather,
}

impl PanelWorld {
    /// 面板上显示、给它改的。
    pub fn of(c: &Controller) -> PanelWorld {
        let mut w = PanelWorld { time: c.game.time.clone(), weather: c.game.lv.weather.clone() }; // 权威的那一份
        if c.local.beside.is_some() {
            // 倍速和停没停只有面板改，影子里记着；别的看副本
            w.time.set(c.replica.level.clock.now());
            w.weather = c.replica.level.weather.clone();
        }
        w
    }

    /// 面板画完了，`old` 是画之前的。
    pub fn apply(self, old: &PanelWorld, c: &mut Controller) {
        if let Some(b) = &c.local.beside
            && let Some(f) = self.changes(old)
        {
            b.post(move |g, _| f(g));
        }
        (c.game.time, c.game.lv.weather) = (self.time, self.weather); // 权威的那一份
    }

    /// 和 `old` 比改了什么，照着改服务端的；没动过的不碰（画的时候服务端那边还在走）。没改是 None。
    fn changes(&self, old: &PanelWorld) -> Option<impl FnOnce(&mut Game) + Send + 'static> {
        let now = (self.time.now() != old.time.now()).then(|| self.time.now());
        let (speed, paused) = (self.time.speed, self.time.paused);
        let pace = (speed, paused) != (old.time.speed, old.time.paused);
        let sky = |w: &Weather| (w.raining, w.thundering, w.rain_time, w.thunder_time);
        let weather = (sky(&self.weather) != sky(&old.weather)).then(|| sky(&self.weather));
        (now.is_some() || pace || weather.is_some()).then(|| {
            move |g: &mut Game| {
                if let Some(t) = now {
                    g.time.set(t);
                }
                if pace {
                    (g.time.speed, g.time.paused) = (speed, paused);
                }
                if let Some((raining, thundering, rain_time, thunder_time)) = weather {
                    let w = &mut g.lv.weather; // 权威的那一份
                    (w.raining, w.thundering, w.rain_time, w.thunder_time) = (raining, thundering, rain_time, thunder_time);
                }
            }
        })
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
        if new.is_some() {
            server.save(); // 马上落盘，世界列表里才看得到
        }
        let mut replica = Replica { chunk: chunk::Chunks::beside(terrain.height()), ..Default::default() };
        wait_login(&server, &mut connection, &mut replica)?;

        let mut o = session::shadow(self.view, &self.pools, &self.options, hooks);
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
            self.camera.tips.extend(e.tips);
            if let Some(b) = self.camera.local.beside.as_mut().filter(|_| e.speakers.is_some()) {
                b.speakers = e.speakers;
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
