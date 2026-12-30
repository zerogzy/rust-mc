//! 专用服务器的世界（openspec 变更 dedicated-world D4、D5）：开哪个、怎么往前走、什么时候存。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use game::step::Budget;
use game::{Client, Game, NoHost, Round};
use glam::DVec3;
use sim::commands::Me;
use sim::gamerules::Difficulty;
use sim::hooks::Hooks;
use sim::hooks::command::PermissionLevel;
use sim::player::GameMode;
use sim::uses::Menu;
use world::chunks::Center;
use world::wire::View;

use crate::integrated::{Opening, guest_view};
use crate::level_server::Server;
use crate::sync::own::permission;
use crate::properties::DedicatedServerProperties;
use crate::words;
use crate::world::StoreEdit;
use crate::world::recipe::Recipe;
use crate::world::save::{self, Save};
use crate::world::session::{self, Config, Create, Info, Owner, Place};

/// 多久自动存一次（秒），最少几刻，照 `MinecraftServer.computeNextAutosaveInterval`。
const AUTOSAVE_SECONDS: f32 = 300.0;
const AUTOSAVE_LEAST: u32 = 100;
/// 单人存得勤一些。
const HOST_AUTOSAVE_SECONDS: f32 = 20.0;
/// 一刻里补跑世界最多花这么久，剩下的留给收发。
const BUDGET: Duration = Duration::from_millis(40);
/// 视野最多多远，照 `ChunkMap.setServerViewDistance`。
const VIEW: std::ops::RangeInclusive<i32> = 2..=32;
const NORMAL: &str = "minecraft:normal";
const FLAT: &str = "minecraft:flat";

/// 开世界要的、不在 `server.properties` 里的东西。库不认识模组名单，由程序建好传进来（design.md D3）。
#[derive(Clone)]
pub struct WorldSetup {
    pub hooks: Arc<Hooks>,
    /// 官方 jar：原版地形从里面读。
    pub jar: Option<PathBuf>,
    pub pools: Arc<jobs::Pools>,
    /// 官方语言文件里的文字：控制台、日志和 `say` 这些由服务器写成字的用。没有也行，显示语言键。
    pub words: HashMap<String, String>,
}

impl WorldSetup {
    /// 没有模组，也没有官方 jar（只开得了超平坦）。线程池整个进程共用一份。测试用。
    pub fn plain() -> WorldSetup {
        static POOLS: LazyLock<Arc<jobs::Pools>> = LazyLock::new(|| Arc::new(jobs::build_pools(&jobs::topology())));
        WorldSetup { hooks: Hooks::shared_empty(), jar: None, pools: POOLS.clone(), words: HashMap::new() }
    }
}

/// 这一刻世界动了没有。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Ran,
    /// 没有人，从这一刻起停下（`pause-when-empty-seconds`）。
    Paused,
    /// 还停着。
    Still,
}

pub(crate) struct Level {
    pub game: Game,
    pub edit: StoreEdit,
    /// 刚走完的一刻里的声音、粒子和别的表现，等 [`crate::Server::effects_of`] 取走。
    pub round: Round,
    /// 这一刻里谁打开了什么界面，等 [`crate::Server::open_pages`] 取走。
    pub opened: Vec<(u32, Menu)>,
    /// 玩家最多看多远（`view-distance`）。
    pub view: i32,
    /// 远景画到多远（格）：这么远以内存档里改过的地表要算出来。0 = 没有远景。
    far: i32,
    save: Option<Save>,
    name: String,
    seed: i64,
    bare: Vec<(i32, i32)>,
    owner: Owner,
    /// 客户端照着能算出一样的地形，见 [`session::Opened::recipe`]。
    pub recipe: Option<Recipe>,
    /// 多久自动存一次（秒）。
    autosave: f32,
    empty_ticks: u32,
    until_save: u32,
    /// 刻速超过 20 时还欠世界几刻。
    owed: f64,
}

/// `GameType` 的编号换成模式。没有冒险模式，当生存（`docs/总纲/内容取舍.md`）。
pub(super) fn mode(id: u8) -> GameMode {
    match id {
        1 => GameMode::Creative,
        3 => GameMode::Spectator,
        _ => GameMode::Survival,
    }
}

