//! 玩家的外观：皮肤、披风、鞘翅贴图（account-client 的 design.md D2～D4）。
//!
//! 所有玩家的贴图挤在一张 1024×1024 的大图里。[`Sheet`] 管哪张放在哪几格，传到显卡在 `gfx::EntityRenderer`；
//! 下载和缓存在 `account::Skins`。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use account::{Image, PlayerSkin, SkinModel};
use gfx::EntityVertex;
use protocol::GameProfile;

/// 大图一边多少像素，和 `gfx::SKIN_SHEET` 是同一个数。
const SIZE: u32 = gfx::SKIN_SHEET;
/// 一格的边长：一张 64×64 的皮肤，或者一张 64×32 的披风。
const CELL: u32 = 64;
const ROW: u32 = SIZE / CELL;
/// 地方不够时，这么久没画过的先让出来。
const IDLE: Duration = Duration::from_secs(15);

/// 一张贴图在大图里的位置，单位是整张大图。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub at: [f32; 2],
    pub scale: [f32; 2],
}

impl Slot {
    /// 贴图自己的 UV（0 到 1）→ 大图的 UV。
    pub fn uv(&self, [u, v]: [f32; 2]) -> [f32; 2] {
        [self.at[0] + u * self.scale[0], self.at[1] + v * self.scale[1]]
    }

    /// `emit_cube` 刚摆好的顶点换到大图上。`tall` 是模型按多高的贴图写的（64 或 32）。
    pub fn apply(&self, verts: &mut [EntityVertex], tall: f32) {
        for v in verts {
            v.uv = self.uv([v.uv[0], v.uv[1] * 64.0 / tall]);
        }
    }
}

/// 画一个人用的贴图。默认是左上角那张，宽手臂。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub slim: bool,
    pub body: Slot,
    /// 有而且开着才有。
    pub cape: Option<Slot>,
    /// 鞘翅自己的贴图；没有就是披风的，再没有用原版的。
    pub wings: Option<Slot>,
}

impl Default for Look {
    fn default() -> Look {
        let scale = [CELL as f32 / SIZE as f32; 2];
        Look { slim: false, body: Slot { at: [0.0; 2], scale }, cape: None, wings: None }
    }
}

struct Placed {
    image: Arc<Image>,
    /// 左上角的格子和占几格。
    cell: [u32; 2],
    cells: [u32; 2],
    used: Instant,
}

impl Placed {
    fn slot(&self) -> Slot {
        let f = |v: u32| v as f32 / SIZE as f32;
        Slot {
            at: [f(self.cell[0] * CELL), f(self.cell[1] * CELL)],
            scale: [f(self.image.width), f(self.image.height)],
        }
    }

    fn covers(&self, [x, y]: [u32; 2]) -> bool {
        let [cx, cy] = self.cell;
        (cx..cx + self.cells[0]).contains(&x) && (cy..cy + self.cells[1]).contains(&y)
    }
}

/// 第一张放进来的（默认皮肤）一直在左上角，放不下别的时都用它。
pub struct Sheet {
    placed: Vec<Placed>,
    uploads: Vec<([u32; 2], Arc<Image>)>,
}

impl Sheet {
    pub fn new(default: Arc<Image>) -> Sheet {
        let mut s = Sheet { placed: Vec::new(), uploads: Vec::new() };
        s.place(&default, Instant::now()).expect("空的大图放得下一张皮肤");
        s
    }

    pub fn default_slot(&self) -> Slot {
        self.placed[0].slot()
    }

    /// 这张贴图的位置，没放过就放进去。放不下返回空。
    pub fn slot(&mut self, image: &Arc<Image>) -> Option<Slot> {
        let now = Instant::now();
        if let Some(p) = self.placed.iter_mut().find(|p| Arc::ptr_eq(&p.image, image) || p.image == *image) {
            p.used = now;
            return Some(p.slot());
        }
        self.place(image, now)
    }

    fn place(&mut self, image: &Arc<Image>, now: Instant) -> Option<Slot> {
        let cells = [image.width.div_ceil(CELL), image.height.div_ceil(CELL)];
        if cells.contains(&0) || cells.iter().any(|&c| c > ROW) {
            return None;
        }
        // 放不下就从最久没用的开始，一张张腾，腾到放得下；第一张是默认皮肤，不动
        let cell = loop {
            if let Some(c) = self.free(cells) {
                break c;
            }
            let old = (1..self.placed.len()).min_by_key(|&i| self.placed[i].used)?;
            if now.duration_since(self.placed[old].used) < IDLE {
                return None;
            }
            self.placed.remove(old);
        };
        self.uploads.push((cell.map(|c| c * CELL), image.clone()));
        self.placed.push(Placed { image: image.clone(), cell, cells, used: now });
        self.placed.last().map(Placed::slot)
    }

    fn free(&self, [w, h]: [u32; 2]) -> Option<[u32; 2]> {
        let empty = |x: u32, y: u32| !self.placed.iter().any(|p| p.covers([x, y]));
        let fits = |x: u32, y: u32| (y..y + h).all(|cy| (x..x + w).all(|cx| empty(cx, cy)));
        (0..=ROW - h).flat_map(|y| (0..=ROW - w).map(move |x| [x, y])).find(|&[x, y]| fits(x, y))
    }

    /// 上次取过以后新放进来的。
    pub fn take_uploads(&mut self) -> Vec<([u32; 2], Arc<Image>)> {
        std::mem::take(&mut self.uploads)
    }
}

/// 18 套默认皮肤在官方 jar 里的名字。
pub fn default_names() -> Vec<String> {
    (0..18).map(|i| account::default_skin(protocol::Uuid(i)).fallback).collect()
}

