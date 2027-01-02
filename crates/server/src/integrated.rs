//! 单人的服务端在自己的线程上（openspec 变更 server-thread）。照 26.3 `IntegratedServer`、`MinecraftServer.runServer`。
//!
//! 世界（`Game`、区块、光照、存档）都在那个线程里，外面只有句柄 [`IntegratedServer`]；本地玩家经内存连接进来，和连别人的
//! 服务器走同一条路。

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use game::Game;
use protocol::{ClientConnection, Component, GameProfile, NetworkRegistry};
use sim::hooks::PayloadValue;
use sim::hooks::command::Text;
use sim::mob::PLAYER;
use sim::player::GameMode;
use sim::tech::wire::Net;
use world::BlockId;
use world::chunks::ColumnEdits;
use world::lights::{LIGHT_WINDOW, Lit, in_light_window};
use world::terrain_gen::Terrain;
use world::wire::View;

use crate::chat;
use crate::dedicated::WorldSetup;
use crate::dedicated::level::Level;
use crate::lan::{Lan, MAX_PLAYERS};
use crate::level_server::Server;
use crate::play;
use crate::world::StoreEdit;
use crate::world::session::{Create, Place};

/// 落后超过这么久就跳过去，不追。和专用服务器一样。
const MAX_BEHIND: Duration = Duration::from_secs(2);
/// 停着的时候多久看一次有没有局域网的包。本地玩家的由 [`IntegratedServer::wake`] 叫醒。
const IDLE: Duration = Duration::from_millis(50);
/// 等着重算的光照时多久看一次。
const LIGHT: Duration = Duration::from_millis(1);
/// 改过的列最多多久递一次；地图自己也要攒 0.7 秒以上才重画。
const EDITS: Duration = Duration::from_secs(1);

/// 开世界要的。
pub struct Opening {
    pub setup: WorldSetup,
    /// 放存档的目录；None = 不读写存档。
    pub saves: Option<PathBuf>,
    /// 世界的目录名。
    pub dir_name: String,
    /// 没有存档时照它新建。
    pub new: Create,
    /// 结构另外从这些包读。
    pub extra_packs: Vec<PathBuf>,
    /// `debug` 命令写报告的目录。
    pub debug: Option<PathBuf>,
    /// 房主站在哪。
    pub place: Place,
    /// 一天里的时刻；None = 存档里的。
    pub time: Option<f64>,
    /// 加载多远（区块）。
    pub view: i32,
    pub sim_radius: i32,
    /// 远景画到多远（格），0 = 没有。
    pub far: i32,
    pub me: GameProfile,
    /// 客户端那头的消息登记表（[`crate::payloads::client_registry`]）。
    pub client: Arc<NetworkRegistry>,
    /// 对局域网开放时用的；None = 开放不了。客户端留一份，看现在开没开放。
    pub lan: Option<Lan>,
}

/// 连别人的服务器时没有、单人不能丢的几样，不进协议（design.md D4）。
///
/// 总在它对应的包发出去以后才放进通道：客户端先把通道里的取出来，再收包，最后用取出来的，用的时候列就都在了。
#[derive(Default)]
pub struct Extras {
    /// 本人那个光照窗口里新算好的光照，画面直接用，不另算。
    pub lights: Vec<Lit>,
    /// 远景要的地表变化：(x, z, 最高方块 y, 方块)。
    pub tops: Vec<(i32, i32, i32, BlockId)>,
    /// 改过的列现在的全部改动，地图用。开世界时给一遍全部的，之后最多一秒一次。
    pub edits: Vec<((i32, i32), Arc<ColumnEdits>)>,
    /// 模组发给本人的消息：第几种、内容。
    pub payloads: Vec<(usize, PayloadValue)>,
    /// 沉浸工程的电线变了：现在的整张网，画线用。
    pub wires: Option<Net>,
}

impl Extras {
    pub fn is_empty(&self) -> bool {
        self.lights.is_empty() && self.tops.is_empty() && self.edits.is_empty() && self.payloads.is_empty() && self.wires.is_none()
    }
}

/// 开好的世界，客户端那边要的。
pub struct Started {
    pub server: IntegratedServer,
    /// 已经在游戏阶段，`login` 和第一次传送在路上。
    pub connection: ClientConnection,
    pub extras: Receiver<Extras>,
    pub terrain: Arc<Terrain>,
    pub seed: i64,
    pub name: String,
}

type Job = Box<dyn FnOnce(&mut Game, &mut StoreEdit) + Send>;

enum Order {
    /// 本地玩家发了包。
    Wake,
    Pause(bool),
    /// 加载多远、模拟多远、远景画到多远。
    View(i32, i32, i32),
    Save,
    Run(Job),
    Stop,
}

