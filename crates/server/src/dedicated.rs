//! 把配置、名单、连接和世界接在一起。照 `DedicatedServer`、`MinecraftServer`。

mod accounts;
mod commands;
pub(crate) mod level;
mod query;
mod rcon;
mod resource_pack;
mod watchdog;

use std::fmt;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use account::AccountServer;
use ::game::{Client, Game};
use net::{Bytes, Identity, Net, NetConfig, QuicBind, ServerConfig, WsBind};
use protocol::game::chat::*;
use protocol::game::chunk::{ServerboundChunkBatchReceived, ServerboundLevelChunkWanted, ServerboundLevelFar, ServerboundLevelGeneratorReady, ServerboundLevelSketchWanted};
use protocol::game::login::{ClientboundLogin, CommonPlayerSpawnInfo};
use protocol::game::types::GameType;
use protocol::status::{MAX_FAVICON, MAX_PLAYER_SAMPLE, StatusPlayers, StatusVersion};
use protocol::*;
use sim::commands::Me;
use sim::player::GameMode;
use world::BlockId;
use world::id::Identifier;

use self::accounts::{Accounts, EMBEDDED, Note};
use self::level::{Level, Step};
pub use self::level::WorldSetup;
use self::query::Query;
use self::rcon::Rcon;
use self::watchdog::{Progress, Watchdog};
use crate::Server;
use crate::chat;
use crate::console::Console;
use crate::limits::Limits;
use crate::name_cache::NameCache;
use crate::players::PlayerList;
use crate::properties::DedicatedServerProperties;
use crate::words::{self, Words};
use crate::world::recipe::Offer;

/// 证书和私钥，两段 PEM 写在一个文件里。
const IDENTITY_FILE: &str = "rmc-identity.pem";
/// 多久把各人的延迟发给所有人一次，照 `PlayerList.SEND_PLAYER_INFO_INTERVAL`。
const LATENCY_INTERVAL: u32 = 600;
/// 没有人取走的日志最多留多少行。
const MAX_LOG_LINES: usize = 1000;
/// 落后超过这么多就不追了，照 `MinecraftServer.OVERLOADED_THRESHOLD` 的意思。
const MAX_BEHIND: Duration = Duration::from_secs(2);
/// 关服时最多等多久让断开的原因送到。
const STOP_LINGER: Duration = Duration::from_secs(3);

/// 测试要调的，程序里用默认值。
#[derive(Clone, Debug)]
pub struct Tuning {
    pub timeouts: Timeouts,
    pub tick: Duration,
    /// 空的照配置文件的 `player-idle-timeout`。
    pub idle_timeout: Option<Duration>,
    /// 日志写到标准输出；不写的积着，用 [`DedicatedServer::log_lines`] 取。
    pub log: bool,
    /// `rcon.port`、`query.port` 写 0 时由系统分配；平时照原版，0 是写错了。
    pub any_port: bool,
}

impl Default for Tuning {
    fn default() -> Self {
        Tuning { timeouts: Timeouts::default(), tick: Duration::from_millis(50), idle_timeout: None, log: true, any_port: false }
    }
}

/// 起不来的原因。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartError(pub String);

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StartError {}

/// 名单命令、登录检查、状态要的那几样。[`Server::players`] 里也有连接：登录检查时它正被借着，看不到。
struct Online {
    connection: ConnectionHandle,
    profile: GameProfile,
    /// 在 `Game` 里的编号，也是实体编号。
    id: u32,
    allows_listing: bool,
    last_action: Instant,
}

/// 除了连接和世界以外的全部状态。单独一个类型是因为收包、执行命令时要和那两样分开借。
struct State {
    dir: PathBuf,
    properties: DedicatedServerProperties,
    player_list: PlayerList,
    names: NameCache,
    account_server: Option<Arc<AccountServer>>,
    /// 自己带着的账号服务器（`rmc-account-server=embedded`）。
    accounts: Option<Accounts>,
    /// 语言键怎么说，和 `Game` 里的是同一份。
    words: Arc<Words>,
    /// 自动存盘开着没有（`save-off`）。
    auto_save: bool,
    /// 有命令要存世界。
    save_world: bool,
    /// 已经说过世界存不了，好了以后再坏才再说。
    save_failed: bool,
    /// 命令要停服务器，到这时候停。
    stop_at: Option<Instant>,
    data: Arc<ServerData>,
    /// `data` 里的注册表是照哪一份对话框、附魔做的。
    given: (Arc<sim::commands::dialog::Dialogs>, Arc<sim::enchantment::Enchantments>),
    favicon: Option<Bytes>,
    /// 按进来的先后。
    online: Vec<Online>,
    idle_timeout: Option<Duration>,
    ticks: u32,
    /// 还没有结果的那次检查，见 [`check_account_server`]。
    account_check: Option<Receiver<Option<String>>>,
    print_log: bool,
    log: Vec<String>,
}

