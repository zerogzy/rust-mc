//! 打开、保存、关闭世界，玩家进出（openspec 变更 dedicated-world D1）。单人和专用服务器都走这里；
//! 单人另有网格、远景、镜头，在客户端的 `session.rs`。
//!
//! 打开分两步，中间调用方照地形建自己的区块仓库：[`prepare`] 定下种子和地形，[`Prepared::restore`] 把存档放进去。

use super::edit::Stored;
use super::recipe::{Here, Recipe};
use super::save::{self, GeneratorData, Loaded, PlayerData, PlayerFile, Save, UuidText, WorldData};
use super::stems::{self, Known, Other};
use game::Game;
use game::access::{EditWorld, Sight};
use game::someone::Someone;
use glam::DVec3;
use protocol::Uuid;
use serde_json::Value;
use sim::commands::packs::Packs;
use sim::hooks::Hooks;
use sim::player::GameMode;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use world::biome_edits::BiomeEdits;
use world::chunks::ChunkStore;
use world::generated::Generated;
use world::stream::ColumnEdits;
use sim::gamerules::Difficulty;
use world::terrain_gen::Terrain;

/// 新建的世界。
#[derive(Clone, Debug)]
pub struct Create {
    pub name: String,
    pub seed: i64,
    pub mode: GameMode,
    /// 允许作弊（`LevelSettings.allowCommands`）。
    pub allow_commands: bool,
    pub difficulty: Difficulty,
    /// 世界预设的 id。
    pub preset: String,
    /// 生成器的设置；None = 用预设里的。
    pub settings: Option<Value>,
}

/// 打开世界用的设置。
pub struct Config<'a> {
    /// 世界目录；None = 不读写存档。
    pub dir: Option<PathBuf>,
    /// 官方 jar。
    pub jar: Option<PathBuf>,
    /// 结构另外从这些包读，排在模组 jar 和世界的 `datapacks` 目录后面。
    pub extra_packs: &'a [PathBuf],
    /// 这个世界用的事件总线。
    pub hooks: Arc<Hooks>,
    /// `debug` 命令写报告的目录。
    pub debug: Option<PathBuf>,
}

/// 0 号位的人站在哪。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// 上次离开的地方，新来的在出生点。
    Last,
    /// 位置和朝向（x、y、z、左右、俯仰）。
    At([f64; 5]),
    /// 跑分：旁观，不找出生点。
    Bench([f64; 5]),
    /// 没有这个人（专用服务器）。
    Nobody,
}

/// 定好了种子、名字和地形，还没放进存档。
pub struct Prepared {
    /// None：不读写存档。
    pub save: Option<Save>,
    pub seed: i64,
    pub name: String,
    pub bare: Vec<(i32, i32)>,
    pub terrain: Arc<Terrain>,
    /// 主世界以外的世界，照建的次序。
    pub others: Vec<Other>,
    /// 0 号位的人的模式。
    pub mode: GameMode,
    saved: Option<WorldData>,
    allow_commands: bool,
    /// 新世界的；存过的读存档。
    difficulty: Difficulty,
    edits: std::collections::HashMap<(i32, i32), Arc<ColumnEdits>>,
    generated: Generated,
    packs: Packs,
    recipe: Option<Recipe>,
}