impl Level {
    /// 开 `dir` 下 `level-name` 那个世界，没有就照配置新建。返回的文字要记进日志。
    pub fn open(dir: &Path, p: &DedicatedServerProperties, setup: &WorldSetup) -> Result<(Level, Vec<String>), String> {
        let mut warnings = Vec::new();
        let cfg = Config { dir: Some(dir.join(&p.level_name)), jar: setup.jar.clone(), extra_packs: &[], hooks: setup.hooks.clone(), debug: Some(dir.join("debug")) };
        let new = create(p, &mut warnings);
        let exists = dir.join(&p.level_name).join("world.json").exists();
        if !exists {
            session::check_new(&new, setup.jar.as_deref())?;
        }
        let loaded = save::open(dir, &p.level_name)?;
        let prepared = session::prepare(&cfg, Some(loaded), &new, &p.level_name)?;
        let created = prepared.created();
        let view = p.view_distance.clamp(*VIEW.start(), *VIEW.end());
        // 仓库按圆加载，半径 n + 2；玩家的视野是圆角的方，最远的一角差不到 r + 2.83
        let mut edit = StoreEdit::new(prepared.terrain.clone(), view + 1, setup.pools.clone());
        let mut game = Game { waits: true, ..Game::new(DVec3::new(0.5, 150.0, 0.5), GameMode::Spectator) };
        game.cmd.words = Arc::new(words::with_ours(setup.words.clone()));
        let session::Opened { save, seed, name, bare, host, recipe } = prepared.restore(&cfg, Place::Nobody, None, &mut edit.store, &mut game);
        game.lv.threads = Some(sim::sweep::Threads::new(setup.pools.clone()));
        game.sim_radius = p.simulation_distance.clamp(*VIEW.start(), *VIEW.end());
        // 这两样每次开服都照配置（`DedicatedServer.initServer`、`forceDifficulty`）
        game.lv.default_mode = mode(p.gamemode);
        game.lv.difficulty = if p.hardcore { Difficulty::Hard } else { Difficulty::ALL[usize::from(p.difficulty.min(3))] };
        // 命令树多了专用服务器的，函数按另一级权限解析，所以重读一遍
        let engine = &mut game.cmd.engine;
        engine.set_dedicated(true);
        engine.set_function_level(permission(p.function_permission_level));
        engine.reload(&setup.hooks);
        session::fire_load(&mut game, &mut edit);
        // 存档里记着的单人房主，照留
        let owner = Owner::Nobody(host);
        let mut level = Level { game, edit, round: Round::default(), opened: Vec::new(), view, far: 0, save, name, seed, bare, owner, recipe, autosave: AUTOSAVE_SECONDS, empty_ticks: 0, until_save: autosave_interval(20.0, AUTOSAVE_SECONDS), owed: 0.0 };
        if created {
            level.save();
        }
        Ok((level, warnings))
    }

    /// 单人的世界，0 号位是房主（openspec 变更 server-thread）。他在自己的客户端里走路，和来客一样。
    pub fn host(o: &Opening) -> Result<Level, String> {
        let jar = o.setup.jar.clone();
        let cfg = Config { dir: o.saves.as_ref().map(|d| d.join(&o.dir_name)), jar, extra_packs: &o.extra_packs, hooks: o.setup.hooks.clone(), debug: o.debug.clone() };
        let loaded = match &o.saves {
            Some(saves) => {
                if !saves.join(&o.dir_name).join("world.json").exists() {
                    session::check_new(&o.new, o.setup.jar.as_deref())?;
                }
                Some(save::open(saves, &o.dir_name)?)
            }
            None => None,
        };
        let prepared = session::prepare(&cfg, loaded, &o.new, &o.dir_name)?;
        let created = prepared.created();
        let mut edit = StoreEdit::new(prepared.terrain.clone(), o.view, o.setup.pools.clone());
        edit.screen = true;
        let mut game = Game::new(DVec3::new(0.5, 150.0, 0.5), prepared.mode);
        game.cmd.words = Arc::new(words::with_ours(o.setup.words.clone()));
        let session::Opened { save, seed, name, bare, recipe, .. } = prepared.restore(&cfg, o.place, o.time, &mut edit.store, &mut game);
        game.set_me(Me::new(&o.me.name, o.me.id.0));
        game.lv.threads = Some(sim::sweep::Threads::new(o.setup.pools.clone()));
        game.sim_radius = o.sim_radius;
        game.client.view_distance = o.view;
        // 谁脚下的地形没到谁自己等着，世界照走
        (game.waits, game.walks) = (true, Some(Default::default()));
        session::fire_load(&mut game, &mut edit);
        let mut level = Level { game, edit, round: Round::default(), opened: Vec::new(), view: o.view, far: o.far, save, name, seed, bare, owner: Owner::Host, recipe, autosave: HOST_AUTOSAVE_SECONDS, empty_ticks: 0, until_save: autosave_interval(20.0, HOST_AUTOSAVE_SECONDS), owed: 0.0 };
        if created {
            level.save();
        }
        Ok(level)
    }