pub struct DedicatedServer {
    // 先丢 server 里的 listener 再丢 net，次序就是写的次序
    server: Server,
    level: Level,
    state: State,
    tick: Duration,
    fingerprint: String,
    running: bool,
    rcon: Option<Rcon>,
    query: Option<Query>,
    progress: Arc<Progress>,
    /// 只有 [`Self::run`] 里才有。
    watchdog: Option<Watchdog>,
    /// 上一刻各段花了多久，按做的先后（openspec 变更 parallel-tick 1.1）。
    laps: profile::Laps,
    _net: Net,
}

impl DedicatedServer {
    /// 读 `dir` 下的 `server.properties`、四个名单和证书，没有的生成，开始监听，再打开 `level-name` 那个世界。
    pub fn start(dir: &Path, tuning: Tuning, setup: WorldSetup) -> Result<DedicatedServer, StartError> {
        let (properties, warnings) = DedicatedServerProperties::load(&dir.join("server.properties"))
            .map_err(|e| StartError(format!("server.properties 读不了：{e}")))?;
        let player_list = PlayerList::load(dir, properties.white_list);
        let identity = load_identity(&dir.join(IDENTITY_FILE))?;
        let fingerprint = identity.fingerprint().to_string();

        // 起不来就整个不起：退回离线模式会让人冒名
        let accounts = if properties.online_mode && properties.rmc_account_server == EMBEDDED {
            if tuning.log {
                println!("[{}] [Server thread/INFO]: 正在启动账号服务器，第一次要生成私钥，可能要十几秒", clock());
            }
            Some(Accounts::start(dir).map_err(|e| StartError(format!("账号服务器起不来：{e}")))?)
        } else {
            None
        };

        let address = |port| resolve(&properties.server_ip, port);
        let mut config = ServerConfig::new(HANDSHAKE_VERSION);
        config.limits.idle_timeout = config.limits.idle_timeout.min(tuning.timeouts.read);
        // 满员由登录检查管，那里才知道谁能绕过；这里只防连接太多
        config.max_connections += properties.max_players.max(0) as usize;
        config.max_connections_per_ip = usize::try_from(properties.rmc_max_connections_per_ip).ok().filter(|&n| n > 0);
        if properties.rmc_quic {
            config.quic = Some(QuicBind { addr: address(properties.server_port)?, identity });
        }
        if let Some(port) = properties.rmc_websocket_port {
            let mut ws = WsBind::new(address(port)?);
            ws.path = properties.rmc_websocket_path.clone();
            ws.trusted_proxies = properties.rmc_trusted_proxies.clone();
            ws.real_ip_header = properties.rmc_real_ip_header.clone();
            config.ws = Some(ws);
        }
        if config.quic.is_none() && config.ws.is_none() {
            return Err(StartError("rmc-quic 和 rmc-websocket-port 都关了，没有办法连进来".into()));
        }
        let net = Net::new(NetConfig::server()).map_err(|e| StartError(format!("网络起不来：{e}")))?;
        let listener = net.listen(config).map_err(|e| {
            StartError(format!("端口绑不上（是不是已经开着一个服务器？）：{e}"))
        })?;

        let account_root = accounts.as_ref().map_or_else(|| properties.rmc_account_server.clone(), Accounts::root);
        let account_server = (properties.online_mode && !account_root.is_empty()).then(|| Arc::new(AccountServer::new(&account_root)));
        let options = ServerOptions {
            verifier: account_server.clone().map(|a| a as Arc<dyn SessionVerifier>),
            prevent_proxy_connections: properties.prevent_proxy_connections,
            accepts_transfers: properties.accepts_transfers,
            max_players: properties.max_players.max(0) as usize,
            timeouts: tuning.timeouts,
            ..Default::default()
        };
        let idle = Duration::from_secs(properties.player_idle_timeout.max(0) as u64 * 60);
        // 端口绑上了才碰世界，照原版的次序：同一个目录开第二个服务器时不会动到它
        let (level, level_warnings) =
            Level::open(dir, &properties, &setup).map_err(|e| StartError(format!("世界 {} 打不开：{e}", properties.level_name)))?;
        let (resource_pack, pack_warnings) = resource_pack::info(&properties);
        let mut state = State {
            dir: dir.to_owned(),
            given: (level.game.cmd.engine.dialogs().clone(), level.game.cmd.engine.enchantments().clone()),
            data: Arc::new(ServerData { brand: "rust-mc".into(), registries: crate::sync::registries(&level.game.cmd.engine, &level.game.lv.kind), resource_pack, ..Default::default() }),
            player_list,
            names: NameCache::load(dir.join("usercache.json")),
            account_server: account_server.clone(),
            accounts,
            words: level.game.cmd.words.clone(),
            auto_save: true,
            save_world: false,
            save_failed: false,
            stop_at: None,
            online: Vec::new(),
            idle_timeout: tuning.idle_timeout.or(Some(idle)).filter(|d| !d.is_zero()),
            ticks: 0,
            account_check: account_server.map(check_account_server),
            print_log: tuning.log,
            log: Vec::new(),
            favicon: None,
            properties,
        };
        state.info(format!("启动服务器，版本 {GAME_VERSION}"));
        warnings.into_iter().chain(level_warnings).chain(pack_warnings).for_each(|w| state.warn(w));
        state.info(format!("打开世界 {}，种子 {}", state.properties.level_name, level.seed()));
        match load_icon(&dir.join("server-icon.png")) {
            Ok(icon) => state.favicon = icon,
            Err(why) => state.warn(why),
        }
        state.log_list_warnings();
        if state.properties.white_list && state.player_list.whitelist.is_empty() && state.player_list.ops.is_empty() {
            state.warn("白名单开着但是空的，现在谁都进不来：往 whitelist.json 加人，或者把 white-list 改成 false".into());
        }
        for note in state.accounts.as_ref().map(Accounts::notes).unwrap_or_default() {
            match note {
                Note::Info(text) => state.info(text),
                Note::Warn(text) => state.warn(text),
            }
        }
        match (state.properties.online_mode, account_root.is_empty()) {
            (true, false) => state.info(format!("进来的人要在账号服务器 {account_root} 登录过")),
            (true, true) => state.warn(
                "online-mode=true，但是没有写账号服务器（rmc-account-server）：照离线模式跑，谁都能用任何名字进来".into(),
            ),
            (false, _) => state.warn("离线模式：谁都能用任何名字进来，要验证账号就把 online-mode 改成 true".into()),
        }
        if let Some(a) = listener.quic_addr() {
            state.info(format!("QUIC 听 {a}，证书指纹 {fingerprint}"));
        }
        if let Some(a) = listener.ws_addr() {
            state.info(format!("WebSocket 听 {a}，路径 {}", state.properties.rmc_websocket_path));
        }
        // 照原版：开不了只警告，服务器照常跑
        let query = state.properties.enable_query.then(|| state.open_query(tuning.any_port)).flatten();
        let rcon = state.properties.enable_rcon.then(|| state.open_rcon(tuning.any_port)).flatten();
        let mut server = Server::with_mods(listener, options, &setup.hooks).map_err(|e| StartError(e.to_string()))?;
        server.broadcast = Some(state.properties.entity_broadcast_range_percentage);
        server.limits = Limits {
            chat: state.properties.chat_spam_threshold_seconds,
            command: state.properties.command_spam_threshold_seconds,
            packets: state.properties.rate_limit,
        };
        let mut level = level;
        if state.properties.rmc_share_seed {
            server.chunks.offer = level.recipe.take().map(Offer::new);
            if server.chunks.offer.is_none() {
                state.warn("rmc-share-seed=true，但是这个世界不能只凭种子算出来：种子不发，区块都由服务器发".into());
            }
        }
        Ok(DedicatedServer {
            server,
            level,
            state,
            tick: tuning.tick,
            fingerprint,
            running: true,
            rcon,
            query,
            progress: Arc::default(),
            watchdog: None,
            laps: Default::default(),
            _net: net,
        })
    }

