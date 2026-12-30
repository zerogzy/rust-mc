//! 场景测试：联机时挖、放方块的预测和核对（openspec 变更 prediction-blocks，`specs/block-prediction/spec.md`，一个场景一个测试）。
//!
//! 两端是真的：客户端的 [`Predictor`] 出包，经回环地址上的 QUIC 或 WebSocket 到 [`server::Server`]，`Game` 做完再发回来。
//! 每一步分开走（客户端一刻、服务端一刻、客户端收），好看见确认之前的样子。

use crate::interact::{EditWorld, Interact};
use crate::inventory::{Inventory, Stack};
use crate::predict::blocks::Predictor;
use crate::scenario_chunk_sync::{Stage, WAIT, id, nap, surface, view};
use crate::testkit::nobody;
use ::game::NoHost;
use glam::{DVec3, IVec3};
use net::Scheme;
use protocol::game::chunk::ServerboundChunkBatchReceived;
use protocol::game::player::{PlayerActionAction, ServerboundPlayerAction, ServerboundUseItemOn};
use protocol::game::types::{BlockHitResult, Direction, InteractionHand};
use protocol::{AnyPacket, ServerEvent};
use server::EmbeddedHooks;
use sim::Blocks;
use sim::level::Level;
use sim::player::{GameMode, Player};
use std::sync::Arc;
use std::time::Instant;
use world::blocks::reg;
use world::chunks::ChunkStore;
use world::{AIR, BlockId, STONE};

/// 服务端的世界。
pub(crate) struct Stored<'a>(pub(crate) &'a mut ChunkStore);

impl Blocks for Stored<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.block(x, y, z).unwrap_or(AIR)
    }
    fn column_loaded(&self, x: i32, z: i32) -> bool {
        self.0.column_loaded(x, z)
    }
    fn height(&self) -> world::LevelHeight {
        self.0.height()
    }
}

impl EditWorld for Stored<'_> {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.set_blocks(list)
    }
}

pub(crate) struct Duo {
    pub(crate) s: Stage,
    pub(crate) p: Player,
    inv: Inventory,
    pub(crate) it: Interact,
    pub(crate) hand: Predictor,
    lv: Level,
    pub(crate) mobs: sim::mob::Mobs,
    /// 客户端发出去几个动作了，服务端收到几个了。
    sent: usize,
    got: usize,
}

impl Duo {
    /// 两边都站在一块平地中间，手里拿着 `held`，服务端是同一个位置同样的东西。
    pub(crate) fn new(scheme: Scheme, mode: GameMode, held: &str) -> Self {
        let mut s = Stage::new(5);
        s.load(view((0, 0), 2).columns());
        s.views.insert("A".into(), view((0, 0), 2));
        s.join("A", scheme);
        // 4×4 一块平地，比水面高
        let (x, z) = (-6..6).flat_map(|x| (-6..6).map(move |z| (x * 4, z * 4))).find(|&(x, z)| surface(x, z) > 23).expect("前提：有一块比水面高的平地");
        let feet = DVec3::new(x as f64 + 1.5, surface(x, z) as f64 + 1.0, z as f64 + 1.5);
        let clear: Vec<_> = (0..4).flat_map(|i| (0..4).flat_map(move |k| (1..5).map(move |y| ([x + i, surface(x, z) + y, z + k], AIR)))).collect();
        s.store.set_blocks(&clear);
        s.finish();
        let mut p = Player::new(feet, mode);
        (p.on_ground, p.x_rot) = (true, 60.0);
        let mut inv = Inventory::default();
        inv.items = [const { None }; 36];
        inv.items[0] = Stack::named(held, 64);
        (s.game.player, s.game.inv) = (p.clone(), inv.clone());
        s.server.players[0].id = Some(s.game.id);
        Self { s, p, inv, it: Interact::default(), hand: Predictor::default(), lv: Level::new(1), mobs: sim::mob::Mobs::new(1), sent: 0, got: 0 }
    }

    pub(crate) fn send(&mut self, packet: AnyPacket) {
        self.s.clients[0].connection.send_any(packet).unwrap();
        self.sent += 1;
    }