/// 服务端线程的句柄。丢掉等于 [`Self::close`]。
pub struct IntegratedServer {
    saving: Arc<AtomicBool>,
    orders: Sender<Order>,
    thread: Option<JoinHandle<()>>,
    load: Load,
}

/// 每刻记一次：最近一刻平均花多少纳秒、强制加载着几个区块。
type Load = Arc<[AtomicU64; 2]>;

impl IntegratedServer {
    /// 在新的线程上开世界，等它开好。开不了时返回原因，线程已经结束。
    pub fn start(opening: Opening) -> Result<Started, String> {
        let (orders, inbox) = channel();
        let (tell, opened) = channel();
        let wake = orders.clone();
        let thread = std::thread::Builder::new()
            .name("server".into())
            .spawn(move || {
                let (mut world, first) = match World::open(opening) {
                    Ok(x) => x,
                    Err(why) => {
                        let _ = tell.send(Err(why));
                        return;
                    }
                };
                if let Some(t) = world.level.game.lv.hooks.tasks() {
                    t.on_wake(Box::new(move || _ = wake.send(Order::Wake)));
                }
                // 等的人不在了就不用跑
                if tell.send(Ok(first)).is_ok() {
                    world.run(&inbox);
                }
            })
            .map_err(|e| format!("服务端的线程起不来：{e}"))?;
        let first = opened.recv().unwrap_or_else(|_| Err("开世界时出错了，见日志".into()));
        match first {
            Ok(First { connection, extras, saving, load, terrain, seed, name }) => Ok(Started { server: IntegratedServer { orders, thread: Some(thread), saving, load }, connection, extras, terrain, seed, name }),
            Err(why) => {
                let _ = thread.join();
                Err(why)
            }
        }
    }

    /// 线程出错结束了的，说什么都没有用；客户端从连接断开知道。
    fn order(&self, order: Order) {
        let _ = self.orders.send(order);
    }

    /// 本地玩家发了包，叫它马上办，不等下一刻。每帧发完一次调一次就够。
    pub fn wake(&self) {
        self.order(Order::Wake);
    }

    pub fn saving(&self) -> bool {
        self.saving.load(Ordering::Relaxed)
    }

    /// 最近一刻平均花多少纳秒、强制加载着几个区块。不等服务端，一帧里随便调。
    pub fn load(&self) -> [u64; 2] {
        [0, 1].map(|i| self.load[i].load(Ordering::Relaxed))
    }

    /// 菜单开着，停不停。对局域网开放着的不停。
    pub fn pause(&self, on: bool) {
        self.order(Order::Pause(on));
    }

    /// 改了视距，三个数和 [`Opening`] 里的一样。
    pub fn set_view(&self, view: i32, sim_radius: i32, far: i32) {
        self.order(Order::View(view, sim_radius, far));
    }

    pub fn save(&self) {
        self.order(Order::Save);
    }