/// 读出来的和要新建的定下种子、地形。`new` 在没有存档时才用。地形建不出来（没有官方 jar、设置不对）时说明原因，什么也不写。
/// `dir_name` = 存档没写名字时用的。
pub fn prepare(cfg: &Config, loaded: Option<Loaded>, new: &Create, dir_name: &str) -> Result<Prepared, String> {
    let missing_generation = loaded.as_ref().is_some_and(|l| l.missing_generation);
    let (mut sv, saved, edits, mut generated, biomes) = match loaded {
        Some(l) => (Some(l.save), l.world, l.edits, l.generated, l.biomes),
        None => (None, None, Default::default(), Default::default(), BiomeEdits::default()),
    };
    let seed = saved.as_ref().map_or(new.seed, |w| w.seed);
    let name = match &saved {
        Some(w) if w.name.is_empty() => dir_name.into(),
        Some(w) => w.name.clone(),
        None => new.name.clone(),
    };
    let generator = match &saved {
        Some(w) => w.origin(),
        None => GeneratorData::of_preset(&new.preset, new.settings.as_ref())?,
    };
    let bare = saved.as_ref().map(|w| w.overworld.bare.clone()).unwrap_or_default();
    // 地形（结构）和命令引擎读同一份名单：模组 jar 和世界 datapacks 目录里启用的包；不存档的世界只有模组的
    let datapacks = cfg.dir.as_ref().map(|d| d.join("datapacks"));
    let packs = Packs::open(datapacks, saved.as_ref().and_then(|w| w.commands.as_ref()?.get("datapacks"))).with_jar(cfg.jar.clone());
    let mut sources = packs.paths();
    sources.extend(cfg.extra_packs.iter().cloned().map(world::PackAt::Path));
    let from_preset;
    let known = match &saved {
        Some(w) => Known::Saved(&w.dimensions),
        None => {
            from_preset = world::generator::installed().preset(&new.preset).map(|p| p.dimensions.clone()).unwrap_or_default();
            Known::Preset(&from_preset)
        }
    };
    let mut stems = stems::stems(known, &sources, cfg.jar.as_deref())?;
    let (preset, own) = generator.parts()?;
    // 数据包盖掉的主世界排在第一个，整个照数据包的，高度也是
    let over = stems.all.first().is_some_and(|s| s.id == world::dimension::overworld()).then(|| stems.all.remove(0).stem);
    let covered = over.is_some().then(|| (preset, own.clone()));
    let stem = over.unwrap_or(own);
    if missing_generation && stem.generator != world::generator::flat_id() && !edits.is_empty() {
        generated = Generated::legacy(edits.keys().copied());
    }
    let terrain = save::terrain(preset, stem, seed, &bare, &generated, &sources, cfg.jar.as_deref())?;
    let others = stems::build(stems.all, terrain.preset(), seed, &sources, cfg.jar.as_deref(), sv.as_ref())?;
    if let Some(sv) = &mut sv {
        (sv.dimensions, sv.covered) = (stems.keep, covered);
    }
    if !biomes.is_empty() {
        terrain.generator().load_biomes(&biomes);
    }
    let mods = cfg.hooks.mod_ids().iter().map(|id| id.to_string()).collect();
    let recipe = Recipe::new(seed, &terrain, Here { jar: cfg.jar.clone(), packs: sources, mods });
    // 从现在起新生成的列算现在这组地物；超平坦没有地物，不记（mod-worldgen design.md D6）
    if terrain.stem().generator != world::generator::flat_id() {
        generated.set_current(terrain.feature_set());
    }
    let mode = match &saved {
        // 房主的文件丢了：读完规则再换成世界的默认模式
        Some(w) => w.player.as_ref().map_or(GameMode::Survival, |p| p.game_mode()),
        None => new.mode,
    };
    Ok(Prepared {
        save: sv,
        seed,
        name,
        bare,
        terrain,
        others,
        mode,
        allow_commands: saved.as_ref().map_or(new.allow_commands, |w| w.allows_commands()),
        difficulty: if saved.is_none() { new.difficulty } else { Difficulty::default() },
        saved,
        edits,
        generated,
        packs,
        recipe,
    })
}

/// 新世界的地形建不建得出来。在建存档目录之前问，免得留下空的世界。
pub fn check_new(new: &Create, jar: Option<&Path>) -> Result<(), String> {
    GeneratorData::of_preset(&new.preset, new.settings.as_ref())?.terrain(new.seed, &[], &Default::default(), &[], jar).map(|_| ())
}

/// 打开好的世界，除了方块和 `Game`。
pub struct Opened {
    pub save: Option<Save>,
    pub seed: i64,
    pub name: String,
    pub bare: Vec<(i32, i32)>,
    /// `world.json` 里记的房主。
    pub host: Option<Uuid>,
    /// 客户端照着能算出一样的地形；None = 这个世界不能只凭种子算。
    pub recipe: Option<Recipe>,
}

