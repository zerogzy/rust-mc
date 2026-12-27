//! 连着别的服务器时的远处（openspec 变更 remote-far）：自己有和它一样的地形时，远景、地图照单人的办法画，
//! 差的只是哪里被改过。服务端的那一半在 `server/src/sync/far.rs`。

use std::sync::Arc;

use protocol::game::chunk::ServerboundLevelFar;
use world::chunks::{Change, Learned};
use world::lod::{LodStreamer, radius};
use world::stream::Streamer;
use world::terrain_gen::Terrain;

use crate::replica::Replica;

/// 没开远景也要知道这么多个区块以内改过哪里：地图上看得到。
const MAP: i32 = 32;

#[derive(Default)]
pub struct Far {
    ready: bool,
    /// 上次告诉服务器画到多远。
    told: i32,
}

impl Far {
    /// 换上真的地形了。
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// 每次收完包、区块的变化 `changes` 交给 `streamer` 之前调。`levels` = 设置里的远景级数。刚换上地形的那一次
    /// 返回它，颜色和地图要跟着换。
    pub fn frame(&mut self, streamer: &mut Streamer, lod: &mut LodStreamer, replica: &mut Replica, changes: &[Change], levels: u32) -> Option<Arc<Terrain>> {
        let mut new = None;
        if !self.ready
            && let Some(terrain) = replica.generator.terrain()
        {
            streamer.store.set_terrain(terrain.clone());
            lod.set_terrain(terrain.clone());
            // 和地形同一次到的整列：收它的时候还没有地形，现在也还没进 `streamer`
            for change in changes {
                if let Change::Load(at, col) = change {
                    streamer.store.learn(Learned::Whole(*at, col.clone()));
                }
            }
            self.ready = true;
            new = Some(terrain.clone());
        }
        for learned in replica.chunk.learned.drain(..) {
            streamer.store.learn(learned);
        }
        if self.ready {
            // 服务器给的区块可能比自己的视距近
            let view = streamer.view().min(replica.chunk.radius.max(2));
            lod.configure(((view - 1) * 16) as f32, levels);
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