    /// 一刻：连接和进出、命令、世界、发出去（openspec 变更 dedicated-world D4）。
    pub fn tick(&mut self) {
        self.laps.clear();
        let mut since = Instant::now();
        self.progress.stage("收玩家的包");
        self.receive();
        self.requests();
        self.remote();
        self.laps.split("receive", &mut since);
        self.progress.stage("走世界的一刻");
        let pause = self.state.properties.pause_when_empty_seconds;
        if self.level.tick(pause, self.state.auto_save) == Step::Paused {
            self.state.info(format!("{pause} 秒没有人，世界停下了"));
        }
        self.report_sprint();
        let failed = self.level.save_failed();
        if failed && !self.state.save_failed {
            self.state.warn("世界没有存成，下次存盘再写".into());
        }
        self.state.save_failed = failed;
        self.laps.split("game, chunks, light", &mut since);

        self.progress.stage("把变化发给客户端");
        let Level { game, edit, round, opened, view, .. } = &mut self.level;
        self.server.chat(game);
        self.server.effects_of(game, round, edit);
        self.server.foresee(game, round.ran, edit);
        self.laps.split("send: effects", &mut since);
        self.server.send(game);
        self.laps.split("send: entities and own", &mut since);
        self.server.send_positions(game);
        self.laps.split("send: positions", &mut since);
        let (game, view) = (&*game, *view);
        self.server.send_chunks(&mut edit.store, |p| level::view_of(game, p.id?, view));
        self.server.send_block_entities(&game.lv, &edit.store);
        self.server.open_pages(game, std::mem::take(opened), |p| edit.store.block(p.x, p.y, p.z).unwrap_or(world::AIR));
        self.laps.split("send: chunks", &mut since);
        self.log_said();

        self.state.tick();
        self.state.log_list_warnings();
        self.halt_if_asked();
    }