impl Prepared {
    /// 把存档放进 `store` 和 `g`：先装事件总线再读档，然后是生物、玩家、掉落物、命令的数据。`g` 是刚建的，
    /// 0 号位的模式照 [`Self::mode`]。之后还要调 [`fire_load`]。
    pub fn restore(self, cfg: &Config, place: Place, time: Option<f64>, store: &mut ChunkStore, g: &mut Game) -> Opened {
        let Prepared { mut save, seed, name, bare, terrain, others, mut saved, edits, generated, mode, allow_commands, difficulty, packs, recipe } = self;
        let bench = matches!(place, Place::Bench(_));
        let host = saved.as_ref().and_then(|w| w.singleplayer_uuid).map(|u| u.0);
        if place == Place::Nobody {
            g.present = false;
            // 单人玩过的世界：房主和别人一样，自己进来时再从他的文件读
            if let Some(w) = &mut saved {
                w.split();
            }
        }
        let mut lv = sim::level::Level::new(seed as u64);
        lv.threads = Some(sim::sweep::Threads::new(store.pools().clone()));
        lv.flat = terrain.stem().generator == world::generator::flat_id();
        lv.kind = std::sync::Arc::new(terrain.stem().dimension.clone());
        lv.save_dir = cfg.dir.clone();
        // 树苗要长的树；先在后台读好，免得第一棵长的时候卡半秒
        lv.plants = std::sync::Arc::new(world::vanilla::Plants::new(cfg.jar.clone()));
        let plants = lv.plants.clone();
        std::thread::spawn(move || drop(plants.data().is_some()));
        // 先装事件总线：读档时模组的附件按它认附件类型
        lv.set_hooks(cfg.hooks.clone());
        if let Some(w) = &saved {
            w.overworld.level.restore(&mut lv, &edits);
            w.restore_shared(&mut lv);
        }
        store.load_edits(edits);
        store.keep_base_edits = save.as_ref().is_some_and(|s| s.covered.is_some());
        store.generated = generated;
        g.allow_commands = allow_commands;
        g.lv = lv;
        g.mobs = sim::mob::Mobs::new(seed as u64);
        g.mobs.set_hooks(cfg.hooks.clone());
        g.cmd.engine = sim::commands::Commands::with_packs(packs, &cfg.hooks);
        g.cmd.world = name.clone();
        g.cmd.debug_dir = cfg.debug.clone();
        g.cmd.local_time = Some(save::local_time);
        g.spawn = saved.as_ref().and_then(|w| w.overworld.level.spawn).map(|(p, y)| (p.into(), y));
        // 规则、难度、默认游戏模式、出生点的朝向（openspec 变更 commands-rules）；新世界的默认模式是建世界时选的
        (g.lv.default_mode, g.lv.difficulty) = (mode, difficulty);
        if let Some(w) = &saved {
            g.spawn_forced = w.spawn_forced.filter(|_| g.spawn.is_some());
            g.world_spawn_angle = w.world_spawn_angle.unwrap_or_default();
            if let Some(v) = &w.game_rules {
                sim::gamerules::restore(&mut g.lv, v);
            }
            if w.player.is_none() && !bench && place != Place::Nobody {
                g.player.set_mode(g.lv.default_mode);
            }
            g.lv.border = sim::border::Border::restore(w.overworld.border.as_ref());
            g.lv.forceloads = w.overworld.forceloads.iter().copied().collect();
        }
        g.lv.brief_mobs(&mut g.mobs);
        let mob_ids = saved.as_ref().map(|w| w.overworld.restore_mobs(&mut g.mobs)).unwrap_or_default();
        let me = saved.as_ref().and_then(|w| w.player.as_ref());
        // 新世界现找世界出生点，进过的用存下来的
        g.world_spawn = match &saved {
            Some(w) => w.world_spawn.map(Into::into),
            None if bench => None,
            None => {
                profile::zone!("world_spawn");
                game::spawn::world_spawn(&terrain)
            }
        };
        if place != Place::Nobody {
            stand(g, me, place, &terrain);
        }
        let drop_ids = saved.as_ref().map(|w| w.overworld.restore_drops(&mut g.drops)).unwrap_or_default();
        let mut ids = vec![(g.lv.dimension.as_str(), mob_ids, drop_ids)];
        for Other { id, terrain, files, .. } in others {
            let mut d = files.data.unwrap_or_default();
            let mut lv = sim::level::Level::new(seed as u64);
            lv.dimension = id;
            lv.kind = Arc::new(terrain.stem().dimension.clone());
            lv.set_hooks(cfg.hooks.clone());
            // 计划刻存的是还差几刻，读档时按共用的游戏刻还原。
            d.level.time = g.lv.time;
            d.level.restore(&mut lv, &files.edits);
            lv.border = sim::border::Border::restore(d.border.as_ref());
            lv.forceloads = d.forceloads.iter().copied().collect();
            let (mobs, drops) = g.add_level(lv);
            ids.push((id.as_str(), d.restore_mobs(mobs), d.restore_drops(drops)));
            let other = store.add_dimension(id, terrain);
            // 次维度的定义随数据包变化。即使熔炉熄火后和本次地形一样，读回物品时仍要能找到这格改动。
            other.keep_base_edits = save.is_some();
            other.load_edits(files.edits);
            other.generated = files.generated.unwrap_or_default();
            if let Some(sv) = &mut save {
                sv.other_bare.insert(id, d.bare);
            }
        }
        if let Some(v) = saved.as_ref().and_then(|w| w.commands.as_ref()) {
            let valid = valid_spans(v, g.lv.dimension.as_str());
            g.cmd.engine.restore_with(v, g.lv.time, |item, n| if valid { live_id(v, &ids, item, n) } else { None });
        }
        g.time.set(time.or(saved.as_ref().map(|w| w.time)).unwrap_or(0.0));
        Opened { save, seed, name, bare, host, recipe }
    }

