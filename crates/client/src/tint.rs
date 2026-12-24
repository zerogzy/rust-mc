//! 气候颜色图：人走远了就在后台重算一张，算好再换上。

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Weak};
use world::terrain_gen::Terrain;

#[derive(Default)]
pub struct ClimateTint {
    /// 换世界后旧的地形就没了，晚到的结果自然作废。
    terrain: Weak<Terrain>,
    map: Option<Arc<gfx::ClimateMap>>,
    center: Option<(f64, f64)>,
    job: Option<Receiver<gfx::ClimateMap>>,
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
            && let Some(far) = t.planet().map(|_| world::tint::MOVE).or(t.biome_data().map(|_| world::tint::BIOME_MOVE))
            && self.center.is_none_or(|c| (c.0 - x).abs().max((c.1 - z).abs()) > far)
        {
            let (tx, rx) = channel();
            (self.job, self.center) = (Some(rx), Some((x, z)));
            std::thread::spawn(move || {
                let map = match t.planet() {
                    Some(e) => Some((world::tint::TEXEL, world::tint::build(&e.earth, x, z))),
                    None => world::tint::build_biomes(&t, x, z).map(|m| (world::tint::BIOME_TEXEL, m)),
                };
                if let Some((texel, (origin, colors))) = map {
                    let _ = tx.send(gfx::ClimateMap { origin, texel, colors });
                }
            });
        }
        self.map.clone()
    }
}
