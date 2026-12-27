//! 场景测试：两端确认能算出一样的地形，服务器把种子交给客户端（openspec 变更 gen-handshake，
//! `specs/gen-handshake/spec.md`，一个场景一个测试；指纹那几条在 `server/src/world/recipe.rs`，来客那条在
//! `scenario_lan_guests.rs`）。
//!
//! gen-delta 的「进服时等他建好地形」也在这里：要真的给种子。
//!
//! 台子是区块同步的那个：真的 [`server::Server`]，客户端经回环地址上的 QUIC 连进来；专用服务器的几条连真的
//! [`server::DedicatedServer`]。名字以 `jar_` 开头的要读本机的官方 26.3 jar，找不到就失败。

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Instant;

use net::Scheme;
use protocol::game::chunk::{ClientboundLevelGenerator, ServerboundLevelGeneratorReady};
use server::sync::chunk::MAX_WAIT;
use server::world::recipe::{Here, Offer, Recipe};
use world::chunks::Columns;
use world::generator::{self, DimensionType, GeneratorContext, LevelStem, Registry, WorldPreset};
use world::terrain_gen::Terrain;
use world::Identifier;

use crate::scenario_chunk_sync::{Stage, WAIT, nap, view};
use crate::scenario_gen_delta::settle;
use crate::scenario_remote_world::{Remote, TempDir};

const RADIUS: i32 = 3;

fn mods(list: &[&str]) -> Here {
    Here { mods: list.iter().map(|m| m.to_string()).collect(), ..Here::default() }
}

/// 一个玩家站在 `terrain` 的世界里，还没给他发过区块；他那边生成地形用的东西是 `here`。
fn stage(terrain: Terrain, here: Here) -> Stage {
    let mut s = Stage::with(Arc::new(terrain), RADIUS + 2, Default::default());
    s.load(view((0, 0), RADIUS).columns());
    s.views.insert("A".into(), view((0, 0), RADIUS));
    s.join("A", Scheme::Quic);
    s.clients[0].replica.generator.here = Some(here);
    s
}

/// 走刻，等到 `done`。
#[track_caller]
fn wait(s: &mut Stage, what: &str, done: impl Fn(&Stage) -> bool) {
    let start = Instant::now();
    while !done(s) {
        assert!(start.elapsed() < WAIT, "等不到：{what}");
        s.tick();
        nap();
    }
}

/// 不能用：说了为什么，没有地形，没有说建好了，仍然连着，区块照收。
#[track_caller]
fn refused(s: &mut Stage, why: &str) {
    wait(s, "客户端说为什么不能用", |s| s.clients[0].replica.generator.refused().is_some());
    s.finish();
    let c = &s.clients[0];
    let said = c.replica.generator.refused().unwrap();
    assert!(said.contains(why), "原因是：{said}");
    assert!(c.replica.generator.terrain().is_none());
    assert!(c.connection.closed().is_none(), "断开了");
    assert!(!s.server.players[0].seen.chunk.generates, "不能用却说建好了");
    s.same(0);
}

// gen-handshake / 一样才用 / 两边一样
#[test]
fn 两边一样() {
    let terrain = Terrain::flat();
    let recipe = Recipe::new(77, &terrain, mods(&["a", "b"])).expect("超平坦能给");
    let mut s = stage(terrain, mods(&["a", "b"]));
    s.server.chunks.offer = Some(Offer::new(recipe));
    wait(&mut s, "服务器知道他准备好了", |s| s.server.players[0].seen.chunk.generates);
    let mine = s.clients[0].replica.generator.terrain().expect("准备好了就有地形");
    assert_eq!(mine.stem(), s.store.terrain().stem());
    assert_eq!(s.clients[0].replica.unknown.len(), 0, "有不认的包：{:?}", s.clients[0].replica.unknown);
    // 后面的列是他自己生成的，等齐了再比
    settle(&mut s);
    s.same(0);
}

// gen-handshake / 一样才用 / 指纹不一样
#[test]
fn 指纹不一样() {
    let terrain = Terrain::flat();
    let recipe = Recipe::new(77, &terrain, mods(&["a", "b"])).unwrap();
    let mut s = stage(terrain, mods(&["a"]));
    s.server.chunks.offer = Some(Offer::new(recipe));
    refused(&mut s, "不一样");
}

