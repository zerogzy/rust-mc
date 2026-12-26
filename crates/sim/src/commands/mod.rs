//! 原版 26.3 的命令和函数文件（openspec 变更 vanilla-commands）。和模组指令（`hooks/command.rs`）的区别：执行函数当场读写世界，
//! 下一行命令看得到上一行的改动（design.md Context）。
//!
//! - [`Commands`]：引擎自己的状态（记分板、标签、存储、排期、函数库）和入口；
//! - [`Host`]：引擎要用的世界、玩家、生物、物品栏、聊天栏，client 和测试各实现一份。

mod args;
mod cmd;
mod component;
mod coords;
mod entity;
mod exec;
mod function;
mod ids;
pub mod nbt;
pub mod path;
pub mod scoreboard;
mod selector;
pub mod snbt;
mod source;
mod tree;

pub use cmd::poi_tags;
pub use entity::EntityId;
pub use tree::Parsed;

use crate::hooks::Hooks;
use crate::hooks::command::{CommandError, Feedback, PermissionLevel, Text};
use crate::item::Slot;
use crate::level::{Level, View};
use crate::mob::Mobs;
use crate::place::Edits;
use crate::player::Player;
use glam::DVec3;
use modjar::pack::Pack;
use nbt::Tag;
use scoreboard::Scoreboard;
use serde_json::{Value, json};
use source::Source;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::OnceLock;

/// 物品栏里主栏、盔甲、副手在 [`Host::slot`] 里的下标。
pub const MAIN_SLOTS: usize = 36;
pub const ARMOR_SLOT: usize = 36;
pub const OFFHAND_SLOT: usize = 40;
pub const ALL_SLOTS: usize = 41;

/// 标题上的变化（`title` 命令）。文字带的是颜色 `0xRRGGBB`。
#[derive(Clone, Debug, PartialEq)]
pub enum TitleCmd {
    Title(String, Option<u32>),
    Subtitle(String, Option<u32>),
    Actionbar(String, Option<u32>),
    /// 淡入、停留、淡出的刻数。
    Times(i32, i32, i32),
    Clear,
    /// 连时间也变回默认的。
    Reset,
}

/// 引擎要用的一局游戏。改动当场生效。
pub trait Host {
    fn level(&self) -> &Level;
    fn level_mut(&mut self) -> &mut Level;
    fn view(&self) -> &dyn View;
    fn player(&self) -> &Player;
    fn player_mut(&mut self) -> &mut Player;
    fn mobs(&self) -> &Mobs;
    fn with_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs, &dyn View));
    /// 改方块；`f` 返回以后处理完受影响的邻居，写回世界。
    fn edit(&mut self, f: &mut dyn FnMut(&mut Edits));
    /// 时刻（`Level.getDefaultClockTime`）。
    fn clock(&self) -> i64;
    fn set_clock(&mut self, t: i64);
    /// 玩家的第几格：0..36 主栏（前 9 格是快捷栏），36..40 头、胸、腿、脚，40 副手。
    fn slot(&self, i: usize) -> Slot;
    fn set_slot(&mut self, i: usize, s: Slot);
    /// 手里拿的是主栏第几格。
    fn selected(&self) -> usize;
    /// 放进物品栏，返回放不下的个数（`Inventory.add`）。
    fn give(&mut self, s: crate::item::Stack) -> u8;
    /// 玩家被传送了：位置已经改好。
    fn teleported(&mut self) {}
    /// 聊天栏多一行。
    fn message(&mut self, text: String, color: Option<u32>);
    fn title(&mut self, t: TitleCmd);
    /// 语言键和参数变成字；没有这个键时返回键本身。
    fn translate(&self, key: &str, args: &[String]) -> String;
    /// 物品显示的名字。
    fn item_name(&self, id: world::BlockId) -> String;
    /// 世界重生点。
    fn spawn_point(&self) -> DVec3;
    /// 改世界出生点和朝向（`ServerLevel.setRespawnData`）。没有出生点的宿主不用管。
    fn set_world_spawn(&mut self, _pos: glam::IVec3, _yaw: f32, _pitch: f32) {}
    /// 改玩家的重生点，强制的（`ServerPlayer.setRespawnPosition`，`forced` 是真）。
    fn set_respawn(&mut self, _pos: glam::IVec3, _yaw: f32, _pitch: f32) {}
    /// 这个世界的地形（`/locate`、`/place` 要问它结构）；没有的宿主那两条命令报结构不存在。
    fn terrain(&self) -> Option<&world::terrain_gen::Terrain> {
        None
    }
    /// 一整列的方块（`/locate poi` 要整列扫）；没加载是 None。
    fn column(&self, _cx: i32, _cz: i32) -> Option<std::sync::Arc<world::Column>> {
        None
    }
}

