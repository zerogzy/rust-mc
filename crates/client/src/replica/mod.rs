//! 客户端手里的世界：只由收到的包和它自己每刻的推进更新，画面和声音读它，不读 `Game`
//! （openspec 变更 embedded-server D3）。一类一个文件，文件名和 `protocol::game` 的一样；服务端的那一半在 `server/src/sync/`。

pub mod block_entity;
pub mod chat;
pub mod chunk;
pub mod commands;
pub mod cracks;
pub mod dialog;
pub mod display;
pub mod effects;
pub mod entity;
pub mod generator;
pub mod hud;
pub mod inventory;
pub mod items;
pub mod level;
pub mod maps;
pub mod mount;
pub mod object;
pub mod own;
pub mod player;
pub mod position;
pub mod waypoint;

use crate::game::{Game, Ticked};
use crate::interact::EditWorld;
use crate::predict::blocks::Confirmed;
use ::game::menu::UiOut;
use glam::DVec3;
use protocol::game::chunk::ServerboundLevelGeneratorReady;
use protocol::game::commands::{ClientboundEnchantments, ClientboundTransfer};
use protocol::game::login::{ClientCommandAction, ClientboundLogin, ClientboundRespawn, ServerboundClientCommand};
use protocol::game::misc::ClientboundSetCamera;
use protocol::game::motion::Poses;
use protocol::{ClientConnection, ClientEvent, Component, GameProfile, PayloadContext, Received, RegistryAccess};
use server::Server;
use server::payloads::Down;
use sim::commands::EntityId;
use sim::firework::Rocket;
use sim::uses::Menu;
use std::sync::Arc;
use world::chunks::{Change, ChunkStore};
use world::wire::View;

#[derive(Default)]
pub struct Replica {
    pub level: level::Level,
    /// 各实体上次发来在哪：网络上的只说差多少。
    pub(crate) poses: Poses,
    pub entities: entity::Entities,
    /// 展示框、落沙这些。单人的画面还是直接读 `Level`，联机时用 [`object::Objects::shadow`]。
    pub objects: object::Objects,
    /// 命令的展示实体和后处理效果。展示实体单人还是直接读引擎，联机时用 [`display::Display::shadow`]。
    pub display: display::Display,
    pub chat: chat::Chat,
    pub commands: commands::Commands,
    pub effects: effects::Effects,
    pub cracks: cracks::Cracks,
    pub maps: maps::Pictures,
    /// 单人的界面照旧直接读 `Game`，这一份只用来核对。
    pub inventory: inventory::Items,
    /// 网络上的服务器才发；单人的画面现在直接读同进程的区块。
    pub chunk: chunk::Chunks,
    pub generator: generator::Generator,
    pub block_entities: block_entity::BlockEntities,
    /// 网络上的服务器才发：自己是谁、什么模式，在哪。
    pub login: Option<ClientboundLogin>,
    pub position: position::Position,
    /// 断开了：原因，等 `App` 取走。
    pub lost: Option<Component>,
    /// 服务器叫换到这个地址去（主机，端口），等 `App` 取走。单人没有人发。
    pub transfer: Option<(String, u16)>,
    /// 别的类收到物品时交给它读。
    pub items: items::Items,
    pub own: own::Own,
    pub hud: hud::Hud,
    pub dialogs: dialog::Dialogs,
    /// 服务端登记了的附魔。
    pub enchantments: Arc<sim::enchantment::Enchantments>,
    /// 当前连接完整收到的配方。
    pub recipes: sim::rules::WorldRules,
    pub recipe_sync: server::sync::recipes::Receiving,
    pub waypoints: waypoint::Waypoints,
    /// 服务端叫从谁的眼睛看；是自己、是手里没有的实体时看自己的（`Controller::watch_tick`）。
    pub camera: Option<EntityId>,
    /// 收到过、没有哪一类认的包（名字，几个）。
    pub unknown: std::collections::BTreeMap<String, u32>,
}