    /// `stop` 命令执行时连接正借着，到这里才停。
    fn halt_if_asked(&mut self) {
        if self.state.stop_at.is_some_and(|at| at <= Instant::now()) {
            self.halt();
        }
    }

    /// 重读过数据包的，后面进来的人在配置阶段就拿到新的。
    fn refresh_registries(&mut self) {
        let engine = &self.level.game.cmd.engine;
        let (dialogs, enchantments) = &self.state.given;
        if Arc::ptr_eq(dialogs, engine.dialogs()) && Arc::ptr_eq(enchantments, engine.enchantments()) {
            return;
        }
        self.state.given = (engine.dialogs().clone(), engine.enchantments().clone());
        self.state.data = Arc::new(ServerData { registries: crate::sync::registries(engine, &self.level.game.lv.kind), ..(*self.state.data).clone() });
    }

    fn receive(&mut self) {
        self.refresh_registries();
        for event in self.server.receive(&mut self.level.game, &mut self.state) {
            match event {
                ServerEvent::PlayerJoined { connection, profile, information, .. } => self.joined(connection, profile, information),
                ServerEvent::PlayerLeft { connection, reason } => {
                    if let Some(id) = self.state.left(&connection, &reason) {
                        self.level.leave(id);
                    }
                }
                ServerEvent::InformationChanged { connection, information } => {
                    if let Some(p) = self.state.online.iter_mut().find(|p| p.connection == connection) {
                        p.allows_listing = information.allows_listing;
                    }
                    self.server.update_options(&mut self.level.game, &connection, information);
                }
                // 客户端自己回的，不是玩家在动
                ServerEvent::Packet { packet, .. }
                    if packet.get::<ServerboundChunkBatchReceived>().is_some()
                        || packet.get::<ServerboundLevelGeneratorReady>().is_some()
                        || packet.get::<ServerboundLevelFar>().is_some()
                        || packet.get::<ServerboundLevelSketchWanted>().is_some()
                        || packet.get::<ServerboundLevelChunkWanted>().is_some() => {}
                // 聊天和命令由 [`Self::requests`] 办
                ServerEvent::Packet { connection, packet } => {
                    // 站着不动也隔一阵报一次，不算在玩（空闲踢出）
                    if self.server.walked(&mut self.level.game, &connection, &packet) == Some(false) {
                        continue;
                    }
                    if let Some(p) = self.state.online.iter_mut().find(|p| p.connection == connection) {
                        p.last_action = Instant::now();
                    }
                }
            }
        }
    }

    /// 照 `PlayerList.placeNewPlayer`。
    fn joined(&mut self, connection: ConnectionHandle, profile: GameProfile, information: ClientInformation) {
        let p = &self.state.properties;
        let forced = p.force_gamemode.then(|| level::mode(p.gamemode));
        let client = Client { language: information.language, view_distance: information.view_distance.into(), left_handed: information.main_hand == 0, ..Default::default() };
        let id = match self.level.join(Me::new(&profile.name, profile.id.0), self.state.permission_of(&profile), client, forced) {
            Ok(id) => id,
            Err(why) => {
                self.state.warn(format!("没让 {} 进来，他的存档读不了：{why}", profile.name));
                return connection.disconnect(Component::literal(why));
            }
        };
        if let Some(p) = self.server.players.iter_mut().find(|p| p.connection == connection) {
            p.id = Some(id);
        }
        let no_flight = !self.state.properties.allow_flight;
        self.level.game.as_player(id, |g| {
            if let Some(walk) = &mut g.walks {
                walk.no_flight = no_flight;
            }
        });
        let mode = self.level.game.body_of(id).map_or(GameMode::Survival, |p| p.mode);
        let _ = connection.send(self.state.login_packet(id, mode, &self.level.game.lv));
        self.state.joined(connection, profile, information.allows_listing, id);
    }