/// 执行一行的结果。
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// 第一个错误。分叉出来的执行者各自的错误不算（`execute as` 之后的）。
    pub error: Option<CommandError>,
    /// 每个执行者一个：成没成、返回的数。
    pub results: Vec<(bool, i32)>,
    pub feedback: Vec<Feedback>,
}

/// 排着的一个函数。
#[derive(Clone, Debug, PartialEq)]
struct Scheduled {
    at: u64,
    /// 函数的名字；标签前面有 `#`。
    id: String,
}

/// 命令引擎。
#[derive(Default)]
pub struct Commands {
    pub scoreboard: Scoreboard,
    storage: BTreeMap<String, Tag>,
    tags: HashMap<EntityId, BTreeSet<String>>,
    lib: function::Library,
    /// 按时刻排，同一刻的先排的在前（`TimerQueue`）。
    schedule: Vec<Scheduled>,
    /// `random … <序列>` 各自的随机数状态。
    sequences: cmd::random::Sequences,
    datapacks: Option<PathBuf>,
    /// 刚读过数据包，下一刻先跑 `#minecraft:load`。
    fresh: bool,
    /// 正在跑到点的排期时是 1：这时原版的世界时间已经加过 1（design.md D7）。
    ahead: u64,
}

fn err(key: &'static str, args: &[&str]) -> CommandError {
    CommandError::new(Text::translatable(key, args))
}

/// 没写命名空间的补上 `minecraft:`。
fn full_id(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

fn tree() -> &'static tree::Tree {
    static TREE: OnceLock<tree::Tree> = OnceLock::new();
    TREE.get_or_init(|| tree::Tree::new(cmd::commands()))
}

impl Commands {
    /// `datapacks` 是世界存档里的 `datapacks` 目录；读一遍数据包。
    pub fn new(datapacks: Option<PathBuf>, hooks: &Hooks) -> Self {
        let mut c = Self { datapacks, ..Self::default() };
        c.reload(hooks);
        c
    }

    /// 重新读数据包（`MinecraftServer.reloadResources`）。
    pub fn reload(&mut self, hooks: &Hooks) {
        let mut packs: Vec<Pack> = modjar::get().jars.iter().map(Pack::of_mod).collect();
        packs.extend(self.datapacks.iter().flat_map(|d| Pack::datapacks(d)));
        self.load_packs(&packs, hooks);
    }

    /// 换成这些数据包里的函数，后面的盖掉前面的。
    pub fn load_packs(&mut self, packs: &[Pack], hooks: &Hooks) {
        let particles = crate::particle::types(hooks).iter().map(|t| t.id.as_str().to_string()).collect();
        self.lib = function::Library::load(packs, particles);
        self.fresh = true;
    }

    /// 解析一行（不带斜杠），不执行。
    pub fn parse(&self, line: &str, level: PermissionLevel) -> Result<Parsed, CommandError> {
        self.lib.parse(line, level)
    }

    /// 玩家执行一行（不带斜杠）。
    pub fn execute(&mut self, host: &mut dyn Host, line: &str, level: PermissionLevel) -> Outcome {
        let parsed = match self.parse(line, level) {
            Ok(p) => p,
            Err(e) => {
                let feedback = [Some(e.message.clone()), e.context()].into_iter().flatten().map(Feedback::Failure).collect();
                return Outcome { error: Some(e), results: Vec::new(), feedback };
            }
        };
        let source = Source::player(host, level).with(|s| s.callbacks.push(source::Callback::Top));
        let mut c = exec::Ctx::new(self, host);
        c.run_command(parsed, source);
        Outcome { error: c.error, results: c.results, feedback: c.feedback }
    }

    /// 有没有这条命令。
    pub fn has_command(&self, name: &str, level: PermissionLevel) -> bool {
        tree().commands(level).contains(&name)
    }

    /// 补全：`input` 是光标之前的（不带斜杠），返回最后那个词能是什么。
    pub fn suggest(&self, input: &str, level: PermissionLevel) -> Vec<String> {
        tree().suggest(input, level, &self.lib.book)
    }

    /// 每刻一次，在世界更新之前（`ServerFunctionManager.tick`，再加这一刻世界更新里的 `TimerQueue.tick`）。
    pub fn tick(&mut self, host: &mut dyn Host) {
        if std::mem::take(&mut self.fresh) {
            self.run_all(host, self.lib.tagged("minecraft:load"));
        }
        self.run_all(host, self.lib.tagged("minecraft:tick"));
        if self.schedule.is_empty() {
            return;
        }
        self.ahead = 1;
        let now = host.level().time + 1;
        while self.schedule.first().is_some_and(|s| s.at <= now) {
            let s = self.schedule.remove(0);
            let list = match s.id.strip_prefix('#') {
                Some(tag) => self.lib.tagged(tag),
                None => self.lib.find(false, &s.id).unwrap_or_default(),
            };
            self.run_all(host, list);
        }
        self.ahead = 0;
    }

