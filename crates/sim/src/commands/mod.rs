//! 原版 26.3 的命令和函数文件（openspec 变更 vanilla-commands）。和模组指令（`hooks/command.rs`）的区别：执行函数当场读写世界，
//! 下一行命令看得到上一行的改动（design.md Context）。
//!
//! - [`Commands`]：引擎自己的状态（记分板、标签、存储、排期、函数库）和入口；
//! - [`Host`]：引擎要用的世界、玩家、生物、物品栏、聊天栏，client 和测试各实现一份。

mod advancement;
mod args;
mod attribute_nbt;
pub(crate) mod block_nbt;
mod clock;
mod cmd;
mod component;
mod conditions;
mod coords;
pub use coords::{Rotation, Turn, look};
mod criteria;
pub mod dialog;
pub mod display;
pub mod entities;
pub(crate) mod entity;
mod entity_nbt;
mod exec;
mod function;
pub(crate) mod ids;
pub(crate) mod item_nbt;
mod item_test;
pub(crate) mod loot;
pub mod nbt;
mod nbt_bytes;
mod numbers;
mod own;
pub mod packs;
mod particle_args;
pub mod path;
mod riding;
pub mod scoreboard;
mod selector;
mod server;
pub mod share;
mod slots;
pub mod snbt;
mod source;
mod spectating;
pub mod team;
mod trace;
mod tree;
mod usage;

pub use advancement::{Done, Frame, Hit, Notes, Toast, Trigger};
pub use block_nbt::load_structure_data;
pub use cmd::poi_tags;
pub use component::{Line, clickable, shown};
pub(crate) use component::color as text_color;
pub use entities::{ItemView, Thing, ThingKind};
pub use entity::EntityId;
pub use function::EntityTags;
pub(crate) use function::kind_in_vanilla_tag;
pub use own::Own;
pub use spectating::Watching;
pub use scoreboard::Sidebar;
pub use server::{Ban, NameAndId, ServerHost};
pub use tree::Parsed;

use crate::hooks::Hooks;
use crate::hooks::command::{CommandError, Feedback, PermissionLevel, Text};
use crate::item::{Name, Slot};
use crate::level::{Level, View};
use crate::mob::{Mobs, PLAYER};
use crate::place::Edits;
use crate::player::Player;
use glam::DVec3;
use modjar::pack::Pack;
use nbt::Tag;
use packs::Packs;
use scoreboard::Scoreboard;
use serde::Deserialize;
use serde_json::{Value, json};
use source::Source;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

/// 物品栏里主栏、盔甲、副手在 [`Host::slot`] 里的下标。
pub const MAIN_SLOTS: usize = 36;
pub const ARMOR_SLOT: usize = 36;
pub const OFFHAND_SLOT: usize = 40;
pub const ALL_SLOTS: usize = 41;

/// 标题上的变化（`title` 命令）。
#[derive(Clone, Debug, PartialEq)]
pub enum Titled {
    Title(Text),
    Subtitle(Text),
    Actionbar(Text),
    /// 淡入、停留、淡出的刻数。
    Times(i32, i32, i32),
    Clear,
    /// 连时间也变回默认的。
    Reset,
}

impl Titled {
    /// 换成要画的：`show` 把文字变成字和颜色。
    pub fn shown(&self, mut show: impl FnMut(&Text) -> (String, Option<u32>)) -> TitleCmd {
        let mut line = |t: &Text, f: fn(String, Option<u32>) -> TitleCmd| {
            let (s, c) = show(t);
            f(s, c)
        };
        match self {
            Self::Title(t) => line(t, TitleCmd::Title),
            Self::Subtitle(t) => line(t, TitleCmd::Subtitle),
            Self::Actionbar(t) => line(t, TitleCmd::Actionbar),
            Self::Times(a, b, c) => TitleCmd::Times(*a, *b, *c),
            Self::Clear => TitleCmd::Clear,
            Self::Reset => TitleCmd::Reset,
        }
    }
}