impl Replica {
    /// 自己往前走一刻，在收这一刻的包之前。
    pub fn tick(&mut self) {
        self.level.tick();
        self.entities.tick();
        self.objects.tick();
        self.inventory.tick();
        self.cracks.tick();
        self.hud.tick(self.level.tick_rate.runs());
    }

    fn event(&mut self, e: ClientEvent) {
        match e {
            ClientEvent::Packet(p) => self.packet(&p),
            ClientEvent::Bundle(list) => list.iter().for_each(|p| self.packet(p)),
            // 重新进配置阶段以后服务端会从头发一遍
            ClientEvent::Joined { registries, .. } => {
                self.chunk.reset();
                self.recipes = Default::default();
                if self.recipe_sync.revision != 0 {
                    self.clear_ghosts();
                }
                self.recipe_sync = Default::default();
                self.generator.reset();
                self.block_entities.clear();
                self.poses.clear();
                self.objects = Default::default();
                self.display.reset();
                self.cracks.clear();
                self.maps.clear();
                self.hud = Default::default();
                self.waypoints = Default::default();
                self.camera = None;
                self.joined(&registries);
            }
            ClientEvent::Reconfiguring => {}
            ClientEvent::Disconnected { reason, .. } => {
                eprintln!("和服务端断开了：{reason}");
                self.lost = Some(reason);
            }
        }
    }

    /// 世界在走的一刻，这一刻的包收完以后：掉落物和飞着的东西自己走（openspec 变更 net-entity-pace）。
    /// 方块照服务器说的：照自己先挖掉的算，服务器不许的话，掉落物已经陷下去了，服务器那边却没动过，不会来纠正。
    pub fn fly(&mut self) {
        let (w, border) = (Confirmed(&self.chunk), self.level.border.bounds());
        self.entities.fly(&w, &border);
        self.objects.fly(&w, &border);
    }

    /// 进了游戏阶段，配置阶段收到的是这些。
    pub fn joined(&mut self, registries: &RegistryAccess) {
        self.dialogs = dialog::Dialogs::new(server::sync::dialog::joined(registries));
        self.enchantments = Arc::new(server::sync::enchantment::joined(registries));
    }

    /// 网络上的服务器：开世界要的都到了没有（世界多高、自己是谁、在哪）。
    pub fn ready(&self) -> bool {
        self.chunk.height().is_some() && self.login.is_some() && !self.position.teleports.is_empty()
    }

    /// 服务端说的世界是不是超平坦；世界就在这边、没有 `login` 的是 None。
    pub fn flat(&self) -> Option<bool> {
        self.login.as_ref().map(|l| l.common_player_spawn_info.is_flat)
    }

    fn clear_ghosts(&mut self) {
        self.inventory.outs.retain(|out| !matches!(out, UiOut::Ghost(_)));
    }

    fn receive_out(&mut self, out: Vec<UiOut>, revision: u32, container_id: i32) {
        // 配方提示的下标只对当时的配方表和容器有效。
        let current = revision == self.recipe_sync.revision && container_id == self.inventory.menu.id;
        self.inventory.outs.extend(out.into_iter().filter(|out| current || !matches!(out, UiOut::Ghost(_))));
    }

