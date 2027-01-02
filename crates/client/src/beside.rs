//! 单人的服务端在自己的线程上（openspec 变更 server-thread D7、server-thread-default）：进世界、每帧的来往、退世界。
//!
//! 这时单人走的就是连别人服务器的那条路：`Game` 是影子，挖、放、移动先预测，画面从副本读。只有这里写的几样不一样：
//! 光照、远景、地图的数据由服务端直接递过来（[`Extras`]），能暂停，退出时等它存完。

use crate::camera::Controller;
use crate::gui::menu::NewWorld;
use crate::loading::{self, Cell};
use crate::replica::{Replica, chunk, deliver, down};
use crate::{App, hooks, paths, session};
use ::game::Game;
use ::game::access::Any;
use glam::DVec3;
use protocol::ClientConnection;
use server::integrated::{Extras, Opening, Started};
use server::world::StoreEdit;
use server::world::session::Place;
use server::{IntegratedServer, Lan, WorldSetup};
use sim::player::GameMode;
use sim::weather::Weather;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};
use world::lod::LodStreamer;
use world::stream::Streamer;
use world::terrain_gen::Terrain;

/// 服务端开好以后，等它说自己是谁、在哪，最多多久。只是防止卡死。
const LOGIN: Duration = Duration::from_secs(60);

/// 联机时还缺功能的模组：（编号，缺什么）。装着其中任何一个，单人就还在同一条线程上走，谁都不丢功能。
/// 补好一条就删一条；一个模组的几条都删了，装着它也走新路。现在一条也没有。
pub const GAPS: &[(&str, &str)] = &[];

/// `mods` 里有没有 `gaps`（平常是 [`GAPS`]）里的。
pub fn has_gap(gaps: &[(&str, &str)], mods: &[&str]) -> bool {
    gaps.iter().any(|(id, _)| mods.contains(id))
}

/// 同进程、在自己线程上的服务端。丢掉时存盘、关掉。
pub struct Beside {
    server: IntegratedServer,
    extras: Receiver<Extras>,
    paused: bool,
    /// 没给高度地传过去、服务端在找落脚的地方时先停在哪（[`Self::landing`]）。
    aloft: Option<DVec3>,
}

impl Beside {
    pub fn new(server: IntegratedServer, extras: Receiver<Extras>) -> Beside {
        Beside { server, extras, paused: false, aloft: None }
    }

    /// 要不要停；变了才说。对局域网开放着的由服务端自己决定不停。
    pub fn pause(&mut self, on: bool) {
        if std::mem::replace(&mut self.paused, on) != on {
            self.server.pause(on);
        }
    }

    /// 传送本人，由服务端挪。`y` 是 None 时落在地面上。
    pub fn teleport(&mut self, x: f64, y: Option<f64>, z: f64) {
        self.aloft = y.is_none().then_some(DVec3::new(x, Game::LANDING_Y, z));
        self.post(move |g, _| g.teleport(x, y, z));
    }

    /// `pos` 是传送以后临时停的地方，服务端还没找到落脚的地方：脚下是海时要找一会儿，这时不走刻，不然会往下掉。
    pub fn landing(&self, pos: DVec3) -> bool {
        self.aloft == Some(pos)
    }

    pub fn saving(&self) -> bool {
        self.server.saving()
    }

    /// 服务端最近一刻平均花多少纳秒、强制加载着几个区块（F3 用），不用等它。
    pub fn load(&self) -> [u64; 2] {
        self.server.load()
    }

    /// 这一帧的包都发了，叫它办。
    pub fn wake(&self) {
        self.server.wake();
    }

    /// 取出递过来的。要在收包之前取，收完包再用：里面说的列那时一定都到了。
    pub fn take(&self) -> Vec<Extras> {
        self.extras.try_iter().collect()
    }

