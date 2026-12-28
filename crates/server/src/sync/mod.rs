//! 每一类状态怎么同步给玩家，一类一个文件，文件名和 `protocol::game` 的一样（openspec 变更 embedded-server D3）。
//! 接一类：在这里加一个文件、[`Seen`] 加一个字段；客户端的那一半在 `client/src/replica/`。

pub mod advancement;
pub mod attachment;
pub mod block_entity;
pub mod border;
pub mod camera;
pub mod cc;
pub mod chunk;
pub mod commands;
pub mod dialog;
pub mod display;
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

use game::Game;
use protocol::ConnectionHandle;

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
    pub camera: camera::Seen,
    pub waypoint: waypoint::Seen,
    /// 不在 [`Self::send`] 里发：不在 `Game` 里的人没有背包，见 `Server::send`。
    pub inventory: inventory::Seen,
    /// 同上。
    pub map: map::Seen,
    /// 电脑的屏幕。只给网络上的人发，单人的界面直接读 `Game`，见 `Server::send`。
    pub cc: cc::Seen,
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
    /// 他那边自己往前走一刻。
    pub fn tick(&mut self) {
        self.level.tick();
        self.entity.tick();
        self.item.tick();
        self.object.tick();
        self.display.tick();
        self.player.tick();
    }

    /// 收的人是 `game.id`：有几个人时要先换上来（`Game::as_player`）。`ticked` = 刚走完一刻（不是两刻之间补发）。
    /// `broadcast` = 跟踪范围打几折（百分比），None 是不限范围、每刻都发。`signals` = 这一刻谁在发定位栏的信号，两刻之间不发。
    pub fn send(&mut self, game: &mut Game, to: &ConnectionHandle, ticked: bool, broadcast: Option<i32>, flight: &flight::Flight, signals: Option<&waypoint::Signals>) {
        self.dialog.send(game, to);
        let game = &*game;
        let near = interest::Interest::new(broadcast, game.player.pos, &self.chunk, flight);
        self.level.send(game, to, ticked);
        self.commands.send(game, to);
        self.entity.send(game, to, ticked, &near, self.age);
        self.item.send(game, to, ticked, &near);
        self.object.send(game, to, &near);
        self.display.send(game, to, &near);
        self.player.send(game, to, &near);
        self.scoreboard.send(game, to);
        // 在实体后面：附着的对象先到
        self.camera.send(game, to);
        if let Some(signals) = signals {
            self.waypoint.send(game, to, &near, signals);
        }
    }
}
