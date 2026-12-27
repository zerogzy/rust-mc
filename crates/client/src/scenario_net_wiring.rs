//! 场景测试：联机时准星指得着别的玩家（openspec 变更 net-wiring，`specs/remote-world/spec.md`，「和别人一起玩」）。
//!
//! 甲的客户端是真的 `Controller`，照连着网络服务器的样子走 `frame`；服务器那头是内存连接，收到什么包一个不漏地数。
//! 别的玩家和方块都由包进副本。真的两个客户端一起玩是场景「一起玩一遍」，由 `net_acceptance` 跑。

use std::sync::Arc;
use std::time::Instant;

use game::{Game, NoHost, Someone};
use glam::{DVec3, IVec3};
use protocol::game::player::{PlayerActionAction, ServerboundAttack, ServerboundAttackTime, ServerboundPlayerAction};
use protocol::{GameProfile, ServerEvent, Uuid};
use server::sync::entity::{Class, wire};
use server::{EmbeddedHooks, Server};
use sim::commands::Me;
use sim::player::{GameMode, Player};
use sim::vitals::Cause;
use world::STONE;
use world::chunks::ChunkStore;
use world::terrain_gen::Terrain;
use world::wire::View;

use crate::camera::Controller;
use crate::options::Act;
use crate::replica::Replica;
use crate::replica::player::Person;
use crate::scenario_chunk_sync::{POOLS, STILL, WAIT, nap};
use crate::testkit::Flat;

/// 甲站在这里，平视 +Z。
const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);
/// 乙站在甲和墙中间。
const BETWEEN: DVec3 = DVec3::new(0.5, 64.0, 2.5);
/// 墙上和甲的眼睛一样高的那一格。
const WALL: IVec3 = IVec3::new(0, 65, 4);

struct Stage {
    /// 服务器那边：真的世界、方块、连接。
    g: Game,
    w: Flat,
    store: ChunkStore,
    s: Server,
    /// 甲的客户端，和他走路时踩的地。
    c: Controller,
    ground: Flat,
    fx: crate::fx::Fx,
    /// 乙的编号。
    yi: u32,
    /// 服务器收到的：打了谁；挖方块的动作。
    attacks: Vec<i32>,
    /// 每次攻击前说的画面上是第几刻（openspec 变更 lag-compensation）。
    times: Vec<u32>,
    digs: Vec<(PlayerActionAction, [i32; 3])>,
}

impl Stage {
    fn new() -> Stage {
        let mut g = Game::new(FEET, GameMode::Survival);
        (g.player.on_ground, g.spawned) = (true, true);
        let mut yi = Someone::new(Me::new("Bob", Uuid::offline_player("Bob").0), GameMode::Survival);
        yi.player = Player::new(BETWEEN, GameMode::Survival);
        (yi.player.on_ground, yi.spawned) = (true, true);
        // 和专用服务器上一样，他自己走路；没报就站着不动
        yi.walks = Some(Default::default());
        let yi = g.join(yi);

        // 超平坦的地面是 63，和 `Flat` 的一样高
        let mut store = ChunkStore::new(Arc::new(Terrain::flat()), 2, POOLS.clone());
        let start = Instant::now();
        while !(-1..=1).all(|x| (-1..=1).all(|z| store.column(x, z).is_some())) {
            assert!(start.elapsed() < WAIT, "等不到区块加载好");
            store.update((0, 0), STILL);
            nap();
        }
        let wall = [([0, 64, 4], STONE), (WALL.to_array(), STONE)];
        assert!(store.set_blocks(&wall), "前提：墙放上了");
        let flat = || Flat(wall.into_iter().collect());

        let (s, connection) = Server::embedded(GameProfile::offline("Alice")).expect("内存连接的服务端应建得起来");
        let mut replica = Replica::default();
        // 位置由服务器说是 remote-world 的事，这里当作已经说过了
        replica.position.placed = true;
        let mut c = Controller::new(FEET, GameMode::Survival);
        c.join(connection, replica);
        assert!(c.remote(), "前提：走的是联机那一支");
        let p = &mut c.game.player;
        (p.y_rot, p.x_rot, p.on_ground) = (0.0, 0.0, true);

        let fx = crate::fx::Fx::new(crate::sound::Sounds::without_device(None));
        let mut stage = Stage { g, w: flat(), store, s, c, ground: flat(), fx, yi, attacks: Vec::new(), times: Vec::new(), digs: Vec::new() };
        // 收到以后的下一刻才对着他算准星，所以多走几刻
        stage.run(5);
        stage
    }

    /// 服务器收包、走一刻、发出去；客户端走一帧，正好一刻。
    fn tick(&mut self) {
        for e in self.s.receive(&mut self.g, &mut EmbeddedHooks) {
            let ServerEvent::Packet { packet, .. } = e else { continue };
            if let Some(a) = packet.get::<ServerboundAttack>() {
                self.attacks.push(a.entity_id);
            }
            if let Some(t) = packet.get::<ServerboundAttackTime>() {
                self.times.push(t.tick);
            }
            if let Some(a) = packet.get::<ServerboundPlayerAction>() {
                self.digs.push((a.action, a.pos));
            }
        }
        self.g.tick_all(&mut self.w, &mut [] as &mut [(u32, NoHost)]);
        self.s.send(&mut self.g);
        self.s.send_chunks(&mut self.store, |_| Some(View { center: (0, 0), radius: 0 }));
        let before = self.c.game.ticks;
        self.c.frame(0.05, &mut self.ground, &mut self.fx);
        self.c.replica.chunk.out.clear();
        assert_eq!(self.c.game.ticks, before + 1, "前提：一帧正好一刻");
        assert_eq!(self.c.replica.lost, None, "客户端断开了");
    }