// gen-handshake / 一样才用 / 服务器发来不能用的设置
#[test]
fn 服务器发来不能用的设置() {
    let flat = |ty: &str, height: i32| format!(r#"{{"preset":"minecraft:flat","type":"rmc:tall","min_y":0,"height":{height},"generator":{{"type":"{ty}"}}}}"#);
    let cases = [
        ("模组的生成器", flat("rmc_test:far", 2048), "不能只凭种子"),
        ("读不懂", "{".to_owned(), "看不懂"),
        ("高度不合法", flat("minecraft:flat", 100), "100"),
        ("高度和世界的不一样", r#"{"preset":"minecraft:normal","type":"minecraft:overworld","min_y":-64,"height":384,"generator":{"type":"minecraft:flat"}}"#.to_owned(), "高度"),
    ];
    for (what, generator, why) in cases {
        println!("{what}");
        let mut s = stage(Terrain::flat(), Here::default());
        let fingerprint = Here::default().fingerprint().unwrap().to_vec().into();
        s.server.players[0].connection.send(ClientboundLevelGenerator { fingerprint, seed: 1, generator }).unwrap();
        refused(&mut s, why);
    }
}

/// 他收到过的列：（整列的，只有改动的）。
fn received(s: &Stage) -> [BTreeSet<(i32, i32)>; 2] {
    [false, true].map(|delta| s.clients[0].replica.chunk.received.iter().filter(|r| r.1 == delta).map(|r| r.0).collect())
}

/// 视野里的全部列，和身边 7×7 以外的。
fn around() -> [BTreeSet<(i32, i32)>; 2] {
    let all: BTreeSet<_> = view((0, 0), RADIUS).columns().collect();
    let outer = all.iter().copied().filter(|c| c.0.abs() > 3 || c.1.abs() > 3).collect();
    [all, outer]
}

// gen-delta / 进服时等他建好地形 / 刚进服
#[test]
fn 刚进服() {
    let terrain = Terrain::flat();
    let recipe = Recipe::new(77, &terrain, mods(&["a"])).unwrap();
    let mut s = stage(terrain, mods(&["a"]));
    let [all, outer] = around();
    assert!(outer.len() > 10, "前提：视野比 7×7 大不少");
    let near: BTreeSet<_> = all.difference(&outer).copied().collect();
    // 什么时候说建好由测试定：超平坦一两毫秒就建好了，由他自己说，不等也轮不到远处的列。先给他地形，他就不理服务器给的种子
    s.clients[0].replica.generator.set(Arc::new(Terrain::flat()));
    s.server.chunks.patience = u32::MAX;
    s.server.chunks.offer = Some(Offer::new(recipe));
    wait(&mut s, "身边的列", |s| received(s)[0].is_superset(&near));
    for _ in 0..100 {
        s.tick();
        nap();
    }
    assert_eq!(received(&s), [near.clone(), BTreeSet::new()], "还没说建好，只该有身边的整列");
    s.clients[0].connection.send(ServerboundLevelGeneratorReady { built: true }).unwrap();
    wait(&mut s, "服务器知道他准备好了", |s| s.server.players[0].seen.chunk.generates);
    settle(&mut s);
    assert_eq!(received(&s), [near, outer], "说了以后，远处的都只发改动");
    s.same(0);
}

// gen-delta / 进服时等他建好地形 / 一直没说建好
#[test]
fn 一直没说建好() {
    let terrain = Terrain::flat();
    let recipe = Recipe::new(77, &terrain, mods(&["a", "b"])).unwrap();
    let mut s = stage(terrain, mods(&["a"]));
    // 已经有地形的不理服务器给的种子，也就一直不回话
    s.clients[0].replica.generator.set(Arc::new(Terrain::flat()));
    s.server.chunks.offer = Some(Offer::new(recipe));
    let [all, outer] = around();
    for _ in 0..MAX_WAIT - 1 {
        s.tick();
        nap();
        assert!(received(&s)[0].is_disjoint(&outer), "没等够就发了远处的");
    }
    s.finish();
    assert!(!s.server.players[0].seen.chunk.generates, "前提：他没说建好了");
    assert_eq!(received(&s), [all, BTreeSet::new()], "过后全是整列");
    s.same(0);
}

// gen-delta / 进服时等他建好地形 / 说了建不了
#[test]
fn 说了建不了() {
    let terrain = Terrain::flat();
    let recipe = Recipe::new(77, &terrain, mods(&["a", "b"])).unwrap();
    let mut s = stage(terrain, mods(&["a"]));
    // 到点那条路关掉：远处的能来，只能是因为他说了
    s.server.chunks.patience = u32::MAX;
    s.server.chunks.offer = Some(Offer::new(recipe));
    refused(&mut s, "不一样");
    assert_eq!(received(&s), [around()[0].clone(), BTreeSet::new()], "全是整列");
}

// gen-handshake / 一样才用 / 原版地形逐格相同
#[test]
fn jar_原版地形逐格相同() {
    const SEED: i64 = -4_815_162_342;
    let jar = assets::find_jar(None).expect("找不到官方 26.3 客户端 jar，这个测试必须有它");
    let r = Registry::builtin();
    let p = r.preset("minecraft:normal").unwrap().clone();
    let ctx = GeneratorContext { seed: SEED, settings: &p.overworld.settings, dimension: &p.overworld.dimension, jar: Some(&jar), bare: &[], generated: &Default::default(), table: None, biome_tags: &r.biome_tags, packs: &[] };
    let terrain = r.create(p.id, p.overworld.clone(), &ctx).unwrap();
    let here = Here { jar: Some(jar.clone()), ..Here::default() };
    let recipe = Recipe::new(SEED, &terrain, here.clone()).expect("原版地形能给");
    let mut s = stage(terrain, here);
    s.server.chunks.offer = Some(Offer::new(recipe));
    wait(&mut s, "服务器知道他准备好了", |s| s.server.players[0].seen.chunk.generates);
    settle(&mut s);
    s.same(0);
    let c = &s.clients[0];
    let mine = c.replica.generator.terrain().unwrap();
    for at in [(0, 0), (-2, 1), (1, -2)] {
        let made = mine.column(at.0, at.1, 0).unwrap();
        // 和服务端世界里的比；手里的列可能就是自己生成的，不能拿来当标准
        let sent = world::wire::settle(s.store.terrain(), at, &s.store.column(at.0, at.1).expect("服务端有这一列"));
        for (y, k) in made.height.ys().flat_map(|y| (0..256).map(move |k| (y, k))) {
            let (x, z) = (k & 15, k >> 4);
            assert_eq!(made.get(x, y, z), sent.get(x, y, z), "{at:?}：({x}, {y}, {z})");
        }
    }
}

// ---------------------------------------------------------------- 专用服务器

/// 开着 `extra` 配置的服务器，Alice 进来走 60 刻，返回她收没收到种子、服务器有没有提醒发不了。
fn offered(extra: &str) -> (bool, bool) {
    let (dir, home) = (TempDir::server(extra), TempDir::new());
    let mut server = dir.start();
    let mut alice = Remote::enter(&mut server, &home, Scheme::Quic);
    let end = Instant::now() + WAIT;
    let mut ticks = 0;
    // 指纹在后台算，给够时间；收到了就不用再等
    while ticks < 60 && !alice.c.replica.generator.offered() {
        alice.frame(&mut server);
        ticks += 1;
        assert!(Instant::now() < end);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let warned = server.log_lines().iter().any(|l| l.contains("种子不发"));
    (alice.c.replica.generator.offered(), warned)
}

// gen-handshake / 服务器默认把种子给客户端 / 专用服务器默认给
#[test]
fn 专用服务器默认给() {
    assert_eq!(offered(""), (true, false), "默认配置没给种子，或者多提醒了一句");
}

// gen-handshake / 服务器默认把种子给客户端 / 专用服务器关掉就不给
#[test]
fn 专用服务器关掉就不给() {
    assert_eq!(offered("rmc-share-seed=false"), (false, false), "关掉了却给了种子，或者多提醒了一句");
}

/// 模组登记的一个生成器，生成出来和超平坦一样。
fn far() -> Registry {
    struct Far(Terrain);
    impl generator::ChunkGenerator for Far {
        fn column(&self, cx: i32, cz: i32, open: u128) -> Option<Arc<world::Column>> {
            self.0.column(cx, cz, open)
        }
        fn grounds(&self, x0: i32, z0: i32, step: i32, n: usize) -> Option<Vec<world::terrain_gen::Ground>> {
            self.0.grounds(x0, z0, step, n)
        }
    }
    let id = Identifier::of("rmc_test", "far").unwrap();
    let mut r = Registry::builtin();
    r.add_generator(id, |_| Ok(Box::new(Far(Terrain::flat())))).unwrap();
    r.add_preset(WorldPreset { id, name: "far".into(), overworld: LevelStem { dimension: DimensionType::tall(), generator: id, settings: serde_json::json!({}) } }).unwrap();
    r
}

// gen-handshake / 服务器默认把种子给客户端 / 别的生成器
#[test]
fn 别的生成器() {
    generator::set_for_thread(Some(Arc::new(far())));
    let got = offered("rmc-share-seed=true\nlevel-type=rmc_test:far");
    generator::set_for_thread(None);
    assert_eq!(got, (false, true), "模组的生成器不该给，要提醒一句");
}