/// 翻译好、要画出来的 [`Titled`]。文字带的是颜色 `0xRRGGBB`。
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
    /// 临时访问另一个世界。存在时调用一次，回来时恢复原来的玩家和地形。
    fn visit_dimension(&mut self, _dimension: world::Identifier, _engine: &mut Commands, _visit: &mut dyn FnMut(&mut Commands, &mut dyn Host)) {
    }

    /// 只查已经打开的世界，维度名和维度类型名可能不同。
    fn dimension_kind(&self, name: &str) -> Option<&world::dimension::DimensionType> {
        let level = self.level();
        (level.dimension.as_str() == name).then_some(&level.kind)
    }

    fn level(&self) -> &Level;
    /// 有多个世界时按开服顺序返回全部维度，单世界宿主不分配名单。
    fn dimensions(&self) -> &[world::Identifier] {
        &[]
    }
    /// 没轮到的世界里，哪个世界有这个玩家、生物或掉落物。
    fn parked_dimension(&self, _id: EntityId) -> Option<world::Identifier> {
        None
    }
    fn parked_eye(&self, _id: EntityId) -> Option<f64> {
        None
    }
    /// 只读名字时不换世界。
    fn parked_mob_kind(&self, _id: u32) -> Option<crate::mob::Kind> {
        None
    }
    fn parked_stack(&self, _id: u32) -> Option<&crate::item::Stack> {
        None
    }
    fn level_mut(&mut self) -> &mut Level;
    fn view(&self) -> &dyn View;
    fn player(&self) -> &Player;
    fn player_mut(&mut self) -> &mut Player;
    /// 给玩家经验。有模组的宿主在这里触发 `XpChange`、`LevelChange`。
    fn gain(&mut self, g: crate::experience::Gain) {
        self.player_mut().gain(g);
    }
    fn mobs(&self) -> &Mobs;
    /// 命令造成伤害前，取攻击者此时的装备和掉落规则。
    fn prepare_damage(&mut self, _by: u32) {}
    fn with_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs, &dyn View));
    /// 每个世界的生物各来一次。
    fn each_mobs(&mut self, f: &mut dyn FnMut(&mut Mobs)) {
        self.with_mobs(&mut |mobs, _| f(mobs));
    }
    /// 这个实体在没轮到的世界里：现在看不见，但是还在。
    fn elsewhere(&self, _id: EntityId) -> bool {
        false
    }
    /// 扫除过期的命令数据时一次看完其他世界的生物和掉落物。
    fn visit_parked_entities(&self, _visit: &mut dyn FnMut(EntityId)) {}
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
    /// 传送先取差值，再让睡着的玩家起床。
    fn wake_for_teleport(&mut self) {}
    /// 命令只转头，不挪位置。
    fn rotated(&mut self, _rotation: Rotation) {}
    /// 玩家被传送了：位置和朝向已经改好，`turn` 是怎么告诉他的客户端。
    fn teleported(&mut self, _turn: Turn) {}
    /// 玩家的聊天栏多一行。
    fn message(&mut self, text: Text);
    fn title(&mut self, t: Titled);
    /// 给玩家打开这个对话框，None 是关掉。没有界面的宿主不用管。
    fn dialog(&mut self, _d: Option<std::sync::Arc<dialog::Dialog>>) {}
    /// 语言键和参数变成字；没有这个键时返回键本身。只给写日志、文件和按名字找东西用，给玩家看的不翻译（net-text design.md D1）。
    fn translate(&self, key: &str, args: &[String]) -> String;
    /// 物品显示的名字。
    fn item_name(&self, id: world::BlockId) -> Text;
    /// 世界重生点。
    fn spawn_point(&self) -> DVec3;
    /// 掉在地上的物品（openspec 变更 commands-entity-data design.md D4）。默认是这局游戏没有掉落物。
    fn items(&self) -> Vec<ItemView> {
        Vec::new()
    }
    fn item(&self, id: u32) -> Option<ItemView> {
        self.items().into_iter().find(|v| v.id == id)
    }
    /// 把 [`ItemView::id`] 那个掉落物改成这样。
    fn set_item(&mut self, _v: &ItemView) {}
    /// 放一个掉落物（`id` 不用填），得到编号；放不了是 None。
    fn add_item(&mut self, _v: ItemView) -> Option<u32> {
        None
    }
    fn remove_item(&mut self, _id: u32) {}
    /// 玩家骑着哪只生物。
    fn riding(&self) -> Option<u32> {
        None
    }
    /// 玩家骑上这只生物，照平时骑它那样；平时骑不了的是 false，命令引擎自己让玩家坐上去。
    fn mount(&mut self, _mob: u32) -> bool {
        false
    }
    /// 玩家从骑着的生物、坐着的椅子上下来，站在原地。
    fn unmount(&mut self) {}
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
    /// 同 [`Self::column`]，没加载就当场生成一份只读的（`/spreadplayers` 看远处的地面）；生成不了是 None。
    fn peek(&self, cx: i32, cz: i32) -> Option<std::sync::Arc<world::Column>> {
        self.column(cx, cz)
    }

    // ---------------- 谁在线（openspec 变更 commands-chat，design.md D3） ----------------

    /// 在场的玩家的实体编号，按进来的先后。[`Self::player`] 这些没写是谁的方法，说的都是正换在上面的那个人
    /// （openspec 变更 commands-online design.md D2）。
    fn ids(&self) -> Vec<u32> {
        vec![PLAYER]
    }
    /// 这个人的身体；不在场是 None。
    fn body(&self, id: u32) -> Option<&Player> {
        (id == PLAYER).then(|| self.player())
    }
    fn body_mut(&mut self, id: u32) -> Option<&mut Player> {
        (id == PLAYER).then(|| self.player_mut())
    }
    /// 这个人骑着哪只生物（[`Self::riding`]）。
    fn ride_of(&self, id: u32) -> Option<u32> {
        (id == PLAYER).then(|| self.riding()).flatten()
    }
    /// 把 `id` 换到上面来，`engine`（正在执行的引擎）里一人一份的东西一起换。已经在上面、不在场的不动，是 false。
    fn turn(&mut self, _id: u32, _engine: &mut Commands) -> bool {
        false
    }

    /// 在线的玩家，按进来的先后：(UUID, 名字)。默认只有自己。
    fn players(&self) -> Vec<(u128, String)> {
        let me = Me::default();
        vec![(me.id(), me.name.clone())]
    }
    /// 往这个人的聊天栏加一行；这个人不在是 false。
    fn send_to(&mut self, id: u128, text: Text) -> bool {
        let here = self.players().iter().any(|p| p.0 == id);
        if here {
            self.message(text);
        }
        here
    }
    /// 在线的每个人聊天栏加一行（`PlayerList.broadcastSystemMessage`）。[`Self::message`] 只给轮到的那个人；
    /// 只有一个人的宿主两样一样。
    fn broadcast(&mut self, text: Text) {
        self.message(text);
    }
    /// 最多几个人（`PlayerList.getMaxPlayers`）；内嵌服务器是 8。
    fn player_limit(&self) -> i32 {
        8
    }
    /// 专用服务器的名单、连接、存盘（管理命令用）；单人没有。
    fn server(&mut self) -> Option<&mut dyn ServerHost> {
        None
    }
    /// 对局域网开放着的端口（`MinecraftServer.getPort`）；没开放是 None（openspec 变更 open-to-lan）。
    fn published(&self) -> Option<u16> {
        None
    }
    /// 对局域网开放（`IntegratedServer.publishServer`），`port` 是 0 时由系统分配。得到端口；开不了是 None。
    fn publish(&mut self, _guest_commands: bool, _port: u16) -> Option<u16> {
        None
    }
    /// 不再开放，断开来客；本来就没开放是 false。
    fn unpublish(&mut self) -> bool {
        false
    }
    /// 不在这棵命令树里的指令（FTB 的、模组的）：(名字, 用法各一行)，`/help` 接在后面。只给有权限的。
    fn more_usage(&self, _level: PermissionLevel) -> Vec<(String, Vec<String>)> {
        Vec::new()
    }
    /// 放跟踪文件、性能报告的目录（`debug`）；没有的宿主那几条命令报写不了。
    fn debug_dir(&self) -> Option<PathBuf> {
        None
    }
    /// 世界的名字。
    fn world_name(&self) -> String {
        "world".into()
    }
    /// 本地时间：年月日时分秒。默认按 UTC 算。
    fn local_time(&self) -> [u16; 6] {
        utc(std::time::SystemTime::now())
    }
}