    /// 在服务端线程上跑一段，等结果。只给测试视图、摆场景和试玩用：要等那边手上的一刻走完，平常的一帧里不许调。
    /// None = 那边已经出错结束了。
    pub fn with<R: Send + 'static>(&self, f: impl FnOnce(&mut Game, &mut StoreEdit) -> R + Send + 'static) -> Option<R> {
        let (tell, result) = channel();
        self.order(Order::Run(Box::new(move |g, w| _ = tell.send(f(g, w)))));
        result.recv().ok()
    }

    /// 同 [`Self::with`]，不等。给玩家点一下才有的事用（应用世界选项）。
    pub fn post(&self, f: impl FnOnce(&mut Game, &mut StoreEdit) + Send + 'static) {
        self.order(Order::Run(Box::new(f)));
    }

    /// 断开来客、存盘、结束线程，都做完了才返回。
    pub fn close(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.order(Order::Stop);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for IntegratedServer {
    fn drop(&mut self) {
        self.stop();
    }
}

struct First {
    saving: Arc<AtomicBool>,
    connection: ClientConnection,
    extras: Receiver<Extras>,
    load: Load,
    terrain: Arc<Terrain>,
    seed: i64,
    name: String,
}

struct World {
    load: Load,
    level: Level,
    server: Server,
    extras: Sender<Extras>,
    /// 递过光照的那个窗口的中心。
    window: Option<(i32, i32)>,
    /// 上一次递改过的列是什么时候。
    edits_at: Instant,
    /// 递过第几版电线（[`Net::version`]）；0 是一根都没有，和客户端开头的一样。
    wires: u64,
    /// 客户端要停。
    asked: bool,
    /// 真的停着。
    paused: bool,
    save_failed: bool,
}

impl World {
    fn open(o: Opening) -> Result<(World, First), String> {
        let mut level = Level::host(&o)?;
        let (mut server, connection) = Server::embedded_apart(o.me, &o.setup.hooks, o.client)?;
        // 给来客的，和专用服务器一样；本地玩家的地形直接递过去
        server.chunks.offer = level.recipe.take().map(crate::world::recipe::Offer::new);
        if let Some(lan) = o.lan {
            lan.set_world(level.name());
            server.lan = Some(lan.clone());
            level.game.lan.host = Some(Box::new(lan));
        }
        let mode = level.game.body_of(PLAYER).map_or(GameMode::Survival, |p| p.mode);
        for p in &server.players {
            let _ = p.connection.send(play::login(PLAYER, mode, &level.game.lv, false, MAX_PLAYERS as i32, level.view, level.game.sim_radius, false));
        }
        let (extras, inlet) = channel();
        let edits: Vec<_> = level.edit.store.edits().iter().map(|(c, e)| (*c, e.clone())).collect();
        let _ = extras.send(Extras { edits, ..Default::default() });
        let load = Load::default();
        let first = First { saving: level.saving_flag(), connection, extras: inlet, load: load.clone(), terrain: level.edit.store.terrain().clone(), seed: level.seed(), name: level.name().into() };
        Ok((World { load, level, server, extras, window: None, edits_at: Instant::now(), wires: 0, asked: false, paused: false, save_failed: false }, first))
    }

    /// 跑到叫停或者出错。
    fn run(&mut self, inbox: &Receiver<Order>) {
        let ended = catch_unwind(AssertUnwindSafe(|| {
            self.serve(inbox);
            self.finish();
        }));
        if let Err(e) = ended {
            // 世界可能只改了一半，不再存；上一次交给后台写的让它写完
            let why = format!("单人的服务端出错了：{}", message(&*e));
            eprintln!("{why}");
            for p in &self.server.players {
                p.connection.disconnect(Component::literal(why.clone()));
            }
            self.level.abandon();
        }
    }

    fn serve(&mut self, inbox: &Receiver<Order>) {
        let mut next = Instant::now();
        loop {
            // 没到点就等，等的时候来了包当场办（`MinecraftServer.waitUntilNextTick`）
            let mut wait = if self.paused { IDLE } else { next.saturating_duration_since(Instant::now()) };
            // 改了方块，光照正在后台算：算好就递，客户端拿着新的网格在等它
            let relighting = self.level.edit.lights().relighting();
            if relighting {
                wait = wait.min(LIGHT);
            }
            let mut order = match inbox.recv_timeout(wait) {
                Ok(o) => Some(o),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            let mut between = order.is_some() || self.paused || relighting;
            while let Some(o) = order {
                match o {
                    Order::Wake => {}
                    Order::Pause(on) => self.asked = on,
                    Order::View(view, sim_radius, far) => self.level.set_view(view, sim_radius, far),
                    Order::Save => self.level.save(),
                    Order::Run(f) => f(&mut self.level.game, &mut self.level.edit),
                    Order::Stop => return,
                }
                order = inbox.try_recv().ok();
            }
            let now = Instant::now();
            let stop = self.asked && self.level.game.lan.port().is_none();
            if stop != self.paused {
                self.paused = stop;
                if stop {
                    self.level.save();
                } else {
                    // 停着的那些刻不补
                    next = now;
                }
            }
            let mut ticked = false;
            if !self.paused && now >= next {
                self.tick();
                (between, ticked) = (false, true);
                next += Duration::from_secs_f64(self.level.game.lv.tick.seconds_per_tick());
                let now = Instant::now();
                if now > next + MAX_BEHIND {
                    eprintln!("世界跟不上了：落后 {} 毫秒，跳过去", (now - next).as_millis());
                    next = now;
                }
            }
            // 模组排着的事，停着也办；停着的时候没有下一刻要赶
            let deadline = match (self.paused, ticked) {
                (true, _) => Instant::now() + IDLE,
                (false, true) => self.level.game.tasks_until(next),
                (false, false) => next,
            };
            between |= self.level.game.run_mod_tasks(&mut self.level.edit, deadline);
            if between {
                self.between();
            }
        }
    }

    /// 收包、进出、办请求。
    fn arrive(&mut self) {
        self.server.receive_embedded(&mut self.level.game);
        self.level.admit(&mut self.server);
        self.server.requests_embedded(&mut self.level.game, &mut self.level.edit);
    }

    /// 两刻之间：办掉到了的包，改了什么当场发回去；生成好的列、算好的光照也不等下一刻。
    fn between(&mut self) {
        self.arrive();
        self.level.again();
        let Level { game, edit, .. } = &mut self.level;
        self.server.chat(game);
        self.server.effects(game, None, edit);
        self.server.send_changes(game);
        self.send_chunks(false);
        self.send_extras();
    }

    fn tick(&mut self) {
        self.arrive();
        self.level.tick(0, true);
        let lv = &self.level.game.lv;
        self.load[0].store(lv.tick.average_nanos(), Ordering::Relaxed);
        self.load[1].store(lv.forceloads.len() as u64, Ordering::Relaxed);
        // 冲刺完了说结果（`ServerTickRateManager.finishTickSprint`）
        if let Some((per_second, per_tick)) = self.level.game.lv.tick.report.take() {
            let args = vec![Text::Literal(per_second.to_string()), Text::Literal(per_tick)];
            let line = chat::system(chat::component(&Text::TranslatableWith { key: "commands.tick.sprint.report".into(), args }));
            for p in self.server.players.iter().filter(|p| p.connection.is_memory_connection()) {
                let _ = p.connection.send(line.clone());
            }
        }
        let failed = self.level.save_failed();
        if failed && !self.save_failed {
            eprintln!("世界没有存成，下次存盘再写");
        }
        self.save_failed = failed;
        let Level { game, edit, round, .. } = &mut self.level;
        self.server.chat(game);
        self.server.effects_of(game, round, edit);
        self.server.foresee(game, round.ran, edit);
        self.server.send(game);
        self.server.send_positions(game);
        self.send_chunks(true);
        let Level { game, edit, opened, .. } = &mut self.level;
        self.server.send_block_entities(&game.lv, &edit.store);
        self.server.open_pages(game, std::mem::take(opened), |p| edit.store.block(p.x, p.y, p.z).unwrap_or(world::AIR));
        self.send_extras();
    }

    /// 要在这一轮的包都发完以后调，见 [`Extras`]。
    fn send_extras(&mut self) {
        let edit = &mut self.level.edit;
        let mut e = Extras {
            lights: edit.take_lit(),
            tops: std::mem::take(&mut edit.store.top_changes),
            payloads: std::mem::take(&mut self.server.to_local),
            ..Default::default()
        };
        let net = &self.level.game.lv.wirenet;
        if std::mem::replace(&mut self.wires, net.version) != net.version {
            e.wires = Some(net.clone());
        }
        if let Some(center) = edit.store.center() {
            // 来客那边的不要
            e.lights.retain(|l| in_light_window(center, l.col));
            let was = self.window.replace(center);
            if was != Some(center) {
                // 走进来客的窗口：那里早就算好了，不会再算一遍
                let h = LIGHT_WINDOW / 2;
                let window = (-h..h).flat_map(|z| (-h..h).map(move |x| (center.0 + x, center.1 + z)));
                for c in window.filter(|c| !was.is_some_and(|w| in_light_window(w, *c))) {
                    if !e.lights.iter().any(|l| l.col == c) {
                        e.lights.extend(edit.lights().lit(c));
                    }
                }
            }
        }
        // 他拿着的时候再改，那一列的改动要抄一份，所以不每刻递
        if !edit.store.touched.is_empty() && self.edits_at.elapsed() >= EDITS {
            self.edits_at = Instant::now();
            let touched = std::mem::take(&mut edit.store.touched);
            e.edits.extend(touched.into_iter().filter_map(|c| Some((c, edit.store.edits().get(&c)?.clone()))));
        }
        if !e.is_empty() {
            let _ = self.extras.send(e);
        }
    }

    /// `due` = 走过一刻了，来客这一刻还能再收一批。
    fn send_chunks(&mut self, due: bool) {
        let Level { game, edit, .. } = &mut self.level;
        let guests = self.server.guest_views(game, guest_view(edit.store.view()));
        let mine = match edit.store.center().filter(|_| !guests.is_empty()) {
            // 半径 0 = 加载着的全给他
            None => View { center: (0, 0), radius: 0 },
            // 加载着的不会更远
            Some(center) => View { center, radius: edit.store.view() + 2 },
        };
        self.server.chunks.due = due;
        self.server.send_chunks(&mut edit.store, |p| match p.connection.is_memory_connection() {
            true => Some(mine),
            false => guests.iter().find(|g| Some(g.0) == p.id).map(|g| g.1),
        });
    }

    /// 模组排着的事先办完；来客先走（写好各自的存档），再存盘，等写完。
    fn finish(&mut self) {
        self.level.game.finish_mod_tasks(&mut self.level.edit);
        self.level.game.unpublish();
        self.server.receive_embedded(&mut self.level.game);
        self.level.admit(&mut self.server);
        self.level.close();
    }
}

/// 来客最多看多远：仓库按圆加载，圆角的方要比它小一圈。
pub(crate) fn guest_view(view: i32) -> i32 {
    (view - 1).max(2)
}

fn message(e: &(dyn Any + Send)) -> &str {
    e.downcast_ref::<String>().map(String::as_str).or_else(|| e.downcast_ref::<&str>().copied()).unwrap_or("原因不明")
}
