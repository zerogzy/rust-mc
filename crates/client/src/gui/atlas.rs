//! 界面图集（CPU 端）：按行装箱，记下每张图在哪；新放进去的图排进上传队列，下一帧传到显卡。

use gfx::AtlasUpload;

pub const WIDTH: u32 = gfx::ATLAS[0];
pub const HEIGHT: u32 = gfx::ATLAS[1];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub struct Atlas {
    x: u32,
    y: u32,
    row: u32,
    pub uploads: Vec<AtlasUpload>,
    /// 一个纯白纹素（画纯色块用）。
    pub white: Rect,
}

impl Atlas {
    pub fn new() -> Self {
        let mut a = Self { x: 0, y: 0, row: 0, uploads: Vec::new(), white: Rect::default() };
        a.white = a.add_raw(1, 1, vec![255; 4]);
        a
    }

    fn alloc(&mut self, w: u32, h: u32) -> Option<Rect> {
        if w + 1 > WIDTH {
            return None;
        }
        if self.x + w + 1 > WIDTH {
            self.x = 0;
            self.y += self.row + 1;
            self.row = 0;
        }
        if self.y + h + 1 > HEIGHT {
            return None;
        }
        let r = Rect { x: self.x, y: self.y, w, h };
        self.x += w + 1;
        self.row = self.row.max(h);
        Some(r)
    }

    /// 放一张图（RGBA8）。图集满了返回空矩形。
    pub fn add_raw(&mut self, w: u32, h: u32, rgba: Vec<u8>) -> Rect {
        let Some(r) = self.alloc(w, h) else { return Rect::default() };
        self.uploads.push(AtlasUpload { x: r.x, y: r.y, w, h, rgba });
        r
    }

    /// 只占地方不传内容：同一帧里先传空白再改写，两次拷贝会叠在同一块上，先后没有保证。
    pub fn reserve(&mut self, w: u32, h: u32) -> Rect {
        self.alloc(w, h).unwrap_or_default()
    }

    /// 原地改写一块已有的区域（大小必须一样）。
    pub fn update(&mut self, r: Rect, rgba: Vec<u8>) {
        self.uploads.push(AtlasUpload { x: r.x, y: r.y, w: r.w, h: r.h, rgba });
    }

    pub fn take_uploads(&mut self) -> Vec<AtlasUpload> {
        std::mem::take(&mut self.uploads)
    }
}