    /// `sim` = 设置里的模拟距离。
    pub fn set_view(&self, view: i32, sim: i32, far: i32) {
        self.server.set_view(view, view.min(sim), far);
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

/// 开单人世界要的，从 `App` 里取好了；[`Plan::open`] 不碰 `App`，在哪条线程上跑都行。
pub(crate) struct Plan {
    opening: Opening,
    lan: Lan,
    dir: Option<String>,
    /// 刚新建的世界。
    new: bool,
    /// 跑分没给位置：镜头离地面多高。
    eye: Option<f64>,
    /// `--bench-view`：站到哪由它找（bench_view.rs）。
    view: Option<String>,
    /// 面板上的倍速、停不停。
    pace: (f64, bool),
}

/// 开好了，玩家也进去了，等 `App` 换过去。没人要就丢掉的话世界照样存好、关掉。
pub(crate) struct Ready {
    server: IntegratedServer,
    connection: ClientConnection,
    extras: Receiver<Extras>,
    terrain: Arc<Terrain>,
    replica: Replica,
    seed: i64,
    name: String,
    lan: Lan,
    dir: Option<String>,
    pub(crate) new: bool,
}

impl Plan {
    #[cfg(test)]
    pub(crate) fn plain(opening: Opening) -> Plan {
        let lan = Lan::new(server::LanOptions::new(opening.me.clone(), String::new()));
        Plan { opening, lan, dir: None, new: true, eye: None, view: None, pace: (1.0, false) }
    }

    /// 开世界，等到知道玩家在哪。大的世界要几秒。
    pub(crate) fn open(self) -> Result<Ready, String> {
        let Plan { mut opening, lan, dir, new, eye, view, pace } = self;
        if let Some(view) = view {
            // 开世界以前就定好：开了再传送，要等那边的区块生成完客户端才知道，加载、跑分已经在老地方开始了
            opening.place = Place::Bench(crate::bench_view::place(&opening, &view)?);
        }
        let Started { server, mut connection, extras, terrain, seed, name } = IntegratedServer::start(opening)?;
        if let Some(eye) = eye {
            // 镜头放在地面上方
            let y = loop {
                match terrain.grounds(0, 0, 1, 1) {
                    Some(g) => break g[0].top.max(g[0].water) as f64 + eye,
                    None => std::thread::sleep(Duration::from_millis(50)),
                }
            };
            server.post(move |g, _| g.place(DVec3::new(0.5, y, 0.5), 0.0, 20.0));
        }
        server.post(move |g, _| (g.time.speed, g.time.paused) = pace);
        if new {
            server.save(); // 马上落盘，世界列表里才看得到
        }
        let mut replica = Replica { chunk: chunk::Chunks::beside(terrain.height()), ..Default::default() };
        wait_login(&server, &mut connection, &mut replica)?;
        Ok(Ready { server, connection, extras, terrain, replica, seed, name, lan, dir, new })
    }

    /// 在另一条线程上开，马上返回。
    pub(crate) fn spawn(self) -> Result<Coming, String> {
        let (tell, inbox) = channel();
        std::thread::Builder::new()
            .name("open world".into())
            .spawn(move || _ = tell.send(self.open()))
            .map_err(|e| format!("开世界的线程起不来：{e}"))?;
        Ok(Coming(inbox))
    }
}

/// 正在另一条线程上开的世界。
pub(crate) struct Coming(Receiver<Result<Ready, String>>);

impl Coming {
    /// 开好了没有，不等；没好是 None。
    pub(crate) fn poll(&self) -> Option<Result<Ready, String>> {
        match self.0.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("开世界时出错了，见日志".into())),
        }
    }

    /// 不要了（退出游戏）：等它开完，存好、关掉。
    pub(crate) fn abandon(self) {
        if let Ok(Ok(r)) = self.0.recv() {
            r.server.close();
        }
    }
}

/// 从点开世界到放人进去（`loading.rs`）。
pub(crate) enum Loading {
    Opening { from: Instant, coming: Coming },
    Waiting(crate::loading::Wait),
}

impl App {
    /// 开一个单人的世界，服务端在自己的线程上；等它开好。`dir` = 存档的目录名，None 是不读写存档。
    pub(crate) fn start_beside(&mut self, new: Option<&NewWorld>, dir: Option<&str>) -> Result<(), String> {
        let ready = self.plan_beside(new, dir)?.open()?;
        self.enter_beside(ready)
    }

    /// 从菜单开：换成加载画面，世界在后台开，每帧由 [`Self::loading_frame`] 接着走。
    pub(crate) fn open_beside(&mut self, new: Option<&NewWorld>, dir: &str) -> Result<(), String> {
        let from = Instant::now();
        let coming = self.plan_beside(new, Some(dir))?.spawn()?;
        self.loading = Some(Loading::Opening { from, coming });
        if let Some(m) = self.menu.as_mut() {
            m.start_loading();
        }
        Ok(())
    }