/// 1970-01-01 往后第几天是哪年哪月哪日（公历）。
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// UTC 的年月日时分秒。
pub fn utc(t: std::time::SystemTime) -> [u16; 6] {
    let s = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (y, m, d) = civil((s / 86400) as i64);
    [y as u16, m as u16, d as u16, (s / 3600 % 24) as u16, (s / 60 % 60) as u16, (s % 60) as u16]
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

/// 玩家的名字和 UUID：登录了是账号的角色，没登录是离线的 `Player`。
#[derive(Clone, Debug, PartialEq)]
pub struct Me(std::sync::Arc<Who>);

#[derive(Debug, PartialEq)]
pub struct Who {
    pub name: String,
    /// 从高到低四段，和 NBT 里的写法一样。
    pub uuid: [i32; 4],
}

impl Me {
    pub fn new(name: &str, uuid: u128) -> Me {
        Me(Who { name: name.to_owned(), uuid: [96, 64, 32, 0].map(|n| (uuid >> n) as i32) }.into())
    }
}

impl Who {
    pub fn id(&self) -> u128 {
        entities::join(self.uuid)
    }
}

impl Default for Me {
    fn default() -> Me {
        static OFFLINE: OnceLock<Me> = OnceLock::new();
        let name = crate::hooks::command::PLAYER_NAME;
        OFFLINE.get_or_init(|| Me(Who { name: name.to_owned(), uuid: entities::offline_uuid(name) }.into())).clone()
    }
}

impl std::ops::Deref for Me {
    type Target = Who;
    fn deref(&self) -> &Who {
        &self.0
    }
}

/// 命令引擎。
#[derive(Default)]
pub struct Commands {
    /// 正换在上面的玩家是谁；只有一个人时就是他。
    pub me: Me,
    /// 他的实体编号；0 是 0 号位的 [`crate::mob::PLAYER`]。读用 [`Commands::myself`]。
    pub who: u32,
    /// 在场的人，按进来的先后；没有告诉过引擎时是空的，只认得 `me`。
    people: Vec<(u32, Me)>,
    pub scoreboard: Scoreboard,
    storage: BTreeMap<String, Tag>,
    tags: HashMap<EntityId, BTreeSet<String>>,
    /// 命令实体（`marker`、展示实体、`interaction`）和下一个的编号。
    things: Vec<Thing>,
    /// 只把本世界的命令实体交给交互、渲染和同步。其余按名字保存，撤掉数据包时也不丢。
    parked_things: BTreeMap<String, Vec<Thing>>,
    /// 当前和停放列表中的命令实体编号。只接收联机快照的影子直接查有序列表。
    thing_ids: Option<HashSet<u32>>,
    things_dimension: Option<world::Identifier>,
    next_thing: u32,
    /// 非玩家实体的 UUID，用到时才给（design.md D2）。
    uuids: HashMap<EntityId, [i32; 4]>,
    /// 保留同一 UUID 的所有实体，按 `EntityId` 顺序取第一个。
    uuid_index: BTreeSet<([i32; 4], EntityId)>,
    /// 选择器洗牌不消耗世界模拟的随机数。
    selector_rng: Option<levelgen::RandomSource>,
    /// 实体的 NBT 里引擎没有对应东西的键（design.md D3）。
    extra: HashMap<EntityId, nbt::Compound>,
    /// 命令让谁骑着谁：(骑的, 坐骑)，先骑上的在前（commands-entity-actions design.md D3）。
    riding: Vec<(EntityId, EntityId)>,
    /// 旁观者附在谁身上（design.md D7）。
    watching: Option<Watching>,
    lib: function::Library,
    /// 按时刻排，同一刻的先排的在前（`TimerQueue`）。
    schedule: Vec<Scheduled>,
    /// `random … <序列>` 各自的随机数状态。
    sequences: cmd::random::Sequences,
    /// 数据包的名单。
    packs: Packs,
    /// 打开着的官方 jar，战利品表、谓词、附魔从里面读（commands-items design.md D5）。
    vanilla: Option<(PathBuf, Arc<Pack>)>,
    /// 玩家学会的配方（`ServerRecipeBook.known`）。
    recipes: Arc<BTreeSet<String>>,
    /// 刚读过数据包，下一刻先跑 `#minecraft:load`。
    fresh: bool,
    /// `debug start`、`perf start` 的计时。
    profiling: cmd::debug::Profiling,
    seen: criteria::Seen,
    clocks: clock::Clocks,
    /// 队伍或成员变过，生物要看的那张表该换了。
    teams_changed: bool,
    /// 玩家的进度，和上一刻的玩家（advancements）。
    progress: advancement::Progress,
    watch: advancement::Watch,
    /// 读过几次数据包；`progress` 照第几次的听的。
    loads: u32,
    listening: u32,
    /// 血条、秒表、后处理效果（commands-display）。
    display: display::Display,
    /// 给定位栏看过几只生物，见 [`Commands::beacons_checked`]。
    ranged: std::sync::atomic::AtomicU64,
}

fn err(key: &'static str, args: &[&str]) -> CommandError {
    CommandError::new(Text::translatable(key, args))
}

/// 同 [`err`]，参数是文字。
fn err_with(key: &'static str, args: Vec<Text>) -> CommandError {
    CommandError::new(Text::with(key, args))
}

/// 查文字组件的写法（`ComponentSerialization.CODEC`），不合格时返回原因。
pub(crate) fn check_text(t: &Tag) -> Result<(), String> {
    component::check(t, &mut tree::Missing::default())
}

/// 一叠东西的名字（`ItemStack.getHoverName`）。
pub(crate) fn stack_name(host: &dyn Host, s: &crate::item::Stack) -> Text {
    crate::components::name_text(s).unwrap_or_else(|| host.item_name(s.id))
}

/// 反馈里的一叠东西（`ItemStack.getDisplayName`）：方括号括着，稀有度的颜色，起过名的斜着。
pub(crate) fn display_name(host: &dyn Host, s: &crate::item::Stack) -> Text {
    let italic = crate::text::Style { italic: (!s.title().is_empty()).then_some(true), ..Default::default() };
    stack_name(host, s).styled(italic).bracketed().tinted(Some(crate::components::rarity(s).color() & 0xFF_FFFF))
}

/// 规则 `limited_crafting` 开着时，能不能用合成格里这些材料做出这种物品：要学会了这个原版配方
/// （`RecipeCraftingHolder.setRecipeUsed`）。不是原版配方做的不管（commands-items design.md D11）。
pub fn may_craft(known: &BTreeSet<String>, item: &str, grid: &[Slot]) -> bool {
    let by = crafted_by(item, grid);
    by.is_empty() || by.iter().any(|id| known.contains(id))
}

/// 用这些材料做出这种物品的原版配方（完整 id）。
fn crafted_by(item: &str, grid: &[Slot]) -> Vec<String> {
    let grid: Vec<&str> = grid.iter().flatten().map(|s| s.name()).collect();
    loot::crafted_by(item, &grid)
}

/// 玩家从合成格里拿走了 `out`，`grid` 是扣掉之前的材料（`RecipeCraftingHolder.awardUsedRecipes`）。
pub fn crafted(lv: &mut Level, out: &str, grid: &[Slot]) {
    if let Some(id) = crafted_by(out, grid).into_iter().next() {
        lv.notes.add(Trigger::RecipeCrafted, || Done { id, items: grid.iter().cloned().flatten().collect(), ..Done::default() });
    }
}

/// 玩家从炉子拿走成品，`recipes` 是这次一起结算的配方，`items` 是炉子里现在的东西
/// （`AbstractFurnaceBlockEntity.awardUsedRecipesAndPopExperience`）。
pub fn smelted(lv: &mut Level, recipes: Vec<Name>, items: &[Slot]) {
    if !recipes.is_empty() {
        lv.notes.add(Trigger::RecipeCrafted, || Done { smelted: Some(recipes.into_boxed_slice()), items: items.iter().flatten().cloned().collect(), ..Done::default() });
    }
}

/// 没写命名空间的补上 `minecraft:`。
pub(crate) fn full_id(s: &str) -> String {
    if s.contains(':') { s.to_string() } else { format!("minecraft:{s}") }
}

fn tree(dedicated: bool) -> &'static tree::Tree {
    static TREES: [OnceLock<tree::Tree>; 2] = [const { OnceLock::new() }; 2];
    TREES[dedicated as usize].get_or_init(|| tree::Tree::new(cmd::commands(dedicated)))
}