    /// 客户端走一刻，发出去，还不收。
    fn act(&mut self) {
        let chunk = &mut self.s.clients[0].replica.chunk;
        self.hand.tick(&mut self.it, &mut self.p, false, &mut self.inv, chunk, &mut self.lv, &mut nobody(&mut self.mobs));
        for packet in std::mem::take(&mut self.hand.out) {
            self.send(packet);
        }
    }

    /// 按住右键 `n` 刻。
    pub(crate) fn press_and_hold(&mut self, n: usize) {
        self.it.press_use();
        self.it.use_down = true;
        (0..n).for_each(|_| self.act());
    }

    fn click_use(&mut self) {
        self.it.press_use();
        self.act();
    }

    pub(crate) fn click_attack(&mut self) {
        self.it.press_attack();
        self.act();
    }

    /// 服务端等到发给它的都到了，还不办。
    pub(crate) fn arrive(&mut self) {
        let start = Instant::now();
        loop {
            for e in self.s.server.receive(&mut self.s.game, &mut EmbeddedHooks) {
                if let ServerEvent::Packet { packet, .. } = e {
                    self.got += packet.get::<ServerboundChunkBatchReceived>().is_none() as usize;
                }
            }
            if self.got == self.sent {
                return;
            }
            assert!(start.elapsed() < WAIT, "动作一直没到");
            nap();
        }
    }

    /// 服务端办了收到的，走一刻，发回去。
    pub(crate) fn serve(&mut self) {
        self.arrive();
        let s = &mut self.s;
        s.server.requests(&mut s.game, &mut Stored(&mut s.store));
        s.game.tick_all(&mut Stored(&mut s.store), &mut [] as &mut [(u32, NoHost)]);
        self.publish();
    }

    /// 只把方块改动和确认发回去。
    fn publish(&mut self) {
        let s = &mut self.s;
        let views = &s.views;
        s.server.send_chunks(&mut s.store, |p| views.get(&p.profile.name).copied());
    }

    /// 客户端收到服务端发的全部。
    pub(crate) fn hear(&mut self) {
        // 等的时候两端都在收：先数清上行的，不然数漏
        self.arrive();
        self.s.fence();
    }

    fn mine(&self, p: IVec3) -> BlockId {
        self.s.clients[0].replica.chunk.block(p.to_array())
    }

    fn theirs(&self, p: IVec3) -> BlockId {
        self.s.store.block(p.x, p.y, p.z).unwrap()
    }

    fn waiting(&self) -> usize {
        self.s.clients[0].replica.chunk.pending.len()
    }

    fn confirmed(&self) -> i32 {
        self.s.clients[0].replica.chunk.pending.confirmed()
    }

    /// 准星指着的方块和它朝着玩家的那一格。
    fn aim(&self) -> (IVec3, IVec3) {
        let h = crate::interact::pick(&self.s.clients[0].replica.chunk, &self.p, 1.0, None).expect("前提：指着一个方块");
        (h.pos, h.pos + h.normal)
    }

    /// 在脸前面放一块，两边都有。
    fn wall(&mut self, block: BlockId) -> IVec3 {
        let at = self.p.pos.floor().as_ivec3() + IVec3::Z;
        self.s.store.set_blocks(&[(at.to_array(), block)]);
        self.publish();
        self.hear();
        assert_eq!(self.mine(at), block);
        (self.p.x_rot, self.s.game.player.x_rot) = (50.0, 50.0);
        assert_eq!(self.aim().0, at, "前提：准星指着它");
        at
    }

    fn dig(&mut self, action: PlayerActionAction, at: IVec3, sequence: i32) {
        self.send(Arc::new(ServerboundPlayerAction { action, pos: at.to_array(), direction: Direction::North, sequence }));
    }

    /// 全都确认了，两边一样。
    fn agree(&self, at: IVec3) {
        assert_eq!(self.waiting(), 0, "还有没确认的");
        assert_eq!(self.mine(at), self.theirs(at));
    }
}

const BOTH: [Scheme; 2] = [Scheme::Quic, Scheme::Ws];

// ---------------- 客户端先改方块 ----------------

