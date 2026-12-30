//! 打开、保存、关闭世界里不依赖窗口和 GPU 的部分（openspec 变更 mod-registry，design.md D8）。
//! `main.rs` 进世界、保存、回到标题、退出时调这里；测试不开窗口也能走同一条路。
//! 世界本身的那一半在 `server::world::session`，和专用服务器同一份（dedicated-world D1）；这里配上网格、远景和镜头。

use crate::camera::Controller;
use crate::gui::menu::NewWorld;
use crate::options::Options;
use crate::save;
use glam::DVec3;
use server::world::Stored;
use server::world::session::{self as half, Create, Owner, Place};
use sim::player::GameMode;
use std::path::Path;
use std::sync::Arc;
use world::chunks::ChunkStore;
use world::lod::LodStreamer;
use world::stream::Streamer;

#[cfg(test)]
pub use half::{join, leave};

/// 打开世界用的设置（来自命令行和选项）。
pub struct Config<'a> {
    /// 存档根目录（游戏里是 `paths::saves()`）。
    pub root: &'a Path,
    pub view: i32,
    pub lod_levels: u32,
    pub pools: Arc<jobs::Pools>,
    pub options: &'a Options,
    /// 没有存档、不是新建时的种子（`--seed`）。
    pub seed: i64,
    /// 没有存档、不是新建时用这个世界预设（`--world-preset`、`--earth`）。
    pub preset: &'a str,
    /// 上面那个预设的生成器设置；None 用预设里的。
    pub settings: Option<serde_json::Value>,
    /// 跑分（`--bench`）：旁观模式，镜头放在原点地面上方 `eye` 格。
    pub bench: bool,
    pub eye: f64,
    /// 起始位置和朝向（`--start`）。
    pub start: Option<[f64; 5]>,
    /// 固定时间（`--time`）。
    pub time: Option<f64>,
    /// 这个世界用的事件总线（游戏里是 `hooks::shared()`；测试用自己的模组列表建的）。
    pub hooks: Arc<sim::hooks::Hooks>,
}

/// 命令行 `--datapack` 给的包：结构另外从这些包读，排在模组 jar 和世界的 `datapacks` 目录后面。开机时登记一次。
pub static EXTRA_PACKS: std::sync::OnceLock<Vec<std::path::PathBuf>> = std::sync::OnceLock::new();

/// 打开好的世界。
pub struct Opened {
    /// None：不读写存档（基准、自测）。
    pub save: Option<save::Save>,
    pub seed: i64,
    pub name: String,
    pub bare: Vec<(i32, i32)>,
    pub terrain: Arc<world::terrain_gen::Terrain>,
    pub streamer: Streamer,
    pub lod: LodStreamer,
    pub camera: Controller,
    /// 对局域网开放时发给来客，让他们自己生成地形（openspec 变更 gen-handshake）。
    pub recipe: Option<server::world::recipe::Recipe>,
}

impl Stored for crate::WorldEdit<'_> {
    fn store_mut(&mut self) -> &mut ChunkStore {
        &mut self.0.store
    }
}

pub(crate) fn create(n: &NewWorld) -> Create {
    let mode = if n.creative { GameMode::Creative } else { GameMode::Survival };
    Create { name: n.name.clone(), seed: n.seed, mode, allow_commands: n.allow_commands, difficulty: n.difficulty, preset: n.preset.clone(), settings: n.settings.clone() }
}