    pub fn seed(&self) -> i64 {
        self.seed
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// 单人改了视距。
    pub fn set_view(&mut self, view: i32, sim_radius: i32, far: i32) {
        (self.view, self.far) = (view, far);
        self.edit.store.set_view(view);
        (self.game.sim_radius, self.game.client.view_distance) = (sim_radius, view);
    }

    /// 办局域网来客的进出。
    pub fn admit(&mut self, server: &mut Server) {
        server.admit(&mut self.game, self.save.as_mut(), &mut self.edit, guest_view(self.view));
        // 没有来客时世界也不等房主
        self.game.waits = true;
    }

    /// 出错了：不再存，已经交给后台的等它写完。
    pub fn abandon(&mut self) {
        if let Some(t) = self.game.lv.hooks.tasks() {
            t.stopped();
        }
        if let Some(mut s) = self.save.take() {
            s.finish();
        }
    }

    /// 进来一个人，返回他的编号。`forced` = 不管他上次是什么模式都用这个（`force-gamemode`）。
    pub fn join(&mut self, me: Me, op: PermissionLevel, client: Client, forced: Option<GameMode>) -> Result<u32, String> {
        let id = session::join(self.save.as_ref(), &mut self.game, me)?;
        self.game.as_player(id, |g| {
            (g.op, g.client, g.walks) = (Some(op), client, Some(Default::default()));
            if let Some(m) = forced {
                g.player.set_mode(m);
            }
        });
        Ok(id)
    }

    pub fn leave(&mut self, id: u32) {
        session::leave(self.save.as_mut(), &mut self.game, id, &mut self.edit);
    }

    /// 走一刻。`pause_after` = 没有人多少秒以后停下，不大于 0 是不停。
    pub fn tick(&mut self, pause_after: i32, auto_save: bool) -> Step {
        let limit = u32::try_from(pause_after).unwrap_or(0).saturating_mul(20);
        if limit > 0 {
            let empty = self.game.crowd() == 0 && !self.game.lv.tick.is_sprinting();
            self.empty_ticks = if empty { self.empty_ticks.saturating_add(1) } else { 0 };
            if self.empty_ticks == limit {
                if auto_save {
                    self.save();
                }
                return Step::Paused;
            }
            if self.empty_ticks > limit {
                return Step::Still;
            }
        }
        self.round = self.game.tick_all::<_, NoHost>(&mut self.edit, &mut []);
        self.catch_up();
        self.opened = crate::action::opened(&mut self.game, &mut self.edit, &self.round);
        let centers: Vec<Center> = self.game.ids().iter().filter_map(|&id| self.game.body_of(id)).map(|p| Center { col: column(p.pos), speed: ((p.pos.x - p.old_pos.x) * 20.0, (p.pos.z - p.old_pos.z) * 20.0) }).collect();
        self.edit.store.set_forced(self.game.lv.forced_columns());
        self.edit.update(&centers);
        if self.far > 0 {
            self.edit.store.far_tops(self.far);
        }
        self.settle();
        // 刻速改小了，等着的那次也提前（`onTickRateChanged`）
        let interval = autosave_interval(self.game.lv.tick.rate(), self.autosave);
        self.until_save = self.until_save.min(interval).saturating_sub(1);
        if self.until_save == 0 {
            if auto_save {
                self.save();
            }
            self.until_save = interval;
        }
        Step::Ran
    }

    /// 两刻之间收生成好的列（[`StoreEdit::again`]）。暂停的时候只走这里。
    pub fn again(&mut self) {
        self.edit.again();
        self.settle();
    }

    /// 刚生成的列里结构带的生物和方块实体数据放进世界。每次收完列马上做：方块和"生成过"已经记下了，
    /// 拖到下一次收列，中间存盘退出或者这一列被卸掉，箱子就永远是空的。
    fn settle(&mut self) {
        let mobs = std::mem::take(&mut self.edit.store.spawned);
        self.game.settle_structure_mobs(&mut self.edit, mobs);
        let data = std::mem::take(&mut self.edit.store.block_data);
        self.game.settle_structure_data(&mut self.edit, data);
    }

    /// 刻速超过 20 或在冲刺：这一刻里补跑只有世界的几刻，和单人的 `Controller::rate_frame` 一样。
    fn catch_up(&mut self) {
        let rate = self.game.lv.tick.rate() as f64;
        let mut owed = if rate > 20.0 { self.owed + rate / 20.0 - 1.0 } else { 0.0 };
        let budget = Budget::new(BUDGET);
        while let Some(t) = self.game.extra_tick(&mut self.edit, &mut owed, &budget) {
            self.round.shows.extend(t.shows);
        }
        // 跟不上就不追了
        self.owed = owed.min(rate);
    }

    /// 交给后台线程写。
    pub fn save(&mut self) {
        let Some(mut sv) = self.save.take() else { return };
        let info = Info { name: &self.name, seed: self.seed, bare: &self.bare, owner: self.owner };
        session::save(&mut sv, &mut self.game, &mut self.edit, info);
        self.save = Some(sv);
    }

    /// 上一次存盘有没有没写成的。
    pub fn save_failed(&mut self) -> bool {
        self.save.as_mut().is_some_and(|s| {
            s.poll(&mut self.edit.store);
            s.error
        })
    }

    /// 最后存一次，等写完。
    pub fn close(&mut self) {
        let mut sv = self.save.take();
        let info = Info { name: &self.name, seed: self.seed, bare: &self.bare, owner: self.owner };
        session::close(&mut sv, &mut self.game, &mut self.edit, info);
    }
}

/// 隔多少刻自动存一次。数的是服务器的刻，刻速再高也是每秒 20 刻。
fn autosave_interval(rate: f32, seconds: f32) -> u32 {
    ((rate.min(20.0) * seconds) as u32).max(AUTOSAVE_LEAST)
}

/// 他在哪一列、看多远：自己要的和服务器给的（`most`）取小的。
pub(crate) fn view_of(game: &Game, id: u32, most: i32) -> Option<View> {
    let asked = match game.id == id {
        true => game.client.view_distance,
        false => game.others.iter().find(|o| o.id == id)?.client.view_distance,
    };
    Some(View { center: column(game.body_of(id)?.pos), radius: asked.clamp(*VIEW.start(), most) })
}

fn column(p: DVec3) -> (i32, i32) {
    ((p.x.floor() as i32) >> 4, (p.z.floor() as i32) >> 4)
}

/// 配置里写的新世界（`WorldDimensionData.create`、`WorldOptions.parseSeed`）。
fn create(p: &DedicatedServerProperties, warnings: &mut Vec<String>) -> Create {
    let registry = world::generator::installed();
    let named = match p.level_type.as_str() {
        "default" => NORMAL,
        other => other,
    };
    let preset = match registry.preset(named) {
        Some(preset) => preset.id.as_str().to_owned(),
        None => {
            warnings.push(format!("server.properties 里 level-type 的值不对：{}，改用 {NORMAL}", p.level_type));
            NORMAL.to_owned()
        }
    };
    // 只有超平坦看它
    let settings = (preset == FLAT && !p.generator_settings.trim().is_empty() && p.generator_settings.trim() != "{}")
        .then(|| serde_json::from_str(&p.generator_settings))
        .transpose()
        .unwrap_or_else(|e| {
            warnings.push(format!("server.properties 里 generator-settings 不是 JSON：{e}，用预设里的"));
            None
        });
    Create { name: p.level_name.clone(), seed: save::seed_of(&p.level_seed), mode: mode(p.gamemode), allow_commands: false, difficulty: Difficulty::default(), preset, settings }
}

#[cfg(test)]
mod tests {
    use super::*;