// block-prediction / 客户端先改方块 / 放方块不等服务端
#[test]
fn 放方块不等服务端() {
    for scheme in BOTH {
        let mut d = Duo::new(scheme, GameMode::Survival, "stone");
        let (_, at) = d.aim();
        d.click_use();
        assert_eq!((d.mine(at), d.theirs(at)), (STONE, AIR), "客户端先有");
        assert_eq!(d.hand.overlay(&d.inv).items[0].clone().unwrap().count, 63, "再放时按少了一个算");
        d.serve();
        assert_eq!(d.theirs(at), STONE);
        assert_eq!(d.s.game.inv.items[0].clone().unwrap().count, 63);
        assert_eq!((d.waiting(), d.mine(at)), (1, STONE));
        d.hear();
        assert_eq!(d.mine(at), STONE);
        d.agree(at);
    }
}

// compat-bridge-players / 客户端先做一遍时说自己是客户端（真的预测那条路：处理器看到的是客户端，走桥的也是；服务端再做一遍时都不是）
#[test]
fn 预测时处理器看到的是客户端() {
    use sim::hooks::{Env, ModDef, Prio, UseItemOn, build};
    thread_local!(static SEEN: std::cell::RefCell<Vec<(bool, bool)>> = const { std::cell::RefCell::new(Vec::new()) });
    const MOD: ModDef = ModDef {
        id: "rmc_test_side",
        deps: &[],
        init: |r| r.on::<UseItemOn>(Prio::Normal, |_, ctx| SEEN.with(|s| s.borrow_mut().push((ctx.is_client_side(), jvmbridge::client_side())))),
    };
    let rules = modtest::RulesDir::new();
    let hooks = Arc::new(build(&[&MOD], &Env { rules_dir: rules.path().to_path_buf() }).unwrap_or_else(|e| panic!("测试模组应通过启动检查：{e}")));
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stone");
    d.lv.set_hooks(hooks.clone());
    d.s.game.lv.set_hooks(hooks);
    // 第二次的时候空世界已经换过
    for n in 1..=2 {
        d.click_use();
        assert_eq!(SEEN.take(), [(true, true)], "第 {n} 次，客户端先做一遍");
        assert!(!jvmbridge::client_side(), "预测完就不算了");
        d.serve();
        assert_eq!(SEEN.take(), [(false, false)], "第 {n} 次，服务端再做一遍");
        d.hear();
        (0..4).for_each(|_| d.act());
    }
}

// block-prediction / 客户端先改方块 / 挖方块两边一样
#[test]
fn 挖方块两边一样() {
    for scheme in BOTH {
        let mut d = Duo::new(scheme, GameMode::Survival, "stick");
        let at = d.wall(id("dirt"));
        d.it.attack_down = true;
        d.it.press_attack();
        let mut n = 0;
        while d.mine(at) != AIR {
            d.act();
            n += 1;
            // 徒手挖泥土 15 刻
            assert!(n <= 15, "挖了 {n} 刻还在");
            let done = d.mine(at) == AIR;
            assert!(done || d.hand.crack().is_some(), "挖着的时候有裂纹");
            assert_eq!(d.theirs(at), id("dirt"), "客户端没挖完，服务端不会先没");
            if done {
                d.it.attack_down = false;
            }
            d.serve();
            d.hear();
        }
        assert_eq!(n, 15);
        assert_eq!(d.theirs(at), AIR);
        assert_eq!(d.s.game.drops.list.len(), 1, "掉落物只有服务端的一份");
        d.agree(at);
    }
}

// enchantment-loot / 精准采集的别的作用 / 联机时挖冰
#[test]
fn 联机时挖冰() {
    for scheme in BOTH {
        let mut d = Duo::new(scheme, GameMode::Survival, "stick");
        let at = d.wall(id("ice"));
        assert!(reg().state(d.theirs(at - IVec3::Y)).flag(world::blocks::flag::BLOCKS_MOTION), "前提：冰的下面是实心的");
        d.it.attack_down = true;
        d.it.press_attack();
        let mut n = 0;
        while d.mine(at) == id("ice") {
            d.act();
            n += 1;
            assert!(n <= 15, "挖了 {n} 刻还在");
            if d.mine(at) != id("ice") {
                d.it.attack_down = false;
                assert_eq!(d.mine(at), AIR, "变成水等服务端的");
            }
            d.serve();
            d.hear();
        }
        assert_eq!(d.theirs(at), id("water"));
        d.agree(at);
    }
}