    /// 是不是新建的。
    pub fn created(&self) -> bool {
        self.saved.is_none()
    }
}

/// 0 号位的人站好，拿回他的东西。
fn stand(g: &mut Game, me: Option<&PlayerData>, place: Place, terrain: &Terrain) {
    if me.is_none() && g.world_spawn.is_some() {
        g.go_to_spawn();
    }
    if let Place::At([x, y, z, yaw, pitch]) | Place::Bench([x, y, z, yaw, pitch]) = place {
        g.place(DVec3::new(x, y, z), yaw as f32, pitch as f32);
    } else if let Some(p) = me {
        p.stand(g);
    } else if let Some(angle) = terrain.spawn_angle() {
        g.player.y_rot = angle;
    }
    // 模组挂在玩家上的数据和物品栏：跳到指定位置时也要恢复
    if let Some(p) = me {
        p.hand_back(g);
        p.remount(g);
        // 跳到别处的不带着坐骑，坐骑留在原来的地方
        if matches!(place, Place::At(_) | Place::Bench(_)) {
            g.ride = None;
        }
    }
}

fn valid_spans(v: &Value, first: &str) -> bool {
    let Some(levels) = v.get("levels") else { return true };
    let Some(spans) = levels.as_array() else { return false };
    let mut seen = std::collections::HashSet::new();
    spans.first().and_then(|s| s[0].as_str()) == Some(first)
        && spans.iter().all(|s| s[0].as_str().is_some_and(|name| seen.insert(name)) && s[1].is_u64() && s[2].is_u64())
}

/// 存档里每个维度各占一段；缺失、错代或长度不符的那一段不认，也不按盘上的数字分配内存。
fn live_id(v: &Value, ids: &[(&str, Vec<u32>, Vec<u32>)], item: bool, mut n: usize) -> Option<u32> {
    let Some(levels) = v.get("levels") else {
        return if item { &ids.first()?.2 } else { &ids.first()?.1 }.get(n).copied();
    };
    for span in levels.as_array()? {
        let count = usize::try_from(span[1 + usize::from(item)].as_u64()?).ok()?;
        let name = span[0].as_str()?;
        let list = ids.iter().find(|(id, ..)| *id == name).map(|(_, mobs, drops)| if item { drops } else { mobs });
        if list.is_some_and(|l| l.len() != count) {
            return None;
        }
        if n < count {
            return list?.get(n).copied();
        }
        n -= count;
    }
    None
}

