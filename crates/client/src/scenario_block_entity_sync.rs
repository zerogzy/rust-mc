//! 场景测试：方块实体到客户端（openspec 变更 block-entity-sync，`specs/block-entity-sync/spec.md`，一个场景一个测试）。
//!
//! 网络上的两端、地形用 `scenario_chunk_sync` 的，走真的 QUIC；不读本机文件。

use crate::replica::{Local, Replica};
use crate::scenario_chunk_sync::{POOLS, STILL, Stage, WAIT, id, nap, varied, view};
use ::game::Game;
use glam::{DVec3, IVec3};
use net::Scheme;
use protocol::game::block::ClientboundBlockUpdate;
use sim::item::Stack;
use sim::level::{BlockEntity, Kind, Sign, kind};
use sim::player::GameMode;
use sim::tech::Tech;
use sim::tech::fluid::Tank;
use std::sync::Arc;
use std::time::Instant;
use world::BlockId;
use world::chunks::ChunkStore;

const SIGN: IVec3 = IVec3::new(3, 40, 3);
const FIRE: IVec3 = IVec3::new(5, 40, 3);
const MACHINE: IVec3 = IVec3::new(7, 40, 3);

pub(crate) fn sign(text: &str) -> BlockEntity {
    let mut s = Sign { color: [3, 0], glow: [true, false], ..Default::default() };
    s.text[0][1] = text.into();
    s.text[1][3] = "背面".into();
    BlockEntity { sign: Some(Box::new(s)), ..Default::default() }
}

/// 营火：第二格烤着东西。
fn fire() -> BlockEntity {
    BlockEntity { items: vec![None, Stack::named("beef", 1), None, None], data: [0, 30, 0, 0], total: [0, 600, 0, 0], ..Default::default() }
}

fn machine() -> BlockEntity {
    let tech = Tech { energy: 1234, v: [1, -2, 3, 0, 0, 0, 0, 9], tanks: vec![Tank { fluid: sim::tech::fluid::water(), amount: 500 }], hist: vec![0.5, 1.5], ..Default::default() };
    BlockEntity { tech: Some(Box::new(tech)), title: sim::item::Name::new("一号机"), ..Default::default() }
}

fn put(s: &mut Stage, p: IVec3, block: BlockId, b: BlockEntity) {
    s.store.set_block(p.x, p.y, p.z, block);
    s.game.lv.entities.insert(p, b);
}

/// 加载好的世界，摆好那三样；玩家还没进来。
fn world() -> Stage {
    let mut s = Stage::new(9);
    s.load(view((0, 0), 9).columns().filter(|c| c.0 * c.0 + c.1 * c.1 <= 64));
    put(&mut s, SIGN, id("oak_sign"), sign("你好"));
    put(&mut s, FIRE, id("campfire"), fire());
    put(&mut s, MACHINE, id("capacitor_lv"), machine());
    s
}

fn join(s: &mut Stage) {
    s.views.insert("A".into(), view((0, 0), 2));
    s.join("A", Scheme::Quic);
    s.finish();
}

fn held(s: &Stage, p: IVec3) -> Option<&BlockEntity> {
    s.clients[0].replica.block_entities.get(p)
}

/// 走一刻，等客户端收完。
fn tick(s: &mut Stage) {
    s.tick();
    s.fence();
}

// block-entity-sync / 网络上的玩家看得到方块实体 / 进来时已经有的
#[test]
fn 进来时已经有的() {
    let mut s = world();
    assert!(!s.server.players.iter().any(|p| p.connection.is_memory_connection()), "前提：走的是网络");
    join(&mut s);
    for (p, want) in [(SIGN, sign("你好")), (FIRE, fire()), (MACHINE, machine())] {
        assert_eq!(held(&s, p), Some(&want), "{p}");
    }
    assert_eq!(s.clients[0].replica.block_entities.iter().count(), 3);
    // 没有变就不再发
    let before = s.server.block_entities.encoded;
    assert!(before > 0, "前提：编过");
    (0..5).for_each(|_| tick(&mut s));
    assert_eq!(s.server.block_entities.encoded, before, "什么也没变却又编了包");
}

