//! 场景测试：单人的服务端在自己的线程上时客户端那一半（openspec 变更 server-thread，`specs/integrated-server/spec.md`）。
//!
//! 每个测试函数上方的注释按「能力 / 需求 / 场景名」写。`App` 要窗口，这里照它的次序自己走。服务端那一半在
//! `crates/server/tests/scenario/integrated_server.rs`。

use std::time::{Duration, Instant};

use game::access::EditWorld;
use glam::DVec3;
use server::integrated::{Extras, Opening, Started};
use server::world::session::{Create, Place};
use server::{IntegratedServer, WorldSetup};
use sim::player::GameMode;
use world::lod::LodStreamer;
use world::stream::Streamer;

use crate::WorldEdit;
use crate::beside::{Beside, wait_login};
use crate::camera::Controller;
use crate::options::Act;
use crate::replica::{Replica, chunk};
use crate::scenario_chunk_sync::{POOLS, id};
use crate::scenario_remote_world::{LONG, TempDir, nap};

const VIEW: i32 = 4;

struct Single {
    c: Controller,
    st: Streamer,
    lod: LodStreamer,
    fx: crate::fx::Fx,
}

impl Single {
    fn open(dir: &TempDir) -> Single {
        let opening = Opening {
            setup: WorldSetup::plain(),
            saves: Some(dir.0.clone()),
            dir_name: "World".into(),
            new: Create { name: "World".into(), seed: 42, mode: GameMode::Creative, allow_commands: true, preset: "minecraft:flat".into(), settings: None },
            extra_packs: Vec::new(),
            debug: None,
            place: Place::Last,
            time: Some(6000.0),
            view: VIEW,
            sim_radius: VIEW,
            far: 0,
            me: protocol::GameProfile::offline("Alice"),
            client: Default::default(),
            lan: None,
        };
        let Started { server, mut connection, extras, terrain, .. } = IntegratedServer::start(opening).unwrap_or_else(|e| panic!("开不了：{e}"));
        let mut replica = Replica { chunk: chunk::Chunks::beside(terrain.height()), ..Default::default() };
        wait_login(&server, &mut connection, &mut replica).unwrap();
        // 占位的位置和模式都和服务端的不同，要由它改过来
        let mut c = Controller::new(DVec3::new(0.5, 150.0, 0.5), GameMode::Survival);
        c.join(connection, replica);
        c.local.beside = Some(Beside::new(server, extras));
        let st = Streamer::beside(terrain.clone(), VIEW, POOLS.clone());
        let lod = LodStreamer::new(terrain, ((VIEW - 1) * 16) as f32, 0, POOLS.clone());
        let mut s = Single { c, st, lod, fx: crate::fx::Fx::new(crate::sound::Sounds::without_device(None)) };
        s.wait("脚下的区块到了，人站到地上", |s| s.c.replica.position.placed && s.c.game.player.on_ground);
        s
    }

    fn beside(&self) -> &Beside {
        self.c.local.beside.as_ref().unwrap()
    }

    /// `App::deliver_chunks`。
    fn deliver(&mut self) {
        let extras = self.beside().take();
        let c = &mut self.c;
        let changes = c.local.chunks(&mut self.st.store, &mut c.replica);
        self.st.receive(changes);
        for Extras { lights, tops, edits, .. } in extras {
            // 说的那些列都已经收到了
            for l in &lights {
                assert!(self.st.store.column(l.col.0, l.col.1).is_some(), "光照比列先到：{:?}", l.col);
            }
            self.st.give(lights, tops, edits);
        }
        self.beside().wake();
    }

    fn frame(&mut self) {
        self.st.update_data(self.c.column(), (0.0, 0.0));
        self.deliver();
        self.c.frame(0.05, &mut WorldEdit(&mut self.st, &self.lod), &mut self.fx);
        self.deliver();
        self.c.remote_menus();
        assert_eq!(self.c.replica.lost, None, "断开了");
    }

    #[track_caller]
    fn wait(&mut self, what: &str, mut done: impl FnMut(&mut Single) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            self.frame();
            if done(self) {
                return;
            }
            assert!(Instant::now() < end, "等不到：{what}；人在 {}", self.c.game.player.pos);
            // 一帧走一刻，和服务端差不多快
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn put(&self, p: [i32; 3], name: &'static str) {
        assert_eq!(self.beside().on_server(move |_, w| w.apply(&[(p, id(name))])), Some(true), "前提：{name} 放得下");
    }

    fn there(&self, [x, y, z]: [i32; 3]) -> Option<world::BlockId> {
        self.beside().on_server(move |_, w| w.store.block(x, y, z)).flatten()
    }
}

// integrated-server / 世界在自己的线程上走 / 进得去：方块、光照都是服务端给的，自己不算
#[test]
fn 进到自己的世界() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    assert_eq!(s.c.game.player.mode, GameMode::Creative, "模式照服务端的");
    let col = s.c.column();
    s.wait("脚下的光照到了", |s| s.st.lights.column(col.0, col.1).is_some());
    let theirs = s.beside().on_server(move |_, w| w.lights().column(col.0, col.1)).flatten().unwrap();
    assert!(std::sync::Arc::ptr_eq(&theirs, &s.st.lights.column(col.0, col.1).unwrap()), "同一份光照");
    assert_eq!(s.st.block(col.0 * 16, -61, col.1 * 16), s.there([col.0 * 16, -61, col.1 * 16]), "地面一样");
}

