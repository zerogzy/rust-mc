//! 每一类状态怎么同步给玩家，一类一个文件，文件名和 `protocol::game` 的一样（openspec 变更 embedded-server D3）。
//! 接一类：在这里加一个文件、[`Seen`] 加一个字段；客户端的那一半在 `client/src/replica/`。

pub mod advancement;
pub mod attachment;
pub mod block_entity;
pub mod border;
pub mod camera;
pub mod chunk;
pub mod commands;
pub mod dialog;
pub mod display;
pub mod enchantment;
pub mod entity;
pub mod far;
pub mod flight;
pub mod sketch;
pub mod interest;
pub mod inventory;
pub mod item;
pub mod level;
pub mod map;
pub mod object;
pub mod own;
mod patch;
pub mod player;
pub mod scoreboard;
pub mod walk;
pub mod waypoint;

use game::drops::ItemEntity;
use game::{Game, someone::Person};
use protocol::ConnectionHandle;
use sim::attach::SyncPlayer;
use sim::commands::Thing;
use sim::level::Level;
use sim::mob::{Mob, Shot};
use sim::player::Player;
use std::sync::Arc;

/// 专用服务器和局域网来客都要按实际维度类型算光照。同名的类型也能被数据包覆盖。
pub fn level_registries(kind: &world::dimension::DimensionType) -> Arc<protocol::RegistryAccess> {
    let key = world::Identifier::parse("minecraft:dimension_type").unwrap();
    let data = if kind.has_skylight { br#"{"has_skylight":true}"#.as_slice() } else { br#"{"has_skylight":false}"#.as_slice() };
    let entry = protocol::RegistryEntry { id: kind.id, data: data.to_vec().into(), known_pack: None };
    let types = protocol::RegistryAccess::builder().dynamic(key, vec![entry]).build().expect("只有当前维度类型");
    Arc::new((*protocol::content::registries()).clone().with(types.registry(key).expect("刚放进去").clone()))
}

/// 专用服务器另外给世界里读出来的对话框和附魔。
pub fn registries(engine: &sim::commands::Commands, kind: &world::dimension::DimensionType) -> Arc<protocol::RegistryAccess> {
    let all = (*level_registries(kind)).clone();
    Arc::new(all.with(dialog::registry(engine.dialogs())).with(enchantment::registry(engine.enchantments())))
}

/// 一个玩家那边现在是什么样子：由发给他的包推出来，和 `Game` 比就知道这一刻要发什么。
#[derive(Default)]
pub struct Seen {
    pub level: level::Seen,
    pub commands: commands::Seen,
    pub entity: entity::Seen,
    pub item: item::Seen,
    pub object: object::Seen,
    pub player: player::Seen,
    pub scoreboard: scoreboard::Seen,
    pub display: display::Seen,
    pub dialog: dialog::Seen,
    pub enchantment: enchantment::Seen,
    pub camera: camera::Seen,
    pub waypoint: waypoint::Seen,
    /// 不在 [`Self::send`] 里发：不在 `Game` 里的人没有背包，见 `Server::send`。
    pub inventory: inventory::Seen,
    /// 同上。
    pub map: map::Seen,
    /// 不在 [`Self::send`] 里发：要区块数据，见 `Server::send_chunks`。
    pub chunk: chunk::Seen,
    /// 不在 [`Self::send`] 里发：死亡消息还要说给所有人，见 `Server::send_own`。
    pub own: own::Seen,
    /// 进来或者重生以后走过几刻（`Entity.tickCount`），附件要发给谁看它。见 `sync::attachment`。
    pub age: u32,
    /// 他自己身上的附件给过全部了。
    pub greeted: bool,
}

impl Seen {
    /// 他那边的实体自己往前走一刻。
    pub fn tick_entities(&mut self) {
        self.entity.tick();
        self.item.tick();
        self.object.tick();
        self.display.tick();
        self.player.tick();
    }

    /// 排在实体前面的。收的人是 `game.id`：有几个人时要先换上来（`Game::as_player`）。`ticked` = 刚走完一刻（不是两刻之间补发）。
    pub fn send_first(&mut self, game: &mut Game, to: &ConnectionHandle, ticked: bool) {
        self.dialog.send(game, to);
        self.enchantment.send(game, to);
        if ticked {
            self.level.tick();
        }
        self.level.send(game, to, ticked);
        self.commands.send(game, to);
    }

    /// 他看得到的生物身上模组的东西，给 [`Task::mods`]。要调模组的处理器，所以在走刻的线程上一个人一个人地问。
    pub fn ask_mods(&self, scene: &Scene, viewer: Viewer, broadcast: Option<i32>, flight: &flight::Flight) -> Vec<(usize, Vec<u8>)> {
        if scene.modded.is_empty() {
            return Vec::new();
        }
        let near = interest::Interest::new(broadcast, viewer.player.pos, &self.chunk, flight);
        let to = SyncPlayer { id: viewer.id, player: viewer.player, tick_count: self.age };
        let his = scene.modded.iter().filter(|&&i| near.sees(interest::mob(scene.mobs[i].kind), scene.mobs[i].pos));
        his.map(|&i| {
            let mut data = Vec::new();
            scene.mobs[i].mod_data(&to, &mut data);
            (i, data)
        })
        .collect()
    }

    /// 排在实体后面的。收的人是 `game.id`。`signals` = 这一刻谁在发定位栏的信号，两刻之间不发。
    pub fn send_last(&mut self, game: &Game, to: &ConnectionHandle, broadcast: Option<i32>, flight: &flight::Flight, signals: Option<&waypoint::Signals>) {
        let near = interest::Interest::new(broadcast, game.player.pos, &self.chunk, flight);
        self.display.send_effects(game, to);
        self.scoreboard.send(game, to);
        // 在实体后面：附着的对象先到
        self.camera.send(game, to);
        if let Some(signals) = signals {
            self.waypoint.send(game, to, &near, signals);
        }
    }
}

/// 所有人共用的那一份：世界里现在有哪些实体。几条线程同时读，所以不拿整个 `Game`
/// （openspec 变更 parallel-tick D5）。先调 `Level::name_objects`。
pub struct Scene<'a> {
    mobs: &'a [Mob],
    /// 身上有模组的东西的那几只在 `mobs` 里排第几。
    modded: Vec<usize>,
    /// 生物走过几刻。
    mob_ticks: u64,
    freeze: bool,
    shots: &'a [Shot],
    drops: &'a [ItemEntity],
    things: &'a [Thing],
    lv: &'a Level,
    people: Vec<Person<'a>>,
    /// 谁骑着谁，见 [`Game::riders`]。
    riders: Vec<(u32, u32)>,
}

