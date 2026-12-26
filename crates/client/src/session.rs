//! 打开、保存、关闭世界里不依赖窗口和 GPU 的部分（openspec 变更 mod-registry，design.md D8）。
//! `main.rs` 进世界、保存、回到标题、退出时调这里；测试不开窗口也能走同一条路。

use crate::camera::Controller;
use crate::gui::menu::NewWorld;
use crate::options::Options;
use crate::save;
use game::Game;
use game::someone::Someone;
use glam::DVec3;
use sim::commands::packs::Packs;
use sim::player::GameMode;
use std::path::Path;
use std::sync::Arc;
use world::lod::LodStreamer;
use world::stream::Streamer;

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
}

/// 打开一个世界：建地形、`Level`（先装事件总线再读档）、生物、玩家、掉落物。
/// `loaded` = None：不读写存档（基准、自测）。地形建不出来（没有官方 jar、设置不对）时说明原因，什么也不写。
pub fn open(cfg: &Config, loaded: Option<save::Loaded>, new: Option<&NewWorld>, dir: &str) -> Result<Opened, String> {
    let loaded_or_new = loaded.is_some() || new.is_some();
    let (sv, saved, edits, old_regions, mut generated, biomes) = match loaded {
        Some(l) => (Some(l.save), l.world, l.edits, l.old_regions, l.generated, l.biomes),
        None => (None, None, Default::default(), Vec::new(), Default::default(), Default::default()),
    };
    let seed = saved.as_ref().map(|w| w.seed).or(new.map(|n| n.seed)).unwrap_or(cfg.seed);
    let name = match (&saved, new) {
        (Some(w), _) if !w.name.is_empty() => w.name.clone(),
        (None, Some(n)) => n.name.clone(),
        _ => dir.into(),
    };
    let generator = match (&saved, new) {
        (Some(w), _) => w.origin(),
        (_, Some(n)) => save::GeneratorData::of_preset(&n.preset, n.settings.as_ref())?,
        _ => save::GeneratorData::of_preset(cfg.preset, cfg.settings.as_ref())?,
    };
    let bare = saved.as_ref().map(|w| w.bare.clone()).unwrap_or_default();
    let datapacks = loaded_or_new.then(|| cfg.root.join(dir).join("datapacks"));
    // 地形（结构）和命令引擎读同一份名单：模组 jar 和世界 datapacks 目录里启用的包；不存档的自测世界只有模组的
    let packs = Packs::open(datapacks, saved.as_ref().and_then(|w| w.commands.as_ref()?.get("datapacks"))).with_jar(crate::paths::jar());
    let mut sources = packs.paths();
    sources.extend(EXTRA_PACKS.get().into_iter().flatten().cloned());
    let terrain = generator.terrain(seed, &bare, &generated, &sources, crate::paths::jar().as_deref())?;
    if !biomes.is_empty() {
        terrain.generator().load_biomes(&biomes);
    }
    // 从现在起新生成的列算现在这组地物；超平坦没有地物，不记（mod-worldgen design.md D6）
    if terrain.stem().generator != world::generator::flat_id() {
        generated.set_current(terrain.feature_set());
    }
    // 跑分：等数据下到，镜头放在地面上方
    let bench_y = cfg.bench.then(|| loop {
        match terrain.grounds(0, 0, 1, 1) {
            Some(g) => break g[0].top.max(g[0].water) as f64 + cfg.eye,
            None => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    });
    let mut streamer = Streamer::new(terrain.clone(), cfg.view, cfg.pools.clone());
    let mut lv = sim::level::Level::new(seed as u64);
    // CC 电脑的硬盘、ids.json（<世界>/computercraft）；不存档的自测世界用临时目录
    if loaded_or_new {
        lv.cc_dir = Some(cfg.root.join(dir).join("computercraft"));
    }
    // 先装事件总线：读档时模组的附件按它认附件类型
    lv.set_hooks(cfg.hooks.clone());
    if let Some(w) = &saved {
        w.level.restore(&mut lv, &edits);
    }
    streamer.load_edits(edits);
    streamer.store.generated = generated;
    // 旧版本的区域文件下次保存时整个重写（规格「旧存档再保存」）
    streamer.store.dirty_regions.extend(old_regions);
    let lod = LodStreamer::new(terrain.clone(), ((cfg.view - 1) * 16) as f32, cfg.lod_levels, cfg.pools.clone());
    let mode = match (&saved, new) {
        _ if cfg.bench => GameMode::Spectator,
        // 房主的文件丢了：下面读完规则再换成世界的默认模式
        (Some(w), _) => w.player.as_ref().map_or(GameMode::Survival, |p| p.game_mode()),
        (_, Some(n)) if !n.creative => GameMode::Survival,
        _ => GameMode::Creative,
    };
    let mut camera = Controller::new(DVec3::new(0.5, 150.0, 0.5), mode);
    // 不存档的自测世界照 `Game::new`：创造允许
    if let Some(on) = saved.as_ref().map(|w| w.allows_commands()).or(new.map(|n| n.allow_commands)) {
        camera.game.allow_commands = on;
    }
    camera.apply_options(cfg.options);
    camera.game.lv = lv;
    camera.game.mobs = sim::mob::Mobs::new(seed as u64);
    camera.game.mobs.set_hooks(cfg.hooks.clone());
    camera.game.cmd.engine = sim::commands::Commands::with_packs(packs, &cfg.hooks);
    camera.game.cmd.world = name.clone();
    camera.game.cmd.debug_dir = Some(crate::paths::debug());
    camera.game.cmd.local_time = Some(save::local_time);
    let mut mob_ids = Vec::new();
    if let Some(w) = &saved {
        // 命令的数据要等掉落物也放回去才读（下面 `restore_drops` 之后）
        mob_ids = w.restore_mobs(&mut camera.game.mobs);
        camera.game.told = w.told();
    }
    camera.game.spawn = saved.as_ref().and_then(|w| w.level.spawn).map(|(p, y)| (p.into(), y));
    // 规则、难度、默认游戏模式、出生点的朝向（openspec 变更 commands-rules）；新世界的默认模式是建世界时选的
    camera.game.lv.default_mode = mode;
    if let Some(w) = &saved {
        camera.game.spawn_forced = w.spawn_forced.filter(|_| camera.game.spawn.is_some());
        camera.game.world_spawn_angle = w.world_spawn_angle.unwrap_or_default();
        if let Some(v) = &w.game_rules {
            sim::gamerules::restore(&mut camera.game.lv, v);
        }
        if w.player.is_none() && !cfg.bench {
            camera.game.player.set_mode(camera.game.lv.default_mode);
        }
        camera.game.lv.border = sim::border::Border::restore(w.border.as_ref());
        camera.game.lv.forceloads = w.forceloads.iter().copied().collect();
    }
    let host = saved.as_ref().and_then(|w| w.player.as_ref());
    // 新世界现找世界出生点，进过的用存下来的
    camera.game.world_spawn = match &saved {
        Some(w) => w.world_spawn.map(Into::into),
        None if cfg.bench => None,
        None => {
            profile::zone!("world_spawn");
            game::spawn::world_spawn(&terrain)
        }
    };
    if host.is_none() && camera.game.world_spawn.is_some() {
        camera.game.go_to_spawn();
    }
    if let Some([x, y, z, yaw, pitch]) = cfg.start {
        camera.game.place(DVec3::new(x, y, z), yaw as f32, pitch as f32);
    } else if let Some(y) = bench_y {
        camera.game.place(DVec3::new(0.5, y, 0.5), 0.0, 20.0);
    } else if let Some(p) = host {
        p.stand(&mut camera.game);
    } else if let Some(angle) = terrain.spawn_angle() {
        camera.game.player.y_rot = angle;
    }
    // 模组挂在玩家上的数据和物品栏：跳到指定位置（--start、跑分）时也要恢复
    if let Some(p) = host {
        p.hand_back(&mut camera.game);
    }
    if let Some(w) = &saved {
        let drop_ids = w.restore_drops(&mut camera.game.drops);
        if let Some(v) = &w.commands {
            camera.game.cmd.engine.restore(v, &mob_ids, &drop_ids, camera.game.lv.time);
        }
    }
    let time = cfg.time.or(saved.as_ref().map(|w| w.time)).unwrap_or(if new.is_some() { 0.0 } else { 3000.0 });
    camera.game.time.set(time);
    let mut o = Opened { save: sv, seed, name, bare, terrain, streamer, lod, camera };
    if o.camera.game.lv.hooks.has::<sim::hooks::LevelLoad>() {
        fire_load(&mut o);
    }
    Ok(o)
}

/// 新世界的地形建不建得出来。在建存档目录之前问，免得留下空的世界。
pub fn check_new(n: &NewWorld) -> Result<(), String> {
    save::GeneratorData::of_preset(&n.preset, n.settings.as_ref())?.terrain(n.seed, &[], &Default::default(), &[], crate::paths::jar().as_deref()).map(|_| ())
}

/// 世界加载事件（design.md D8）：恢复完以后、第一刻之前触发，交出的命令照常执行。
fn fire_load(o: &mut Opened) {
    let Opened { streamer, lod, camera, .. } = o;
    let cmds = {
        let edit = crate::WorldEdit(streamer, lod);
        camera.game.lv.fire_world::<sim::hooks::LevelLoad>(&crate::interact::Sight(&edit), |level| sim::hooks::LevelLoad { level })
    };
    run(cmds, streamer, lod, camera);
}

/// 执行世界事件交出的命令（方块命令、世界和方块实体的附件、玩家命令），和 client 别处一样走 `hooks::apply`。
fn run(cmds: Vec<sim::hooks::Cmd>, streamer: &mut Streamer, lod: &LodStreamer, camera: &mut Controller) {
    if cmds.is_empty() {
        return;
    }
    let mut edit = crate::WorldEdit(streamer, lod);
    let c = camera;
    crate::hooks::apply(cmds, &mut c.game.player, &mut c.game.inv, &mut edit, &mut c.game.lv, &mut c.game.hands_on.note);
}

/// 存档里世界的名字、种子这些。
pub struct Info<'a> {
    pub name: &'a str,
    pub seed: i64,
    pub bare: &'a [(i32, i32)],
}