// block-entity-sync / 网络上的玩家看得到方块实体 / 后来改的、拆的
#[test]
fn 后来改的拆的() {
    let mut s = world();
    join(&mut s);
    s.game.lv.entities.insert(SIGN, sign("换了字"));
    s.store.set_block(FIRE.x, FIRE.y, FIRE.z, world::AIR);
    s.game.lv.entities.remove(&FIRE);
    let new = IVec3::new(-20, 40, 9);
    put(&mut s, new, id("oak_sign"), sign("新放的"));
    tick(&mut s);
    assert_eq!(held(&s, SIGN), Some(&sign("换了字")));
    assert_eq!(held(&s, FIRE), None, "拆掉的营火");
    assert_eq!(held(&s, new), Some(&sign("新放的")), "以前没有方块实体的列");
    assert_eq!(held(&s, MACHINE), Some(&machine()), "没动过的");
    // 方块还在、方块实体没了
    s.game.lv.entities.remove(&SIGN);
    tick(&mut s);
    assert_eq!(held(&s, SIGN), None);
}

// block-entity-sync / 网络上的玩家看得到方块实体 / 走远又回来
#[test]
fn 走远又回来() {
    let mut s = world();
    join(&mut s);
    assert!(held(&s, SIGN).is_some(), "前提：手里有");
    s.views.insert("A".into(), view((5, 0), 2));
    tick(&mut s);
    s.finish();
    assert_eq!(s.clients[0].replica.block_entities.iter().count(), 0, "列撤了，方块实体还在");
    s.game.lv.entities.insert(SIGN, sign("趁你不在"));
    tick(&mut s);
    assert_eq!(held(&s, SIGN), None, "手里没有这一列");
    s.views.insert("A".into(), view((0, 0), 2));
    s.tick();
    s.finish();
    tick(&mut s);
    assert_eq!(held(&s, SIGN), Some(&sign("趁你不在")));
    assert_eq!(held(&s, MACHINE), Some(&machine()), "没变过的也要再给");
}

// block-entity-sync / 变了的只发差 / 在跑的机器
#[test]
fn 在跑的机器() {
    let mut s = world();
    join(&mut s);
    let whole = s.server.block_entities.bytes;
    let mut b = machine();
    for n in 0..40 {
        let t = b.tech.as_mut().unwrap();
        t.energy += 160;
        t.hist.rotate_left(1);
        t.hist[1] = n as f64 * 0.1;
        s.game.lv.entities.insert(MACHINE, b.clone());
        tick(&mut s);
        assert_eq!(held(&s, MACHINE), Some(&b), "第 {n} 刻");
    }
    let each = (s.server.block_entities.bytes - whole) / 40;
    assert!(each < 80, "每刻 {each} 字节");
}

// block-entity-sync / 变了的只发差 / 物品、数据、方块一起变
#[test]
fn 什么都会变() {
    let mut s = world();
    join(&mut s);
    let mut b = fire();
    b.items[2] = Stack::named("porkchop", 1);
    s.game.lv.entities.insert(FIRE, b.clone());
    tick(&mut s);
    assert_eq!(held(&s, FIRE), Some(&b), "多了一样东西");
    b.data[1] = 99;
    s.game.lv.entities.insert(FIRE, b.clone());
    tick(&mut s);
    assert_eq!(held(&s, FIRE), Some(&b), "只变了数，东西还在");
    b.items = vec![None; 4];
    b.data = [0; 4];
    s.game.lv.entities.insert(FIRE, b.clone());
    tick(&mut s);
    assert_eq!(held(&s, FIRE), Some(&b), "回到默认值的、拿空的");
    // 同一格换成别的方块
    put(&mut s, FIRE, id("oak_sign"), sign("换成了牌子"));
    tick(&mut s);
    assert_eq!(held(&s, FIRE), Some(&sign("换成了牌子")));
}

// block-entity-sync / 变了的只发差 / 后来的人
#[test]
fn 后来的人() {
    let mut s = world();
    join(&mut s);
    let mut b = machine();
    b.tech.as_mut().unwrap().energy = 1;
    s.game.lv.entities.insert(MACHINE, b.clone());
    tick(&mut s);
    s.views.insert("B".into(), view((0, 0), 2));
    s.join("B", Scheme::Quic);
    // 他进来的时候机器还在变
    for n in 2..60 {
        b.tech.as_mut().unwrap().energy = n;
        s.game.lv.entities.insert(MACHINE, b.clone());
        tick(&mut s);
    }
    s.finish();
    for (i, c) in s.clients.iter().enumerate() {
        assert_eq!(c.replica.block_entities.get(MACHINE), Some(&b), "第 {i} 个人");
    }
}

