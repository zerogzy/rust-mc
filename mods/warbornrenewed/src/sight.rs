//! 看出去的样子：夜视仪、望远镜的整屏效果，望远镜拉近。

use crate::{is_binocular, piece};
use modapi::client::LocalPlayer;
use modapi::client::event::ClientEvents;
use modapi::client::viewport::{ComputeFov, ViewportRegistrar};
use modapi::{Prio, Registrar};
use std::sync::{Mutex, PoisonError};

fn scoping(p: &dyn LocalPlayer) -> bool {
    p.is_scoping() && [p.main_hand(), p.off_hand()].into_iter().flatten().any(|s| is_binocular(s.id))
}

/// 屏幕效果（vision.wgsl）：夜视仪放下了 1..3（VisionShaderRegistry 先登记的夜视仪优先），举着望远镜 4。
fn vision(p: &dyn LocalPlayer) -> u32 {
    let nvg = p.armor()[3].clone().filter(|s| s.tag & 1 != 0).and_then(|s| piece(s.id)).map_or(0, |p| p.vision as u32);
    match nvg {
        0 if scoping(p) => 4,
        n => n,
    }
}

/// 望远镜拉近（BinocularClientEvents.onComputeFov）：每次算视野往目标挪 partialTick × 3，目标 0.1；放下就回到 1。
fn zoom(cur: f32, scoping: bool, pt: f32) -> f32 {
    if scoping { (cur - pt * 3.0).max(0.1) } else { 1.0 }
}

pub fn register(r: &mut Registrar) {
    r.register_screen_effect("warbornrenewed:vision", include_str!("vision.wgsl"), vision);
    let cur = Mutex::new(1.0);
    r.on_client::<ComputeFov>(Prio::Normal, move |ev| {
        let mut cur = cur.lock().unwrap_or_else(PoisonError::into_inner);
        *cur = zoom(*cur, scoping(ev.player), ev.partial_tick);
        ev.fov *= *cur;
    });
}

#[cfg(test)]
mod tests {
    use super::zoom;

    #[test]
    fn zooms_in_and_snaps_back() {
        let mut z = 1.0;
        for _ in 0..4 {
            z = zoom(z, true, 0.1);
        }
        assert!((z - 0.1).abs() < 1e-6, "{z}");
        assert_eq!(zoom(z, false, 0.1), 1.0);
    }
}
