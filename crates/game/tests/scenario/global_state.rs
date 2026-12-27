//! 场景测试：一个世界、一个玩家的状态不和别的共用（openspec 变更 global-state，`specs/global-state/spec.md`）。
//! 网格和画面的几条在 `crates/client/src/scenario_global_state.rs`，扫源码的在 `crates/sim/tests/scenario/global_state.rs`。

use game::access::{EditWorld, edit};
use game::{Action, Game, NoHost, PlayerAct, Someone};
use glam::{DVec3, IVec3};
use sim::Blocks;
use sim::commands::Me;
use sim::item::{Slot, Stack};
use sim::player::{GameMode, Player};
use std::collections::HashMap;
use world::blocks::reg;
use world::{AIR, BlockId, STONE};

#[derive(Default)]
struct Flat(HashMap<[i32; 3], BlockId>);

impl Blocks for Flat {
    fn block(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.0.get(&[x, y, z]).copied().unwrap_or(if y < 64 { STONE } else { AIR })
    }
    fn column_loaded(&self, _: i32, _: i32) -> bool {
        true
    }
}

impl EditWorld for Flat {
    fn apply(&mut self, list: &[([i32; 3], BlockId)]) -> bool {
        self.0.extend(list.iter().copied());
        !list.is_empty()
    }
}

const FEET: DVec3 = DVec3::new(0.5, 64.0, 0.5);

fn item(name: &str) -> Stack {
    Stack::named(name, 1).unwrap_or_else(|| panic!("应有物品 {name}"))
}

fn game() -> Game {
    let mut g = Game::new(FEET, GameMode::Survival);
    (g.player.on_ground, g.spawned) = (true, true);
    g.inv = Default::default();
    g
}

fn tick(g: &mut Game, w: &mut Flat) {
    g.tick_all(w, &mut [] as &mut [(u32, NoHost)]);
}

/// 离玩家远远的地方有一条朝东的传送带，上面躺着一块铁锭。
fn belt() -> (Game, Flat) {
    let (mut g, mut w) = (game(), Flat::default());
    let id = reg().with(reg().default_of("conveyor_basic").expect("应有传送带"), "facing", "east");
    edit(&mut w, &mut g.lv, |e| (10..14).for_each(|x| e.set(IVec3::new(x, 64, 10), id)));
    g.drops.spawn_item(DVec3::new(10.5, 64.13, 10.5), DVec3::ZERO, item("iron_ingot"), 0);
    (g, w)
}

// global-state / 世界的状态不和别的世界共用 / 两个世界的传送带
#[test]
fn 两个世界的传送带() {
    const TICKS: usize = 20;
    let (mut g, mut w) = belt();
    (0..TICKS).for_each(|_| tick(&mut g, &mut w));
    let alone = g.drops.list[0].pos;
    assert!(alone.x > 11.0, "前提：只有一个世界时被带着走：{alone}");

    let mut two = [belt(), belt()];
    for _ in 0..TICKS {
        two.iter_mut().for_each(|(g, w)| tick(g, w));
        assert_eq!(two[0].0.lv.time, two[1].0.lv.time, "前提：同一个游戏刻");
    }
    assert_eq!(two[0].0.drops.list[0].id, two[1].0.drops.list[0].id, "前提：掉落物的编号相同");
    assert_eq!([&two[0], &two[1]].map(|(g, _)| g.drops.list[0].pos), [alone; 2]);
}

// global-state / 世界的状态不和别的世界共用 / 两个世界的背包
#[test]
fn 两个世界的背包() {
    let world = |card: Option<&str>| {
        let mut g = game();
        let mut pack = item("backpack");
        assert_eq!(g.lv.pack_of(&mut pack), Some(0), "前提：第 0 号背包");
        g.lv.backpacks[0].upgrades[0] = card.map(|c| {
            let mut c = item(c);
            g.lv.upgrade_of(&mut c).expect("前提：是升级卡");
            c
        });
        g.lv.refresh_look(0);
        g.drops.spawn_item(DVec3::new(10.5, 64.0, 10.5), DVec3::ZERO, pack, 0);
        g.drops.list[0].age = 5998;
        g
    };
    let mut two = [world(Some("everlasting_upgrade")), world(None)];
    for g in &mut two {
        let mut w = Flat::default();
        tick(g, &mut w);
        assert_eq!(g.drops.list.len(), 1, "前提：还没到 6000 刻");
        (0..5).for_each(|_| tick(g, &mut w));
    }
    assert_eq!(two.each_ref().map(|g| g.drops.list.len()), [1, 0]);
}

/// 手里一把铁镐，背包里一把钻石镐和工具切换升级。
fn miner(g: &mut Game) {
    let mut pack = item("backpack");
    let i = g.lv.pack_of(&mut pack).expect("前提：是背包");
    let mut card = item("tool_swapper_upgrade");
    g.lv.upgrade_of(&mut card).expect("前提：是升级卡");
    g.lv.backpacks[i].upgrades[0] = Some(card);
    g.lv.backpacks[i].items[0] = Some((item("diamond_pickaxe"), 1));
    (g.inv.items[0], g.inv.items[9], g.inv.selected) = (Some(item("iron_pickaxe")), Some(pack), 0);
}

fn held(g: &Game) -> &'static str {
    let s: Slot = g.inv.items[0];
    s.expect("手里应有东西").name()
}

// global-state / 玩家的状态不和别的玩家共用 / 两个人各挖各的
#[test]
fn 两个人各挖各的() {
    let (mut g, mut w) = (game(), Flat::default());
    let mut yi = Someone::new(Me::new("乙", 2), GameMode::Survival);
    yi.player = Player::new(FEET + DVec3::X * 4.0, GameMode::Survival);
    (yi.player.on_ground, yi.spawned) = (true, true);
    let yi = g.join(yi);
    let dig = |g: &mut Game, w: &mut Flat| {
        let pos = g.player.pos.floor().as_ivec3() + IVec3::new(1, -1, 0);
        assert_eq!(w.block(pos.x, pos.y, pos.z), STONE, "前提：挖的是石头");
        g.act(Action::PlayerAction { action: PlayerAct::StartDestroyBlock, pos, direction: IVec3::Y }, w);
        held(g)
    };
    miner(&mut g);
    assert_eq!(dig(&mut g, &mut w), "diamond_pickaxe", "甲第一次挖石头，换成最快的");
    let got = g.as_player(yi, |g| {
        miner(g);
        dig(g, &mut w)
    });
    assert_eq!(got, Some("diamond_pickaxe"), "乙也是第一次挖石头");

    // 对照：甲换回铁镐接着挖石头，手上的又好用，就不换
    miner(&mut g);
    g.act(Action::PlayerAction { action: PlayerAct::AbortDestroyBlock, pos: IVec3::ZERO, direction: IVec3::Y }, &mut w);
    assert_eq!(dig(&mut g, &mut w), "iron_pickaxe");
}