    /// 一个包：哪一类认就归哪一类。
    fn packet(&mut self, p: &Received) {
        // 已经要断开了，剩下的不看
        if self.chunk.fault.is_some() {
            return;
        }
        // 重生的包归 `own`，这里只记下它说的世界是什么样
        if let (Some(r), Some(l)) = (p.get::<ClientboundRespawn>(), &mut self.login) {
            l.common_player_spawn_info = r.common_player_spawn_info.clone();
        }
        self.block_entities.columns(p);
        match self.block_entities.packet(p, &self.chunk) {
            Ok(true) => return,
            Ok(false) => {}
            Err(why) => return self.chunk.fault = Some(why),
        }
        // 换成绝对的位置和头的朝向，当成两个包收
        if let Some((sync, head)) = self.poses.packet(p) {
            self.packet(&Received { packet_type: p.packet_type, packet: Arc::new(sync) });
            if let Some(head) = head {
                self.packet(&Received { packet_type: p.packet_type, packet: Arc::new(head) });
            }
            return;
        }
        if self.own.packet(p) || self.level.packet(p) || self.objects.packet(p, &mut self.items) || self.display.packet(p) || self.entities.packet(p, &mut self.items) || self.chunk.packet(p, &self.generator) {
            return;
        }
        if self.chat.packet(p) || self.commands.packet(p) || self.effects.packet(p) || self.cracks.packet(p) || self.maps.packet(p) {
            return;
        }
        let container_id = self.inventory.menu.id;
        if self.inventory.packet(p, &mut self.items) {
            if self.inventory.menu.id != container_id {
                self.clear_ghosts();
            }
            return;
        }
        if self.position.receive(p, self.own.id(), Some(&self.entities)) || self.hud.packet(p, &mut self.items) || self.generator.packet(p) {
            return;
        }
        if self.dialogs.packet(p) || self.waypoints.packet(p) {
            return;
        }
        if let Some(p) = p.get::<protocol::game::inventory::ClientboundRecipes>() {
            match self.recipe_sync.part(p) {
                Ok(Some(table)) => {
                    self.recipes = table;
                    self.clear_ghosts();
                }
                Ok(None) => {}
                Err(why) => self.chunk.fault = Some(why),
            }
            return;
        }
        if let Some(p) = p.get::<ClientboundEnchantments>() {
            self.enchantments = Arc::new(server::sync::enchantment::replaced(p));
            return;
        }
        if let Some(c) = p.get::<ClientboundSetCamera>() {
            self.camera = server::sync::entity::who(c.camera_id);
            return;
        }
        if let Some(l) = p.get::<ClientboundLogin>() {
            self.login = Some(l.clone());
            return;
        }
        if let Some(t) = p.get::<ClientboundTransfer>() {
            match u16::try_from(t.port) {
                Ok(port) => self.transfer = Some((t.host.clone(), port)),
                Err(_) => eprintln!("服务器叫换过去的端口不对：{}", t.port),
            }
            return;
        }
        let n = self.unknown.entry(format!("{p:?}")).or_default();
        *n += 1;
        if *n == 1 {
            eprintln!("没有处理的包：{p:?}");
        }
    }
}