    /// 按刻的节奏跑到停下，返回进程的退出码。
    pub fn run(&mut self, console: Option<Console>) -> i32 {
        self.state.info("好了。停服务器输入 stop".into());
        let mut next = Instant::now();
        if let Some(max) = u64::try_from(self.state.properties.max_tick_time).ok().filter(|ms| *ms > 0) {
            let dir = self.state.dir.clone();
            self.watchdog = Some(Watchdog::start(self.progress.clone(), Duration::from_millis(max), move |report| watchdog::crash(&dir, &report)));
        }
        // 没有走桥的模组时照旧睡到点，刻的节奏不变
        let tasks = self.level.game.lv.hooks.tasks().map(|t| {
            let (wake, inbox) = channel();
            t.on_wake(Box::new(move || _ = wake.send(())));
            inbox
        });
        while self.running {
            self.progress.due(next);
            while let Some(line) = console.as_ref().and_then(Console::next_line) {
                for out in self.execute_console(&line) {
                    self.state.info(out);
                }
            }
            self.tick();
            // 刻速低于 20 时一刻拉长；高于 20 的在 `Level::tick` 里补跑
            next += self.tick.mul_f64(self.level.game.lv.tick.seconds_per_tick() / 0.05);
            let now = Instant::now();
            if now > next + MAX_BEHIND {
                self.state.warn(format!("跟不上了：落后 {} 毫秒，跳过去", (now - next).as_millis()));
                next = now;
            }
            match &tasks {
                None => std::thread::sleep(next.saturating_duration_since(now)),
                Some(inbox) => self.wait(next, inbox),
            }
        }
        0
    }

    /// 等下一刻，等的时候模组排进来的事当场办（`MinecraftServer.waitUntilNextTick`）。已经晚了也办一次。
    fn wait(&mut self, next: Instant, inbox: &Receiver<()>) {
        let mut until = self.level.game.tasks_until(next);
        loop {
            self.level.game.run_mod_tasks(&mut self.level.edit, until);
            until = next;
            let left = next.saturating_duration_since(Instant::now());
            if left.is_zero() || inbox.recv_timeout(left).is_err() {
                return;
            }
            while inbox.try_recv().is_ok() {}
        }
    }

    pub fn running(&self) -> bool {
        self.running
    }

    /// 关服务器，照 `MinecraftServer.stopServer`：带原因断开所有人，存名单和世界，写完才返回。再调什么也不做。
    pub fn halt(&mut self) {
        if !std::mem::replace(&mut self.running, false) {
            return;
        }
        // 最后存盘可以慢慢存（`ServerWatchdog.run` 只在 `isRunning` 时看）
        self.watchdog = None;
        // 断开人之前就算停了，排着的在最后一刻以后办过了
        if let Some(t) = self.level.game.lv.hooks.tasks() {
            t.stopped();
        }
        // 上一刻以后命令弄出来的死亡和话，原版当场就记了，不能等下一刻
        self.server.chat(&mut self.level.game);
        self.server.send(&mut self.level.game);
        self.log_said();
        self.state.info("正在停止服务器".into());
        self.server.listener_mut().stop(Component::translatable("multiplayer.disconnect.server_shutdown"));
        self.receive();
        (self.rcon, self.query) = (None, None);
        self.state.player_list.save();
        self.state.log_list_warnings();
        self.level.close();
        let end = Instant::now() + STOP_LINGER;
        while self.server.listener().listener().connection_count() > 0 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        self.state.accounts = None;
    }

    /// 权威一侧的世界。
    pub fn game(&self) -> &Game {
        &self.level.game
    }

    /// 收生成好的区块、算光照各花了多久，算在 [`Self::laps`] 的 "game, chunks, light" 里。
    pub fn world_laps(&self) -> &profile::Laps {
        &self.level.edit.laps
    }

    /// 上一刻各段花了多久。
    pub fn laps(&self) -> &profile::Laps {
        &self.laps
    }

    pub fn game_mut(&mut self) -> &mut Game {
        &mut self.level.game
    }

    /// 那一格是什么；没加载是 None。
    pub fn block(&self, x: i32, y: i32, z: i32) -> Option<BlockId> {
        self.level.edit.store.block(x, y, z)
    }