/// 保存世界：取好这次要写的内容，交给后台线程写（主线程只复制引用，不等磁盘）。
pub fn save(sv: &mut save::Save, streamer: &mut Streamer, lod: &LodStreamer, camera: &mut Controller, info: Info) {
    {
        // 通用机械的网：缓冲写回各段再存
        let edit = crate::WorldEdit(streamer, lod);
        let v = crate::interact::Sight(&edit);
        sim::place::Edits::new(&v, &mut camera.game.lv).mek_net_flush();
    }
    let player = save::PlayerData::capture(&camera.game.player, &camera.game.inv);
    let level = save::LevelData::capture(&camera.game.lv, camera.game.spawn);
    let mut data = save::WorldData::capture(info.name, info.seed, camera.game.time.now(), player, &camera.game.drops, level, &camera.game.mobs, &camera.game.told);
    data.set_terrain(streamer.terrain());
    data.bare = info.bare.to_vec();
    data.world_spawn = camera.game.world_spawn.map(|p| p.to_array());
    data.world_spawn_angle = Some(camera.game.world_spawn_angle).filter(|a| *a != [0.0; 2]);
    data.spawn_forced = camera.game.spawn_forced;
    data.singleplayer_uuid = Some(save::UuidText(uuid(&camera.game)));
    // 全是默认的不写。默认模式不是生存也要写：房主的文件丢了还知道（openspec 变更 player-data D2）
    let plain = camera.game.player.mode == GameMode::Survival && sim::gamerules::is_default(&camera.game.lv, GameMode::Survival);
    data.game_rules = (!plain).then(|| sim::gamerules::save(&camera.game.lv));
    data.border = camera.game.lv.border.save();
    data.forceloads = camera.game.lv.forceloads.iter().copied().collect();
    data.commands = Some(crate::vanilla_commands::save(camera));
    // 生存、不允许是“没有这一项”读出来的样子，不写（见 `WorldData::allows_commands`）
    let on = camera.game.allow_commands;
    data.allow_commands = (on || camera.game.player.mode == GameMode::Creative).then_some(on);
    let mut players: Vec<_> = data.split().into_iter().collect();
    for id in camera.game.ids().into_iter().skip(1) {
        players.extend(camera.game.as_player(id, |g| (uuid(g), save::PlayerFile::of(g))));
    }
    sv.submit(&mut streamer.store, data, players);
    if camera.game.lv.hooks.has::<sim::hooks::LevelSave>() {
        fire_save(streamer, lod, camera);
    }
}