// block-prediction / 客户端先改方块 / 没确认时别人改了同一格
#[test]
fn 没确认时别人改了同一格() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stone");
    let (_, at) = d.aim();
    d.click_use();
    d.s.store.set_blocks(&[(at.to_array(), id("glass"))]);
    d.publish();
    d.hear();
    assert_eq!((d.mine(at), d.waiting()), (STONE, 1), "没确认，画面不动");
    d.serve();
    d.hear();
    assert_eq!(d.mine(at), id("glass"));
    d.agree(at);
}

// ---------------- 确认和换回 ----------------

// block-prediction / 确认和换回 / 服务端不许放
#[test]
fn 服务端不许放() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stone");
    d.s.game.inv.items[0] = None;
    let (on, at) = d.aim();
    let below = d.mine(on);
    d.click_use();
    assert_eq!(d.mine(at), STONE);
    d.serve();
    d.hear();
    assert_eq!((d.mine(at), d.mine(on)), (AIR, below));
    d.agree(at);
    d.act();
    assert_eq!(d.hand.overlay(&d.inv).items[0].clone().unwrap().count, 64, "没用掉");
}

// block-prediction / 确认和换回 / 后一次还没确认
#[test]
fn 后一次还没确认() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Creative, "gold_block");
    let (at, _) = d.aim();
    let old = d.mine(at);
    d.click_attack();
    assert_eq!(d.mine(at), AIR);
    d.arrive();
    d.click_use();
    assert_eq!((d.mine(at), d.waiting()), (id("gold_block"), 1), "前提：两次改的是同一格");
    // 服务端只办了前一次
    let s = &mut d.s;
    s.server.requests(&mut s.game, &mut Stored(&mut s.store));
    d.publish();
    assert_eq!(d.theirs(at), AIR);
    d.hear();
    assert_eq!((d.mine(at), d.waiting()), (id("gold_block"), 1), "前一次确认了，后一次还没有");
    d.serve();
    d.hear();
    assert_eq!(d.mine(at), id("gold_block"));
    d.agree(at);
    assert_ne!(old, id("gold_block"));
}

// block-prediction / 确认和换回 / 换回来时人卡在里面
#[test]
fn 换回来时人卡在里面() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Creative, "stick");
    let at = d.wall(STONE);
    // 服务端认为他在很远的地方
    d.s.game.player.pos.x += 30.0;
    let from = d.p.pos;
    d.click_attack();
    assert_eq!(d.mine(at), AIR);
    d.p.pos = at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    d.serve();
    d.hear();
    assert_eq!(d.mine(at), STONE);
    d.agree(at);
    d.act();
    assert_eq!(d.p.pos, from, "退回挖的时候站的地方");
}

/// 上一条里"中间被服务端传送过的不回"。
#[test]
fn 传送过的不退回去() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Creative, "stick");
    let at = d.wall(STONE);
    d.s.game.player.pos.x += 30.0;
    d.click_attack();
    d.p.pos = at.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    d.s.clients[0].replica.chunk.pending.teleported();
    let here = d.p.pos;
    d.serve();
    d.hear();
    d.act();
    assert_eq!((d.mine(at), d.p.pos), (STONE, here));
}

/// 要求正文：序号是负的断开。
#[test]
fn 负的序号断开() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Creative, "stick");
    let at = d.wall(STONE);
    d.dig(PlayerActionAction::StartDestroyBlock, at, -1);
    let start = Instant::now();
    while d.s.clients[0].connection.closed().is_none() {
        assert!(start.elapsed() < WAIT, "一直没断开");
        d.s.server.receive(&mut d.s.game, &mut EmbeddedHooks);
        let c = &mut d.s.clients[0];
        crate::replica::deliver(&mut c.connection, &mut c.replica);
        nap();
    }
    assert_eq!(d.theirs(at), STONE);
}

// ---------------- 服务端核对挖掘 ----------------