#[test]
fn missing_dimension_leaves_a_gap_in_entity_indices() {
    let ids = [("a", vec![3], vec![]), ("c", vec![5], vec![9])];
    let v = serde_json::json!({"levels": [["a", 1, 0], ["b", 1, 2], ["c", 1, 1]]});
    assert_eq!(live_id(&v, &ids, false, 1), None);
    assert_eq!(live_id(&v, &ids, false, 2), Some(5));
    assert_eq!(live_id(&v, &ids, true, 0), None);
    assert_eq!(live_id(&v, &ids, true, 2), Some(9));
    let broken = serde_json::json!({"levels": [["a", u64::MAX, 0]]});
    assert_eq!(live_id(&broken, &ids, false, 0), None);
    let shifted = serde_json::json!({"levels": [["a", 0, 0], ["c", 1, 1]]});
    assert_eq!(live_id(&shifted, &ids, false, 0), None, "前一段的长度不对时不能把标签给下一段");
}

fn each_level<W: EditWorld>(g: &mut Game, w: &mut W, mut f: impl FnMut(&mut Game, &mut W)) {
    f(g, w);
    for id in g.other_levels() {
        g.in_level(id, w, &mut f).expect("世界没有对应的区块仓库");
    }
}

/// 世界加载事件（mod-registry design.md D8）：恢复完以后、第一刻之前触发，交出的命令照常执行。
pub fn fire_load(g: &mut Game, w: &mut impl EditWorld) {
    if g.lv.hooks.has::<sim::hooks::LevelLoad>() {
        each_level(g, w, |g, w| {
            let cmds = g.lv.fire_world::<sim::hooks::LevelLoad>(&Sight(&*w), |level| sim::hooks::LevelLoad { level });
            run(cmds, g, w);
        });
    }
    // 加载事件划好保留区之后、进入第一帧之前，备齐读档带回来的强制列。
    for id in g.other_levels() {
        g.in_level(id, w, |g, w| g.prepare_beside(w)).expect("世界没有对应的区块仓库");
    }
}

/// 执行世界事件交出的命令（方块命令、世界和方块实体的附件、玩家命令）。
fn run(cmds: Vec<sim::hooks::Cmd>, g: &mut Game, w: &mut impl EditWorld) {
    if !cmds.is_empty() {
        game::bus::apply(cmds, &mut g.player, &mut g.inv, w, &mut g.lv, &mut g.hands_on.note);
    }
}

/// 0 号位是谁。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// 单人：房主。
    Host,
    /// 专用服务器：没有房主，坐 0 号位的和别人一样。存档里以前记着的房主照留。
    Nobody(Option<Uuid>),
}

/// 存档里世界的名字、种子这些。
pub struct Info<'a> {
    pub name: &'a str,
    pub seed: i64,
    pub bare: &'a [(i32, i32)],
    pub owner: Owner,
}