// block-entity-sync / 看不见的不发 / 关着的容器
#[test]
fn 关着的容器() {
    let mut s = world();
    let (chest, crate_at) = (IVec3::new(9, 40, 3), IVec3::new(11, 40, 3));
    let block = id("crate");
    assert!(matches!(sim::tech::tk(block), sim::tech::Tk::Crate { .. }), "前提：是板条箱");
    let full = || BlockEntity { items: vec![Stack::named("diamond", 5); 9], loot: Some(("t:a".into(), 7)), viewers: 1, ..Default::default() };
    assert!(full().items[0].is_some(), "前提：有钻石");
    put(&mut s, chest, id("chest"), full());
    put(&mut s, crate_at, block, full());
    join(&mut s);
    assert_eq!(held(&s, chest), None, "箱子不该发");
    assert_eq!(held(&s, crate_at), Some(&BlockEntity { items: vec![None; 9], ..Default::default() }), "板条箱只该有几格");
}

// block-entity-sync / 看不见的不发 / 模组的容器
#[test]
fn 模组的容器() {
    crate::testkit::with_test_mods(concat!(module_path!(), "::模组的容器"), || {
        let mut s = world();
        // `bin` 登记时说了要给客户端，`no_screen` 没说；两种都有自己的数据
        let (open, closed) = (IVec3::new(9, 40, 3), IVec3::new(11, 40, 3));
        let full = |ty: &str, ticks: i64| {
            let mut extra = sim::block_entity::fresh_extra_of(ty);
            let mut tag = sim::block_entity::Tag::default();
            tag.insert("ticks".into(), ticks.into());
            extra.load(&tag);
            assert_ne!(extra, Default::default(), "前提：{ty} 有自己的数据");
            BlockEntity { items: vec![Stack::named("diamond", 5); 9], extra, ..Default::default() }
        };
        for (p, ty) in [(open, "rmc_test_a:bin"), (closed, "rmc_test_a:no_screen")] {
            assert_eq!(kind(id(ty)), Kind::Mod, "前提：{ty} 是模组的方块实体");
            put(&mut s, p, id(ty), full(ty, 7));
        }
        join(&mut s);
        let bare = BlockEntity { items: vec![None; 9], ..Default::default() };
        assert_eq!(held(&s, open), Some(&full("rmc_test_a:bin", 7)), "登记了的照给");
        assert_eq!(held(&s, closed), Some(&bare), "没登记的只该有几格");
        // 里面变了：登记了的跟着变，没登记的连包都不该有
        s.game.lv.entities.insert(closed, full("rmc_test_a:no_screen", 8));
        let before = s.server.block_entities.encoded;
        tick(&mut s);
        assert_eq!((held(&s, closed), s.server.block_entities.encoded), (Some(&bare), before), "看不见的变了不用发");
        s.game.lv.entities.insert(open, full("rmc_test_a:bin", 8));
        tick(&mut s);
        assert_eq!(held(&s, open), Some(&full("rmc_test_a:bin", 8)));
    });
}

// block-entity-sync / 模组画的方块实体都给客户端 / 放在地上的背包
#[test]
fn 放在地上的背包() {
    crate::testkit::with_mods(concat!(module_path!(), "::放在地上的背包"), &[&sophisticatedbackpacks::MOD], || {
        use sophisticatedbackpacks::packs::{colors, with_colors};
        let mut s = world();
        let (at, name) = (IVec3::new(9, 40, 3), "sophisticatedbackpacks:iron_backpack");
        let pack = with_colors(Stack::named(name, 1).expect("有这件背包"), [0xB02E26, 0xFED83D]);
        assert_ne!(colors(&pack), colors(&Stack::named(name, 1).unwrap()), "前提：染过色");
        let mut items = vec![None; 9];
        items[0] = Some(pack);
        let placed = BlockEntity { items, ..Default::default() };
        put(&mut s, at, id(name), placed.clone());
        join(&mut s);
        assert_eq!(held(&s, at), Some(&placed), "渲染器照第一格画，空的就什么也看不见");
    });
}