// block-prediction / 服务端核对挖掘 / 说得太早
#[test]
fn 说得太早() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stick");
    let at = d.wall(STONE);
    d.dig(PlayerActionAction::StartDestroyBlock, at, 1);
    for _ in 0..10 {
        d.serve();
    }
    d.dig(PlayerActionAction::StopDestroyBlock, at, 2);
    let mut n = 10;
    while d.theirs(at) != AIR {
        d.serve();
        n += 1;
        assert!(n <= 151, "第 {n} 刻还在");
    }
    assert!(n >= 149, "第 {n} 刻就没了");
    d.hear();
    assert_eq!(d.confirmed(), 2);
    d.agree(at);
}

// block-prediction / 服务端核对挖掘 / 够不着的
#[test]
fn 够不着的() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Creative, "stone");
    let far = d.p.pos.floor().as_ivec3() + IVec3::new(20, -3, 0);
    let (dug, side) = (d.theirs(far), d.theirs(far + IVec3::Y));
    d.dig(PlayerActionAction::StartDestroyBlock, far, 7);
    let hit_result = BlockHitResult { block_pos: far.to_array(), direction: Direction::Up, location: (far.as_dvec3() + DVec3::new(0.5, 1.0, 0.5)).to_array(), inside: false, world_border_hit: false };
    d.send(Arc::new(ServerboundUseItemOn { hand: InteractionHand::MainHand, hit_result, sequence: 8 }));
    d.serve();
    d.hear();
    assert_eq!((d.theirs(far), d.theirs(far + IVec3::Y)), (dug, side));
    assert_eq!(d.confirmed(), 8, "没做也确认");
}

// block-prediction / 服务端核对挖掘 / 放弃
#[test]
fn 放弃() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stick");
    let at = d.wall(id("dirt"));
    d.dig(PlayerActionAction::StartDestroyBlock, at, 1);
    d.serve();
    d.dig(PlayerActionAction::AbortDestroyBlock, at, 0);
    for _ in 0..40 {
        d.serve();
    }
    d.dig(PlayerActionAction::StopDestroyBlock, at, 2);
    for _ in 0..40 {
        d.serve();
    }
    assert_eq!(d.theirs(at), id("dirt"));
}

// ---------------- 朝向跟得上右键 ----------------

// block-prediction / 朝向跟得上右键 / 转身就放楼梯
#[test]
fn 转身就放楼梯() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "oak_stairs");
    d.p.y_rot = 90.0;
    let (_, at) = d.aim();
    d.click_use();
    let placed = d.mine(at);
    assert!(reg().is(placed, "facing", "west"), "{:?}", reg().block(placed).name);
    assert_eq!(d.s.game.player.y_rot, 0.0, "前提：服务端还不知道他转身了");
    d.serve();
    assert_eq!(d.theirs(at), placed);
    d.hear();
    d.agree(at);
}

// ---------------- 对着实体的点击 ----------------

impl Duo {
    /// 两边都有一头牛，在玩家前面 `far` 格；返回服务端那头的编号。
    fn cow(&mut self, far: f64) -> u32 {
        let at = self.p.pos + DVec3::Z * far;
        let id = self.s.game.mobs.spawn(sim::mob::Kind::Cow, at, false, false);
        self.mobs.spawn(sim::mob::Kind::Cow, at, false, false);
        self.mobs.list[0].id = id;
        self.p.x_rot = 25.0;
        id
    }

    fn health(&self, id: u32) -> [f32; 2] {
        [&self.s.game.mobs, &self.mobs].map(|m| m.list[m.find(id).unwrap()].health)
    }
}

// block-prediction / 对着实体的点击 / 打一下生物
#[test]
fn 打一下生物() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stick");
    let id = d.cow(1.6);
    let [full, _] = d.health(id);
    d.click_attack();
    assert_eq!((d.sent, d.health(id)), (1, [full; 2]), "只发一个包，本地不扣");
    d.serve();
    let [theirs, mine] = d.health(id);
    assert!(theirs < full, "服务端的没掉血");
    assert_eq!(mine, full);
}

// block-prediction / 对着实体的点击 / 离得太远的生物
#[test]
fn 离得太远的生物() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stick");
    let id = d.cow(20.0);
    let full = d.health(id);
    d.send(Arc::new(protocol::game::player::ServerboundAttack { entity_id: server::sync::entity::wire(server::sync::entity::Class::Mob, id) }));
    d.arrive();
    let s = &mut d.s;
    s.server.requests(&mut s.game, &mut Stored(&mut s.store));
    assert_eq!(d.health(id), full);
}