/// 正换在上面的那个人的 UUID。
fn uuid(g: &Game) -> protocol::Uuid {
    protocol::Uuid(g.cmd.me.id())
}

/// 进来一个人：有存档就照上次的样子，没有就是新来的，在世界出生点、世界的默认模式（`PlayerList.placeNewPlayer`）。
/// 返回他的编号。他的存档是更新版本的游戏写的就进不来，说明原因。
pub fn join(sv: Option<&save::Save>, g: &mut Game, me: sim::commands::Me) -> Result<u32, String> {
    let file = match sv {
        Some(s) => s.player(protocol::Uuid(me.id()))?,
        None => None,
    };
    let mode = file.as_ref().map_or(g.lv.default_mode, |f| f.data.game_mode());
    let id = g.join(Someone::new(me, mode));
    g.as_player(id, |g| match &file {
        Some(f) => f.place(g),
        None => g.go_to_spawn(),
    });
    Ok(id)
}

/// 走一个人：关掉开着的容器，马上写他的存档（`PlayerList.remove`）。
pub fn leave(sv: Option<&mut save::Save>, g: &mut Game, id: u32, w: &mut impl game::access::EditWorld) {
    let Some((who, file)) = g.as_player(id, |g| {
        g.close_container(w);
        (uuid(g), save::PlayerFile::of(g))
    }) else {
        return;
    };
    g.leave(id);
    if let Some(s) = sv {
        s.put_player(who, file);
    }
}