    /// 每个人周围会走一刻的列都有了，光照也算过了（跑分等它）。
    pub fn loaded(&self) -> bool {
        let g = &self.level.game;
        g.ids().into_iter().filter_map(|id| g.body_of(id)).all(|p| {
            let at = p.pos.floor().as_ivec3();
            self.level.edit.filled((at.x >> 4, at.z >> 4), g.sim_radius)
        })
    }

    pub fn seed(&self) -> i64 {
        self.level.seed()
    }

    pub fn quic_addr(&self) -> Option<SocketAddr> {
        self.server.listener().listener().quic_addr()
    }

    pub fn ws_addr(&self) -> Option<SocketAddr> {
        self.server.listener().listener().ws_addr()
    }

    pub fn rcon_addr(&self) -> Option<SocketAddr> {
        self.rcon.as_ref()?.addr()
    }

    pub fn query_addr(&self) -> Option<SocketAddr> {
        self.query.as_ref()?.addr()
    }

    /// QUIC 证书的指纹，客户端用它认服务器。
    pub fn fingerprint(&self) -> String {
        self.fingerprint.clone()
    }

    pub fn properties(&self) -> &DedicatedServerProperties {
        &self.state.properties
    }

    pub fn player_list(&self) -> &PlayerList {
        &self.state.player_list
    }

    pub fn player_list_mut(&mut self) -> &mut PlayerList {
        &mut self.state.player_list
    }

    /// 在游戏里的人，按进来的先后。
    pub fn online(&self) -> Vec<GameProfile> {
        self.state.online.iter().map(|p| p.profile.clone()).collect()
    }

    /// 踢掉一个人；他不在线时返回假。下一刻才算离开。
    pub fn kick(&mut self, id: Uuid, reason: Component) -> bool {
        let found = self.state.online.iter().find(|p| p.profile.id == id);
        found.inspect(|p| p.connection.disconnect(reason)).is_some()
    }

    /// 给所有人一条系统消息，日志里也记。
    pub fn broadcast(&mut self, message: Component) {
        self.state.broadcast(message);
    }

    /// 取走积着的日志；`tuning.log` 为真时已经打印了，这里是空的。
    pub fn log_lines(&mut self) -> Vec<String> {
        std::mem::take(&mut self.state.log)
    }
}

impl Drop for DedicatedServer {
    fn drop(&mut self) {
        self.halt();
    }
}

impl State {
    fn info(&mut self, text: String) {
        self.write("INFO", &text);
    }

    fn warn(&mut self, text: String) {
        self.write("WARN", &text);
    }

    fn write(&mut self, level: &str, text: &str) {
        // 内容里可能有玩家发来的字，换行会让一条看起来像几条
        let text = text.replace(|c: char| c.is_control(), " ");
        let line = format!("[{}] [Server thread/{level}]: {text}", clock());
        if self.print_log {
            println!("{line}");
        } else {
            if self.log.len() >= MAX_LOG_LINES {
                self.log.remove(0);
            }
            self.log.push(line);
        }
    }

    /// 照 `RconThread.create`。
    fn open_rcon(&mut self, any_port: bool) -> Option<Rcon> {
        let addr = self.side_address("rcon.port", self.properties.rcon_port, any_port)?;
        if self.properties.rcon_password.is_empty() {
            self.warn("enable-rcon=true，但是没有写密码（rcon.password）：远程控制台不开".into());
            return None;
        }
        match Rcon::listen(addr, &self.properties.rcon_password) {
            Ok(rcon) => {
                self.info(format!("远程控制台（RCON）听 {}，密码和命令都不加密，不要直接放到公网上", rcon.addr().unwrap_or(addr)));
                Some(rcon)
            }
            Err(e) => {
                self.warn(format!("远程控制台不开，{addr} 听不了：{e}"));
                None
            }
        }
    }

    /// 照 `QueryThreadGs4.create`。
    fn open_query(&mut self, any_port: bool) -> Option<Query> {
        let addr = self.side_address("query.port", self.properties.query_port, any_port)?;
        match Query::listen(addr, &self.properties.server_ip) {
            Ok(query) => {
                self.info(format!("查询协议听 {}", query.addr().unwrap_or(addr)));
                Some(query)
            }
            Err(e) => {
                let clash = self.properties.rmc_quic && addr.port() == self.properties.server_port;
                let hint = if clash { "。QUIC 已经用着 server-port 的 UDP，query.port 要换一个" } else { "" };
                self.warn(format!("查询协议不开，{addr} 听不了：{e}{hint}"));
                None
            }
        }
    }