/// 打开一个世界：建地形、`Level`（先装事件总线再读档）、生物、玩家、掉落物。
/// `loaded` = None：不读写存档（基准、自测）。地形建不出来（没有官方 jar、设置不对）时说明原因，什么也不写。
pub fn open(cfg: &Config, loaded: Option<save::Loaded>, new: Option<&NewWorld>, dir: &str) -> Result<Opened, String> {
    // 权威的世界就在这条线程上
    jvmbridge::set_role(jvmbridge::Role::Server);
    let half_cfg = half::Config {
        dir: (loaded.is_some() || new.is_some()).then(|| cfg.root.join(dir)),
        jar: crate::paths::jar(),
        extra_packs: EXTRA_PACKS.get().map_or(&[], |p| p),
        hooks: cfg.hooks.clone(),
        debug: Some(crate::paths::debug()),
    };
    // 不是新建又没有存档的自测世界：创造，允许命令；跑分是旁观，不允许
    let of_args = || Create { name: dir.into(), seed: cfg.seed, mode: GameMode::Creative, allow_commands: !cfg.bench, difficulty: Default::default(), preset: cfg.preset.into(), settings: cfg.settings.clone() };
    let mut p = half::prepare(&half_cfg, loaded, &new.map_or_else(of_args, create), dir)?;
    let terrain = p.terrain.clone();
    if cfg.bench {
        p.mode = GameMode::Spectator;
    }
    // 跑分：等数据下到，镜头放在地面上方
    let bench_y = cfg.bench.then(|| loop {
        match terrain.grounds(0, 0, 1, 1) {
            Some(g) => break g[0].top.max(g[0].water) as f64 + cfg.eye,
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    });
    let place = match (bench_y, cfg.start) {
        (Some(y), at) => Place::Bench(at.unwrap_or([0.5, y, 0.5, 0.0, 20.0])),
        (None, Some(at)) => Place::At(at),
        (None, None) => Place::Last,
    };
    let time = cfg.time.or((p.created() && new.is_none()).then_some(3000.0));
    let mut streamer = Streamer::new(terrain.clone(), cfg.view, cfg.pools.clone());
    let lod = LodStreamer::new(terrain.clone(), ((cfg.view - 1) * 16) as f32, cfg.lod_levels, cfg.pools.clone());
    let mut camera = Controller::new(DVec3::new(0.5, 150.0, 0.5), p.mode);
    camera.apply_options(cfg.options);
    let half::Opened { save, seed, name, bare, recipe, .. } = p.restore(&half_cfg, place, time, &mut streamer.store, &mut camera.game);
    half::fire_load(&mut camera.game, &mut crate::WorldEdit(&mut streamer, &lod));
    Ok(Opened { save, seed, name, bare, terrain, streamer, lod, camera, recipe })
}

/// 世界在服务端那边时，这边占位的：平地、空的，不读写存档，也不读数据包（命令、战利品、对话框都归服务端，读一遍要半秒到一秒多）。
/// 地形和区块由调用的人换上。
///
/// `beside` = 服务端在同一个进程的另一条线程上：两边用同一批模组处理器，世界的事只由服务端那边触发，先告诉兼容桥这条线程是跟着的。
/// 要在下面的 `fire_load` 之前说，不然桥会当成换了世界，把服务端正在用的玩家对象换掉。
pub fn shadow(view: i32, pools: &Arc<jobs::Pools>, options: &Options, hooks: Arc<sim::hooks::Hooks>, beside: bool) -> Opened {
    jvmbridge::set_role(jvmbridge::Role::Client { beside });
    let terrain = Arc::new(world::terrain_gen::Terrain::flat());
    let mut streamer = Streamer::new(terrain.clone(), view, pools.clone());
    let lod = LodStreamer::new(terrain.clone(), ((view - 1) * 16) as f32, 0, pools.clone());
    let mut camera = Controller::new(DVec3::new(0.5, 150.0, 0.5), GameMode::Creative);
    camera.apply_options(options);
    let g = &mut camera.game;
    g.lv = sim::level::Level::new(0);
    g.lv.set_hooks(hooks.clone());
    g.mobs = sim::mob::Mobs::new(0);
    g.mobs.set_hooks(hooks);
    g.cmd.debug_dir = Some(crate::paths::debug());
    g.cmd.local_time = Some(save::local_time);
    half::fire_load(g, &mut crate::WorldEdit(&mut streamer, &lod));
    Opened { save: None, seed: 0, name: String::new(), bare: Vec::new(), terrain, streamer, lod, camera, recipe: None }
}

/// 新世界的地形建不建得出来。在建存档目录之前问，免得留下空的世界。
pub fn check_new(n: &NewWorld) -> Result<(), String> {
    half::check_new(&create(n), crate::paths::jar().as_deref())
}

/// 存档里世界的名字、种子这些。
pub struct Info<'a> {
    pub name: &'a str,
    pub seed: i64,
    pub bare: &'a [(i32, i32)],
}

impl<'a> Info<'a> {
    fn half(self) -> half::Info<'a> {
        half::Info { name: self.name, seed: self.seed, bare: self.bare, owner: Owner::Host }
    }
}

/// 保存世界：取好这次要写的内容，交给后台线程写（主线程只复制引用，不等磁盘）。
pub fn save(sv: &mut save::Save, streamer: &mut Streamer, lod: &LodStreamer, camera: &mut Controller, info: Info) {
    half::save(sv, &mut camera.game, &mut crate::WorldEdit(streamer, lod), info.half());
}

/// 关闭世界：最后保存一次（有存档时），等后台线程写完。回到标题画面和在世界里退出游戏都调它。
pub fn close(sv: &mut Option<save::Save>, streamer: &mut Streamer, lod: &LodStreamer, camera: &mut Controller, info: Info) {
    half::close(sv, &mut camera.game, &mut crate::WorldEdit(streamer, lod), info.half());
}