    /// 加载画面开着时每帧走一次。
    pub(crate) fn loading_frame(&mut self, dt: f32) {
        let now = Instant::now();
        match self.loading.take() {
            None => return,
            Some(Loading::Opening { from, coming }) => match coming.poll() {
                None => self.loading = Some(Loading::Opening { from, coming }),
                Some(opened) => {
                    let entering = Instant::now();
                    let new = opened.as_ref().is_ok_and(|r| r.new);
                    // `enter_world` 会关掉菜单，加载画面还要留着
                    let menu = self.menu.take();
                    let entered = opened.and_then(|r| self.enter_beside(r));
                    self.menu = menu;
                    match entered {
                        Ok(()) => {
                            self.enter = Some((from.elapsed().as_secs_f32() * 1000.0, Instant::now()));
                            println!("换到开好的世界：{:.1} ms", entering.elapsed().as_secs_f32() * 1000.0);
                            self.loading = Some(Loading::Waiting(crate::loading::Wait::new(new, now)));
                        }
                        Err(e) => {
                            let t = self.gui.as_ref().map(|g| g.tr("selectWorld.unable_to_load")).unwrap_or_default();
                            if let Some(m) = self.menu.as_mut() {
                                m.failed_loading(t, e);
                            }
                            return;
                        }
                    }
                }
            },
            Some(Loading::Waiting(mut wait)) => {
                let drawable = self.feet_drawable();
                if wait.done(drawable, now) || self.camera.replica.lost.is_some() {
                    self.close_menu();
                    return;
                }
                self.loading = Some(Loading::Waiting(wait));
            }
        }
        let opened = matches!(self.loading, Some(Loading::Waiting(_)));
        let (around, cells) = if opened { self.loaded_map() } else { Default::default() };
        if let Some(m) = self.menu.as_mut() {
            m.loading.set(opened, around, cells);
            m.loading.advance(dt);
        }
    }

    /// 脚下那一列能画了没有，照 `LevelLoadTracker.WaitingForPlayerChunk.isReady`：旁观、死了、在世界高度以外的不等。
    fn feet_drawable(&self) -> bool {
        if !self.camera.replica.position.placed {
            return false;
        }
        let p = &self.camera.game.player;
        let h = self.streamer.height();
        let y = (p.pos.y + p.eye_height_target() as f64).floor() as i32;
        let (cx, cz) = self.camera.column();
        p.mode == GameMode::Spectator || p.vitals.health <= 0.0 || !h.contains(y) || self.streamer.meshed(cx, cz)
    }

    /// 加载画面上的小地图，和玩家周围 7×7 里到了几列。
    fn loaded_map(&self) -> (usize, Vec<Cell>) {
        let (cx, cz) = self.camera.column();
        let r = loading::RADIUS;
        let mut around = 0;
        let mut cells = Vec::with_capacity(((r * 2 + 1) * (r * 2 + 1)) as usize);
        for x in -r..=r {
            for z in -r..=r {
                let there = self.streamer.store.column_loaded((cx + x) * 16, (cz + z) * 16);
                let lit = there && self.streamer.lights.column(cx + x, cz + z).is_some();
                around += (there && x.abs().max(z.abs()) <= loading::AROUND) as usize;
                cells.push(if lit { Cell::Full } else if there { Cell::Built } else { Cell::Missing });
            }
        }
        (around, cells)
    }

    fn plan_beside(&mut self, new: Option<&NewWorld>, dir: Option<&str>) -> Result<Plan, String> {
        let hooks = hooks::shared();
        let me = self.me();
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
                || server::world::session::Create { name: dir.unwrap_or_default().into(), seed: self.args.seed, mode, allow_commands: !bench, difficulty: Default::default(), preset: preset.into(), settings },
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
            sim_radius: self.view.min(self.options.simulation_distance),
            // 不问 `lod_reach`：手里的 `lod` 还是上一个世界的
            far: if self.lod_levels == 0 { 0 } else { world::lod::radius(((self.view - 1) * 16) as f32, self.lod_levels) as i32 },
            me,
            client: server::payloads::client_registry(&hooks, down)?,
            lan: Some(lan.clone()),
        };
        Ok(Plan {
            opening,
            lan,
            dir: dir.map(str::to_string),
            new: new.is_some(),
            eye: (bench && self.args.start.is_none() && self.args.bench_view.is_none()).then_some(self.args.eye),
            view: self.args.bench_view.clone().filter(|_| self.args.start.is_none()),
            // 面板上的倍速换世界不变
            pace: (self.camera.game.time.speed, self.args.time.is_some()), // 权威的那一份
        })
    }

    /// 换到开好的世界。
    fn enter_beside(&mut self, ready: Ready) -> Result<(), String> {
        let Ready { server, connection, extras, terrain, replica, seed, name, lan, dir, .. } = ready;
        let mut o = session::shadow(self.view, &self.pools, &self.options, hooks::shared(), true);
        (o.seed, o.name) = (seed, name);
        o.streamer = Streamer::beside(terrain.clone(), self.view, self.pools.clone());
        o.lod = LodStreamer::new(terrain.clone(), ((self.view - 1) * 16) as f32, self.lod_levels, self.pools.clone());
        o.terrain = terrain;
        o.camera.join(connection, replica);
        // 服务端开世界时不知道房主的设置，连上了告诉它：别人看得到他的主手
        o.camera.apply_options(&self.options);
        // 界面和暂停看它现在开没开放
        o.camera.game.lan.host = Some(Box::new(lan));
        o.camera.local.beside = Some(Beside::new(server, extras));
        self.save_dir = dir.map(|d| paths::saves().join(d));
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