// ---------------- 展示框、盔甲架（openspec 变更 world-objects-sync） ----------------

impl Duo {
    /// 服务端在玩家面前的墙上挂两个展示框（上面一个对着眼睛），发过来，放进客户端的 `Level`。
    fn frames(&mut self) {
        let at = self.p.pos.floor().as_ivec3() + IVec3::Z * 2;
        let wall: Vec<_> = (0..3).map(|y| ((at + IVec3::Y * y).to_array(), STONE)).collect();
        self.s.store.set_blocks(&wall);
        for y in [0, 1] {
            let pos = at + IVec3::new(0, y, -1);
            self.s.game.lv.frames.push(sim::things::Frame { pos, dir: 5, glow: false, item: None, rot: 0 });
        }
        self.s.server.send(&mut self.s.game);
        self.publish();
        self.hear();
        let objects = &mut self.s.clients[0].replica.objects;
        objects.settle(true);
        objects.shadow(&mut self.lv);
        (self.p.x_rot, self.s.game.player.x_rot) = (0.0, 0.0);
    }
}

// world-objects-sync / 点展示框和盔甲架走包 / 往展示框里放东西
#[test]
fn 往展示框里放东西() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stick");
    d.frames();
    assert_eq!(d.lv.frames.len(), 2, "前提：客户端看得见两个");
    d.click_use();
    assert_eq!(d.sent, 1);
    d.serve();
    let items: Vec<_> = d.s.game.lv.frames.iter().map(|f| f.item.clone().map(|s| s.name())).collect();
    assert_eq!(items, [None, Some("stick")], "只有对着的那个里有");
    assert_eq!(d.s.game.inv.items[0].clone().unwrap().count, 63);
}

// world-objects-sync / 点展示框和盔甲架走包 / 编号不对
#[test]
fn 点没有的物件() {
    use server::sync::entity::{Class, wire};
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stick");
    d.frames();
    for key in [0, 999] {
        d.send(Arc::new(protocol::game::player::ServerboundInteract { entity_id: wire(Class::Object, key), hand: InteractionHand::MainHand, location: [0.0; 3], using_secondary_action: false }));
    }
    d.serve();
    d.hear();
    assert!(d.s.game.lv.frames.iter().all(|f| f.item.is_none()));
    assert!(d.s.clients[0].connection.closed().is_none());
}

// ---------------- 绳结（openspec 变更 knots-and-pails） ----------------

impl Duo {
    /// 手里只有 `held`（空串是空手），看着前面两格、离脚底 `up` 高的那一点。
    fn face(&mut self, held: &str, up: f64) {
        let stack = (!held.is_empty()).then(|| Stack::named(held, 1).unwrap());
        (self.inv.items[0], self.s.game.inv.items[0]) = (stack.clone(), stack);
        self.p.x_rot = (1.62 - up).atan2(2.0).to_degrees() as f32;
    }

    /// 服务端的生物发过来，放进客户端准星读的那份，和 `Controller::predict` 一样。
    fn see(&mut self) {
        self.s.server.send(&mut self.s.game);
        self.publish();
        let start = Instant::now();
        loop {
            self.hear();
            self.s.clients[0].replica.entities.settle(true);
            let (real, copy) = (&self.s.game.mobs, &self.s.clients[0].replica.entities);
            let ties = |l: &[sim::mob::Mob]| l.iter().map(|m| (m.id, m.leash)).collect::<Vec<_>>();
            if ties(&real.list) == ties(copy.mobs()) {
                self.mobs.list = copy.mobs().to_vec();
                return;
            }
            assert!(start.elapsed() < WAIT, "生物一直没到");
        }
    }

    /// 玩家前面两格立一根栅栏，旁边一头牛拴在上面；返回牛的编号。
    fn tied(&mut self) -> u32 {
        let post = self.p.pos.floor().as_ivec3() + IVec3::Z * 2;
        self.s.store.set_blocks(&[(post.to_array(), id("oak_fence"))]);
        let cow = self.s.game.mobs.spawn(sim::mob::Kind::Cow, self.p.pos + DVec3::new(2.0, 0.0, 2.0), false, false);
        self.real(cow).leash = Some(sim::mob::Tie::Post(post));
        self.see();
        cow
    }

