//! 半透明方块（染色玻璃、冰……）的面：留在内存里，每帧挑出视野里的，按从远到近交给显卡。
//! 视野里的区段、顺序和各区段的面都没变时，直接用上一帧拼好的那份（显卡那边也不重传）。

use glam::{IVec3, Vec3, Vec4};
use std::collections::HashMap;
use std::sync::Arc;

/// 一帧最多多少个面、多少个区段（和 gfx 的缓冲一样大）；超出时丢最远的。
const MAX_FACES: usize = 262_144;
const MAX_SECTIONS: usize = 16384;

struct Section {
    /// 面（和 centers 一一对应）
    ids: Vec<u64>,
    centers: Vec<[f32; 3]>,
    /// 上次排序时相机在哪一格；换了格子才重排（和原版一样）。
    sorted: Option<IVec3>,
}

#[derive(Default)]
pub struct Glass {
    map: HashMap<[i32; 3], Section>,
    /// 上一帧拼好的面、区段，和拼它时视野里的区段（从远到近）
    out: Arc<Vec<u64>>,
    sections: Vec<gfx::GlassSection>,
    shown: Vec<[i32; 3]>,
    /// 拼好以后有没有区段换过面
    dirty: bool,
    /// 每拼一次加一，显卡那边据此决定要不要重传
    version: u64,
}

impl Glass {
    pub fn set(&mut self, pos: [i32; 3], faces: Vec<(u64, [f32; 3])>) {
        self.dirty = true;
        if faces.is_empty() {
            self.map.remove(&pos);
        } else {
            let (ids, centers) = faces.into_iter().unzip();
            self.map.insert(pos, Section { ids, centers, sorted: None });
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.dirty = true;
    }

    /// (面, 区段, 第几版)
    pub fn collect(&mut self, cam: &gfx::Camera, aspect: f32) -> (Arc<Vec<u64>>, Vec<gfx::GlassSection>, u64) {
        if self.map.is_empty() {
            return (Arc::default(), Vec::new(), 0);
        }
        let m = cam.view_proj(aspect);
        let planes: [Vec4; 4] = [m.row(3) + m.row(0), m.row(3) - m.row(0), m.row(3) + m.row(1), m.row(3) - m.row(1)];
        let mut near: Vec<(f32, [i32; 3])> = Vec::new();
        for &p in self.map.keys() {
            let lo = (IVec3::from(p) * 16 - cam.block).as_vec3() - cam.frac;
            let seen = planes.iter().all(|q| {
                let far = lo + Vec3::select(q.truncate().cmpgt(Vec3::ZERO), Vec3::splat(16.0), Vec3::ZERO);
                q.truncate().dot(far) + q.w >= 0.0
            });
            if seen {
                near.push(((lo + 8.0).length_squared(), p));
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(MAX_SECTIONS);
        let (mut n, mut keep) = (0, 0);
        for (_, p) in &near {
            n += self.map[p].ids.len();
            if n > MAX_FACES {
                break;
            }
            keep += 1;
        }
        let near = &near[..keep];
        // 各区段按相机所在格子重排面（换了格子才排）
        let mut resorted = false;
        for (_, p) in near {
            let s = self.map.get_mut(p).unwrap();
            if s.sorted != Some(cam.block) {
                s.sorted = Some(cam.block);
                resorted = true;
                let eye = (cam.block - IVec3::from(*p) * 16).as_vec3() + cam.frac;
                let d: Vec<f32> = s.centers.iter().map(|c| (Vec3::from(*c) - eye).length_squared()).collect();
                let mut order: Vec<u32> = (0..s.ids.len() as u32).collect();
                order.sort_by(|&a, &b| d[b as usize].total_cmp(&d[a as usize]));
                s.ids = order.iter().map(|&i| s.ids[i as usize]).collect();
                s.centers = order.iter().map(|&i| s.centers[i as usize]).collect();
            }
        }
        let same = !self.dirty && !resorted && self.shown.len() == near.len() && self.shown.iter().zip(near.iter().rev()).all(|(a, b)| *a == b.1);
        if !same {
            self.dirty = false;
            self.version += 1;
            self.shown.clear();
            self.sections.clear();
            let faces = Arc::make_mut(&mut self.out);
            faces.clear();
            for (_, p) in near.iter().rev() {
                let s = &self.map[p];
                self.shown.push(*p);
                self.sections.push(gfx::GlassSection { origin: (IVec3::from(*p) * 16).to_array(), start: faces.len() as u32, count: s.ids.len() as u32, ..Default::default() });
                faces.extend_from_slice(&s.ids);
            }
        }
        (self.out.clone(), self.sections.clone(), self.version)
    }
}
