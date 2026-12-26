//! 地图画图用的笔：[`GuiGraphics`] 上的小数坐标。原来的画法里图钉、箭头、图块都落在半个像素上。

use glam::Vec2;
use modapi::client::GuiGraphics;
use modapi::client::edit_box::EditBox;

pub struct Pen<'a> {
    pub g: &'a mut dyn GuiGraphics,
    /// 界面缩放以后的宽高。
    pub size: (f32, f32),
    pub mouse: (f32, f32),
    /// 一个界面像素是几个屏幕像素。
    pub scale: f32,
}

impl<'a> Pen<'a> {
    pub fn new(g: &'a mut dyn GuiGraphics, mouse: (f32, f32)) -> Self {
        let (size, scale) = ((g.gui_width() as f32, g.gui_height() as f32), g.gui_scale());
        Self { g, size, mouse, scale }
    }

    /// 变换里画一下。
    fn posed(&mut self, at: Vec2, k: Vec2, f: impl FnOnce(&mut dyn GuiGraphics)) {
        self.g.push_pose();
        self.g.pose_translate(at.x, at.y);
        if k != Vec2::ONE {
            self.g.pose_scale(k.x, k.y);
        }
        f(self.g);
        self.g.pop_pose();
    }

    pub fn fill(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: u32) {
        if x1 > x0 && y1 > y0 {
            self.posed(Vec2::new(x0, y0), Vec2::new(x1 - x0, y1 - y0), |g| g.fill(0, 0, 1, 1, c));
        }
    }

    pub fn text(&mut self, s: &str, x: f32, y: f32, c: u32, shadow: bool) {
        self.posed(Vec2::new(x, y), Vec2::ONE, |g| g.text(s, 0, 0, c, shadow));
    }

    pub fn text_width(&mut self, s: &str) -> f32 {
        self.g.text_width(s) as f32
    }

    /// 原版的按钮；返回鼠标在不在上面。
    pub fn button(&mut self, label: &str, [x, y, w, h]: [f32; 4]) -> bool {
        let m = self.mouse;
        let over = m.0 >= x && m.1 >= y && m.0 < x + w && m.1 < y + h;
        self.g.blit_sprite(if over { "minecraft:widget/button_highlighted" } else { "minecraft:widget/button" }, x as i32, y as i32, w as i32, h as i32, 0xFFFF_FFFF);
        let tw = self.text_width(label);
        self.text(label, x + ((w - tw) / 2.0).floor(), y + ((h - 8.0) / 2.0).floor(), 0xFFFF_FFFF, true);
        over
    }

    pub fn edit_box(&mut self, e: &mut EditBox, r: [f32; 4], focused: bool, hint: &str) {
        e.render(self.g, r.map(|v| v as i32), focused, hint);
    }

    /// `size` 大的整张贴图画成 `[x, y, w, h]`。
    pub fn blit(&mut self, texture: &str, size: (u32, u32), [x, y, w, h]: [f32; 4], c: u32) {
        let (tw, th) = (size.0 as i32, size.1 as i32);
        self.posed(Vec2::new(x, y), Vec2::new(w / tw as f32, h / th as f32), |g| g.blit(texture, 0, 0, 0.0, 0.0, tw, th, tw, th, c));
    }

    /// 贴图里从 `uv` 起、`w`×`h` 大的一块原样画在 `at`；大小可以是小数。
    pub fn blit_part(&mut self, texture: &str, size: i32, at: Vec2, uv: Vec2, w: f32, h: f32) {
        // 画图接口的大小是整数：贴图和画的都放大 16 倍，再缩回来
        const K: f32 = 16.0;
        let (n, s) = ((size as f32 * K) as i32, Vec2::splat(1.0 / K));
        self.posed(at, s, |g| g.blit(texture, 0, 0, uv.x * K, uv.y * K, (w * K).round() as i32, (h * K).round() as i32, n, n, 0xFFFF_FFFF));
    }

    /// 只画 (x0, y0) 到 (x1, y1) 里的，用完 [`unclip`](Self::unclip)。
    pub fn clip(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.g.enable_scissor(x0.floor() as i32, y0.floor() as i32, x1.ceil() as i32, y1.ceil() as i32);
    }

    pub fn unclip(&mut self) {
        self.g.disable_scissor();
    }

    /// 玩家的箭头，(x, y) 是屏幕像素，`k` 是贴图一个像素多少屏幕像素。
    pub fn arrow(&mut self, x: f32, y: f32, yaw: f32, k: f32) {
        self.g.push_pose();
        self.g.pose_translate(x / self.scale, y / self.scale);
        self.g.pose_rotate((yaw + 180.0).to_radians());
        self.g.pose_scale(k / self.scale, k / self.scale);
        self.g.blit("minecraft:textures/map/decorations/player.png", -4, -4, 0.0, 0.0, 8, 8, 8, 8, 0xFFFF_FFFF);
        self.g.pop_pose();
    }

    /// 图块第 `layer` 层的一块：`r` 是屏幕像素。
    pub fn tile(&mut self, layer: usize, r: [f32; 4], t: [f32; 2], n: [f32; 2], alpha: f32) {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        self.g.blit_map_tile(layer as u32, r.map(|v| v / self.scale), [t[0], t[1], t[0] + n[0], t[1] + n[1]], a << 24 | 0xFF_FFFF);
    }
}