impl<'a> Scene<'a> {
    pub fn new(game: &'a Game) -> Self {
        Self {
            mobs: &game.mobs.list,
            modded: (0..game.mobs.list.len()).filter(|&i| game.mobs.list[i].has_mod_data()).collect(),
            mob_ticks: game.mobs.tick_count(),
            freeze: game.mobs.freeze,
            shots: &game.mobs.shots,
            drops: &game.drops.list,
            things: game.cmd.engine.things(),
            lv: &game.lv,
            people: game.people().collect(),
            riders: game.riders().collect(),
        }
    }
}

/// 收的人。
#[derive(Clone, Copy)]
pub struct Viewer<'a> {
    pub id: u32,
    pub player: &'a Player,
}

/// 发给一个人的实体，要用别的线程做的那一半。
pub struct Task<'a> {
    pub seen: &'a mut Seen,
    pub to: &'a ConnectionHandle,
    pub viewer: Viewer<'a>,
    /// 跟踪范围打几折（百分比），None 是不限范围、每刻都发。
    pub broadcast: Option<i32>,
    /// 他看得到的生物身上模组的东西：生物在 `Scene::mobs` 里排第几、内容，照先后。见 [`Seen::ask_mods`]。
    pub mods: Vec<(usize, Vec<u8>)>,
}

impl Task<'_> {
    /// 实体发给他。只改他自己的，别人的同时在别的线程上发。
    pub fn run(&mut self, scene: &Scene, flight: &flight::Flight, ticked: bool) {
        if ticked {
            self.seen.tick_entities();
        }
        let Seen { entity, item, object, display, player, chunk, .. } = &mut *self.seen;
        let near = interest::Interest::new(self.broadcast, self.viewer.player.pos, chunk, flight);
        entity.send(scene, self.to, ticked, &near, &self.mods);
        item.send(scene, self.to, ticked, &near);
        player.send(scene, self.viewer, self.to, &near);
        object.send(scene.lv, self.to, &near, self.viewer.id, player);
        display.send(scene.things, self.to, &near);
    }
}