impl Commands {
    /// `datapacks` 是世界存档里的 `datapacks` 目录，里面的包全部启用；读一遍数据包。
    pub fn new(datapacks: Option<PathBuf>, hooks: &Hooks) -> Self {
        Self::with_packs(Packs::open(datapacks, None), hooks)
    }

    /// 同 [`Self::new`]，启用哪些照名单。
    pub fn with_packs(packs: Packs, hooks: &Hooks) -> Self {
        let mut c = Self { packs, ..Self::default() };
        c.read_packs(hooks);
        c
    }

    /// 正换在上面的那个玩家。
    pub fn myself(&self) -> EntityId {
        EntityId::Player(if self.who == 0 { PLAYER } else { self.who })
    }

    /// 告诉引擎在场的各是谁，按进来的先后；每刻都会说一遍。
    pub fn set_people<'a>(&mut self, people: impl Iterator<Item = (u32, &'a Me)> + Clone) {
        let mut new = people.clone();
        let same = self.people.iter().all(|old| new.next().is_some_and(|n| n.0 == old.0 && *n.1 == old.1));
        if same && new.next().is_none() {
            return;
        }
        self.people = people.map(|p| (p.0, p.1.clone())).collect();
        // 队伍的成员按名字记，名字对着的编号变了
        self.teams_changed = true;
    }

    /// 认得的玩家：正换在上面的在前。
    fn known(&self) -> impl Iterator<Item = (EntityId, &Me)> {
        let me = self.myself();
        std::iter::once((me, &self.me)).chain(self.people.iter().map(|p| (EntityId::Player(p.0), &p.1)).filter(move |p| p.0 != me))
    }

    /// 这个编号的玩家是谁。
    pub(crate) fn person(&self, id: u32) -> Option<&Me> {
        self.known().find(|p| p.0 == EntityId::Player(id)).map(|p| p.1)
    }

    /// 叫这个名字的玩家。
    pub(crate) fn named(&self, name: &str) -> Option<EntityId> {
        self.known().find(|p| p.1.name == name).map(|p| p.0)
    }

    pub fn packs(&self) -> &Packs {
        &self.packs
    }

    /// 载入了的数值提供器的名字：浮点的、整数的。
    pub fn providers(&self) -> [Vec<&str>; 2] {
        [numbers::Kind::Float, numbers::Kind::Int].map(|k| self.lib.book.numbers.names(k))
    }

    /// 学没学会这个配方（完整 id）。
    pub fn knows_recipe(&self, id: &str) -> bool {
        self.recipes.contains(id)
    }

    /// 学会了的配方（完整 id）；变了就换一个新的 `Arc`。
    pub fn recipes(&self) -> Arc<BTreeSet<String>> {
        self.recipes.clone()
    }

    /// 打开容器前调：方块还记着战利品表时掷一次，把东西装进去（`RandomizableContainer.unpackLootTable`）。
    pub fn unpack_loot(&mut self, host: &mut dyn Host, at: glam::IVec3) {
        if host.level().entities.get(&at).is_some_and(|b| b.loot.is_some()) {
            let me = self.myself();
            cmd::unpack_loot(&mut exec::Ctx::new(self, host), at, Some(me));
        }
    }

    /// 重新读数据包，新放进来的启用（`ReloadCommand`）。
    pub fn reload(&mut self, hooks: &Hooks) {
        self.packs.discover();
        self.read_packs(hooks);
    }

    /// 读启用的数据包（`MinecraftServer.reloadResources`）。
    fn read_packs(&mut self, hooks: &Hooks) {
        self.load_packs(self.packs.load(), hooks);
    }

    /// 换成这些数据包里的函数，后面的盖掉前面的。
    pub fn load_packs(&mut self, packs: Vec<Pack>, hooks: &Hooks) {
        let particles = crate::particle::types(hooks).iter().map(|t| t.id.as_str().to_string()).collect();
        // 停用了 `vanilla` 包的没有；换了 jar 才重新打开
        let jar = self.packs.jar();
        if jar != self.vanilla.as_ref().map(|v| v.0.as_path()) {
            self.vanilla = jar.and_then(|p| Some((p.to_path_buf(), Arc::new(Pack::open(p).map_err(world::log::warn).ok()?))));
        }
        let vanilla = self.vanilla.as_ref().map(|v| v.1.clone());
        let enchants = hooks.ext::<crate::enchantment::Official>().is_some_and(|o| o.0);
        // 读过一次就是重读：对话框、伤害种类、附魔的定义要重开世界才换
        let before = (self.loads > 0).then_some(&self.lib);
        self.lib = function::Library::load(self.packs.jar(), vanilla, packs, particles, self.lib.setup, enchants, before);
        self.fresh = true;
        self.loads += 1;
        self.relisten();
    }

    /// 把战利品表、谓词、修饰器、附魔全部读一遍（官方 jar 的平时用到才读）：有几份，和写得不对的。对照测试用。
    pub fn check_loot(&self) -> (usize, Vec<String>) {
        self.lib.book.loot.check_all(&self.lib.book)
    }

    /// 按固定的种子掷一张战利品表，得到各叠物品的 NBT；`block` 是（挖的方块，工具）。没有这张表是 None。对照测试用。
    pub fn roll_table(&mut self, host: &mut dyn Host, id: &str, block: Option<(world::BlockId, Slot)>, seed: i64) -> Option<Tag> {
        let book = self.lib.book.clone();
        let table = book.loot.table(&full_id(id), &book)?;
        let mut p = loot::Params { origin: DVec3::new(0.5, 64.5, 0.5), ..Default::default() };
        if let Some((b, tool)) = block {
            (p.block, p.tool) = (Some(b), Some(tool));
        }
        let made = exec::Ctx::new(self, host).roll(&table, p, seed);
        Some(Tag::List(made.iter().map(|s| Tag::Compound(item_nbt::write(s))).collect()))
    }

    /// 解析一行（不带斜杠），不执行。
    pub fn parse(&self, line: &str, level: PermissionLevel) -> Result<Parsed, CommandError> {
        self.lib.parse(line, level)
    }

    /// 玩家执行一行（不带斜杠）。
    pub fn execute(&mut self, host: &mut dyn Host, line: &str, level: PermissionLevel) -> Outcome {
        let me = self.myself();
        self.execute_as(host, line, level, |host| Source::player(host, me, level))
    }

    /// 服务器的控制台执行一行（不带斜杠），4 级。
    pub fn execute_console(&mut self, host: &mut dyn Host, line: &str) -> Outcome {
        self.execute_as(host, line, PermissionLevel::Owners, |host| Source::console(host))
    }

    /// 远程控制台执行一行（不带斜杠），4 级。
    pub fn execute_rcon(&mut self, host: &mut dyn Host, line: &str) -> Outcome {
        self.execute_as(host, line, PermissionLevel::Owners, |host| Source::rcon(host))
    }

    fn execute_as(&mut self, host: &mut dyn Host, line: &str, level: PermissionLevel, source: impl FnOnce(&mut dyn Host) -> Source) -> Outcome {
        let parsed = match self.parse(line, level) {
            Ok(p) => p,
            Err(e) => {
                let feedback = [Some(e.message.clone()), e.context()].into_iter().flatten().map(Feedback::Failure).collect();
                return Outcome { error: Some(e), results: Vec::new(), feedback };
            }
        };
        // 执行之前做的事先算（advancements design.md D1）
        self.settle(host);
        let source = source(host).with(|s| s.callbacks.push(source::Callback::Top));
        let mut c = exec::Ctx::new(self, host);
        c.run_command(parsed, source);
        Outcome { error: c.error, results: c.results, feedback: c.feedback }
    }

    /// 有没有这条命令。
    pub fn has_command(&self, name: &str, level: PermissionLevel) -> bool {
        self.tree().commands(level).contains(&name)
    }

    /// 换成专用服务器的命令树（`CommandSelection.DEDICATED`）：多了只在那里注册的，`version` 要 2 级。换了以后要重读数据包。
    pub fn set_dedicated(&mut self, on: bool) {
        self.lib.setup.dedicated = on;
    }

    /// 函数里的命令按几级权限解析（服务器设置 `function-permission-level`，默认 2 级）。换了以后要重读数据包。
    pub fn set_function_level(&mut self, level: PermissionLevel) {
        self.lib.setup.function_level = level;
    }

    fn tree(&self) -> &'static tree::Tree {
        tree(self.lib.setup.dedicated)
    }

    /// 每条有权限的命令一行用法，按注册的次序（`/help`）。
    pub fn usage(&self, level: PermissionLevel) -> Vec<String> {
        self.tree().usage(level)
    }

    /// 从 `line` 往下的用法；没有这条命令是 None。
    pub fn usage_of(&self, line: &str, level: PermissionLevel) -> Option<Vec<String>> {
        self.tree().usage_of(line, level, &self.lib.book)
    }

    /// 补全：`input` 是光标之前的（不带斜杠），返回最后那个词能是什么。
    pub fn suggest(&self, input: &str, level: PermissionLevel) -> Vec<String> {
        self.suggest_in(input, level, &|| vec![world::dimension::overworld().to_string()])
    }

    /// 到维度参数时才收集本局的维度名。
    pub fn suggest_in(&self, input: &str, level: PermissionLevel, dimensions: &dyn Fn() -> Vec<String>) -> Vec<String> {
        self.tree().suggest(input, level, &self.lib.book, &self.packs, &self.me.name, &|n| match n {
            args::Named::Dimension => dimensions(),
            args::Named::BossBar => self.display.bars.iter().map(|b| b.id.clone()).collect(),
            args::Named::Stopwatch => self.display.watches.keys().cloned().collect(),
            args::Named::PostEffect => display::POST_EFFECTS.map(str::to_string).to_vec(),
        })
    }

    /// 载入了的对话框。
    pub fn dialogs(&self) -> &std::sync::Arc<dialog::Dialogs> {
        &self.lib.book.dialogs
    }

    /// 登记了的附魔；重读数据包以后换一个新的 `Arc`。
    pub fn enchantments(&self) -> &Arc<crate::enchantment::Enchantments> {
        &self.lib.book.enchantments
    }

    /// 现在的实体标签；重读数据包以后要重新拿。
    pub fn entity_tags(&self) -> EntityTags {
        EntityTags(self.lib.book.clone())
    }

    /// 把 `level` 能用、`keep` 要的命令加进要发给客户端的树；`out` 里已经有的同名命令（模组的）不加。
    pub fn share(&self, level: PermissionLevel, keep: &dyn Fn(&str) -> bool, out: &mut share::SharedTree) {
        self.tree().share(level, keep, out);
    }

    /// 每刻一次，在世界更新之前（`ServerFunctionManager.tick`）。
    pub fn tick(&mut self, host: &mut dyn Host) {
        self.track(host);
        self.notice(host);
        self.sweep(host);
        self.roll_chests(host);
        self.profile_tick(host);
        if std::mem::take(&mut self.fresh) {
            self.run_all(host, self.lib.tagged("minecraft:load"));
        }
        self.run_all(host, self.lib.tagged("minecraft:tick"));
        // 钟在函数标签之后走（`MinecraftServer.tickChildren`）；冻结着时不走
        self.sync_clock(host);
        if host.level().tick.runs() && host.level().game_rules.on(crate::gamerules::Rule::ADVANCE_TIME) {
            self.clocks.the_end.tick();
        }
        self.name_transmitters(host);
        self.sync_teams(host);
    }

    /// 主世界以外的每个世界每刻一次：这个世界里的事记进进度、掷战利品箱、给发信号的生物 UUID。
    /// 函数标签、钟、排期这些整个服务器一份的在 [`Self::tick`]。
    pub fn level_tick(&mut self, host: &mut dyn Host) {
        self.settle(host);
        self.roll_chests(host);
        self.name_transmitters(host);
    }

    /// 上一刻漏斗碰到的、拆掉的战利品箱：掷出来，装进去或者撒在地上。
    fn roll_chests(&mut self, host: &mut dyn Host) {
        let lv = host.level_mut();
        let (wanted, spill) = (std::mem::take(&mut lv.loot_wanted), std::mem::take(&mut lv.loot_spill));
        if wanted.is_empty() && spill.is_empty() {
            return;
        }
        let mut c = exec::Ctx::new(self, host);
        for p in wanted {
            cmd::unpack_loot(&mut c, p, None);
        }
        for (p, (table, seed)) in spill {
            for s in cmd::spilled(&mut c, p, &table, seed) {
                c.host.level_mut().events.push(crate::level::Event::Pop { pos: p, stack: s });
            }
        }
    }

    /// 把主世界的钟走多快告诉世界。
    fn sync_clock(&self, host: &mut dyn Host) {
        host.level_mut().clock_rate = self.clocks.overworld.speed();
    }

    /// 到点的排期函数（`TimerQueue.tick`）。世界的一刻里，[`Level::begin_tick`] 之后、生物和方块走之前调；冻结着时不调。
    pub fn tick_schedule(&mut self, host: &mut dyn Host) {
        let now = host.level().time;
        if self.schedule.first().is_none_or(|s| s.at > now) {
            return;
        }
        while self.schedule.first().is_some_and(|s| s.at <= now) {
            let s = self.schedule.remove(0);
            let list = match s.id.strip_prefix('#') {
                Some(tag) => self.lib.tagged(tag),
                None => self.lib.find(false, &s.id).unwrap_or_default(),
            };
            self.run_all(host, list);
        }
        self.sync_clock(host);
        self.sync_teams(host);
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

    /// 玩家看到的侧边栏；没有设是 None。
    pub fn sidebar(&self) -> Option<Sidebar> {
        self.scoreboard.sidebar(&self.me.name)
    }

    /// 排着的函数：(名字, 世界时间到多少时跑)。
    pub fn scheduled(&self) -> Vec<(String, u64)> {
        self.schedule.iter().map(|s| (s.id.clone(), s.at)).collect()
    }

    // ---------------- 存档（vanilla-commands design.md D8、commands-entity-data「Migration Plan」） ----------------

    /// 存成 json。`mobs`、`items` 是一起存进存档的生物、掉落物的编号，按存的次序：编号读档后会变，它们的 UUID、标签、
    /// 多出来的 NBT 记的是第几个。`now` 是世界时间。玩家只写正换在上面的那个人（房主）；专用服务器没有房主，一个也不写，
    /// 各人的在 [`Self::save_own`]。
    pub fn save(&self, mobs: &[u32], items: &[u32], now: u64) -> Value {
        let nth = |list: &[u32], id: u32| list.iter().position(|x| *x == id);
        let hosted = !self.lib.setup.dedicated;
        let key = |id: &EntityId| {
            Some(match *id {
                EntityId::Player(_) if hosted && *id == self.myself() => "player".to_string(),
                EntityId::Player(_) => return None,
                EntityId::Mob(n) => format!("mob:{}", nth(mobs, n)?),
                EntityId::Item(n) => format!("item:{}", nth(items, n)?),
                EntityId::Thing(n) if self.has_thing(n) => format!("thing:{n}"),
                EntityId::Thing(_) => return None,
            })
        };
        let tags: BTreeMap<String, &BTreeSet<String>> = self.tags.iter().filter_map(|(id, t)| Some((key(id)?, t))).collect();
        let uuids: BTreeMap<String, [i32; 4]> = self.uuids.iter().filter_map(|(id, u)| Some((key(id)?, *u))).collect();
        let extra: BTreeMap<String, String> = self.extra.iter().filter_map(|(id, c)| Some((key(id)?, Tag::Compound(c.clone()).to_string()))).collect();
        let main = world::dimension::overworld();
        let current = (self.things_dimension.unwrap_or(main).as_str(), &self.things);
        let mut things = Vec::new();
        for (dimension, list) in std::iter::once(current).chain(self.parked_things.iter().map(|(k, v)| (k.as_str(), v))) {
            for t in list {
                let mut entry = json!({ "id": t.id, "kind": t.kind.id(), "pos": t.pos.to_array(), "rot": [t.yaw, t.pitch], "data": Tag::Compound(t.data.clone()).to_string() });
                if dimension != main.as_str() {
                    entry["dimension"] = json!(dimension);
                }
                things.push(entry);
            }
        }
        let storage: BTreeMap<&String, String> = self.storage.iter().map(|(k, v)| (k, v.to_string())).collect();
        let schedule: Vec<(&String, u64)> = self.schedule.iter().map(|s| (&s.id, s.at.saturating_sub(now))).collect();
        let mut v = json!({ "scoreboard": self.scoreboard, "tags": tags, "storage": storage, "schedule": schedule, "random": self.sequences });
        // 空的不写
        if let Some(p) = self.packs.save() {
            v["datapacks"] = p;
        }
        if !uuids.is_empty() {
            v["uuids"] = json!(uuids);
        }
        if !extra.is_empty() {
            v["extra"] = json!(extra);
        }
        let riding: Vec<[String; 2]> = self.riding.iter().filter_map(|(a, b)| Some([key(a)?, key(b)?])).collect();
        if !riding.is_empty() {
            v["riding"] = json!(riding);
        }
        if hosted && !self.recipes.is_empty() {
            v["recipes"] = json!(*self.recipes);
        }
        if let Some(p) = self.save_progress().filter(|_| hosted) {
            v["advancements"] = p;
        }
        if self.clocks != Default::default() {
            v["clocks"] = json!(self.clocks);
        }
        if !things.is_empty() {
            v["things"] = json!(things);
        }
        if let Some(d) = self.display.save(hosted) {
            v["display"] = json!(d);
        }
        v
    }

    /// 读 [`Self::save`] 存的。读不懂的部分写日志、当成没有。数据包的名单（`datapacks`）要先给 [`Self::with_packs`]，这里不看。
    pub fn restore(&mut self, v: &Value, mobs: &[u32], items: &[u32], now: u64) {
        self.restore_with(v, now, |item, n| if item { items } else { mobs }.get(n).copied());
    }

    /// 按存档中的下标找回实体。几个世界合存时，缺的世界仍占原来的位置。
    pub fn restore_with(&mut self, v: &Value, now: u64, lookup: impl Fn(bool, usize) -> Option<u32>) {
        fn part<T: serde::de::DeserializeOwned + Default>(v: &Value, key: &str) -> T {
            let Some(v) = v.get(key) else { return T::default() };
            T::deserialize(v).unwrap_or_else(|e| {
                world::log::warn(format!("存档的命令数据里 {key} 读不懂：{e}"));
                T::default()
            })
        }
        let compound = |s: &str| match snbt::parse(s) {
            Ok(Tag::Compound(c)) => Some(c),
            _ => None,
        };
        self.scoreboard = part(v, "scoreboard");
        self.teams_changed = true;
        self.clocks = part(v, "clocks");
        // 专用服务器的旧存档里写着的是当时 0 号位那个人的，不知道是谁
        let hosted = !self.lib.setup.dedicated;
        if hosted {
            self.recipes = Arc::new(part(v, "recipes"));
            self.restore_progress(v.get("advancements"));
        }
        self.seen = criteria::Seen::loaded();
        // 旧存档（vanilla-commands）里生物的分数按第几只记，认不回来了
        let before = self.scoreboard.holders().count();
        self.scoreboard.rename(|n| (!n.starts_with('\u{1}')).then(|| n.to_string()));
        let bare = |k: &String| k.parse::<usize>().is_ok();
        if v["tags"].as_object().is_some_and(|t| t.keys().any(bare)) || self.scoreboard.holders().count() != before {
            world::log::warn("存档的命令数据是旧写法：生物的标签和分数读不回来".to_string());
        }
        (self.things, self.next_thing) = (Vec::new(), 0);
        self.parked_things.clear();
        let mut thing_ids = self.thing_ids.take().unwrap_or_default();
        thing_ids.clear();
        let here = self.things_dimension.unwrap_or_else(world::dimension::overworld);
        for t in part::<Vec<Value>>(v, "things") {
            let kind = t["kind"].as_str().and_then(|k| ThingKind::ALL.into_iter().find(|x| x.id() == k));
            let pos = <[f64; 3]>::deserialize(&t["pos"]).ok();
            let id = t["id"].as_u64().and_then(|id| u32::try_from(id).ok());
            let (Some(kind), Some(pos), Some(id)) = (kind, pos, id) else { continue };
            let rot = <[f32; 2]>::deserialize(&t["rot"]).unwrap_or_default();
            let data = t["data"].as_str().and_then(compound).unwrap_or_default();
            self.next_thing = self.next_thing.max(id);
            thing_ids.insert(id);
            let dimension = t["dimension"].as_str().unwrap_or("minecraft:overworld");
            let list = if dimension == here.as_str() { &mut self.things } else { self.parked_things.entry(dimension.to_owned()).or_default() };
            list.push(Thing { id, kind, pos: pos.into(), yaw: rot[0], pitch: rot[1], data, slide: DVec3::ZERO });
        }
        self.things.sort_by_key(|t| t.id);
        for list in self.parked_things.values_mut() {
            list.sort_by_key(|t| t.id);
        }
        // 存档里的名字 → 现在的编号；没跟着存回来的是 None
        let me = self.myself();
        let find = |key: &str| {
            let (kind, n) = key.split_once(':').unwrap_or((key, "0"));
            let n = n.parse::<usize>().ok()?;
            let live = |item| lookup(item, n).filter(|id| *id != u32::MAX);
            match kind {
                "player" => hosted.then_some(me),
                "mob" => live(false).map(EntityId::Mob),
                "item" => live(true).map(EntityId::Item),
                "thing" => u32::try_from(n).ok().filter(|id| thing_ids.contains(id)).map(EntityId::Thing),
                _ => None,
            }
        };
        self.tags = part::<BTreeMap<String, BTreeSet<String>>>(v, "tags").into_iter().filter_map(|(k, t)| Some((find(&k)?, t))).collect();
        self.uuids = part::<BTreeMap<String, [i32; 4]>>(v, "uuids").into_iter().filter_map(|(k, u)| Some((find(&k)?, u))).collect();
        self.uuid_index = self.uuids.iter().map(|(&id, &u)| (u, id)).collect();
        self.extra = part::<BTreeMap<String, String>>(v, "extra").into_iter().filter_map(|(k, s)| Some((find(&k)?, compound(&s)?))).collect();
        self.riding = part::<Vec<[String; 2]>>(v, "riding").iter().filter_map(|[a, b]| Some((find(a)?, find(b)?))).collect();
        self.thing_ids = Some(thing_ids);
        self.storage = part::<BTreeMap<String, String>>(v, "storage")
            .into_iter()
            .filter_map(|(k, s)| match compound(&s) {
                Some(c) => Some((k, Tag::Compound(c))),
                None => {
                    world::log::warn(format!("存档的命令存储 {k} 读不懂"));
                    None
                }
            })
            .collect();
        self.schedule = part::<Vec<(String, u64)>>(v, "schedule").into_iter().map(|(id, left)| Scheduled { at: now + left, id }).collect();
        self.schedule.sort_by_key(|s| s.at);
        self.sequences = part(v, "random");
        self.display = part::<display::Saved>(v, "display").into();
        if !hosted {
            self.display.effects.clear();
        }
    }
}