// block-entity-sync / 模组画的方块实体都给客户端 / 有渲染器的都登记了
#[test]
fn 有渲染器的都登记了() {
    crate::testkit::in_child(concat!(module_path!(), "::有渲染器的都登记了"), || {
        // 有的模组登记方块时就要读自带的标签：先装资源
        let mut jars = modjar::Jars::empty();
        for id in modlist::OPTIONAL {
            if let Some(files) = modlist::resources(id) {
                jars.add_bundled(id, files);
            }
        }
        modjar::install(jars).expect("装得上自带的资源");
        let mods = modlist::selected(Some(modlist::OPTIONAL)).expect("自带的模组都在名单里");
        let rules = modtest::RulesDir::new();
        let env = sim::hooks::Env { rules_dir: rules.path().to_path_buf() };
        let hooks = sim::hooks::build_all(&mods, &env).and_then(|b| b.install()).unwrap_or_else(|e| panic!("装不上模组：{e}"));
        let all = modapi::client::block_entity::BlockEntityRenderers::of(&hooks).expect("有登记渲染器的模组");
        let ids: std::collections::BTreeSet<&str> = all.ids().collect();
        assert!(ids.contains("sophisticatedbackpacks:backpack") && ids.contains("farmersdelight:stove"), "前提：模组装上了：{ids:?}");
        let bad: Vec<_> = ids.into_iter().filter(|i| sim::block_entity::is_synced(i) != Some(true)).collect();
        assert!(bad.is_empty(), "登记了渲染器，却没说要给客户端（`synced`），画出来是空的：{bad:?}");
    });
}

// block-entity-sync / 对不上方块的不给画面 / 方块比数据晚到
#[test]
fn 方块比数据晚到() {
    let mut s = world();
    join(&mut s);
    // 绕开服务端的区块，直接告诉客户端那一格是别的：相当于方块的改动还在路上
    let tell = |s: &mut Stage, block: BlockId| {
        s.server.players[0].connection.send(ClientboundBlockUpdate { pos: FIRE.to_array(), block_state: block }).unwrap();
        s.fence();
    };
    tell(&mut s, id("stone"));
    assert_eq!(held(&s, FIRE), None, "方块已经不是营火了");
    let mut new = fire();
    new.data[1] = 31;
    s.game.lv.entities.insert(FIRE, new.clone());
    tick(&mut s);
    assert_eq!(held(&s, FIRE), None, "数据到了，方块还没到");
    assert_eq!(s.clients[0].replica.block_entities.iter().count(), 2, "一个个列出来的也不该有它");
    tell(&mut s, id("campfire"));
    assert_eq!(held(&s, FIRE), Some(&new), "方块到了");
}

// block-entity-sync / 单人的方块实体同一刻送到 / 同一帧
#[test]
fn 同一帧() {
    let mut store = ChunkStore::new(Arc::new(varied(Arc::default(), Arc::default())), 4, POOLS.clone());
    let mut game = Game::new(DVec3::new(0.5, 64.0, 0.5), GameMode::Creative);
    let mut local = Local::new(protocol::GameProfile::offline("A")).unwrap();
    let mut replica = Replica::default();
    let start = Instant::now();
    while store.column(0, 0).is_none() {
        assert!(start.elapsed() < WAIT, "等不到世界加载好");
        store.update((0, 0), STILL);
        local.chunks(&mut store, &mut replica);
        local.block_entities(&game, &store, &mut replica);
        nap();
    }
    assert!(store.set_block(SIGN.x, SIGN.y, SIGN.z, id("oak_sign")));
    game.lv.entities.insert(SIGN, sign("你好"));
    // `App::deliver_chunks` 的次序
    local.chunks(&mut store, &mut replica);
    local.block_entities(&game, &store, &mut replica);
    assert_eq!(replica.block_entities.get(SIGN), Some(&sign("你好")));
    game.lv.entities.insert(SIGN, sign("改了"));
    local.block_entities(&game, &store, &mut replica);
    assert_eq!(replica.block_entities.get(SIGN), Some(&sign("改了")));
    assert_eq!(local.server.block_entities.encoded, 0, "单人不该编码");
    assert!(replica.chunk.fault.is_none(), "{:?}", replica.chunk.fault);
}

// block-entity-sync / 画面不读服务端的方块实体 / 源码里没有
#[test]
fn 源码里没有() {
    macro_rules! sources {
        ($($f:literal),*) => { [$(($f, include_str!($f))),*] };
    }
    for (name, text) in sources![
        "live.rs", "ambient.rs", "ieanim.rs", "iedyn.rs", "mekdyn.rs", "ieoverlay.rs", "modblockentity.rs", "mobs.rs",
        "home/draw.rs", "home/mod.rs", "home/iecfg.rs", "home/mif.rs", "home/page.rs",
        "../../../mods/refurbished_furniture/src/client/draw.rs", "../../../mods/refurbished_furniture/src/client/wires.rs", "../../../mods/refurbished_furniture/src/client/computer.rs",
        "../../../mods/kaleidoscope_tavern/src/client/draw.rs"
    ] {
        for (i, line) in text.lines().enumerate() {
            assert!(!line.contains("lv.entities") && !line.contains("lv.home_at") && !line.contains("lv.wired("), "{name}:{}：{line}", i + 1);
        }
    }
}