// integrated-server / 世界在自己的线程上走 / 挖一格：当场没了，服务端也认
#[test]
fn 挖一格() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    s.c.game.player.x_rot = 90.0;
    let p = (s.c.game.player.pos - DVec3::Y * 0.5).floor().as_ivec3();
    let at = [p.x, p.y, p.z];
    assert_ne!(s.st.block(p.x, p.y, p.z), Some(world::AIR), "前提：脚下是地面");
    s.c.act(Act::Attack, true);
    s.frame();
    s.c.act(Act::Attack, false);
    assert_eq!(s.st.block(p.x, p.y, p.z), Some(world::AIR), "不等服务端，当场就没了");
    s.wait("服务端办了、确认了", |s| s.there(at) == Some(world::AIR) && s.c.replica.chunk.pending.is_empty());
    assert_eq!(s.st.block(p.x, p.y, p.z), Some(world::AIR), "确认以后还是没有");
}

// integrated-server / 两刻之间办包 / 没确认的格子：同一列别处变了，自己刚改的还在；服务端说的记着
#[test]
fn 没确认的格子() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let feet = s.c.game.player.pos.floor().as_ivec3();
    let (x, z) = ((feet.x >> 4) * 16, (feet.z >> 4) * 16);
    let (mine, other) = ([x + 2, 100, z + 2], [x + 9, 100, z + 9]);
    // 只改手里的，不发给服务端，所以一直没确认
    let chunk = &mut s.c.replica.chunk;
    chunk.pending.start(DVec3::ZERO);
    assert!(chunk.predict(mine, id("gold_block")), "前提：预测了一格");
    chunk.pending.stop();

    s.put(other, "stone");
    let see = |s: &Single, [x, y, z]: [i32; 3]| s.st.block(x, y, z);
    s.wait("别处的改动到了", |s| see(s, other) == Some(id("stone")));
    assert_eq!(see(&s, mine), Some(id("gold_block")), "自己改的那格没被整列盖掉");
    assert_eq!(s.c.replica.chunk.block(mine), id("gold_block"));

    // 服务端说那一格其实是石头：先记着，画面不变
    s.put(mine, "stone");
    s.put(other, "dirt");
    s.wait("后一处改动到了", |s| see(s, other) == Some(id("dirt")));
    assert_eq!(see(&s, mine), Some(id("gold_block")), "还没确认，画面不变");
    let known: Vec<_> = s.c.replica.chunk.pending.end_up_to(i32::MAX).into_iter().map(|k| (k.0, k.1)).collect();
    assert_eq!(known, [(mine, id("stone"))], "确认时要换成的是服务端后来说的");
}

// integrated-server / 暂停 / 停住再接着走：客户端这头
#[test]
fn 停住() {
    let dir = TempDir::new();
    let mut s = Single::open(&dir);
    let ticks = |s: &Single| s.beside().on_server(|g, _| g.ticks).unwrap();
    s.c.local.beside.as_mut().unwrap().pause(true);
    let stopped = ticks(&s);
    let until = Instant::now() + Duration::from_millis(300);
    while Instant::now() < until {
        s.deliver();
        nap();
    }
    assert_eq!(ticks(&s), stopped, "停着");
    s.c.local.beside.as_mut().unwrap().pause(false);
    s.wait("接着走", |s| ticks(s) > stopped);
}

// integrated-server / 平常的一帧不进服务端线程 / 源码里没有
#[test]
fn 源码里没有() {
    /// 要等服务端答的地方，都不在平常的一帧里。
    const MAY: [&str; 2] = ["beside.rs", "scenario_beside.rs"];
    fn walk(dir: &std::path::Path, out: &mut Vec<String>) -> usize {
        let mut seen = 0;
        for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            if e.is_dir() {
                seen += walk(&e, out);
            } else if e.extension().is_some_and(|x| x == "rs") {
                seen += 1;
                if std::fs::read_to_string(&e).unwrap().contains(".on_server(") {
                    out.push(e.file_name().unwrap().to_string_lossy().into_owned());
                }
            }
        }
        seen
    }
    let mut found = Vec::new();
    let seen = walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    assert!(seen > 100, "前提：扫到了源码，只有 {seen} 个文件");
    found.sort();
    assert_eq!(found, MAY, "平常的一帧里等服务端，画面就会跟着它卡");
    // 名单里的那个文件只有世界选项页一处
    let own = include_str!("beside.rs");
    assert_eq!(own.matches(".on_server(").count(), 1, "beside.rs 里只有世界选项页问现值");
}