/// 所有人的外观。
pub struct Wardrobe {
    defaults: HashMap<String, Arc<Image>>,
    sheet: Sheet,
    skins: account::Skins,
    /// 大图在内存里的一份，界面里的小人用。
    pub pixels: Vec<u8>,
}

impl Wardrobe {
    /// `defaults` 是默认皮肤：贴图名 → 贴图。一张也没有时返回空，不画人。`cache` 是下载的放哪。
    pub fn new(defaults: HashMap<String, Arc<Image>>, cache: PathBuf) -> Option<Wardrobe> {
        let first = defaults.get("entity/player/wide/steve").or_else(|| defaults.values().next())?.clone();
        Some(Wardrobe {
            defaults,
            sheet: Sheet::new(first),
            skins: account::Skins::new(cache),
            pixels: vec![0; (SIZE * SIZE * 4) as usize],
        })
    }

    /// 每帧一次：收下载好的。
    pub fn poll(&mut self) {
        self.skins.poll();
    }

    /// 还有没有在下载的。
    pub fn busy(&self) -> bool {
        self.skins.busy()
    }

    /// 这个人现在的外观。`server` 是档案来自哪个账号服务器；`others` 是联机时别人的，签名要有效才用。
    pub fn skin(&mut self, profile: &GameProfile, server: Option<&account::Server>, others: bool) -> PlayerSkin {
        self.skins.get(profile, server, others)
    }

    /// 皮肤本身：自己的，没有就是默认的那套。
    pub fn body(&self, s: &PlayerSkin) -> Option<Arc<Image>> {
        s.body.as_ref().or_else(|| self.defaults.get(&s.fallback)).cloned()
    }

    /// 区分皮肤用的名字：默认的是贴图名，自己的是内容的哈希。
    pub fn key(&self, s: &PlayerSkin) -> String {
        use std::hash::{DefaultHasher, Hash, Hasher};
        s.body.as_ref().map_or_else(|| s.fallback.clone(), |i| {
            let mut h = DefaultHasher::new();
            i.pixels.hash(&mut h);
            format!("{:016x}", h.finish())
        })
    }

    /// 放进大图。`cape` 是他有没有开着披风。
    pub fn look(&mut self, s: &PlayerSkin, cape: bool) -> Look {
        let body = self.body(s).and_then(|i| self.sheet.slot(&i));
        let cape = s.cape.as_ref().filter(|_| cape).and_then(|i| self.sheet.slot(i));
        let wings = s.elytra.as_ref().and_then(|i| self.sheet.slot(i)).or(cape);
        // 放不下就整个用左上角那张，手臂也跟着它
        Look { slim: body.is_some() && s.model == SkinModel::Slim, body: body.unwrap_or(self.sheet.default_slot()), cape, wings }
    }

    /// 测试用：当成这张贴图最后一次用是在 `by` 以前。
    #[cfg(test)]
    pub fn test_age(&mut self, image: &Image, by: Duration) {
        let p = self.sheet.placed.iter_mut().find(|p| *p.image == *image).expect("大图里没有这张");
        p.used = p.used.checked_sub(by).expect("开机的时间比这短");
    }

    /// 新放进大图、要传到显卡的。
    pub fn take_uploads(&mut self) -> Vec<gfx::SkinPatch> {
        let new = self.sheet.take_uploads();
        for ([x, y], i) in &new {
            let row = (i.width * 4) as usize;
            for (k, line) in i.pixels.chunks_exact(row).enumerate() {
                let at = (((y + k as u32) * SIZE + x) * 4) as usize;
                self.pixels[at..at + row].copy_from_slice(line);
            }
        }
        let patch = |(at, i): ([u32; 2], Arc<Image>)| gfx::SkinPatch {
            at,
            image: gfx::Skin { width: i.width, height: i.height, pixels: i.pixels.clone() },
        };
        new.into_iter().map(patch).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: u32, height: u32, fill: u8) -> Arc<Image> {
        Arc::new(Image { width, height, pixels: vec![fill; (width * height * 4) as usize] })
    }

    #[test]
    fn places_without_overlap() {
        let mut s = Sheet::new(image(64, 64, 0));
        assert_eq!(s.default_slot().at, [0.0, 0.0]);
        let big = image(512, 256, 1);
        let a = s.slot(&big).unwrap();
        assert_eq!(a.scale, [0.5, 0.25]);
        assert_eq!(s.slot(&big), Some(a), "放过的不再放");
        assert_eq!(s.slot(&image(512, 256, 1)), Some(a), "内容一样的共用");
        for i in 2..60 {
            s.slot(&image(64, 64, i)).unwrap();
        }
        for (i, a) in s.placed.iter().enumerate() {
            for b in &s.placed[i + 1..] {
                let apart = (0..2).any(|k| a.cell[k] + a.cells[k] <= b.cell[k] || b.cell[k] + b.cells[k] <= a.cell[k]);
                assert!(apart, "{:?} 和 {:?} 叠上了", a.cell, b.cell);
            }
        }
        assert_eq!(s.take_uploads().len(), 60);
        assert!(s.take_uploads().is_empty());
    }

    #[test]
    fn full_sheet_keeps_default() {
        let mut s = Sheet::new(image(64, 64, 0));
        for i in 1..=255 {
            assert!(s.slot(&image(64, 64, i)).is_some(), "{i}");
        }
        let one_more = image(64, 32, 7);
        assert_eq!(s.slot(&one_more), None, "都刚画过，不能换掉");
        let Some(old) = Instant::now().checked_sub(IDLE) else { return };
        (s.placed[0].used, s.placed[9].used) = (old, old);
        let at = s.placed[9].slot().at;
        assert_eq!(s.slot(&one_more).unwrap().at, at, "换掉的是很久没画的那张");
        assert_eq!(s.default_slot().at, [0.0, 0.0], "默认皮肤一直在");
    }
}