    fn run(&mut self, n: usize) {
        for _ in 0..n {
            self.tick();
        }
    }

    /// 服务器那边对乙做点什么，再等客户端知道。
    fn change(&mut self, f: impl FnOnce(&mut Game)) {
        self.g.as_player(self.yi, f).expect("前提：乙在场");
        self.run(5);
    }

    /// 副本里的乙。
    fn copy(&self) -> Option<&Person> {
        self.c.replica.entities.people.list().iter().find(|p| p.id == self.yi)
    }

    /// 前提：乙站在甲和墙中间，3 格以内；墙在他后面，也够得着。
    #[track_caller]
    fn assert_between(&self) {
        let (me, yi) = (&self.c.game.player, self.g.body_of(self.yi).expect("前提：乙在场"));
        assert!(me.pos.distance(FEET) < 0.01 && yi.pos.distance(BETWEEN) < 0.01, "前提：甲在 {}，乙在 {}", me.pos, yi.pos);
        // 不看人，只看方块
        let block = crate::interact::pick(&self.c.replica.chunk, me, 1.0, None).expect("前提：乙后面有够得着的方块");
        assert_eq!(block.pos, WALL, "前提：准星后面的方块是墙");
        let eye = me.pos + DVec3::Y * me.eye_height_target() as f64;
        let to_yi = Player::new(BETWEEN, GameMode::Survival).bbox().ray(eye, eye + DVec3::Z * 3.0).expect("前提：3 格以内准星对着乙站的地方") * 3.0;
        assert!(to_yi < block.point.distance(eye), "前提：乙离得 {to_yi}，比墙近");
    }

    /// 按住左键几刻再松开，等服务器收到。
    fn hold_attack(&mut self) {
        (self.attacks, self.digs) = Default::default();
        self.c.act(Act::Attack, true);
        self.run(5);
        self.c.act(Act::Attack, false);
        self.run(2);
    }

    /// 准星越过乙指着墙，左键挖的是墙。
    #[track_caller]
    fn assert_through(&mut self, when: &str) {
        assert!(!self.c.interact.off_block(), "{when}：不该指着乙");
        assert_eq!(self.c.interact.hit().map(|h| h.pos), Some(WALL), "{when}：指着的是后面的方块");
        self.hold_attack();
        assert_eq!(self.attacks, [] as [i32; 0], "{when}：不该打乙");
        assert_eq!(self.digs.first(), Some(&(PlayerActionAction::StartDestroyBlock, WALL.to_array())), "{when}：左键挖后面的方块");
    }
}

// remote-world / 和别人一起玩 / 指着别的玩家
#[test]
fn 指着别的玩家() {
    let mut s = Stage::new();
    s.assert_between();
    assert!(s.copy().is_some_and(|p| p.player.pos.distance(BETWEEN) < 0.01), "前提：乙在甲的副本里");
    assert!(s.c.interact.off_block(), "指着的是乙，不是方块");
    assert!(s.c.interact.hit().is_none(), "后面的方块不算指着：{:?}", s.c.interact.hit().map(|h| h.pos));
    s.hold_attack();
    assert_eq!(s.attacks, [wire(Class::Player, s.yi)], "左键打的是乙，按住不重复打");
    assert_eq!(s.digs, [], "按住左键也不挖后面的方块");

    s.change(|g| g.player.set_mode(GameMode::Spectator));
    s.assert_between();
    s.assert_through("乙旁观");
}

// lag-compensation / 近战按玩家看到的那一刻判定：真的客户端打生物之前说画面上是第几刻，打玩家不说
#[test]
fn 打生物之前说第几刻() {
    let mut s = Stage::new();
    // 内存连接的服务器不说刻号，这里替它说
    s.s.players[0].connection.send(protocol::game::entity::ClientboundMobTick { tick: 777 }).unwrap();
    s.run(2);
    s.hold_attack();
    assert_eq!((s.attacks.len(), s.times.len()), (1, 0), "前提：打的是乙");

    s.change(|g| g.player.pos.x += 20.0);
    let cow = s.g.mobs.spawn(sim::mob::Kind::Cow, BETWEEN, false, false);
    s.g.mobs.freeze = true;
    s.c.game.player.x_rot = 25.0;
    s.run(3);
    s.hold_attack();
    assert_eq!(s.attacks, [wire(Class::Mob, cow)], "前提：打的是牛");
    assert_eq!(s.times, [777]);
}

// remote-world / 和别人一起玩：旁观的玩家不被指到，客户端自己也守着
//
// 服务器只把旁观的人发给旁观的人，所以上面那条里乙一旁观就从副本里没了；要副本里有旁观的乙，甲得也旁观。
#[test]
fn 副本里旁观的也不算() {
    let mut s = Stage::new();
    assert_eq!(s.c.interact.people.iter().map(|p| p.0).collect::<Vec<_>>(), [s.yi], "前提：不旁观时准星认得他");
    s.g.player.set_mode(GameMode::Spectator);
    s.change(|g| g.player.set_mode(GameMode::Spectator));
    assert_eq!(s.copy().map(|p| p.player.mode), Some(GameMode::Spectator), "前提：副本里有旁观的乙");
    assert!(s.c.interact.people.is_empty(), "旁观的不给准星认");
}

// remote-world / 和别人一起玩：死了的玩家不被指到
#[test]
fn 死了的玩家指不到() {
    let mut s = Stage::new();
    s.assert_between();
    assert!(s.c.interact.off_block(), "前提：活着时指得到");
    s.change(|g| assert!(g.player.hurt(Cause::Generic, 100.0), "前提：打得着"));
    assert!(s.copy().is_some_and(|p| !p.player.alive()), "前提：副本里有死了的乙");
    s.assert_between();
    s.assert_through("乙死了");
}