/// 保存世界：取好这次要写的内容，交给后台线程写（主线程只复制引用，不等磁盘）。
pub fn save<W: Stored>(sv: &mut Save, g: &mut Game, w: &mut W, info: Info) {
    if !sv.can_save() {
        return;
    }
    g.settle_pending_xp(&*w);
    g.settle_pending_drops();
    // 通用机械的网：缓冲写回各段再存
    sim::place::Edits::new(&Sight(&*w), &mut g.lv).mek_net_flush();
    settle_wear(g);
    g.lend_to_mobs();
    let player = PlayerData::of(g);
    // 有人骑着的坐骑写在骑手的文件里，不写进世界，不然再打开时多一只（`Entity.shouldBeSaved`）
    let ridden: Vec<u32> = g.riders().map(|r| r.1).collect();
    let mut aside = Vec::new();
    for i in (0..g.mobs.list.len()).rev() {
        if ridden.contains(&g.mobs.list[i].id) {
            aside.push((i, g.mobs.list.remove(i)));
        }
    }
    let level = save::LevelData::capture(&g.lv, g.spawn);
    level.retain_blocks(&g.lv, w.store_mut());
    let mut data = WorldData::capture(info.name, info.seed, g.time.now(), player, &g.drops, level, &g.mobs);
    match &sv.covered {
        Some((preset, stem)) => data.set_terrain(*preset, stem),
        None => {
            let t = w.store_mut().terrain();
            data.set_terrain(t.preset(), t.stem());
        }
    }
    data.set_shared(&g.lv.shared);
    data.dimensions = sv.dimensions.clone();
    data.overworld.bare = info.bare.to_vec();
    data.world_spawn = g.world_spawn.map(|p| p.to_array());
    data.world_spawn_angle = Some(g.world_spawn_angle).filter(|a| *a != [0.0; 2]);
    data.spawn_forced = g.spawn_forced;
    data.singleplayer_uuid = Some(UuidText(uuid(g)));
    // 全是默认的不写。默认模式不是生存也要写：房主的文件丢了还知道（openspec 变更 player-data D2）
    let host_mode = (info.owner == Owner::Host).then_some(g.player.mode);
    let plain = host_mode.is_none_or(|m| m == GameMode::Survival) &&sim::gamerules::is_default(&g.lv, GameMode::Survival);
    data.game_rules = (!plain).then(|| sim::gamerules::save(&g.lv));
    data.overworld.border = g.lv.border.save();
    data.overworld.forceloads = g.lv.forceloads.iter().copied().collect();
    let (mut mobs, mut drops) = command_ids(g);
    let mut spans = vec![(g.lv.dimension.as_str(), mobs.len(), drops.len())];
    for (i, m) in aside.into_iter().rev() {
        g.mobs.list.insert(i, m);
    }
    // 生存、不允许是“没有这一项”读出来的样子，不写（见 `WorldData::allows_commands`）
    let on = g.allow_commands;
    data.allow_commands = (on || host_mode == Some(GameMode::Creative)).then_some(on);
    let mut players: Vec<_> = data.split().into_iter().collect();
    let mut others = g.ids();
    match info.owner {
        Owner::Host => {
            others.remove(0);
        }
        Owner::Nobody(before) => {
            players.clear();
            data.singleplayer_uuid = before.map(UuidText);
        }
    }
    for id in others {
        players.extend(g.as_player(id, |g| {
            settle_wear(g);
            (uuid(g), PlayerFile::of(g))
        }));
    }
    let own = data.detach();
    let mut parts = vec![sv.part(world::dimension::overworld(), w.store_mut(), own)];
    for id in g.other_levels() {
        g.in_level(id, w, |g, w| {
            g.settle_pending_xp(&*w);
            g.settle_pending_drops();
            sim::place::Edits::new(&Sight(&*w), &mut g.lv).mek_net_flush();
            g.lend_to_mobs();
            let mut d = save::DimensionData::capture(&g.drops, save::LevelData::local(&g.lv), &g.mobs);
            d.level.retain_blocks(&g.lv, w.store_mut());
            d.border = g.lv.border.save();
            d.forceloads = g.lv.forceloads.iter().copied().collect();
            d.bare = sv.other_bare.get(&id).cloned().unwrap_or_default();
            parts.push(sv.part(id, w.store_mut(), d));
            let (m, i) = command_ids(g);
            spans.push((id.as_str(), m.len(), i.len()));
            mobs.extend(m);
            drops.extend(i);
        }).expect("世界没有对应的区块仓库");
    }
    let mut commands = g.cmd.engine.save(&mobs, &drops, g.lv.time);
    if spans.len() > 1 {
        commands["levels"] = serde_json::json!(spans);
    }
    data.commands = Some(commands);
    sv.submit(data, parts, players);
    // 世界保存事件：这次要写的已经交出去了，交出的命令照常执行，改的东西进下一次保存
    if g.lv.hooks.has::<sim::hooks::LevelSave>() {
        each_level(g, w, |g, w| {
            let cmds = g.lv.fire_world::<sim::hooks::LevelSave>(&Sight(&*w), |level| sim::hooks::LevelSave { level });
            run(cmds, g, w);
        });
    }
}