    fn side_address(&mut self, key: &str, port: i32, any_port: bool) -> Option<SocketAddr> {
        let Some(port) = u16::try_from(port).ok().filter(|p| *p != 0 || any_port) else {
            self.warn(format!("server.properties 里 {key} 的值不对：{port}，不开"));
            return None;
        };
        resolve(&self.properties.server_ip, port).ok()
    }

    fn log_list_warnings(&mut self) {
        self.player_list.take_warnings().into_iter().for_each(|w| self.warn(w));
    }

    fn send_to_all<T: std::any::Any + Send + Sync>(&self, packet: T) {
        let packet: AnyPacket = Arc::new(packet);
        for p in &self.online {
            // 发不出去的已经断了，下一刻会收到它离开的事件
            let _ = p.connection.send_any(packet.clone());
        }
    }

    fn broadcast(&mut self, message: Component) {
        self.info(words::log_line(&self.words, &chat::text(&message)));
        self.send_to_all(chat::system(message));
    }

    /// 日志里怎么写，语言键换成字。
    fn shown(&self, message: &Component) -> String {
        words::show(&self.words, &chat::text(message))
    }

    fn tick(&mut self) {
        if let Some(result) = self.account_check.as_ref().and_then(|c| c.try_recv().ok()) {
            self.account_check = None;
            if let Some(warning) = result {
                self.warn(warning);
            }
        }
        for line in self.accounts.as_ref().map(Accounts::answers).unwrap_or_default() {
            self.info(line);
        }
        if let Some(limit) = self.idle_timeout {
            for p in self.online.iter().filter(|p| p.last_action.elapsed() > limit) {
                p.connection.disconnect(Component::translatable("multiplayer.disconnect.idling"));
            }
        }
        self.ticks += 1;
        if self.ticks > LATENCY_INTERVAL {
            self.ticks = 0;
            if !self.online.is_empty() {
                let entries = self.online.iter().map(Online::info).collect();
                let actions = PlayerInfoActions::of(&[PlayerInfoAction::UpdateLatency]);
                self.send_to_all(ClientboundPlayerInfoUpdate { actions, entries });
            }
        }
    }

    /// 已经进了世界、发过 `login`。玩家列表由 [`Server::send`] 发。
    fn joined(&mut self, connection: ConnectionHandle, profile: GameProfile, allows_listing: bool, id: u32) {
        let address = match connection.transport().info().ip {
            Some(ip) if self.properties.log_ips => ip.to_string(),
            _ => "<ip address withheld>".into(),
        };
        self.info(format!("{}[{address}] 登录，实体编号 {id}，UUID {}", profile.name, profile.id));
        self.online.push(Online { connection, id, allows_listing, last_action: Instant::now(), profile: profile.clone() });
        self.names.add(&profile);
        self.send_permission_level(profile.id);
        self.broadcast(Component::translatable_with("multiplayer.player.joined", [profile.name]));
    }

    fn login_packet(&self, id: u32, mode: GameMode, lv: &sim::level::Level) -> ClientboundLogin {
        let p = &self.properties;
        crate::play::login(id, mode, lv, p.hardcore, p.max_players, p.view_distance, p.simulation_distance, p.online_mode && !p.rmc_account_server.is_empty())
    }

    /// 返回走了的是几号；没进成世界的是 None。
    fn left(&mut self, connection: &ConnectionHandle, reason: &LeaveReason) -> Option<u32> {
        let i = self.online.iter().position(|p| p.connection == *connection)?;
        let gone = self.online.remove(i);
        if let LeaveReason::Disconnected(reason) = reason {
            self.info(format!("{} 断开：{}", gone.profile.name, self.shown(reason)));
        }
        self.broadcast(Component::translatable_with("multiplayer.player.left", [gone.profile.name]));
        Some(gone.id)
    }
}

impl Online {
    fn info(&self) -> PlayerInfoEntry {
        chat::player_info(&self.profile, self.connection.latency())
    }
}

impl ServerHooks for State {
    fn server_data(&mut self, _: &GameProfile) -> Arc<ServerData> {
        self.data.clone()
    }

    fn can_player_login(&mut self, ip: Option<IpAddr>, profile: &GameProfile) -> Option<Component> {
        let reason = self.player_list.can_player_login(ip, profile)?;
        self.info(format!("没让 {} 进来：{}", profile.name, self.shown(&reason)));
        Some(reason)
    }

    fn verification_failed(&mut self, name: &str, detail: &str) {
        self.warn(format!("没让 {name} 进来，账号没验证过：{detail}"));
    }