    // vanilla-structures / 结构里的生物 / 放一次：专用服务器上由服务端自己放。超平坦没有结构，队列里的由测试排
    #[test]
    fn 结构带的生物由服务端放() {
        let dir = std::env::temp_dir().join(format!("rmc-test-level-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("server.properties");
        std::fs::write(&file, format!("level-type={FLAT}")).unwrap();
        let (p, _) = DedicatedServerProperties::load(&file).unwrap();
        let (mut level, _) = Level::open(&dir, &p, &WorldSetup::plain()).unwrap();
        assert!(level.game.mobs.list.is_empty(), "前提：世界里没有生物");
        // 模板里写的也要载入：半大的、只剩 3 点血
        let nbt: std::sync::Arc<world::generator::Compound> = std::sync::Arc::new([("Age".to_string(), world::generator::NbtTag::Int(-1000)), ("Health".to_string(), world::generator::NbtTag::Float(3.0))].into());
        for id in ["minecraft:cat", "minecraft:no_such_mob"] {
            level.edit.store.spawned.push(world::generator::Mob { id: id.into(), pos: [3.5, 64.0, 5.5], yaw: 0.0, nbt: nbt.clone(), finalize: true });
        }
        level.tick(0, false);
        let found: Vec<_> = level.game.mobs.list.iter().map(|m| (m.kind, m.has(sim::mob::flag::KEEP), m.baby(), m.health)).collect();
        let absent = level.game.absent_mobs.clone();
        level.close();
        drop(level);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found, [(sim::mob::kind_of(world::Identifier::parse("minecraft:cat").unwrap()).unwrap(), true, true, 3.0)]);
        assert_eq!(absent, [("minecraft:no_such_mob".to_string(), 1)].into());
    }
}
