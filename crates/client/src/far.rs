//! 连着别的服务器时的远处。自己有和它一样的地形时（openspec 变更 remote-far），远景、地图照单人的办法画，差的只是哪里被改过；
//! 没有时照服务器发的粗数据画（openspec 变更 remote-sketch）。服务端的那一半在 `server/src/sync/far.rs`、`sketch.rs`。

use std::sync::Arc;

use protocol::game::chunk::{ServerboundLevelFar, ServerboundLevelSketchWanted};
use world::chunks::{Change, Learned};
use world::lod::{LodStreamer, radius};
use world::sketch::Sketched;
use world::stream::Streamer;
use world::terrain_gen::Terrain;
use world::wire::{SKETCH_ASK, encode_ask};

use crate::replica::Replica;

/// 没开远景也要知道这么多个区块以内改过哪里：地图上看得到。
const MAP: i32 = 32;

#[derive(Default)]
enum Source {
    #[default]
    None,
    /// 粗的，缺哪块向服务器要。
    Sketch(Arc<Sketched>),
    /// 和服务器一样的。
    Own,
}

#[derive(Default)]
pub struct Far {
    source: Source,
    /// 上次告诉服务器画到多远。
    told: i32,
}

impl Far {
    /// 远处有东西可画：自己的地形，或者粗的。
    pub fn ready(&self) -> bool {
        !matches!(self.source, Source::None)
    }

    /// 换上和服务器一样的地形了。
    pub fn own(&self) -> bool {
        matches!(self.source, Source::Own)
    }

    /// 每次收完包、区块的变化 `changes` 交给 `streamer` 之前调。`levels` = 设置里的远景级数。刚换上地形的那一次
    /// 返回它，颜色和地图要跟着换。
    pub fn frame(&mut self, streamer: &mut Streamer, lod: &mut LodStreamer, replica: &mut Replica, changes: &[Change], levels: u32) -> Option<Arc<Terrain>> {
        // 服务器给的区块可能比自己的视距近
        let base = ((streamer.view().min(replica.chunk.radius.max(2)) - 1) * 16) as f32;
        let mut new = None;
        if !self.own()
            && let Some(terrain) = replica.generator.terrain()
        {
            // 照粗的做过的瓦片先撤光；得知的改动留在副本里，换好了再记
            if !lod.idle() || lod.tile_count() > 0 {
                lod.configure(base, 0);
                replica.chunk.sketches.clear();
                return None;
            }
            streamer.store.set_terrain(terrain.clone());
            lod.set_terrain(terrain.clone());
            // 和地形同一次到的整列：收它的时候还没有地形，现在也还没进 `streamer`
            for change in changes {
                if let Change::Load(at, col) = change {
                    streamer.store.learn(Learned::Whole(*at, col.clone()));
                }
            }
            self.source = Source::Own;
            new = Some(terrain.clone());
        }
        // 正在建地形就等它，不先要粗的
        let building = replica.generator.offered() && replica.generator.refused().is_none();
        if !self.ready()
            && !building
            && let Some((height, names)) = replica.chunk.names()
        {
            let sketched = Sketched::new(*height, names.clone());
            let terrain = Arc::new(sketched.terrain().expect("名字表里的高度是对的"));
            streamer.store.set_sketch(terrain.clone());
            lod.set_terrain(terrain.clone());
            for (c, col) in streamer.store.columns() {
                sketched.set_near(c, Some(col.clone()));
            }
            self.source = Source::Sketch(sketched);
            new = Some(terrain);
        }
        match &self.source {
            Source::None => return None,
            Source::Own => {
                for learned in replica.chunk.learned.drain(..) {
                    streamer.store.learn(learned);
                }
                replica.chunk.sketches.clear();
            }
            Source::Sketch(s) => sketch(s, streamer, lod, replica, changes),
        }
        lod.configure(base, levels);
        if self.own() {
            let reach = if levels == 0 { 0 } else { (radius(lod.base, levels) / 16.0).ceil() as i32 };
            let distance = reach.max(MAP);
            if distance != self.told {
                self.told = distance;
                replica.chunk.far = Some(ServerboundLevelFar { distance });
            }
        }
        new
    }
}

/// 收粗的数据，缺的向服务器要。
fn sketch(s: &Sketched, streamer: &mut Streamer, lod: &mut LodStreamer, replica: &mut Replica, changes: &[Change]) {
    for change in changes {
        match change {
            Change::Load(c, col) => s.set_near(*c, Some(col.clone())),
            Change::Unload(c) => s.set_near(*c, None),
            Change::Blocks { cols, .. } => cols.iter().for_each(|(c, col)| s.set_near(*c, Some(col.clone()))),
        }
    }
    for body in std::mem::take(&mut replica.chunk.sketches) {
        let came = match s.put(body.bytes()) {
            Ok(came) => came,
            Err(e) => {
                replica.chunk.fault.get_or_insert(e.0);
                return;
            }
        };
        // 以前没有的，等着它的自己会再来问；换掉的要叫它们重做
        for (p, _) in came.iter().filter(|(p, had)| *had && !p.tint) {
            lod.sheet_changed(p);
            let ([x, z], n) = (p.origin(), p.size() / 16);
            // 地图粗的几级不跟着单个区块变
            if n <= 16 {
                streamer.store.touched.extend((0..n * n).map(|i| ((x >> 4) + i % n, (z >> 4) + i / n)));
            }
        }
    }
    if replica.chunk.ask.is_none() {
        let list = s.take_wanted(SKETCH_ASK);
        if !list.is_empty() {
            replica.chunk.ask = Some(ServerboundLevelSketchWanted { pieces: encode_ask(&list).into() });
        }
    }
}