/// 引擎自己的模组消息（openspec 变更 net-screens D4）：处理器拿到的对象是 [`deliver`] 传的副本。
pub fn down(d: Down, ctx: &mut PayloadContext) {
    let Some(to) = ctx.host::<Replica>() else { return };
    match d {
        Down::Out { out, revision, container_id } => to.receive_out(out, revision, container_id),
        Down::Hidden(list) => to.inventory.inv.extra.hidden.iter_mut().zip(list).for_each(|(h, v)| *h = v),
        Down::MenuExtra(id, data) => to.inventory.menu_extra(id, data),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::game::inventory::{ClientboundContainerClose, ClientboundRecipes, RECIPE_PART};
    use protocol::{PacketFlow, PacketType};

    #[test]
    fn 界面结果只过滤过期的配方提示() {
        let mut to = Replica::default();
        to.recipe_sync.revision = 2;
        to.inventory.menu.id = 3;
        to.receive_out(vec![UiOut::Ghost(4)], 2, 3);
        to.receive_out(vec![UiOut::Ghost(5), UiOut::Say("提示")], 1, 3);
        to.receive_out(vec![UiOut::Swing, UiOut::Ghost(6)], 2, 1);
        assert_eq!(to.inventory.outs, vec![UiOut::Ghost(4), UiOut::Say("提示"), UiOut::Swing]);
    }

    #[test]
    fn 容器编号改变时只清除配方提示() {
        let mut to = Replica::default();
        to.inventory.menu.id = 3;
        let close = Received {
            packet_type: PacketType { flow: PacketFlow::Clientbound, id: "minecraft:container_close" },
            packet: Arc::new(ClientboundContainerClose { container_id: 3 }),
        };
        to.receive_out(vec![UiOut::Ghost(4), UiOut::Swing], 0, 3);
        to.packet(&close);
        assert_eq!(to.inventory.menu.id, 0);
        assert_eq!(to.inventory.outs, vec![UiOut::Swing]);

        to.receive_out(vec![UiOut::Ghost(5)], 0, 0);
        to.packet(&close);
        assert_eq!(to.inventory.outs, vec![UiOut::Swing, UiOut::Ghost(5)]);
    }

    #[test]
    fn 配方版本改变时只清除配方提示() {
        let mut to = Replica::default();
        let data = to.recipes.encode_recipes().unwrap();
        to.receive_out(vec![UiOut::Say("提示"), UiOut::Ghost(4)], 0, 0);
        for (index, part) in data.chunks(RECIPE_PART).enumerate() {
            to.packet(&Received {
                packet_type: PacketType { flow: PacketFlow::Clientbound, id: "rmc:recipes" },
                packet: Arc::new(ClientboundRecipes {
                    revision: 1,
                    offset: (index * RECIPE_PART) as u32,
                    total: data.len() as u32,
                    data: part.to_vec().into(),
                }),
            });
        }
        assert_eq!(to.recipe_sync.revision, 1);
        assert_eq!(to.inventory.outs, vec![UiOut::Say("提示")]);
    }
}

/// 收这条连接上的包写进副本，该回的回掉；服务器发的不对就断开。单人和联机都用它。
pub fn deliver(connection: &mut ClientConnection, to: &mut Replica) {
    connection.tick(&mut ());
    connection.process(to, Replica::event);
    to.chunk.collect();
    to.chunk.flush();
    to.block_entities.changed(&to.chunk.out, &to.chunk);
    for w in to.chunk.wanted.drain(..) {
        let _ = connection.send(w);
    }
    for r in to.chunk.replies.drain(..) {
        let _ = connection.send(r);
    }
    if let Some(built) = to.generator.poll(to.chunk.height()) {
        let _ = connection.send(ServerboundLevelGeneratorReady { built });
    }
    if let Some(f) = to.chunk.far.take() {
        let _ = connection.send(f);
    }
    if let Some(a) = to.chunk.ask.take() {
        let _ = connection.send(a);
    }
    if let Some(why) = &to.chunk.fault
        && connection.closed().is_none()
    {
        connection.disconnect(Component::literal(why.clone()));
    }
}

/// 本地玩家的连接。单人是连到同进程服务端的内存连接；连着别的服务器时是网络上的，同进程的那个闲着。
pub struct Local {
    pub server: Server,
    pub connection: ClientConnection,
    /// 连着别的服务器：世界由它走，这边的 `Game` 只有自己的手和身体（openspec 变更 remote-world）。单人的服务端在自己的
    /// 线程上时也是。
    pub remote: bool,
    /// 单人的服务端在自己的线程上（openspec 变更 server-thread），`remote` 也是 true。
    pub beside: Option<crate::beside::Beside>,
    /// 有局域网来客时：自己周围的那一片，来客各自的视野（openspec 变更 lan-guests）。没有来客时加载着的都是自己的。
    near: Option<View>,
    guests: Vec<(u32, View)>,
    /// 上次给来客发区块是第几刻。
    paced: Option<u64>,
    /// 来客打开了什么界面（`server::action::opened`），等 [`Self::block_entities`] 告诉他们。
    pub opened: Vec<(u32, Menu)>,
}

impl Local {
    pub fn new(me: GameProfile) -> Result<Local, String> {
        let (server, connection) = Server::embedded(me)?;
        Ok(Local { server, connection, remote: false, beside: None, near: None, guests: Vec::new(), paced: None, opened: Vec::new() })
    }

    /// [`Self::chunks`] 之前调：区块发给谁、各发哪一片。`near` = 自己周围，没有来客是 None；`most` = 来客最多看多远。
    pub fn look(&mut self, game: &Game, near: Option<View>, most: i32) {
        (self.near, self.guests) = (near, self.server.guest_views(game, most));
        self.server.chunks.due = self.paced.replace(game.ticks) != Some(game.ticks);
    }

    /// 换成网络上那个服务器的连接。
    pub fn join(&mut self, connection: ClientConnection) {
        (self.connection, self.remote) = (connection, true);
    }

    /// 一刻开头，或者两刻之间刚发了东西：收上行包，当场办。
    pub fn receive(&mut self, game: &mut Game, w: &mut impl EditWorld) {
        if self.remote {
            return;
        }
        self.server.receive_embedded(game);
        self.server.requests_embedded(game, w);
    }

    /// 一刻走完：发出去，当场写进副本。`t` 里的表现也走包，拿走以后是空的。
    pub fn ticked(&mut self, game: &mut Game, t: &mut Ticked, w: &impl EditWorld, to: &mut Replica) {
        self.told(game, t, w);
        self.heard(game, t, to);
    }

    /// 刻速超过 20 或冲刺时补跑的一刻，只有单人有。局域网进来的人每秒只走 20 刻，等下一个整的一刻一起告诉他们。
    pub fn world_only_ticked(&mut self, game: &mut Game, t: &mut Ticked, w: &impl EditWorld, to: &mut Replica) {
        self.server.chat(game);
        self.server.effects(game, Some(t), w);
        self.server.send_extra(game);
        self.payloads(game);
        self.heard(game, t, to);
    }

    fn told(&mut self, game: &mut Game, t: &mut Ticked, w: &impl EditWorld) {
        if self.remote {
            // 表现照服务器发的放，影子自己出的不要
            t.mute();
            // 同进程的服务端自己从队列里取
            if self.beside.is_some() {
                return;
            }
            for (kind, value) in game.lv.hooks.take_payloads_to_server() {
                server::payloads::send(self.connection.handle(), &game.lv.hooks, kind, value);
            }
            // 影子这边的事件里模组以为自己是服务端，发给客户端的不算
            game.lv.hooks.take_payloads_to_client();
        } else {
            self.server.chat(game);
            self.server.effects(game, Some(t), w);
            self.server.foresee(game, t.ran, w);
            self.server.send(game);
            self.server.send_positions(game);
            self.payloads(game);
        }
    }

    fn heard(&mut self, game: &mut Game, t: &mut Ticked, to: &mut Replica) {
        to.tick();
        let ran = to.level.tick_rate.runs();
        if self.remote {
            t.ran = ran;
        }
        deliver(&mut self.connection, to);
        if ran {
            to.fly();
        }
        to.entities.settle(true);
        if self.remote {
            self.shadow(game, to);
        }
        self.objects(true, game, to);
    }

    /// 死亡界面上点了重生（`LocalPlayer.respawn`）；服务端下一次收包时办。
    pub fn ask_respawn(&mut self) {
        let _ = self.connection.send(ServerboundClientCommand { action: ClientCommandAction::PerformRespawn });
    }

    /// `Game` 是影子时（连着别人的服务器），一刻收完包以后调：本人的状态写进影子，自己开始飞、落下来的报上去。
    pub fn shadow(&mut self, game: &mut Game, to: &mut Replica) {
        to.own.apply(&mut game.player, &game.lv.hooks);
        // 影子自己的 `allow_commands` 不算数
        game.op = Some(to.own.level);
        // 一刻多长照服务器的（`Controller::frame`）
        game.lv.tick.set_rate(to.level.tick_rate.rate());
        game.lv.border.clone_from(&to.level.border);
        // 动画照刻数走，环境音、水下的明暗、能不能睡看天色
        let day = to.level.clock.now();
        (game.lv.time, game.lv.clock, game.lv.day) = (to.level.game_time.max(0) as u64, day.floor() as i64, day.rem_euclid(24000.0));
        game.lv.weather.clone_from(&to.level.weather); // 权威的那一份在服务器上，影子照抄
        game.world_spawn = to.level.spawn;
        // 躺下、起来由服务器说；躺了多久自己数（`Game::sleep_tick`），黑屏照它画
        let bed = to.own.bed();
        if game.sleep.map(|s| s.0) != bed {
            game.sleep = bed.map(|head| (head, 0));
        }
        // 坐下、起来也由服务器说
        game.seat = to.own.seat();
        // 推力数连在自己身上的烟花（`Game::body_tick`），影子里只有这几枚
        let rocket = Rocket { pos: DVec3::ZERO, old: DVec3::ZERO, vel: DVec3::ZERO, firework: Default::default(), life: 0, lifetime: 0, rider: game.id, angled: false };
        game.lv.rockets.clear();
        game.lv.rockets.resize(to.own.rockets(), rocket);
        if let Some(p) = to.own.report(&game.player) {
            let _ = self.connection.send(p);
        }
    }

    /// 区块：发出去、当场收进副本，返回副本出的变化（openspec 变更 chunk-replica）。一帧里可以调几次。
    pub fn chunks(&mut self, store: &mut ChunkStore, to: &mut Replica) -> Vec<Change> {
        if !self.remote {
            // 半径 0 = 加载着的全发给他
            let mine = self.near.unwrap_or(View { center: (0, 0), radius: 0 });
            let guests = &self.guests;
            self.server.send_chunks(store, |p| match p.connection.is_memory_connection() {
                true => Some(mine),
                false => guests.iter().find(|g| Some(g.0) == p.id).map(|g| g.1),
            });
        }
        deliver(&mut self.connection, to);
        std::mem::take(&mut to.chunk.out)
    }

    /// 方块实体：紧跟在 [`Self::chunks`] 后面，走过一刻或者区块有变化时才要调。连着别的服务器时由它发。
    pub fn block_entities(&mut self, game: &Game, store: &ChunkStore, to: &mut Replica) {
        if !self.remote {
            self.server.send_block_entities(&game.lv, store);
            self.server.open_pages(game, std::mem::take(&mut self.opened), |p| store.block(p.x, p.y, p.z).unwrap_or(world::AIR));
            deliver(&mut self.connection, to);
        }
    }

    /// 两刻之间模组办了事（开枪）：声音和表现当场发过来，不等下一刻。
    pub fn effects(&mut self, game: &mut Game, w: &impl EditWorld, to: &mut Replica) {
        if !self.remote {
            self.server.effects(game, None, w);
        }
        deliver(&mut self.connection, to);
    }

    /// 两刻之间：有改动才发。
    pub fn sync(&mut self, game: &mut Game, to: &mut Replica) {
        if !self.remote {
            self.server.chat(game);
            self.server.send_changes(game);
            self.payloads(game);
        }
        deliver(&mut self.connection, to);
        if self.remote {
            to.entities.settle_apart();
        } else {
            to.entities.settle(false);
        }
        self.objects(false, game, to);
    }

    /// 同进程的服务端发给房主的模组消息，当场交给处理器。
    fn payloads(&mut self, game: &Game) {
        for (kind, value) in self.server.to_local.drain(..) {
            game.lv.hooks.handle_client_payload(kind, &value);
        }
    }

    /// 模组登记成"收到就处理"的消息（pointblank-mod）：单人当场办完、结果当场送回来，联机时现在就发出去。
    pub fn payloads_at_once(&mut self, game: &mut Game, w: &mut impl EditWorld, to: &mut Replica) {
        // 同进程的服务端自己从队列里取
        if self.remote && self.beside.is_some() {
            return;
        }
        let list = game.lv.hooks.take_payloads_at_once();
        if list.is_empty() {
            return;
        }
        for (kind, value) in list {
            if self.remote {
                server::payloads::send(self.connection.handle(), &game.lv.hooks, kind, value);
            } else {
                let me = game.cmd.me.name.clone();
                game.payload(kind, &value, &me, w);
            }
        }
        self.effects(game, w, to);
        self.sync(game, to);
    }

    /// 展示框、落沙、展示实体这些。联机时世界在服务器上，把收到的放进影子，画面和准星从那里读。
    fn objects(&self, ticked: bool, game: &mut Game, to: &mut Replica) {
        to.objects.settle(ticked);
        to.display.settle(ticked);
        if ticked && to.level.tick_rate.runs() && to.objects.flash() {
            to.level.weather.flash = 2;
        }
        if self.remote {
            to.objects.shadow(&mut game.lv);
            to.display.shadow(&mut game.cmd.engine);
        }
    }
}
