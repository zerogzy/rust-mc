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
        let moved = self.center.is_none_or(|c| (c.0 - x).abs().max((c.1 - z).abs()) > world::tint::MOVE);
        if moved && self.job.is_none()
            && let Some(t) = self.terrain.upgrade()
            && matches!(*t, Terrain::Earth(_))
        {
            let (tx, rx) = channel();
            (self.job, self.center) = (Some(rx), Some((x, z)));
            std::thread::spawn(move || {
                if let Terrain::Earth(e) = &*t {
                    let (origin, colors) = world::tint::build(&e.earth, x, z);
                    let _ = tx.send(gfx::ClimateMap { origin, colors });
                }
            });
        }
        self.map.clone()
    }
}