    fn run_all(&mut self, host: &mut dyn Host, list: Vec<std::sync::Arc<function::Function>>) {
        for f in list {
            let source = Source::server(host);
            exec::Ctx::new(self, host).run_function(&f, source);
        }
    }

    /// 载入了的函数的名字。
    pub fn functions(&self) -> Vec<String> {
        self.lib.names().cloned().collect()
    }

    /// 没载入的函数：(名字, 原因)。
    pub fn failed(&self) -> &[(String, String)] {
        &self.lib.failed
    }

    /// 缺口清单：函数的名字 → 它用到的、引擎还没有的东西。没有缺的函数不在里面。
    pub fn gaps(&self) -> &BTreeMap<String, Vec<String>> {
        &self.lib.gaps
    }

    /// 一个命令存储；没有写过是 None。
    pub fn storage(&self, id: &str) -> Option<&Tag> {
        self.storage.get(&full_id(id))
    }

    /// 排着的函数：(名字, 世界时间到多少时跑)。
    pub fn scheduled(&self) -> Vec<(String, u64)> {
        self.schedule.iter().map(|s| (s.id.clone(), s.at)).collect()
    }

    // ---------------- 存档（design.md D8） ----------------

    /// 存成 json。`mobs` 是一起存进存档的生物的编号，按存的次序：编号读档后会变，标签和分数记的是第几只。`now` 是世界时间。
    pub fn save(&self, mobs: &[u32], now: u64) -> Value {
        let nth: HashMap<u32, usize> = mobs.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let mut board = self.scoreboard.clone();
        board.rename(|n| match entity::parse_mob_uuid(n) {
            Some(id) => nth.get(&id).map(|i| format!("{MOB}{i}")),
            None => Some(n.to_string()),
        });
        let tags: BTreeMap<String, &BTreeSet<String>> = self
            .tags
            .iter()
            .filter(|t| !t.1.is_empty())
            .filter_map(|(id, t)| {
                Some(match id {
                    EntityId::Player => ("player".to_string(), t),
                    EntityId::Mob(id) => (nth.get(id)?.to_string(), t),
                })
            })
            .collect();
        let storage: BTreeMap<&String, String> = self.storage.iter().map(|(k, v)| (k, v.to_string())).collect();
        let schedule: Vec<(&String, u64)> = self.schedule.iter().map(|s| (&s.id, s.at.saturating_sub(now))).collect();
        json!({ "scoreboard": board, "tags": tags, "storage": storage, "schedule": schedule, "random": self.sequences })
    }

    /// 读 [`Self::save`] 存的。读不懂的部分写日志、当成没有。
    pub fn restore(&mut self, v: &Value, mobs: &[u32], now: u64) {
        fn part<T: serde::de::DeserializeOwned + Default>(v: &Value, key: &str) -> T {
            let Some(v) = v.get(key) else { return T::default() };
            T::deserialize(v).unwrap_or_else(|e| {
                world::log::warn(format!("存档的命令数据里 {key} 读不懂：{e}"));
                T::default()
            })
        }
        self.scoreboard = part(v, "scoreboard");
        self.scoreboard.rename(|n| match n.strip_prefix(MOB) {
            Some(i) => i.parse::<usize>().ok().and_then(|i| mobs.get(i)).map(|id| entity::mob_uuid(*id)),
            None => Some(n.to_string()),
        });
        self.tags = part::<BTreeMap<String, BTreeSet<String>>>(v, "tags")
            .into_iter()
            .filter_map(|(k, t)| Some((if k == "player" { EntityId::Player } else { EntityId::Mob(*mobs.get(k.parse::<usize>().ok()?)?) }, t)))
            .collect();
        self.storage = part::<BTreeMap<String, String>>(v, "storage")
            .into_iter()
            .filter_map(|(k, s)| match snbt::parse(&s) {
                Ok(t @ Tag::Compound(_)) => Some((k, t)),
                _ => {
                    world::log::warn(format!("存档的命令存储 {k} 读不懂"));
                    None
                }
            })
            .collect();
        self.schedule = part::<Vec<(String, u64)>>(v, "schedule").into_iter().map(|(id, left)| Scheduled { at: now + left, id }).collect();
        self.schedule.sort_by_key(|s| s.at);
        self.sequences = part(v, "random");
    }
}

/// 存档里第几只生物的分数的名字前缀；玩家打不出这个字，不会和假人重名。
const MOB: char = '\u{1}';