/// 存进 `world.json` 的命令数据。生物的次序同 `DimensionData::capture`：活着的，照 `Mobs::list`。
fn command_ids(g: &Game) -> (Vec<u32>, Vec<u32>) {
    let mobs: Vec<u32> = g.mobs.list.iter().filter(|m| m.alive()).map(|m| m.id).collect();
    // 会存进存档的掉落物，次序同 `DimensionData::capture`、`DimensionData::restore_drops`
    let drops: Vec<u32> = g.drops.list.iter().filter(|i| i.picked.is_none() && save::pack(Some(i.stack.clone())).is_some()).map(|i| i.id).collect();
    (mobs, drops)
}

/// 挨打掉的耐久平时一刻里才写回物品栏：写他的存档之前先写回去，不然坏了的盾牌重进又在。
fn settle_wear(g: &mut Game) {
    game::gear::settle(&mut g.player, &mut g.inv);
}

/// 正换在上面的那个人的 UUID。
fn uuid(g: &Game) -> Uuid {
    Uuid(g.cmd.me.id())
}

/// 进来一个人：有存档就照上次的样子，没有就是新来的，在世界出生点、世界的默认模式（`PlayerList.placeNewPlayer`）。
/// 返回他的编号。他的存档是更新版本的游戏写的就进不来，说明原因。
pub fn join(sv: Option<&Save>, g: &mut Game, me: sim::commands::Me) -> Result<u32, String> {
    let file = match sv {
        Some(s) => s.player(Uuid(me.id()))?,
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

/// 走一个人：关掉开着的容器，马上写他的存档，他骑着的坐骑跟着他走（`PlayerList.remove`）。
pub fn leave(sv: Option<&mut Save>, g: &mut Game, id: u32, w: &mut impl EditWorld) {
    let Some((who, file, ride)) = g.as_player(id, |g| {
        g.close_container(w);
        g.wake(w); // 照 ServerPlayer.disconnect，不然床一直算有人
        settle_wear(g);
        (uuid(g), PlayerFile::of(g), g.ride.take())
    }) else {
        return;
    };
    if let Some(m) = ride {
        g.mobs.depart(m);
    }
    g.leave(id);
    if let Some(s) = sv {
        s.put_player(who, file);
    }
}

/// 关闭世界：最后保存一次（有存档时），等后台线程写完。
pub fn close<W: Stored>(sv: &mut Option<Save>, g: &mut Game, w: &mut W, info: Info) {
    // 关容器、存盘之前就算停了（`MinecraftServer.runServer` 的 finally）：这以后交来的任务当场办，不排队
    if let Some(t) = g.lv.hooks.tasks() {
        t.stopped();
    }
    // 关掉开着的容器、还躺着的先起来再存，同 [`leave`]；刚离开床、还没写的也写掉
    for id in g.ids() {
        g.as_player(id, |g| {
            g.close_container(w);
            g.wake(w);
        });
    }
    g.settle_beds(w);
    if let Some(s) = sv.as_mut() {
        save(s, g, w, info);
    }
    if let Some(mut s) = sv.take() {
        s.finish();
    }
    // 照 LevelEvent.Unload：之后世界不再保存，交出的命令丢掉
    if g.lv.hooks.has::<sim::hooks::LevelUnload>() {
        each_level(g, w, |g, w| {
            let _ = g.lv.fire_world::<sim::hooks::LevelUnload>(&Sight(&*w), |level| sim::hooks::LevelUnload { level });
        });
    }
    // 还没送达的客户端消息丢掉，不带进下一个世界（事件总线各个世界共用；mod-interaction-events D12）
    g.lv.hooks.clear_payloads();
}