/// 世界保存事件：这次要写的已经交出去了，交出的命令照常执行，改的东西进下一次保存。
fn fire_save(streamer: &mut Streamer, lod: &LodStreamer, camera: &mut Controller) {
    let cmds = {
        let edit = crate::WorldEdit(streamer, lod);
        camera.game.lv.fire_world::<sim::hooks::LevelSave>(&crate::interact::Sight(&edit), |level| sim::hooks::LevelSave { level })
    };
    run(cmds, streamer, lod, camera);
}

/// 关闭世界：最后保存一次（有存档时），等后台线程写完。回到标题画面和在世界里退出游戏都调它。
pub fn close(sv: &mut Option<save::Save>, streamer: &mut Streamer, lod: &LodStreamer, camera: &mut Controller, info: Info) {
    if let Some(s) = sv.as_mut() {
        save(s, streamer, lod, camera, info);
    }
    if let Some(mut s) = sv.take() {
        s.finish();
    }
    if camera.game.lv.hooks.has::<sim::hooks::LevelUnload>() {
        fire_unload(streamer, lod, camera);
    }
    // 还没送达的客户端消息丢掉，不带进下一个世界（事件总线各个世界共用；mod-interaction-events D12）
    camera.game.lv.hooks.clear_payloads();
}

/// 世界卸载事件：最后一次保存以后触发，交出的命令丢掉。
fn fire_unload(streamer: &mut Streamer, lod: &LodStreamer, camera: &mut Controller) {
    let edit = crate::WorldEdit(streamer, lod);
    // 照 LevelEvent.Unload：之后世界不再保存，交出的命令丢掉
    let _ = camera.game.lv.fire_world::<sim::hooks::LevelUnload>(&crate::interact::Sight(&edit), |level| sim::hooks::LevelUnload { level });
}