    fn can_bypass_player_limit(&mut self, profile: &GameProfile) -> bool {
        self.player_list.can_bypass_player_limit(profile)
    }

    /// 照 `MinecraftServer.buildServerStatus`。
    fn status(&mut self) -> Option<ServerStatus> {
        if !self.properties.enable_status {
            return None;
        }
        // 原版从随机的位置起取一段；这里取最先进来的，免得为它引入随机数
        let shown = if self.properties.hide_online_players { 0 } else { MAX_PLAYER_SAMPLE };
        let sample = self.online.iter().take(shown).map(|p| match p.allows_listing {
            true => p.profile.clone(),
            false => GameProfile { id: Uuid::default(), name: "Anonymous Player".into(), properties: Vec::new() },
        });
        Some(ServerStatus {
            description: Component::literal(self.properties.motd.clone()),
            players: Some(StatusPlayers {
                max: self.properties.max_players,
                online: self.online.len() as i32,
                sample: sample.collect(),
            }),
            version: StatusVersion::current(),
            favicon: self.favicon.clone(),
            enforces_secure_chat: false,
        })
    }
}

/// 目录里的 `server-icon.png`，照 `MinecraftServer.loadStatusIcon`：没有就算了，不是 64×64 的不用。
fn load_icon(path: &Path) -> Result<Option<Bytes>, String> {
    let png = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("服务器图标 server-icon.png 读不了：{e}")),
    };
    // 签名、IHDR 的长度和名字、宽、高
    let size = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().expect("四个字节"));
    if png.len() < 24 || !png.starts_with(b"\x89PNG\r\n\x1a\n") || &png[12..16] != b"IHDR" {
        return Err("服务器图标 server-icon.png 不是 PNG，不用它".into());
    }
    if (size(16), size(20)) != (64, 64) {
        return Err(format!("服务器图标 server-icon.png 要正好 64×64，这张是 {}×{}，不用它", size(16), size(20)));
    }
    if png.len() > MAX_FAVICON {
        return Err("服务器图标 server-icon.png 太大，不用它".into());
    }
    Ok(Some(png.into()))
}

/// 启动时在后台连一次账号服务器，结果是要警告的话。连不上不影响启动：每次登录都会再试。
fn check_account_server(server: Arc<AccountServer>) -> Receiver<Option<String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let _ = tx.send(match server.get() {
            Ok(found) if found.0.is_insecure() => {
                Some("账号服务器的地址不是 https，路上的人能假冒它放人进来".to_owned())
            }
            Ok(_) => None,
            Err(e) => Some(format!("账号服务器现在用不了，修好以前没有人能登录：{e}")),
        });
    });
    rx
}

/// `server-ip` 空着时听全部网卡。
fn resolve(ip: &str, port: u16) -> Result<SocketAddr, StartError> {
    let host = if ip.is_empty() { "0.0.0.0" } else { ip };
    let found = (host, port).to_socket_addrs().ok().and_then(|mut a| a.next());
    found.ok_or_else(|| StartError(format!("server-ip 不是能用的地址：{host}")))
}

/// 文件坏了不换新的：客户端记着指纹，换了会被当成有人冒充。
fn load_identity(path: &Path) -> Result<Identity, StartError> {
    let fail = |what: &str, e: &dyn fmt::Display| StartError(format!("{} {what}：{e}", path.display()));
    match std::fs::read_to_string(path) {
        // 两段各找各的，互相跳过
        Ok(pem) => Identity::from_pem(&pem, &pem).map_err(|e| fail("里的证书不能用", &e)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let identity = Identity::self_signed(&["localhost"]).map_err(|e| StartError(e.to_string()))?;
            let (chain, key) = identity.to_pem();
            write_private(path, &format!("{chain}{key}")).map_err(|e| fail("写不了", &e))?;
            Ok(identity)
        }
        Err(e) => Err(fail("读不了", &e)),
    }
}

/// 里面有私钥，只给自己看。
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(text.as_bytes())
}

/// 现在几点，`HH:MM:SS`。Windows 上是本机时间，别处是 UTC（标准库不给时区）。
fn clock() -> String {
    #[cfg(windows)]
    {
        // 照 `SYSTEMTIME`：年、月、星期、日、时、分、秒、毫秒
        let mut t = [0u16; 8];
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(t: *mut [u16; 8]);
        }
        // SAFETY：`GetLocalTime` 只往这 16 字节里写，任何时候都能调
        unsafe { GetLocalTime(&mut t) };
        format!("{:02}:{:02}:{:02}", t[4], t[5], t[6])
    }
    #[cfg(not(windows))]
    {
        let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
    }
}