    fn real(&mut self, id: u32) -> &mut sim::mob::Mob {
        let mobs = &mut self.s.game.mobs;
        let i = mobs.find(id).unwrap();
        &mut mobs.list[i]
    }

    fn dropped(&self) -> Vec<&'static str> {
        self.s.game.drops.list.iter().map(|d| d.stack.name()).collect()
    }

    /// 右键线上编号是 `entity_id` 的，服务端走一刻。
    fn touch(&mut self, entity_id: i32) {
        self.send(Arc::new(protocol::game::player::ServerboundInteract { entity_id, hand: InteractionHand::MainHand, location: [0.0; 3], using_secondary_action: false }));
        self.serve();
    }
}

// world-objects-sync / 点绳结走包 / 解下绳结
#[test]
fn 解下绳结() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stick");
    d.face("", 0.6);
    let cow = d.tied();
    d.click_use();
    assert_eq!(d.sent, 1);
    d.serve();
    assert_eq!(d.real(cow).leash, Some(sim::mob::Tie::Player));
}

// world-objects-sync / 点绳结走包 / 打掉绳结
#[test]
fn 打掉绳结() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stick");
    d.face("", 0.6);
    let cow = d.tied();
    d.click_attack();
    assert_eq!(d.sent, 1);
    d.serve();
    assert_eq!((d.real(cow).leash, d.dropped()), (None, vec!["lead"]));
}

// world-objects-sync / 点绳结走包 / 绳结的编号不对
#[test]
fn 点没有的绳结() {
    use server::sync::entity::{Class, wire};
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "stick");
    d.face("", 0.6);
    let cow = d.tied();
    let post = d.real(cow).leash;
    let loose = d.s.game.mobs.spawn(sim::mob::Kind::Cow, d.p.pos - DVec3::Z, false, false);
    assert!(d.s.game.mobs.throw_egg("egg", d.p.pos + DVec3::Y * 1.5, DVec3::Y));
    let egg = d.s.game.mobs.shots[0].id;
    for wrong in [wire(Class::Knot, 0), wire(Class::Knot, 9999), wire(Class::Knot, loose), wire(Class::Shot, 0), wire(Class::Shot, 9999), wire(Class::Shot, egg)] {
        d.touch(wrong);
        assert_eq!((d.real(cow).leash, d.real(loose).leash), (post, None), "点了 {wrong}");
    }
    // 编号对，但是离得远
    d.s.game.player.pos.x += 30.0;
    d.touch(wire(Class::Knot, cow));
    assert_eq!(d.real(cow).leash, post);
    d.s.game.player.pos.x -= 30.0;
    d.touch(wire(Class::Knot, cow));
    assert_eq!(d.real(cow).leash, Some(sim::mob::Tie::Player), "前提：够得着就解得下来");
    d.hear();
    assert!(d.s.clients[0].connection.closed().is_none());
}

// 审查意见（vanilla-extra-potions）：换手时服务端停下正在用的，客户端预测的手也要停；两只手拿的一样时，物品栏的更新看不出换过
#[test]
fn 换手时预测的手也停下() {
    let mut d = Duo::new(Scheme::Quic, GameMode::Survival, "golden_apple");
    d.inv.offhand = d.inv.items[0].clone();
    d.press_and_hold(10);
    assert!(d.hand.hands().eating.is_some() && d.p.vitals.using, "前提：正在吃");
    // 走控制器发动作的那条路：影子攒下，每帧收完包时发（`remote_menus`）
    let mut c = crate::camera::Controller::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Survival);
    (c.local.remote, c.game.hands_on.outbox, c.predictor) = (true, Some(Vec::new()), d.hand);
    c.game.player.vitals.using = true;
    let mut send = |action| {
        c.game.hands_on.outbox.as_mut().unwrap().push(::game::Action::PlayerAction { action, pos: IVec3::ZERO, direction: IVec3::ZERO });
        c.remote_menus();
        (c.predictor.hands().eating.is_some(), c.game.player.vitals.using)
    };
    assert_eq!(send(::game::PlayerAct::DropItem), (true, true), "别的动作不停");
    assert_eq!(send(::game::PlayerAct::SwapItemWithOffhand), (false, false));
}
