//! 气候颜色图：人走远了就在后台重算一张，算好再换上。

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use world::terrain_gen::Terrain;
use world::tint::{BIOME_MOVE, BIOME_TEXEL, MOVE, SIZE, build, build_biomes, corner};

/// 颜色还没到齐时隔多久再问。
const RETRY: Duration = Duration::from_millis(200);

#[derive(Default)]
pub struct ClimateTint {
    /// 换世界后旧的地形就没了，晚到的结果自然作废。
    terrain: Weak<Terrain>,
    map: Option<Arc<gfx::ClimateMap>>,
    center: Option<(f64, f64)>,
    job: Option<Receiver<gfx::ClimateMap>>,
    /// 算这张图时群系改过几次（`Terrain::biome_version`），变了就重算。
    version: u32,
    /// 上次问颜色到齐没有。
    asked: Option<Instant>,
}

impl ClimateTint {
    pub fn new(t: &Arc<Terrain>) -> Self {
        Self { terrain: Arc::downgrade(t), ..Default::default() }
    }

    pub fn update(&mut self, x: f64, z: f64) -> Option<Arc<gfx::ClimateMap>> {
        if let Some(j) = &self.job
            && let Ok(m) = j.try_recv()
        {
            (self.map, self.job) = (Some(Arc::new(m)), None);
        }
        if self.job.is_none()
            && let Some(t) = self.terrain.upgrade()
            && let biomes = t.biome_data().is_some()
            && let version = t.biome_version()
            && let texel = if biomes { BIOME_TEXEL } else { t.tint_texel() }
            && (version != self.version
                || self.center.is_none_or(|c| (c.0 - x).abs().max((c.1 - z).abs()) > if texel == BIOME_TEXEL { BIOME_MOVE } else { MOVE }))
            && (biomes || self.arrived(&t, texel, x, z))
        {
            self.version = version;
            let (tx, rx) = channel();
            (self.job, self.center) = (Some(rx), Some((x, z)));
            std::thread::spawn(move || {
                let map = if biomes { build_biomes(&t, x, z) } else { build(&t, x, z) };
                // 颜色到处一样的世界没有图，`job` 留着，不会再算
                if let Some((origin, colors)) = map {
                    let _ = tx.send(gfx::ClimateMap { origin, texel, colors });
                }
            });
        }
        self.map.clone()
    }

    /// 要用的颜色都有了（连着没给种子的服务器时要向它要，openspec 变更 remote-sketch）。
    fn arrived(&mut self, t: &Terrain, texel: i32, x: f64, z: f64) -> bool {
        if self.asked.is_some_and(|a| a.elapsed() < RETRY) {
            return false;
        }
        let ready = t.tint_ready(corner(texel, x, z), texel, SIZE);
        self.asked = (!ready).then(Instant::now);
        ready
    }
}
